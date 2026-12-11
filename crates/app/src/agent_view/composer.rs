//! The composer: the message editor, its strip of chips, who answers, and switching the
//! thread's agent between turns.

use std::time::Duration;

use agentz_protocol::accounts::AccountChoice;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::ConnectionStatus;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, ExternalPaths, Focusable, Window,
    pulsating_between,
};
use ui::{ButtonLike, LOOPING_ANIMATION_FPS, SpinnerLabel, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::controls::AgentIcon;
use crate::machines::Machines;

use super::agent_picker::PickerFor;
use super::thread_panel::panel_row_content;
use super::{AgentView, DecreaseEffort, IncreaseEffort, KEY_CONTEXT, MAX_CONTENT_WIDTH};

/// t3code's Send is `h-9 w-9` (36 px) beside its 14 px text, and agentZ's UI text is 14 px too
/// (`ComposerPrimaryActions.tsx`, PR #24865).
const SEND_BUTTON_SIZE: gpui::Pixels = gpui::px(36.);
/// t3code's Send grows 5% under the pointer (`hover:scale-105`).
const SEND_BUTTON_HOVER_SCALE: f32 = 1.05;
/// t3code's composer corners (`rounded-2xl`, `ComposerSurface.tsx`).
const COMPOSER_RADIUS: gpui::Pixels = gpui::px(16.);

impl AgentView {
    /// Follows the thread's agent as it goes on with another ([`Request::SwitchAgent`]).
    pub(super) fn sync_agent(&mut self, cx: &mut Context<Self>) {
        let Some(agent_id) = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.agent_id.clone())
            .map(AgentId::new)
        else {
            return;
        };
        if self.agent_id.as_ref() == Some(&agent_id) {
            return;
        }
        self.agent_id = Some(agent_id.clone());
        self.login
            .update(cx, |login, cx| login.set_agent_id(Some(agent_id), cx));
    }

    /// Whether the composer offers to change a sent thread's agent and account, and whether
    /// they can change now: between turns ([`Request::SwitchAgent`]). A task stays with the
    /// agent it was given to.
    fn agent_switch(&self, cx: &App) -> Option<bool> {
        let thread = self.store.read(cx).thread(self.thread_id)?;
        if thread.task.is_some() || thread.terminal.is_some() || self.agent_id.is_none() {
            return None;
        }
        Some(!self.thread.read(cx).is_working() && self.switching_agent.is_none())
    }

    /// The thread goes on with `agent_id` on `account`, and its next message brings what they
    /// haven't seen of it.
    pub(super) fn switch_agent(
        &mut self,
        agent_id: AgentId,
        account: AccountChoice,
        cx: &mut Context<Self>,
    ) {
        if self.switching_agent.is_some() {
            return;
        }
        self.continue_error = None;
        let agent_name = self
            .registry
            .read(cx)
            .agent(&agent_id)
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| agent_id.0.clone());
        let thread_id = self.thread_id;
        let switched = self.store.update(cx, |store, cx| {
            store.switch_agent(thread_id, agent_id, account, cx)
        });
        self.switching_agent = Some(cx.spawn(async move |this, cx| {
            let result = switched.await;
            this.update(cx, |this, cx| {
                this.switching_agent = None;
                if let Err(error) = result {
                    log::error!("couldn't switch the thread's agent: {error:#}");
                    this.continue_error =
                        Some(format!("Couldn't switch to {agent_name}: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    pub(super) fn render_message_editor(
        &self,
        style: ComposerStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let who_answers = self.render_who_answers(style, cx);
        let thread = self.thread.read(cx);
        let is_generating = thread.is_working();
        let is_editor_empty = self.composer.read(cx).text().trim().is_empty();
        let has_failed = matches!(thread.status(), ConnectionStatus::Failed(_));
        let needs_login = thread.status() == &ConnectionStatus::AuthRequired;
        // The agent's options come with its session, which opens only once the agent has
        // started, so until then their place says they're coming.
        let settings_loading = (thread.status() == &ConnectionStatus::Connecting).then(|| {
            h_flex()
                .debug_selector(|| "session-settings-loading".into())
                .px_1()
                .gap_1()
                .child(
                    SpinnerLabel::dots()
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    Label::new("Loading options…")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
        });

        // Stop is Zed's, tinted red (`design/theme-colors`, topic 3); Send is t3code's round
        // button in the theme's action color (`design/t3-colors`, topic 3), with its soft shadow
        // in that color and its 5% grow under the pointer. Both sit in the same box, so the row
        // keeps its height as one replaces the other, and Send grows over the box's edges
        // without moving anything.
        let send_button = if is_generating && is_editor_empty {
            IconButton::new("stop-generation", IconName::Stop)
                .icon_color(Color::Error)
                .style(ButtonStyle::Tinted(ui::TintColor::Error))
                .tooltip(Tooltip::text("Stop Generation"))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(menu::Cancel), cx))
                .into_any_element()
        } else {
            let icon = if is_generating {
                IconName::QueueMessage
            } else {
                IconName::Send
            };
            let can_send = !(is_editor_empty || has_failed || needs_login);
            let action = if can_send {
                crate::theme_colors::action_colors(cx)
            } else {
                crate::theme_colors::disabled_action_colors(cx)
            };
            div()
                .id("send-message")
                .debug_selector(|| "send-message".into())
                .size(SEND_BUTTON_SIZE)
                // Its box doesn't squeeze it back as it grows.
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(action.background)
                .child(
                    Icon::new(icon)
                        .size(IconSize::Small)
                        .color(Color::Custom(action.foreground)),
                )
                .when(can_send, |button| {
                    button
                        .shadow(crate::theme_colors::action_shadow(&action))
                        .cursor_pointer()
                        .hover(|style| {
                            style
                                .bg(action.hover)
                                .size(SEND_BUTTON_SIZE * SEND_BUTTON_HOVER_SCALE)
                        })
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(menu::Confirm), cx)
                        })
                })
                .tooltip(Tooltip::text(if needs_login {
                    "Log In to Send"
                } else if is_editor_empty {
                    "Type to Send"
                } else if is_generating {
                    "Queue and Send"
                } else {
                    "Send Message"
                }))
                .into_any_element()
        };
        let send_button = div()
            .debug_selector(|| "send-box".into())
            .size(SEND_BUTTON_SIZE)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(send_button);
        h_flex()
            .key_context({
                let mut context = gpui::KeyContext::new_with_defaults(cx.platform_info().os);
                context.add(KEY_CONTEXT);
                if crate::app_settings::AppSettingsStore::global(cx)
                    .read(cx)
                    .settings()
                    .use_modifier_to_send
                {
                    context.add("use_modifier_to_send");
                }
                context
            })
            .on_action(cx.listener(Self::send))
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::select_next_command))
            .on_action(cx.listener(Self::accept_slash_command))
            .on_action(cx.listener(Self::select_previous_command))
            .on_action(cx.listener(|this, _: &IncreaseEffort, _, cx| this.step_effort(true, cx)))
            .on_action(cx.listener(|this, _: &DecreaseEffort, _, cx| this.step_effort(false, cx)))
            .on_action(cx.listener(Self::toggle_model_selector))
            .on_action(cx.listener(Self::cycle_favorite_models))
            .on_action(cx.listener(Self::cycle_mode))
            .on_action(cx.listener(Self::paste_raw))
            .on_action(cx.listener(Self::toggle_dictation))
            .on_key_up(cx.listener(Self::dictation_key_up))
            .on_modifiers_changed(cx.listener(Self::dictation_modifiers_changed))
            // Only while there's a queue, so the command palette lists them only then.
            .when(
                !self.thread.read(cx).state.queued_messages.is_empty(),
                |this| {
                    this.on_action(cx.listener(Self::send_next_queued_message))
                        .on_action(cx.listener(Self::edit_first_queued_message))
                        .on_action(cx.listener(Self::clear_message_queue))
                },
            )
            // Before the composer moves its cursor: at its edges they recall prompts.
            .capture_action(cx.listener(Self::recall_previous_prompt))
            .capture_action(cx.listener(Self::recall_next_prompt))
            .w_full()
            .justify_center()
            .child(
                v_flex()
                    .w_full()
                    .max_w(MAX_CONTENT_WIDTH)
                    .min_w_0()
                    .relative()
                    .p_2()
                    .gap_2()
                    // t3code's composer (`ComposerSurface.tsx`, PR #24865): 16 px corners, a
                    // faint outline, a highlight along the top inside edge on a dark theme, and
                    // a soft shadow only on a light one.
                    .rounded(COMPOSER_RADIUS)
                    .border_1()
                    .border_color(crate::theme_colors::composer_outline(cx))
                    .bg(crate::theme_colors::composer_background(cx))
                    .shadow(crate::theme_colors::composer_shadow(cx))
                    .children(
                        crate::theme_colors::composer_highlight(cx).map(|highlight| {
                            // Inside the outline, as CSS draws an inset shadow inside the border.
                            div()
                                .absolute()
                                .inset(px(1.))
                                .rounded(COMPOSER_RADIUS - px(1.))
                                .shadow(vec![
                                    gpui::BoxShadow::new(px(0.), px(1.), highlight).inset(),
                                ])
                        }),
                    )
                    // A draft can still be typed, but the composer reads as waiting on the login.
                    .when(needs_login, |this| this.opacity(0.55))
                    .children(self.render_edit_chip(cx))
                    .children(self.render_handoff_chips(window, cx))
                    .child(
                        v_flex()
                            .relative()
                            .w_full()
                            .pt_1()
                            .pr_2p5()
                            .text_ui(cx)
                            .debug_selector(|| "composer".into())
                            .child(self.composer.clone())
                            .children(self.render_command_menu(cx))
                            .children(self.render_mention_menu(cx))
                            .children(self.render_composer_menu())
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                                for path in paths.paths() {
                                    this.mention_path(path.clone(), cx);
                                }
                                window.focus(&this.composer.focus_handle(cx), cx);
                            })),
                    )
                    // Zed's footer: when it's too narrow, the controls go to their own row as a
                    // whole, at the right so Send stays in the corner, then wrap within it.
                    .child(
                        h_flex()
                            .debug_selector(|| "composer-footer".into())
                            .w_full()
                            .min_w_0()
                            .flex_none()
                            .flex_wrap()
                            .justify_between()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_wrap()
                                    .gap_0p5()
                                    .child(self.render_add_context_button(cx))
                                    .children(who_answers),
                            )
                            .child(
                                h_flex()
                                    .debug_selector(|| "composer-controls".into())
                                    // Fills what its line leaves, so it keeps to the right
                                    // there.
                                    .flex_grow_1()
                                    .min_w_0()
                                    .flex_wrap()
                                    .justify_end()
                                    .gap_1()
                                    // The details card has the context bar.
                                    .when(self.inspector.is_none(), |this| {
                                        this.children(self.render_context_usage(cx))
                                    })
                                    .children(settings_loading)
                                    .children(self.render_session_settings(cx))
                                    .children(self.render_dictation_control(cx))
                                    .child(send_button),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The composer at the end of a sent thread: the card, 16 px in from the thread's sides,
    /// and in a pane, which has no details card, the strip under it.
    pub(super) fn render_thread_composer(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .w_full()
            .px_4()
            .pb_3()
            .justify_center()
            .child(
                v_flex()
                    .w_full()
                    .max_w(MAX_CONTENT_WIDTH)
                    .min_w_0()
                    .gap_1p5()
                    .child(self.render_message_editor(ComposerStyle::Thread, window, cx))
                    .when(self.inspector.is_none(), |this| {
                        this.child(self.render_composer_strip(ComposerStyle::Thread, cx))
                    }),
            )
            .into_any_element()
    }

    /// Who answers, in the card beside +, as the user asked: the agent, whose picker has its
    /// accounts, and in a sent thread, the account's usage.
    fn render_who_answers(&self, style: ComposerStyle, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut controls = Vec::new();
        if style == ComposerStyle::Thread || self.is_fresh_fork(cx) {
            match self.agent_switch(cx) {
                Some(can_switch) => {
                    let picker = PickerFor::SentThread { can_switch };
                    controls.push(self.render_agent_picker(picker, cx));
                }
                None => controls.push(self.render_thread_agent_name(cx)),
            }
            // The thread's panel has the usage at its foot.
            if self.inspector.is_none() {
                controls.extend(self.render_usage_gauge(cx));
            }
        } else {
            controls.push(self.render_agent_picker(PickerFor::NewThread, cx));
        }
        controls
    }

    /// Under the composer's card (`design/composer-2`, topic 1 B, with the user's machine
    /// and branch, and who answers moved into the card on their word): where the thread works
    /// at the left (a draft's checkout, and the machine) and its branch at the right.
    pub(super) fn render_composer_strip(
        &self,
        style: ComposerStyle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_sent_thread = style == ComposerStyle::Thread || self.is_fresh_fork(cx);
        let is_chat = self.is_chat(cx);
        let mut left = Vec::new();
        let mut right = Vec::new();
        if is_sent_thread {
            left.push(self.render_machine_label("thread-machine", ChipStyle::Strip, cx));
            if !is_chat {
                right.extend(self.render_strip_branch("thread-branch", ChipStyle::Strip, cx));
            }
        } else {
            match &self.replacing {
                Some(status) => left.push(
                    h_flex()
                        .h(px(22.))
                        .px_1p5()
                        .child(
                            Label::new(status.clone())
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .with_animation(
                                    "new-thread-replacing",
                                    Animation::new(Duration::from_secs(2))
                                        .repeat()
                                        .with_max_fps(LOOPING_ANIMATION_FPS)
                                        .with_easing(pulsating_between(0.4, 0.8)),
                                    |label, delta| label.alpha(delta),
                                ),
                        )
                        .into_any_element(),
                ),
                None => {
                    if self.in_workspaces(cx) {
                        left.push(self.render_folder_picker(ChipStyle::Strip, cx));
                        left.push(self.render_machine_label(
                            "new-thread-machine",
                            ChipStyle::Strip,
                            cx,
                        ));
                    } else if is_chat {
                        left.push(
                            self.render_chat_machine_picker(ChipStyle::Strip, cx)
                                .unwrap_or_else(|| {
                                    self.render_machine_label(
                                        "new-thread-machine",
                                        ChipStyle::Strip,
                                        cx,
                                    )
                                }),
                        );
                    } else {
                        left.push(self.render_checkout_picker(ChipStyle::Strip, cx));
                        left.push(
                            self.render_machine_picker(ChipStyle::Strip, cx)
                                .unwrap_or_else(|| {
                                    self.render_machine_label(
                                        "new-thread-machine",
                                        ChipStyle::Strip,
                                        cx,
                                    )
                                }),
                        );
                    }
                }
            }
            if !is_chat {
                match self.planned_workspace(cx) {
                    Some(plan) if self.replacing.is_none() => {
                        right.push(self.render_base_picker(plan, ChipStyle::Strip, cx))
                    }
                    _ => right.extend(self.render_strip_branch(
                        "new-thread-branch",
                        ChipStyle::Strip,
                        cx,
                    )),
                }
            }
        }
        h_flex()
            .debug_selector(|| "composer-strip".into())
            // Its menus' keys (Escape, Enter, the arrows) are bound in the composer's context.
            .key_context(KEY_CONTEXT)
            .w_full()
            .min_w_0()
            .flex_wrap()
            .justify_between()
            .gap_x_2()
            .gap_y_1()
            .child(h_flex().min_w_0().flex_wrap().gap_1().children(left))
            .child(
                h_flex()
                    // Fills what its line leaves, so it keeps to the right there.
                    .flex_grow_1()
                    .min_w_0()
                    .flex_wrap()
                    .justify_end()
                    .gap_1()
                    .children(right),
            )
            .into_any_element()
    }

    /// A sent thread's agent when it can't change: a task's, or a terminal's.
    fn render_thread_agent_name(&self, cx: &mut Context<Self>) -> AnyElement {
        let agent_name = self.agent_name(cx);
        h_flex()
            .id("thread-agent-name")
            .gap_1()
            .px_1()
            .child(self.thread_agent_icon(cx).size(IconSize::XSmall))
            .map(|agent| {
                if self.is_composer_compact() {
                    agent.tooltip(Tooltip::text(agent_name))
                } else {
                    agent.child(
                        Label::new(agent_name)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                }
            })
            .into_any_element()
    }

    /// The machine the thread is on, where there's nothing to pick: a sent thread stays on
    /// its machine.
    pub(super) fn render_machine_label(
        &self,
        id: &'static str,
        style: ChipStyle,
        cx: &App,
    ) -> AnyElement {
        let machines = Machines::global(cx).read(cx);
        let machine = self.store.read(cx).machine();
        div()
            .debug_selector(move || id.into())
            .when(style == ChipStyle::PanelRow, |this| this.w_full())
            .child(
                static_chip(
                    id,
                    Icon::new(machines.machine_icon(machine, cx)),
                    machines.label(machine, cx),
                    style,
                )
                .tooltip(Tooltip::text("Machine")),
            )
            .into_any_element()
    }
}

/// Where the composer is: at the end of a sent thread's conversation, or in the middle of the
/// new thread screen. Both are the same card; the strip under it differs.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ComposerStyle {
    Thread,
    NewThread,
}

/// How a new thread's picker is drawn: a chip in the strip under a workspace pane's
/// composer, or a row of the thread's panel, as the sent thread's rows are
/// (`design/thread-panel-2`, topic 2 A).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ChipStyle {
    Strip,
    PanelRow,
}

