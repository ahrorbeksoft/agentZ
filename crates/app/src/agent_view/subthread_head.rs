//! What heads an open subthread (`design/small-and-wide`, topic 42 A): its state, its time and
//! Stop at the end of the header's breadcrumb, and the breadcrumb line of one in a tab or a
//! pane, which has no header. Under them it's a conversation as any other.

use gpui::{AnyElement, App, Context};
use ui::{Tooltip, prelude::*};

use crate::machines::ThreadKey;
use crate::subthread_state::{SubthreadMark, SubthreadState, render_state_words, state_time};

use super::format::format_duration;
use super::header::{MAX_THREAD_CRUMB_WIDTH, MIN_THREAD_CRUMB_WIDTH, render_thread_crumb};
use super::{AgentView, OpenParentThread};

/// A breadcrumb line narrower than this, in a small workspace pane, keeps little of the
/// titles, or Stop at its end is cut off.
const NARROW_CRUMB_LINE: Pixels = px(380.);
/// A breadcrumb line in a tab or a pane, which has no header of its own.
const CRUMB_LINE_HEIGHT: Pixels = px(34.);

impl AgentView {
    /// The state, how long it has worked and Stop, at the end of a subthread's breadcrumb.
    pub(super) fn render_subthread_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let store = self.store.read(cx);
        let thread = store.thread(self.thread_id)?;
        let state = SubthreadState::of(store, thread)?;
        let task = thread.task.as_ref()?;
        let time = state_time(state, thread).map(format_duration);
        // An agent's own subagent only when its agent lets it be stopped.
        let can_stop = state.is_live() && (!task.is_agents_own() || task.can_stop());
        Some(
            h_flex()
                .debug_selector(|| "subthread-status".into())
                .flex_none()
                .gap_2()
                .child(render_state_words(state, state.words(thread), time))
                .when(can_stop, |status| {
                    status.child(
                        div().debug_selector(|| "subthread-stop".into()).child(
                            Button::new("stop-subthread", "Stop")
                                .style(ButtonStyle::Outlined)
                                .size(ButtonSize::Compact)
                                .label_size(LabelSize::Small)
                                .start_icon(
                                    Icon::new(IconName::Stop)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.stop_turn(cx))),
                        ),
                    )
                })
                .into_any_element(),
        )
    }

    /// The breadcrumb line of a subthread in the panel's tab or a workspace pane, whose tab or
    /// pane header has only its mark and title: its parent, which a click goes to, its own
    /// title, how it stands and Stop.
    pub(super) fn render_crumb_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_in_pane || self.in_mobile_shell || !self.is_subthread(cx) {
            return None;
        }
        let parent = self.parent(cx)?;
        let colors = cx.theme().colors();
        Some(
            h_flex()
                .debug_selector(|| "subthread-crumb-line".into())
                .w_full()
                .h(CRUMB_LINE_HEIGHT)
                .flex_none()
                .pl_2()
                .pr_2()
                .gap_1()
                .border_b_1()
                .border_color(colors.border)
                .child(self.render_parent_crumb(parent, true, cx))
                .child(
                    Label::new("/")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
                .child(
                    div()
                        .debug_selector(|| "thread-header-child-title".into())
                        .min_w(if self.is_narrower_than(NARROW_CRUMB_LINE) {
                            px(60.)
                        } else {
                            px(90.)
                        })
                        .px_1()
                        .child(
                            Label::new(self.title.clone())
                                .size(LabelSize::Custom(rems_from_px(13_f32)))
                                .weight(gpui::FontWeight::MEDIUM)
                                .truncate(),
                        ),
                )
                .child(div().flex_1())
                .children(self.render_subthread_status(cx))
                .into_any_element(),
        )
    }

    /// The parent in a subthread's breadcrumb: a click goes to it.
    pub(super) fn render_parent_crumb(
        &self,
        parent: ThreadKey,
        in_line: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focus_handle = self.focus_handle.clone();
        let lead = in_line.then(|| {
            Icon::new(IconName::ChevronLeft)
                .size(IconSize::Small)
                .color(Color::Muted)
        });
        render_thread_crumb("thread-header-parent", lead, self.parent_title(cx), cx)
            .map(|crumb| {
                if in_line {
                    // The parent's title gives way first: the subthread's own says more.
                    let is_narrow = self.is_narrower_than(NARROW_CRUMB_LINE);
                    let mut crumb = crumb.min_w(if is_narrow { px(44.) } else { px(92.) });
                    crumb.style().flex_shrink = Some(1000.);
                    crumb
                } else {
                    crumb
                        .min_w(MIN_THREAD_CRUMB_WIDTH)
                        .max_w(MAX_THREAD_CRUMB_WIDTH)
                }
            })
            .tooltip(move |_, cx| {
                Tooltip::for_action_in("Open Parent Thread", &OpenParentThread, &focus_handle, cx)
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open_thread(parent, cx)))
            .into_any_element()
    }

    pub(super) fn subthread_mark(&self, background: gpui::Hsla, cx: &App) -> Option<SubthreadMark> {
        let store = self.store.read(cx);
        SubthreadMark::of(store, store.thread(self.thread_id)?, background, cx)
    }
}
