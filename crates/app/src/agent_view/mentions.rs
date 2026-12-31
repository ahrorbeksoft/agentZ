//! @-mentions in the composer: what can be mentioned (files, threads, projects,
//! artifacts), the mention menu, accepting a mention, and the composer's add-context menu.

use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::artifacts::ArtifactId;
use agentz_protocol::{FilesOf, PromptPart, Request, Response};
use collections::HashSet;
use gpui::{Anchor, AnyElement, App, Bounds, Context, Focusable, Window};
use projects::{ProjectId, Thread, ThreadId};
use text_input::{ChipId, ChipPreview};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::artifacts_list::thread_group;
#[cfg(target_family = "wasm")]
use crate::browser_files::PickOptions;
use crate::controls::nothing_listed;
use crate::image_markup::{marked_image, notes, notes_text};
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::mention_menu::{
    Mention, MentionKind, MentionQuery, MentionTarget, MentionableArtifact, MentionableProject,
    MentionableThread, artifact_reference, find_mentions, mention_query, nothing_to_mention,
    render_composer_menu_frame, render_mention_menu, target_icon,
};
use crate::project_switcher::compact_path;
use crate::thread_place::PlaceLook;
use crate::times::format_relative_time;

use super::AgentView;
#[cfg(target_family = "wasm")]
use agentz_protocol::attachments::MAX_ATTACHMENT_SIZE;

/// How long a listing of the thread's folder serves each new @.
const FILES_STAY_FRESH: Duration = Duration::from_secs(10);

impl AgentView {
    /// Puts a mention's chip in place of `range` (or the selection).
    pub(super) fn insert_mention(
        &mut self,
        range: Option<std::ops::Range<usize>>,
        label: &str,
        icon: IconName,
        preview: ChipPreview,
        mention: Mention,
        cx: &mut Context<Self>,
    ) {
        let copy_text: SharedString = format!("@{label}").into();
        let chip = self.composer.update(cx, |composer, cx| {
            composer.insert_chip(range, label, icon.path().into(), preview, copy_text, cx)
        });
        self.set_mention(chip, mention, cx);
        self.mention_kind = MentionKind::Any;
        cx.notify();
    }

    /// Records what a chip mentions, and gives it what copying it carries.
    pub(super) fn set_mention(&mut self, chip: ChipId, mention: Mention, cx: &mut Context<Self>) {
        if let Some(payload) = mention.copied(self.client.read(cx).machine(), self.thread_id) {
            self.composer
                .update(cx, |composer, _| composer.set_chip_payload(chip, payload));
        }
        self.mentions.insert(chip, mention);
    }

    /// Forgets what the chips no longer in the composer mentioned, and stops their uploads.
    pub(super) fn forget_removed_mentions(&mut self, cx: &App) {
        let chips: HashSet<ChipId> = self
            .composer
            .read(cx)
            .chips()
            .iter()
            .map(|chip| chip.id)
            .collect();
        self.mentions.retain(|chip, _| chips.contains(chip));
        self.uploads.retain(|chip, _| chips.contains(chip));
        self.marked_chips.retain(|chip, _| chips.contains(chip));
    }

    /// The composer's message: its text, and what its chips mention, in order.
    pub(super) fn composer_prompt(&self, cx: &App) -> Vec<PromptPart> {
        let composer = self.composer.read(cx);
        let text = composer.text();
        let mut prompt = Vec::new();
        let mut index = 0;
        for chip in composer.chips() {
            if chip.range.start > index {
                prompt.push(PromptPart::Text(text[index..chip.range.start].to_string()));
            }
            prompt.push(match self.mentions.get(&chip.id) {
                Some(mention) => mention.prompt_part(),
                None => PromptPart::Text(chip.copy_text.to_string()),
            });
            index = chip.range.end;
        }
        if index < text.len() {
            prompt.push(PromptPart::Text(text[index..].to_string()));
        }
        // A message put back in the composer brings its notes already.
        if let Some(notes) = self.image_notes(&prompt, cx)
            && !matches!(prompt.last(), Some(PromptPart::Text(text)) if text.trim_end().ends_with(notes.trim()))
        {
            prompt.push(PromptPart::Text(notes));
        }
        prompt
    }

