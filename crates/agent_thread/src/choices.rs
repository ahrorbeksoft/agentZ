//! The thread's settings (model, effort, mode, …) as a session opens: the thread's own last
//! choices, or the agent's defaults for a thread that has none yet, applied one at a time as
//! Zed applies its defaults, before any prompt goes. An agent reopens a loaded session on its
//! own defaults (Claude Agent's "Default" model and effort), so the choices are kept with the
//! thread's transcript and applied again whenever its session opens.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::{select_choices, select_choices_of, select_offers};
use agentz_protocol::thread::SessionDefaults;

use crate::modes::is_synthetic_yolo;
use crate::{AgentThread, AgentThreadEvent};

/// The settings being applied to a session that just opened.
pub(crate) struct ChoicesRun {
    target: SessionDefaults,
    /// Each setting sent, with all of them as they were then. One isn't sent again in the same
    /// state, so settings that reset each other end, but one is again once another's change
    /// reset it (Zed's `attempted_defaults`).
    attempted: Vec<(acp::SessionConfigId, Vec<acp::SessionConfigOption>)>,
}

impl AgentThread {
    /// Starts applying the thread's choices, or the defaults, to the session that opened.
    /// Changing one setting can change others (a model has its own efforts), and an agent may
    /// answer a quick change before a slow one it got first (Claude Agent's model), so each
    /// goes once the one before is answered, as in Zed, and prompts wait until they're all in.
    pub(crate) fn apply_choices(&mut self) {
        let target = self
            .choices
            .clone()
            .unwrap_or_else(|| self.defaults.clone());
        if let Some(mode) = &target.mode
            && let Some(modes) = &self.view.state.modes
            && modes.current_mode_id != *mode
            && modes
                .available_modes
                .iter()
                .any(|available| available.id == *mode)
        {
            self.send_mode(mode.clone());
        }
        self.choices_run = Some(ChoicesRun {
            target,
            attempted: Vec::new(),
        });
        if !self.send_next_choice() {
            self.finish_choices();
        }
    }

    /// The thread's choices, or the defaults, that a new session can open on: sent with
    /// `session/new` to an agent that takes them there (ACP's `session/options`), so it doesn't
    /// open on its own model first. They go in the order the agent last listed its options, as
    /// in Zed, since one option (the model) can decide which values another accepts, and
    /// [`Self::apply_choices`] still gives those it ignored another chance.
    ///
    /// Only options the agent listed go, and values of their kind: a thread's choices can be
    /// another agent's, which it answered before, and an agent refuses the session for a kind
    /// of value it doesn't know. agentZ's own YOLO isn't the agent's to take.
    pub(crate) fn initial_config_options(&self) -> Vec<acp::InitialSessionConfigOption> {
        let takes_them = self
            .view
            .state
            .capabilities
            .session_capabilities
            .options
            .is_some();
        if !takes_them || !self.opens_session {
            return Vec::new();
        }
        let listed = match self.view.state.config_options.as_slice() {
            [] => self.listed_options.as_slice(),
            options => options,
        };
        let target = self.choices.as_ref().unwrap_or(&self.defaults);
        listed
            .iter()
            .filter_map(|option| {
                let (config_id, value) = target
                    .config_options
                    .iter()
                    .find(|(config_id, _)| *config_id == option.id)?;
                let is_of_its_kind = matches!(
                    (&option.kind, value),
                    (
                        acp::SessionConfigKind::Select(_),
                        acp::SessionConfigOptionValue::ValueId { .. }
                    ) | (
                        acp::SessionConfigKind::Boolean(_),
                        acp::SessionConfigOptionValue::Boolean { .. }
                    )
                );
                (is_of_its_kind && !is_synthetic_yolo(option, value))
                    .then(|| acp::InitialSessionConfigOption::new(config_id.clone(), value.clone()))
            })
            .collect()
    }

