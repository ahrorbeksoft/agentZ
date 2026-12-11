//! The thread's settings (model, effort, mode, …) as a session opens: the thread's own last
//! choices, or the agent's defaults for a thread that has none yet, applied one at a time as
//! Zed applies its defaults, before any prompt goes. An agent reopens a loaded session on its
//! own defaults (Claude Agent's "Default" model and effort), so the choices are kept with the
//! thread's transcript and applied again whenever its session opens.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::select_offers;
use agentz_protocol::thread::SessionDefaults;

use crate::AgentThread;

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
            self.choices_run = None;
            self.remember_choices();
        }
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
        self.choices_run = None;
        self.remember_choices();
        for prompt in std::mem::take(&mut self.queued_prompts) {
            self.send_to_agent(prompt);
        }
    }

    /// Stops applying settings, as the user changes one: theirs is the last word.
    pub(crate) fn end_choices_run(&mut self) {
        if self.choices_run.take().is_some() {
            for prompt in std::mem::take(&mut self.queued_prompts) {
                self.send_to_agent(prompt);
            }
        }
    }

    /// Sends the first setting the session doesn't have yet, in the agent's order. False when
    /// there's none left: the ones it no longer offers are skipped.
    fn send_next_choice(&mut self) -> bool {
        let Some(run) = &mut self.choices_run else {
            return false;
        };
        let current = &self.view.state.config_options;
        let next = current.iter().find_map(|option| {
            if run
                .attempted
                .iter()
                .any(|(config_id, options)| *config_id == option.id && options == current)
            {
                return None;
            }
            let (_, value) = run
                .target
                .config_options
                .iter()
                .find(|(config_id, _)| *config_id == option.id)?;
            applies(option, value).then(|| (option.id.clone(), value.clone()))
        });
        let Some((config_id, value)) = next else {
            return false;
        };
        run.attempted.push((config_id.clone(), current.clone()));
        self.send_config_option(config_id, value);
        true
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
            let config_id = acp::SessionConfigId::new(config_id);
            choices
                .config_options
                .retain(|(existing, _)| *existing != config_id);
            choices
                .config_options
                .push((config_id, acp::SessionConfigOptionValue::value_id(value)));
        }
        self.choices = Some(choices);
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
            self.choices = Some(choices);
            // It's kept with the transcript.
            self.conversation_revision += 1;
        }
    }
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