    /// The notes of the message's marked-up images, which their pins on the picture only
    /// number.
    fn image_notes(&self, prompt: &[PromptPart], cx: &App) -> Option<String> {
        let images: Vec<Vec<String>> = prompt
            .iter()
            .filter_map(|part| match part {
                PromptPart::Image(id) => Some(id),
                _ => None,
            })
            .map(|id| {
                marked_image(&self.attachment_image(id.clone(), cx), cx)
                    .map(|marked| notes(&marked.marks))
                    .unwrap_or_default()
            })
            .collect();
        notes_text(&images)
    }

    /// Follows the `@query` at the composer's cursor, finding what it mentions.
    pub(super) fn sync_mention_query(&mut self, cx: &mut Context<Self>) {
        let composer = self.composer.read(cx);
        let cursor = composer.cursor_offset();
        let query = mention_query(composer.text(), cursor)
            .filter(|query| Some(query.at) != self.mention_dismissed_at)
            // An `@` in a chip's name, or before one, isn't being typed.
            .filter(|query| {
                let typed = query.at..cursor;
                !composer
                    .chips()
                    .iter()
                    .any(|chip| chip.range.start < typed.end && typed.start < chip.range.end)
            })
            .filter(|query| self.files_changed || self.mention_prose.as_ref() != Some(query));
        if query.is_none() {
            if self.mention_query.take().is_some() {
                self.mention_kind = MentionKind::Any;
            }
            if self
                .mention_dismissed_at
                .is_some_and(|at| composer.text().get(at..at + 1) != Some("@"))
            {
                self.mention_dismissed_at = None;
            }
            return;
        }
        if query == self.mention_query && !self.files_changed {
            return;
        }
        self.files_changed = false;
        let is_chat = self.is_chat(cx);
        let is_new_query = self.mention_query.as_ref().map(|query| query.at)
            != query.as_ref().map(|query| query.at);
        if is_new_query
            || self.mention_query.as_ref().map(|query| &query.query)
                != query.as_ref().map(|query| &query.query)
        {
            self.mention_index = 0;
            self.mention_menu_scroll.reset();
        }
        // The agent writes files meanwhile, so a new @ lists the folder again, over the last
        // listing until the new one is here. Only a new one: a listing that failed isn't asked
        // for again with every key.
        let may_be_prose = query.as_ref().is_some_and(MentionQuery::may_be_prose);
        if is_new_query
            && !may_be_prose
            && !self.files_loading
            && (is_chat || !self.has_fresh_files())
        {
            self.load_files(cx);
        }
        self.mention_query = query;
        // The row the user moved to stays selected as a new listing moves it.
        let selected = (self.mention_index > 0)
            .then(|| self.mention_matches.get(self.mention_index))
            .flatten()
            .map(|found| found.target.clone());
        let threads = self.mentionable_threads(cx);
        let projects = is_chat.then(|| self.mentionable_projects(cx));
        let artifacts = self.mentionable_artifacts(cx);
        let query = self
            .mention_query
            .as_ref()
            .map(|query| query.query.clone())
            .unwrap_or_default();
        self.mention_matches = find_mentions(
            &query,
            self.mention_kind,
            self.files.as_ref(),
            &threads,
            projects.as_deref(),
            &artifacts,
        );
        if may_be_prose {
            self.mention_matches.retain(|found| found.is_named(&query));
            if self.mention_matches.is_empty() {
                // Kept, so the rest of the sentence isn't searched for with every frame.
                self.mention_prose = self.mention_query.take();
                self.mention_kind = MentionKind::Any;
                return;
            }
        }
        self.mention_prose = None;
        self.mention_index = selected
            .and_then(|selected| {
                self.mention_matches
                    .iter()
                    .position(|found| found.target == selected)
            })
            .unwrap_or_default();
    }

    /// Whether the folder was listed a moment ago: a big one's listing is megabytes, which each
    /// @ of a message would ask for.
    fn has_fresh_files(&self) -> bool {
        self.files.is_some()
            && self.files_listed_at.is_some_and(|listed_at| {
                crate::clock::now()
                    .duration_since(listed_at)
                    .is_ok_and(|age| age < FILES_STAY_FRESH)
            })
    }

