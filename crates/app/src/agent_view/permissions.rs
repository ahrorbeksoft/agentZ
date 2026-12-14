//! Permission requests: their buttons and keys, the card of one asked outside a tool
//! call, and what a chosen answer says it did.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{PermissionOption, SetupAnswer, ToolAnswer, ToolCall};
use gpui::{AnyElement, App, Context, Entity, Focusable, Subscription};
use projects::ThreadId;
use ui::prelude::*;

use crate::thread_entity::AgentThread;

use super::format::one_line;
use super::tool_call::tool_call_motion_key;
use super::{AgentView, AllowAlways, AllowOnce, RejectOnce};

impl AgentView {
    /// A permission request's choices. In a card, a line above them sets them off from what's
    /// over them (`bordered`).
    pub(super) fn render_permission_buttons(
        &self,
        index: usize,
        tool_call_id: &acp::ToolCallId,
        bordered: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let request = self.thread.read(cx).permission_request(tool_call_id)?;
        let options = request.options.clone();
        let shows_keys = self
            .first_permission_request(cx)
            .is_some_and(|(thread, first)| thread == self.thread && &first == tool_call_id);
        let buttons = {
            let tool_call_id = tool_call_id.clone();
            let view = cx.entity().downgrade();
            self.permission_option_buttons(
                &format!("permission-{index}"),
                &options,
                shows_keys,
                move |option_id, cx| {
                    view.update(cx, |this, cx| {
                        let thread = this.thread.clone();
                        this.answer_permission(&thread, &tool_call_id, option_id, cx)
                    })
                    .ok();
                },
                cx,
            )
        };
        Some(
            v_flex()
                .debug_selector(|| format!("permission-buttons-{index}"))
                .p_1()
                .when(bordered, |this| {
                    this.border_t_1()
                        .border_color(Self::tool_card_border_color(cx))
                })
                .w_full()
                .gap_0p5()
                .children(buttons)
                .into_any_element(),
        )
    }

