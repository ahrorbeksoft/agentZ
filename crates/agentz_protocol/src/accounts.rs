//! An agent's accounts: the logins made in agentZ, each in its own home folder, with its own
//! sessions, history and settings. agentZ never runs an agent on its own login, the one its
//! CLI shares (the External account of before: the user's word of December 8, 2026), so a
//! thread with no account is one from then, kept to read.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use anyhow::{Context as _, Result};
pub use projects::AccountId;
use serde::{Deserialize, Serialize};

use crate::account_sync::{LoginSyncSupport, LongLivedLogin, SyncTarget, SyncedFrom};
use crate::agents::{AgentId, AgentSettings};

mod paused;
mod update;
pub use update::AccountsUpdate;

/// An agent's accounts, as `agents/accounts.json` keeps them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentAccounts {
    /// In the order they were added.
    pub accounts: Vec<Account>,
    /// Use for New Threads. `None` leaves it to the first one.
    pub default_account: Option<AccountId>,
    /// The last id given out, so none is given twice.
    pub last_id: u64,
    /// The last account added whose login turned out to be one already listed, which was
    /// removed again: Add Account's dialog says so.
    pub duplicate: Option<DuplicateLogin>,
    /// Whether its accounts were given colors ([`Self::give_colors`]), which happens once, so
    /// an account the user set to No Color keeps none.
    pub colors_given: bool,
    /// What the accounts share, once the agent has accounts of agentZ's
    /// ([`Self::start_sharing`]). Until then each account's settings are its own.
    pub shared: Option<SharedAccountSettings>,
}

/// The colors an account can have, as they're kept: t3code's project colors in Tailwind's 600
/// shade, in the order the Color menu lists them (`controls::ACCOUNT_COLORS` in the app).
pub const ACCOUNT_COLORS: [&str; 8] = [
    "#dc2626", "#ea580c", "#ca8a04", "#16a34a", "#0d9488", "#2563eb", "#9333ea", "#db2777",
];

/// The order accounts are given [`ACCOUNT_COLORS`] in: the first few far apart, red (which
/// reads as an error) last.
const GIVEN_COLORS: [&str; 8] = [
    "#2563eb", "#16a34a", "#ea580c", "#9333ea", "#0d9488", "#db2777", "#ca8a04", "#dc2626",
];

/// An added account whose first read found the email of an account already listed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DuplicateLogin {
    pub account: AccountId,
    pub email: String,
}

/// A login made in agentZ, in `accounts/<agent id>/<account id>/` in the data directory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    #[serde(flatten)]
    pub choices: AccountChoices,
    #[serde(default)]
    pub settings: AgentSettings,
    /// Whether its home was logged in when last checked.
    #[serde(default)]
    pub logged_in: Option<bool>,
    /// Whether it logs in with an API key agentZ keeps in its folder, which Log Out forgets.
    #[serde(default)]
    pub logs_in_with_key: bool,
    #[serde(default)]
    pub status: Option<StatusRead>,
    /// Why the last read of it failed, until a read works. Cleared while one is under way.
    #[serde(default)]
    pub read_error: Option<String>,
    /// The account "Copy settings from" last copied, which its card shows until it logs in.
    #[serde(default, deserialize_with = "settings_source_or_nothing")]
    pub settings_from: SettingsSource,
    /// Why its Network exit can't be used, since a tunnel through it last failed: the card
    /// says so until one works ([`crate::https_exit::unreachable_message`]).
    #[serde(default)]
    pub exit_error: Option<String>,
    /// The machines its login syncs to, on the machine it's logged in on
    /// ([`crate::account_sync`]).
    #[serde(default)]
    pub sync_targets: Vec<SyncTarget>,
    /// Bumped whenever the login its targets are sent changes: made, renewed, logged in again.
    #[serde(default)]
    pub credential_revision: u64,
    /// The SHA-256 of that login when the revision was last bumped, to tell a change.
    #[serde(default)]
    pub credential_sha256: Option<String>,
    /// Where its login comes from, on a machine it's synced to.
    #[serde(default)]
    pub synced_from: Option<SyncedFrom>,
    /// Claude's long-lived login for its targets, while one is made.
    #[serde(default)]
    pub long_lived_login: LongLivedLogin,
}

/// Whose settings a new account copies: its Environment, defaults, and the agent's own settings
/// files, never the login ([`crate::Request::CopyAccountSettings`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingsSource {
    #[default]
    Nothing,
    Account(AccountId),
}

/// An account's [`SettingsSource`], or Nothing for one it no longer has (the External account
/// of before), so the account still loads.
fn settings_source_or_nothing<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<SettingsSource, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// An account's last identity and quota read. A read that fails leaves it, so the account
/// keeps its last numbers, with when they were read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatusRead {
    pub status: AccountStatus,
    pub read_at: SystemTime,
}

/// Who the account is and how much of its limits is used, as its agent's reader found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountStatus {
    pub email: Option<String>,
    pub name: Option<String>,
    pub plan: Option<String>,
    /// Empty for a login with no usage to read (an API key, say).
    pub windows: Vec<LimitWindow>,
    /// The name of the pool `windows` belong to, when the account has others: Antigravity's
    /// "Gemini".
    pub pool: Option<String>,
    /// The account's other pools of limits, each for some of its models, as Antigravity shows
    /// each model group's.
    pub other_pools: Vec<LimitPool>,
    /// Resets the vendor granted the account, each clearing its limits at once: Codex's.
    /// `None` without any.
    pub limit_resets: Option<LimitResets>,
    /// What the account may spend past its plan's limits, where the agent shows it beside
    /// them: Claude's usage credits, Codex's credits.
    pub extra_usage: Option<ExtraUsage>,
}

