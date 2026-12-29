//! Making a new thread again in its place, with another agent, account, checkout, machine or
//! project, or as a terminal. What its composer holds goes along: the message waits for the
//! images, files and dictated words still on their way here, then each attachment is copied to the new thread, since this
//! one's go with it. This thread is deleted only once the new one shows; whatever fails before
//! leaves it as it was, saying why.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::Entry;
use agentz_protocol::{Request, Response};
use anyhow::Context as _;
use collections::HashMap;
use futures::channel::oneshot;
use gpui::{App, AppContext as _, Context, Entity, SharedString, Task};
use projects::ThreadId;
use util::ResultExt as _;

use crate::dictation::session::DictationSession;
use crate::machines::{MachineId, Machines, ProjectKey, ThreadKey};
use crate::mention_menu::Mention;
use crate::project_store::ProjectStore;
use crate::server_client::ServerClient;

use super::drafts::{ComposerDraft, NewThreadScreen, OpenModelMenu, copy_image};
use super::{AgentView, AgentViewEvent};

/// What a new thread is made again as.
pub(super) enum MadeAs {
    Draft {
        project: ProjectKey,
        /// The model and effort picked for the new thread's first session.
        pending_model_choices: Option<(AgentId, Option<AccountId>, projects::ConfigValueChoices)>,
        /// It's to work in a new worktree or pasture.
        has_plan: bool,
    },
    /// The user's shell, which has no composer.
    Terminal,
}

/// How far making the thread again has come.
#[derive(Default)]
pub(super) struct Remaking {
    /// The composer goes to the new thread, so an attachment that fails to arrive here stops it.
    brings_composer: bool,
    /// Told once the composer waits for no attachment or dictated words.
    arrived: Option<oneshot::Sender<()>>,
    /// The composer's text as Send was pressed meanwhile: the message goes from the new thread,
    /// unless it was changed since.
    send: Option<SharedString>,
    /// The new thread is being shown, and this one is deleted right after.
    is_replaced: bool,
}

/// The composer's images and files as the new thread has them, by what they are here.
#[derive(Default)]
pub(super) struct CopiedAttachments {
    pub(super) images: HashMap<AttachmentId, AttachmentId>,
    /// `None` for one that isn't this thread's, which stays where it is.
    pub(super) files: HashMap<PathBuf, Option<PathBuf>>,
}

impl AgentView {
    /// Has `create` make the thread to take this one's place in `store`, brings the composer
    /// along and shows it. Nothing while one is being made already.
    pub(super) fn make_again(
        &mut self,
        store: Entity<ProjectStore>,
        made_as: MadeAs,
        create: impl FnOnce(
            &mut ProjectStore,
            &mut Context<ProjectStore>,
        ) -> Task<anyhow::Result<ThreadId>>
        + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.replacing.is_some() {
            return;
        }
        let brings_composer = matches!(made_as, MadeAs::Draft { .. });
        self.replacing = Some("Starting…".into());
        self.replace_error = None;
        self.remaking = Remaking {
            brings_composer,
            ..Remaking::default()
        };
        cx.notify();
        let sent_before = self.sent_count(cx);
        self._replacing = cx.spawn(async move |this, cx| {
            let mut made = None;
            let result = async {
                // Waited for first: the server removes an empty draft no one opens for a while.
                while brings_composer
                    && let Some(arrived) = this.update(cx, |this, cx| this.wait_for_arrivals(cx))?
                {
                    arrived.await.context("an attachment didn't arrive")?;
                }
                let thread = store.update(cx, create).await?;
                made = Some(thread);
                let mut copied = CopiedAttachments::default();
                // The composer still takes text and attachments meanwhile, so it's looked at
                // until nothing is left to bring.
                while brings_composer
                    && let Some(copying) =
                        this.update(cx, |this, cx| this.copy_next(&store, thread, &copied, cx))?
                {
                    let next = copying.await?;
                    copied.images.extend(next.images);
                    copied.files.extend(next.files);
                }
                anyhow::Ok((thread, copied))
            }
            .await;
            this.update(cx, |this, cx| {
                let send = std::mem::take(&mut this.remaking)
                    .send
                    .is_some_and(|text| text == *this.composer.read(cx).text());
                this.replacing = None;
                match result {
                    // Another device sent this thread's first message meanwhile: it stays.
                    Ok((thread, _)) if this.sent_count(cx) > sent_before => {
                        store.update(cx, |store, cx| store.delete_thread(thread, cx));
                    }
                    Ok((thread, copied)) => {
                        this.show_made_again(&store, thread, made_as, &copied, send, cx)
                    }
                    Err(error) => {
                        log::error!("couldn't make the new thread again: {error:#}");
                        this.replace_error = Some(format!("{error:#}").into());
                        if let Some(thread) = made {
                            store.update(cx, |store, cx| store.delete_thread(thread, cx));
                        }
                        // It was this draft's to send, which stays either way.
                        if send && !brings_composer {
                            this.send_message(cx);
                        }
                    }
                }
                cx.notify();
            })
            .log_err();
        });
    }

