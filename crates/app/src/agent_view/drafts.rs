//! Composer drafts: what the composer holds, carried to a thread made in its place, and its
//! unsent text kept on the server as it's typed.

use std::time::Duration;

use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::Entry;
use agentz_protocol::{PromptPart, Request, Response};
use collections::{HashMap, HashSet};
use gpui::{App, Context, Entity, Task};
use projects::{ThreadId, UnsentMention};
use text_input::ChipId;
use util::ResultExt as _;

use crate::image_markup::Mark;
use crate::machines::{MachineId, Machines};
use crate::mention_menu::Mention;
use crate::server_client::ServerClient;

use super::AgentView;

/// How long typing pauses before what's typed is kept on the server.
pub(super) const UNSENT_TEXT_SAVE_DELAY: Duration = Duration::from_millis(500);

impl AgentView {
    /// A plain draft with nothing typed, which New Thread opens again rather than making
    /// another, as t3code does.
    pub(crate) fn is_untouched_draft(&self, cx: &App) -> bool {
        self.is_draft(cx) && self.typed_draft(cx).text.is_none() && self.replacing.is_none()
    }

    /// A new thread nothing has been sent in yet (t3code's draft thread).
    pub(crate) fn is_draft(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(|thread| thread.is_draft)
            && !self
                .thread
                .read(cx)
                .entries()
                .iter()
                // An entry not fetched yet is a conversation too.
                .any(|entry| matches!(entry, Entry::UserMessage(_) | Entry::Unloaded))
    }

    /// Copies the composer's images to `thread` on `machine`, made in this one's place, and
    /// gives each copy's id by the image's here.
    pub(super) fn copy_composer_images(
        &self,
        machine: MachineId,
        thread: ThreadId,
        cx: &mut Context<Self>,
    ) -> Task<HashMap<AttachmentId, AttachmentId>> {
        let images: HashSet<AttachmentId> = self
            .composer
            .read(cx)
            .chips()
            .iter()
            .filter_map(|chip| match self.mentions.get(&chip.id) {
                Some(Mention::Image(id)) => Some(id.clone()),
                _ => None,
            })
            .collect();
        let source = self.client.clone();
        let from = self.thread_id;
        let target = Machines::global(cx).read(cx).client(machine, cx);
        cx.spawn(async move |_, cx| {
            let mut copied = HashMap::default();
            let Some(target) = target else {
                return copied;
            };
            for id in images {
                match copy_image(&source, from, &target, thread, id.clone(), cx).await {
                    Ok(copy) => {
                        copied.insert(id, copy);
                    }
                    Err(error) => {
                        log::error!("couldn't copy an image to the new thread: {error:#}")
                    }
                }
            }
            copied
        })
    }

    /// The composer's message and marks for the thread made in this one's place on `machine`:
    /// its images as their `copied` ones there, its files and threads, on another machine,
    /// as their text, and its secrets as their names.
    pub(super) fn carried_draft(
        &self,
        machine: MachineId,
        copied: &HashMap<AttachmentId, AttachmentId>,
        cx: &App,
    ) -> ComposerDraft {
        let same_machine = machine == self.client.read(cx).machine();
        self.draft_for(same_machine, Some(copied), cx)
    }

