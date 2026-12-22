//! The rows of messages: the user's and the agent's, folded task messages, compactions and
//! mode switches, and copying a message or restoring it into the composer.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::PromptPart;
use agentz_protocol::artifacts::ArtifactKind;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{Compaction, Entry, ModeSwitch, without_handoff};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, FollowMode, Hsla, Window, canvas, size,
};
use markdown::{MarkdownFont, MarkdownStyle};
use projects::{ThreadCreator, ThreadId};
use text_input::{ChipPreview, CopiedChip};
use ui::{CopyButton, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::artifacts_list::artifact_icon;
use crate::attachment_image::{MessagePiece, message_pieces, with_image_names};
use crate::image_markup::marked_image;
use crate::machines::{MachineId, Machines};
use crate::markdown_text::markdown_text;
use crate::mention_menu::Mention;
use crate::project_switcher::compact_path;

use crate::animated_height::animated_height;

use super::AgentView;
use super::format::day_aware_time;
use super::rendered_markdown::{chat_style, reply_style};
use super::tool_call::tool_output_style;
use super::work_groups::is_work;

impl AgentView {
    /// Whether the message is a subthread's first, the task its parent sent.
    fn is_task_message(&self, index: usize, cx: &App) -> bool {
        self.task_entry(cx) == Some(index)
    }

    /// Who sent a message from another thread's agent: a subthread's task comes from its
    /// parent, and messages sent with `task_send` or `agentz_thread_send` name their thread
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
            ThreadCreator::Thread(id) => self
                .store
                .read(cx)
                .thread(id)
                .map(|thread| SharedString::from(thread.title.clone()))
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| "Agent".into()),
            ThreadCreator::Command => "agentZ CLI".into(),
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

    /// t3code's folded bubble (`FoldedMessageHeader`) for a message another agent sent: its
    /// sender and first line with a chevron, which opens the whole message under them.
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
                        Icon::new(IconName::MessagesSquare)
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
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                    ),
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
                            .child(text),
                    )
                }),
            ))
            .into_any_element()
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
                self.render_task_results(index, window, cx)
            }
            // The line over the conversation has it; what went on around it stays here.
            Entry::UserMessage(_) if self.is_task_message(index, cx) => v_flex()
                .w_full()
                .children(self.render_handoff_dividers(index, cx))
                .children(self.render_model_switch_divider(index, cx))
                .children(
                    self.render_not_sent(index, cx)
                        .map(|not_sent| h_flex().px_5().pt_2().justify_end().child(not_sent)),
                )
                .into_any_element(),
            Entry::UserMessage(_) => {
                let style = self.message_style(chat_style(window, cx), true);
                // Messages from other threads' agents (a subthread's task among them) fold to a
                // line naming who sent them, as t3code folds `attribution: agent`.
                let sender = self.message_sender(index, cx);
                let sent_at = self
                    .thread
                    .read(cx)
                    .sent_time(index)
                    .map(|time| day_aware_time(time, crate::clock::now()));
                let group = SharedString::from(format!("user-message-{index}"));
                let text = div().children(self.markdown((index, 0), style, cx));
                let bubble = match sender {
                    Some(sender) => self.render_folded_bubble(index, sender, text, cx),
                    None if self.is_phone() => div()
                        .debug_selector(move || format!("user-bubble-{index}"))
                        .max_w(relative(0.84))
                        .px(px(13.))
                        .py(px(9.))
                        .rounded_tl(px(16.))
                        .rounded_tr(px(16.))
                        .rounded_br(px(4.))
                        .rounded_bl(px(16.))
                        .bg(user_message_background(cx))
                        .text_size(self.message_text_size())
                        .child(text)
                        .children(self.message_long_press(index, cx))
                        .into_any_element(),
                    None => div()
                        .debug_selector(move || format!("user-bubble-{index}"))
                        .max_w(relative(0.8))
                        .px_3()
                        .py_2()
                        .rounded_xl()
                        .bg(user_message_background(cx))
                        .text_ui(cx)
                        .child(text)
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
                                        .when(self.can_edit_message(index, cx), |row| {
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
                                                        .icon_color(Color::Muted)
                                                        .tooltip(Tooltip::text("Edit from Here"))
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

    /// Zed's compaction entry, where its first update came: a divider around a button, which
    /// opens what the agent kept, or why it failed, in place.
    fn render_compaction(
        &self,
        index: usize,
        compaction: &Compaction,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_compacting = compaction.status == acp::CompactionStatus::InProgress;
        let has_details = !compaction.summary.is_empty() || compaction.error.is_some();
        let is_expanded = self.expanded_compactions.contains(&index);
        // t3code's words for the compaction the agent starts by itself while idle.
        let label = match compaction.status {
            acp::CompactionStatus::InProgress if compaction.idle => {
                "Compacting before the cache expires…"
            }
            acp::CompactionStatus::Completed if compaction.idle => {
                "Auto-compacted before cache expiry"
            }
            acp::CompactionStatus::InProgress => "Compacting Context…",
            acp::CompactionStatus::Completed => "Context Compacted",
            acp::CompactionStatus::Failed => "Compaction Failed",
            acp::CompactionStatus::Cancelled => "Compaction Canceled",
            _ => "Context Compaction",
        };
        let chevron = if is_expanded {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        let header = h_flex()
            .gap_1()
            .w_full()
            .child(ui::Divider::horizontal())
            .child(
                div().flex_none().child(
                    Button::new(("context-compaction", index), label)
                        .label_size(LabelSize::Small)
                        .loading(is_compacting)
                        .disabled(!has_details)
                        .start_icon(
                            Icon::new(IconName::Compact)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .when(has_details, |this| {
                            this.end_icon(
                                Icon::new(chevron)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.toggle_compaction(index, cx);
                                },
                            ))
                        }),
                ),
            )
            .child(ui::Divider::horizontal());
        let border = Self::tool_card_border_color(cx);
        let reveal = (is_expanded && self.revealed_compaction.get() == Some(index)).then(|| {
            let revealed = self.revealed_compaction.clone();
            let view_height = self.conversation_height;
            let list_state = self.list_state.clone();
            let followed_tail = self.revealed_compaction_followed_tail.clone();
            let is_last_row = self.entry_row(index) + 1 == self.rows.len() - 1;
            let markdowns = [(index, 1), (index, 2)]
                .into_iter()
                .filter_map(|key| self.markdowns.get(&key).cloned())
                .collect::<Vec<_>>();
            canvas(
                move |bounds, window, cx| {
                    // The row's height isn't final until its markdown is parsing no longer.
                    let parsed = markdowns.iter().all(|markdown| {
                        let markdown = markdown.read(cx);
                        !markdown.options().defer_parsing && !markdown.is_parsing()
                    });
                    if !parsed {
                        return;
                    }
                    if revealed.take().is_some() {
                        let height = bounds.size.height.min(view_height);
                        window.request_autoscroll(Bounds::new(
                            bounds.origin,
                            size(bounds.size.width, height),
                        ));
                        if bounds.size.height <= view_height && is_last_row && followed_tail.get() {
                            window.defer(cx, move |_, _| {
                                list_state.set_follow_mode(FollowMode::Tail);
                            });
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        });
        div()
            .debug_selector(move || format!("compaction-{index}"))
            .relative()
            .px_5()
            .w_full()
            .children(reveal)
            .child(
                v_flex()
                    .pt_1p5()
                    .mb_1p5()
                    .gap_1p5()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .rounded_sm()
                    .child(header)
                    .when(is_expanded && has_details, |this| {
                        let mut error_style =
                            MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
                        error_style.base_text_style.color = Color::Error.color(cx);
                        this.border_color(border)
                            .bg(cx.theme().colors().editor_background.opacity(0.2))
                            .when(!compaction.summary.is_empty(), |this| {
                                this.child(
                                    v_flex()
                                        .id(("compaction-summary", index))
                                        .p_2()
                                        .gap_2()
                                        .text_ui(cx)
                                        .children(self.markdown(
                                            (index, 1),
                                            tool_output_style(false, window, cx),
                                            cx,
                                        )),
                                )
                            })
                            .when(compaction.error.is_some(), |this| {
                                this.child(
                                    div()
                                        .id(("compaction-error", index))
                                        .p_2()
                                        .children(self.markdown((index, 2), error_style, cx)),
                                )
                            })
                            .child(
                                h_flex()
                                    .debug_selector(move || {
                                        format!("compaction-summary-collapse-{index}")
                                    })
                                    .border_t_1()
                                    .border_color(border)
                                    .child(
                                        IconButton::new(
                                            ("compaction-summary-collapse", index),
                                            IconName::ChevronUp,
                                        )
                                        .full_width()
                                        .tooltip(Tooltip::text("Collapse Summary"))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.toggle_compaction(index, cx);
                                            }),
                                        ),
                                    ),
                            )
                    }),
            )
            .into_any_element()
    }

    fn toggle_message(&mut self, index: usize, cx: &mut Context<Self>) {
        self.hold_scroll_for_toggle();
        let closing = self.expanded_messages.remove(&index);
        if !closing {
            self.expanded_messages.insert(index);
        }
        self.note_toggle(message_motion_key(index), closing, Some(index), cx);
        self.remeasure_entry(index);
        cx.notify();
    }

    fn toggle_compaction(&mut self, index: usize, cx: &mut Context<Self>) {
        let followed_tail = self.list_state.is_following_tail();
        self.hold_scroll_for_toggle();
        if !self.expanded_compactions.remove(&index) {
            self.expanded_compactions.insert(index);
            self.revealed_compaction.set(Some(index));
            self.revealed_compaction_followed_tail.set(followed_tail);
            for key in [(index, 1), (index, 2)] {
                if let Some(markdown) = self.markdowns.get(&key) {
                    markdown.update(cx, |markdown, cx| markdown.ensure_parsed(cx));
                }
            }
        } else if self.revealed_compaction.get() == Some(index) {
            self.revealed_compaction.set(None);
            self.revealed_compaction_followed_tail.set(false);
        }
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
        self.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        self.mentions.clear();
        self.uploads.clear();
        self.marked_chips.clear();
        let mut after_chip = false;
        for part in prompt {
            if let PromptPart::Text(text) = part {
                // A chip brings the space after it, which the text after it starts with.
                let text = if after_chip {
                    text.strip_prefix(' ').unwrap_or(text)
                } else {
                    text
                };
                self.composer
                    .update(cx, |composer, cx| composer.insert(text, cx));
                after_chip = false;
                continue;
            }
            let Some((label, icon, preview, mention)) = self.mention_chip(part, cx) else {
                continue;
            };
            self.insert_mention(None, &label, icon, preview, mention, cx);
            after_chip = true;
        }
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
    let colors = cx.theme().colors();
    let rule = || div().flex_1().h_px().bg(colors.border);
    h_flex()
        .debug_selector(move || format!("tool-call-mode-switch-{index}"))
        .h(px(26.))
        .my_1()
        .gap(px(10.))
        .text_size(rems_from_px(12_f32))
        .text_color(colors.text_placeholder)
        .child(rule())
        .child(
            h_flex()
                .flex_none()
                .gap(px(5.))
                .child(
                    Icon::new(IconName::ArrowRightLeft)
                        .size(IconSize::XSmall)
                        .color(Color::Custom(colors.text_placeholder)),
                )
                .child(format!("{} → {}", switch.from, switch.to)),
        )
        .child(rule())
        .into_any_element()
}

/// The user's bubble. On a dark theme it's the sidebar's selected row made solid over the
/// thread, as t3code's sent messages are (#25323: a 4% fill on its black canvas hid them), which
/// on a t3code palette is its `sidebarRowActive` and on a Zed theme the text at 11%. On a light
/// theme, which #25323 leaves as it was, it's the theme's color for things on the editor
/// (`design/theme-colors`, topic 5), since a light palette's selected row is as light as the
/// thread.
/// Names a folded message opening or closing ([`AgentView::note_toggle`]).
fn message_motion_key(index: usize) -> SharedString {
    format!("message-{index}").into()
}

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
