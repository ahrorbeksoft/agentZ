//! Composer drafts: what the composer holds, carried to a thread made in its place, and its
//! unsent text kept on the server as it's typed.

use std::ops::Range;
use std::time::Duration;

use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::Entry;
use agentz_protocol::{PromptPart, Request, Response};
use gpui::{App, Context, Entity, Task};
use projects::{ThreadId, UnsentMention};
use text_input::ChipId;
use util::ResultExt as _;

use crate::dictation::session::{DictationSession, NewPlace};
use crate::image_markup::Mark;
use crate::machines::{MachineId, ThreadKey};
use crate::mention_menu::Mention;
use crate::server_client::ServerClient;

use super::AgentView;
use super::remaking::CopiedAttachments;

/// How long typing pauses before what's typed is kept on the server.
pub(super) const UNSENT_TEXT_SAVE_DELAY: Duration = Duration::from_millis(500);

impl AgentView {
    /// A plain draft with nothing typed, which New Thread opens again rather than making
    /// another, as t3code does.
    pub(crate) fn is_untouched_draft(&self, cx: &App) -> bool {
        self.is_draft(cx) && !self.has_typed(cx) && self.replacing.is_none()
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

    /// The composer's message and marks for the thread made in this one's place on `machine`:
    /// its images and the files sent for it as their `copied` ones there, its other files and
    /// its threads, on another machine, as their text, and its secrets as their names.
    pub(super) fn carried_draft(
        &self,
        machine: MachineId,
        copied: &CopiedAttachments,
        cx: &App,
    ) -> ComposerDraft {
        let same_machine = machine == self.client.read(cx).machine();
        let composer = self.composer.read(cx);
        let text = composer.text();
        let mut draft = ComposerDraft::default();
        // Where each part is here.
        let mut spans: Vec<Range<usize>> = Vec::new();
        let mut index = 0;
        for chip in composer.chips() {
            if chip.range.start > index {
                draft
                    .prompt
                    .push(PromptPart::Text(text[index..chip.range.start].to_string()));
                spans.push(index..chip.range.start);
            }
            index = chip.range.end;
            let part = match self.mentions.get(&chip.id) {
                Some(Mention::Image(id)) => {
                    // Each was copied before the draft is carried (`remaking.rs`).
                    let Some(copy) = copied.images.get(id) else {
                        continue;
                    };
                    if let Some(marked) = self.marked_chips.get(&chip.id) {
                        draft.marks.push((copy.clone(), marked.marks.clone()));
                    }
                    PromptPart::Image(copy.clone())
                }
                Some(Mention::Path(path)) => match copied.files.get(path).cloned().flatten() {
                    Some(copy) => PromptPart::Path(copy),
                    None if same_machine => PromptPart::Path(path.clone()),
                    None => PromptPart::Text(chip.copy_text.to_string()),
                },
                Some(Mention::Thread(_)) if !same_machine => {
                    PromptPart::Text(chip.copy_text.to_string())
                }
                // Its file is this thread's, which goes once the new one takes its place.
                Some(Mention::Secret { .. }) => PromptPart::Text(chip.copy_text.to_string()),
                Some(mention) => mention.prompt_part(),
                None => PromptPart::Text(chip.copy_text.to_string()),
            };
            draft.prompt.push(part);
            spans.push(chip.range.clone());
        }
        if index < text.len() {
            draft
                .prompt
                .push(PromptPart::Text(text[index..].to_string()));
            spans.push(index..text.len());
        }
        let from = self.thread_key(cx);
        let dictation = DictationSession::global(cx).read(cx);
        draft.dictation = dictation.can_move_from(from).then(|| {
            let place = |offset: usize| {
                let part = spans.partition_point(|span| span.end <= offset);
                let start = spans.get(part).map_or(offset, |span| span.start);
                (part, offset.saturating_sub(start))
            };
            CarriedDictation {
                from,
                words: dictation
                    .words_in(text)
                    .map(|words| (place(words.start), place(words.end))),
            }
        });
        draft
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
            self.has_carried_plan = screen.has_carried_plan;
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
        let starts = self.restore_parts(&draft.prompt, cx);
        if let Some(dictation) = draft.dictation {
            self.go_on_dictating(dictation, &starts, cx);
        }
        self.restore_marks(&draft.marks, cx);
    }

    /// [`Self::set_composer_draft`] for the thread made in another's place, which saves the text
    /// at once, and sends it if Send was pressed meanwhile. Whether the machine has it in the
    /// end: the thread it was typed in is deleted next.
    pub(crate) fn take_over_draft(
        &mut self,
        draft: ComposerDraft,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let send = draft.send;
        self.set_composer_draft(draft, cx);
        let saved = self.save_typed(cx);
        if send {
            self.send_message(cx);
        }
        saved
    }

    /// The composer's message and its images' marks, to put back later.
    pub(super) fn held_draft(&self, cx: &App) -> ComposerDraft {
        let marks = self
            .composer
            .read(cx)
            .chips()
            .iter()
            .filter_map(|chip| {
                let marked = self.marked_chips.get(&chip.id)?;
                Some((marked.original.clone(), marked.marks.clone()))
            })
            .collect();
        ComposerDraft {
            prompt: self.composer_prompt(cx),
            marks,
            ..ComposerDraft::default()
        }
    }

    /// Puts back what [`Self::held_draft`] gave.
    pub(super) fn restore_draft(&mut self, draft: &ComposerDraft, cx: &mut Context<Self>) {
        self.restore_prompt(&draft.prompt, cx);
        self.restore_marks(&draft.marks, cx);
    }

    /// Puts a message that couldn't go back in the composer, before what was typed since.
    pub(super) fn put_back_before(&mut self, draft: ComposerDraft, cx: &mut Context<Self>) {
        // The composer holds a sent message being edited.
        if let Some(behind) = self.draft_behind_edit() {
            let mut prompt = draft.prompt;
            if !behind.prompt.is_empty() {
                prompt.push(PromptPart::Text("\n\n".into()));
                prompt.append(&mut behind.prompt);
            }
            behind.prompt = prompt;
            behind.marks.extend(draft.marks);
            return;
        }
        if !self.has_typed(cx) {
            self.restore_draft(&draft, cx);
            return;
        }
        // Part by part, last first, rather than the whole message set again: attachments
        // on their way to the composer keep their chips.
        let mut parts = draft.prompt;
        parts.push(PromptPart::Text("\n\n".into()));
        for index in (0..parts.len()).rev() {
            if let PromptPart::Text(text) = &parts[index] {
                // A chip brings the space after it.
                let follows_chip = index > 0 && !matches!(parts[index - 1], PromptPart::Text(_));
                let text = if follows_chip {
                    text.strip_prefix(' ').unwrap_or(text)
                } else {
                    text
                };
                self.composer
                    .update(cx, |composer, cx| composer.replace_text(0..0, text, cx));
            } else if let Some((label, icon, preview, mention)) =
                self.mention_chip(&parts[index], cx)
            {
                self.insert_mention(Some(0..0), &label, icon, preview, mention, cx);
            }
        }
        // The cursor goes back to where it's typed.
        self.composer.update(cx, |composer, cx| {
            let end = composer.text().len();
            composer.replace_text(end..end, "", cx)
        });
        self.restore_marks(&draft.marks, cx);
    }

    fn restore_marks(&mut self, marks: &[(AttachmentId, Vec<Mark>)], cx: &mut Context<Self>) {
        if marks.is_empty() {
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
            if let Some((_, marks)) = marks.iter().find(|(marked, _)| *marked == id) {
                self.apply_marks(chip, id, marks.clone(), cx);
            }
        }
    }

    fn go_on_dictating(
        &mut self,
        dictation: CarriedDictation,
        starts: &[usize],
        cx: &mut Context<Self>,
    ) {
        let end = self.composer.read(cx).text().len();
        let offset = |(part, offset): (usize, usize)| {
            starts
                .get(part)
                .map_or(end, |start| end.min(start + offset))
        };
        let place = NewPlace {
            key: self.thread_key(cx),
            view: cx.entity(),
            composer: self.composer.clone(),
            words: dictation
                .words
                .map(|(start, end)| offset(start)..offset(end)),
        };
        DictationSession::move_to(dictation.from, place, cx);
    }

    /// What's typed: the text with each chip as what copying it gives, and what the chips
    /// mention.
    pub(super) fn typed_draft(&self, cx: &App) -> UnsentDraft {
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
    /// While a sent message is being edited the composer holds that, so what was typed before
    /// stays saved.
    pub(super) fn save_unsent_text(&mut self, cx: &mut Context<Self>) {
        if !self.has_unsaved_text(cx) || self.editing.is_some() {
            self._save_unsent_text = Task::ready(());
            return;
        }
        if !self.has_typed(cx) {
            self.save_unsent_text_now(cx);
            return;
        }
        self._save_unsent_text = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNSENT_TEXT_SAVE_DELAY).await;
            this.update(cx, |this, cx| this.save_unsent_text_now(cx))
                .log_err();
        });
    }

    /// Saves what's typed, and counts it as unsaved again if that fails, as when the machine
    /// drops with it on its way: it's saved once the machine is back.
    pub(crate) fn save_unsent_text_now(&mut self, cx: &mut Context<Self>) {
        self.save_typed(cx).detach();
    }

    /// [`Self::save_unsent_text_now`], giving whether the machine has the text in the end.
    fn save_typed(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let Some((before, draft)) = self.take_unsaved_text(cx) else {
            return Task::ready(!self.has_unsaved_text(cx));
        };
        let saved = self.store.read(cx).save_unsent_text(
            self.thread_id,
            draft.text.clone(),
            draft.mentions.clone(),
            cx,
        );
        self.saves_in_flight += 1;
        cx.spawn(async move |this, cx| {
            let is_saved = match saved.await {
                Ok(()) => true,
                Err(error) => {
                    log::error!("couldn't save what's typed: {error:#}");
                    false
                }
            };
            this.update(cx, |this, _| {
                // None are counted once the text was forgotten.
                this.saves_in_flight = this.saves_in_flight.saturating_sub(1);
                if !is_saved && this.saved_unsent == draft {
                    this.saved_unsent = before;
                }
            })
            .ok();
            is_saved
        })
    }

    /// Saves what's typed as the view closes, with no one left to try again.
    pub(super) fn save_unsent_text_on_close(&mut self, cx: &App) {
        if let Some((_, draft)) = self.take_unsaved_text(cx) {
            self.store
                .read(cx)
                .set_unsent_text(self.thread_id, draft.text, draft.mentions, cx);
        }
    }

    /// What was saved before and what's typed now, which counts as saved from here on. `None`
    /// if there's nothing to save, or nowhere to: offline, it stays unsaved.
    fn take_unsaved_text(&mut self, cx: &App) -> Option<(UnsentDraft, UnsentDraft)> {
        self._save_unsent_text = Task::ready(());
        if self.editing.is_some() || !self.client.read(cx).is_online() {
            return None;
        }
        let draft = self.typed_draft(cx);
        if draft == self.saved_unsent {
            return None;
        }
        let before = std::mem::replace(&mut self.saved_unsent, draft.clone());
        Some((before, draft))
    }

    /// Whether the composer holds something.
    pub(super) fn has_typed(&self, cx: &App) -> bool {
        self.typed_draft(cx).text.is_some()
    }

    /// Whether the composer holds something else than the thread's machine was last given.
    pub(super) fn has_unsaved_text(&self, cx: &App) -> bool {
        self.typed_draft(cx) != self.saved_unsent
    }

    /// Whether the composer holds something the thread's machine isn't known to have: unsaved, or
    /// its save not answered yet.
    pub(super) fn has_unkept_text(&self, cx: &App) -> bool {
        self.has_unsaved_text(cx) || self.saves_in_flight > 0 && self.has_typed(cx)
    }

    /// Follows the machine's connection: what couldn't be saved while it was gone is saved once
    /// it's back.
    pub(super) fn save_once_back_online(&mut self, cx: &mut Context<Self>) {
        let is_online = self.client.read(cx).is_online();
        let was_online = std::mem::replace(&mut self.was_online, is_online);
        if is_online && !was_online {
            self.save_unsent_text(cx);
        }
    }

    /// Empties the composer as the user discards the thread's draft in this app. What was typed
    /// last goes too, though its save hasn't gone out: the machine's word alone can't tell it
    /// from text typed after a message was sent from another device.
    pub(super) fn discard_unsent_text(&mut self, cx: &mut Context<Self>) {
        self._save_unsent_text = Task::ready(());
        self.saved_unsent = UnsentDraft::default();
        if let Some(behind) = self.draft_behind_edit() {
            *behind = ComposerDraft::default();
            return;
        }
        self.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
    }

    /// Empties the composer when its text was discarded elsewhere, such as on another device.
    pub(super) fn follow_discarded_unsent_text(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.store.read(cx).thread(self.thread_id) else {
            return;
        };
        let thread = thread.clone();
        let current = thread.unsent_text.clone();
        if current == self.observed_unsent_text {
            return;
        }
        // Only a change from what was seen counts: a save of this view's own may not be back.
        let before = std::mem::replace(&mut self.observed_unsent_text, current);
        if self.observed_unsent_text.is_some() {
            // Words typed where a thread moved from come after it was opened here, and what's
            // typed next would replace them.
            let came = UnsentDraft {
                text: self.observed_unsent_text.clone(),
                mentions: thread.unsent_mentions.clone(),
            };
            let takes_them = !thread.moves.is_empty()
                && before == self.saved_unsent.text
                && came.text != self.saved_unsent.text
                && self.editing.is_none()
                && self.saves_in_flight == 0
                && !self.has_unsaved_text(cx);
            if takes_them {
                let prompt =
                    unsent_prompt(came.text.as_deref().unwrap_or_default(), &came.mentions);
                self.restore_prompt(&prompt, cx);
                self.saved_unsent = came;
            }
            return;
        }
        if self.saved_unsent.text.is_none() {
            return;
        }
        let was_saved_here = before == self.saved_unsent.text;
        if self.editing.is_some() {
            if was_saved_here {
                self.discard_unsent_text(cx);
            }
            return;
        }
        if was_saved_here && !self.has_unsaved_text(cx) {
            self.discard_unsent_text(cx);
        } else {
            self.saved_unsent = UnsentDraft::default();
            // What went is another's: a message sent from another device, or the one sent here
            // before this one was typed. This composer's text stays, and is kept again.
            self.save_unsent_text(cx);
        }
    }

    pub(crate) fn is_composer_of(&self, machine: &str, thread: ThreadId, cx: &App) -> bool {
        self.thread_id == thread && self.store.read(cx).machine().slug() == machine
    }

    /// What the composer holds and its machine doesn't have, for a restart to carry to the
    /// next launch (`updates/carried_drafts.rs`).
    pub(crate) fn draft_to_carry(&self, cx: &App) -> Option<crate::updates::CarriedDraft> {
        // A sent message being edited: the thread's draft is saved.
        if self.editing.is_some() {
            return None;
        }
        let draft = self.typed_draft(cx);
        let text = draft.text?;
        let store = self.store.read(cx);
        let is_kept = store.thread(self.thread_id).is_some_and(|thread| {
            thread.unsent_text.as_deref() == Some(text.as_str())
                && thread.unsent_mentions == draft.mentions
        });
        (!is_kept).then(|| crate::updates::CarriedDraft {
            machine: store.machine().slug(),
            thread: self.thread_id.0,
            text,
            mentions: draft.mentions,
            machine_had: store
                .thread(self.thread_id)
                .and_then(|thread| thread.unsent_text.clone()),
            carried_at: crate::updates::carried_now(),
        })
    }

    /// Forgets the composer's text without saving it, for a thread that's going away.
    pub(super) fn forget_unsent_text(&mut self, cx: &App) {
        self._save_unsent_text = Task::ready(());
        self.saves_in_flight = 0;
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
    /// Send was pressed while the thread was being made.
    pub(super) send: bool,
    /// The dictation that goes on in the new thread.
    pub(super) dictation: Option<CarriedDictation>,
}

