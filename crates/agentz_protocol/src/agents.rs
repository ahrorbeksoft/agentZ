//! Agents: the registry's listing, what's installed, how to start one, each agent's settings,
//! and the sessions it keeps.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use collections::HashMap;
use gpui_shared_string::SharedString;
use projects::{ProjectId, ThreadId};
use serde::{Deserialize, Serialize};

use crate::accounts::AccountSupport;
use crate::thread::{AuthStatus, LoginIdentity, SessionDefaults};

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentId(pub SharedString);

impl AgentId {
    pub fn new(id: impl Into<SharedString>) -> Self {
        AgentId(id.into())
    }
}

impl std::fmt::Display for AgentId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// The environment variable that marks one launch of an agent, by which the server finds what
/// the agent leaves running when it ends (`agent_thread`'s `left_running`). An app or a server
/// an agent starts drops it, so what they start in turn isn't taken for the agent's.
pub const LAUNCH_VARIABLE: &str = "AGENTZ_AGENT_LAUNCH";

/// Drops [`LAUNCH_VARIABLE`], for an app or a server that an agent started, from its shell or
/// through the app: neither it nor the terminals and agents it starts are that agent's to end.
///
/// # Safety
///
/// Call it before any other thread runs: it changes the environment.
pub unsafe fn forget_launch() {
    // Removed, the variable would still be in the environment the system shows of this
    // process, which is the memory it started with. So its value goes from there first.
    #[cfg(unix)]
    if let Ok(name) = std::ffi::CString::new(LAUNCH_VARIABLE) {
        // SAFETY: the value is a string in this process's own environment, and as the caller
        // says, nothing else reads or changes that now.
        unsafe {
            let value = libc::getenv(name.as_ptr());
            if !value.is_null() {
                std::ptr::write_bytes(value, b'-', libc::strlen(value));
            }
        }
    }
    // SAFETY: as the caller says, no other thread runs yet.
    unsafe { std::env::remove_var(LAUNCH_VARIABLE) };
}

/// How to start an installed agent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentCommand {
    pub path: PathBuf,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    /// Left out of the environment the agent inherits, unless `env` sets them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_remove: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegistryAgentMetadata {
    pub id: AgentId,
    pub name: SharedString,
    pub description: SharedString,
    pub version: SharedString,
    #[serde(default)]
    pub repository: Option<SharedString>,
    #[serde(default)]
    pub website: Option<SharedString>,
    #[serde(default)]
    pub license_url: Option<SharedString>,
    /// The agent's icon, which [`crate::Request::AgentIcons`] fetches. Every machine reads the
    /// same registry, so a client fetches it once for all of them.
    #[serde(default)]
    pub icon: Option<IconId>,
}

/// An icon, by a hash of its SVG: the same on every machine that has it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct IconId(pub SharedString);

/// An icon's SVG markup, which clients draw in the text color (the ACP Registry's icons use
/// `currentColor`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentIcon {
    pub id: IconId,
    pub svg: SharedString,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum InstallState {
    NotInstalled,
    Installing,
    /// The version there keeps working while a newer one installs, and when that fails.
    Installed {
        version: SharedString,
        update_available: bool,
        #[serde(default)]
        is_updating: bool,
        /// Why the last try to update it failed.
        #[serde(default)]
        update_error: Option<SharedString>,
    },
    /// Its first install failed.
    Failed(SharedString),
}

impl InstallState {
    /// Installed, with nothing newer.
    pub fn installed(version: impl Into<SharedString>) -> Self {
        Self::Installed {
            version: version.into(),
            update_available: false,
            is_updating: false,
            update_error: None,
        }
    }

    /// Installed, with a newer version in the registry.
    pub fn outdated(version: impl Into<SharedString>) -> Self {
        Self::Installed {
            version: version.into(),
            update_available: true,
            is_updating: false,
            update_error: None,
        }
    }

    pub fn is_installed(&self) -> bool {
        matches!(self, Self::Installed { .. })
    }