/// An account's extra usage (decisions.md §10), as its agent words it. agentZ only shows it,
/// with the vendor's page to manage it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtraUsage {
    /// The agent's name for it: "Usage credits", "Credits".
    pub label: String,
    /// What's left of it, or that it's off: "$228.60 of $500.00 left this month", "Off".
    pub summary: String,
}

/// An account's limit resets (decisions.md §9), as Codex's `rateLimitResetCredits` counts them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LimitResets {
    pub available: u32,
    /// When the first of them expires.
    #[serde(default)]
    pub next_expires_at: Option<SystemTime>,
}

/// Limits that apply to some of an account's models.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LimitPool {
    pub label: String,
    pub windows: Vec<LimitWindow>,
}

/// One of an account's limits, such as the 5-hour or the weekly one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LimitWindow {
    /// As the agent names it.
    pub label: String,
    pub used_percent: f64,
    #[serde(default)]
    pub resets_at: Option<SystemTime>,
    /// How long the window runs, which with its reset says how much of it has gone.
    #[serde(default)]
    pub length: Option<Duration>,
}

impl LimitWindow {
    /// What's left, in whole percent: bars and labels show what remains, as Codex and t3code
    /// do.
    pub fn left_percent(&self) -> u8 {
        (100. - self.used_percent.clamp(0., 100.)).round() as u8
    }

    /// The share of the window still to come at `now`, 0 to 1: where even spending would
    /// leave what's left. `None` without its length or reset.
    pub fn time_left(&self, now: SystemTime) -> Option<f64> {
        let length = self.length.filter(|length| !length.is_zero())?;
        let remaining = self
            .resets_at?
            .duration_since(now)
            .unwrap_or(Duration::ZERO);
        Some((remaining.as_secs_f64() / length.as_secs_f64()).clamp(0., 1.))
    }
}

/// Whether a window lasts until its reset at the rate it's been used, as OpenUsage's `Pace`
/// and `meterState` judge it. `projected_used` is the percent it would have used by the reset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// On course to reset with at least 10% to spare.
    OnCourse { projected_used: f64 },
    /// On course to reset in its last 10%, with `spare` percent (at least 1) left.
    Close { spare: u8, projected_used: f64 },
    /// On course to run out before the reset: `runs_out_in` from now, or `None` when it lands
    /// at the limit right at the reset.
    RunsOut {
        runs_out_in: Option<Duration>,
        projected_used: f64,
    },
}

/// The window's pace at `now`, or `None` with nothing to go on: no length or reset, past the
/// reset, too early in the window (the first 1%, and at least a minute), nothing used yet, or
/// used up, which is red whatever the pace.
pub fn pace(window: &LimitWindow, now: SystemTime) -> Option<Pace> {
    if window.left_percent() == 0 {
        return None;
    }
    let length = window
        .length
        .filter(|length| !length.is_zero())?
        .as_secs_f64();
    let remaining = window
        .resets_at?
        .duration_since(now)
        .ok()
        .filter(|remaining| !remaining.is_zero())?
        .as_secs_f64();
    let elapsed = length - remaining;
    let used = window.used_percent.clamp(0., 100.);
    if used <= 0. || elapsed < (length * 0.01).max(60.) {
        return None;
    }
    let projected_used = used / elapsed * length;
    if projected_used <= 90. {
        return Some(Pace::OnCourse { projected_used });
    }
    // A whole-percent read of 1-4% early in a window projects a run-out while nearly all of it
    // is left; OpenUsage trusts no warning below 5% used.
    if used < 5. {
        return None;
    }
    if projected_used <= 100. {
        let spare = (100. - projected_used).round() as u8;
        return Some(if spare >= 1 {
            Pace::Close {
                spare,
                projected_used,
            }
        } else {
            Pace::RunsOut {
                runs_out_in: None,
                projected_used,
            }
        });
    }
    let runs_out_in = (100. - used) / (projected_used / length);
    Some(Pace::RunsOut {
        runs_out_in: (runs_out_in > 0. && runs_out_in < remaining)
            .then(|| Duration::from_secs_f64(runs_out_in)),
        projected_used,
    })
}

/// How much of an account's usage would go to waste unless it's spent soon, per hour: of each
/// limit window, what the pace projects to be left at its reset, as far as the account's other
/// windows let it be spent, over the hours until that reset; the most of any window. The
/// account with the most to spare is the one to spend first: 60% left resetting in an hour
/// before 80% left resetting in 6 days. `None` with no window to go on (no reset, or
/// past it, so the read is out of date).
pub fn spare_per_hour(windows: &[LimitWindow], now: SystemTime) -> Option<f64> {
    windows
        .iter()
        .enumerate()
        .filter_map(|(index, window)| {
            let hours = window.resets_at?.duration_since(now).ok()?.as_secs_f64() / 3600.;
            if hours <= 0. {
                return None;
            }
            let spare = match pace(window, now) {
                Some(Pace::OnCourse { projected_used } | Pace::Close { projected_used, .. }) => {
                    (100. - projected_used).max(0.)
                }
                Some(Pace::RunsOut { .. }) => 0.,
                // No rate to go on: what's left now would be left then.
                None => f64::from(window.left_percent()),
            };
            let others_left = windows
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, other)| f64::from(other.left_percent()))
                .fold(100., f64::min);
            // A quarter of an hour at least, so a reset moments away doesn't swamp the rest.
            Some(spare.min(others_left) / hours.max(0.25))
        })
        .reduce(f64::max)
}

