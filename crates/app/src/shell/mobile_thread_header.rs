//! The phone's thread header (`design/mobile-view`, topics 3 B and 11 A, mock
//! `conversation-A`): Back, the thread's title over its status and where it runs, and the ⋯
//! opening the thread's sheet — then the slim attention banner when another thread waits.

use gpui::{AnyElement, App, Context, Hsla, px};
use ui::prelude::*;

use super::{Shell, ThreadView};
use crate::machines::ThreadKey;
use crate::project_store::ThreadStatus;
use crate::responsive::SafeAreaInsets;
use crate::sidebar::{AWAITING_INPUT_COLOR, render_status_dot};

impl Shell {
    /// The header over a pushed thread: 52 px bar, panel-coloured as every phone mock's
    /// header, then the attention banner.
    pub(super) fn render_mobile_thread_header(
        &self,
        bg: Hsla,
        attention_banner: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let border = colors.border;
        let hover = colors.element_hover;
        let insets = SafeAreaInsets::current();
        let has_diff = self.diff_panel.is_some();
        let key = self.active_thread;
        let thread = key.and_then(|key| self.thread(key, cx));

        // The title column: the thread's title over its status, agent, project and machine;
        // with the changes open, "Changes" over the title.
        let title = thread
            .as_ref()
            .map(|thread| thread.title.clone())
            .unwrap_or_else(|| "Thread".into());
        let (heading, subline): (SharedString, SharedString) = if has_diff {
            ("Changes".into(), title.into())
        } else {
            (title.into(), self.thread_subline(key, cx))
        };
        let status = key.and_then(|key| self.thread_status(key, cx));

        // Back closes the changes while they're open instead of leaving the thread.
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
            .on_click(cx.listener(|this, _, window, cx| {
                if this.diff_panel.is_some() {
                    this.toggle_diff(&crate::ToggleDiff, window, cx);
                } else {
                    this.mobile_go_back(window, cx);
                }
            }))
            .child(
                Icon::new(IconName::ChevronLeft)
                    .size(IconSize::Medium)
                    .color(Color::Accent),
            );

        // The ⋯ opens the thread's sheet. A terminal thread has none, and the changes have
        // their own chrome.
        let menu = key
            .and_then(|key| self.open_threads.get(&key))
            .and_then(|open| match &open.view {
                ThreadView::Agent(view) => Some(view.clone()),
                ThreadView::Terminal(_) => None,
            })
            .filter(|_| !has_diff)
            .map(|view| {
                div()
                    .id("mobile-thread-menu")
                    .debug_selector(|| "mobile-thread-menu".into())
                    .w(px(44.))
                    .h(px(44.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        view.update(cx, |view, cx| {
                            view.open_phone_sheet(
                                crate::agent_view::PhoneSheet::ThreadMenu,
                                window,
                                cx,
                            );
                        });
                    }))
                    .child(
                        Icon::new(IconName::Ellipsis)
                            .size(IconSize::Medium)
                            .color(Color::Default),
                    )
            });

        v_flex()
            .id("mobile-thread-header")
            .debug_selector(|| "mobile-thread-header".into())
            .flex_none()
            .w_full()
            .bg(bg)
            .pt(insets.top)
            .child(
                h_flex()
                    .h(px(52.))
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
                                    .text_size(px(16.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(heading),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(4.))
                                    .items_center()
                                    .text_size(px(11.))
                                    .text_color(colors.text_muted)
                                    .children(status.map(|status| render_status_dot(status, cx)))
                                    .child(div().flex_1().min_w_0().truncate().child(subline)),
                            ),
                    )
                    .children(menu),
            )
            .children(attention_banner)
            .into_any_element()
    }

    /// "{agent name} · {project name} · {machine label}" — the agent's display name, the
    /// project only for a thread in one.
    fn thread_subline(&self, key: Option<ThreadKey>, cx: &App) -> SharedString {
        let Some(key) = key else {
            return SharedString::default();
        };
        let machines = self.machines.read(cx);
        let agent = machines
            .client(key.machine, cx)
            .and_then(|client| {
                let thread = self.thread(key, cx)?;
                let agent_id = thread.agent_id?;
                client
                    .read(cx)
                    .registry()
                    .read(cx)
                    .agent(&agentz_protocol::agents::AgentId::new(agent_id))
                    .map(|agent| agent.name().clone())
            })
            .unwrap_or_else(|| "Agent".into());
        let store = machines.projects(key.machine, cx);
        let project_label = store.and_then(|store| {
            let store = store.read(cx);
            let thread = store.thread(key.thread)?;
            let project = store.project(thread.project_id)?;
            Some(
                crate::machines::Machines::global(cx)
                    .read(cx)
                    .project_label(key.machine, project, cx),
            )
        });
        let machine_label = machines.label(key.machine, cx);
        let mut parts = vec![agent.to_string()];
        if let Some(project) = project_label {
            parts.push(project.to_string());
        }
        parts.push(machine_label.to_string());
        parts.join(" · ").into()
    }

    /// The thread's status for the dot under its title.
    fn thread_status(&self, key: ThreadKey, cx: &App) -> Option<ThreadStatus> {
        self.machines
            .read(cx)
            .projects(key.machine, cx)
            .and_then(|store| store.read(cx).thread_status(key.thread))
    }

    /// The slim banner under the header when another thread waits (mock `questions-A`): its
    /// dot — warning for an approval, the awaiting-input purple for a question — the text
    /// and a chevron; a tap opens that thread.
    pub(super) fn render_mobile_attention_banner(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (key, status, text) = self.other_waiting_thread(cx)?;
        let colors = cx.theme().colors();
        let warning = cx.theme().status().warning;
        let dot_color = match status {
            ThreadStatus::PendingApproval => warning,
            _ => AWAITING_INPUT_COLOR.color(cx),
        };
        Some(
            h_flex()
                .id("mobile-attention-banner")
                .debug_selector(|| "mobile-attention-banner".into())
                .w_full()
                .h(px(40.))
                .px(px(14.))
                .gap(px(8.))
                .items_center()
                .bg(warning.opacity(0.12))
                .border_b_1()
                .border_color(warning.opacity(0.35))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_thread(key, window, cx);
                }))
                .child(
                    div()
                        .w(px(6.))
                        .h(px(6.))
                        .rounded_full()
                        .flex_none()
                        .bg(dot_color),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(colors.text)
                        .child(text),
                )
                .child(
                    Icon::new(IconName::ChevronRight)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        )
    }

    /// Another thread (not the currently visible one) that needs approval or input, for the
    /// slim banner under the mobile header (`design/mobile-view`, topic 11 A): "{agent name}
    /// on {machine label} needs approval" / "… needs input".
    pub(super) fn other_waiting_thread(
        &self,
        cx: &App,
    ) -> Option<(ThreadKey, ThreadStatus, SharedString)> {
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
            let agent = thread
                .agent_id
                .as_deref()
                .and_then(|agent_id| {
                    machines.client(machine, cx).and_then(|client| {
                        client
                            .read(cx)
                            .registry()
                            .read(cx)
                            .agent(&agentz_protocol::agents::AgentId::new(agent_id))
                            .map(|agent| agent.name().to_string())
                    })
                })
                .unwrap_or_else(|| "Agent".into());
            let machine_label = machines.label(machine, cx);
            let text: SharedString = format!("{agent} on {machine_label} {verb}").into();
            let is_more_urgent = status == ThreadStatus::PendingApproval;
            if best.is_none() || is_more_urgent {
                best = Some((key, status, text));
                if is_more_urgent {
                    break;
                }
            }
        }
        best
    }
}
