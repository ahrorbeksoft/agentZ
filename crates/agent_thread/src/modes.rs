//! The session's settings and modes, as the agent offers them and the user changes them, and
//! the YOLO mode agentZ offers for Antigravity (`agy acp`), which has none of its own.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::agents::{select_choices_of, select_offers};
use agentz_protocol::thread::{Entry, ModeSwitch, SessionDefaults, ToolAnswer};

use crate::{AgentThread, AgentThreadEvent, MessageKind};

impl AgentThread {
    /// Makes the setting or mode changes in `change` as a tool asked for them: they're this
    /// thread's, and don't become what the user's new threads start with.
    pub fn choosing_for_this_thread(&mut self, change: impl FnOnce(&mut Self)) {
        self.chooses_for_this_thread = true;
        change(self);
        self.chooses_for_this_thread = false;
    }

    /// Changes one of the agent's session settings at the user's request, which also makes it
    /// the agent's default. The new value shows immediately and is reverted if the agent
    /// rejects it.
    pub fn set_config_option(
        &mut self,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
    ) {
        if self.session.is_none() {
            return;
        }
        if !self.chooses_for_this_thread {
            self.emit(AgentThreadEvent::ConfigOptionChanged(
                config_id.clone(),
                value.clone(),
            ));
        }
        let before = self.current_model_choice();
        self.send_config_option(config_id, value);
        self.note_turn_model_change(before);
        self.end_choices_run();
    }

    pub(crate) fn send_config_option(
        &mut self,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
    ) {
        if self.session.is_none() {
            return;
        }
        let previous = self.view.state.config_options.clone();
        let model_change = previous.iter().any(|option| {
            option.id == config_id
                && option.category == Some(acp::SessionConfigOptionCategory::Model)
        });
        let previous_synthetic_yolo = self.synthetic_yolo;
        let mut sent_value = value.clone();
        if self.synthesizes_yolo
            && let acp::SessionConfigOptionValue::ValueId { value: mode } = &value
            && previous
                .iter()
                .any(|option| option.id == config_id && is_mode_option(option))
        {
            self.synthetic_yolo = &*mode.0 == YOLO_MODE;
            if self.synthetic_yolo {
                sent_value = acp::SessionConfigOptionValue::ValueId {
                    value: acp::SessionConfigValueId::new(ANTIGRAVITY_ASKING_MODE),
                };
            }
            self.show_mode(&mode.0);
        }
        if let Some(option) = self
            .view
            .state
            .config_options
            .iter_mut()
            .find(|option| option.id == config_id)
        {
            match (&mut option.kind, &value) {
                (
                    acp::SessionConfigKind::Select(select),
                    acp::SessionConfigOptionValue::ValueId { value },
                ) => {
                    select.current_value = value.clone();
                }
                (
                    acp::SessionConfigKind::Boolean(boolean),
                    acp::SessionConfigOptionValue::Boolean { value },
                ) => {
                    boolean.current_value = *value;
                }
                _ => {}
            }
        }
        let Some(session) = &self.session else {
            return;
        };
        let request = acp::SetSessionConfigOptionRequest::new(
            session.session_id.clone(),
            config_id,
            sent_value,
        );
        let response = session.connection.send_request(request).block_task();
        self.config_changes += 1;
        let change = self.config_changes;
        self.spawn(async move {
            MessageKind::ConfigOptionSet {
                change,
                model_change,
                previous,
                previous_synthetic_yolo,
                result: response.await,
            }
        });
    }

    /// Changes the mode at the user's request, which also makes it the agent's default.
    pub fn set_mode(&mut self, mode_id: acp::SessionModeId) {
        if self.session.is_none() || self.view.state.modes.is_none() {
            return;
        }
        if !self.chooses_for_this_thread {
            self.emit(AgentThreadEvent::ModeChanged(mode_id.clone()));
        }
        self.send_mode(mode_id);
        self.end_choices_run();
    }

