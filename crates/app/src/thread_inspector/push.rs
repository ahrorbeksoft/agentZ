//! Commit & Push's push, which can be stopped (t3code 2becd9857; `design/upstream-features/`,
//! topic 8 A): once the commit lands, the Commit block's buttons give way to "Pushing… 6s"
//! and Stop. Stop ends git's push; the commit stays, and a push the remote already took isn't
//! undone.

use std::time::{Duration, SystemTime};

use agentz_protocol::{Request, Response};
use gpui::{AnyElement, Context, Task};
use ui::{CommonAnimationExt as _, TintColor, prelude::*};
use util::ResultExt as _;

use super::{GitOutcome, InspectorMenu, ThreadInspector};
use crate::agent_view::format_elapsed;

/// A push on its way, after its commit.
pub(super) struct Pushing {
    /// The commit it pushes, for the outcome.
    sha: String,
    started: SystemTime,
    /// Stop was clicked and is on its way.
    stopping: bool,
    /// Ticks "Pushing… 6s" each second.
    _ticker: Task<()>,
}

impl ThreadInspector {
    /// Pushes the branch the commit `sha` landed on, holding the block until git is done or
    /// stopped.
    pub(super) fn push(&mut self, sha: String, cx: &mut Context<Self>) {
        let request = self.client.read(cx).request(Request::GitPush {
            thread_id: self.thread_id,
        });
        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        self.pushing = Some(Pushing {
            sha,
            started: crate::clock::now(),
            stopping: false,
            _ticker: ticker,
        });
        self.busy = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                let Some(pushing) = this.pushing.take() else {
                    return;
                };
                let short: String = pushing.sha.chars().take(7).collect();
                let outcome = match result {
                    Ok(Response::GitPushed { stopped: false }) => {
                        GitOutcome::Done(format!("Committed and pushed {short}").into())
                    }
                    Ok(Response::GitPushed { stopped: true }) => {
                        GitOutcome::Done(format!("Committed {short}; push stopped").into())
                    }
                    Ok(response) => {
                        GitOutcome::Failed(format!("Unexpected answer: {response:?}").into())
                    }
                    Err(error) => GitOutcome::Failed(
                        format!("Committed {short}, but the push failed: {error:#}").into(),
                    ),
                };
                this.outcome = Some((InspectorMenu::Commit, outcome));
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    fn stop_push(&mut self, cx: &mut Context<Self>) {
        let Some(pushing) = &mut self.pushing else {
            return;
        };
        if pushing.stopping {
            return;
        }
        pushing.stopping = true;
        let request = self.client.read(cx).request(Request::StopGitPush {
            thread_id: self.thread_id,
        });
        cx.spawn(async move |this, cx| {
            // The push's own answer says it stopped; a Stop that failed lets it be tried again.
            if let Err(error) = request.await {
                log::warn!("couldn't stop the push: {error:#}");
                this.update(cx, |this, cx| {
                    if let Some(pushing) = &mut this.pushing {
                        pushing.stopping = false;
                        cx.notify();
                    }
                })
                .log_err();
            }
        })
        .detach();
        cx.notify();
    }

    /// The Commit block's footer while it pushes: how long it has, and Stop.
    pub(super) fn render_pushing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pushing = self.pushing.as_ref()?;
        let elapsed = format_elapsed(crate::clock::elapsed(pushing.started));
        Some(
            h_flex()
                .debug_selector(|| "inspector-pushing".into())
                .gap_1()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            Icon::new(IconName::LoadCircle)
                                .size(IconSize::XSmall)
                                .color(Color::Muted)
                                .with_rotate_animation(2),
                        )
                        .child(
                            Label::new(format!("Pushing… {elapsed}"))
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                )
                .child(
                    div().debug_selector(|| "inspector-push-stop".into()).child(
                        Button::new("inspector-push-stop", "Stop")
                            .style(ButtonStyle::Tinted(TintColor::Error))
                            .label_size(LabelSize::Small)
                            .start_icon(Icon::new(IconName::Stop).size(IconSize::XSmall))
                            .disabled(pushing.stopping)
                            .on_click(cx.listener(|this, _, _, cx| this.stop_push(cx))),
                    ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
impl ThreadInspector {
    /// Pushes again as if commit `sha` had just landed, for a test whose first push the
    /// server holds.
    pub(crate) fn push_for_test(&mut self, sha: String, cx: &mut Context<Self>) {
        self.push(sha, cx);
    }

    /// What the Commit block's outcome says, as its last commit or push left it.
    pub(crate) fn commit_outcome_for_test(&self) -> Option<String> {
        match &self.outcome {
            Some((InspectorMenu::Commit, GitOutcome::Done(text) | GitOutcome::Failed(text))) => {
                Some(text.to_string())
            }
            _ => None,
        }
    }
}