    fn show_made_again(
        &mut self,
        store: &Entity<ProjectStore>,
        thread: ThreadId,
        made_as: MadeAs,
        copied: &CopiedAttachments,
        send: bool,
        cx: &mut Context<Self>,
    ) {
        let machine = store.read(cx).machine();
        // A terminal has nowhere to put what's typed, so a draft with something stays one.
        let keeps_this =
            matches!(made_as, MadeAs::Terminal) && (self.has_typed(cx) || self.is_dictating(cx));
        let draft = match made_as {
            MadeAs::Terminal => ComposerDraft::default(),
            MadeAs::Draft {
                project,
                pending_model_choices,
                has_plan,
            } => {
                let mut draft = self.carried_draft(machine, copied, cx);
                draft.send = (send || self.send_after_uploads || self.send_when_connected)
                    && self.has_typed(cx);
                // A Workspaces draft keeps its folder, so its repository too.
                let same_project = self.current_project(cx) == Some(project);
                // Read before the event, which closes it.
                let open_model_menu = self.model_menu.is_deployed().then(|| {
                    let restore = self
                        .open_model_picker
                        .borrow()
                        .as_ref()
                        .and_then(|(_, menu)| menu.upgrade())
                        .map(|menu| menu.read(cx).snapshot(cx));
                    OpenModelMenu {
                        trigger_bounds: self.model_menu.trigger_bounds(),
                        restore,
                    }
                });
                draft.screen = Some(NewThreadScreen {
                    git: self.draft_git.clone().filter(|_| same_project),
                    has_carried_plan: has_plan && !same_project,
                    is_inspector_open: self.is_inspector_open,
                    is_inspector_floating: self.is_inspector_floating,
                    open_model_menu,
                    pending_model_choices,
                });
                draft
            }
        };
        cx.emit(AgentViewEvent::Replaced {
            thread: ThreadKey { machine, thread },
            draft,
        });
        if keeps_this {
            if send {
                self.send_message(cx);
            }
            return;
        }
        // After the event: the new thread shows, with the draft, before this one is deleted.
        // Held until then, as the shell may let go of it.
        self.remaking.is_replaced = true;
        let view = cx.entity();
        cx.defer(move |cx| view.update(cx, |this, cx| this.delete_replaced(cx)));
    }

    /// The new thread couldn't be shown, so this one stays, with its message.
    pub(crate) fn keep_unreplaced(&mut self, cx: &mut Context<Self>) {
        self.remaking.is_replaced = false;
        self.replace_error = Some("the new thread couldn't be opened".into());
        cx.notify();
    }