    /// Phone docked approval card above the composer (`design/mobile-view`, topic 10 A):
    /// keeps the conversation scrollable while placing thumb-reachable 44 px approval buttons
    /// right over the composer.
    pub(super) fn render_mobile_docked_permission(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (thread, tool_call_id) = self.first_permission_request(cx)?;
        let request = thread.read(cx).permission_request(&tool_call_id)?;
        let title: SharedString = if request.title.is_empty() {
            "Permission requested".into()
        } else {
            one_line(&request.title).into()
        };
        let options = request.options.clone();
        let colors = cx.theme().colors();
        let warn = cx.theme().status().warning;
        let view = cx.entity().downgrade();

        let buttons = options.into_iter().enumerate().map(|(ix, option)| {
            let option_id = option.id.clone();
            let thread = thread.clone();
            let tool_call_id = tool_call_id.clone();
            let view = view.clone();
            let (style, icon) = match option.kind {
                acp::PermissionOptionKind::AllowOnce => (
                    ButtonStyle::Filled,
                    Icon::new(IconName::Check).size(IconSize::Small),
                ),
                acp::PermissionOptionKind::AllowAlways => (
                    ButtonStyle::Tinted(ui::TintColor::Accent),
                    Icon::new(IconName::CheckDouble).size(IconSize::Small),
                ),
                _ => (
                    ButtonStyle::Subtle,
                    Icon::new(IconName::Close)
                        .size(IconSize::Small)
                        .color(Color::Error),
                ),
            };
            div().flex_1().min_w(px(96.)).child(
                Button::new(
                    SharedString::from(format!("mobile-docked-perm-{ix}")),
                    option.name,
                )
                .full_width()
                .style(style)
                .start_icon(icon)
                .size(ButtonSize::Large)
                .on_click(move |_, _, cx| {
                    view.update(cx, |this, cx| {
                        this.answer_permission(&thread, &tool_call_id, option_id.clone(), cx);
                    })
                    .ok();
                }),
            )
        });

        Some(
            div()
                .debug_selector(|| "mobile-docked-permission".into())
                .w_full()
                .px_2()
                .pb_2()
                .child(
                    v_flex()
                        .w_full()
                        .p_3()
                        .gap_2p5()
                        .rounded_xl()
                        .border_1()
                        .border_color(warn.opacity(0.45))
                        .bg(colors.elevated_surface_background)
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    Icon::new(IconName::Warning)
                                        .size(IconSize::Small)
                                        .color(Color::Warning),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(Label::new(title).truncate()),
                                ),
                        )
                        .child(h_flex().w_full().flex_wrap().gap_2().children(buttons)),
                )
                .into_any_element(),
        )
    }

    /// A request's choices as Zed draws them: a check for once, a double check for always, a
    /// red × for no. On the first request waiting, the first choice of each of those kinds
    /// shows its key.
    pub(super) fn permission_option_buttons(
        &self,
        id_prefix: &str,
        options: &[PermissionOption],
        shows_keys: bool,
        choose: impl Fn(acp::PermissionOptionId, &mut App) + Clone + 'static,
        cx: &App,
    ) -> Vec<Button> {
        let focus_handle = self.focus_handle(cx);
        let mut keyed_kinds = Vec::new();
        options
            .iter()
            .enumerate()
            .map(|(option_index, option)| {
                let icon = match option.kind {
                    acp::PermissionOptionKind::AllowOnce => Icon::new(IconName::Check)
                        .size(IconSize::XSmall)
                        .color(Color::Success),
                    acp::PermissionOptionKind::AllowAlways => Icon::new(IconName::CheckDouble)
                        .size(IconSize::XSmall)
                        .color(Color::Success),
                    _ => Icon::new(IconName::Close)
                        .size(IconSize::XSmall)
                        .color(Color::Error),
                };
                let key_binding = permission_action(option.kind)
                    .filter(|_| shows_keys && !keyed_kinds.contains(&option.kind))
                    .map(|action| {
                        keyed_kinds.push(option.kind);
                        ui::KeyBinding::for_action_in(action, &focus_handle, cx)
                            .size(rems_from_px(10_f32))
                    });
                let option_id = option.id.clone();
                let choose = choose.clone();
                Button::new(
                    SharedString::from(format!("{id_prefix}-{option_index}")),
                    option.name.clone(),
                )
                .start_icon(icon)
                .label_size(LabelSize::Small)
                .key_binding(key_binding)
                .on_click(move |_, _, cx| choose(option_id.clone(), cx))
            })
            .collect()
    }

    /// The permission request Zed's keys answer: the thread's first, or else the first of a
    /// subthread that waits here.
    pub(super) fn first_permission_request(
        &self,
        cx: &App,
    ) -> Option<(Entity<AgentThread>, acp::ToolCallId)> {
        if let Some(request) = self.thread.read(cx).state.permission_requests.first() {
            return Some((self.thread.clone(), request.tool_call_id.clone()));
        }
        let mut subthreads: Vec<(&ThreadId, &(Entity<AgentThread>, Subscription))> =
            self.blocked_subthreads.iter().collect();
        subthreads.sort_by_key(|(thread_id, _)| **thread_id);
        subthreads.into_iter().find_map(|(_, (thread, _))| {
            let request = thread.read(cx).state.permission_requests.first()?;
            Some((thread.clone(), request.tool_call_id.clone()))
        })
    }

    /// Zed's AllowOnce, AllowAlways and RejectOnce: the first request's first choice of that
    /// kind.
    pub(super) fn answer_first_request(
        &mut self,
        kind: acp::PermissionOptionKind,
        cx: &mut Context<Self>,
    ) {
        let Some((thread, tool_call_id)) = self.first_permission_request(cx) else {
            let answer = match kind {
                acp::PermissionOptionKind::AllowOnce => Some(SetupAnswer::Allow),
                acp::PermissionOptionKind::RejectOnce => Some(SetupAnswer::Deny),
                // No always-allow for a setup card (topic 13 A).
                _ => None,
            };
            if !answer.is_some_and(|answer| self.answer_first_setup_card(answer, cx)) {
                cx.propagate();
            }
            return;
        };
        let option_id = thread
            .read(cx)
            .permission_request(&tool_call_id)
            .and_then(|request| request.options.iter().find(|option| option.kind == kind))
            .map(|option| option.id.clone());
        if let Some(option_id) = option_id {
            self.answer_permission(&thread, &tool_call_id, option_id, cx);
        }
    }

    /// Answers a permission request; in this thread, its card then shrinks to the tool call's
    /// row.
    fn answer_permission(
        &mut self,
        thread: &Entity<AgentThread>,
        tool_call_id: &acp::ToolCallId,
        option_id: acp::PermissionOptionId,
        cx: &mut Context<Self>,
    ) {
        if thread == &self.thread {
            self.note_toggle(tool_call_motion_key(tool_call_id), false, None, cx);
        }
        thread.update(cx, |thread, cx| {
            thread.respond_to_permission(tool_call_id, option_id, cx)
        });
    }

    /// Whether a card shows the agent's own questions for this tool call, waiting for answers.
    pub(super) fn is_asking_questions(&self, tool_call: &ToolCall, cx: &App) -> bool {
        self.elicitation_cards
            .iter()
            .any(|card| card.read(cx).asks_questions_for(&tool_call.id))
    }

    /// A permission request whose tool call never arrived as its own entry.
    pub(super) fn render_orphan_permission(
        &self,
        index: usize,
        tool_call_id: &acp::ToolCallId,
        title: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let card = self.render_permission_card(index, tool_call_id, title, None, cx)?;
        Some(card.my_1p5().ml_5().mr_5().into_any_element())
    }

    /// A permission request as a card of its own: its title, then its buttons. One of the
    /// agent's own subagents' names the subagent (`asker`) before its step.
    pub(super) fn render_permission_card(
        &self,
        index: usize,
        tool_call_id: &acp::ToolCallId,
        title: &str,
        asker: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let buttons = self.render_permission_buttons(index, tool_call_id, true, cx)?;
        let tool_call = ToolCall::new(
            tool_call_id.clone(),
            title.to_string(),
            acp::ToolKind::Other,
            acp::ToolCallStatus::Pending,
        );
        let (kind, sentence) = self.tool_call_kind(&tool_call, cx);
        Some(
            v_flex()
                .rounded_md()
                .border_1()
                .border_color(Self::tool_card_border_color(cx))
                .bg(cx.theme().colors().editor_background)
                .overflow_hidden()
                .child(
                    div().p_0p5().bg(Self::tool_card_header_bg(cx)).child(
                        h_flex()
                            .px_1()
                            .min_h(px(24.))
                            .gap_1()
                            .when_some(asker, |this, asker| {
                                this.child(
                                    div()
                                        .min_w_0()
                                        .max_w(relative(0.5))
                                        .truncate()
                                        .text_size(rems_from_px(13_f32))
                                        .text_color(cx.theme().colors().text_muted)
                                        .child(format!("{} ·", one_line(asker))),
                                )
                            })
                            .child(self.render_tool_call_label(
                                None,
                                &tool_call,
                                &kind,
                                sentence.as_ref(),
                                cx,
                            )),
                    ),
                )
                .child(buttons),
        )
    }
}

