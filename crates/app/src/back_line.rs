//! The way back to a thread from what has its place (`design/small-and-wide`, topic 1 A): a line at the
//! head of the column at the right with ‹, the thread's agent with its state, and its name, all
//! of it one button. It stands over a file's explorer, the changed files and the terminals
//! (`shell/full_place.rs`). A subthread's own panel has none: its lineage has the parent.

use gpui::{App, Stateful};
use ui::prelude::*;

use crate::machines::{Machines, ThreadKey};
use crate::sidebar::status_color;
use crate::subthread_rows::thread_agent_icon;
use crate::thread_inspector::rows;

/// The line's height, and what's around it in the column, as drawn.
const LINE_HEIGHT: Pixels = px(32.);
const LINE_MARGIN: Pixels = px(6.);

/// The line, for the caller to say what a click does. The agent's logo is in its own color,
/// with a dot in its state's color at the corner: what's open covers the thread, and this says
/// whether it works or needs the user (topic 13).
pub(crate) fn render_back_line(key: ThreadKey, cx: &App) -> Stateful<Div> {
    let store = Machines::global(cx).read(cx).projects(key.machine, cx);
    let store = store.as_ref().map(|store| store.read(cx));
    let thread = store.and_then(|store| store.thread(key.thread));
    let title: SharedString =
        thread.map_or_else(|| "Thread".into(), |thread| thread.title.clone().into());
    let icon = match thread {
        Some(thread) if thread.terminal.is_none() => thread_agent_icon(thread, cx),
        Some(_) => Icon::new(IconName::Terminal).color(Color::Muted),
        None => Icon::new(IconName::Bot).color(Color::Muted),
    };
    let status = store.and_then(|store| store.thread_status(key.thread));
    let under = cx.theme().colors().panel_background;
    let agent = div()
        .relative()
        .flex_none()
        .size(IconSize::Small.rems())
        .child(icon.size(IconSize::Small))
        .children(status.map(|status| {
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
        }));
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
        .child(agent)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(rows::row_label(title, cx).color(Color::Default).truncate()),
        )
}