    /// Shows what the session will be set to, from before it opens until it is
    /// ([`agentz_protocol::thread::ThreadState::opening_choices`]): an agent opens on its own
    /// model and effort, which flashed in the composer before the thread's came.
    pub(crate) fn show_opening_choices(&mut self) {
        if !self.opens_session {
            return;
        }
        self.view.state.opening_choices = Some(
            self.choices
                .clone()
                .unwrap_or_else(|| self.defaults.clone()),
        );
    }

    /// Goes on with the settings once the agent answered the last one sent.
    pub(crate) fn choice_answered(&mut self) {
        if self.choices_run.is_none() {
            self.remember_choices();
            return;
        }
        if self.send_next_choice() {
            return;
        }
        self.finish_choices();
        for prompt in std::mem::take(&mut self.queued_prompts) {
            self.send_to_agent(prompt);
        }
    }

    /// The effort a launch asked for, as the user named it: it must be the session's once its
    /// settings settle ([`Self::finish_choices`]), or the launch fails rather than running at
    /// another.
    pub fn require_launch_effort(&mut self, effort: String) {
        self.required_effort = Some(effort);
    }

    /// What the session actually reports its model and its effort choices as
    /// ([`AgentThreadEvent::ModelReported`]): the answer to a session's opening, a setting the
    /// agent confirmed, or a change it announced — never the optimistic view a change writes
    /// first, whose model is already new while its efforts are still the previous one's.
    pub(crate) fn model_reported(&mut self) {
        let options = &self.view.state.config_options;
        // Only the model select's current value: its choices can run to the hundreds, and
        // this runs for every report.
        let Some((model_config, model)) = options.iter().find_map(|option| {
            if option.category.as_ref() != Some(&acp::SessionConfigOptionCategory::Model) {
                return None;
            }
            let acp::SessionConfigKind::Select(select) = &option.kind else {
                return None;
            };
            Some((option.id.clone(), select.current_value.0.to_string()))
        }) else {
            return;
        };
        let efforts = select_choices(options, acp::SessionConfigOptionCategory::ThoughtLevel)
            .map(|(_, choices, _)| choices)
            .unwrap_or_default();
        // A confirmed new model is one the session runs on, mid-turn too — unless its own
        // settings are still landing on another, whose report then settles it.
        let changed = self.reported_model.as_deref() != Some(model.as_str());
        let restoring = self.restoring_model(&model_config);
        self.reported_model = Some(model.clone());
        self.emit(AgentThreadEvent::ModelReported {
            model,
            efforts,
            changed,
            restoring,
        });
    }

    /// Whether the session's own settings still have another model to land: the target of a
    /// run in progress, or — on a session's first report, which comes before
    /// [`Self::apply_choices`] — the choices or defaults about to be applied. Only a model
    /// the session actually offers would switch it.
    fn restoring_model(&self, model_config: &acp::SessionConfigId) -> bool {
        let target = match &self.choices_run {
            Some(run) => Some(&run.target),
            None if self.opens_session && self.reported_model.is_none() => {
                Some(self.choices.as_ref().unwrap_or(&self.defaults))
            }
            None => None,
        };
        let Some((_, value)) = target.and_then(|target| {
            target
                .config_options
                .iter()
                .find(|(config_id, _)| config_id == model_config)
        }) else {
            return false;
        };
        self.view
            .state
            .config_options
            .iter()
            .find(|option| option.id == *model_config)
            .is_some_and(|option| applies(option, value))
    }

    /// A fusion sidekick pick: another pairing of the same lead. A model change resets the
    /// effort (Devin's does), so the session's own is sent again once the model's answer
    /// lands — a pick, not a launch, keeps it without the launch's strict failure.
    pub fn set_fusion_sidekick(
        &mut self,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
    ) {
        // The effort to keep, while the options still show the session's real one.
        let effort = select_choices(
            &self.view.state.config_options,
            acp::SessionConfigOptionCategory::ThoughtLevel,
        )
        .map(|(config_id, _, current)| (config_id, current));
        self.set_config_option(config_id, value);
        if let Some((effort_id, effort)) = effort
            && self.session.is_some()
        {
            self.choices_run = Some(ChoicesRun {
                target: SessionDefaults {
                    mode: None,
                    config_options: vec![(
                        effort_id,
                        acp::SessionConfigOptionValue::value_id(effort),
                    )],
                },
                attempted: Vec::new(),
            });
        }
    }