/// The window that stops the account until it resets: of those used up, the last to reset. One
/// whose reset has passed is no longer spent, though the last read still says so.
pub fn used_up_window(windows: &[LimitWindow], now: SystemTime) -> Option<&LimitWindow> {
    windows
        .iter()
        .filter(|window| window.left_percent() == 0)
        .filter(|window| window.resets_at.is_none_or(|resets_at| resets_at > now))
        .max_by_key(|window| window.resets_at)
}

/// What an agent that can have accounts offers for them, in its listing
/// ([`crate::agents::AgentListing::accounts`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountSupport {
    /// Where its agentZ accounts have their folders, each named by its id, on the server's
    /// machine.
    pub folder: PathBuf,
    /// Whether agentZ can read its accounts' identity and limits.
    pub reads_usage: bool,
    /// The vendor's page for an account's usage or billing.
    pub usage_page: Option<String>,
    /// Whether "Copy settings from" copies the agent's own settings files too.
    pub copies_settings_files: bool,
    /// Whether agentZ's skills are linked into its accounts.
    pub loads_skills: bool,
    /// Which of its accounts can sync to other machines.
    pub login_sync: LoginSyncSupport,
    /// Whether its first sync makes a long-lived login on the source (Claude's
    /// `setup-token`).
    pub makes_long_lived_login: bool,
    /// How its model values read ([`crate::models::ModelGrammar`]): Devin's folds the
    /// `fusion-` pairings into leads and sidekicks.
    pub model_grammar: crate::models::ModelGrammar,
    /// Where the account's file for the user's own instructions goes in its home,
    /// relative to it, as Settings › Instructions shows it (topic 5 C).
    #[serde(default)]
    pub instructions_file: Option<String>,
}

/// One account of an agent, as the accounts menu on agentZ's skills and MCP servers keeps it
/// (design/accounts decisions.md §20).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AgentAccount {
    pub agent_id: AgentId,
    /// `None` is the External account of before, which nothing runs on any more.
    pub account: Option<AccountId>,
}

impl AccountSupport {
    /// The account's folder.
    pub fn home(&self, account: AccountId) -> PathBuf {
        self.folder.join(account.to_string())
    }
}

/// What the user chooses for an account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountChoices {
    /// Rename's short name, shown instead of the email.
    pub label: Option<String>,
    /// t3code's accent color, as `#rrggbb`: it shows behind the agent's icon on the account's
    /// threads.
    pub color: Option<String>,
    pub at_limit: AtLimit,
    /// Its Defaults tab's "Use shared settings" is off: it starts new threads with defaults of
    /// its own, not [`AgentAccounts::shared`]'s.
    pub own_defaults: bool,
    /// Its Environment tab's "Use shared settings" is off.
    pub own_env: bool,
    /// Its Network exit: the machine its vendor traffic leaves from, or `None` for Direct
    /// ([`crate::Request::SetNetworkExit`]).
    pub network_exit: Option<crate::https_exit::NetworkExit>,
    /// Its card's Enabled is off (design/upstream-features topic 10): it keeps its login and
    /// settings, but its usage isn't read and no new thread goes to it
    /// ([`AgentAccounts::offered`]).
    pub paused: bool,
}

/// What an agent's accounts share (`design/settings-2`, topic 3): the Environment and the
/// defaults for new threads that each account uses unless it sets its own, as machines share
/// Settings' Shared.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedAccountSettings {
    pub env: BTreeMap<String, String>,
    pub default_mode: Option<acp::SessionModeId>,
    pub default_config_options: BTreeMap<String, acp::SessionConfigOptionValue>,
    /// [`AgentSettings::last_mode`].
    pub last_mode: Option<acp::SessionModeId>,
    /// [`AgentSettings::last_config_options`].
    pub last_config_options: BTreeMap<String, acp::SessionConfigOptionValue>,
    /// [`AgentSettings::default_fusion`].
    pub default_fusion: Option<String>,
}

impl SharedAccountSettings {
    /// An account's Environment and defaults.
    pub fn of(settings: &AgentSettings) -> Self {
        Self {
            env: settings.env.clone(),
            default_mode: settings.default_mode.clone(),
            default_config_options: settings.default_config_options.clone(),
            last_mode: settings.last_mode.clone(),
            last_config_options: settings.last_config_options.clone(),
            default_fusion: settings.default_fusion.clone(),
        }
    }

    /// As an account's settings, so it changes as one's does.
    pub fn to_settings(&self) -> AgentSettings {
        AgentSettings {
            env: self.env.clone(),
            default_mode: self.default_mode.clone(),
            default_config_options: self.default_config_options.clone(),
            last_mode: self.last_mode.clone(),
            last_config_options: self.last_config_options.clone(),
            default_fusion: self.default_fusion.clone(),
            ..AgentSettings::default()
        }
    }

    fn has_defaults_of(&self, settings: &AgentSettings) -> bool {
        self.default_mode == settings.default_mode
            && self.default_config_options == settings.default_config_options
            && self.default_fusion == settings.default_fusion
    }
}

/// An agent page's tabs that an account can take from [`AgentAccounts::shared`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SharedAccountSection {
    Defaults,
    Environment,
}

/// What a thread does when its account reaches a limit: "When a limit is reached" on the
/// account's card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AtLimit {
    /// The thread waits for the user.
    #[default]
    Stop,
    /// agentZ sends "Continue." when the limit resets ([`projects::Thread::continues_at`]).
    ContinueAtReset,
}

/// The account a new thread runs on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountChoice {
    /// The agent's account for new threads ([`AgentAccounts::new_thread_account`]).
    #[default]
    Default,
    Account(AccountId),
}

impl AccountChoice {
    /// That very account, or the default one for a thread with none.
    pub fn of(account: Option<AccountId>) -> Self {
        match account {
            None => Self::Default,
            Some(id) => Self::Account(id),
        }
    }
}

