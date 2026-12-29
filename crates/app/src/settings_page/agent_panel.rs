//! What an agent's page keeps while it's open: its tab, the login session of each of its
//! accounts, and what its tabs are in the middle of. Apart from the page's rendering so the tabs
//! share one definition of it.

use std::collections::{BTreeMap, HashMap, HashSet};

use agentz_protocol::accounts::{AccountChoice, AccountId, AgentAccounts, SharedAccountSection};
use agentz_protocol::agents::{AgentId, AgentSessions, AgentSettings};
use agentz_protocol::thread::ConnectionStatus;
use gpui::{App, Context, Entity, Subscription, Task};
use projects::ProjectId;
use text_input::TextInput;
use ui::prelude::*;

use super::account_dialog::{AccountDialogState, AddingAccount, DialogContent};
use super::agent_env::EnvRow;
use crate::agent_login::AgentLogin;
use crate::elicitation_card::ElicitationCard;
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;

/// The tabs of an agent's page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AgentTab {
    Account,
    Defaults,
    Models,
    Environment,
    Threads,
}

/// What the Threads tab knows of the agent's sessions.
pub(super) enum SessionList {
    Listing { _task: Task<()> },
    Listed(AgentSessions),
    Failed(SharedString),
}

/// Where an agent's account stands, for the badge beside its name and its account card.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AccountState {
    Connecting,
    Failed,
    LoggingIn,
    LoggedIn,
    LoggedOut,
}

impl AccountState {
    pub(super) fn of(connection: &AgentThread) -> Self {
        if let ConnectionStatus::Failed(_) = connection.status() {
            return Self::Failed;
        }
        if connection.is_authenticating() {
            return Self::LoggingIn;
        }
        match connection.logged_in() {
            Some(true) => Self::LoggedIn,
            Some(false) => Self::LoggedOut,
            None => Self::Connecting,
        }
    }
}

pub(super) struct AgentPanel {
    pub(super) agent_id: AgentId,
    pub(super) tab: AgentTab,
    /// The agent on its own login, which the server refuses to run, since agentZ keeps every
    /// login: it names the agent and its client for the tabs, and for an agent that can't have
    /// accounts, says why it doesn't run.
    pub(super) external: AccountSession,
    /// agentZ's accounts', opened as they're listed.
    pub(super) accounts: BTreeMap<AccountId, AccountSession>,
    /// The account whose name is being edited on its card.
    pub(super) renaming: Option<AccountRename>,
    /// Add Account's request, while it's on its way.
    pub(super) adding_account: Option<Task<()>>,
    /// Why the last change to the accounts failed.
    pub(super) account_error: Option<SharedString>,
    /// The account picked over the Defaults, Environment and Threads tabs.
    pub(super) picked_account: AccountChoice,
    /// Shared is picked over the Defaults and Environment tabs. The Threads tab, which has no
    /// Shared, shows `picked_account`.
    pub(super) picked_shared: bool,
    /// The Models tab's Filter models.
    pub(super) models_filter: Entity<TextInput>,
    /// Whose variables `env_rows` are.
    pub(super) env_view: AccountView,
    /// Whether `env_rows` were read while their account used Shared's, so they're read again
    /// once it sets its own.
    pub(super) env_follows: bool,
    pub(super) env_rows: Vec<EnvRow>,
    /// What the rows said when they were last saved or given their values: only another is
    /// something to save.
    pub(super) env_known: BTreeMap<String, String>,
    /// Whose sessions `sessions` are.
    pub(super) sessions_account: Option<AccountId>,
    /// Listed when the Threads tab first opens; `None` before.
    pub(super) sessions: Option<SessionList>,
    /// The project whose sessions the Threads tab shows, once the user picks one.
    pub(super) sessions_project: Option<ProjectId>,
    pub(super) sessions_shown: usize,
    /// Sessions whose import hasn't been answered yet.
    pub(super) importing: HashSet<String>,
    pub(super) import_error: Option<SharedString>,
    /// The tab each card shows over its limits, for an account with pools: its own first.
    pub(super) limit_tabs: HashMap<Option<AccountId>, usize>,
    /// Accounts whose Use Reset is on its way.
    pub(super) using_limit_reset: HashSet<Option<AccountId>>,
    /// The account dialog over the page, while it's open.
    pub(super) dialog: Option<AccountDialogState>,
    pub(super) _subscriptions: Vec<Subscription>,
}

/// What an agent's Defaults and Environment tabs show (design/settings-2, topic 3): what its
/// accounts share, or one account's (`None` while it has none).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccountView {
    Shared,
    Account(Option<AccountId>),
}

