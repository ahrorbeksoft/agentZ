//! A finished reply's footer, as t3code has it: its time, copy, reply and read aloud.

use std::time::SystemTime;

use agentz_protocol::thread::Entry;
use gpui::{AnyElement, App, Context, Focusable, Window};
use text_input::ChipPreview;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::attachment_image::without_image_links;
use crate::markdown_text::markdown_text;
use crate::mention_menu::Mention;

use super::AgentView;
use super::format::{day_aware_time, one_line};
use super::handoffs::{turn_model_label, turn_model_tooltip};
use super::timeline::Row;

/// How much of a reply a Reply chip names.
const REPLY_CHIP_CHARACTERS: usize = 48;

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

    /// Under each finished reply: how long its turn took, who answered it (on hover), and
    /// Copy, which shows on hover except under the latest reply.
    pub(super) fn render_reply_footer(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let thread = self.thread.read(cx);
        // When the turn ended: its message's time and how long it took.
        let ended_at = thread.turn_record(index).and_then(|turn| {
            let message = turn.entries_start.checked_sub(1)?;
            Some(thread.sent_time(message)? + turn.duration)
        });
        let turn_model = thread.turn_models(index).and_then(|(started, ended)| {
            let label = turn_model_label(&started, &ended)?;
            let tooltip = turn_model_tooltip(&started, &ended);
            Some((label, tooltip))
        });
        let is_reading = self
            .reading_aloud
            .as_ref()
            .is_some_and(|(reading, _)| *reading == index);
        let button = |name: &'static str, icon: IconName, tooltip: &'static str| {
            IconButton::new((name, index), icon)
                .icon_size(IconSize::XSmall)
                .icon_color(Color::Muted)
                .tooltip(Tooltip::text(tooltip))
        };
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
                        button(
                            "copy-agent-response",
                            IconName::Copy,
                            "Copy This Agent Response",
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(Entry::AgentMessage(text)) =
                                this.thread.read(cx).entries().get(index)
                            {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    text.clone(),
                                ));
                            }
                        })),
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
                div().ml_1().child(
                    Label::new(day_aware_time(time, SystemTime::now()))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            }))
            .when_some(turn_model, |footer, (model, tooltip)| {
                footer
                    .when(ended_at.is_some(), |footer| {
                        footer.child(
                            div()
                                .ml_1()
                                .child(Label::new("·").size(LabelSize::Small).color(Color::Muted)),
                        )
                    })
                    .child(
                        div()
                            .id(("reply-footer-model", index))
                            .debug_selector(move || format!("reply-footer-model-{index}"))
                            .ml_1()
                            .child(Label::new(model).size(LabelSize::Small).color(Color::Muted))
                            .when_some(tooltip, |this, tooltip| {
                                let tooltip = SharedString::from(tooltip);
                                this.tooltip(Tooltip::element(move |_, _| {
                                    div()
                                        .debug_selector(move || {
                                            format!("reply-footer-model-tooltip-{index}")
                                        })
                                        .child(tooltip.clone())
                                        .into_any_element()
                                }))
                            }),
                    )
            })
            .into_any_element()
    }

    /// t3code's Reply to This Response: the reply goes with the next message as context, as a
    /// chip in the composer naming its first words.
    fn reply_to(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    /// t3code's Read Aloud: the reply spoken by the system's voice (`say` on macOS, Speech
    /// Dispatcher's `spd-say` on Linux), until it ends or is clicked again.
    fn read_aloud(&mut self, index: usize, cx: &mut Context<Self>) {
        // Dropping the reading kills its speech.
        if let Some((reading, _)) = self.reading_aloud.take()
            && reading == index
        {
            cx.notify();
            return;
        }
        let Some(Entry::AgentMessage(text)) = self.thread.read(cx).entries().get(index) else {
            return;
        };
        let words = spoken_text(text);
        let mut command = if cfg!(target_os = "macos") {
            smol::process::Command::new("/usr/bin/say")
        } else {
            let mut command = smol::process::Command::new("spd-say");
            // Waits while it speaks, so stopping it ends the speech.
            command.arg("--wait");
            command
        };
        command
            .arg("--")
            .arg(words)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        let speech = command.spawn();
        let task = cx.spawn(async move |this, cx| {
            match speech {
                Ok(mut speech) => {
                    speech.status().await.log_err();
                }
                Err(error) => log::error!("couldn't read the reply aloud: {error}"),
            }
            this.update(cx, |this, cx| {
                if this
                    .reading_aloud
                    .as_ref()
                    .is_some_and(|(reading, _)| *reading == index)
                {
                    this.reading_aloud = None;
                    cx.notify();
                }
            })
            .log_err();
        });
        self.reading_aloud = Some((index, task));
        cx.notify();
    }
}

/// A reply as a voice reads it: its words, without markdown's markers, code fences or
/// images.
fn spoken_text(text: &str) -> String {
    without_image_links(text)
        .lines()
        .filter(|line| !line.trim_start().starts_with("```"))
        .map(|line| {
            line.trim_start_matches(['#', '>', '-', '*', ' '])
                .replace("**", "")
                .replace('`', "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}