    /// Stops applying settings, as the user changes one: theirs is the last word, over a
    /// launch's required effort too.
    pub(crate) fn end_choices_run(&mut self) {
        self.required_effort = None;
        self.view.state.opening_choices = None;
        if self.choices_run.take().is_some() {
            for prompt in std::mem::take(&mut self.queued_prompts) {
                self.send_to_agent(prompt);
            }
        }
    }

    /// Sends the first setting the session doesn't have yet, in the agent's order — always
    /// sending the model ahead of the rest, since changing a model resets its efforts/speed
    /// and lets the session's first report show the chosen model immediately rather than
    /// flashing the agent's default. A required effort is matched against what the effort
    /// select now offers, by value or name, whatever id the launch guessed. False when
    /// there's none left: the ones the session doesn't offer are skipped.
    fn send_next_choice(&mut self) -> bool {
        let required_effort = self.required_effort.clone();
        let Some(run) = &mut self.choices_run else {
            return false;
        };
        let current = &self.view.state.config_options;
        let pending = |option: &acp::SessionConfigOption| {
            !run.attempted
                .iter()
                .any(|(config_id, options)| *config_id == option.id && options == current)
        };
        let target = |option: &acp::SessionConfigOption| {
            let (_, value) = run
                .target
                .config_options
                .iter()
                .find(|(config_id, _)| *config_id == option.id)?;
            applies(option, value).then(|| (option.id.clone(), value.clone()))
        };
        let is_model = |option: &acp::SessionConfigOption| {
            option.category.as_ref() == Some(&acp::SessionConfigOptionCategory::Model)
        };
        let next = current
            .iter()
            .filter(|option| pending(option) && is_model(option))
            .find_map(target)
            .or_else(|| {
                current
                    .iter()
                    .filter(|option| pending(option) && !is_model(option))
                    .find_map(|option| {
                        match (&required_effort, &option.category) {
                            // An effort the launch asked for overrides any effort the defaults
                            // would send; one the model doesn't offer is skipped, and
                            // finish_choices fails the launch.
                            (
                                Some(requested),
                                Some(acp::SessionConfigOptionCategory::ThoughtLevel),
                            ) => effort_to_send(option, requested).map(|value| {
                                (
                                    option.id.clone(),
                                    acp::SessionConfigOptionValue::value_id(value),
                                )
                            }),
                            _ => target(option),
                        }
                    })
            });
        let Some((config_id, value)) = next else {
            return false;
        };
        run.attempted.push((config_id.clone(), current.clone()));
        self.send_config_option(config_id, value);
        true
    }

