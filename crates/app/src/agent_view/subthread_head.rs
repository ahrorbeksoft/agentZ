//! The breadcrumb line of a thread in a tab, which has no header: its project or its parent, then
//! its name, which opens its menu. And the parent in a subthread's breadcrumb. Under them it's a
//! conversation as any other, which says how it stands; its composer stops it.

use gpui::{AnyElement, Context};
use ui::{Tooltip, prelude::*};

use crate::machines::ThreadKey;

use super::header::{
    MAX_THREAD_CRUMB_WIDTH, MIN_THREAD_CRUMB_WIDTH, render_crumb_slash, render_thread_crumb,
};
use super::{AgentView, OpenParentThread, TOOLBAR_HEIGHT};

/// A breadcrumb line narrower than this, in a small group of tabs, keeps little of the titles.
const NARROW_CRUMB_LINE: Pixels = px(380.);

impl AgentView {
    /// The breadcrumb line under the tabs: a subthread's or subchat's parent, which a click goes
    /// to, or another thread's project, then the thread's name with its menu. The thread's own
    /// tab is its header, so only its parent needs the line.
    pub(super) fn render_crumb_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.in_mobile_shell || !(self.is_panel_tab || self.is_own_tab) {
            return None;
        }
        let parent = self.parent(cx);
        if self.is_own_tab && parent.is_none() {
            return None;
        }
        let is_narrow = self.is_narrower_than(NARROW_CRUMB_LINE);
        Some(
            h_flex()
                .debug_selector(|| "thread-crumb-line".into())
                .w_full()
                .h(TOOLBAR_HEIGHT)
                .flex_none()
                .px_2()
                .gap_1()
                .border_b_1()
                .border_color(cx.theme().colors().border)
                .map(|line| match parent {
                    Some(parent) => line
                        .child(self.render_parent_crumb(parent, true, cx))
                        .child(render_crumb_slash()),
                    None => line.children(self.render_home(!is_narrow, cx)),
                })
                .child(
                    h_flex()
                        .debug_selector(|| "thread-header-child-title".into())
                        .flex_auto()
                        .min_w(if is_narrow { px(60.) } else { px(90.) })
                        .child(self.render_title(cx)),
                )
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
}