    pub(crate) fn send_mode(&mut self, mode_id: acp::SessionModeId) {
        let Some(session) = &self.session else {
            return;
        };
        let Some(modes) = &mut self.view.state.modes else {
            return;
        };
        let session_id = session.session_id.clone();
        let connection = session.connection.clone();
        let replaced = std::mem::replace(&mut modes.current_mode_id, mode_id.clone());
        let previous_mode =
            chosen_mode(&self.view.state.config_options).map_or(replaced, acp::SessionModeId::new);
        // In the mode selector too, where Codex doesn't report it.
        self.show_mode(&mode_id.0);
        let previous_synthetic_yolo = self.synthetic_yolo;
        let mut sent_mode = mode_id.clone();
        if self.synthesizes_yolo {
            self.synthetic_yolo = &*mode_id.0 == YOLO_MODE;
            if self.synthetic_yolo {
                sent_mode = acp::SessionModeId::new(ANTIGRAVITY_ASKING_MODE);
            }
        }
        let request = acp::SetSessionModeRequest::new(session_id, sent_mode);
        let response = connection.send_request(request).block_task();
        self.spawn(async move {
            MessageKind::ModeSet {
                mode: mode_id,
                previous_mode,
                previous_synthetic_yolo,
                result: response.await.map(|_| ()),
            }
        });
    }

    /// Offers agentZ's YOLO beside `agy acp`'s modes, and shows it chosen while it is
    /// ([`Self::synthesizes_yolo`]).
    pub(crate) fn offer_synthetic_yolo(&mut self) {
        if !self.synthesizes_yolo {
            return;
        }
        if let Some(modes) = &mut self.view.state.modes
            && !modes
                .available_modes
                .iter()
                .any(|mode| &*mode.id.0 == YOLO_MODE)
        {
            modes
                .available_modes
                .push(acp::SessionMode::new(YOLO_MODE, "YOLO").description(YOLO_DESCRIPTION));
        }
        let yolo = acp::SessionConfigValueId::new(YOLO_MODE);
        for option in &mut self.view.state.config_options {
            if !is_mode_option(option) {
                continue;
            }
            if let acp::SessionConfigKind::Select(select) = &mut option.kind
                && !select_offers(select, &yolo)
                && let acp::SessionConfigSelectOptions::Ungrouped(options) = &mut select.options
            {
                options.push(
                    acp::SessionConfigSelectOption::new(YOLO_MODE, "YOLO")
                        .description(YOLO_DESCRIPTION),
                );
            }
        }
        if self.synthetic_yolo {
            self.show_mode(YOLO_MODE);
        }
    }

    /// Shows `mode` as the agent's mode, both in its modes and in its mode selector, which
    /// `agy acp` both has.
    pub(crate) fn show_mode(&mut self, mode: &str) {
        if let Some(modes) = &mut self.view.state.modes
            && modes
                .available_modes
                .iter()
                .any(|offered| &*offered.id.0 == mode)
        {
            modes.current_mode_id = acp::SessionModeId::new(mode);
        }
        let value = acp::SessionConfigValueId::new(mode);
        for option in &mut self.view.state.config_options {
            if !is_mode_option(option) {
                continue;
            }
            if let acp::SessionConfigKind::Select(select) = &mut option.kind
                && select_offers(select, &value)
            {
                select.current_value = value.clone();
            }
        }
    }

    /// The agent reported its mode. While agentZ's YOLO is on, `agy acp` is in `default`, which
    /// still shows as YOLO; a mode it switched to on its own (planning) ends YOLO. Otherwise
    /// its modes and its mode selector show what it reported, which it may report in one only.
    pub(crate) fn agent_mode_reported(&mut self, mode: Option<String>) {
        if !self.synthesizes_yolo {
            return;
        }
        if self.synthetic_yolo
            && mode
                .as_deref()
                .is_some_and(|mode| mode != ANTIGRAVITY_ASKING_MODE && mode != YOLO_MODE)
        {
            self.synthetic_yolo = false;
        }
        self.offer_synthetic_yolo();
        if !self.synthetic_yolo
            && let Some(mode) = mode
        {
            self.show_mode(&mode);
        }
    }

