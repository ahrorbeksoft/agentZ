//! The phone's message actions sheet (`design/mobile-view`, topic 16 A/B): what hover
//! reveals on the desktop — a reply's Copy, Fork, Reply, Subchat and Read Aloud, a message's
//! Copy and Edit from Here — as labelled rows, opened by the long press or the footer's
//! More. The rows call the same handlers as the footer's buttons.

use agentz_protocol::thread::Entry;
use gpui::{App, Context};
use ui::prelude::*;

use crate::agent_view::phone_sheet::sheet_action;
use crate::times::format_moment;
use agentz_protocol::thread::without_handoff;

use super::super::AgentView;

impl AgentView {
    /// Whether the entry still has its actions: it's a message of either side.
    pub(super) fn has_message_actions(&self, entry: usize, cx: &App) -> bool {
        matches!(
            self.thread.read(cx).entries().get(entry),
            Some(Entry::AgentMessage(_) | Entry::UserMessage(_))
        )
    }

    /// The sheet's title: the reply's "Response", the message's "Message".
    pub(super) fn message_actions_title(&self, entry: usize, cx: &App) -> &'static str {
        match self.thread.read(cx).entries().get(entry) {
            Some(Entry::UserMessage(_)) => "Message",
            _ => "Response",
        }
    }

    /// The rows of the sheet, as the hover row's and footer's buttons offer them.
    pub(super) fn render_message_actions_sheet(
        &self,
        entry: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let thread = self.thread.read(cx);
        let is_user = matches!(thread.entries().get(entry), Some(Entry::UserMessage(_)));
        let sent_at = thread
            .sent_time(entry)
            .map(|time| format_moment(time, crate::clock::now()));
        let text = match thread.entries().get(entry) {
            Some(Entry::AgentMessage(text) | Entry::UserMessage(text)) => text.clone(),
            _ => String::new(),
        };
        let is_reading = self
            .reading_aloud
            .as_ref()
            .is_some_and(|(reading, _)| *reading == entry);

        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        // The message's time, muted under the sheet's title.
        let time_line = if is_user {
            sent_at.map(|time| {
                div()
                    .px(px(16.))
                    .pb(px(4.))
                    .text_size(rems_from_px(11_f32))
                    .text_color(cx.theme().colors().text_muted)
                    .child(time)
                    .into_any_element()
            })
        } else {
            None
        };

        if is_user {
            rows.push(
                sheet_action(
                    "message-action-copy",
                    IconName::Copy,
                    "Copy Message",
                    false,
                    cx,
                )
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.close_phone_sheet(cx);
                    let item = this.copied_message(without_handoff(&text), cx);
                    cx.write_to_clipboard(item);
                }))
                .into_any_element(),
            );
            rows.push(self.render_select_text_row(entry, cx));
            if let Some(label) = self.edit_label(entry, cx) {
                rows.push(
                    sheet_action("message-action-edit", IconName::Pencil, label, false, cx)
                        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                            this.close_phone_sheet(cx);
                            this.edit_message(entry, window, cx);
                        }))
                        .into_any_element(),
                );
            }
        } else {
            rows.push(
                sheet_action("message-action-copy", IconName::Copy, "Copy", false, cx)
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        this.close_phone_sheet(cx);
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                    }))
                    .into_any_element(),
            );
            rows.push(self.render_select_text_row(entry, cx));
            if self.can_fork(cx) {
                rows.push(
                    sheet_action(
                        "message-action-fork",
                        IconName::GitFork,
                        "Fork from This Response",
                        false,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        this.close_phone_sheet(cx);
                        this.fork_from(entry, cx);
                    }))
                    .into_any_element(),
                );
            }
            rows.push(
                sheet_action("message-action-reply", IconName::Reply, "Reply", false, cx)
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                        this.close_phone_sheet(cx);
                        this.reply_to(entry, window, cx);
                    }))
                    .into_any_element(),
            );
            if self.can_start_subchat(cx) {
                rows.push(
                    sheet_action(
                        "message-action-subchat",
                        IconName::Chat,
                        "Start a Subchat",
                        false,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        this.close_phone_sheet(cx);
                        this.start_subchat(cx);
                    }))
                    .into_any_element(),
                );
            }
            rows.push(
                sheet_action(
                    "message-action-read-aloud",
                    if is_reading {
                        IconName::Stop
                    } else {
                        IconName::Volume
                    },
                    if is_reading {
                        "Stop Reading"
                    } else {
                        "Read Aloud"
                    },
                    false,
                    cx,
                )
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.close_phone_sheet(cx);
                    this.read_aloud(entry, cx);
                }))
                .into_any_element(),
            );
        }

        v_flex().w_full().children(time_line).children(rows)
    }
}
