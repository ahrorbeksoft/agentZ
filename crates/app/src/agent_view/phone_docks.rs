//! The phone's dock of what's waiting (`design/mobile-view`, topics 10 and 11, mocks
//! `approvals-A` and `questions-A`): the first permission request as a card with
//! thumb-sized buttons, then each waiting question card, in place of the composer. On the
//! desktop the same requests are buttons inside their tool call's card.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use gpui::{AnyElement, App, Context, Entity, Pixels, SharedString, Window, px};
use ui::prelude::*;

use crate::elicitation_card::ElicitationCard;
use crate::project_store::ThreadStatus;
use crate::status_marks::render_status_icon;
use crate::thread_entity::AgentThread;
use crate::touch_controls::{touch_button, wrapping_touch_button};

use super::composer_notices::ComposerNotice;
use super::format::one_line;
use super::subthread_requests::requested_call;
use super::tool_call::{command_text, is_plan};
use super::{AgentView, MAX_CONTENT_WIDTH};

/// A thread lower than this has the keyboard, or the phone's own low side, under it.
const KEYBOARD_VIEW_HEIGHT: Pixels = px(480.);

impl AgentView {
    /// Whether something on a phone's dock waits for the user.
    pub(super) fn has_phone_dock(&self, cx: &App) -> bool {
        self.is_phone()
            && (self.first_permission_request(cx).is_some()
                || self.waiting_dock_cards(cx).next().is_some())
    }

    /// The questions the dock has, this thread's and its subthreads'.
    fn waiting_dock_cards<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = &'a Entity<ElicitationCard>> {
        self.elicitation_cards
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
    }

    /// What just began to wait takes the message box's place, unless something is typed there.
    pub(super) fn show_new_phone_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_dock = self.has_phone_dock(cx);
        let is_new = has_dock && !self.had_phone_dock;
        self.had_phone_dock = has_dock;
        if is_new && self.phone_composer_open && self.composer.read(cx).text().trim().is_empty() {
            self.put_phone_keyboard_away(window, cx);
        }
    }

    /// Whether an answer is being typed on the dock, over the keyboard: the card then has the
    /// room the composer rests in.
    pub(super) fn is_typing_in_dock(&self, window: &Window, cx: &App) -> bool {
        self.is_phone()
            && self.view_height < KEYBOARD_VIEW_HEIGHT
            && self
                .waiting_dock_cards(cx)
                .any(|card| card.read(cx).is_typing(window, cx))
    }

    /// While a message is written instead of an answer, what still waits as one line over the
    /// composer: a tap puts the keyboard away and brings the dock back.
    pub(super) fn render_phone_dock_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.phone_composer_open || !self.has_phone_dock(cx) {
            return None;
        }
        let status = if self.first_permission_request(cx).is_some() {
            ThreadStatus::PendingApproval
        } else {
            ThreadStatus::AwaitingInput
        };
        let color = status.color().color(cx);
        Some(
            h_flex()
                .id("phone-dock-line")
                .debug_selector(|| "phone-dock-line".into())
                .w_full()
                .flex_none()
                .h(px(44.))
                .px(px(14.))
                .gap(px(8.))
                .border_t_1()
                .border_color(color.opacity(0.35))
                .bg(color.opacity(0.12))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.put_phone_keyboard_away(window, cx);
                    this.phone_composer_open = false;
                    cx.notify();
                }))
                .child(render_status_icon(status))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(rems_from_px(14_f32))
                        .child(format!("{} is waiting for you", self.agent_name(cx))),
                )
                .child(
                    Icon::new(IconName::ChevronUp)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
        )
    }

    /// The dock over the composer: the approval card first, then every waiting
    /// conversation-scoped question card. `None` when nothing waits, or while a message is
    /// written instead. The composer rests under it, so the turn can still be stopped or
    /// told something else; with `is_last` the thread takes no messages and the dock ends the
    /// page. The composer's `notices` are a card at its top, which takes them.
    pub(super) fn render_phone_dock(
        &mut self,
        notices: &mut Vec<ComposerNotice>,
        is_last: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.has_phone_dock(cx) || (self.phone_composer_open && !is_last) {
            return None;
        }
        let max_part = if self.is_typing_in_dock(window, cx) {
            0.9
        } else {
            0.65
        };
        let permission = self.first_permission_request(cx);
        let cards: Vec<AnyElement> = self
            .waiting_dock_cards(cx)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .map(|card| {
                let room = self.view_height * max_part - px(8.);
                card.update(cx, |card, _| card.set_phone_room(room));
                card.into_any_element()
            })
            .collect();
        let approval = permission.and_then(|(thread, tool_call_id)| {
            self.render_phone_approval(&thread, &tool_call_id, window, cx)
        });
        let notices = self.render_place_card(std::mem::take(notices), None, window, cx);
        let insets = crate::responsive::SafeAreaInsets::current();
        let colors = cx.theme().colors();
        Some(
            div()
                .id("phone-dock")
                .debug_selector(|| "phone-dock".into())
                .w_full()
                .px(px(10.))
                .pt(px(8.))
                .when(is_last, |dock| dock.pb(px(8.) + insets.bottom))
                .border_t_1()
                .border_color(colors.border)
                .bg(colors.editor_background)
                .max_h(self.view_height * max_part)
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .w_full()
                        .max_w(MAX_CONTENT_WIDTH)
                        .mx_auto()
                        .gap(px(6.))
                        .children(notices)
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let request = thread.read(cx).permission_request(tool_call_id)?.clone();
        let asked = self.asked_permission_for(thread, tool_call_id, cx);
        let tool_call = match &asked {
            Some(asked) => self.asked_tool_call(asked, cx),
            None => requested_call(thread.read(cx), &request).map(|(_, call)| call.clone()),
        };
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

        // What a subthread asks for is in its conversation, not in this one, so the card has it.
        let (mut plan, mut diffs) = (None, Vec::new());
        if let Some((asked, tool_call)) = asked.as_ref().zip(tool_call.as_ref()) {
            if is_plan(tool_call) {
                plan = self.render_asked_plan(asked, window, cx);
            } else {
                diffs = self.render_asked_diffs(0, asked, tool_call, window, cx);
            }
        }
        // Who asks, when it isn't the thread's own agent.
        let asker = asked.map(|asked| asked.asker);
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
        let (panel_background, detail_fill, text_muted, border) = (
            colors.panel_background,
            colors.editor_background,
            colors.text_muted,
            colors.border,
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
                        .child(render_status_icon(ThreadStatus::PendingApproval))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(rems_from_px(14_f32))
                                .text_color(warning)
                                .child(title),
                        )
                        .when(waiting > 1, |this| {
                            this.child(
                                div()
                                    .flex_none()
                                    .text_size(rems_from_px(11_f32))
                                    .text_color(text_muted)
                                    .child(format!("1 of {waiting}")),
                            )
                        }),
                )
                .children(asker.map(|asker| {
                    div()
                        .px(px(14.))
                        .pb(px(2.))
                        .text_size(rems_from_px(11_f32))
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
                        .text_size(rems_from_px(13_f32))
                        .line_height(rems_from_px(19_f32))
                        .max_h(rems_from_px(114_f32))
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
                .when(!diffs.is_empty(), |card| {
                    card.child(
                        div()
                            .id("phone-approval-diff")
                            .debug_selector(|| "phone-approval-diff".into())
                            .my(px(6.))
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .border_y_1()
                            .border_color(border)
                            .children(diffs),
                    )
                })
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