    /// Installing for the first time, or updating.
    pub fn is_installing(&self) -> bool {
        matches!(
            self,
            Self::Installing
                | Self::Installed {
                    is_updating: true,
                    ..
                }
        )
    }
}

/// An agent in the registry, as clients list it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentListing {
    pub metadata: RegistryAgentMetadata,
    pub supports_current_platform: bool,
    pub install_state: InstallState,
    /// How a custom agent starts, to edit it. `None` for the registry's agents.
    #[serde(default)]
    pub custom_command: Option<AgentCommand>,
    /// What it offers for accounts, if it can have more than its own login.
    #[serde(default)]
    pub accounts: Option<AccountSupport>,
}

/// A custom agent as Settings › Agents adds or changes it ([`crate::Request::SaveCustomAgent`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomAgentChange {
    /// `None` adds one.
    pub agent_id: Option<AgentId>,
    /// Blank takes the name the agent gives itself.
    pub name: String,
    /// Its `env` is every variable the agent keeps, those only in its settings included.
    pub command: AgentCommand,
}

impl AgentListing {
    pub fn id(&self) -> &AgentId {
        &self.metadata.id
    }

    pub fn name(&self) -> &SharedString {
        &self.metadata.name
    }

    pub fn description(&self) -> &SharedString {
        &self.metadata.description
    }

    pub fn version(&self) -> &SharedString {
        &self.metadata.version
    }

    pub fn icon(&self) -> Option<&IconId> {
        self.metadata.icon.as_ref()
    }

    pub fn supports_current_platform(&self) -> bool {
        self.supports_current_platform
    }

    pub fn is_custom(&self) -> bool {
        self.custom_command.is_some()
    }
}

/// The registry as clients see it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RegistrySnapshot {
    pub agents: Vec<AgentListing>,
    pub is_fetching: bool,
    pub fetch_error: Option<SharedString>,
}

impl RegistrySnapshot {
    /// A hash of the snapshot's contents, the same in every process, for a client to say which
    /// copy it has ([`crate::Request::ResubscribeSession`]): FNV-1a of its JSON.
    pub fn content_hash(&self) -> u64 {
        let json = serde_json::to_vec(self).unwrap_or_default();
        json.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    pub fn agents(&self) -> &[AgentListing] {
        &self.agents
    }

    pub fn agent(&self, id: &AgentId) -> Option<&AgentListing> {
        self.agents.iter().find(|agent| agent.id() == id)
    }

    pub fn is_fetching(&self) -> bool {
        self.is_fetching
    }

    pub fn fetch_error(&self) -> Option<SharedString> {
        self.fetch_error.clone()
    }

    pub fn install_state(&self, id: &AgentId) -> InstallState {
        self.agent(id)
            .map(|agent| agent.install_state.clone())
            .unwrap_or(InstallState::NotInstalled)
    }
}

/// What Zed keeps for each external agent: its environment and the defaults for new sessions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    pub env: BTreeMap<String, String>,
    /// The defaults set in Settings, which come first.
    pub default_mode: Option<acp::SessionModeId>,
    pub default_config_options: BTreeMap<String, acp::SessionConfigOptionValue>,
    /// The user's last picks in a thread, the defaults for what Settings leaves as "Last used"
    /// (Zed's last choice becomes the default; the user's word of December 9, 2026: a default
    /// set in Settings comes first).
    pub last_mode: Option<acp::SessionModeId>,
    pub last_config_options: BTreeMap<String, acp::SessionConfigOptionValue>,
    /// The settings and modes the agent last offered, so its settings page can list them
    /// without starting a session.
    pub known_config_options: Vec<acp::SessionConfigOption>,
    pub known_modes: Option<acp::SessionModeState>,
    /// The method of the login agentZ made, while the agent still has it, to say how it's
    /// logged in. ACP has no way to ask the agent. `None` while it's logged in means it was
    /// logged in outside agentZ, as by its own CLI.
    pub login_method: Option<String>,
    /// The account the agent reported after agentZ logged it in. Another one later means it was
    /// logged in again outside agentZ.
    pub login_identity: Option<LoginIdentity>,
    /// The defaults were copied from another account, which may offer what this one doesn't:
    /// those are dropped once a session lists what this one offers.
    pub copied_defaults: bool,
    /// The MCP servers the agent said it takes when it last started, kept in the agent's own
    /// settings for all its accounts, so Settings › MCP Servers can name agents that can't
    /// take remote ones. `None` until it has started.
    pub mcp_capabilities: Option<acp::McpCapabilities>,
    /// The account's own model preferences, in place of Shared's (its Models tab's "Use shared
    /// settings" off). `None` follows Shared's, which are the app's.
    pub models: Option<crate::models::ModelPreferences>,
    /// The default fusion pairing, a `fusion-<lead>-sidekick-<sidekick>` value, for a Devin
    /// default model that isn't a pairing itself. It follows Shared's defaults like
    /// `default_mode` does (`design/devin-fusion`, plan §3).
    pub default_fusion: Option<String>,
    /// The sidekick each fusion lead last ran with, a per-account memory even while the
    /// account follows Shared's defaults (decision 3 C).
    pub fusion_sidekicks: BTreeMap<String, RememberedSidekick>,
    /// The efforts each model was actually seen offering, by its value: learned from
    /// sessions' real reports (a model change updates them), so an effort for another model
    /// than the current one is checked against its own list rather than the last seen
    /// current's.
    pub model_efforts: BTreeMap<String, Vec<(String, String)>>,
}