/// A borderless button that opens one of the new thread's pickers. One that can't be used
/// now (`enabled` false) is drawn disabled, and its label doesn't brighten under the pointer.
pub(super) fn picker_chip(
    id: &'static str,
    icon: impl Into<AgentIcon>,
    label: SharedString,
    style: ChipStyle,
    enabled: bool,
    cx: &App,
) -> ButtonLike {
    match style {
        ChipStyle::Strip => ButtonLike::new(id)
            .style(ButtonStyle::Subtle)
            .size(ButtonSize::Compact)
            .disabled(!enabled)
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1()
                    .child(icon.into().size(IconSize::XSmall).color(Color::Muted))
                    .child(control_label(label, enabled, cx))
                    .child(
                        Icon::new(IconName::ChevronDown)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
            ),
        ChipStyle::PanelRow => ButtonLike::new(id)
            .style(ButtonStyle::Subtle)
            .disabled(!enabled)
            .height(crate::thread_inspector::rows::ROW_HEIGHT.into())
            .full_width()
            .child(panel_row_content(icon, label).child(
                crate::thread_inspector::rows::row_chevron(IconName::ChevronDown),
            )),
    }
}

/// A picker's chip with only its icon, for a narrow composer.
pub(super) fn icon_picker_chip(id: &'static str, icon: impl Into<AgentIcon>) -> ButtonLike {
    ButtonLike::new(id)
        .style(ButtonStyle::Subtle)
        .size(ButtonSize::Compact)
        .child(
            h_flex()
                .gap_1()
                .child(icon.into().size(IconSize::XSmall).color(Color::Muted))
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
        )
}

