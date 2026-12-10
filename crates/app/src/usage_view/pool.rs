//! What an agent has left across all its accounts, for the strip atop the Usage sheet
//! (`design/composer-subthreads` topic 13 C, with the user's "big cards are total
//! percentage"): each limit window pooled over the accounts that have it, as t3code's
//! "All N accounts" row pools them (`collectLimitPools`), and the account with most left.

use std::time::SystemTime;

use agentz_protocol::accounts::LimitWindow;

use super::accounts::UsageAgent;
use crate::usage_limits::is_resetting;

/// One window, as every account of the agent that reports it has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PooledWindow {
    /// As the agent names it ("5-hour", "Weekly").
    pub(crate) label: String,
    /// What's left of all the accounts' allowance, in whole percent.
    pub(crate) left_percent: u8,
    /// How many accounts it's pooled over.
    pub(crate) accounts: usize,
}

/// The account to send work to: the one whose tightest window has most left.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MostLeft<'a> {
    pub(crate) account: usize,
    /// Its tightest window, what limits it first.
    pub(crate) window: &'a LimitWindow,
}

/// What's left of a window at `now`: all of it once it's past its reset, as the window has
/// started again though the next read hasn't come in.
pub(crate) fn left_now(window: &LimitWindow, now: SystemTime) -> u8 {
    if is_resetting(window, now) {
        100
    } else {
        window.left_percent()
    }
}

/// The agent's windows pooled over its accounts, in the order the accounts list them. The
/// accounts count alike: t3code weighs them by plan only for plans it knows the size of,
/// which agentZ's readers don't name the same way.
pub(crate) fn pooled_windows(agent: &UsageAgent, now: SystemTime) -> Vec<PooledWindow> {
    let mut pools: Vec<(String, Vec<u8>)> = Vec::new();
    for account in &agent.accounts {
        for window in &account.entry.windows {
            let left = left_now(window, now);
            match pools.iter_mut().find(|(label, _)| *label == window.label) {
                Some((_, members)) => members.push(left),
                None => pools.push((window.label.clone(), vec![left])),
            }
        }
    }
    pools
        .into_iter()
        .map(|(label, members)| {
            let sum: u32 = members.iter().map(|left| u32::from(*left)).sum();
            PooledWindow {
                label,
                left_percent: (f64::from(sum) / members.len() as f64).round() as u8,
                accounts: members.len(),
            }
        })
        .collect()
}

/// The account with most left in its tightest window, the first of those alike.
pub(crate) fn most_left(agent: &UsageAgent, now: SystemTime) -> Option<MostLeft<'_>> {
    let mut best: Option<(u8, MostLeft)> = None;
    for (index, account) in agent.accounts.iter().enumerate() {
        let Some(tightest) = account
            .entry
            .windows
            .iter()
            .min_by_key(|window| left_now(window, now))
        else {
            continue;
        };
        let left = left_now(tightest, now);
        if best.as_ref().is_none_or(|(most, _)| left > *most) {
            best = Some((
                left,
                MostLeft {
                    account: index,
                    window: tightest,
                },
            ));
        }
    }
    best.map(|(_, most)| most)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use agentz_protocol::accounts::{AccountId, StatusRead};
    use agentz_protocol::agents::AgentId;

    use super::super::accounts::{AccountCopy, UsageAccount};
    use super::*;
    use crate::machines::MachineId;
    use crate::settings_page::AccountEntry;

    fn window(label: &str, used: f64, resets_in: i64) -> LimitWindow {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        LimitWindow {
            label: label.into(),
            used_percent: used,
            resets_at: Some(if resets_in >= 0 {
                now + Duration::from_secs(resets_in as u64)
            } else {
                now - Duration::from_secs((-resets_in) as u64)
            }),
            length: None,
        }
    }

    fn agent(accounts: Vec<Vec<LimitWindow>>) -> UsageAgent {
        UsageAgent {
            id: AgentId::new("mock"),
            name: "Mock".into(),
            usage_page: None,
            accounts: accounts
                .into_iter()
                .enumerate()
                .map(|(index, windows)| UsageAccount {
                    key: format!("mock-local-{index}"),
                    entry: AccountEntry {
                        account: Some(AccountId(index as u64)),
                        name: format!("account {index}").into(),
                        is_named: true,
                        color: None,
                        plan: None,
                        email: None,
                        windows,
                        limit_resets: None,
                        is_logged_out: false,
                    },
                    copies: vec![AccountCopy {
                        machine: MachineId::Local,
                        account: AccountId(index as u64),
                        read: StatusRead {
                            status: Default::default(),
                            read_at: SystemTime::UNIX_EPOCH,
                        },
                    }],
                    newest: 0,
                })
                .collect(),
        }
    }

    /// Each window is pooled over the accounts that report it, a window past its reset
    /// counting as all left; the account with most left is the one whose tightest window has
    /// most.
    #[test]
    fn windows_pool_over_the_accounts() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let agent = agent(vec![
            vec![window("5-hour", 80., 3600), window("Weekly", 40., 86_400)],
            vec![window("5-hour", 10., 3600), window("Weekly", 70., 86_400)],
            vec![window("5-hour", 100., -60), window("Weekly", 20., 86_400)],
        ]);
        assert_eq!(
            pooled_windows(&agent, now),
            vec![
                PooledWindow {
                    label: "5-hour".into(),
                    // 20, 90 and 100 (reset) left.
                    left_percent: 70,
                    accounts: 3,
                },
                PooledWindow {
                    label: "Weekly".into(),
                    left_percent: 57,
                    accounts: 3,
                },
            ]
        );
        let most = most_left(&agent, now).expect("an account");
        // Tightest: 20%, 30% and 80% left.
        assert_eq!(most.account, 2);
        assert_eq!(most.window.label, "Weekly");
    }
}