/// The sidekick a Devin fusion lead last ran with, and when (decision 3 C: each lead
/// remembers its last sidekick, Forget drops it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RememberedSidekick {
    /// Its model value (`swe-2-high`), effort included.
    pub sidekick: String,
    pub used_at: SystemTime,
}

/// [`crate::Request::ListAgentSessions`]'s answer: the conversations an agent keeps on the
/// server's machine, from ACP's `session/list`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AgentSessions {
    /// As the agent orders them.
    Listed(Vec<AgentSession>),
    /// The agent doesn't support `session/list`.
    Unsupported,
    /// The agent wants a login first.
    LoggedOut,
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

/// One of an agent's sessions, and where it would go as a thread.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentSession {
    pub session_id: String,
    /// The folder it ran in, as the agent reports it.
    pub cwd: PathBuf,
    #[serde(default)]
    pub title: Option<String>,
    /// When the agent last worked on it.
    #[serde(default)]
    pub updated_at: Option<SystemTime>,
    /// The project whose folder, or one of whose worktrees or pastures, `cwd` is. Only these
    /// sessions can be imported, since a thread belongs to a project.
    #[serde(default)]
    pub project_id: Option<ProjectId>,
    /// The project's worktree or pasture `cwd` is, or `None` for the project's own folder.
    #[serde(default)]
    pub workspace: Option<PathBuf>,
    /// The thread that has it already.
    #[serde(default)]
    pub thread_id: Option<ThreadId>,
}

impl AgentSettings {
    /// agentZ logged the agent in with `method`.
    pub fn logged_in(&mut self, method: String) {
        self.login_method = Some(method);
        self.login_identity = None;
    }

    /// The agent is logged out, whoever logged it out.
    pub fn logged_out(&mut self) {
        self.login_method = None;
        self.login_identity = None;
    }

    /// Follows the account the agent reports. The first one after agentZ logged it in is the
    /// login agentZ made; a different one means it was logged in again outside agentZ.
    pub fn account_reported(&mut self, status: &AuthStatus) {
        if !status.is_logged_in() {
            self.logged_out();
            return;
        }
        if self.login_method.is_none() {
            return;
        }
        let identity = status.identity();
        match &self.login_identity {
            Some(known) if known.differs_from(&identity) => self.logged_out(),
            // Keep the one that says more.
            Some(known) if known.key.is_some() => {}
            _ => self.login_identity = Some(identity),
        }
    }