    /// The new thread, on `machine`, shows, its text `saved` there or not. This one goes at once
    /// where the save, sent first on the same connection, arrives first. Otherwise it waits for
    /// the text to be there, and stays with its own if it never is.
    pub(crate) fn delete_once_saved(
        &mut self,
        saved: Task<bool>,
        machine: MachineId,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.read(cx);
        let is_in_order = client.machine() == machine && client.is_online();
        if is_in_order || !self.remaking.is_replaced {
            saved.detach();
            return;
        }
        self.remaking.is_replaced = false;
        let view = cx.entity();
        cx.spawn(async move |_, cx| {
            if saved.await {
                view.update(cx, |this, cx| this.delete_with_text(cx));
            } else {
                log::warn!("kept a draft whose text the thread made in its place couldn't save");
            }
        })
        .detach();
    }

    fn delete_replaced(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.remaking.is_replaced) {
            self.delete_with_text(cx);
        }
    }

    fn delete_with_text(&mut self, cx: &mut Context<Self>) {
        self.forget_unsent_text(cx);
        let thread_id = self.thread_id;
        self.store.update(cx, |store, cx| {
            // Gone already, for a draft rescued from its server's having removed it.
            if store.thread(thread_id).is_some() {
                store.delete_thread(thread_id, cx);
            } else {
                // For the shell to close this view, kept only for its text.
                cx.notify();
            }
        });
    }

    /// Send, while the thread is being made: what's in the composer goes from the new one.
    pub(super) fn send_once_remade(&mut self, cx: &App) {
        self.remaking.send = self
            .has_typed(cx)
            .then(|| self.composer.read(cx).text().clone());
    }

    /// An attachment of the message didn't arrive, which the composer says: the thread stays as
    /// it is, rather than going on without it. A new thread made already is left empty, which
    /// its server removes.
    pub(super) fn stop_remaking(&mut self, cx: &mut Context<Self>) {
        if self.replacing.is_none() || !self.remaking.brings_composer {
            return;
        }
        self.replacing = None;
        self.remaking = Remaking::default();
        self._replacing = Task::ready(());
        cx.notify();
    }

    /// Goes on once nothing of the message is on its way: an attachment arrived or its chip was
    /// deleted, or the last dictated words are in.
    pub(super) fn note_arrivals(&mut self, cx: &App) {
        if self.remaking.arrived.is_some()
            && !self.has_pending_uploads(cx)
            && !self.is_dictating(cx)
            && let Some(arrived) = self.remaking.arrived.take()
        {
            // Gone if making the thread stopped meanwhile.
            arrived.send(()).ok();
        }
    }

    /// Whether closing the view would lose something: the thread is being made again, or the
    /// message has an attachment on its way or text its machine doesn't have.
    pub(crate) fn has_unkept_draft(&self, cx: &App) -> bool {
        self.replacing.is_some() || self.has_pending_uploads(cx) || self.has_unkept_text(cx)
    }

    pub(super) fn has_pending_uploads(&self, cx: &App) -> bool {
        !self.uploads.is_empty()
            && self
                .composer
                .read(cx)
                .chips()
                .iter()
                .any(|chip| self.uploads.contains_key(&chip.id))
    }

    /// Whether a dictation puts its words in this composer, which goes with the thread.
    fn is_dictating(&self, cx: &App) -> bool {
        DictationSession::global(cx)
            .read(cx)
            .takes_send(self.thread_key(cx))
    }

    /// Told once the composer's attachments are here and its dictation, stopped now, has its
    /// last words in. `None` if there's nothing to wait for.
    fn wait_for_arrivals(&mut self, cx: &mut Context<Self>) -> Option<oneshot::Receiver<()>> {
        if self.is_dictating(cx) {
            DictationSession::finish(cx);
        }
        if !self.has_pending_uploads(cx) && !self.is_dictating(cx) {
            return None;
        }
        let (sender, receiver) = oneshot::channel();
        self.remaking.arrived = Some(sender);
        Some(receiver)
    }

    /// Copies the composer's images and files `copied` doesn't have to the thread `to`, once
    /// those on their way here have arrived. `None` once there's nothing left to copy.
    fn copy_next(
        &mut self,
        store: &Entity<ProjectStore>,
        to: ThreadId,
        copied: &CopiedAttachments,
        cx: &mut Context<Self>,
    ) -> Option<Task<anyhow::Result<CopiedAttachments>>> {
        if let Some(arrived) = self.wait_for_arrivals(cx) {
            return Some(cx.background_spawn(async move {
                arrived.await.context("an attachment didn't arrive")?;
                Ok(CopiedAttachments::default())
            }));
        }
        let mut images: Vec<AttachmentId> = Vec::new();
        let mut files: Vec<PathBuf> = Vec::new();
        for chip in self.composer.read(cx).chips() {
            match self.mentions.get(&chip.id) {
                Some(Mention::Image(id))
                    if !copied.images.contains_key(id) && !images.contains(id) =>
                {
                    images.push(id.clone())
                }
                Some(Mention::Path(path))
                    if is_uploaded_to(path, self.thread_id)
                        && !copied.files.contains_key(path)
                        && !files.contains(path) =>
                {
                    files.push(path.clone())
                }
                _ => {}
            }
        }
        if images.is_empty() && files.is_empty() {
            return None;
        }
        let source = self.client.clone();
        let from = self.thread_id;
        let machine = store.read(cx).machine();
        let target = Machines::global(cx).read(cx).client(machine, cx);
        Some(cx.spawn(async move |_, cx| {
            let target = target.context("its machine is gone")?;
            let mut copied = CopiedAttachments::default();
            for id in images {
                let copy = copy_image(&source, from, &target, to, id.clone(), cx)
                    .await
                    .context("copying an image to it")?;
                copied.images.insert(id, copy);
            }
            for path in files {
                let copy = copy_file(&source, from, &target, to, path.clone(), cx)
                    .await
                    .with_context(|| format!("copying {} to it", file_name(&path)))?;
                copied.files.insert(path, copy);
            }
            Ok(copied)
        }))
    }

    /// How many messages the user sent here, one not fetched yet counting too.
    fn sent_count(&self, cx: &App) -> usize {
        self.thread
            .read(cx)
            .entries()
            .iter()
            .filter(|entry| matches!(entry, Entry::UserMessage(_) | Entry::Unloaded))
            .count()
    }
}