    /// The agent said which mode it's in, if it did.
    pub(crate) fn mode_confirmed(&mut self, mode: Option<String>) {
        if mode.is_some() {
            self.confirmed_mode = mode;
        }
    }

    /// Whether the thread is in a mode that approves everything: the user's choice, and the
    /// agent's own word. So it ends as the user leaves the mode, before the agent has heard of
    /// it, and starts once the agent has taken it, which it may not.
    pub(crate) fn is_bypassing(&self) -> bool {
        let state = &self.view.state;
        let chosen = current_mode(state.modes.as_ref(), &state.config_options);
        [&chosen, &self.confirmed_mode].into_iter().all(|mode| {
            mode.as_deref()
                .is_some_and(|mode| BYPASS_MODES.contains(&mode))
        })
    }

    /// The agent reported its settings, its mode selector among them.
    pub(crate) fn mode_option_reported(&mut self) {
        let mode = chosen_mode(&self.view.state.config_options);
        self.agent_mode_reported(mode);
    }

    /// Tells the thread's owner the mode it leaves as it enters Plan mode, and that it left
    /// Plan, as its settings go from [`Self::choices`] to `choices`.
    pub(crate) fn note_plan_mode(&mut self, choices: &SessionDefaults) {
        let before = self
            .choices
            .as_ref()
            .and_then(|choices| self.mode_among(choices));
        let (Some(before), Some(now)) = (before, self.mode_among(choices)) else {
            return;
        };
        match (self.is_plan_mode(&before), self.is_plan_mode(&now)) {
            (false, true) => self.emit(AgentThreadEvent::ModeBeforePlan(Some(before))),
            (true, false) => self.emit(AgentThreadEvent::ModeBeforePlan(None)),
            _ => {}
        }
    }

    /// The mode `choices` has, by the agent's mode selector or, without one, its modes.
    fn mode_among(&self, choices: &SessionDefaults) -> Option<String> {
        let options = &self.view.state.config_options;
        let Some(selector) = options.iter().find(|option| is_mode_option(option)) else {
            return choices.mode.as_ref().map(|mode| mode.0.to_string());
        };
        choices
            .config_options
            .iter()
            .find_map(|(id, value)| match value {
                acp::SessionConfigOptionValue::ValueId { value } if *id == selector.id => {
                    Some(value.0.to_string())
                }
                _ => None,
            })
    }

    /// Whether `mode` is Plan by its id or its name, as the app tells it.
    fn is_plan_mode(&self, mode: &str) -> bool {
        let state = &self.view.state;
        let of_selector = state
            .config_options
            .iter()
            .filter(|option| is_mode_option(option))
            .filter_map(|option| match &option.kind {
                acp::SessionConfigKind::Select(select) => Some(select_choices_of(select)),
                _ => None,
            })
            .flatten();
        let of_modes = state
            .modes
            .iter()
            .flat_map(|modes| &modes.available_modes)
            .map(|offered| (offered.id.0.to_string(), offered.name.clone()));
        mode.to_ascii_lowercase().contains("plan")
            || of_selector
                .chain(of_modes)
                .any(|(id, name)| id == mode && name.to_ascii_lowercase().contains("plan"))
    }

    /// Notes a change of the agent's mode from `before` on the tool call this turn that asked
    /// for it once the user allowed it, as Claude Agent's ExitPlanMode leaves plan mode.
    pub(crate) fn note_mode_switch(&mut self, before: Option<String>) {
        let (Some(from), Some(to)) = (before, self.view.mode_name()) else {
            return;
        };
        if from == to {
            return;
        }
        let Some(index) = self
            .view
            .entries
            .iter()
            .rev()
            .take_while(|entry| !matches!(entry, Entry::UserMessage(_)))
            .position(|entry| {
                matches!(entry, Entry::ToolCall(tool_call)
                if tool_call.kind == acp::ToolKind::SwitchMode
                    && tool_call.mode_switch.is_none()
                    && tool_call.answer.as_ref().is_some_and(|answer| {
                        matches!(answer, ToolAnswer::Chose(_)) && !answer.is_denied()
                    }))
            })
            .map(|position| self.view.entries.len() - 1 - position)
        else {
            return;
        };
        self.entry_changed(index);
        if let Entry::ToolCall(tool_call) = &mut self.view.entries[index] {
            tool_call.mode_switch = Some(ModeSwitch { from, to });
        }
    }
}

