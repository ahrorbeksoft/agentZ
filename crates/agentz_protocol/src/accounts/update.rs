//! What a server sends its clients as accounts change, after all of them once: only the
//! accounts that changed. Each account carries the models it offers (tens of kilobytes for
//! some agents), and every usage read changes one, so sending them all for each read sent a
//! machine's accounts whole every few minutes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{AccountId, AgentAccounts};
use crate::agents::AgentId;

/// The accounts that changed, with every account's id in order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountsUpdate {
    /// Each agent whose accounts changed, with only the accounts that changed or are new.
    pub changed: BTreeMap<AgentId, AgentAccounts>,
    /// Every agent's accounts by id, in order: agents and accounts not listed are gone.
    pub ids: BTreeMap<AgentId, Vec<AccountId>>,
}

impl AccountsUpdate {
    /// What changed from `old` to `new`.
    pub fn between(
        old: &BTreeMap<AgentId, AgentAccounts>,
        new: &BTreeMap<AgentId, AgentAccounts>,
    ) -> Self {
        let changed = new
            .iter()
            .filter_map(|(agent_id, accounts)| {
                let before = old.get(agent_id);
                if before == Some(accounts) {
                    return None;
                }
                let mut changed = accounts.clone();
                if let Some(before) = before {
                    changed
                        .accounts
                        .retain(|account| before.account(account.id) != Some(account));
                }
                Some((agent_id.clone(), changed))
            })
            .collect();
        AccountsUpdate {
            changed,
            ids: new
                .iter()
                .map(|(agent_id, accounts)| {
                    let ids = accounts.accounts.iter().map(|account| account.id).collect();
                    (agent_id.clone(), ids)
                })
                .collect(),
        }
    }

    /// Makes the change to `accounts`.
    pub fn apply(self, accounts: &mut BTreeMap<AgentId, AgentAccounts>) {
        let AccountsUpdate { mut changed, ids } = self;
        let mut old = std::mem::take(accounts);
        for (agent_id, ids) in ids {
            let before = old.remove(&agent_id).unwrap_or_default();
            let mut after = changed.remove(&agent_id).unwrap_or_else(|| before.clone());
            let mut known: BTreeMap<AccountId, _> = before
                .accounts
                .into_iter()
                .chain(std::mem::take(&mut after.accounts))
                .map(|account| (account.id, account))
                .collect();
            after.accounts = ids.iter().filter_map(|id| known.remove(id)).collect();
            accounts.insert(agent_id, after);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::Account;

    fn agent(ids: &[u64], label: Option<&str>) -> AgentAccounts {
        let mut accounts: AgentAccounts = serde_json::from_value(serde_json::json!({
            "accounts": ids.iter().map(|id| serde_json::json!({"id": id})).collect::<Vec<_>>(),
            "last_id": 9,
        }))
        .expect("accounts");
        if let Some(account) = accounts.accounts.last_mut() {
            account.choices.label = label.map(str::to_string);
        }
        accounts
    }

    fn round_trip(
        old: &BTreeMap<AgentId, AgentAccounts>,
        new: &BTreeMap<AgentId, AgentAccounts>,
    ) -> AccountsUpdate {
        let update = AccountsUpdate::between(old, new);
        let mut accounts = old.clone();
        update.clone().apply(&mut accounts);
        assert_eq!(&accounts, new);
        update
    }

    #[test]
    fn only_the_accounts_that_changed_go() {
        let claude = AgentId::new("claude");
        let codex = AgentId::new("codex");
        let old = BTreeMap::from([
            (claude.clone(), agent(&[1, 2, 3], None)),
            (codex.clone(), agent(&[1], None)),
        ]);
        let mut new = old.clone();
        new.insert(claude.clone(), agent(&[1, 2, 3], Some("Work")));
        let update = round_trip(&old, &new);
        let ids: Vec<AccountId> = update.changed[&claude]
            .accounts
            .iter()
            .map(|account: &Account| account.id)
            .collect();
        assert_eq!(ids, vec![AccountId(3)]);
        assert!(!update.changed.contains_key(&codex));

        // Removed, added, reordered, and an agent gone.
        let mut newer = new.clone();
        newer.insert(claude, agent(&[3, 1, 4], Some("Work")));
        newer.remove(&codex);
        round_trip(&new, &newer);
        round_trip(&newer, &BTreeMap::new());
        round_trip(&BTreeMap::new(), &newer);
    }
}
