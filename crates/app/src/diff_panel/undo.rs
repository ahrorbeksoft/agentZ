//! Undoing a revert: the toast that offers it for ten seconds, and the request that puts the
//! pre-revert checkpoint back while the server still keeps it.

use std::time::Duration;

use agentz_protocol::{Request, Response};
use gpui::{AnyElement, Context, PromptLevel, Task, Window};
use scheduler::Instant;
use ui::{Tooltip, prelude::*};

use super::DiffPanel;

/// How long the toast stays; hovering it holds that time still.
pub(super) const UNDO_REVERT_DURATION: Duration = Duration::from_secs(10);

pub(super) struct UndoNotice {
    pub label: SharedString,
    expires_at: Instant,
    remaining: Duration,
    hovered: bool,
    /// Cmd-Z is the toast's even in a text field until another key is pressed, as the sidebar's
    /// undo notice does.
    claims_shortcut: bool,
    _expiry: Task<()>,
}

impl DiffPanel {
    /// Whether the server still keeps the last revert's pre-revert checkpoint, and this thread
    /// hasn't started its next turn since.
    pub fn can_undo_revert(&self) -> bool {
        !self.undo_revert_dropped && self.diff.as_ref().is_some_and(|diff| diff.undo_revert)
    }

    pub fn has_undo_notice(&self) -> bool {
        self.undo_notice.is_some()
    }

    pub fn undo_claims_shortcut(&self) -> bool {
        self.undo_notice
            .as_ref()
            .is_some_and(|notice| notice.claims_shortcut)
    }

    /// Another key was pressed: Cmd-Z in a text field is the field's again.
    pub fn release_undo_shortcut(&mut self) {
        if let Some(notice) = &mut self.undo_notice {
            notice.claims_shortcut = false;
        }
    }

    pub(super) fn offer_revert_undo(&mut self, label: SharedString, cx: &mut Context<Self>) {
        let expires_at = cx.background_executor().now() + UNDO_REVERT_DURATION;
        let expiry = Self::spawn_undo_expiry(UNDO_REVERT_DURATION, cx);
        self.undo_notice = Some(UndoNotice {
            label,
            expires_at,
            remaining: UNDO_REVERT_DURATION,
            hovered: false,
            claims_shortcut: true,
            _expiry: expiry,
        });
        cx.notify();
    }

    fn spawn_undo_expiry(duration: Duration, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            this.update(cx, |this, cx| {
                if this
                    .undo_notice
                    .as_ref()
                    .is_some_and(|notice| !notice.hovered)
                {
                    this.undo_notice = None;
                    cx.notify();
                }
            })
            .ok();
        })
    }

    fn set_undo_notice_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let Some(mut notice) = self.undo_notice.take() else {
            return;
        };
        if notice.hovered == hovered {
            self.undo_notice = Some(notice);
            return;
        }
        let now = cx.background_executor().now();
        notice.hovered = hovered;
        if hovered {
            notice.remaining = notice.expires_at.saturating_duration_since(now);
            notice._expiry = Task::ready(());
        } else {
            notice.expires_at = now + notice.remaining;
            notice._expiry = Self::spawn_undo_expiry(notice.remaining, cx);
        }
        self.undo_notice = Some(notice);
    }

    /// Puts back what the last revert took away, while the server still keeps it.
    pub fn undo_revert(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.loading || !self.can_undo_revert() {
            return false;
        }
        self.undo_notice = None;
        self.loading = true;
        cx.notify();
        let scope = self.scope;
        let thread_id = self.thread_id;
        let client = self.client.clone();
        let request = client
            .read(cx)
            .request(Request::UndoRevert { thread_id, scope });
        self._load = cx.spawn_in(window, async move |this, cx| {
            let response = request.await;
            let failure = this
                .update(cx, |this, cx| {
                    this.loading = false;
                    cx.notify();
                    match response {
                        Ok(Response::ThreadDiff(diff)) => {
                            this.set_diff(diff);
                            None
                        }
                        Ok(response) => Some(format!("Unexpected response: {response:?}")),
                        Err(error) => Some(format!("{error:#}")),
                    }
                })
                .ok()
                .flatten();
            if let Some(failure) = failure {
                let answer = cx.update(|window, cx| {
                    window.prompt(
                        PromptLevel::Critical,
                        "Couldn't undo the revert",
                        Some(&failure),
                        &["OK"],
                        cx,
                    )
                });
                if let Ok(answer) = answer {
                    answer.await.ok();
                }
            }
        });
        true
    }

    /// The toast in the diff panel's bottom centre: "Reverted the latest turn · 1 file", with
    /// Undo and a close button.
    pub(super) fn render_undo_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notice = self.undo_notice.as_ref()?;
        let colors = cx.theme().colors();
        Some(
            div()
                .absolute()
                .bottom(px(22.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    h_flex()
                        .id("diff-undo-notice")
                        .debug_selector(|| "diff-undo-notice".into())
                        .on_hover(cx.listener(|this, hovered, _, cx| {
                            this.set_undo_notice_hovered(*hovered, cx)
                        }))
                        .pl_2p5()
                        .pr_1()
                        .py_1()
                        .gap_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.elevated_surface_background)
                        .shadow_lg()
                        .child(
                            Icon::new(IconName::Undo)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(Label::new(notice.label.clone()).size(LabelSize::Small))
                        .child(
                            div().debug_selector(|| "diff-undo-revert".into()).child(
                                Button::new(
                                    "diff-undo-revert",
                                    undo_button_label(cx.platform_info().is_mac()),
                                )
                                .label_size(LabelSize::Small)
                                .color(Color::Accent)
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.undo_revert(window, cx);
                                    },
                                )),
                            ),
                        )
                        .child(
                            div().debug_selector(|| "diff-undo-dismiss".into()).child(
                                IconButton::new("diff-undo-dismiss", IconName::Close)
                                    .icon_size(IconSize::XSmall)
                                    .icon_color(Color::Muted)
                                    .tooltip(Tooltip::text("Dismiss"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.undo_notice = None;
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// Names the host's key: a Mac's browser's is ⌘ too.
fn undo_button_label(is_mac: bool) -> &'static str {
    if is_mac { "Undo ⌘Z" } else { "Undo Ctrl-Z" }
}
