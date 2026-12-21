//! Paused accounts (design/upstream-features topic 10, from OpenUsage's Enabled switch): an
//! account whose card's Enabled is off keeps its login, name, color and settings, but its
//! usage isn't read and nothing new picks it: not New Threads, the agent pickers, a switch at
//! a limit or orchestrator_capabilities. Threads already on it keep it.

use super::{AccountId, AgentAccounts};

impl AgentAccounts {
    /// Whether the account's Enabled is off. `None` (the External account of before) and a
    /// removed account aren't.
    pub fn is_paused(&self, account: Option<AccountId>) -> bool {
        self.choices(account).is_some_and(|choices| choices.paused)
    }

    /// The accounts something new may pick, in the order they were added: the listed ones
    /// that aren't paused.
    pub fn offered(&self) -> Vec<Option<AccountId>> {
        self.accounts
            .iter()
            .filter(|account| !account.choices.paused)
            .map(|account| Some(account.id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AccountChange, AccountChoice};
    use super::*;

    fn pause(accounts: &mut AgentAccounts, id: AccountId, paused: bool) {
        accounts
            .change(Some(id), AccountChange::SetPaused(paused))
            .expect("pause");
    }

    #[test]
    fn a_paused_default_hands_new_threads_to_the_next_account() {
        let mut accounts = AgentAccounts::default();
        let first = accounts.add();
        let second = accounts.add();
        let third = accounts.add();
        accounts
            .change(Some(second), AccountChange::MakeDefault)
            .expect("make default");

        pause(&mut accounts, second, true);
        assert!(accounts.is_paused(Some(second)));
        assert_eq!(accounts.new_thread_account(), Some(third));
        assert_eq!(accounts.offered(), vec![Some(first), Some(third)]);
        // It stays the default, to take New Threads again once it's on.
        assert_eq!(accounts.default_account, Some(second));

        // Past the last, the next is the first.
        pause(&mut accounts, third, true);
        assert_eq!(accounts.new_thread_account(), Some(first));

        pause(&mut accounts, first, true);
        assert_eq!(accounts.new_thread_account(), None);
        assert_eq!(
            accounts.choose(AccountChoice::Default).expect("choose"),
            None
        );

        pause(&mut accounts, second, false);
        assert_eq!(accounts.new_thread_account(), Some(second));
    }

    #[test]
    fn nothing_new_picks_a_paused_account() {
        let mut accounts = AgentAccounts::default();
        let first = accounts.add();
        let second = accounts.add();
        pause(&mut accounts, second, true);

        assert!(accounts.choose(AccountChoice::Account(second)).is_err());
        assert_eq!(
            accounts
                .choose(AccountChoice::Account(first))
                .expect("choose"),
            Some(first)
        );
        assert!(
            accounts
                .change(Some(second), AccountChange::MakeDefault)
                .is_err()
        );
        // Its other choices still change.
        accounts
            .change(Some(second), AccountChange::Rename(Some("Side".into())))
            .expect("rename");
        assert_eq!(accounts.name(Some(second)).as_deref(), Some("Side"));
        assert!(!accounts.is_paused(None));
    }

    #[test]
    fn an_account_loads_on() {
        let accounts: AgentAccounts =
            serde_json::from_str(r#"{"accounts": [{"id": 1}], "last_id": 1}"#).expect("parse");
        assert!(!accounts.is_paused(Some(AccountId(1))));
        let mut paused = accounts;
        pause(&mut paused, AccountId(1), true);
        let saved = serde_json::to_string(&paused).expect("save");
        let loaded: AgentAccounts = serde_json::from_str(&saved).expect("load");
        assert!(loaded.is_paused(Some(AccountId(1))));
    }
}
