//! The phone's dock of what's waiting (`design/mobile-view`, topics 10 and 11, mocks
//! `approvals-A` and `questions-A`): the first permission request as a card with
//! thumb-sized buttons, then each waiting question card, in place of the composer. On the
//! desktop the same requests are buttons inside their tool call's card.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use gpui::{AnyElement, Context, Entity, SharedString, Window, px};
use ui::prelude::*;

use agentz_protocol::thread::Entry;

use crate::thread_entity::AgentThread;
use crate::touch_controls::{touch_button, wrapping_touch_button};

use super::format::one_line;
use super::tool_call::{command_text, is_plan};
use super::{AgentView, MAX_CONTENT_WIDTH};
use crate::tool_calls::ToolCallKind;

impl AgentView {
    /// The dock over the composer's place: the approval card first, then every waiting
    /// conversation-scoped question card. `None` when nothing waits — the composer is drawn
    /// instead.
    pub(super) fn render_phone_dock(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.is_phone() {
            return None;
        }
        let permission = self.first_permission_request(cx);
        let cards: Vec<AnyElement> = self
            .elicitation_cards
            .iter()
            .filter(|card| {
                let card = card.read(cx);
                card.is_waiting() && !card.is_for_request()
            })
            .chain(
                self.asking_subthreads
                    .values()
                    .flat_map(|asking| asking.waiting_questions(cx)),
            )
            .map(|card| card.clone().into_any_element())
            .collect();
        if permission.is_none() && cards.is_empty() {
            return None;
        }
        let approval = permission.and_then(|(thread, tool_call_id)| {
            self.render_phone_approval(&thread, &tool_call_id, window, cx)
        });
        let insets = crate::responsive::SafeAreaInsets::current();
        let colors = cx.theme().colors();
        Some(
            div()
                .id("phone-dock")
                .debug_selector(|| "phone-dock".into())
                .w_full()
                .px(px(10.))
                .pt(px(8.))
                .pb(px(8.) + insets.bottom)
                .border_t_1()
                .border_color(colors.border)
                .bg(colors.editor_background)
                .max_h(self.view_height * 0.7)
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .w_full()
                        .max_w(MAX_CONTENT_WIDTH)
                        .mx_auto()
                        .gap(px(6.))
                        .children(approval)
                        .children(cards),
                )
                .into_any_element(),
        )
    }

    /// The first waiting request as the mock's approval card: what it asks, who asks when it
    /// isn't the agent itself, the detail in the inset block, and the answer buttons.
    fn render_phone_approval(
        &self,
        thread: &Entity<AgentThread>,
        tool_call_id: &acp::ToolCallId,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let request = thread.read(cx).permission_request(tool_call_id)?.clone();
        let tool_call = thread
            .read(cx)
            .entries()
            .iter()
            .find_map(|entry| match entry {
                Entry::ToolCall(tool_call) if &tool_call.id == tool_call_id => {
                    Some(tool_call.clone())
                }
                _ => None,
            });
        let title: SharedString = match &tool_call {
            Some(tool_call) if is_plan(tool_call) => "Approve this plan?".into(),
            Some(tool_call) => match tool_call.kind {
                acp::ToolKind::Execute => "Allow this command?".into(),
                acp::ToolKind::Edit | acp::ToolKind::Delete | acp::ToolKind::Move => {
                    "Allow this edit?".into()
                }
                acp::ToolKind::Fetch => "Allow this request?".into(),
                _ => "Allow this?".into(),
            },
            None => "Allow this?".into(),
        };

        let subthread = self
            .asking_subthreads
            .iter()
            .find(|(_, asking)| asking.thread() == thread)
            .map(|(thread_id, _)| *thread_id);
        // Who asks: the agent's own subagent (its card's description) or a subthread (its
        // title), each as the tail rows name them.
        let asker: Option<String> = if let Some(card) = &request.subagent_card {
            thread
                .read(cx)
                .entries()
                .iter()
                .find_map(|entry| match entry {
                    Entry::ToolCall(tool_call) if &tool_call.id == card => {
                        match ToolCallKind::of(tool_call) {
                            ToolCallKind::Subagent(subagent) => Some(subagent.description),
                            _ => Some(tool_call.title.clone()),
                        }
                    }
                    _ => None,
                })
        } else {
            subthread.and_then(|thread_id| {
                self.store
                    .read(cx)
                    .thread(thread_id)
                    .map(|thread| thread.title.clone())
            })
        };

        // A subthread's plan is in its conversation, not in this one, so the card has it.
        let plan = subthread
            .and_then(|thread_id| self.render_subthread_plan(thread_id, tool_call_id, window, cx));
        // The detail block: the command for a command, nothing for a plan (it's in the
        // conversation), else the request's own words.
        let detail: Option<String> = match &tool_call {
            Some(tool_call) if is_plan(tool_call) => None,
            Some(tool_call) if matches!(tool_call.kind, acp::ToolKind::Execute) => {
                let command = command_text(tool_call);
                (!command.is_empty()).then_some(command)
            }
            _ => {
                let words = one_line(&request.title);
                if !words.is_empty() {
                    Some(words)
                } else {
                    tool_call.as_ref().and_then(|tool_call: &ToolCall| {
                        (!tool_call.title.is_empty()).then(|| tool_call.title.clone())
                    })
                }
            }
        };

        // "1 of N": this thread's requests and the blocked subthreads' together.
        let waiting = self.thread.read(cx).state.permission_requests.len()
            + self
                .asking_subthreads
                .values()
                .map(|asking| asking.thread().read(cx).state.permission_requests.len())
                .sum::<usize>();

        let colors = cx.theme().colors();
        let warning = cx.theme().status().warning;
        let (panel_background, detail_fill, text_muted) = (
            colors.panel_background,
            colors.editor_background,
            colors.text_muted,
        );
        let buttons = self.render_phone_approval_buttons(
            thread,
            tool_call_id,
            &request.options,
            tool_call.as_ref(),
            cx,
        );
        Some(
            v_flex()
                .debug_selector(|| "phone-approval".into())
                .w_full()
                .rounded(px(14.))
                .border_1()
                .border_color(warning.opacity(0.5))
                .bg(panel_background)
                .overflow_hidden()
                .child(
                    h_flex()
                        .px(px(14.))
                        .pt(px(12.))
                        .pb(px(4.))
                        .gap(px(8.))
                        .child(
                            Icon::new(IconName::Shield)
                                .size(IconSize::Small)
                                .color(Color::Warning),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(14.))
                                .text_color(warning)
                                .child(title),
                        )
                        .when(waiting > 1, |this| {
                            this.child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(text_muted)
                                    .child(format!("1 of {waiting}")),
                            )
                        }),
                )
                .children(asker.map(|asker| {
                    div()
                        .px(px(14.))
                        .pb(px(2.))
                        .text_size(px(11.))
                        .text_color(text_muted)
                        .child(format!("{asker} asks"))
                }))
                .children(detail.map(|detail| {
                    div()
                        .debug_selector(|| "phone-approval-detail".into())
                        .mx(px(14.))
                        .my(px(6.))
                        .px(px(12.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(detail_fill)
                        .font_buffer(cx)
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .max_h(px(114.))
                        .id("phone-approval-detail")
                        .overflow_y_scroll()
                        .child(detail)
                }))
                .children(plan.map(|plan| {
                    div()
                        .debug_selector(|| "phone-approval-plan".into())
                        .px(px(14.))
                        .py(px(6.))
                        .child(plan)
                }))
                .child(buttons)
                .into_any_element(),
        )
    }

    /// The card's buttons (mock approvals-A): the short form one even row of Deny, Always,
    /// Allow when every option is a plain one of those; anything else stacked full width in
    /// the agent's own order and words.
    fn render_phone_approval_buttons(
        &self,
        thread: &Entity<AgentThread>,
        tool_call_id: &acp::ToolCallId,
        options: &[agentz_protocol::thread::PermissionOption],
        tool_call: Option<&ToolCall>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let short = options.len() <= 3
            && !tool_call.is_some_and(is_plan)
            && options.iter().all(|option| {
                matches!(
                    option.kind,
                    acp::PermissionOptionKind::RejectOnce
                        | acp::PermissionOptionKind::AllowAlways
                        | acp::PermissionOptionKind::AllowOnce
                ) && plain_option_name(option.kind, &option.name)
            })
            && distinct_kinds(options);
        let answer = |option_id: acp::PermissionOptionId| {
            let thread = thread.clone();
            let tool_call_id = tool_call_id.clone();
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                this.answer_permission(&thread, &tool_call_id, option_id.clone(), cx);
            })
        };
        let container = div()
            .debug_selector(|| "phone-approval-buttons".into())
            .px(px(12.))
            .pt(px(8.))
            .pb(px(12.));
        if short {
            // Deny, Always, Allow from the left, however the agent ordered them.
            let mut ordered: Vec<&agentz_protocol::thread::PermissionOption> = Vec::new();
            for kind in [
                acp::PermissionOptionKind::RejectOnce,
                acp::PermissionOptionKind::AllowAlways,
                acp::PermissionOptionKind::AllowOnce,
            ] {
                ordered.extend(options.iter().filter(|option| option.kind == kind));
            }
            let mut row = h_flex().w_full().gap(px(8.));
            for option in ordered.iter() {
                let label = match option.kind {
                    acp::PermissionOptionKind::RejectOnce => "Deny",
                    acp::PermissionOptionKind::AllowAlways => "Always",
                    _ => "Allow",
                };
                let index = options
                    .iter()
                    .position(|candidate| candidate.id == option.id)
                    .unwrap_or(0);
                let primary = option.kind == acp::PermissionOptionKind::AllowOnce;
                row = row.child(
                    div().flex_1().min_w_0().child(
                        touch_button(
                            SharedString::from(format!("phone-approval-option-{index}")),
                            label,
                            primary,
                            cx,
                        )
                        .debug_selector(move || format!("phone-approval-option-{index}"))
                        .on_click(answer(option.id.clone())),
                    ),
                );
            }
            container.child(row).into_any_element()
        } else {
            // The agent's own order and words; the first allow is the primary.
            let primary_index = options
                .iter()
                .position(|option| is_allow(option.kind))
                .unwrap_or(0);
            let mut column = v_flex().w_full().gap(px(8.));
            for (index, option) in options.iter().enumerate() {
                column = column.child(
                    wrapping_touch_button(
                        SharedString::from(format!("phone-approval-option-{index}")),
                        SharedString::from(option.name.clone()),
                        index == primary_index,
                        cx,
                    )
                    .debug_selector(move || format!("phone-approval-option-{index}"))
                    .on_click(answer(option.id.clone())),
                );
            }
            container.child(column).into_any_element()
        }
    }
}

