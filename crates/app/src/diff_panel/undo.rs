//! Reverting and undoing it: the request for either and what comes of it, and the toast that
//! offers the undo for ten seconds.

use std::time::Duration;

use agentz_protocol::diff::ThreadDiff;
use agentz_protocol::{Request, Response};
use anyhow::Result;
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

/// What a revert or its undo has for the user, but for the toast.
enum RevertProblem {
    /// Files changed since the revert, which its undo would throw away.
    ChangedSince,
    Failed(String),
}

impl DiffPanel {
    /// Whether the panel offers Undo Revert, in the toast or in the header after it. Its key
    /// works only then: pressed much later with nothing saying so, it would bring back what the
    /// user took away long ago.
    pub fn can_undo_revert(&self) -> bool {
        self.undo_notice.is_some()
            || self
                .diff
                .as_ref()
                .is_some_and(|diff| self.shows_undo_revert(diff))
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
        self.send_undo(false, window, cx);
        true
    }

    fn send_undo(&mut self, discard_changes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let request = Request::UndoRevert {
            thread_id: self.thread_id,
            scope: self.scope,
            discard_changes,
        };
        self.send_revert(request, None, window, cx);
    }

    /// Sends a revert, whose undo the toast then offers as `undo_label`, or without one a
    /// revert's undo.
    pub(super) fn send_revert(
        &mut self,
        request: Request,
        undo_label: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let failure_title = match undo_label {
            Some(_) => "Couldn't revert",
            None => "Couldn't undo the revert",
        };
        let request = self.client.read(cx).request(request);
        self.is_reverting = true;
        self.loading = true;
        cx.notify();
        self._revert = cx.spawn_in(window, async move |this, cx| {
            let response = request.await;
            let problem = this
                .update(cx, |this, cx| this.reverted(response, undo_label, cx))
                .ok()
                .flatten();
            let (level, title, detail, answers): (_, _, _, &[&str]) = match &problem {
                None => return,
                Some(RevertProblem::ChangedSince) => (
                    PromptLevel::Warning,
                    "Undo the revert?",
                    "Files changed since the revert. Undoing it discards those changes.",
                    &["Undo Revert", "Cancel"],
                ),
                Some(RevertProblem::Failed(failure)) => (
                    PromptLevel::Critical,
                    failure_title,
                    failure.as_str(),
                    &["OK"],
                ),
            };
            let answer =
                cx.update(|window, cx| window.prompt(level, title, Some(detail), answers, cx));
            let Ok(answer) = answer else {
                return;
            };
            if answer.await == Ok(0) && matches!(problem, Some(RevertProblem::ChangedSince)) {
                this.update_in(cx, |this, window, cx| this.send_undo(true, window, cx))
                    .ok();
            }
        });
    }

    /// Shows what the thread changed once a revert or its undo is done.
    fn reverted(
        &mut self,
        response: Result<Response>,
        undo_label: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Option<RevertProblem> {
        self.is_reverting = false;
        self.loaded();
        cx.notify();
        let load = std::mem::take(&mut self.load_after_revert);
        let problem = match response {
            Ok(Response::ThreadDiff(diff)) => {
                self.revert_done(diff, load, undo_label, cx);
                None
            }
            Ok(Response::ChangedFiles(_)) => Some(RevertProblem::ChangedSince),
            Ok(response) => Some(RevertProblem::Failed(format!(
                "Unexpected response: {response:?}"
            ))),
            Err(error) => Some(RevertProblem::Failed(format!("{error:#}"))),
        };
        if !matches!(problem, Some(RevertProblem::ChangedSince)) {
            cx.emit(super::DiffPanelEvent::Reverted);
        }
        // One that failed can have changed what there is to undo.
        if load || matches!(problem, Some(RevertProblem::Failed(_))) {
            self.reload(cx);
        }
        problem
    }

    fn revert_done(
        &mut self,
        diff: ThreadDiff,
        is_stale: bool,
        undo_label: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let undo_available = diff.undo_revert;
        if !is_stale {
            self.set_diff(diff);
        }
        if let Some(label) = undo_label
            && undo_available
        {
            // The server just wrote the undo refs, even when a turn was already running: they
            // last until the next one starts.
            self.undo_revert_dropped = false;
            self.offer_revert_undo(label, cx);
        }
    }

    /// The toast in the diff panel's bottom centre: "Reverted the latest turn · 1 file", with
    /// Undo and a close button.
    pub(super) fn render_undo_notice(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let notice = self.undo_notice.as_ref()?;
        let is_touch = crate::responsive::is_touch_layout(window);
        let label_size = if is_touch {
            LabelSize::Large
        } else {
            LabelSize::Small
        };
        let undo_label = if is_touch {
            "Undo"
        } else {
            undo_button_label(cx.platform_info().is_mac())
        };
        let colors = cx.theme().colors();
        Some(
            div()
                .absolute()
                .bottom(px(22.) + crate::responsive::SafeAreaInsets::current().bottom)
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
                        .child(Label::new(notice.label.clone()).size(label_size))
                        .child(
                            div().debug_selector(|| "diff-undo-revert".into()).child(
                                Button::new("diff-undo-revert", undo_label)
                                    .label_size(label_size)
                                    .color(Color::Accent)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.undo_revert(window, cx);
                                    })),
                            ),
                        )
                        .child(
                            div().debug_selector(|| "diff-undo-dismiss".into()).child(
                                IconButton::new("diff-undo-dismiss", IconName::Close)
                                    .icon_size(IconSize::XSmall)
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