/// Zed's key for a kind of permission choice.
fn permission_action(kind: acp::PermissionOptionKind) -> Option<&'static dyn gpui::Action> {
    match kind {
        acp::PermissionOptionKind::AllowOnce => Some(&AllowOnce),
        acp::PermissionOptionKind::AllowAlways => Some(&AllowAlways),
        acp::PermissionOptionKind::RejectOnce => Some(&RejectOnce),
        _ => None,
    }
}

/// The dim line under a tool call's row saying how the user answered it, with its mark.
pub(super) fn render_answer_line(index: usize, answer: &ToolAnswer, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let (icon, color, said, answers) = match answer {
        ToolAnswer::Chose(option) => {
            let (icon, said) = chosen_words(option);
            (icon, Color::Muted, said, None)
        }
        ToolAnswer::Answered { answers, .. } => (
            IconName::Check,
            Color::Accent,
            "You answered:".to_string(),
            Some(answers.join("; ")),
        ),
        ToolAnswer::Declined { .. } => (
            IconName::Close,
            Color::Muted,
            "You declined".to_string(),
            None,
        ),
    };
    h_flex()
        .debug_selector(move || format!("tool-call-answer-{index}"))
        .ml(px(30.))
        .pb_1()
        .gap_1p5()
        .min_w_0()
        .text_size(rems_from_px(12_f32))
        .text_color(colors.text_placeholder)
        .child(Icon::new(icon).size(IconSize::XSmall).color(color))
        .child(div().flex_none().child(said))
        .children(answers.map(|answers| {
            div()
                .min_w_0()
                .truncate()
                .text_color(colors.text_muted)
                .child(answers)
        }))
        .into_any_element()
}

/// What choosing a permission option did, in words: the plain choices by what they do
/// ("You allowed it once"), the always-allow ones by what they allow from now on, and any
/// other by its name.
pub(super) fn chosen_words(option: &PermissionOption) -> (IconName, String) {
    let name = option.name.trim().trim_end_matches('.');
    let plain = name.to_lowercase();
    match option.kind {
        acp::PermissionOptionKind::AllowOnce
            if matches!(
                plain.as_str(),
                "yes" | "allow" | "allow once" | "yes, allow once" | "approve" | "ok"
            ) =>
        {
            (IconName::Check, "You allowed it once".to_string())
        }
        acp::PermissionOptionKind::AllowAlways => {
            let subject = plain
                .find("don't ask again for ")
                .or_else(|| plain.find("don’t ask again for "))
                .and_then(|start| name.get(start..))
                .and_then(|rest| rest.split_once(" for "))
                .map(|(_, subject)| subject.trim());
            match subject {
                Some(subject) => (
                    IconName::CheckDouble,
                    format!("You allowed {subject} from now on"),
                ),
                None if matches!(
                    plain.as_str(),
                    "allow always" | "always allow" | "yes, always" | "always"
                ) =>
                {
                    (
                        IconName::CheckDouble,
                        "You allowed it from now on".to_string(),
                    )
                }
                None => (IconName::CheckDouble, format!("You chose: {name}")),
            }
        }
        acp::PermissionOptionKind::RejectOnce | acp::PermissionOptionKind::RejectAlways => {
            (IconName::Close, "You denied it".to_string())
        }
        _ => (IconName::Check, format!("You chose: {name}")),
    }
}