/// A picker's chip when there's nothing else to pick.
pub(super) fn static_chip(
    id: &'static str,
    icon: Icon,
    label: SharedString,
    style: ChipStyle,
) -> gpui::Stateful<Div> {
    match style {
        ChipStyle::Strip => chip_content(icon, label).id(id).h(px(22.)).px_1p5(),
        // As wide inside as a picker row, whose button pads its content too.
        ChipStyle::PanelRow => panel_row_content(icon, label)
            .id(id)
            .h(crate::thread_inspector::rows::ROW_HEIGHT)
            .px_1p5(),
    }
}

/// The label of one of the composer's controls, as t3code's `ComposerControl`
/// (`ComposerControl.tsx`, PR #24865): one neutral style for each, muted so they sit behind
/// the prompt, brightening while its button (whose group is `""`) is under the pointer. Their
/// icons stay muted, as t3code's do.
pub(super) fn control_label(label: impl Into<SharedString>, enabled: bool, cx: &App) -> Div {
    let colors = cx.theme().colors();
    let (muted, text) = (colors.text_muted, colors.text);
    div()
        .min_w_0()
        .truncate()
        .text_ui_sm(cx)
        .text_color(muted)
        .when(enabled, |label| {
            label.group_hover("", move |style| style.text_color(text))
        })
        .child(label.into())
}

fn chip_content(icon: impl Into<AgentIcon>, label: SharedString) -> Div {
    h_flex()
        .min_w_0()
        .gap_1()
        .child(icon.into().size(IconSize::XSmall).color(Color::Muted))
        .child(
            Label::new(label)
                .size(LabelSize::Small)
                .color(Color::Muted)
                .truncate(),
        )
}