    fn load_files(&mut self, cx: &mut Context<Self>) {
        self.files_loading = true;
        let request = self
            .client
            .read(cx)
            .request(Request::ListFiles(FilesOf::Thread(self.thread_id)));
        self._files_load = cx.spawn(async move |this, cx| {
            let listing = match request.await {
                Ok(Response::Files(listing)) => Some(listing),
                Ok(response) => {
                    log::error!("unexpected answer to listing files: {response:?}");
                    None
                }
                Err(error) => {
                    log::error!("failed to list the thread's files: {error:#}");
                    None
                }
            };
            this.update(cx, |this, cx| {
                this.files_loading = false;
                // One that failed leaves the last, and the next @ asks again.
                if let Some(listing) = listing {
                    this.files = Some(listing);
                    this.files_listed_at = Some(crate::clock::now());
                    this.files_changed = true;
                }
                cx.notify();
            })
            .log_err();
        });
    }

    /// The project's other agent threads, the latest first. A chat's are every project's on
    /// every machine.
    fn mentionable_threads(&self, cx: &App) -> Vec<MentionableThread> {
        if self.is_chat(cx) {
            return self.chat_mentionable_threads(cx);
        }
        let machine = self.client.read(cx).machine();
        let store = self.store.read(cx);
        let Some(project_id) = store.thread(self.thread_id).map(|thread| thread.project_id) else {
            return Vec::new();
        };
        let mut threads: Vec<&Thread> = store
            .threads()
            .iter()
            .filter(|thread| {
                thread.project_id == project_id
                    && thread.id != self.thread_id
                    && thread.terminal.is_none()
                    && !thread.is_draft
                    && thread.archived_at.is_none()
                    && !thread.has_moved()
            })
            .collect();
        threads.sort_by_key(|thread| std::cmp::Reverse(thread.last_activity_at));
        let now = crate::clock::now();
        threads
            .into_iter()
            .map(|thread| MentionableThread {
                machine,
                id: thread.id,
                title: thread.title.clone().into(),
                detail: thread
                    .last_activity_at
                    .map(|time| format_relative_time(time, now))
                    .unwrap_or_default()
                    .into(),
            })
            .collect()
    }

    /// Every project's agent threads on the machines online, the latest first, each with its
    /// project's name, and its machine's when that's not the chat's.
    fn chat_mentionable_threads(&self, cx: &App) -> Vec<MentionableThread> {
        let own_machine = self.client.read(cx).machine();
        let machines = Machines::global(cx).read(cx);
        let mut threads: Vec<(MachineId, Thread, SharedString)> = Vec::new();
        for client in machines.clients() {
            let client = client.read(cx);
            let machine = client.machine();
            if !client.is_online() {
                continue;
            }
            let store = client.projects().read(cx);
            for thread in store.threads() {
                let listed = thread.terminal.is_none()
                    && !thread.is_draft
                    && thread.task.is_none()
                    && thread.archived_at.is_none()
                    && !thread.has_moved();
                let Some(project) = store.project(thread.project_id).filter(|_| listed) else {
                    continue;
                };
                let name = machines.project_label(machine, project, cx);
                let detail = if machine == own_machine {
                    name
                } else {
                    format!("{name} · {}", machines.label(machine, cx)).into()
                };
                threads.push((machine, thread.clone(), detail));
            }
        }
        threads.sort_by_key(|(_, thread, _)| std::cmp::Reverse(thread.last_activity_at));
        threads
            .into_iter()
            .map(|(machine, thread, detail)| MentionableThread {
                machine,
                id: thread.id,
                title: thread.title.into(),
                detail,
            })
            .collect()
    }

    /// Every project on the machines online, for a chat: this machine's first.
    fn mentionable_projects(&self, cx: &App) -> Vec<MentionableProject> {
        let own_machine = self.client.read(cx).machine();
        let machines = Machines::global(cx).read(cx);
        let mut projects = Vec::new();
        for client in machines.clients() {
            let client = client.read(cx);
            let machine = client.machine();
            if !client.is_online() {
                continue;
            }
            let detail: SharedString = if machine == own_machine {
                SharedString::default()
            } else {
                machines.label(machine, cx)
            };
            for project in client.projects().read(cx).projects() {
                projects.push(MentionableProject {
                    machine,
                    project: project.clone(),
                    name: machines.project_label(machine, project, cx),
                    detail: detail.clone(),
                });
            }
        }
        projects.sort_by_key(|project| project.machine != own_machine);
        projects
    }