impl AccountView {
    /// Changes the settings the view shows.
    pub(super) fn update_settings(
        self,
        client: &mut ServerClient,
        agent_id: &AgentId,
        change: impl FnOnce(&mut AgentSettings),
        cx: &mut Context<ServerClient>,
    ) {
        match self {
            Self::Shared => client.update_shared_account_settings(agent_id, change, cx),
            Self::Account(account) => client.update_account_settings(agent_id, account, change, cx),
        }
    }
}

/// Whether the Account menu offers Shared: once the accounts share settings, while there's
/// more than one to pick.
pub(super) fn offers_shared(accounts: &AgentAccounts) -> bool {
    accounts.shared.is_some() && accounts.listed().len() > 1
}

/// Whether the view is an account whose variables are Shared's.
pub(super) fn env_follows(accounts: &AgentAccounts, view: AccountView) -> bool {
    match view {
        AccountView::Shared => false,
        AccountView::Account(account) => {
            !accounts.sets_own(account, SharedAccountSection::Environment)
        }
    }
}

impl AgentPanel {
    pub(super) fn client(&self, cx: &App) -> Entity<ServerClient> {
        self.external.connection.read(cx).client().clone()
    }

    /// The account the Defaults, Environment and Threads tabs show: the one picked while it's
    /// listed, else the account for new threads.
    pub(super) fn settings_account(&self, accounts: &AgentAccounts) -> Option<AccountId> {
        let listed = accounts.listed();
        match self.picked_account {
            AccountChoice::Account(id) if listed.contains(&Some(id)) => Some(id),
            _ => accounts.new_thread_account(),
        }
    }

    /// What the Defaults and Environment tabs show: Shared while it's picked and offered, else
    /// [`Self::settings_account`].
    pub(super) fn settings_view(&self, accounts: &AgentAccounts) -> AccountView {
        if self.picked_shared && offers_shared(accounts) {
            AccountView::Shared
        } else {
            AccountView::Account(self.settings_account(accounts))
        }
    }

    /// Add Account's dialog, while it's open.
    pub(super) fn adding(&self) -> Option<&AddingAccount> {
        match &self.dialog.as_ref()?.content {
            DialogContent::Adding(adding) => Some(adding),
            DialogContent::Account(_) => None,
        }
    }

    pub(super) fn adding_mut(&mut self) -> Option<&mut AddingAccount> {
        match &mut self.dialog.as_mut()?.content {
            DialogContent::Adding(adding) => Some(adding),
            DialogContent::Account(_) => None,
        }
    }

    /// The account's login session, `None` being the agent's own, which only says why agentZ
    /// doesn't run it.
    pub(super) fn session(&self, account: Option<AccountId>) -> Option<&AccountSession> {
        match account {
            None => Some(&self.external),
            Some(id) => self.accounts.get(&id),
        }
    }

    pub(super) fn session_mut(
        &mut self,
        account: Option<AccountId>,
    ) -> Option<&mut AccountSession> {
        match account {
            None => Some(&mut self.external),
            Some(id) => self.accounts.get_mut(&id),
        }
    }

    /// For the badge beside the agent's name: logged in while any account it lists is, else
    /// the furthest along of them, and logged out without any. An agent that can't have
    /// accounts (`has_accounts` false) doesn't run, which its own session says.
    pub(super) fn agent_state(&self, has_accounts: bool, cx: &App) -> AccountState {
        if !has_accounts {
            return AccountState::of(self.external.connection.read(cx));
        }
        let accounts = self
            .external
            .connection
            .read(cx)
            .client()
            .read(cx)
            .accounts(&self.agent_id);
        let states: Vec<AccountState> = accounts
            .listed()
            .into_iter()
            .filter_map(|account| self.session(account))
            .map(|session| AccountState::of(session.connection.read(cx)))
            .collect();
        [
            AccountState::LoggedIn,
            AccountState::LoggingIn,
            AccountState::Connecting,
            AccountState::Failed,
        ]
        .into_iter()
        .find(|state| states.contains(state))
        .unwrap_or(AccountState::LoggedOut)
    }
}

/// An account's connection to the agent, without a session, in the account's home: whether
/// it's logged in, and its login rows. Alive only while the agent's page is open.
pub(super) struct AccountSession {
    /// The machine's connection it was opened on, and ends with
    /// ([`ServerClient::connection_number`]).
    pub(super) connection_number: u64,
    pub(super) connection: Entity<AgentThread>,
    pub(super) login: Entity<AgentLogin>,
    pub(super) elicitation_cards: Vec<Entity<ElicitationCard>>,
    /// Whether the connection was logging in when last seen, to notice when it's done.
    pub(super) was_authenticating: bool,
    pub(super) _subscription: Subscription,
}

/// Rename, edited in place on the account's card.
pub(super) struct AccountRename {
    pub(super) account: Option<AccountId>,
    pub(super) input: Entity<TextInput>,
    /// Clicking elsewhere keeps the name, once the field has focus.
    pub(super) _blur: Option<Subscription>,
}