/// A dictation into the new thread, for the one made in its place to go on with.
#[derive(Clone, Debug)]
pub(super) struct CarriedDictation {
    from: ThreadKey,
    /// Where its words start and end, each as a part of the prompt and an offset in its text:
    /// mentions can read differently in the other thread. None once the user edited them.
    words: Option<((usize, usize), (usize, usize))>,
}

/// What the new thread screen had loaded or was set to, beyond the composer.
#[derive(Clone, Debug)]
pub(super) struct NewThreadScreen {
    /// The project's repository, for the checkout picker, when the new thread is in the same
    /// project: otherwise its picker would show the checkout alone until it's read again.
    pub(super) git: Option<agentz_protocol::workspace::ProjectGit>,
    /// Its new worktree or pasture was planned in another project or on another machine.
    pub(super) has_carried_plan: bool,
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
            send: false,
            dictation: None,
        }
    }
}

/// Copies an image kept for thread `from` on `source`'s machine to thread `to` on `target`'s,
/// and gives the copy's id. On one machine its server does it: the image, megabytes of it,
/// doesn't come here and go back.
pub(super) async fn copy_image(
    source: &Entity<ServerClient>,
    from: ThreadId,
    target: &Entity<ServerClient>,
    to: ThreadId,
    id: AttachmentId,
    cx: &mut gpui::AsyncApp,
) -> anyhow::Result<AttachmentId> {
    let copy = if source == target {
        Request::CopyAttachment {
            thread_id: to,
            from,
            id,
        }
    } else {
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
        Request::AddAttachment {
            thread_id: to,
            mime_type: data.mime_type,
            data: data.data,
        }
    };
    let response = target
        .read_with(cx, |client, _| client.request(copy))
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