/// `agy acp`'s names in `initialize`: "Antigravity ACP Server" now (t3code verifies its
/// install by it), "antigravity-acp" in earlier releases (1.3).
pub(crate) const ANTIGRAVITY_AGENT_NAMES: [&str; 2] = ["Antigravity ACP Server", "antigravity-acp"];

/// The mode Antigravity's CLI has and `agy acp` (1.5) refuses. agentZ offers it there itself
/// ([`AgentThread::synthesizes_yolo`]), as t3code does.
const YOLO_MODE: &str = "yolo";
const YOLO_DESCRIPTION: &str = "Auto-approve all tools";

/// The mode `agy acp` is in while agentZ's YOLO answers its requests: it asks before acting,
/// and can be switched from without a new session.
const ANTIGRAVITY_ASKING_MODE: &str = "default";

/// Antigravity's own questions come as permission requests with tool call ids like this,
/// and their choices are answers, not approvals (t3code's `isAntigravityUserInputRequest`).
pub(crate) const ANTIGRAVITY_QUESTION_PREFIX: &str = "interaction_";

/// `agy acp` 1.5.0 steers a running turn with the next prompt; 1.4 queues it.
const ANTIGRAVITY_PROMPT_STEERING_RELEASE: [u64; 3] = [1, 5, 0];

pub(crate) fn is_antigravity(agent_info: Option<&acp::Implementation>) -> bool {
    agent_info.is_some_and(|info| ANTIGRAVITY_AGENT_NAMES.contains(&info.name.as_str()))
}

/// The version `agy acp` reports, as `1.5.2`, `v1.5.2` or `agy_acp_server_1.5.2` (t3code's
/// `parseAntigravityVersion`).
pub(crate) fn antigravity_version(version: &str) -> Option<[u64; 3]> {
    fn number(digits: &str) -> Option<u64> {
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    }
    let version = version.trim();
    let version = version
        .strip_prefix("agy_acp_server_")
        .or_else(|| version.strip_prefix('v'))
        .unwrap_or(version);
    let mut parts = version.splitn(3, '.');
    let major = number(parts.next()?)?;
    let minor = number(parts.next()?)?;
    let rest = parts.next()?;
    let end = rest
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(rest.len());
    let patch = number(&rest[..end])?;
    Some([major, minor, patch])
}

/// Whether the agent is `agy acp` that steers a running turn with the next prompt, on ACP v1.
pub(crate) fn antigravity_steers_with_prompt(agent_info: Option<&acp::Implementation>) -> bool {
    agent_info
        .filter(|info| is_antigravity(Some(info)))
        .and_then(|info| antigravity_version(&info.version))
        .is_some_and(|version| version >= ANTIGRAVITY_PROMPT_STEERING_RELEASE)
}

/// Whether the option is the agent's mode selector.
pub(crate) fn is_mode_option(option: &acp::SessionConfigOption) -> bool {
    option.category == Some(acp::SessionConfigOptionCategory::Mode) || &*option.id.0 == "mode"
}

/// Whether the agent offers YOLO itself, as a mode or in its mode selector.
pub(crate) fn offers_yolo(
    modes: Option<&acp::SessionModeState>,
    config_options: &[acp::SessionConfigOption],
) -> bool {
    let yolo = acp::SessionConfigValueId::new(YOLO_MODE);
    modes.is_some_and(|modes| {
        modes
            .available_modes
            .iter()
            .any(|mode| &*mode.id.0 == YOLO_MODE)
    }) || config_options.iter().filter(|option| is_mode_option(option)).any(|option| {
        matches!(&option.kind, acp::SessionConfigKind::Select(select) if select_offers(select, &yolo))
    })
}