fn is_allow(kind: acp::PermissionOptionKind) -> bool {
    matches!(
        kind,
        acp::PermissionOptionKind::AllowOnce | acp::PermissionOptionKind::AllowAlways
    )
}

fn distinct_kinds(options: &[agentz_protocol::thread::PermissionOption]) -> bool {
    let mut kinds: Vec<acp::PermissionOptionKind> =
        options.iter().map(|option| option.kind).collect();
    kinds.sort_by_key(|kind| format!("{kind:?}"));
    kinds.dedup();
    kinds.len() == options.len()
}

/// Whether the option's name is a plain word for its kind, so the short form can label the
/// buttons itself.
fn plain_option_name(kind: acp::PermissionOptionKind, name: &str) -> bool {
    let mut normalized = name.trim().to_lowercase();
    if normalized.ends_with('.') {
        normalized.pop();
    }
    let normalized = normalized.trim();
    match kind {
        acp::PermissionOptionKind::AllowOnce => {
            matches!(
                normalized,
                "allow" | "allow once" | "yes" | "yes, allow once" | "approve" | "ok"
            )
        }
        acp::PermissionOptionKind::AllowAlways => {
            matches!(
                normalized,
                "always" | "allow always" | "always allow" | "yes, always"
            )
        }
        acp::PermissionOptionKind::RejectOnce => {
            matches!(
                normalized,
                "deny" | "reject" | "reject once" | "no" | "decline" | "cancel"
            )
        }
        _ => false,
    }
}
