//! The phone's thread header (`design/mobile-view`, topics 3 B and 11 A, mock
//! `conversation-A`): Back, the thread's title over its status and where it runs, and the ⋯
//! opening the thread's sheet — and the slim attention banner under it when another thread waits.

use gpui::{AnyElement, App, Context, px};
use projects::Thread;
use ui::prelude::*;

use super::Shell;
use super::mobile_header::chrome_icon_size;
use super::mobile_layers::MobileLayer;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::responsive::{SafeAreaInsets, TOUCH_TARGET_MIN};
use crate::status_marks::render_status_icon;

impl Shell {
    /// The header over a pushed thread, or over the `layer` in its place: a 52 px bar in the
    /// panel's color, higher where larger text needs it. A layer names itself, with the thread
    /// it's of under its name.
    pub(super) fn render_mobile_thread_header(
        &self,
        layer: Option<&MobileLayer>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let border = colors.border;
        let hover = colors.element_hover;
        let insets = SafeAreaInsets::current();
        let key = self.active_thread;
        let thread = key.and_then(|key| self.thread(key, cx));

        let title: SharedString = thread
            .as_ref()
            .map(|thread| thread.title.clone())
            .unwrap_or_else(|| "Thread".into())
            .into();
        let (heading, subline): (SharedString, SharedString) = match layer {
            Some(MobileLayer::File(viewer)) => {
                let viewer = viewer.read(cx);
                let folder = viewer.shown_folder(cx).filter(|folder| !folder.is_empty());
                (viewer.shown_name(), folder.unwrap_or(title))
            }
            Some(MobileLayer::Changes(_)) => ("Changes".into(), title),
            Some(MobileLayer::Terminals(_)) => ("Terminal".into(), title),
            None => {
                let parent = self.mobile_parent(cx).and_then(|key| self.thread(key, cx));
                let subline = match (parent, key.zip(thread.as_ref())) {
                    (Some(parent), _) => format!("Subthread of {}", parent.title).into(),
                    (None, Some((key, thread))) => self.thread_subline(key.machine, thread, cx),
                    (None, None) => SharedString::default(),
                };
                (title, subline)
            }
        };
        let status = key
            .filter(|_| layer.is_none())
            .and_then(|key| self.thread_status(key, cx));

        let back = div()
            .id("mobile-back-button")
            .debug_selector(|| "mobile-back-button".into())
            .w(px(44.))
            .h(px(44.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(hover))
            .on_click(cx.listener(|this, _, window, cx| this.mobile_back(window, cx)))
            .child(
                Icon::new(IconName::ChevronLeft)
                    .size(chrome_icon_size())
                    .color(Color::Accent),
            );

        let icon_button = |id: &'static str, label: &'static str, icon: IconName| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(gpui::Role::Button)
                .aria_label(label)
                .size(TOUCH_TARGET_MIN)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .active(move |style| style.bg(hover))
                .child(Icon::new(icon).size(chrome_icon_size()).color(Color::Muted))
        };
        // The thread's changes and its sheet. A terminal thread has no sheet, and what covers a
        // thread has its own buttons.
        let mut buttons: Vec<AnyElement> = Vec::new();
        match (layer, self.active_agent_view()) {
            (Some(MobileLayer::File(viewer)), _) => {
                let tools = viewer.update(cx, |viewer, cx| viewer.render_tools(true, cx));
                buttons.push(tools);
            }
            (Some(_), _) => {}
            (None, view) => {
                let is_draft = thread.as_ref().is_some_and(|thread| thread.is_draft);
                if !is_draft && key.is_some_and(|key| self.has_changes(key, cx)) {
                    buttons.push(
                        icon_button("mobile-changes", "Review Changes", IconName::Diff)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_diff(&crate::ToggleDiff, window, cx)
                            }))
                            .into_any_element(),
                    );
                }
                if let Some(view) = view {
                    buttons.push(
                        icon_button("mobile-thread-menu", "Thread Menu", IconName::Ellipsis)
                            .on_click(cx.listener(move |_, _, window, cx| {
                                view.update(cx, |view, cx| {
                                    view.open_phone_sheet(
                                        crate::agent_view::PhoneSheet::ThreadMenu,
                                        window,
                                        cx,
                                    );
                                });
                            }))
                            .into_any_element(),
                    );
                }
            }
        }

        v_flex()
            .id("mobile-thread-header")
            .debug_selector(|| "mobile-thread-header".into())
            .flex_none()
            .w_full()
            .bg(colors.panel_background)
            .pt(insets.top)
            .child(
                h_flex()
                    .min_h(px(52.))
                    .px(px(8.))
                    .gap(px(4.))
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(back)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .px(px(4.))
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(rems_from_px(16_f32))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(heading),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(4.))
                                    .items_center()
                                    .text_size(rems_from_px(11_f32))
                                    .text_color(colors.text_muted)
                                    .children(status.map(|status| render_status_icon(status)))
                                    .child(div().flex_1().min_w_0().truncate().child(subline)),
                            ),
                    )
                    .children(buttons),
            )
            .into_any_element()
    }

    /// The bar of the thread under the one the edge swipe moves: its title alone.
    pub(super) fn render_mobile_bar_under(&self, title: SharedString, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        div()
            .w_full()
            .flex_none()
            .bg(colors.panel_background)
            .pt(SafeAreaInsets::current().top)
            .child(
                h_flex()
                    .min_h(px(52.))
                    .pl(px(60.))
                    .pr(px(16.))
                    .border_b_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(rems_from_px(16_f32))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            )
            .into_any_element()
    }

    /// "{agent name} · {project name} · {machine label}": the agent only once it's known, and
    /// the project only for a thread in one, and the machine only among several.
    pub(super) fn thread_subline(
        &self,
        machine: MachineId,
        thread: &Thread,
        cx: &App,
    ) -> SharedString {
        let machines = self.machines.read(cx);
        let project = machines
            .thread_project(machine, thread, cx)
            .and_then(|project| {
                let store = machines.projects(machine, cx)?;
                let project = store.read(cx).project(project)?;
                Some(machines.project_label(machine, project, cx))
            });
        let parts: Vec<SharedString> = [self.who_runs_in(machine, thread, cx), project]
            .into_iter()
            .flatten()
            .chain((machines.clients().len() > 1).then(|| machines.label(machine, cx)))
            .collect();
        parts.join(" · ").into()
    }

    /// The name of the thread's agent, or of the CLI running in its terminal, else "Terminal".
    fn who_runs_in(&self, machine: MachineId, thread: &Thread, cx: &App) -> Option<SharedString> {
        let client = self.machines.read(cx).client(machine, cx)?;
        let client = client.read(cx);
        if thread.terminal.is_some() {
            let store = client.projects().read(cx);
            let agent = store.terminal_agent(thread.id);
            return Some(agent.map_or("Terminal".into(), |name| name.to_string().into()));
        }
        let agent_id = agentz_protocol::agents::AgentId::new(thread.agent_id.clone()?);
        let registry = client.registry().read(cx);
        Some(registry.agent(&agent_id)?.name().clone())
    }

    /// The thread's status, for the icon under its title.
    fn thread_status(&self, key: ThreadKey, cx: &App) -> Option<ThreadStatus> {
        self.machines
            .read(cx)
            .projects(key.machine, cx)
            .and_then(|store| store.read(cx).thread_status(key.thread))
    }

    /// The slim banner under the header when another thread waits (mock `questions-A`), in the
    /// color of what it waits for (`design/consistency`, topic 1): its status's icon, the text
    /// and a chevron; a tap opens that thread.
    pub(super) fn render_mobile_attention_banner(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let waiting = self.other_waiting_thread(cx)?;
        let needs = waiting.needs();
        let WaitingThread {
            key, status, title, ..
        } = waiting;
        let colors = cx.theme().colors();
        let color = status.color().color(cx);
        Some(
            h_flex()
                .id("mobile-attention-banner")
                .debug_selector(|| "mobile-attention-banner".into())
                .w_full()
                .min_h(TOUCH_TARGET_MIN)
                .px(px(14.))
                .gap(px(8.))
                .items_center()
                .bg(color.opacity(0.12))
                .border_b_1()
                .border_color(color.opacity(0.35))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_thread(key, window, cx);
                }))
                .child(render_status_icon(status))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(5.))
                        .text_size(rems_from_px(14_f32))
                        .text_color(colors.text)
                        .child(div().min_w_0().truncate().child(title))
                        .child(div().flex_none().text_color(colors.text_muted).child(needs)),
                )
                .child(
                    Icon::new(IconName::ChevronRight)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        )
    }

    /// The other threads that wait for the user, for the slim banner under the phone's header:
    /// the one to open, an approval before a question, and how many wait beside it. From one that
    /// waits too it's the next, so pressing it again and again goes through them all.
    fn other_waiting_thread(&self, cx: &App) -> Option<WaitingThread> {
        let machines = self.machines.read(cx);
        let shown = self.active_thread.filter(|_| self.mobile_showing_thread);
        let mut waiting: Vec<_> = machines.waiting_threads(cx).collect();
        // An approval before a question, then as the list has them.
        waiting.sort_by(|a, b| {
            let is_question = |status| status != ThreadStatus::PendingApproval;
            is_question(a.1)
                .cmp(&is_question(b.1))
                .then_with(|| machines.compare_in_list((a.0, a.2), (b.0, b.2), cx))
        });
        let shown = waiting.iter().position(|(machine, _, thread)| {
            shown
                == Some(ThreadKey {
                    machine: *machine,
                    thread: thread.id,
                })
        });
        if let Some(shown) = shown {
            waiting.rotate_left(shown);
            waiting.remove(0);
        }
        let others = waiting.len().saturating_sub(1);
        let (machine, status, thread) = waiting.into_iter().next()?;
        Some(WaitingThread {
            key: ThreadKey {
                machine,
                thread: thread.id,
            },
            status,
            title: thread.title.clone().into(),
            others,
        })
    }
}

/// The thread the banner of a phone's header opens.
struct WaitingThread {
    key: ThreadKey,
    status: ThreadStatus,
    title: SharedString,
    /// How many more threads wait for the user.
    others: usize,
}

impl WaitingThread {
    /// What it waits for, and how many others wait too: "needs approval, 2 more waiting".
    fn needs(&self) -> String {
        let needs = match self.status {
            ThreadStatus::PendingApproval => "needs approval",
            _ => "needs input",
        };
        match self.others {
            0 => needs.into(),
            others => format!("{needs}, {others} more"),
        }
    }
}
