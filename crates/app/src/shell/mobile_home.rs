//! Phone home screen (`design/mobile-view`, topics 4 C, 11 A, 14 B/D, 16 A/D):
//! sorts threads into **Needs you**, **Running**, and **Recent** with touch-friendly rows,
//! visible quick-archive buttons, pull/tap-to-refresh reconnection, and the slim attention
//! banner shown under the header when another thread needs input.

use gpui::{AnyElement, App, Context, Hsla, MouseButton, Window};
use projects::Thread;
use ui::prelude::*;

use super::Shell;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::responsive::{SafeAreaInsets, TOUCH_TARGET_MIN};
use crate::sidebar::{
    AWAITING_INPUT_COLOR, format_relative_time, render_status_dot, thread_agent_icon,
};

struct MobileThreadRow {
    key: ThreadKey,
    thread: Thread,
    status: Option<ThreadStatus>,
    project_label: SharedString,
    machine_label: Option<String>,
}

impl Shell {
    /// Another thread (not the currently visible one) that needs approval or input, for the slim
    /// banner under the mobile header (`design/mobile-view`, topic 11 A).
    pub(super) fn other_waiting_thread(&self, cx: &App) -> Option<(ThreadKey, SharedString)> {
        let machines = self.machines.read(cx);
        let mut best: Option<(ThreadKey, ThreadStatus, SharedString)> = None;
        for (machine, thread) in machines.active_threads(cx) {
            let key = ThreadKey {
                machine,
                thread: thread.id,
            };
            if self.mobile_showing_thread && self.active_thread == Some(key) {
                continue;
            }
            let Some(status) = machines
                .projects(machine, cx)
                .and_then(|store| store.read(cx).thread_status(thread.id))
            else {
                continue;
            };
            if !matches!(
                status,
                ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput
            ) {
                continue;
            }
            let verb = match status {
                ThreadStatus::PendingApproval => "needs approval",
                _ => "needs input",
            };
            let agent = thread.agent_id.as_deref().unwrap_or("Agent");
            let machine_name = machines.label(machine, cx);
            let text: SharedString = if machine == MachineId::Local {
                format!("{agent} · {} {verb}", thread.title).into()
            } else {
                format!("{agent} on {machine_name} {verb}").into()
            };
            let is_more_urgent = status == ThreadStatus::PendingApproval;
            if best.is_none() || is_more_urgent {
                best = Some((key, status, text));
                if is_more_urgent {
                    break;
                }
            }
        }
        best.map(|(key, _, text)| (key, text))
    }

    /// Reconnects every machine and refreshes lists (mobile pull/tap-to-refresh, topic 14 D).
    pub(super) fn mobile_refresh_all(&mut self, cx: &mut Context<Self>) {
        let clients = self.machines.read(cx).clients().to_vec();
        for client in clients {
            client.update(cx, |client, _| client.retry());
        }
        if let Some(account) = crate::user_account::UserAccountStore::try_global(cx) {
            account.update(cx, |account, cx| account.sync_now(cx));
        }
        cx.notify();
    }

    pub(super) fn mobile_go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mobile_showing_thread {
            self.mobile_showing_thread = false;
            self.diff_panel = None;
            self._diff_panel_events = None;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// The phone home screen: Needs you, Running, and Recent (`design/mobile-view`, topic 4 C).
    pub(super) fn render_mobile_home(
        &self,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machines = self.machines.read(cx);
        if machines.clients().is_empty() || machines.project_groups(cx).is_empty() {
            return self.render_welcome(cx).into_any_element();
        }

        let scope = machines.scope(cx);
        let mut needs_you = Vec::new();
        let mut running = Vec::new();
        let mut recent = Vec::new();

        for (machine, thread) in machines.active_threads(cx) {
            let Some(store_entity) = machines.projects(machine, cx) else {
                continue;
            };
            let store = store_entity.read(cx);
            let project_id = store.thread_project(thread.id);
            let in_scope = match &scope {
                crate::machines::Scope::All => true,
                crate::machines::Scope::Chats => project_id.is_none(),
                crate::machines::Scope::Group(group_key) => project_id.is_some_and(|pid| {
                    machines
                        .group(group_key, cx)
                        .is_some_and(|group| group.contains(machine, pid))
                }),
            };
            if !in_scope {
                continue;
            }
            let status = store.thread_status(thread.id);
            let project_label = project_id
                .and_then(|pid| store.project(pid))
                .map(|p| machines.project_label(machine, p, cx))
                .unwrap_or_else(|| "Chat".into());
            let machine_label =
                (machine != MachineId::Local).then(|| machines.label(machine, cx).to_string());
            let row = MobileThreadRow {
                key: ThreadKey {
                    machine,
                    thread: thread.id,
                },
                thread,
                status,
                project_label,
                machine_label,
            };
            match status {
                Some(ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput) => {
                    needs_you.push(row);
                }
                Some(ThreadStatus::Working | ThreadStatus::Waiting) => {
                    running.push(row);
                }
                _ => {
                    recent.push(row);
                }
            }
        }

        let by_newest = |a: &MobileThreadRow, b: &MobileThreadRow| {
            let a_t = a.thread.last_activity_at.or(a.thread.created_at);
            let b_t = b.thread.last_activity_at.or(b.thread.created_at);
            b_t.cmp(&a_t)
        };
        needs_you.sort_by(by_newest);
        running.sort_by(by_newest);
        recent.sort_by(by_newest);

        let editor_bg = cx.theme().colors().editor_background;
        let border = cx.theme().colors().border;
        let insets = SafeAreaInsets::current();

        let action_bar = h_flex()
            .w_full()
            .px_3()
            .py_2()
            .gap_2()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(border)
            .child(
                Button::new("mobile-home-refresh", "Refresh")
                    .start_icon(Icon::new(IconName::RotateCw).size(IconSize::Small))
                    .style(ButtonStyle::Subtle)
                    .on_click(cx.listener(|this, _, _, cx| this.mobile_refresh_all(cx))),
            )
            .child(
                Button::new("mobile-home-new-thread", "New Thread")
                    .start_icon(Icon::new(IconName::Plus).size(IconSize::Small))
                    .style(ButtonStyle::Filled)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_new_thread_modal(window, cx)),
                    ),
            );

