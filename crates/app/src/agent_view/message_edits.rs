//! Edit from Here (`design/planned-ui`, topics 7 to 10, t3code's "Edit from here"): one of the
//! user's sent messages goes back in the composer under an editing chip, with what sending
//! replaces dimmed, and a box to put back the files changed since. Once sent, a divider marks
//! where the replaced part was, and opens to it, dimmed and read-only.

use agentz_protocol::PromptPart;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{EditMark, Entry, replaced_message_count, without_handoff};
use gpui::{AnyElement, App, Context, Entity, Focusable, Subscription, Task, Window};
use markdown::{Markdown, MarkdownElement};
use projects::ThreadId;
use ui::{Checkbox, ToggleState, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::controls::fold_arrow;
use crate::theme_colors::words_on_tint;
use crate::thread_entity::Delivery;
use crate::times::format_moment;

use super::AgentView;
use super::divider_line::{divider_line, divider_words, opens_on_click};
use super::drafts::ComposerDraft;
use super::messages::user_message_background;
use super::rendered_markdown::{chat_style, reply_style};
use super::timeline::Row;

/// Zed's edit overlay covers what editing replaces with the panel's color at 80%.
const EDIT_BACKDROP_OPACITY: f32 = 0.8;
/// How the replaced messages show under an opened divider: dimmed, as they no longer count.
const REPLACED_OPACITY: f32 = 0.4;

/// The user's message being edited in the composer.
pub(super) struct EditingMessage {
    pub(super) entry: usize,
    /// What the composer held before, given back once the edit is sent, cancelled or gone. The
    /// thread's unsent text stays this meanwhile.
    draft: ComposerDraft,
    /// The message as it came to the composer, to tell whether it was rewritten.
    original: Vec<PromptPart>,
    /// The files changed since the message, which sending can put back.
    changed_files: Vec<String>,
    put_files_back: bool,
    files_shown: bool,
    sending: Option<Task<()>>,
    _changes_load: Task<()>,
}

/// What an edit replaced, read when its divider is opened.
pub(super) struct ReplacedMessages {
    /// Each message once read: whether it's the user's, and its text.
    messages: Option<Vec<(bool, Entity<Markdown>)>>,
    _load: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl AgentView {
    /// Whether the message at `index` offers Edit from Here: one of the user's own, or one of
    /// theirs an agent rewrote, between turns, where Fork is offered (not in a subthread or
    /// subchat), or one that didn't get through, in an archived thread too: its message box is
    /// there to take it.
    pub(super) fn can_edit_message(&self, index: usize, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        if thread.pending_at(index).is_some() {
            return self.takes_messages(cx) && thread.delivery(index) == Some(Delivery::NotSent);
        }
        self.can_fork(cx)
            && !self.is_archived
            && self.takes_messages(cx)
            && self.client.read(cx).is_online()
            && !thread.is_working()
            && thread.is_users_to_edit(index)
    }

    /// What the pencil of the message at `index` is called, where it offers one: a message that
    /// didn't get through goes back in the composer, with nothing after it to give way.
    pub(super) fn edit_label(&self, index: usize, cx: &App) -> Option<&'static str> {
        self.can_edit_message(index, cx).then(|| {
            if self.thread.read(cx).pending_at(index).is_some() {
                "Edit"
            } else {
                "Edit from Here"
            }
        })
    }

    /// Puts the message at `index` in the composer to edit, keeping what was typed for a
    /// cancel, and asks which files changed since it.
    pub(super) fn edit_message(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_message(index, cx) {
            return;
        }
        if let Some(unsent) = self.thread.read(cx).pending_at(index) {
            self.take_back_unsent(unsent, window, cx);
            return;
        }
        let Some(Entry::UserMessage(text)) = self.thread.read(cx).entries().get(index).cloned()
        else {
            return;
        };
        // One on its way would leave its answer to the edit begun here.
        if self.is_sending_edit() {
            return;
        }
        // Set aside now, its chip would come back as words.
        if self.has_pending_uploads(cx) {
            self.continue_error =
                Some("An attachment is still on its way. Edit the message once it's there.".into());
            cx.notify();
            return;
        }
        let draft = match self.editing.take() {
            Some(editing) => editing.draft,
            None => {
                self.save_unsent_text_now(cx);
                self.held_draft(cx)
            }
        };
        self.restore_prompt(&message_prompt(&text), cx);
        let original = self.composer_prompt(cx);
        let thread_id = self.thread_id;
        let changes = self.store.update(cx, |store, cx| {
            store.changes_since_message(thread_id, index, cx)
        });
        let changes_load = cx.spawn(async move |this, cx| {
            let Some(files) = changes.await.log_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                if let Some(editing) = this.editing.as_mut().filter(|e| e.entry == index) {
                    editing.changed_files = files;
                    cx.notify();
                }
            })
            .log_err();
        });
        self.editing = Some(EditingMessage {
            entry: index,
            draft,
            original,
            changed_files: Vec::new(),
            put_files_back: false,
            files_shown: false,
            sending: None,
            _changes_load: changes_load,
        });
        self.continue_error = None;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Gives the composer back a message that didn't get through, before what's typed there:
    /// it leaves the conversation, where it would otherwise wait to be sent for good. While a
    /// sent message is being edited, it waits behind that with what was typed before.
    pub(super) fn take_back_unsent(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let taken = self
            .thread
            .update(cx, |thread, cx| thread.take_back_unsent(id, cx));
        let Some(prompt) = taken else {
            return;
        };
        let taken = ComposerDraft {
            prompt,
            ..Default::default()
        };
        self.put_back_before(taken, cx);
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Leaves the edit, giving the composer back what was typed before. Whether there was one.
    pub(super) fn cancel_edit(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(editing) = self.editing.take() else {
            return false;
        };
        self.composer
            .update(cx, |composer, _| composer.set_locked(false));
        self.restore_draft(&editing.draft, cx);
        cx.notify();
        true
    }

    /// Ends an edit whose message is gone, as when another client's edit replaced it, giving
    /// the composer back what was typed before. A rewritten message stays there if nothing was,
    /// and otherwise goes, which is said. One being sent here cuts the thread at its message
    /// too, and ends with its answer.
    pub(super) fn drop_stale_edit(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &self.editing else {
            return;
        };
        if editing.sending.is_some()
            || matches!(
                self.thread.read(cx).entries().get(editing.entry),
                Some(Entry::UserMessage(_))
            )
        {
            return;
        }
        let is_rewritten = self.composer_prompt(cx) != editing.original;
        if is_rewritten && editing.draft.prompt.is_empty() {
            self.editing = None;
            self.save_unsent_text(cx);
            cx.notify();
            return;
        }
        self.cancel_edit(cx);
        if is_rewritten {
            self.continue_error = Some(
                "The message you were editing is no longer in the thread, so your changes to it \
                 weren't kept."
                    .into(),
            );
        }
    }

    /// Whether an edit is on its way, whose text the composer keeps, unchanged, until it's sent.
    pub(super) fn is_sending_edit(&self) -> bool {
        self.editing
            .as_ref()
            .is_some_and(|editing| editing.sending.is_some())
    }

    /// What was typed before the edit, while there's one.
    pub(super) fn draft_behind_edit(&mut self) -> Option<&mut ComposerDraft> {
        self.editing.as_mut().map(|editing| &mut editing.draft)
    }

    /// Sends the edited message in place of the one being edited, with the files put back
    /// first if the box is ticked. Once it's sent, the composer has what was typed before again;
    /// nothing is typed in it until then.
    pub(super) fn send_edit(&mut self, prompt: Vec<PromptPart>, cx: &mut Context<Self>) {
        let Some(editing) = &self.editing else {
            return;
        };
        if editing.sending.is_some() {
            return;
        }
        let entry = editing.entry;
        let put_files_back = editing.put_files_back && !editing.changed_files.is_empty();
        let thread_id = self.thread_id;
        let sent = self.store.update(cx, |store, cx| {
            store.edit_message(thread_id, entry, prompt, put_files_back, cx)
        });
        let sending = cx.spawn(async move |this, cx| {
            let result = sent.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.cancel_edit(cx);
                        this.list_state.scroll_to_end();
                    }
                    Err(error) => {
                        log::error!("couldn't edit the message: {error:#}");
                        if let Some(editing) = this.editing.as_mut() {
                            editing.sending = None;
                        }
                        this.composer
                            .update(cx, |composer, _| composer.set_locked(false));
                        this.drop_stale_edit(cx);
                        this.continue_error =
                            Some(format!("Couldn't edit the message: {error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        });
        if let Some(editing) = self.editing.as_mut() {
            editing.sending = Some(sending);
        }
        self.composer
            .update(cx, |composer, _| composer.set_locked(true));
        cx.notify();
    }

    /// Whether a conversation row is part of what the edit replaces: the edited message and
    /// everything after it.
    pub(super) fn is_replaced_by_edit(&self, row: &Row, cx: &App) -> bool {
        let Some(edited) = self.editing.as_ref().map(|editing| editing.entry) else {
            return false;
        };
        match row {
            Row::Entry(index) => *index >= edited,
            // A turn's head and runs start after their message.
            Row::TurnHead(head) => head.start > edited,
            Row::Group(group) => group.entries.start > edited,
            // A turn's ending and an agent update sit after the turn's last entry.
            Row::TurnEnd(record) => self
                .thread
                .read(cx)
                .state
                .finished_turns
                .get(*record)
                .is_some_and(|turn| turn.entries_end > edited),
            Row::AgentUpdate(mark) => self
                .thread
                .read(cx)
                .state
                .agent_updates
                .get(*mark)
                .is_some_and(|update| update.entry > edited),
            // A made-skill notice sits where the turn that made it ended.
            Row::MadeSkill(mark) => self
                .thread
                .read(cx)
                .state
                .made_skills
                .get(*mark)
                .is_some_and(|made| made.entry > edited),
            Row::Moved(index) => self
                .synced_moves
                .get(*index)
                .is_some_and(|entries| *entries > edited),
            Row::ModelChange(entry) => *entry > edited,
            // A card stands until its anchor's replaced, as `replace_from` keeps it.
            Row::McpSignIn(card) => self
                .thread
                .read(cx)
                .state
                .mcp_sign_in_cards
                .get(*card)
                .is_none_or(|card| card.entry > edited),
            Row::ReplyFooter(reply) => *reply > edited,
            Row::Head | Row::Older | Row::Thinking | Row::Tail => false,
        }
    }

    /// Zed's edit overlay over a row the edit replaces: the thread's color at 80%, which
    /// takes clicks (a click cancels the edit) but lets the conversation scroll.
    pub(super) fn with_edit_backdrop(
        &self,
        index: usize,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let backdrop = div()
            .id(("edit-backdrop", index))
            .debug_selector(move || format!("edit-backdrop-{index}"))
            .absolute()
            .inset_0()
            .bg(cx
                .theme()
                .colors()
                .editor_background
                .opacity(EDIT_BACKDROP_OPACITY))
            .block_mouse_except_scroll()
            .on_click(cx.listener(|this, _, _, cx| {
                this.cancel_edit(cx);
            }));
        div()
            .relative()
            .child(content)
            .child(backdrop)
            .into_any_element()
    }

    /// Over the composer while editing (topic 8 C, with topic 9 B under it): "Editing your
    /// message from 9:45 AM", what sending replaces, and ×; then, when files changed since the
    /// message, the unticked box to put them back, whose count lists them.
    pub(super) fn render_edit_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editing = self.editing.as_ref()?;
        let thread = self.thread.read(cx);
        let entries = thread.entries();
        if editing.entry >= entries.len() {
            return None;
        }
        let label = match thread.sent_time(editing.entry) {
            Some(time) => format!(
                "Editing your message from {}",
                format_moment(time, crate::clock::now())
            ),
            None => "Editing your message".to_string(),
        };
        let replaces = format!(
            "· replaces {}",
            messages_label(replaced_message_count(&entries[editing.entry..]))
        );
        const TINT: f32 = 0.12;
        let accent = cx.theme().colors().border_focused;
        let words = Color::Custom(words_on_tint(accent, TINT, cx));
        let chip = h_flex()
            .debug_selector(|| "edit-chip".into())
            .w_full()
            .min_w_0()
            .gap_1p5()
            .child(
                h_flex()
                    .flex_none()
                    .h(px(22.))
                    .px_2()
                    .gap_1p5()
                    .rounded_md()
                    .bg(accent.opacity(TINT))
                    .child(
                        Icon::new(IconName::Pencil)
                            .size(IconSize::XSmall)
                            .color(words),
                    )
                    .child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .color(words)
                            .single_line(),
                    ),
            )
            .child(
                div().min_w_0().child(
                    Label::new(replaces)
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder)
                        .truncate(),
                ),
            )
            .child(div().flex_1())
            .child(
                div().debug_selector(|| "cancel-edit".into()).child(
                    IconButton::new("cancel-edit", IconName::Close)
                        .icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::text("Cancel Editing"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cancel_edit(cx);
                        })),
                ),
            );
        let files = &editing.changed_files;
        let put_back = (!files.is_empty()).then(|| {
            let count = match files.len() {
                1 => "1 file".to_string(),
                count => format!("{count} files"),
            };
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .debug_selector(|| "put-files-back".into())
                        .gap_1()
                        .child(
                            div().debug_selector(|| "put-files-back-box".into()).child(
                                Checkbox::new(
                                    "put-files-back-box",
                                    if editing.put_files_back {
                                        ToggleState::Selected
                                    } else {
                                        ToggleState::Unselected
                                    },
                                )
                                .on_click(cx.listener(
                                    |this, state: &ToggleState, _, cx| {
                                        if let Some(editing) = this.editing.as_mut() {
                                            editing.put_files_back =
                                                *state == ToggleState::Selected;
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                        )
                        .child(Label::new("Put back the").size(LabelSize::Small))
                        .child(
                            div()
                                .id("changed-files-count")
                                .debug_selector(|| "changed-files-count".into())
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(editing) = this.editing.as_mut() {
                                        editing.files_shown = !editing.files_shown;
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    Label::new(count)
                                        .size(LabelSize::Small)
                                        .color(Color::Accent),
                                ),
                        )
                        .child(Label::new("changed since").size(LabelSize::Small)),
                )
                .when(editing.files_shown, |this| {
                    this.child(
                        v_flex()
                            .id("changed-files")
                            .debug_selector(|| "changed-files".into())
                            .max_h(px(120.))
                            .overflow_y_scroll()
                            .pl_6()
                            .children(files.iter().map(|file| {
                                Label::new(file.clone())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted)
                                    .buffer_font(cx)
                            })),
                    )
                })
        });
        Some(
            v_flex()
                .w_full()
                .pt_1()
                .px_1()
                .gap_1p5()
                .child(chip)
                .children(put_back)
                .into_any_element(),
        )
    }

    /// Over a message that replaced others (topic 10 B): "Edited · 2 messages replaced"
    /// between two lines, with a chevron; opened, what it replaced, dimmed and read-only.
    pub(super) fn render_edit_divider(
        &self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mark = *self
            .thread
            .read(cx)
            .edit_mark(index)
            .filter(|mark| mark.has_divider())?;
        let replaced = self.replaced_messages.get(&mark.made_at);
        let words = divider_words(
            IconName::Pencil,
            format!("Edited · {} replaced", messages_label(mark.messages)),
        )
        .child(fold_arrow(replaced.is_some()));
        let divider = opens_on_click(
            divider_line(words, cx).pt_3(),
            ("edit-divider", index),
            cx,
            cx.listener(move |this, _, _, cx| this.toggle_replaced(mark, cx)),
        )
        .debug_selector(move || format!("edit-divider-{index}"));
        let messages = replaced
            .and_then(|replaced| replaced.messages.as_ref())
            .map(|messages| {
                v_flex()
                    .debug_selector(move || format!("replaced-messages-{index}"))
                    .w_full()
                    .pt_1()
                    .opacity(REPLACED_OPACITY)
                    .children(messages.iter().map(|(is_user, markdown)| {
                        let clicked = cx.weak_entity();
                        let on_click = move |url: SharedString, _: &mut Window, cx: &mut App| {
                            clicked.update(cx, |this, cx| this.open_link(&url, cx)).ok();
                        };
                        if *is_user {
                            v_flex()
                                .w_full()
                                .px_5()
                                .pt_3()
                                .pb_1()
                                .items_end()
                                .child(
                                    div()
                                        .max_w(relative(0.8))
                                        .px_3()
                                        .py_2()
                                        .rounded_xl()
                                        .bg(user_message_background(cx))
                                        .text_ui(cx)
                                        .child(
                                            MarkdownElement::new(
                                                markdown.clone(),
                                                chat_style(window, cx),
                                            )
                                            .on_url_click(on_click),
                                        ),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .w_full()
                                .px_5()
                                .py_1p5()
                                .text_ui(cx)
                                .child(
                                    MarkdownElement::new(markdown.clone(), reply_style(window, cx))
                                        .on_url_click(on_click),
                                )
                                .into_any_element()
                        }
                    }))
            });
        Some(
            v_flex()
                .w_full()
                .child(divider)
                .children(messages)
                .into_any_element(),
        )
    }

    /// Opens an edit's divider to what it replaced, read from the server the first time, or
    /// closes it.
    fn toggle_replaced(&mut self, mark: EditMark, cx: &mut Context<Self>) {
        self.hold_scroll_for_toggle();
        let index = mark.entry;
        if self.replaced_messages.remove(&mark.made_at).is_none() {
            let thread_id: ThreadId = self.thread_id;
            let entries = self.store.update(cx, |store, cx| {
                store.replaced_entries(thread_id, mark.made_at, cx)
            });
            let load = cx.spawn(async move |this, cx| {
                let Some(entries) = entries.await.log_err() else {
                    return;
                };
                this.update(cx, |this, cx| this.show_replaced(mark, entries, cx))
                    .log_err();
            });
            self.replaced_messages.insert(
                mark.made_at,
                ReplacedMessages {
                    messages: None,
                    _load: load,
                    _subscriptions: Vec::new(),
                },
            );
        }
        self.remeasure_entry(index);
        cx.notify();
    }

    fn show_replaced(&mut self, mark: EditMark, entries: Vec<Entry>, cx: &mut Context<Self>) {
        let Some(replaced) = self.replaced_messages.get_mut(&mark.made_at) else {
            return;
        };
        let index = mark.entry;
        let mut messages = Vec::new();
        let mut subscriptions = Vec::new();
        for entry in entries {
            let (is_user, text) = match entry {
                Entry::UserMessage(text) => (true, without_handoff(&text).to_string()),
                Entry::AgentMessage(text) => (false, text),
                _ => continue,
            };
            if text.trim().is_empty() {
                continue;
            }
            let markdown = cx.new(|cx| Markdown::new(text.into(), None, None, cx));
            // It parses in the background, after its row was measured.
            subscriptions.push(cx.observe(&markdown, move |this, _, _| {
                this.remeasure_entry(index);
            }));
            messages.push((is_user, markdown));
        }
        replaced.messages = Some(messages);
        replaced._subscriptions = subscriptions;
        self.remeasure_entry(index);
        cx.notify();
    }
}

/// "1 message", "2 messages".
fn messages_label(count: usize) -> String {
    match count {
        1 => "1 message".to_string(),
        count => format!("{count} messages"),
    }
}

/// A sent message's markdown as the composer's prompt: its text, with the files, threads,
/// images and secrets it mentions as their chips. Mentions the composer can't bring back whole (another
/// machine's thread, a reply) go back as their `@name`.
pub(super) fn message_prompt(markdown: &str) -> Vec<PromptPart> {
    let text = without_handoff(markdown);
    let mut prompt = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("[@") {
        let Some((name, uri, after)) = mention_link(&rest[start..]) else {
            plain.push_str(&rest[..start + 2]);
            rest = &rest[start + 2..];
            continue;
        };
        plain.push_str(&rest[..start]);
        let part = if let Some(id) = AttachmentId::from_uri(uri) {
            Some(PromptPart::Image(id))
        } else if let Some((name, path)) = agentz_protocol::parse_secret_uri(uri) {
            Some(PromptPart::Secret { name, path })
        } else if uri.starts_with("file://") {
            url::Url::parse(uri)
                .ok()
                .and_then(|url| crate::file_urls::to_path(&url))
                .map(PromptPart::Path)
        } else {
            uri.strip_prefix("agentz://thread/")
                .and_then(|id| id.parse::<u64>().ok())
                .map(|id| PromptPart::Thread(ThreadId(id)))
        };
        match part {
            Some(part) => {
                if !plain.is_empty() {
                    prompt.push(PromptPart::Text(std::mem::take(&mut plain)));
                }
                prompt.push(part);
            }
            None => {
                plain.push('@');
                plain.push_str(name);
            }
        }
        rest = after;
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        prompt.push(PromptPart::Text(plain));
    }
    prompt
}

/// The name and URI of the `[@name](uri)` link `text` starts with, and the text after it.
fn mention_link(text: &str) -> Option<(&str, &str, &str)> {
    let inner = text.strip_prefix("[@")?;
    let name_end = inner.find("](")?;
    let name = &inner[..name_end];
    if name.contains(['\n', '[']) {
        return None;
    }
    let after_name = &inner[name_end + 2..];
    let uri_end = after_name.find(')')?;
    let uri = &after_name[..uri_end];
    if uri.contains(char::is_whitespace) {
        return None;
    }
    Some((name, uri, &after_name[uri_end + 1..]))
}