    /// The composer's message and marks for another thread, whose images are the `copied`
    /// ones, or for this one, as it is.
    fn draft_for(
        &self,
        same_machine: bool,
        copied: Option<&HashMap<AttachmentId, AttachmentId>>,
        cx: &App,
    ) -> ComposerDraft {
        let composer = self.composer.read(cx);
        let text = composer.text();
        let mut draft = ComposerDraft::default();
        let mut index = 0;
        for chip in composer.chips() {
            if chip.range.start > index {
                draft
                    .prompt
                    .push(PromptPart::Text(text[index..chip.range.start].to_string()));
            }
            index = chip.range.end;
            let part = match self.mentions.get(&chip.id) {
                Some(Mention::Image(id)) => {
                    let copy = match copied {
                        Some(copied) => copied.get(id),
                        None => Some(id),
                    };
                    let Some(copy) = copy else {
                        continue;
                    };
                    if let Some(marked) = self.marked_chips.get(&chip.id) {
                        draft.marks.push((copy.clone(), marked.marks.clone()));
                    }
                    PromptPart::Image(copy.clone())
                }
                Some(Mention::Path(_) | Mention::Thread(_)) if !same_machine => {
                    PromptPart::Text(chip.copy_text.to_string())
                }
                // Its file is this thread's, which goes once the new one takes its place.
                Some(Mention::Secret { .. }) if copied.is_some() => {
                    PromptPart::Text(chip.copy_text.to_string())
                }
                Some(mention) => mention.prompt_part(),
                // Still uploading here, so there's nothing to carry yet.
                None if self.uploads.contains_key(&chip.id) => continue,
                None => PromptPart::Text(chip.copy_text.to_string()),
            };
            draft.prompt.push(part);
        }
        if index < text.len() {
            draft
                .prompt
                .push(PromptPart::Text(text[index..].to_string()));
        }
        draft
    }

    /// The composer's message for another view of the thread made now, once typed in here. The
    /// two have the same from then on, so what changes in this one after (a dictation's last
    /// words, or its message sent) goes to the other ([`Self::share_draft`]).
    pub(crate) fn composer_draft(&mut self, cx: &App) -> Option<ComposerDraft> {
        self.shared_prompt = self.composer_prompt(cx);
        let draft = self.draft_for(true, None, cx);
        (!draft.prompt.is_empty()).then_some(draft)
    }

    /// Whether the composer changed since another view of the thread last had the same.
    fn is_draft_changed(&self, cx: &App) -> bool {
        self.composer_prompt(cx) != self.shared_prompt
    }

    /// Gives `other`, a view of the same thread, what was typed here since the two last had
    /// the same, as the user goes from this one to it. Where both changed, as when a dictation
    /// ended in the one out of sight, each keeps its own.
    pub(crate) fn share_draft(&mut self, other: &Entity<Self>, cx: &mut Context<Self>) {
        if !self.is_draft_changed(cx) || other.read(cx).is_draft_changed(cx) {
            return;
        }
        let draft = self.draft_for(true, None, cx);
        self.shared_prompt = self.composer_prompt(cx);
        other.update(cx, |other, cx| other.take_draft(draft, cx));
    }

    /// Takes what another view of the thread held.
    pub(crate) fn take_draft(&mut self, draft: ComposerDraft, cx: &mut Context<Self>) {
        self.set_composer_draft(draft, cx);
        self.shared_prompt = self.composer_prompt(cx);
    }

    /// What the composer would send now, mentions included.
    #[cfg(test)]
    pub(crate) fn composer_prompt_for_test(&self, cx: &App) -> Vec<agentz_protocol::PromptPart> {
        self.composer_prompt(cx)
    }

    /// What was typed in a thread this one replaced, with its chips and their marks.
    pub(crate) fn set_composer_draft(&mut self, draft: ComposerDraft, cx: &mut Context<Self>) {
        if let Some(screen) = draft.screen {
            if let Some(git) = screen.git
                && self.draft_git.is_none()
            {
                self.draft_git = Some(git);
                // Not asked for again.
                self._draft_git_load = Some(Task::ready(()));
            }
            self.is_inspector_open = screen.is_inspector_open;
            self.is_inspector_floating = screen.is_inspector_floating;
            self.pending_model_choices = screen.pending_model_choices;
            if let Some(menu) = screen.open_model_menu {
                // Opened as the chip is first laid out, not after: deferred to the next
                // frame, the picker vanished for the frame between.
                *self.pending_picker_restore.borrow_mut() = menu.restore;
                self.model_menu.show_on_first_layout(menu.trigger_bounds);
            }
            cx.notify();
        }
        self.restore_prompt(&draft.prompt, cx);
        if draft.marks.is_empty() {
            return;
        }
        let images: Vec<(ChipId, AttachmentId)> = self
            .composer
            .read(cx)
            .chips()
            .iter()
            .filter_map(|chip| match self.mentions.get(&chip.id) {
                Some(Mention::Image(id)) => Some((chip.id, id.clone())),
                _ => None,
            })
            .collect();
        for (chip, id) in images {
            if let Some((_, marks)) = draft.marks.iter().find(|(marked, _)| *marked == id) {
                self.apply_marks(chip, id, marks.clone(), cx);
            }
        }
    }