        let mut list = v_flex()
            .id("mobile-home-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px_3()
            .pt_3()
            .pb(px(24.) + insets.bottom)
            .gap_4();

        if needs_you.is_empty() && running.is_empty() && recent.is_empty() {
            list = list.child(
                v_flex()
                    .w_full()
                    .py_12()
                    .items_center()
                    .gap_2()
                    .child(Label::new("No threads yet").color(Color::Muted))
                    .child(
                        Button::new("mobile-empty-new-thread", "Start a New Thread")
                            .style(ButtonStyle::Filled)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_new_thread_modal(window, cx)
                            })),
                    ),
            );
        } else {
            if !needs_you.is_empty() {
                list = list.child(self.render_mobile_section(
                    "Needs you",
                    Color::Warning,
                    needs_you,
                    cx,
                ));
            }
            if !running.is_empty() {
                list =
                    list.child(self.render_mobile_section("Running", Color::Accent, running, cx));
            }
            if !recent.is_empty() {
                list = list.child(self.render_mobile_section("Recent", Color::Muted, recent, cx));
            }
        }

        v_flex()
            .debug_selector(|| "mobile-home".into())
            .flex_1()
            .min_h_0()
            .w_full()
            .bg(editor_bg)
            .child(action_bar)
            .child(list)
            .into_any_element()
    }

    fn render_mobile_section(
        &self,
        title: &'static str,
        title_color: Color,
        rows: Vec<MobileThreadRow>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = rows.len();
        let colors = cx.theme().colors();
        let surface = colors.surface_background;
        let border = colors.border;

        v_flex()
            .w_full()
            .gap_1p5()
            .child(
                h_flex()
                    .px_1()
                    .gap_2()
                    .items_center()
                    .child(
                        Label::new(title.to_ascii_uppercase())
                            .size(LabelSize::XSmall)
                            .color(title_color),
                    )
                    .child(
                        Label::new(count.to_string())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(surface)
                    .overflow_hidden()
                    .children(rows.into_iter().enumerate().map(|(ix, row)| {
                        self.render_mobile_thread_row(title, ix, ix > 0, row, cx)
                    })),
            )
            .into_any_element()
    }

    fn render_mobile_thread_row(
        &self,
        section: &'static str,
        index: usize,
        has_top_border: bool,
        row: MobileThreadRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let hover_bg = colors.element_hover;
        let border = colors.border;
        let key = row.key;
        let time = row
            .thread
            .last_activity_at
            .or(row.thread.created_at)
            .map(|t| format_relative_time(t, crate::clock::now()));
        let subtitle = match (&row.machine_label, time) {
            (Some(machine), Some(time)) => format!("{} · {} · {time}", row.project_label, machine),
            (Some(machine), None) => format!("{} · {}", row.project_label, machine),
            (None, Some(time)) => format!("{} · {time}", row.project_label),
            (None, None) => row.project_label.to_string(),
        };
        let agent_icon = thread_agent_icon(row.key.machine, &row.thread, Color::Muted, cx);
        let badge: Option<(&'static str, Hsla)> = match row.status {
            Some(ThreadStatus::PendingApproval) => Some(("Approval", cx.theme().status().warning)),
            Some(ThreadStatus::AwaitingInput) => Some(("Question", AWAITING_INPUT_COLOR.color(cx))),
            _ => None,
        };
        let status_dot = row.status.map(|s| render_status_dot(s, cx));

        h_flex()
            .id(SharedString::from(format!("mobile-row-{section}-{index}")))
            .w_full()
            .min_h(px(56.))
            .px_3()
            .py_2()
            .gap_3()
            .items_center()
            .when(has_top_border, |el| el.border_t_1().border_color(border))
            .hover(|s| s.bg(hover_bg))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_thread(key, window, cx);
            }))
            .child(
                div()
                    .flex_none()
                    .relative()
                    .child(agent_icon)
                    .when_some(status_dot, |el, dot| {
                        el.child(div().absolute().bottom(px(-2.)).right(px(-2.)).child(dot))
                    }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(Label::new(row.thread.title).truncate()),
                            )
                            .when_some(badge, |el, (text, color)| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(color.opacity(0.16))
                                        .child(
                                            Label::new(text)
                                                .size(LabelSize::XSmall)
                                                .color(Color::Warning),
                                        ),
                                )
                            }),
                    )
                    .child(
                        Label::new(subtitle)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .child(
                // Visible Archive button on touch screens (no hover-only controls, topic 16 A).
                div()
                    .id(SharedString::from(format!(
                        "mobile-archive-{section}-{index}"
                    )))
                    .size(TOUCH_TARGET_MIN)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .hover(|s| s.bg(hover_bg))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(store) = this.machines.read(cx).projects(key.machine, cx) {
                            store.update(cx, |store, cx| {
                                store.archive_thread(key.thread, cx);
                            });
                        }
                    }))
                    .child(
                        Icon::new(IconName::Archive)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .into_any_element()
    }
}
