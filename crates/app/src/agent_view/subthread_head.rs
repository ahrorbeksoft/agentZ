//! What heads an open subthread: the parent in its breadcrumb, and the breadcrumb line of one
//! in a tab or a pane, which has no header. Under them it's a conversation as any other, which
//! says how it stands; its composer stops it.

use gpui::{AnyElement, Context};
use ui::{Tooltip, prelude::*};

use crate::machines::ThreadKey;

use super::header::{MAX_THREAD_CRUMB_WIDTH, MIN_THREAD_CRUMB_WIDTH, render_thread_crumb};
use super::{AgentView, OpenParentThread};

/// A breadcrumb line narrower than this, in a small workspace pane, keeps little of the
/// titles.
const NARROW_CRUMB_LINE: Pixels = px(380.);
/// A breadcrumb line in a tab or a pane, which has no header of its own.
const CRUMB_LINE_HEIGHT: Pixels = px(34.);

impl AgentView {
    /// The breadcrumb line of a subthread in the panel's tab or a workspace pane, whose tab or
    /// pane header has only its mark and title: its parent, which a click goes to, and its own
    /// title.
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
