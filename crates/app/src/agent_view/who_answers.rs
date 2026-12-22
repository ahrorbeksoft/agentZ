//! Who answers, on one chip at the composer's footer's left (`design/composer-subthreads`,
//! topic 1 A, from t3code's `ComposerModelEffort`): the agent's icon, its model and effort
//! ("✻ Opus 5.5 · High ⌄"). Its menu is the cascading model picker of
//! `design/model-picker`: search and the global favorites, then every agent and account.

use std::borrow::Cow;
use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::AgentId;
use gpui::{AnyElement, App, Context, Window};
use ui::{ButtonLike, PopoverMenu, prelude::*};
use util::ResultExt as _;

use crate::agent_icons::agent_logo_or;
use crate::controls::AgentIcon;
use crate::model_picker::{
    ModelPicker, ModelPickerInput, model_and_effort, opening_options,
    session_start_options_with_overrides,
};

use super::agent_picker::PickerFor;
use super::composer::{ComposerStyle, control_label};
use super::model_settings::{ModelChipLabel, model_chip_label};
use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// Whether the composer offers another agent or account for a sent thread: any time
    /// (`design/composer-subthreads`, topic 4 A), for a thread or a subthread agentZ delegated
    /// here (topic 9 A). The agent's own subagents, and a task that runs elsewhere or hasn't
    /// started, have no composer.
    pub(super) fn offers_agent_switch(&self, cx: &App) -> bool {
        let Some(thread) = self.store.read(cx).thread(self.thread_id) else {
            return false;
        };
        thread.terminal.is_none()
            && self.agent_id.is_some()
            && self.switching_agent.is_none()
            && thread.task.as_ref().is_none_or(|task| {
                !task.is_agents_own() && task.runs_on.is_none() && !task.is_queued()
            })
    }

    /// The agent the composer shows, picked while a turn runs, whose session hasn't started:
    /// its id and name.
    fn next_agent(&self, cx: &App) -> Option<(AgentId, SharedString)> {
        let next = self
            .store
            .read(cx)
            .thread(self.thread_id)?
            .next_agent
            .clone()?;
        let agent_id = AgentId::new(next.agent_id);
        let name = self
            .registry
            .read(cx)
            .agent(&agent_id)
            .map(|agent| agent.name().clone())
            .unwrap_or_else(|| agent_id.0.clone());
        Some((agent_id, name))
    }

    /// The icon of the agent the composer shows, on its account's color.
    pub(super) fn shown_agent_icon(&self, cx: &App) -> AgentIcon {
        let Some((agent_id, account)) = self.shown_agent(cx) else {
            return self.thread_agent_icon(cx);
        };
        let icon = agent_logo_or(&agent_id, IconName::Terminal, Color::Muted, cx);
        AgentIcon::new(icon, self.account_icon_color(&agent_id, account, cx))
    }

    /// The settings the composer shows (model, effort, …). Until the session has them, or while
    /// a mid-turn switch waits for the running turn to end, they're the account's with any
    /// explicit pending picks. A session opens on the agent's own model and effort and is set to
    /// the thread's one at a time, so until they're all in, what it's being set to shows
    /// rather than each step on the way.
    pub(super) fn shown_options<'a>(&self, cx: &'a App) -> Cow<'a, [acp::SessionConfigOption]> {
        let thread = self.thread.read(cx);
        let options = thread.config_options();
        let switches = self.next_agent(cx).is_some();
        let opening = thread.opening_choices().filter(|_| !switches);
        let is_unset = switches || options.is_empty();
        if !is_unset && opening.is_none() {
            return Cow::Borrowed(options);
        }
        let Some((agent_id, account)) = self.shown_agent(cx) else {
            return Cow::Borrowed(options);
        };
        let settings = self.client.read(cx).account_settings(&agent_id, account);
        let options = if is_unset {
            session_start_options_with_overrides(
                &settings,
                &self.pending_choices_for(&agent_id, account, cx),
            )
        } else {
            options.to_vec()
        };
        Cow::Owned(match opening {
            Some(choices) => opening_options(options, choices, &settings),
            None => options,
        })
    }

    /// What the chip says: the model and its effort's rest ("Opus 5.5 · High"), the incoming
    /// agent while a mid-turn switch waits, or the agent's name while nothing is picked.
    /// The phone's chip shows the same (topic 9).
    pub(super) fn who_answers_label(&self, cx: &App) -> ModelChipLabel {
        let next_agent = self.next_agent(cx);
        let options = self.shown_options(cx);
        let options = options.as_ref();
        let (model, effort) = model_and_effort(options);
        let grammar = self
            .shown_agent(cx)
            .map(|(agent_id, _)| {
                crate::model_picker::devin::model_grammar(self.client.read(cx), &agent_id, cx)
            })
            .unwrap_or_default();
        match (&next_agent, model) {
            (_, Some(model)) => model_chip_label(model, effort, options, grammar),
            (Some((_, name)), None) => ModelChipLabel {
                model_name: name.clone(),
                fast: false,
                rest: None,
                fusion: false,
            },
            (None, None) => ModelChipLabel {
                model_name: self.agent_name(cx),
                fast: false,
                rest: None,
                fusion: false,
            },
        }
    }

    /// The chip and the cascade it opens. While another agent waits for the turn to end, the
    /// chip shows it by name; the cascade still offers every target, whose accounts remember
    /// the models they last offered.
    pub(super) fn render_who_answers(
        &self,
        style: ComposerStyle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picker = if style == ComposerStyle::Thread || self.is_fresh_fork(cx) {
            PickerFor::SentThread
        } else {
            PickerFor::NewThread
        };
        let label = self.who_answers_label(cx);
        let open = self.model_menu.is_open_or_opening();
        let disabled = picker == PickerFor::NewThread && self.replacing.is_some() && !open;
        let chip = self.render_who_answers_chip(label, disabled, cx);
        let thread = self.thread.clone();
        let client = self.client.clone();
        let view = cx.weak_entity();
        div()
            .debug_selector(|| "who-answers".into())
            .min_w_0()
            .flex_shrink_1()
            .child(
                PopoverMenu::new("who-answers")
                    .shrinkable_trigger()
                    .with_handle(self.model_menu.clone())
                    .menu(move |window, cx| {
                        // Gathered as the menu opens, not on every frame. Nothing opens it
                        // while this view is being updated (⌥⌘/ waits for the update's end).
                        let targets = view.upgrade()?.read(cx).model_picker_targets(picker, cx);
                        if targets.is_empty() {
                            return None;
                        }
                        let thread = thread.clone();
                        let client = client.clone();
                        let open_picker = view.upgrade()?.read(cx).open_model_picker.clone();
                        let restore = view
                            .upgrade()?
                            .read(cx)
                            .pending_picker_restore
                            .borrow_mut()
                            .take();
                        let view_for_pick = view.clone();
                        let pick_model =
                            Rc::new(move |target, choices, _: &mut Window, cx: &mut App| {
                                view_for_pick
                                    .update(cx, |view, cx| {
                                        view.pick_model_target(picker, target, choices, cx)
                                    })
                                    .log_err();
                            }) as crate::model_picker::PickModel;
                        let view_for_manage = view.clone();
                        let manage_models =
                            Rc::new(move |agent_id, _: &mut Window, cx: &mut App| {
                                view_for_manage
                                    .update(cx, |_, cx| {
                                        cx.emit(AgentViewEvent::OpenAgentModels { agent_id })
                                    })
                                    .log_err();
                            }) as crate::model_picker::ManageModels;
                        // Terminals replace a project draft only: not a sent thread's, a
                        // chat's or a workspaces pane's pick (topic 4 A).
                        let offers_terminal = view
                            .upgrade()
                            .is_some_and(|view| view.read(cx).picker_offers_terminal(picker, cx));
                        let view_for_terminal = view.clone();
                        let pick_terminal = offers_terminal.then(|| {
                            Rc::new(move |_: &mut Window, cx: &mut App| {
                                view_for_terminal
                                    .update(cx, |view, cx| view.replace_new_thread_terminal(cx))
                                    .log_err();
                            }) as crate::model_picker::PickTerminal
                        });
                        let menu = cx.new(|cx| {
                            ModelPicker::new(
                                thread,
                                client,
                                ModelPickerInput {
                                    targets,
                                    pick_model,
                                    pick_terminal,
                                    manage_models,
                                    restore,
                                },
                                window,
                                cx,
                            )
                        });
                        *open_picker.borrow_mut() = Some((picker, menu.downgrade()));
                        Some(menu)
                    })
                    .trigger(chip)
                    .anchor(picker.menu_anchor())
                    .offset(picker.menu_offset()),
            )
            .into_any_element()
    }

    /// The chip (`design/model-picker-3`, topic 6 B): 28 px height, agent icon, bolt while
    /// Fast mode is on, model name in crisp text + quiet muted "· High" rest, and chevron.
    fn render_who_answers_chip(
        &self,
        label: ModelChipLabel,
        disabled: bool,
        cx: &App,
    ) -> ButtonLike {
        let ModelChipLabel {
            model_name,
            fast,
            rest,
            fusion,
        } = label;
        let colors = cx.theme().colors();
        let text: SharedString = match &rest {
            Some(rest) => format!("{model_name} {rest}").into(),
            None => model_name.clone(),
        };
        // The button draws no background of its own: its hover, a smaller rounding than the
        // chip's, showed around the chip's corners. The chip itself takes the hover, and keeps
        // it while its menu is open.
        let open = self.model_menu.is_open_or_opening();
        ButtonLike::new("who-answers-trigger")
            .style(ButtonStyle::Transparent)
            .size(ButtonSize::None)
            .height(px(28.).into())
            .flex_shrink()
            .disabled(disabled)
            .child(
                h_flex()
                    .min_w_0()
                    .h_full()
                    .px_2()
                    .gap_1p5()
                    .rounded(px(8.))
                    .bg(if open {
                        colors.element_hover
                    } else {
                        colors.element_background.opacity(0.55)
                    })
                    .when(!disabled, |chip| {
                        chip.hover(|style| style.bg(colors.element_hover))
                    })
                    .border_1()
                    .border_color(colors.border)
                    .child(
                        div()
                            .flex_none()
                            .child(self.shown_agent_icon(cx).size(IconSize::XSmall)),
                    )
                    .when(fast, |chip| {
                        chip.child(
                            div()
                                .debug_selector(|| "who-answers-fast".into())
                                .flex_none()
                                .child(
                                    Icon::new(IconName::BoltFilled)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                    .child(
                        // A fusion lead stays full-bright with its " + sidekick · effort"
                        // muted after it, as one truncating label (6 B).
                        if fusion && rest.is_some() {
                            div()
                                .min_w_0()
                                .truncate()
                                .text_ui_sm(cx)
                                .text_color(if disabled {
                                    colors.text_muted
                                } else {
                                    colors.text
                                })
                                .child(gpui::StyledText::new(text.clone()).with_highlights([(
                                    model_name.len() + 1..text.len(),
                                    gpui::HighlightStyle {
                                        color: Some(colors.text_muted),
                                        ..Default::default()
                                    },
                                )]))
                                .debug_selector(|| "who-answers-label".into())
                                .into_any_element()
                        } else {
                            control_label(text, !disabled, cx)
                                .debug_selector(|| "who-answers-label".into())
                                .into_any_element()
                        },
                    )
                    .child(
                        div().flex_none().child(
                            Icon::new(IconName::ChevronDown)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        ),
                    ),
            )
    }
}