    /// What a session of the account offers. Copied defaults it doesn't offer go now.
    pub fn learn_offers(
        &mut self,
        config_options: Vec<acp::SessionConfigOption>,
        modes: Option<acp::SessionModeState>,
    ) {
        self.known_config_options = config_options;
        self.known_modes = modes;
        if std::mem::take(&mut self.copied_defaults) {
            self.drop_unoffered_defaults();
        }
    }

    /// "Copy settings from": another account's Environment and defaults in place of these. The
    /// defaults are checked against what this account offers as soon as it's known.
    pub fn copy_settings(&mut self, from: &AgentSettings) {
        self.env = from.env.clone();
        self.copy_defaults(
            from.default_mode.clone(),
            from.default_config_options.clone(),
            from.default_fusion.clone(),
        );
    }

    /// Another account's or Shared's defaults in place of these, checked against what this
    /// account offers as soon as it's known.
    pub fn copy_defaults(
        &mut self,
        mode: Option<acp::SessionModeId>,
        config_options: BTreeMap<String, acp::SessionConfigOptionValue>,
        default_fusion: Option<String>,
    ) {
        self.default_mode = mode;
        self.default_config_options = config_options;
        self.default_fusion = default_fusion;
        if self.known_config_options.is_empty() && self.known_modes.is_none() {
            self.copied_defaults = true;
        } else {
            self.drop_unoffered_defaults();
        }
    }

    /// No defaults of its own, as while it uses Shared's.
    pub fn clear_defaults(&mut self) {
        self.default_mode = None;
        self.default_config_options.clear();
        self.last_mode = None;
        self.last_config_options.clear();
        self.default_fusion = None;
        self.copied_defaults = false;
    }

    fn drop_unoffered_defaults(&mut self) {
        let options = &self.known_config_options;
        let offered = |config_id: &String, value: &acp::SessionConfigOptionValue| {
            options
                .iter()
                .find(|option| *option.id.0 == **config_id)
                .is_some_and(|option| offers(option, value))
        };
        self.default_config_options
            .retain(|config_id, value| offered(config_id, value));
        self.last_config_options
            .retain(|config_id, value| offered(config_id, value));
        let mode_offered = |mode: &acp::SessionModeId| {
            self.known_modes.as_ref().is_some_and(|modes| {
                modes
                    .available_modes
                    .iter()
                    .any(|available| available.id == *mode)
            })
        };
        if self
            .default_mode
            .as_ref()
            .is_some_and(|mode| !mode_offered(mode))
        {
            self.default_mode = None;
        }
    }

    /// What a thread's first session starts with: the defaults set in Settings, and the last
    /// picks for the rest.
    pub fn session_defaults(&self) -> SessionDefaults {
        let mut config_options = self.last_config_options.clone();
        config_options.extend(
            self.default_config_options
                .iter()
                .map(|(id, value)| (id.clone(), value.clone())),
        );
        SessionDefaults {
            mode: self.default_mode.clone().or_else(|| self.last_mode.clone()),
            config_options: config_options
                .into_iter()
                .map(|(id, value)| (acp::SessionConfigId::new(id), value))
                .collect(),
        }
    }
}

/// Whether `value` is one of the option's choices.
pub fn offers(option: &acp::SessionConfigOption, value: &acp::SessionConfigOptionValue) -> bool {
    match (&option.kind, value) {
        (
            acp::SessionConfigKind::Select(select),
            acp::SessionConfigOptionValue::ValueId { value },
        ) => select_offers(select, value),
        (acp::SessionConfigKind::Boolean(_), acp::SessionConfigOptionValue::Boolean { .. }) => true,
        _ => false,
    }
}

pub fn select_offers(select: &acp::SessionConfigSelect, value: &acp::SessionConfigValueId) -> bool {
    choice_name(&select.options, value).is_some()
}