    /// What's typed: the text with each chip as what copying it gives, and what the chips
    /// mention.
    fn typed_draft(&self, cx: &App) -> UnsentDraft {
        let composer = self.composer.read(cx);
        let content = composer.text();
        let mut text = String::new();
        let mut mentions = Vec::new();
        let mut index = 0;
        for chip in composer.chips() {
            text.push_str(&content[index..chip.range.start]);
            let start = text.len();
            text.push_str(&chip.copy_text);
            if let Some(target) = self.mentions.get(&chip.id).and_then(Mention::target) {
                mentions.push(UnsentMention {
                    range: start..text.len(),
                    target,
                });
            }
            index = chip.range.end;
        }
        text.push_str(&content[index..]);
        if text.trim().is_empty() {
            return UnsentDraft::default();
        }
        UnsentDraft {
            text: Some(text),
            mentions,
        }
    }

    /// Keeps what's typed on the thread's machine once typing pauses, so it's there after the
    /// user leaves the thread or quits, as t3code keeps composer drafts. Emptied, as sending
    /// does, it's saved at once.
    pub(super) fn save_unsent_text(&mut self, cx: &mut Context<Self>) {
        let draft = self.typed_draft(cx);
        if draft == self.saved_unsent {
            self._save_unsent_text = Task::ready(());
            return;
        }
        if draft.text.is_none() {
            self.save_unsent_text_now(cx);
            return;
        }
        self._save_unsent_text = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNSENT_TEXT_SAVE_DELAY).await;
            this.update(cx, |this, cx| this.save_unsent_text_now(cx))
                .log_err();
        });
    }

    pub(crate) fn save_unsent_text_now(&mut self, cx: &mut App) {
        self._save_unsent_text = Task::ready(());
        let draft = self.typed_draft(cx);
        if draft == self.saved_unsent {
            return;
        }
        self.saved_unsent = draft.clone();
        self.store
            .read(cx)
            .set_unsent_text(self.thread_id, draft.text, draft.mentions, cx);
    }

    /// Empties the composer when its text was discarded elsewhere, such as from the sidebar.
    pub(super) fn follow_discarded_unsent_text(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.store.read(cx).thread(self.thread_id) else {
            return;
        };
        let current = thread.unsent_text.clone();
        if current == self.observed_unsent_text {
            return;
        }
        // Only a change from what was seen counts: a save of this view's own may not be back.
        self.observed_unsent_text = current.clone();
        if current.is_none() && self.saved_unsent.text.is_some() {
            self.saved_unsent = UnsentDraft::default();
            self._save_unsent_text = Task::ready(());
            self.composer
                .update(cx, |composer, cx| composer.set_text("", cx));
        }
    }

    /// What the composer holds, for a restart to carry to the next launch
    /// (`updates/carried_drafts.rs`).
    pub(crate) fn draft_to_carry(&self, cx: &App) -> Option<crate::updates::CarriedDraft> {
        let draft = self.typed_draft(cx);
        Some(crate::updates::CarriedDraft {
            machine: self.store.read(cx).machine().slug(),
            thread: self.thread_id.0,
            text: draft.text?,
            mentions: draft.mentions,
        })
    }

    /// Forgets the composer's text without saving it, for a thread that's going away.
    pub(super) fn forget_unsent_text(&mut self, cx: &App) {
        self._save_unsent_text = Task::ready(());
        self.saved_unsent = self.typed_draft(cx);
    }
}