/// Whether the path looks like one of the files sent to `thread` (`Attachments::add_file`):
/// `…/attachments/<thread>/files/<hash>/<name>`. Its server knows for sure; this spares asking
/// it about the user's own files.
fn is_uploaded_to(path: &Path, thread: ThreadId) -> bool {
    let thread = thread.0.to_string();
    let mut folders = path
        .components()
        .rev()
        .skip(2)
        .map(|component| component.as_os_str());
    folders.next() == Some(OsStr::new("files"))
        && folders.next() == Some(OsStr::new(&thread))
        && folders.next() == Some(OsStr::new("attachments"))
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Copies a file sent to thread `from` on `source`'s machine to thread `to` on `target`'s, and
/// gives where it's kept there; `None` if it isn't one.
async fn copy_file(
    source: &Entity<ServerClient>,
    from: ThreadId,
    target: &Entity<ServerClient>,
    to: ThreadId,
    path: PathBuf,
    cx: &mut gpui::AsyncApp,
) -> anyhow::Result<Option<PathBuf>> {
    let name = file_name(&path);
    let response = source
        .read_with(cx, |client, _| {
            client.request(Request::ReadUploadedFile {
                thread_id: from,
                path,
            })
        })
        .await?;
    let data = match response {
        Response::UploadedFileData(Some(data)) => data,
        Response::UploadedFileData(None) => return Ok(None),
        response => anyhow::bail!("unexpected response: {response:?}"),
    };
    let response = target
        .read_with(cx, |client, _| {
            client.request(Request::UploadFile {
                thread_id: to,
                name,
                data,
            })
        })
        .await?;
    match response {
        Response::UploadedFile(path) => Ok(Some(path)),
        response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
    }
}