    /// The settings are all in: the run ends and the session's choices are remembered for its
    /// next session. A launch's required effort is then checked against what the effort select
    /// now has — the resolved value it reports, not just that one was sent — and on a mismatch
    /// the launch fails, so no prompt runs at an effort the user didn't ask for.
    fn finish_choices(&mut self) {
        self.choices_run = None;
        self.view.state.opening_choices = None;
        self.remember_choices();
        let Some(requested) = self.required_effort.take() else {
            return;
        };
        let efforts = select_choices(
            &self.view.state.config_options,
            acp::SessionConfigOptionCategory::ThoughtLevel,
        );
        let landed = efforts.as_ref().is_some_and(|(_, choices, current)| {
            choices
                .iter()
                .find(|(id, name)| {
                    id.eq_ignore_ascii_case(&requested) || name.eq_ignore_ascii_case(&requested)
                })
                .is_some_and(|(id, _)| id == current)
        });
        if landed {
            return;
        }
        let detail = match efforts {
            Some((_, choices, _)) => format!(
                " Its efforts: {}.",
                choices
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            None => " It offers no effort.".to_string(),
        };
        self.fail(format!(
            "effort_unavailable: {} has no effort {requested}.{detail}",
            self.view.state.agent_name
        ));
    }

    /// Makes `options` part of what the session that opens next starts with, over what the
    /// thread or account remembers. Picking a favorite for another agent can happen before
    /// that agent's session exists, and the transcript's older choices would otherwise win.
    pub fn choose_for_next_session(&mut self, options: projects::ConfigValueChoices) {
        if options.is_empty() {
            return;
        }
        let mut choices = self
            .choices
            .clone()
            .unwrap_or_else(|| self.defaults.clone());
        for (config_id, value) in options {
            let value = match value {
                projects::ConfigValue::Switch(is_on) => {
                    acp::SessionConfigOptionValue::boolean(is_on)
                }
                projects::ConfigValue::Value(value) => {
                    acp::SessionConfigOptionValue::value_id(value)
                }
                projects::ConfigValue::SessionMode { mode } => {
                    choices.mode = Some(acp::SessionModeId::new(mode));
                    continue;
                }
            };
            let config_id = acp::SessionConfigId::new(config_id);
            choices
                .config_options
                .retain(|(existing, _)| *existing != config_id);
            choices.config_options.push((config_id, value));
        }
        self.choices = Some(choices);
        self.show_opening_choices();
        // They're kept with the transcript.
        self.conversation_revision += 1;
    }

    /// Keeps the session's settings as the thread's choices, for its next session. Not while
    /// they're being applied: until then they're the agent's own.
    pub(crate) fn remember_choices(&mut self) {
        if self.choices_run.is_some() || self.session.is_none() {
            return;
        }
        let choices = SessionDefaults {
            mode: self
                .view
                .state
                .modes
                .as_ref()
                .map(|modes| modes.current_mode_id.clone()),
            config_options: self
                .view
                .state
                .config_options
                .iter()
                .filter_map(|option| {
                    let value = match &option.kind {
                        acp::SessionConfigKind::Select(select) => {
                            acp::SessionConfigOptionValue::value_id(select.current_value.clone())
                        }
                        acp::SessionConfigKind::Boolean(boolean) => {
                            acp::SessionConfigOptionValue::boolean(boolean.current_value)
                        }
                        _ => return None,
                    };
                    Some((option.id.clone(), value))
                })
                .collect(),
        };
        if self.choices.as_ref() != Some(&choices) {
            self.note_plan_mode(&choices);
            self.choices = Some(choices);
            // It's kept with the transcript.
            self.conversation_revision += 1;
        }
    }
}

/// The value id a launch's required effort needs sending as, matched against what this effort
/// select offers, by value or name, case-insensitively. `None` when it doesn't offer the
/// effort, or already has it.
fn effort_to_send(option: &acp::SessionConfigOption, requested: &str) -> Option<String> {
    let acp::SessionConfigKind::Select(select) = &option.kind else {
        return None;
    };
    let (value, _) = select_choices_of(select).into_iter().find(|(id, name)| {
        id.eq_ignore_ascii_case(requested) || name.eq_ignore_ascii_case(requested)
    })?;
    (select.current_value.0.as_ref() != value.as_str()).then_some(value)
}

/// Whether `value` is offered and isn't the option's value already.
fn applies(option: &acp::SessionConfigOption, value: &acp::SessionConfigOptionValue) -> bool {
    match (&option.kind, value) {
        (
            acp::SessionConfigKind::Select(select),
            acp::SessionConfigOptionValue::ValueId { value },
        ) => select.current_value != *value && select_offers(select, value),
        (
            acp::SessionConfigKind::Boolean(boolean),
            acp::SessionConfigOptionValue::Boolean { value },
        ) => boolean.current_value != *value,
        _ => false,
    }
}
