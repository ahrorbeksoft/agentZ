//! The way back to a thread in Full Screen (`design/small-and-wide`, topic 1 A): a line at the
//! head of the column at the right with ‹, the thread's agent with its state, and its name, all
//! of it one button. It stands over a file's explorer, the changed files and the terminals
//! (`shell/full_place.rs`), and over a subthread's own panel (`agent_view/thread_panel.rs`).

use gpui::{App, Stateful};
use ui::prelude::*;

use crate::machines::{Machines, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::sidebar::status_color;
use crate::subthread_rows::thread_agent_icon;
use crate::thread_inspector::rows;

/// The line's height, and what's around it in the column, as drawn.
const LINE_HEIGHT: Pixels = px(32.);
const LINE_MARGIN: Pixels = px(6.);

/// A thread as the way back names it.
pub(crate) struct BackTo {
    pub title: SharedString,
    icon: Icon,
    status: Option<ThreadStatus>,
}

impl BackTo {
    pub fn thread(key: ThreadKey, cx: &App) -> Self {
        let store = Machines::global(cx).read(cx).projects(key.machine, cx);
        let store = store.as_ref().map(|store| store.read(cx));
        let thread = store.and_then(|store| store.thread(key.thread));
        Self {
            title: thread.map_or_else(|| "Thread".into(), |thread| thread.title.clone().into()),
            icon: match thread {
                Some(thread) if thread.terminal.is_some() => Icon::new(IconName::Terminal),
                Some(thread) => thread_agent_icon(thread, cx),
                None => Icon::new(IconName::Bot),
            },
            status: store.and_then(|store| store.thread_status(key.thread)),
        }
    }

    /// The agent's logo, with a dot in its state's color at the corner: what's open covers the
    /// thread, and this says whether it works or needs the user (topic 13).
    pub fn render_agent(self, cx: &App) -> Div {
        let under = cx.theme().colors().panel_background;
        div()
            .relative()
            .flex_none()
            .size(IconSize::Small.rems())
            .child(self.icon.size(IconSize::Small).color(Color::Muted))
            .children(self.status.map(|status| {
                div()
                    .debug_selector(move || format!("back-status-{status:?}"))
                    .absolute()
                    .right(px(-3.))
                    .bottom(px(-3.))
                    .size(px(8.))
                    .rounded_full()
                    .border_2()
                    .border_color(under)
                    .bg(status_color(status).color(cx))
            }))
    }
}

/// The line, for the caller to say what a click does.
pub(crate) fn render_back_line(thread: ThreadKey, cx: &App) -> Stateful<Div> {
    let back = BackTo::thread(thread, cx);
    let title = back.title.clone();
    let hover = rows::row_hover(cx);
    h_flex()
        .id("back-line")
        .debug_selector(|| "back-line".into())
        .flex_none()
        .h(LINE_HEIGHT)
        .mx(LINE_MARGIN)
        .mb_1()
        .pl_1()
        .pr_2()
        .gap(px(7.))
        .rounded_md()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(
            Icon::new(IconName::ChevronLeft)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .child(back.render_agent(cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(rows::row_label(title, cx).color(Color::Default).truncate()),
        )
}