/// A select's choices in the agent's order, each with the name of the group it's in, if any.
/// None for a kind of options that came to ACP after this.
pub fn choices(
    options: &acp::SessionConfigSelectOptions,
) -> impl Iterator<Item = (Option<&str>, &acp::SessionConfigSelectOption)> {
    let (ungrouped, groups): (&[_], &[_]) = match options {
        acp::SessionConfigSelectOptions::Ungrouped(choices) => (choices, &[]),
        acp::SessionConfigSelectOptions::Grouped(groups) => (&[], groups),
        _ => (&[], &[]),
    };
    let grouped = groups
        .iter()
        .flat_map(|group: &acp::SessionConfigSelectGroup| {
            group
                .options
                .iter()
                .map(|choice| (Some(group.name.as_str()), choice))
        });
    ungrouped.iter().map(|choice| (None, choice)).chain(grouped)
}

/// The name of a select's choice with the value.
pub fn choice_name<'a>(
    options: &'a acp::SessionConfigSelectOptions,
    value: &acp::SessionConfigValueId,
) -> Option<&'a str> {
    choices(options)
        .find(|(_, choice)| choice.value == *value)
        .map(|(_, choice)| choice.name.as_str())
}

/// The first selector of the category among the options: its id, its choices (value id and
/// name, grouped ones too), and its current value.
pub fn select_choices(
    options: &[acp::SessionConfigOption],
    category: acp::SessionConfigOptionCategory,
) -> Option<(acp::SessionConfigId, Vec<(String, String)>, String)> {
    options.iter().find_map(|option| {
        if option.category.as_ref() != Some(&category) {
            return None;
        }
        let acp::SessionConfigKind::Select(select) = &option.kind else {
            return None;
        };
        Some((
            option.id.clone(),
            select_choices_of(select),
            select.current_value.0.to_string(),
        ))
    })
}

/// Whether a setting is the model's speed: ACP's `speed` category, or one an agent names so
/// under another category or none (Claude Agent's and Codex's Fast mode, Devin's Speed).
pub fn is_speed_option(option: &acp::SessionConfigOption) -> bool {
    match &option.category {
        Some(acp::SessionConfigOptionCategory::Speed) => true,
        None
        | Some(
            acp::SessionConfigOptionCategory::ModelConfig
            | acp::SessionConfigOptionCategory::Other(_),
        ) => names_speed(&option.name),
        _ => false,
    }
}

/// Whether a setting's name or id says it's the speed: "Speed", "Fast", "Fast mode".
pub fn names_speed(name: &str) -> bool {
    let name = name.to_lowercase();
    name == "speed" || name.starts_with("fast")
}