    /// Every connected machine's artifacts (`design/artifacts-2`, topic 20): this thread's
    /// first, then its project's (on every machine it's on; a chat's are the other chats'),
    /// then the rest, each run the newest first, with where it's from.
    fn mentionable_artifacts(&self, cx: &App) -> Vec<MentionableArtifact> {
        let own_machine = self.client.read(cx).machine();
        let machines = Machines::global(cx).read(cx);
        let Some(project_id) = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .map(|thread| thread.project_id)
        else {
            return Vec::new();
        };
        let group = (project_id != ProjectId::CHATS)
            .then(|| machines.group_of(own_machine, project_id, cx))
            .flatten();
        let mut runs: [Vec<MentionableArtifact>; 3] = Default::default();
        for (machine, artifact) in machines.artifacts(cx) {
            let in_project = artifact
                .project_id
                .is_some_and(|artifact_project| match &group {
                    Some(group) => group.contains(machine, artifact_project),
                    None => machine == own_machine && artifact_project == project_id,
                });
            let (run, detail) =
                if machine == own_machine && artifact.thread_id == Some(self.thread_id) {
                    (0, "This thread".to_string())
                } else {
                    let run = if in_project { 1 } else { 2 };
                    let (_, origin) = thread_group(machines, machine, &artifact, run == 2, cx);
                    let mut detail = origin.label.to_string();
                    if origin.is_archived {
                        detail.push_str(" · archived");
                    }
                    if machine != own_machine {
                        detail.push_str(" · ");
                        detail.push_str(&machines.label(machine, cx));
                    }
                    (run, detail)
                };
            runs[run].push(MentionableArtifact {
                machine,
                id: artifact.id.clone(),
                kind: artifact.kind,
                title: artifact.title.into(),
                detail: detail.into(),
            });
        }
        runs.into_iter().flatten().collect()
    }

    /// What mentioning an artifact sends: a short reference the agent reads it by.
    fn artifact_mention(
        &self,
        machine: MachineId,
        id: &ArtifactId,
        cx: &App,
    ) -> Option<(Mention, ChipPreview)> {
        let own_machine = self.client.read(cx).machine();
        let machines = Machines::global(cx).read(cx);
        let artifact = machines
            .client(machine, cx)?
            .read(cx)
            .artifacts()
            .artifacts
            .iter()
            .find(|artifact| &artifact.id == id)?
            .clone();
        let place = if machine == own_machine && artifact.thread_id == Some(self.thread_id) {
            "this thread".to_string()
        } else {
            let (_, origin) = thread_group(machines, machine, &artifact, true, cx);
            if origin.has_thread {
                origin.label.to_string()
            } else {
                "a deleted thread".to_string()
            }
        };
        let machine_name = (machine != own_machine).then(|| machines.label(machine, cx));
        let mention = Mention::Conversation {
            uri: format!("agentz://artifact/{}/{}", id.0, artifact.latest()),
            title: artifact.title.clone(),
            text: artifact_reference(&artifact, &place, machine_name.as_deref()),
        };
        Some((mention, ChipPreview::Text(artifact.description().into())))
    }

    /// A chat ([`projects::ProjectId::CHATS`]): it has no project, its agent's folder isn't
    /// shown, and nothing in it touches a checkout.
    pub(super) fn is_chat(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(Thread::is_chat)
    }