/// What a new thread's composer held, for the thread made in its place
/// ([`AgentViewEvent::Replaced`]): its message, with images copied to that thread, and the
/// marks still to be drawn on them.
#[derive(Clone, Debug, Default)]
pub struct ComposerDraft {
    pub(super) prompt: Vec<PromptPart>,
    pub(super) marks: Vec<(AttachmentId, Vec<Mark>)>,
    /// How the new thread screen was laid out, so the thread made in its place shows the same
    /// screen at once.
    pub(super) screen: Option<NewThreadScreen>,
}

/// What the new thread screen had loaded or was set to, beyond the composer.
#[derive(Clone, Debug)]
pub(super) struct NewThreadScreen {
    /// The project's repository, for the checkout picker, when the new thread is in the same
    /// project: otherwise its picker would show the checkout alone until it's read again.
    pub(super) git: Option<agentz_protocol::workspace::ProjectGit>,
    pub(super) is_inspector_open: bool,
    pub(super) is_inspector_floating: bool,
    /// The model picker stays open across the pick that made the draft again.
    pub(super) open_model_menu: Option<OpenModelMenu>,
    /// The model and effort just picked for the replacement draft, shown until its session
    /// reports live options.
    pub(super) pending_model_choices: Option<(
        agentz_protocol::agents::AgentId,
        Option<agentz_protocol::accounts::AccountId>,
        projects::ConfigValueChoices,
    )>,
}

/// The model picker, open on the draft a pick made again.
#[derive(Clone, Debug)]
pub(super) struct OpenModelMenu {
    /// Where its chip was: the new view's chip is in the same place, but has no bounds until
    /// it's drawn, and the picker is drawn in that first frame too.
    pub(super) trigger_bounds: Option<gpui::Bounds<gpui::Pixels>>,
    /// The picker's search text, active tab, highlight and scroll from before replacement.
    pub(super) restore: Option<crate::model_picker::PickerSnapshot>,
}

#[cfg(test)]
impl ComposerDraft {
    pub(crate) fn text(text: &str) -> Self {
        Self {
            prompt: PromptPart::text(text),
            marks: Vec::new(),
            screen: None,
        }
    }
}

/// Copies an image kept for thread `from` on `source`'s machine to thread `to` on `target`'s,
/// and gives the copy's id.
pub(super) async fn copy_image(
    source: &Entity<ServerClient>,
    from: ThreadId,
    target: &Entity<ServerClient>,
    to: ThreadId,
    id: AttachmentId,
    cx: &mut gpui::AsyncApp,
) -> anyhow::Result<AttachmentId> {
    let response = source
        .read_with(cx, |client, _| {
            client.request(Request::Attachment {
                thread_id: from,
                id,
                thumbnail: false,
            })
        })
        .await?;
    let Response::AttachmentData(data) = response else {
        anyhow::bail!("unexpected response: {response:?}");
    };
    let response = target
        .read_with(cx, |client, _| {
            client.request(Request::AddAttachment {
                thread_id: to,
                mime_type: data.mime_type,
                data: data.data,
            })
        })
        .await?;
    match response {
        Response::Attachment(id) => Ok(id),
        response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
    }
}

/// What's typed in a composer, as a thread keeps it ([`projects::Thread::unsent_text`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct UnsentDraft {
    pub(super) text: Option<String>,
    pub(super) mentions: Vec<UnsentMention>,
}

/// A composer draft as a message, its mentions in place of their `@name`.
pub(super) fn unsent_prompt(text: &str, mentions: &[UnsentMention]) -> Vec<PromptPart> {
    let mut prompt = Vec::new();
    let mut index = 0;
    for mention in mentions {
        let Some(part) = Mention::from_target(&mention.target).map(|mention| mention.prompt_part())
        else {
            continue;
        };
        if mention.range.start < index || text.get(mention.range.clone()).is_none() {
            continue;
        }
        if mention.range.start > index {
            prompt.push(PromptPart::Text(
                text[index..mention.range.start].to_string(),
            ));
        }
        prompt.push(part);
        index = mention.range.end;
    }
    if index < text.len() {
        prompt.push(PromptPart::Text(text[index..].to_string()));
    }
    prompt
}