/// A select's choices as `(value, name)`, grouped options flattened in their order.
pub fn select_choices_of(select: &acp::SessionConfigSelect) -> Vec<(String, String)> {
    choices(&select.options)
        .map(|(_, choice)| (choice.value.0.to_string(), choice.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::thread::AuthAccount;

    fn account(email: Option<&str>) -> AuthStatus {
        AuthStatus {
            kind: "account".into(),
            label: Some("Claude Max".into()),
            account: Some(AuthAccount {
                email: email.map(str::to_string),
                ..Default::default()
            }),
            detail: None,
        }
    }

    #[test]
    fn copied_defaults_this_account_doesnt_offer_are_dropped() {
        let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
            {"id": "model", "name": "Model", "type": "select", "currentValue": "sonnet",
             "options": [{"value": "sonnet", "name": "Sonnet"}, {"value": "haiku", "name": "Haiku"}]},
            {"id": "fast", "name": "Fast", "type": "boolean", "currentValue": false},
        ]))
        .expect("options");
        let modes: acp::SessionModeState = serde_json::from_value(serde_json::json!({
            "currentModeId": "default",
            "availableModes": [{"id": "default", "name": "Default"}],
        }))
        .expect("modes");
        let from = AgentSettings {
            env: BTreeMap::from([("HTTPS_PROXY".into(), "http://proxy:3128".into())]),
            default_mode: Some(acp::SessionModeId::new("plan")),
            default_config_options: BTreeMap::from([
                (
                    "model".into(),
                    acp::SessionConfigOptionValue::value_id("opus"),
                ),
                ("fast".into(), acp::SessionConfigOptionValue::boolean(true)),
                (
                    "effort".into(),
                    acp::SessionConfigOptionValue::value_id("high"),
                ),
            ]),
            ..AgentSettings::default()
        };

        // Copied before the account's first session, they wait for it.
        let mut settings = AgentSettings::default();
        settings.copy_settings(&from);
        assert_eq!(settings.env, from.env);
        assert_eq!(settings.default_config_options.len(), 3);
        settings.learn_offers(options.clone(), Some(modes.clone()));
        assert_eq!(
            settings.default_config_options.keys().collect::<Vec<_>>(),
            ["fast"]
        );
        assert_eq!(settings.default_mode, None);
        assert!(!settings.copied_defaults);

        // Chosen later, they stay, whatever a later session offers.
        settings.default_config_options.insert(
            "model".into(),
            acp::SessionConfigOptionValue::value_id("haiku"),
        );
        settings.learn_offers(Vec::new(), None);
        assert!(settings.default_config_options.contains_key("model"));

        // Copied once it knows what it offers, they're checked at once.
        settings.learn_offers(options, Some(modes));
        settings.copy_settings(&from);
        assert_eq!(
            settings.default_config_options.keys().collect::<Vec<_>>(),
            ["fast"]
        );
        assert!(!settings.copied_defaults);
    }

    /// A default set in Settings comes before the last pick in a thread, which fills in the
    /// rest.
    #[test]
    fn settings_defaults_come_before_last_picks() {
        let settings = AgentSettings {
            default_config_options: BTreeMap::from([(
                "model".into(),
                acp::SessionConfigOptionValue::value_id("opus"),
            )]),
            last_mode: Some(acp::SessionModeId::new("plan")),
            last_config_options: BTreeMap::from([
                (
                    "model".into(),
                    acp::SessionConfigOptionValue::value_id("haiku"),
                ),
                (
                    "effort".into(),
                    acp::SessionConfigOptionValue::value_id("low"),
                ),
            ]),
            ..AgentSettings::default()
        };
        let defaults = settings.session_defaults();
        assert_eq!(defaults.mode, Some(acp::SessionModeId::new("plan")));
        assert_eq!(
            defaults.config_options,
            [
                (
                    acp::SessionConfigId::new("effort"),
                    acp::SessionConfigOptionValue::value_id("low"),
                ),
                (
                    acp::SessionConfigId::new("model"),
                    acp::SessionConfigOptionValue::value_id("opus"),
                ),
            ]
        );
    }

    #[test]
    fn logins_made_outside_agentz() {
        let mut settings = AgentSettings::default();
        // Logged in before agentZ ever logged it in.
        settings.account_reported(&account(Some("a@example.com")));
        assert_eq!(settings.login_method, None);

        settings.logged_in("Claude Subscription".into());
        // Claude Agent's CLI check leaves the email out, which doesn't make it another login.
        settings.account_reported(&account(None));
        settings.account_reported(&account(Some("a@example.com")));
        settings.account_reported(&account(None));
        assert_eq!(
            settings.login_method.as_deref(),
            Some("Claude Subscription")
        );

        // Logged in again as someone else, in a terminal.
        settings.account_reported(&account(Some("b@example.com")));
        assert_eq!(settings.login_method, None);

        settings.logged_in("Claude Subscription".into());
        settings.account_reported(&account(Some("b@example.com")));
        // An API key from the environment now pays instead.
        settings.account_reported(&AuthStatus {
            kind: "api_key".into(),
            detail: Some("ANTHROPIC_API_KEY".into()),
            ..Default::default()
        });
        assert_eq!(settings.login_method, None);

        settings.logged_in("Claude Subscription".into());
        settings.account_reported(&AuthStatus {
            kind: "none".into(),
            ..Default::default()
        });
        assert_eq!(settings.login_method, None);
    }
}