/// [`crate::Request::UpdateAccount`]: a change to one account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AccountChange {
    /// `None` shows the email again.
    Rename(Option<String>),
    SetColor(Option<String>),
    SetAtLimit(AtLimit),
    /// Use for New Threads.
    MakeDefault,
    /// Its card's Enabled, off ([`AccountChoices::paused`]).
    SetPaused(bool),
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

impl AgentAccounts {
    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.iter().find(|account| account.id == id)
    }

    pub fn account_mut(&mut self, id: AccountId) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|account| account.id == id)
    }

    /// The accounts in the order they were added.
    pub fn listed(&self) -> Vec<Option<AccountId>> {
        self.accounts
            .iter()
            .map(|account| Some(account.id))
            .collect()
    }

    /// What the user chose for `account`.
    pub fn choices(&self, account: Option<AccountId>) -> Option<&AccountChoices> {
        self.account(account?).map(|account| &account.choices)
    }

    fn choices_mut(&mut self, account: Option<AccountId>) -> Option<&mut AccountChoices> {
        self.account_mut(account?)
            .map(|account| &mut account.choices)
    }

    /// Whether the account sets its own of `section`, which every account does until the
    /// accounts share anything.
    pub fn sets_own(&self, account: Option<AccountId>, section: SharedAccountSection) -> bool {
        if self.shared.is_none() {
            return true;
        }
        self.choices(account).is_none_or(|choices| match section {
            SharedAccountSection::Defaults => choices.own_defaults,
            SharedAccountSection::Environment => choices.own_env,
        })
    }

    /// Notes the account's "Use shared settings" for `section`.
    pub fn set_own(
        &mut self,
        account: Option<AccountId>,
        section: SharedAccountSection,
        own: bool,
    ) -> Result<()> {
        let choices = self
            .choices_mut(account)
            .context("there's no such account")?;
        match section {
            SharedAccountSection::Defaults => choices.own_defaults = own,
            SharedAccountSection::Environment => choices.own_env = own,
        }
        Ok(())
    }

    /// What the account runs with: its own settings (`own`), with Shared's Environment and
    /// defaults where it uses them.
    pub fn with_shared(&self, account: Option<AccountId>, mut own: AgentSettings) -> AgentSettings {
        let Some(shared) = &self.shared else {
            return own;
        };
        if !self.sets_own(account, SharedAccountSection::Environment) {
            own.env = shared.env.clone();
        }
        if !self.sets_own(account, SharedAccountSection::Defaults) {
            own.default_mode = shared.default_mode.clone();
            own.default_config_options = shared.default_config_options.clone();
            own.last_mode = shared.last_mode.clone();
            own.last_config_options = shared.last_config_options.clone();
            own.default_fusion = shared.default_fusion.clone();
        }
        own
    }

    /// Starts Shared from the Environment and defaults of the account for new threads, leaving
    /// out the agent's `login_variables`, which would log every account in as one. Each
    /// account whose own match then uses Shared's, and the others keep theirs. Returns whether
    /// it started.
    pub fn start_sharing(&mut self, login_variables: &[String]) -> bool {
        if self.shared.is_some() {
            return false;
        }
        let own = |accounts: &Self, account: Option<AccountId>| {
            account
                .and_then(|id| accounts.account(id))
                .map(|account| account.settings.clone())
                .unwrap_or_default()
        };
        let mut shared = SharedAccountSettings::of(&own(self, self.new_thread_account()));
        shared
            .env
            .retain(|variable, _| !login_variables.contains(variable));
        for account in self.listed() {
            let settings = own(self, account);
            if let Some(choices) = self.choices_mut(account) {
                choices.own_env = settings.env != shared.env;
                choices.own_defaults = !shared.has_defaults_of(&settings);
            }
        }
        self.shared = Some(shared);
        true
    }

    /// The color behind the agent's icon on the account's threads: the account's own, while
    /// the agent lists more than one account. With one, there's nothing to tell apart.
    pub fn thread_color(&self, account: Option<AccountId>) -> Option<&str> {
        if self.accounts.len() < 2 {
            return None;
        }
        self.choices(account)?.color.as_deref()
    }

    /// Rename's name for the account, else the email or name its last read found, or for one
    /// agentZ reads nothing of, the email the agent said it logged in to.
    pub fn name(&self, account: Option<AccountId>) -> Option<String> {
        let label = self.choices(account)?.label.clone();
        label
            .or_else(|| {
                let status = &self.status(account)?.status;
                status.email.clone().or_else(|| status.name.clone())
            })
            .or_else(|| {
                let identity = &self.account(account?)?.synced_from.as_ref()?.identity;
                identity.email.clone().or_else(|| identity.name.clone())
            })
            .or_else(|| {
                let identity = self.account(account?)?.settings.login_identity.as_ref()?;
                // An API key's says where the key came from, which is no name.
                (identity.kind == "account").then(|| identity.key.clone())?
            })
    }

    /// Use for New Threads' account, else the first one. A paused one hands them to the next
    /// account in the list that isn't paused. `None` without any, or with every one paused.
    pub fn new_thread_account(&self) -> Option<AccountId> {
        let start = self
            .default_account
            .and_then(|id| self.accounts.iter().position(|account| account.id == id))
            .unwrap_or(0);
        let count = self.accounts.len();
        (0..count)
            .map(|offset| &self.accounts[(start + offset) % count])
            .find(|account| !account.choices.paused)
            .map(|account| account.id)
    }

    /// What a new account copies its settings from at first: the account for new threads.
    pub fn default_settings_source(&self) -> SettingsSource {
        match self.new_thread_account() {
            Some(id) => SettingsSource::Account(id),
            None => SettingsSource::Nothing,
        }
    }

    /// The account a new thread runs on. `None` without any, since agentZ runs agents only on
    /// its own accounts.
    pub fn choose(&self, choice: AccountChoice) -> Result<Option<AccountId>> {
        match choice {
            AccountChoice::Default => Ok(self.new_thread_account()),
            AccountChoice::Account(id) => {
                let account = self.account(id).context("the account was removed")?;
                anyhow::ensure!(
                    !account.choices.paused,
                    "the account is paused; turn it on in its card first"
                );
                Ok(Some(id))
            }
        }
    }

    /// A new account, logged out until it logs in, in a color its agent's other accounts don't
    /// have yet.
    pub fn add(&mut self) -> AccountId {
        self.give_colors();
        self.last_id += 1;
        let id = AccountId(self.last_id);
        let color = self.unused_color(self.last_id);
        self.accounts.push(Account {
            id,
            choices: AccountChoices {
                color: Some(color.to_string()),
                ..AccountChoices::default()
            },
            settings: AgentSettings::default(),
            logged_in: None,
            logs_in_with_key: false,
            status: None,
            read_error: None,
            settings_from: SettingsSource::Nothing,
            exit_error: None,
            sync_targets: Vec::new(),
            credential_revision: 0,
            credential_sha256: None,
            synced_from: None,
            long_lived_login: LongLivedLogin::Idle,
        });
        id
    }

    /// Gives every account without a color one, unless they were given colors before, so the
    /// user's accounts differ without picking colors. Returns whether it changed anything.
    pub fn give_colors(&mut self) -> bool {
        if self.colors_given {
            return false;
        }
        self.colors_given = true;
        for index in 0..self.accounts.len() {
            if self.accounts[index].choices.color.is_none() {
                let color = self.unused_color(self.accounts[index].id.0);
                self.accounts[index].choices.color = Some(color.to_string());
            }
        }
        true
    }

    /// The first color, in the order they're given, that none of the agent's accounts has, or
    /// once each is taken, one of the least used, picked by `seed` (an account's id) so that
    /// accounts added one after another vary.
    fn unused_color(&self, seed: u64) -> &'static str {
        let uses = |color: &str| {
            self.accounts
                .iter()
                .map(|account| &account.choices)
                .filter(|choices| {
                    choices
                        .color
                        .as_deref()
                        .is_some_and(|kept| kept.eq_ignore_ascii_case(color))
                })
                .count()
        };
        let fewest = GIVEN_COLORS
            .iter()
            .map(|color| uses(color))
            .min()
            .unwrap_or(0);
        let least_used: Vec<&'static str> = GIVEN_COLORS
            .into_iter()
            .filter(|color| uses(color) == fewest)
            .collect();
        let index = if fewest == 0 {
            0
        } else {
            (seed % least_used.len() as u64) as usize
        };
        least_used.get(index).copied().unwrap_or(GIVEN_COLORS[0])
    }

    /// Whether the account logs in with a key agentZ keeps.
    pub fn logs_in_with_key(&self, account: Option<AccountId>) -> bool {
        account
            .and_then(|id| self.account(id))
            .is_some_and(|account| account.logs_in_with_key)
    }

    /// The account's last read.
    pub fn status(&self, account: Option<AccountId>) -> Option<&StatusRead> {
        self.account(account?)
            .and_then(|account| account.status.as_ref())
    }

    /// Keeps a read of `account`. A removed account is left removed.
    pub fn set_status(&mut self, account: Option<AccountId>, read: StatusRead) {
        if let Some(account) = account.and_then(|id| self.account_mut(id)) {
            account.status = Some(read);
        }
    }

    /// Keeps why a read of `account` failed, or `None` once one is under way or worked. A
    /// removed account is left removed.
    pub fn set_read_error(&mut self, account: Option<AccountId>, error: Option<String>) {
        if let Some(account) = account.and_then(|id| self.account_mut(id)) {
            account.read_error = error;
        }
    }

    /// The listed account other than `except` whose last read found the same login as
    /// `status`: the same email, which vendors don't tell
    /// apart by case, and the same plan when both name one, since one email can have a
    /// personal plan and a team's.
    pub fn listed_with_login(
        &self,
        status: &AccountStatus,
        except: Option<AccountId>,
    ) -> Option<Option<AccountId>> {
        let email = status.email.as_deref()?;
        self.listed().into_iter().find(|&account| {
            account != except
                && self.status(account).is_some_and(|read| {
                    read.status
                        .email
                        .as_deref()
                        .is_some_and(|found| found.eq_ignore_ascii_case(email))
                        && match (&read.status.plan, &status.plan) {
                            (Some(found), Some(plan)) => found == plan,
                            _ => true,
                        }
                })
        })
    }

    /// What the last login check found for `account`.
    pub fn logged_in(&self, account: Option<AccountId>) -> Option<bool> {
        self.account(account?).and_then(|account| account.logged_in)
    }

    /// What a login check found for `account`. A removed account is left removed.
    pub fn set_logged_in(&mut self, account: Option<AccountId>, logged_in: bool) {
        if let Some(account) = account.and_then(|id| self.account_mut(id)) {
            account.logged_in = Some(logged_in);
        }
    }

    pub fn remove(&mut self, id: AccountId) -> Result<()> {
        let index = self
            .accounts
            .iter()
            .position(|account| account.id == id)
            .context("there's no such account")?;
        self.accounts.remove(index);
        if self.default_account == Some(id) {
            self.default_account = None;
        }
        Ok(())
    }

    /// Changes `account`.
    pub fn change(&mut self, account: Option<AccountId>, change: AccountChange) -> Result<()> {
        let choices = self
            .choices_mut(account)
            .context("there's no such account")?;
        if let AccountChange::MakeDefault = change {
            anyhow::ensure!(
                !choices.paused,
                "the account is paused; turn it on in its card first"
            );
            self.default_account = account;
            return Ok(());
        }
        match change {
            AccountChange::Rename(label) => {
                choices.label = label
                    .map(|label| label.trim().to_string())
                    .filter(|label| !label.is_empty());
            }
            AccountChange::SetColor(color) => choices.color = color,
            AccountChange::SetAtLimit(at_limit) => choices.at_limit = at_limit,
            AccountChange::SetPaused(paused) => choices.paused = paused,
            AccountChange::MakeDefault => {}
            AccountChange::Unknown(change) => {
                anyhow::bail!("unsupported account change: {change}")
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The account whose usage would go to waste soonest comes first: 60% left resetting in an
    /// hour before 80% left resetting in 6 days, and one that runs out before its reset has
    /// nothing to spare.
    #[test]
    fn what_resets_soonest_with_most_left_is_spared_first() {
        let now = SystemTime::now();
        let window = |used_percent: f64, resets_in_hours: u64, length_hours: u64| LimitWindow {
            label: String::new(),
            used_percent,
            resets_at: Some(now + Duration::from_secs(resets_in_hours * 3600)),
            length: Some(Duration::from_secs(length_hours * 3600)),
        };
        let soon = spare_per_hour(&[window(40., 1, 5)], now).expect("a rate");
        let later = spare_per_hour(&[window(5., 144, 168)], now).expect("a rate");
        assert!(soon > later, "{soon} vs {later}");
        let runs_out = spare_per_hour(&[window(20., 144, 168)], now);
        assert_eq!(runs_out, Some(0.));
        // The weekly window has 10% left, so the 5-hour one can't spend more.
        let held_back = spare_per_hour(&[window(40., 1, 5), window(90., 100, 168)], now);
        assert!(held_back.is_some_and(|rate| rate <= 10.), "{held_back:?}");
        assert_eq!(spare_per_hour(&[], now), None);
    }

    #[test]
    fn sharing_starts_from_the_account_for_new_threads() {
        let env = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(variable, value)| (variable.to_string(), value.to_string()))
                .collect()
        };
        let mut accounts = AgentAccounts::default();
        let work = accounts.add();
        let home = accounts.add();
        let plain = accounts.add();
        if let Some(account) = accounts.account_mut(work) {
            account.settings.env = env(&[("PROXY", "1"), ("KEY", "work")]);
        }
        if let Some(account) = accounts.account_mut(plain) {
            account.settings.env = env(&[("PROXY", "1")]);
        }
        if let Some(account) = accounts.account_mut(home) {
            account.settings.env = env(&[("PROXY", "2")]);
            account.settings.default_mode = Some(acp::SessionModeId::new("plan"));
        }
        // Until it starts, each account's are its own.
        assert!(accounts.sets_own(Some(work), SharedAccountSection::Environment));

        assert!(accounts.start_sharing(&["KEY".to_string()]));
        assert!(!accounts.start_sharing(&[]));
        let shared = accounts.shared.clone().expect("sharing started");
        assert_eq!(shared.env, env(&[("PROXY", "1")]));
        // The account keeps its key as its own.
        assert!(accounts.sets_own(Some(work), SharedAccountSection::Environment));
        assert!(!accounts.sets_own(Some(work), SharedAccountSection::Defaults));
        assert!(!accounts.sets_own(Some(plain), SharedAccountSection::Environment));
        assert!(accounts.sets_own(Some(home), SharedAccountSection::Environment));
        assert!(accounts.sets_own(Some(home), SharedAccountSection::Defaults));

        accounts.shared = Some(SharedAccountSettings {
            env: env(&[("PROXY", "3")]),
            ..shared
        });
        let own = |accounts: &AgentAccounts, id| {
            accounts
                .account(id)
                .map(|account| account.settings.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            accounts.with_shared(Some(plain), own(&accounts, plain)).env,
            env(&[("PROXY", "3")])
        );
        assert_eq!(
            accounts.with_shared(Some(home), own(&accounts, home)).env,
            env(&[("PROXY", "2")])
        );
        accounts
            .set_own(Some(home), SharedAccountSection::Environment, false)
            .expect("home is listed");
        assert_eq!(
            accounts.with_shared(Some(home), own(&accounts, home)).env,
            env(&[("PROXY", "3")])
        );
        assert!(
            accounts
                .set_own(Some(AccountId(9)), SharedAccountSection::Defaults, true)
                .is_err()
        );
    }

    #[test]
    fn new_threads_take_the_default_then_the_first() {
        let mut accounts = AgentAccounts::default();
        assert_eq!(accounts.new_thread_account(), None);
        assert_eq!(
            accounts.choose(AccountChoice::Default).expect("choose"),
            None
        );

        let first = accounts.add();
        let second = accounts.add();
        assert_eq!((first, second), (AccountId(1), AccountId(2)));
        assert_eq!(accounts.new_thread_account(), Some(first));

        accounts.set_logged_in(None, true);
        accounts.set_logged_in(Some(first), true);
        accounts.set_logged_in(Some(AccountId(9)), true);
        assert_eq!(accounts.logged_in(Some(first)), Some(true));
        assert_eq!(accounts.logged_in(Some(second)), None);
        assert_eq!(accounts.logged_in(None), None);

        accounts
            .change(Some(second), AccountChange::MakeDefault)
            .expect("change");
        assert_eq!(accounts.new_thread_account(), Some(second));
        assert!(accounts.change(None, AccountChange::MakeDefault).is_err());

        accounts.remove(second).expect("remove");
        assert_eq!(accounts.default_account, None);
        assert_eq!(accounts.new_thread_account(), Some(first));
        assert!(accounts.choose(AccountChoice::Account(second)).is_err());

        // Ids aren't given twice.
        assert_eq!(accounts.add(), AccountId(3));
    }

    #[test]
    fn a_login_is_the_same_email_on_the_same_plan() {
        let status = |email: &str, plan: Option<&str>| AccountStatus {
            email: Some(email.into()),
            plan: plan.map(Into::into),
            ..AccountStatus::default()
        };
        let read = |status| StatusRead {
            status,
            read_at: SystemTime::UNIX_EPOCH,
        };
        let mut accounts = AgentAccounts::default();
        let personal = accounts.add();
        accounts.set_status(Some(personal), read(status("alex@hey.com", Some("Pro"))));
        let work = accounts.add();
        accounts.set_status(Some(work), read(status("work@acme.dev", None)));
        let new = accounts.add();

        let found = |status: AccountStatus| accounts.listed_with_login(&status, Some(new));
        assert_eq!(
            found(status("Alex@Hey.com", Some("Pro"))),
            Some(Some(personal))
        );
        assert_eq!(found(status("alex@hey.com", None)), Some(Some(personal)));
        // One email can be on a personal plan and on a team's.
        assert_eq!(found(status("alex@hey.com", Some("Team"))), None);
        assert_eq!(
            found(status("work@acme.dev", Some("Team"))),
            Some(Some(work))
        );
        assert_eq!(found(status("sam@hey.com", Some("Pro"))), None);
        assert_eq!(found(AccountStatus::default()), None);
    }

    #[test]
    fn new_accounts_copy_the_default_one() {
        let mut accounts = AgentAccounts::default();
        assert_eq!(accounts.default_settings_source(), SettingsSource::Nothing);
        let first = accounts.add();
        assert_eq!(
            accounts.default_settings_source(),
            SettingsSource::Account(first)
        );
        let second = accounts.add();
        accounts
            .change(Some(second), AccountChange::MakeDefault)
            .expect("change");
        assert_eq!(
            accounts.default_settings_source(),
            SettingsSource::Account(second)
        );
    }

    #[test]
    fn changes_accounts() {
        let mut accounts = AgentAccounts::default();
        let id = accounts.add();
        let work = accounts.add();
        accounts
            .change(Some(work), AccountChange::Rename(Some("  Work ".into())))
            .expect("rename");
        accounts
            .change(
                Some(work),
                AccountChange::SetAtLimit(AtLimit::ContinueAtReset),
            )
            .expect("at limit");
        assert!(
            accounts
                .change(None, AccountChange::Rename(Some("Old".into())))
                .is_err()
        );
        accounts
            .change(Some(id), AccountChange::SetColor(Some("#3b82f6".into())))
            .expect("color");
        accounts
            .change(Some(id), AccountChange::Rename(Some(" ".into())))
            .expect("rename");
        let work = accounts.account(work).expect("work");
        assert_eq!(work.choices.label.as_deref(), Some("Work"));
        assert_eq!(work.choices.at_limit, AtLimit::ContinueAtReset);
        let account = accounts.account(id).expect("account");
        assert_eq!(account.choices.color.as_deref(), Some("#3b82f6"));
        assert_eq!(account.choices.label, None);
        assert!(
            accounts
                .change(Some(AccountId(9)), AccountChange::MakeDefault)
                .is_err()
        );
    }

    #[test]
    fn names_accounts_and_lists_them_as_added() {
        let mut accounts = AgentAccounts::default();
        let id = accounts.add();
        assert_eq!(accounts.listed(), [Some(id)]);
        assert_eq!(accounts.name(Some(id)), None);
        let read = |email: &str| StatusRead {
            status: AccountStatus {
                email: Some(email.to_string()),
                ..AccountStatus::default()
            },
            read_at: SystemTime::UNIX_EPOCH,
        };
        // What the agent said as it logged in names an account nothing was read of yet.
        let logged_in_as = |kind: &str, key: &str| projects::LoginIdentity {
            kind: kind.into(),
            key: Some(key.into()),
        };
        let mut identify = |identity| {
            let account = accounts.account_mut(id).expect("the account");
            account.settings.login_identity = Some(identity);
            accounts.name(Some(id))
        };
        assert_eq!(identify(logged_in_as("api_key", "$AGENT_API_KEY")), None);
        assert_eq!(
            identify(logged_in_as("account", "new@example.com")).as_deref(),
            Some("new@example.com")
        );
        accounts.set_status(Some(id), read("work@example.com"));
        assert_eq!(accounts.name(Some(id)).as_deref(), Some("work@example.com"));
        accounts
            .change(Some(id), AccountChange::Rename(Some("Work".into())))
            .expect("rename");
        assert_eq!(accounts.name(Some(id)).as_deref(), Some("Work"));
        assert_eq!(accounts.name(Some(AccountId(9))), None);
        assert_eq!(accounts.name(None), None);
    }

    #[test]
    fn colors_threads_only_while_there_are_accounts_to_tell_apart() {
        let mut accounts = AgentAccounts::default();
        let first = accounts.add();
        assert_eq!(accounts.thread_color(Some(first)), None);

        let second = accounts.add();
        assert_eq!(accounts.thread_color(None), None);
        assert_eq!(accounts.thread_color(Some(first)), Some("#2563eb"));
        // Without a color of its own, its icon stays as it was.
        accounts
            .change(Some(first), AccountChange::SetColor(None))
            .expect("no color");
        assert_eq!(accounts.thread_color(Some(first)), None);
        assert_eq!(accounts.thread_color(Some(AccountId(9))), None);

        accounts
            .change(
                Some(second),
                AccountChange::SetColor(Some("#9333ea".into())),
            )
            .expect("color");
        assert_eq!(accounts.thread_color(Some(second)), Some("#9333ea"));
    }

    #[test]
    fn gives_each_account_a_color_the_others_dont_have() {
        let color = |accounts: &AgentAccounts, account| {
            accounts
                .choices(account)
                .and_then(|choices| choices.color.clone())
        };
        let mut accounts = AgentAccounts::default();
        let first = accounts.add();
        let second = accounts.add();
        assert_eq!(color(&accounts, Some(first)).as_deref(), Some("#2563eb"));
        assert_eq!(color(&accounts, Some(second)).as_deref(), Some("#16a34a"));
        // A color the user picked is skipped, and No Color stays.
        accounts
            .change(Some(first), AccountChange::SetColor(None))
            .expect("no color");
        accounts
            .change(
                Some(second),
                AccountChange::SetColor(Some("#EA580C".into())),
            )
            .expect("color");
        let third = accounts.add();
        assert_eq!(color(&accounts, Some(third)).as_deref(), Some("#2563eb"));
        assert!(!accounts.give_colors());
        assert_eq!(color(&accounts, Some(first)), None);

        // With every color taken, one of the least used.
        for _ in 0..7 {
            accounts.add();
        }
        let mut uses = std::collections::BTreeMap::new();
        for account in accounts.listed() {
            if let Some(color) = color(&accounts, account) {
                *uses.entry(color.to_lowercase()).or_insert(0) += 1;
            }
        }
        assert_eq!(uses.len(), ACCOUNT_COLORS.len());
        assert!(uses.values().all(|&count| (1..=2).contains(&count)));

        // Accounts kept from before colors were given get them as they're loaded.
        let mut old: AgentAccounts =
            serde_json::from_str(r##"{"accounts": [{"id": 1}, {"id": 2, "color": "#2563eb"}]}"##)
                .expect("deserialize");
        assert!(old.give_colors());
        assert_eq!(color(&old, Some(AccountId(1))).as_deref(), Some("#16a34a"));
        assert_eq!(color(&old, Some(AccountId(2))).as_deref(), Some("#2563eb"));
        assert!(!old.give_colors());
    }

    /// A file from when agents ran on their own login too still loads its accounts.
    #[test]
    fn accounts_load_without_the_external_account() {
        let old: AgentAccounts = serde_json::from_str(
            r##"{"accounts": [{"id": 1, "settings_from": "External"},
                {"id": 2, "settings_from": {"Account": 1}}],
                "external": {"label": "Mine"}, "external_logged_in": true, "last_id": 2}"##,
        )
        .expect("deserialize");
        assert_eq!(old.listed(), [Some(AccountId(1)), Some(AccountId(2))]);
        let settings_from = |id| old.account(id).map(|account| account.settings_from);
        assert_eq!(settings_from(AccountId(1)), Some(SettingsSource::Nothing));
        assert_eq!(
            settings_from(AccountId(2)),
            Some(SettingsSource::Account(AccountId(1)))
        );
    }

    #[test]
    fn a_window_says_whats_left_of_it_and_of_its_time() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let window = LimitWindow {
            label: "5-hour".into(),
            used_percent: 37.6,
            resets_at: Some(now + Duration::from_secs(2 * 3600)),
            length: Some(Duration::from_secs(5 * 3600)),
        };
        assert_eq!(window.left_percent(), 62);
        assert_eq!(window.time_left(now), Some(0.4));
        // Past its reset, none of it is left.
        assert_eq!(
            window.time_left(now + Duration::from_secs(3 * 3600)),
            Some(0.)
        );
        let without_length = LimitWindow {
            length: None,
            ..window.clone()
        };
        assert_eq!(without_length.time_left(now), None);
        let overspent = LimitWindow {
            used_percent: 112.,
            ..window
        };
        assert_eq!(overspent.left_percent(), 0);
    }

    #[test]
    fn an_account_waits_for_the_last_of_its_used_up_windows() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let window = |label: &str, used_percent: f64, resets_in: Option<i64>| LimitWindow {
            label: label.into(),
            used_percent,
            resets_at: resets_in.map(|minutes| {
                if minutes < 0 {
                    now - Duration::from_secs(minutes.unsigned_abs() * 60)
                } else {
                    now + Duration::from_secs(minutes.unsigned_abs() * 60)
                }
            }),
            length: None,
        };
        let label = |windows: &[LimitWindow]| {
            used_up_window(windows, now).map(|window| window.label.clone())
        };
        assert_eq!(label(&[window("5-hour", 62., Some(30))]), None);
        assert_eq!(
            label(&[
                window("5-hour", 100., Some(30)),
                window("Weekly", 99.8, Some(3000)),
                window("Monthly", 40., Some(9000)),
            ]),
            Some("Weekly".into())
        );
        // Past its reset, the last read is out of date.
        assert_eq!(label(&[window("5-hour", 100., Some(-5))]), None);
        assert_eq!(
            label(&[window("5-hour", 100., None)]),
            Some("5-hour".into())
        );
    }

    #[test]
    fn keeps_choices_beside_the_id() {
        let mut accounts = AgentAccounts::default();
        let id = accounts.add();
        accounts
            .change(Some(id), AccountChange::Rename(Some("Side".into())))
            .expect("rename");
        let json = serde_json::to_value(&accounts).expect("serialize");
        assert_eq!(json["accounts"][0]["id"], 1);
        assert_eq!(json["accounts"][0]["label"], "Side");
        let read: AgentAccounts = serde_json::from_value(json).expect("deserialize");
        assert_eq!(read, accounts);
        let old: AgentAccounts = serde_json::from_str("{}").expect("deserialize");
        assert_eq!(old, AgentAccounts::default());
    }
}
