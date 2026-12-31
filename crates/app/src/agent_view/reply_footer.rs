//! A finished reply's footer, as t3code has it: its time, copy, reply and read aloud
//! (`read_aloud.rs` speaks it).

use std::time::{Duration, SystemTime};

use agentz_protocol::thread::Entry;
use gpui::{AnyElement, App, Context, Focusable, Window};
use text_input::ChipPreview;
use ui::{CopyButton, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::attachment_image::without_image_links;
use crate::markdown_text::markdown_text;
use crate::mention_menu::Mention;
use crate::times::format_moment;

use super::AgentView;
use super::format::one_line;
use super::handoffs::turn_model_tooltip;
use super::timeline::Row;

/// How much of a reply a Reply chip names.
const REPLY_CHIP_CHARACTERS: usize = 48;

/// How long a touch screen's Copy shows that it copied, as `CopyButton` does.
const COPIED_DURATION: Duration = Duration::from_secs(2);

impl AgentView {
    /// Whether the agent's message at `index` has a footer: it's the latest reply, or the last
    /// of a finished turn.
    pub(super) fn has_reply_footer(&self, index: usize, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        let is_latest_reply = !thread.is_working()
            && thread.entries().get(index + 1..).is_some_and(|after| {
                after
                    .iter()
                    .all(|entry| !matches!(entry, Entry::AgentMessage(_) | Entry::UserMessage(_)))
            });
        is_latest_reply || self.ends_finished_turn(index, cx)
    }

    /// Whether the reply at `index` leaves its footer to a row of its own at the end of its
    /// turn, after the work that followed it (`Row::ReplyFooter`).
    pub(super) fn reply_footer_follows_turn(&self, index: usize) -> bool {
        self.rows.contains(&Row::ReplyFooter(index))
    }

    /// Whether the agent's message at `index` is the last of a finished turn: its reply, which
    /// has a footer.
    pub(super) fn ends_finished_turn(&self, index: usize, cx: &App) -> bool {
        let thread = self.thread.read(cx);
        let entries = thread.entries();
        let end = match thread.turn_record(index) {
            Some(turn) => turn.entries_end.min(entries.len()),
            // Turns from before they were recorded end at the next message.
            None => match entries[index + 1..]
                .iter()
                .position(|entry| matches!(entry, Entry::UserMessage(_)))
            {
                Some(offset) => index + 1 + offset,
                None if thread.is_working() => return false,
                None => entries.len(),
            },
        };
        !entries[index + 1..end]
            .iter()
            .any(|entry| matches!(entry, Entry::AgentMessage(_)))
    }

    /// When the turn of the reply at `index` ended, which its footer says. One from before that
    /// was recorded has its message's time and how long it worked, without any pause in it.
    pub(super) fn reply_ended_at(&self, index: usize, cx: &App) -> Option<SystemTime> {
        let thread = self.thread.read(cx);
        let turn = thread.turn_record(index)?;
        turn.ended_at.or_else(|| {
            let message = turn.entries_start.checked_sub(1)?;
            Some(thread.sent_time(message)? + turn.duration)
        })
    }

    /// Under each finished reply: when its turn ended, who answered it (on hover), and
    /// Copy, which shows on hover except under the latest reply.
    pub(super) fn render_reply_footer(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        let ended_at = self.reply_ended_at(index, cx);
        let turn_model_tooltip = thread
            .turn_models(index)
            .and_then(|(started, ended)| turn_model_tooltip(&started, &ended));
        let copy_text = match thread.entries().get(index) {
            Some(Entry::AgentMessage(text)) => text.clone(),
            _ => Default::default(),
        };
        let is_reading = self
            .reading_aloud
            .as_ref()
            .is_some_and(|(reading, _)| *reading == index);
        let button = |name: &'static str, icon: IconName, tooltip: &'static str| {
            IconButton::new((name, index), icon)
                .icon_size(IconSize::XSmall)
                .tooltip(Tooltip::text(tooltip))
        };
        if self.is_touch() {
            return self.render_reply_footer_touch(index, ended_at, &copy_text, cx);
        }
        h_flex()
            .debug_selector(move || format!("reply-footer-{index}"))
            .w_full()
            .px_5()
            .pb_3()
            .gap_0p5()
            .child(
                div()
                    .debug_selector(move || format!("copy-reply-{index}"))
                    .child(
                        CopyButton::new(("copy-agent-response", index), copy_text)
                            .icon_size(IconSize::XSmall)
                            .tooltip_label("Copy This Agent Response"),
                    ),
            )
            .when(self.can_fork(cx), |actions| {
                actions.child(
                    div()
                        .debug_selector(move || format!("fork-reply-{index}"))
                        .child(
                            button(
                                "fork-agent-response",
                                IconName::GitFork,
                                "Fork from This Response",
                            )
                            .disabled(self.forking.is_some())
                            .on_click(cx.listener(move |this, _, _, cx| this.fork_from(index, cx))),
                        ),
                )
            })
            .child(
                div()
                    .debug_selector(move || format!("reply-to-reply-{index}"))
                    .child(
                        button(
                            "reply-to-agent-response",
                            IconName::Reply,
                            "Reply to This Response",
                        )
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.reply_to(index, window, cx)
                            }),
                        ),
                    ),
            )
            .when(self.can_start_subchat(cx), |actions| {
                actions.child(
                    div()
                        .debug_selector(move || format!("subchat-reply-{index}"))
                        .child(
                            button(
                                "subchat-agent-response",
                                IconName::Chat,
                                "Start a Subchat Beside This Thread",
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.start_subchat(cx))),
                        ),
                )
            })
            .child(
                div()
                    .debug_selector(move || format!("read-aloud-reply-{index}"))
                    .child(
                        button(
                            "read-agent-response-aloud",
                            if is_reading {
                                IconName::Stop
                            } else {
                                IconName::Volume
                            },
                            if is_reading {
                                "Stop Reading Aloud"
                            } else {
                                "Read Aloud"
                            },
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.read_aloud(index, cx))),
                    ),
            )
            .children(ended_at.map(|time| {
                div()
                    .id(("reply-footer-time", index))
                    .debug_selector(move || format!("reply-footer-time-{index}"))
                    .ml_1()
                    .child(
                        Label::new(format_moment(time, crate::clock::now()))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .when_some(turn_model_tooltip, |this, tooltip| {
                        let tooltip = SharedString::from(tooltip);
                        this.tooltip(Tooltip::element(move |_, _| {
                            div()
                                .debug_selector(move || {
                                    format!("reply-footer-model-tooltip-{index}")
                                })
                                .child(tooltip.clone())
                                .into_any_element()
                        }))
                    })
            }))
            .into_any_element()
    }

    /// The footer's touch layout (topic 16 A/D): Copy and More as 44×44 targets, then the
    /// time — no hover, no tooltips. More opens the reply's actions sheet.
    fn render_reply_footer_touch(
        &self,
        index: usize,
        ended_at: Option<SystemTime>,
        copy_text: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy_text = copy_text.to_string();
        // With no hover or tooltip, the icon alone says it copied, as the desktop's does.
        let is_copied = self
            .copied_reply
            .as_ref()
            .is_some_and(|(copied, _)| *copied == index);
        h_flex()
            .debug_selector(move || format!("reply-footer-{index}"))
            .w_full()
            .px_5()
            .pb(px(4.))
            .items_center()
            .child(
                div()
                    .id(("copy-reply-touch", index))
                    .debug_selector(move || format!("copy-reply-{index}"))
                    .w(px(44.))
                    .h(px(44.))
                    .ml(px(-14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_text.clone()));
                        this.show_reply_copied(index, cx);
                    }))
                    .child(if is_copied {
                        div()
                            .debug_selector(move || format!("copied-reply-{index}"))
                            .child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::Small)
                                    .color(Color::Success),
                            )
                            .into_any_element()
                    } else {
                        Icon::new(IconName::Copy)
                            .size(IconSize::Small)
                            .color(Color::Muted)
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .id(("reply-more-touch", index))
                    .debug_selector(move || format!("reply-more-{index}"))
                    .w(px(44.))
                    .h(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                        this.open_phone_sheet(
                            super::phone_sheet::PhoneSheet::MessageActions { entry: index },
                            window,
                            cx,
                        );
                    }))
                    .child(
                        Icon::new(IconName::Ellipsis)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .children(ended_at.map(|time| {
                div()
                    .id(("reply-footer-time", index))
                    .debug_selector(move || format!("reply-footer-time-{index}"))
                    .ml_1()
                    .child(
                        Label::new(format_moment(time, crate::clock::now()))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
            }))
            .into_any_element()
    }

    /// Has the touch footer of the reply at `index` show a check for a moment.
    fn show_reply_copied(&mut self, index: usize, cx: &mut Context<Self>) {
        let shown = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_DURATION).await;
            this.update(cx, |this, cx| {
                this.copied_reply = None;
                cx.notify();
            })
            .log_err();
        });
        self.copied_reply = Some((index, shown));
        cx.notify();
    }

    /// t3code's Reply to This Response: the reply goes with the next message as context, as a
    /// chip in the composer naming its first words.
    pub(super) fn reply_to(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Entry::AgentMessage(text)) = self.thread.read(cx).entries().get(index).cloned()
        else {
            return;
        };
        let opening: String = one_line(&markdown_text(&without_image_links(&text)))
            .chars()
            .take(REPLY_CHIP_CHARACTERS)
            .collect();
        let mention = Mention::Conversation {
            uri: format!("agentz://reply/{index}"),
            title: "Your response I'm replying to".to_string(),
            text: text.clone(),
        };
        self.insert_mention(
            None,
            &opening,
            IconName::Reply,
            ChipPreview::Text(text.into()),
            mention,
            cx,
        );
        window.focus(&self.composer.focus_handle(cx), cx);
    }
}
