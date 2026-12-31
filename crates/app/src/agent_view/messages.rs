//! The rows of messages: the user's and the agent's, folded task messages, compactions and
//! mode switches, and copying a message or restoring it into the composer.

use agentz_protocol::PromptPart;
use agentz_protocol::artifacts::ArtifactKind;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{Entry, ModeSwitch, without_handoff};
use gpui::{AnyElement, App, ClipboardItem, Context, Hsla, Window};
use markdown::MarkdownStyle;
use projects::{ThreadCreator, ThreadId};
use text_input::{ChipPreview, CopiedChip};
use ui::{CopyButton, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::artifacts_list::artifact_icon;
use crate::attachment_image::{MessagePiece, message_pieces, with_image_names};
use crate::controls::fold_arrow;
use crate::image_markup::marked_image;
use crate::machines::{MachineId, Machines};
use crate::markdown_text::markdown_text;
use crate::mention_menu::Mention;
use crate::project_switcher::compact_path;

use crate::animated_height::animated_height;
use crate::times::format_moment;

use super::AgentView;
use super::divider_line::{bare_divider_line, divider_words};
use super::rendered_markdown::{chat_style, reply_style};
use super::work_groups::is_work;

/// The part of the column a message of the user's own takes at most, and on a phone, with the
/// space at each side in it.
const BUBBLE_SHARE: f32 = 0.8;
const PHONE_BUBBLE_SHARE: f32 = 0.84;
const PHONE_BUBBLE_PADDING: Pixels = px(13.);

impl AgentView {
    /// Whether the message is a subthread's first, the task its parent sent.
    fn is_task_message(&self, index: usize, cx: &App) -> bool {
        self.is_subthread(cx)
            && self
                .thread
                .read(cx)
                .entries()
                .iter()
                // Not fetched, the first entry is the task.
                .position(|entry| matches!(entry, Entry::UserMessage(_) | Entry::Unloaded))
                == Some(index)
    }

    /// Who sent a message from another thread's agent: a subthread's task comes from its
    /// parent, and messages sent with `agentz_subthread_send` or `agentz_thread_send` name their thread
    /// (t3code's `linkedSender`). The user's own have none.
    pub(super) fn message_sender(&self, index: usize, cx: &App) -> Option<SharedString> {
        if self.is_task_message(index, cx) {
            let title = self.parent_title(cx);
            return Some(if title.is_empty() {
                "Agent".into()
            } else {
                title
            });
        }
        let sender = self.thread.read(cx).prompt_sender(index)?;
        Some(match sender {
            // What it told itself, for after it moved to another folder or machine.
            ThreadCreator::Thread(id) if id == self.thread_id => "Agent".into(),
            ThreadCreator::Thread(id) => self
                .store
                .read(cx)
                .thread(id)
                .map(|thread| SharedString::from(thread.title.clone()))
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| "Agent".into()),
            ThreadCreator::Command => "agentZ CLI".into(),
            ThreadCreator::App(app) => self
                .store
                .read(cx)
                .connected_app(app)
                .map_or_else(|| "Connected app".into(), |name| name.to_string().into()),
            // Its continuation of a turn the restart cut short.
            ThreadCreator::Server => "Server restarted".into(),
        })
    }

    /// A folded message's line: its first, as plain text (t3code's `markdownText`).
    pub(super) fn folded_summary(&self, index: usize, cx: &App) -> SharedString {
        match self.thread.read(cx).entries().get(index) {
            Some(Entry::UserMessage(message)) => markdown_text(without_handoff(message))
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or_default()
                .to_string()
                .into(),
            _ => SharedString::default(),
        }
    }

    /// t3code's folded bubble (`FoldedMessageHeader`) for a message another agent or a
    /// connected app sent: its sender and first line with a chevron, which opens the whole
    /// message under them.
    fn render_folded_bubble(
        &self,
        index: usize,
        sender: SharedString,
        text: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let expanded = self.expanded_messages.contains(&index);
        // Folding, its text stays while it shrinks away.
        let motion_key = message_motion_key(index);
        let shows_body = expanded || self.is_closing(&motion_key);
        let summary = self.folded_summary(index, cx);
        let hover = cx.theme().colors().ghost_element_hover;
        v_flex()
            .debug_selector(move || format!("folded-message-{index}"))
            .min_w_0()
            .max_w(relative(0.8))
            .when(expanded, |bubble| bubble.w(relative(0.8)))
            .rounded_xl()
            .bg(user_message_background(cx))
            .when(!self.is_phone(), |this| this.text_ui(cx))
            .when(self.is_phone(), |this| {
                this.text_size(self.message_text_size())
            })
            .child(
                h_flex()
                    .id(("folded-message-header", index))
                    .debug_selector(move || format!("folded-message-header-{index}"))
                    .w_full()
                    .min_w_0()
                    .px_3()
                    .py_2()
                    .gap_1p5()
                    .when(expanded, |header| header.rounded_t_xl())
                    .when(!expanded, |header| header.rounded_xl())
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_message(index, cx)))
                    .child(
                        Icon::new(match self.thread.read(cx).prompt_sender(index) {
                            Some(ThreadCreator::App(_)) => IconName::Plug,
                            _ => IconName::Thread,
                        })
                        .size(IconSize::Small)
                        .color(Color::Muted),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(relative(0.5))
                            .child(Label::new(sender).color(Color::Muted).truncate()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(summary).truncate()),
                    )
                    .child(fold_arrow(expanded)),
            )
            .child(animated_height(
                ("folded-message-motion", index),
                self.content_motion(&motion_key, expanded),
                div().when(shows_body, |body| {
                    body.child(
                        div()
                            .id(("folded-message-body", index))
                            .debug_selector(move || format!("folded-message-body-{index}"))
                            .px_3()
                            .pb_3()
                            .max_h(px(384.))
                            .overflow_y_scroll()
                            .when_some(self.found_message_scrolls.get(&index), |body, scroll| {
                                body.track_scroll(scroll)
                            })
                            .child(text),
                    )
                }),
            ))
            .into_any_element()
    }

    /// The bubble of a message the user sent, at `index` or to be there once its workspace is
    /// made.
    pub(super) fn user_bubble(&self, index: usize, text: Div, cx: &App) -> Div {
        div()
            .debug_selector(move || format!("user-bubble-{index}"))
            .bg(user_message_background(cx))
            .map(|bubble| {
                if self.is_phone() {
                    bubble
                        .max_w(relative(PHONE_BUBBLE_SHARE))
                        .px(PHONE_BUBBLE_PADDING)
                        .py(px(9.))
                        .rounded_tl(px(16.))
                        .rounded_tr(px(16.))
                        .rounded_br(px(4.))
                        .rounded_bl(px(16.))
                        .text_size(self.message_text_size())
                } else {
                    bubble
                        .max_w(relative(BUBBLE_SHARE))
                        .px_3()
                        .py_2()
                        .rounded_xl()
                        .text_ui(cx)
                }
            })
            .child(text)
    }

    /// The bubble of a message of the user's own, cut if it's long.
    pub(super) fn own_bubble(
        &self,
        index: usize,
        text: Div,
        style: MarkdownStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (share, padding) = self.bubble_sizes(window);
        let text = self.render_own_message(index, text, style, share, padding * 2., window, cx);
        self.user_bubble(index, div().child(text), cx)
    }

    /// The part of the column [`Self::user_bubble`] takes at most, and the space at each side
    /// in it.
    fn bubble_sizes(&self, window: &Window) -> (f32, Pixels) {
        if self.is_phone() {
            (PHONE_BUBBLE_SHARE, PHONE_BUBBLE_PADDING)
        } else {
            // `px_3`.
            (BUBBLE_SHARE, rems(0.75).to_pixels(window.rem_size()))
        }
    }

    pub(super) fn render_entry(
        &self,
        index: usize,
        entry: &Entry,
        is_last: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match entry {
            Entry::UserMessage(_) if self.thread.read(cx).is_task_notice(index) => {
                self.render_task_results(index, cx)
            }
            Entry::UserMessage(_) => {
                let style = self.message_style(chat_style(window, cx), true);
                // Messages from other threads' agents (a subthread's task among them) fold to a
                // line naming who sent them, as t3code folds `attribution: agent`.
                let sender = self.message_sender(index, cx);
                let sent_at = self
                    .thread
                    .read(cx)
                    .sent_time(index)
                    .map(|time| format_moment(time, crate::clock::now()));
                let group = SharedString::from(format!("user-message-{index}"));
                let text =
                    div().children(self.markdown((index, 0), style.clone(), cx).map(|text| {
                        match self.found_message_scrolls.get(&index) {
                            Some(scroll) => text.scroll_handle(scroll.clone()),
                            None => text,
                        }
                    }));
                let bubble = match sender {
                    Some(sender) => self.render_folded_bubble(index, sender, text, cx),
                    None => self
                        .own_bubble(index, text, style, window, cx)
                        .children(self.message_long_press(index, cx))
                        .into_any_element(),
                };
                // t3code's bubble: on the right, soft, at most four fifths wide; its time, Edit
                // from Here and Copy under it on hover.
                let message = v_flex()
                    .id(("user-message", index))
                    .group(group.clone())
                    .when(self.is_phone(), |this| this.py(px(6.)))
                    .when(!self.is_phone(), |this| this.pt_3().pb_1())
                    .px_5()
                    .w_full()
                    .items_end()
                    .gap_1()
                    .child(bubble)
                    .child(
                        h_flex()
                            .h_5()
                            .gap_2()
                            // Touch has no hover to reveal the time and actions under the
                            // bubble (a long press opens the message's sheet); render_not_sent
                            // below stays.
                            .when(!self.is_touch(), |row| {
                                row.child(
                                    h_flex()
                                        .gap_2()
                                        .visible_on_hover(group)
                                        .children(sent_at.map(|time| {
                                            Label::new(time)
                                                .size(LabelSize::XSmall)
                                                .color(Color::Muted)
                                        }))
                                        .when_some(self.edit_label(index, cx), |row, label| {
                                            row.child(
                                                div()
                                                    .debug_selector(move || {
                                                        format!("edit-message-{index}")
                                                    })
                                                    .child(
                                                        IconButton::new(
                                                            ("edit-user-message", index),
                                                            IconName::Pencil,
                                                        )
                                                        .icon_size(IconSize::XSmall)
                                                        .tooltip(Tooltip::text(label))
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.edit_message(index, window, cx)
                                                            },
                                                        )),
                                                    ),
                                            )
                                        })
                                        .child({
                                            let view = cx.weak_entity();
                                            CopyButton::new(("copy-user-message", index), "")
                                                .icon_size(IconSize::XSmall)
                                                .tooltip_label("Copy Message")
                                                .custom_on_click(move |_, cx| {
                                                    view.update(cx, |this, cx| {
                                                        if let Some(Entry::UserMessage(text)) = this
                                                            .thread
                                                            .read(cx)
                                                            .entries()
                                                            .get(index)
                                                        {
                                                            let item = this.copied_message(
                                                                without_handoff(text),
                                                                cx,
                                                            );
                                                            cx.write_to_clipboard(item);
                                                        }
                                                    })
                                                    .log_err();
                                                })
                                        }),
                                )
                            })
                            .children(self.render_not_sent(index, cx))
                            .children(self.render_delivery(index, cx)),
                    );
                let mut dividers: Vec<AnyElement> = self
                    .render_edit_divider(index, window, cx)
                    .into_iter()
                    .collect();
                dividers.extend(self.render_handoff_dividers(index, cx));
                dividers.extend(self.render_model_switch_divider(index, cx));
                if dividers.is_empty() {
                    message.into_any_element()
                } else {
                    v_flex()
                        .w_full()
                        .children(dividers)
                        .child(message)
                        .into_any_element()
                }
            }
            Entry::AgentMessage(text) => {
                let style = self.message_style(reply_style(window, cx), false);
                let footer_follows = self.reply_footer_follows_turn(index);
                let has_footer = self.has_reply_footer(index, cx) && !footer_follows;
                let group = SharedString::from(format!("agent-message-{index}"));
                let pieces = message_pieces(text);
                let has_images = pieces.len() > 1;
                let images: Vec<AttachmentId> = pieces
                    .iter()
                    .filter_map(|piece| match piece {
                        MessagePiece::Images(images) => Some(images.iter().cloned()),
                        MessagePiece::Text(_) => None,
                    })
                    .flatten()
                    .collect();
                // The images show where they are in the text, as thumbnails.
                let mut shown_images = 0;
                let mut content = Vec::new();
                for (part, piece) in pieces.into_iter().enumerate() {
                    match piece {
                        MessagePiece::Text(_) => {
                            content.extend(
                                self.markdown((index, part), style.clone(), cx)
                                    .map(IntoElement::into_any_element),
                            );
                        }
                        MessagePiece::Images(group) => {
                            let shown = shown_images..shown_images + group.len();
                            shown_images = shown.end;
                            content.push(
                                self.render_message_images(index, &images, shown, window, cx)
                                    .into_any_element(),
                            );
                        }
                    }
                }
                let generated = self.render_generated_images(index, text, window, cx);
                v_flex()
                    .debug_selector(move || format!("agent-message-{index}"))
                    .group(group)
                    .w_full()
                    .child(
                        v_flex()
                            .px_5()
                            .py_1p5()
                            .when(has_images, |this| this.gap_2())
                            .when(is_last && !has_footer && !footer_follows, |this| {
                                this.pb_4()
                            })
                            .w_full()
                            .when(!self.is_phone(), |this| this.text_ui(cx))
                            .when(self.is_phone(), |this| {
                                this.text_size(self.message_text_size())
                            })
                            .children(content)
                            .children(generated)
                            .children(self.message_long_press(index, cx)),
                    )
                    .when(has_footer, |this| {
                        this.child(self.render_reply_footer(index, cx))
                    })
                    .into_any_element()
            }
            Entry::ToolCall(tool_call) if !is_work(entry) => {
                self.render_tool_call(index, tool_call, window, cx)
            }
            Entry::Compaction(compaction) => self.render_compaction(index, compaction, window, cx),
            // Its row is the one above the window ([`timeline::Row::Older`]).
            Entry::Unloaded => div().into_any_element(),
            Entry::AgentThought(_) | Entry::ToolCall(_) | Entry::Plan => {
                self.render_work_row(index, entry, is_last, window, cx)
            }
        }
    }

    pub(super) fn toggle_message(&mut self, index: usize, cx: &mut Context<Self>) {
        self.hold_scroll_for_toggle();
        let closing = self.expanded_messages.remove(&index);
        if !closing {
            self.expanded_messages.insert(index);
        }
        self.note_toggle(message_motion_key(index), closing, Some(index), cx);
        self.remeasure_entry(index);
        cx.notify();
    }

    /// What copying a sent message gives: its text, its images as the `@Image` the composer's
    /// chips copy as, and with each what pasting it in a composer needs to bring the image back.
    /// The long-press sensor opening the message's actions sheet on touch (topic 16 A):
    /// `None` off touch, where hover reveals the same actions.
    fn message_long_press(&self, index: usize, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        if !self.is_touch() {
            return None;
        }
        let view = cx.weak_entity();
        Some(
            super::phone::long_press_area(move |window, cx| {
                view.update(cx, |this, cx| {
                    this.open_phone_sheet(
                        super::phone_sheet::PhoneSheet::MessageActions { entry: index },
                        window,
                        cx,
                    );
                })
                .log_err();
            })
            .into_any_element(),
        )
    }

    pub(super) fn copied_message(&self, text: &str, cx: &App) -> ClipboardItem {
        let (text, images) = with_image_names(text);
        let machine = self.client.read(cx).machine();
        let chips = images
            .into_iter()
            .filter_map(|(range, id)| {
                let payload = Mention::Image(id).copied(machine, self.thread_id)?;
                Some(CopiedChip { range, payload })
            })
            .collect();
        CopiedChip::clipboard_item(text, chips)
    }

    /// Puts a message in the composer, its mentions as chips.
    pub(super) fn restore_prompt(&mut self, prompt: &[PromptPart], cx: &mut Context<Self>) {
        self.restore_parts(prompt, cx);
    }

    /// [`Self::restore_prompt`], with where each part starts in the composer.
    pub(super) fn restore_parts(
        &mut self,
        prompt: &[PromptPart],
        cx: &mut Context<Self>,
    ) -> Vec<usize> {
        self.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        self.mentions.clear();
        self.uploads.clear();
        self.marked_chips.clear();
        let mut after_chip = false;
        let mut starts = Vec::with_capacity(prompt.len());
        for part in prompt {
            let start = self.composer.read(cx).text().len();
            if let PromptPart::Text(text) = part {
                // A chip brings the space after it, which the text after it starts with.
                let brought = after_chip.then(|| text.strip_prefix(' ')).flatten();
                starts.push(start - usize::from(brought.is_some()));
                let text = brought.unwrap_or(text);
                self.composer
                    .update(cx, |composer, cx| composer.insert(text, cx));
                after_chip = false;
                continue;
            }
            starts.push(start);
            let Some((label, icon, preview, mention)) = self.mention_chip(part, cx) else {
                continue;
            };
            self.insert_mention(None, &label, icon, preview, mention, cx);
            after_chip = true;
        }
        starts
    }

    /// A prompt part's chip, its label, icon and preview, and what it mentions. Text isn't one.
    pub(super) fn mention_chip(
        &self,
        part: &PromptPart,
        cx: &App,
    ) -> Option<(String, IconName, ChipPreview, Mention)> {
        Some(match part {
            PromptPart::Path(path) => {
                let label = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let is_dir = self.client.read(cx).machine() == MachineId::Local && path.is_dir();
                let icon = if is_dir {
                    IconName::Folder
                } else {
                    IconName::File
                };
                let preview = ChipPreview::Text(compact_path(path).into());
                (label, icon, preview, Mention::Path(path.clone()))
            }
            PromptPart::Thread(thread_id) => {
                let title: SharedString = self.thread_title(*thread_id, cx).into();
                (
                    title.to_string(),
                    IconName::Thread,
                    ChipPreview::Text(title),
                    Mention::Thread(*thread_id),
                )
            }
            PromptPart::Image(id) => {
                let image = self.attachment_image(id.clone(), cx);
                let icon = if marked_image(&image, cx).is_some() {
                    IconName::Pencil
                } else {
                    IconName::Image
                };
                (
                    "Image".to_string(),
                    icon,
                    ChipPreview::Image(image.thumbnail()),
                    Mention::Image(id.clone()),
                )
            }
            PromptPart::Conversation { uri, title, text } => (
                title.clone(),
                self.conversation_icon(uri, cx),
                ChipPreview::Text(title.clone().into()),
                Mention::Conversation {
                    uri: uri.clone(),
                    title: title.clone(),
                    text: text.clone(),
                },
            ),
            PromptPart::Secret { name, path } => (
                name.clone(),
                IconName::Key,
                ChipPreview::Text(compact_path(path).into()),
                Mention::Secret {
                    name: name.clone(),
                    path: path.clone(),
                },
            ),
            PromptPart::Text(_) => return None,
        })
    }

    /// A message's text as the queue shows it, its mentions as copying their chips gives.
    pub(super) fn prompt_text(&self, prompt: &[PromptPart], cx: &App) -> String {
        prompt
            .iter()
            .map(|part| match part {
                PromptPart::Text(text) => text.clone(),
                PromptPart::Path(path) => format!(
                    "@{}",
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string())
                ),
                PromptPart::Thread(thread_id) => format!("@{}", self.thread_title(*thread_id, cx)),
                PromptPart::Image(_) => "@Image".to_string(),
                PromptPart::Conversation { title, .. } => format!("@{title}"),
                PromptPart::Secret { name, .. } => format!("@{name}"),
            })
            .collect()
    }

    /// A mentioned artifact's kind icon (`agentz://artifact/<id>/<version>`), or a thread's.
    fn conversation_icon(&self, uri: &str, cx: &App) -> IconName {
        let Some(id) = uri
            .strip_prefix("agentz://artifact/")
            .and_then(|rest| rest.split('/').next())
        else {
            return IconName::Thread;
        };
        let kind = Machines::global(cx)
            .read(cx)
            .artifacts(cx)
            .into_iter()
            .find(|(_, artifact)| artifact.id.0 == id)
            .map_or(ArtifactKind::Document, |(_, artifact)| artifact.kind);
        artifact_icon(kind)
    }

    fn thread_title(&self, thread_id: ThreadId, cx: &App) -> String {
        self.store
            .read(cx)
            .thread(thread_id)
            .map_or_else(|| "Thread".to_string(), |thread| thread.title.clone())
    }
}
/// The line under an approved plan's row marking the change of mode it made: "Plan →
/// Default".
pub(super) fn render_mode_switch(index: usize, switch: &ModeSwitch, cx: &App) -> AnyElement {
    let words = divider_words(
        IconName::ArrowRightLeft,
        format!("{} → {}", switch.from, switch.to),
    );
    // It's inside its tool call's row, which has the column's own space at its sides.
    bare_divider_line(words, cx)
        .debug_selector(move || format!("tool-call-mode-switch-{index}"))
        .h(px(26.))
        .my_1()
        .into_any_element()
}

/// Names a folded message opening or closing ([`AgentView::note_toggle`]).
pub(super) fn message_motion_key(index: usize) -> SharedString {
    format!("message-{index}").into()
}

/// The user's bubble. On a dark theme it's the sidebar's selected row made solid over the
/// thread, as t3code's sent messages are (#25323: a 4% fill on its black canvas hid them). On a
/// light theme, which #25323 leaves as it was, it's the theme's color for things on the editor
/// (`design/theme-colors`, topic 5).
pub(super) fn user_message_background(cx: &App) -> Hsla {
    let theme = cx.theme();
    let colors = theme.colors();
    if theme.appearance.is_light() {
        colors.element_background
    } else {
        colors
            .editor_background
            .blend(colors.ghost_element_selected)
    }
}