    pub(super) fn accept_mention(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(found), Some(query)) = (
            self.mention_matches.get(index).cloned(),
            self.mention_query.clone(),
        ) else {
            return;
        };
        let cursor = self.composer.read(cx).cursor_offset();
        let icon = target_icon(&found.target);
        let (mention, preview) = match &found.target {
            MentionTarget::Path { path, .. } => {
                let root = self
                    .files
                    .as_ref()
                    .map(|files| files.root.clone())
                    .unwrap_or_default();
                let path = root.join(path);
                let preview = ChipPreview::Text(compact_path(&path).into());
                (Mention::Path(path), preview)
            }
            MentionTarget::Thread { machine, id, title }
                if *machine != self.client.read(cx).machine() =>
            {
                self.mention_query = None;
                self.mention_remote_thread(
                    *machine,
                    *id,
                    title.clone(),
                    Some(query.at..cursor),
                    cx,
                );
                return;
            }
            MentionTarget::Thread { id, title, .. } => {
                (Mention::Thread(*id), ChipPreview::Text(title.clone()))
            }
            MentionTarget::Project { machine, project } => {
                let preview = if *machine == MachineId::Local {
                    compact_path(&project.path)
                } else {
                    project.path.display().to_string()
                };
                let mention = if *machine == self.client.read(cx).machine() {
                    Mention::Path(project.path.clone())
                } else {
                    let machine = Machines::global(cx).read(cx).label(*machine, cx);
                    Mention::Text(format!(
                        "{} (a project on {machine}, at {})",
                        found.label,
                        project.path.display()
                    ))
                };
                (mention, ChipPreview::Text(preview.into()))
            }
            MentionTarget::Artifact { machine, id, .. } => {
                let Some(found) = self.artifact_mention(*machine, id, cx) else {
                    return;
                };
                found
            }
        };
        self.mention_query = None;
        self.insert_mention(
            Some(query.at..cursor),
            &found.label,
            icon,
            preview,
            mention,
            cx,
        );
    }

    /// Whether a thread dropped on the composer is mentioned there: any but its own.
    pub(crate) fn takes_dropped_thread(&self, key: ThreadKey, cx: &App) -> bool {
        key != self.thread_key(cx)
    }

    /// Where the composer is in the window, as last drawn.
    pub(crate) fn composer_bounds(&self) -> Option<Bounds<Pixels>> {
        self.composer_bounds.get()
    }

    /// How the composer shows that it takes the thread held from the sidebar, if it does.
    pub(crate) fn set_thread_place(&mut self, look: Option<PlaceLook>) {
        self.thread_place = look;
    }

    /// Mentions a thread let go of on the composer, and goes on typing there.
    pub(crate) fn take_dropped_thread(
        &mut self,
        key: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.takes_dropped_thread(key, cx) {
            self.mention_dropped_thread(key, cx);
            window.focus(&self.composer.focus_handle(cx), cx);
        }
    }

    /// A thread dropped on the composer: its mention at the cursor, as picking it from the @
    /// menu gives.
    fn mention_dropped_thread(&mut self, key: ThreadKey, cx: &mut Context<Self>) {
        let own_machine = self.client.read(cx).machine();
        let Some(title) = Machines::global(cx)
            .read(cx)
            .client(key.machine, cx)
            .and_then(|client| {
                let store = client.read(cx).projects().read(cx);
                store
                    .thread(key.thread)
                    .map(|thread| SharedString::from(thread.title.clone()))
            })
        else {
            return;
        };
        if key.machine != own_machine {
            self.mention_remote_thread(key.machine, key.thread, title, None, cx);
            return;
        }
        let preview = ChipPreview::Text(title.clone());
        self.insert_mention(
            None,
            &title,
            IconName::Thread,
            preview,
            Mention::Thread(key.thread),
            cx,
        );
    }

    /// Another machine's thread, which this one's server can't read: its chip waits for the
    /// app to read the conversation there, as an upload's does.
    fn mention_remote_thread(
        &mut self,
        machine: MachineId,
        thread_id: ThreadId,
        title: SharedString,
        range: Option<std::ops::Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        let preview = ChipPreview::Text(title.clone());
        let chip = self.insert_pending_chip(range, &title, IconName::Thread, preview, cx);
        let request = Machines::global(cx)
            .read(cx)
            .client(machine, cx)
            .map(|client| client.read(cx).request(Request::MentionedThread(thread_id)));
        let upload = cx.spawn(async move |this, cx| {
            let result = async {
                let request = request.ok_or_else(|| anyhow::anyhow!("the machine was removed"))?;
                match request.await? {
                    Response::Conversation { title, text } => Ok(Mention::Conversation {
                        uri: format!("agentz://thread/{}/{}", machine.slug(), thread_id.0),
                        title,
                        text,
                    }),
                    response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
                }
            }
            .await;
            this.update(cx, |this, cx| {
                this.upload_finished(chip, result, "Couldn't read the thread", cx)
            })
            .log_err();
        });
        self.uploads.insert(chip, upload);
    }

    /// The + button's kinds: types `@`, narrowed to files, threads or artifacts.
    pub(super) fn start_mention(
        &mut self,
        kind: MentionKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let composer = self.composer.read(cx);
        let cursor = composer.cursor_offset();
        let needs_space = composer
            .text()
            .get(..cursor)
            .and_then(|before| before.chars().next_back())
            .is_some_and(|character| !character.is_whitespace());
        let text = if needs_space { " @" } else { "@" };
        self.mention_dismissed_at = None;
        self.composer
            .update(cx, |composer, cx| composer.insert(text, cx));
        self.mention_kind = kind;
        self.files_changed = true;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// The + button's Image: picks image files to attach. One the agent doesn't take as a
    /// picture (a .heic, an .svg) goes as a file, as Files' would.
    #[cfg(target_family = "wasm")]
    pub(super) fn pick_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PickOptions {
            accept: Some("image/*"),
            multiple: true,
            ..Default::default()
        };
        self.pick_and_attach(options, window, cx);
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn pick_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_and_attach("Add Image", window, cx);
    }

    /// The Add sheet's Files tile: any files, attached as uploads or images in a browser, and
    /// mentioned by their paths elsewhere, as the desktop's menu mentions them.
    #[cfg(target_family = "wasm")]
    pub(super) fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PickOptions {
            multiple: true,
            ..Default::default()
        };
        self.pick_and_attach(options, window, cx);
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_and_attach("Add File", window, cx);
    }

    /// The Add sheet's Camera tile (web only): a file input with `capture`, which a phone's
    /// browser opens as its camera.
    #[cfg(target_family = "wasm")]
    pub(super) fn pick_camera(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PickOptions {
            accept: Some("image/*"),
            capture: true,
            ..Default::default()
        };
        self.pick_and_attach(options, window, cx);
    }

    /// Attaches the files picked on the browser's device, saying which couldn't be.
    #[cfg(target_family = "wasm")]
    fn pick_and_attach(
        &mut self,
        options: PickOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Here, in the click: browsers open the picker for nothing later.
        let picked = crate::browser_files::pick(PickOptions {
            max_size: Some(MAX_ATTACHMENT_SIZE),
            ..options
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = picked.await;
            this.update_in(cx, |this, window, cx| match picked {
                Ok(Some(picked)) => {
                    this.attachments_refused(&picked.refused, cx);
                    this.attach_browser_files(picked.files, window, cx)
                }
                Ok(None) => {}
                Err(error) => {
                    this.attachment_failed(format!("Couldn't open the files: {error:#}"), cx)
                }
            })
            .log_err();
        })
        .detach();
    }

    /// Attaches the files picked in the system's picker, whose button says `prompt`.
    #[cfg(not(target_family = "wasm"))]
    fn pick_and_attach(
        &mut self,
        prompt: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            // A picker that's closed may go without an answer.
            let Ok(picked) = picked.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| match picked {
                Ok(Some(paths)) => {
                    for path in paths {
                        this.mention_path(path, cx);
                    }
                    window.focus(&this.composer.focus_handle(cx), cx);
                }
                Ok(None) => {}
                Err(error) => {
                    this.attachment_failed(format!("Couldn't open the file picker: {error:#}"), cx)
                }
            })
            .log_err();
        })
        .detach();
    }

    /// Attach context button (paperclip in a 28 px hover circle; `design/model-picker-3`,
    /// topic 9 A) opening Zed's Add Context menu.
    pub(super) fn render_add_context_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let takes_images = self.may_take_images(cx);
        let can_add_secret = self.can_add_secret(cx);
        let colors = cx.theme().colors();
        let trigger = ui::ButtonLike::new("add-context")
            .style(ButtonStyle::Transparent)
            .size(ButtonSize::None)
            .width(px(28.))
            .height(px(28.).into())
            .child(
                h_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(colors.element_background.opacity(0.45))
                    .hover(|style| style.bg(colors.element_hover))
                    .child(
                        Icon::new(IconName::Paperclip)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
            );
        let menu = PopoverMenu::new("add-context-menu")
            .trigger_with_tooltip(trigger, Tooltip::text("Add Context"))
            .anchor(Anchor::BottomLeft)
            .offset(gpui::Point {
                x: px(0.0),
                y: px(-2.0),
            })
            .menu(move |window, cx| {
                let this = this.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let kind_entry = |label: &'static str, icon: IconName, kind: MentionKind| {
                        let this = this.clone();
                        ContextMenuEntry::new(label)
                            .icon(icon)
                            .icon_color(Color::Muted)
                            .icon_size(IconSize::XSmall)
                            .handler(move |window, cx| {
                                this.update(cx, |this, cx| this.start_mention(kind, window, cx))
                                    .ok();
                            })
                    };
                    let images = this.clone();
                    let secret = this.clone();
                    menu.item(kind_entry(
                        "Files & Directories",
                        IconName::File,
                        MentionKind::Files,
                    ))
                    .item(kind_entry(
                        "Threads",
                        IconName::Thread,
                        MentionKind::Threads,
                    ))
                    .item(kind_entry(
                        "Artifacts",
                        IconName::Layers,
                        MentionKind::Artifacts,
                    ))
                    .item(
                        ContextMenuEntry::new("Image")
                            .icon(IconName::Image)
                            .icon_color(Color::Muted)
                            .icon_size(IconSize::XSmall)
                            .disabled(!takes_images)
                            .handler(move |window, cx| {
                                images
                                    .update(cx, |this, cx| this.pick_images(window, cx))
                                    .ok();
                            }),
                    )
                    // `design/upstream-features`, topic 5 A.
                    .separator()
                    .item(
                        ContextMenuEntry::new("Secret…")
                            .icon(IconName::Key)
                            .icon_color(Color::Muted)
                            .icon_size(IconSize::XSmall)
                            .disabled(!can_add_secret)
                            .handler(move |_, cx| {
                                secret.update(cx, |this, cx| this.add_secret(cx)).ok();
                            }),
                    )
                }))
            });
        div().debug_selector(|| "add-context".into()).child(menu)
    }

    pub(super) fn render_mention_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(query) = &self.mention_query else {
            self.mention_menu_scroll.reset();
            return None;
        };
        let is_loading_files = self.files_loading
            && matches!(self.mention_kind, MentionKind::Any | MentionKind::Files);
        let this = cx.entity().downgrade();
        Some(render_mention_menu(
            &self.mention_matches,
            self.mention_index,
            // Over the last listing, a new one comes unseen.
            is_loading_files && self.files.is_none(),
            nothing_listed(&query.query, nothing_to_mention(self.mention_kind)),
            &self.mention_menu_scroll,
            move |index, _, cx| {
                this.update(cx, |this, cx| this.accept_mention(index, cx))
                    .ok();
            },
            cx,
        ))
    }

    pub(super) fn render_command_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let commands = self.matching_commands(cx);
        if commands.is_empty() {
            self.command_menu_scroll.reset();
            return None;
        }
        let selected = self.command_menu_index.min(commands.len() - 1);
        let mut items = Vec::new();
        for (index, command) in commands.into_iter().enumerate() {
            let name = command.name.clone();
            let hint = match &command.input {
                Some(acp::AvailableCommandInput::Unstructured(input)) => Some(input.hint.clone()),
                _ => None,
            };
            items.push(
                ui::ListItem::new(("slash-command", index))
                    .inset(true)
                    .spacing(ui::ListItemSpacing::Sparse)
                    .toggle_state(index == selected)
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(Label::new(format!("/{}", command.name)).buffer_font(cx))
                                    .when_some(hint, |this, hint| {
                                        this.child(
                                            Label::new(hint)
                                                .size(LabelSize::Small)
                                                .color(Color::Muted),
                                        )
                                    }),
                            )
                            .child(
                                Label::new(command.description)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.accept_command(&name, cx))),
            );
        }
        let items = items
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect();
        Some(render_composer_menu_frame(
            "slash-command-menu",
            items,
            Some(selected),
            &self.command_menu_scroll,
            cx,
        ))
    }
}
