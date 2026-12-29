//! What an agent has left across all its accounts, for its card's header in the Usage sheet
//! (`design/usage-stats-2` topic 2 A): each limit window pooled over the accounts that have
//! it, as t3code's "All N accounts" row pools them (`collectLimitPools`).

use std::time::SystemTime;

use agentz_protocol::accounts::LimitWindow;

use super::accounts::UsageAgent;
use crate::usage_limits::{Pace, is_resetting, pace, windows_with_pool_labels};

/// One window, as every account of the agent that reports it has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PooledWindow {
    /// As the agent names it ("5-hour", "Weekly", "Weekly · Gemini Models").
    pub(crate) label: String,
    /// What's left of all the accounts' allowance, in whole percent.
    pub(crate) left_percent: u8,
    /// Whether any member account is burning faster than pace.
    pub(crate) fast_pace: bool,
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

/// The agent's windows pooled over its accounts, in the order the accounts list them, keeping
/// each model pool's qualifier (e.g. `Weekly · Gemini Models`).
pub(crate) fn pooled_windows(agent: &UsageAgent, now: SystemTime) -> Vec<PooledWindow> {
    let mut pools: Vec<(String, Vec<(u8, bool)>)> = Vec::new();
    for account in &agent.accounts {
        let status_windows = windows_with_pool_labels(&account.newest_copy().read.status);
        let windows = if status_windows.is_empty() {
            account.entry.windows.clone()
        } else {
            status_windows
        };
        for window in &windows {
            let left = left_now(window, now);
            let fast = !is_resetting(window, now)
                && matches!(
                    pace(window, now),
                    Some(Pace::Close { .. } | Pace::RunsOut { .. })
                );
            match pools.iter_mut().find(|(label, _)| *label == window.label) {
                Some((_, members)) => members.push((left, fast)),
                None => pools.push((window.label.clone(), vec![(left, fast)])),
            }
        }
    }
    pools
        .into_iter()
        .map(|(label, members)| {
            let sum: u32 = members.iter().map(|(left, _)| u32::from(*left)).sum();
            let fast_pace = members.iter().any(|(_, fast)| *fast);
            PooledWindow {
                label,
                left_percent: (f64::from(sum) / members.len() as f64).round() as u8,
                fast_pace,
            }
        })
        .collect()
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
                        is_paused: false,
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
    /// counting as all left.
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
                    fast_pace: false,
                },
                PooledWindow {
                    label: "Weekly".into(),
                    left_percent: 57,
                    fast_pace: false,
                },
            ]
        );
    }
}