/// Whether the thread's state carries the YOLO entry agentZ synthesized (used when adopting
/// a snapshot from a server that didn't serialize `synthesizes_yolo`).
#[cfg(unix)]
pub(crate) fn has_synthetic_yolo_entry(
    modes: Option<&acp::SessionModeState>,
    config_options: &[acp::SessionConfigOption],
) -> bool {
    modes.is_some_and(|modes| {
        modes.available_modes.iter().any(|mode| {
            &*mode.id.0 == YOLO_MODE && mode.description.as_deref() == Some(YOLO_DESCRIPTION)
        })
    }) || config_options.iter().any(has_synthetic_yolo_choice)
}

fn has_synthetic_yolo_choice(option: &acp::SessionConfigOption) -> bool {
    let acp::SessionConfigKind::Select(select) = &option.kind else {
        return false;
    };
    let acp::SessionConfigSelectOptions::Ungrouped(choices) = &select.options else {
        return false;
    };
    is_mode_option(option)
        && choices.iter().any(|choice| {
            &*choice.value.0 == YOLO_MODE && choice.description.as_deref() == Some(YOLO_DESCRIPTION)
        })
}

/// Whether `value` is the YOLO agentZ put among the choices of `option`, which the agent
/// doesn't know.
pub(crate) fn is_synthetic_yolo(
    option: &acp::SessionConfigOption,
    value: &acp::SessionConfigOptionValue,
) -> bool {
    matches!(value, acp::SessionConfigOptionValue::ValueId { value } if &*value.0 == YOLO_MODE)
        && has_synthetic_yolo_choice(option)
}

/// Whether the thread's state currently displays YOLO as its chosen mode.
#[cfg(unix)]
pub(crate) fn is_showing_yolo(
    modes: Option<&acp::SessionModeState>,
    config_options: &[acp::SessionConfigOption],
) -> bool {
    modes.is_some_and(|modes| &*modes.current_mode_id.0 == YOLO_MODE)
        || chosen_mode(config_options).as_deref() == Some(YOLO_MODE)
}

/// The modes that approve everything, by the ids of the agents known to have one: Claude
/// Agent's, Devin's, and Codex's (its adapter's now, and in earlier releases). An agent's
/// highest autonomy that still asks before some commands, as Droid's does, isn't one.
const BYPASS_MODES: [&str; 4] = [
    CLAUDES_BYPASS_MODE,
    "bypass",
    "agent-full-access",
    "full-access",
];

/// Whether an agent in this mode does everything without asking, or agentZ answers for the user.
pub fn never_asks(mode: &str) -> bool {
    mode == YOLO_MODE || BYPASS_MODES.contains(&mode)
}

pub(crate) const CLAUDES_BYPASS_MODE: &str = "bypassPermissions";

/// The session's mode: its mode selector's, or the current one of its modes for an agent that
/// has no selector.
pub(crate) fn current_mode(
    modes: Option<&acp::SessionModeState>,
    config_options: &[acp::SessionConfigOption],
) -> Option<String> {
    chosen_mode(config_options).or_else(|| modes.map(|modes| modes.current_mode_id.0.to_string()))
}

/// The mode the agent's mode selector has chosen.
pub(crate) fn chosen_mode(config_options: &[acp::SessionConfigOption]) -> Option<String> {
    config_options.iter().find_map(|option| match &option.kind {
        acp::SessionConfigKind::Select(select) if is_mode_option(option) => {
            Some(select.current_value.0.to_string())
        }
        _ => None,
    })
}

/// The option agentZ's YOLO answers a permission request with: allowed this once, since
/// "always" can leave a rule with the agent that outlasts YOLO.
pub(crate) fn yolo_approval(options: &[acp::PermissionOption]) -> Option<acp::PermissionOptionId> {
    [
        acp::PermissionOptionKind::AllowOnce,
        acp::PermissionOptionKind::AllowAlways,
    ]
    .into_iter()
    .find_map(|kind| {
        options
            .iter()
            .find(|option| option.kind == kind)
            .map(|option| option.option_id.clone())
    })
}
