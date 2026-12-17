//! The Usage sheet's accounts across machines (`design/usage-stats` topic 4 A, t3code's
//! `accountKey`): each machine's server keeps and reads its own accounts, so one login on three
//! machines is three accounts there. Here an agent's accounts with the same email and plan
//! are one, its machines named, showing the newest of their reads.

use std::time::SystemTime;

use agentz_protocol::accounts::{AccountId, AgentAccounts, StatusRead};
use agentz_protocol::agents::AgentId;
use ui::SharedString;

use crate::machines::MachineId;
use crate::settings_page::{AccountEntry, account_entry};

/// An agent's accounts on one machine, as its server last sent them.
pub(crate) struct MachineAccounts {
    pub(crate) machine: MachineId,
    pub(crate) agents: Vec<AgentOnMachine>,
}

/// An installed agent whose accounts' limits the machine reads.
pub(crate) struct AgentOnMachine {
    pub(crate) id: AgentId,
    pub(crate) name: SharedString,
    pub(crate) usage_page: Option<String>,
    pub(crate) accounts: AgentAccounts,
}

/// An agent's card group: its accounts on every machine shown.
pub(crate) struct UsageAgent {
    pub(crate) id: AgentId,
    /// As the first machine that has it names it.
    pub(crate) name: SharedString,
    pub(crate) usage_page: Option<String>,
    pub(crate) accounts: Vec<UsageAccount>,
}

/// One login: the agent's accounts on each machine with its email and plan.
pub(crate) struct UsageAccount {
    /// Names its elements: its agent, first machine and account there.
    pub(crate) key: String,
    /// Its name and color as its first machine has them (Rename's), and its plan, email,
    /// windows and limit resets from the newest read.
    pub(crate) entry: AccountEntry,
    /// Each machine's account, in the machines' order.
    pub(crate) copies: Vec<AccountCopy>,
    /// Which of `copies` read it last.
    pub(crate) newest: usize,
}

/// The login's account on one machine, with its last read.
#[derive(Clone)]
pub(crate) struct AccountCopy {
    pub(crate) machine: MachineId,
    pub(crate) account: AccountId,
    pub(crate) read: StatusRead,
}

impl UsageAccount {
    pub(crate) fn newest_copy(&self) -> &AccountCopy {
        &self.copies[self.newest]
    }

    /// The machine that names it, whose page its card opens.
    pub(crate) fn first_copy(&self) -> &AccountCopy {
        &self.copies[0]
    }

    pub(crate) fn machines(&self) -> impl Iterator<Item = MachineId> + '_ {
        self.copies.iter().map(|copy| copy.machine)
    }
}

/// What tells logins apart: Add Account takes one email on two plans (a personal plan and a
/// team's) for two accounts. For agents whose status carries no email (such as Antigravity), a
/// user-entered email label identifies the login too. Any other account without an email is only
/// itself.
#[derive(PartialEq)]
enum LoginKey {
    Email { email: String, plan: Option<String> },
    Only(MachineId, AccountId),
}

fn email_label(label: Option<&str>) -> Option<&str> {
    let trimmed = label?.trim();
    let (local, domain) = trimmed.split_once('@')?;
    (!local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && !trimmed.chars().any(char::is_whitespace))
    .then_some(trimmed)
}

/// Every agent's accounts across `machines` (in the machines' order, This Mac first), by the
/// agents' names. Accounts found logged out, or never read with limits, are left out, as
/// their reads are out of date or have nothing to show.
pub(crate) fn usage_agents(machines: &[MachineAccounts]) -> Vec<UsageAgent> {
    let mut agents: Vec<(UsageAgent, Vec<LoginKey>)> = Vec::new();
    for machine in machines {
        for agent in &machine.agents {
            let index = match agents.iter().position(|(known, _)| known.id == agent.id) {
                Some(index) => index,
                None => {
                    agents.push((
                        UsageAgent {
                            id: agent.id.clone(),
                            name: agent.name.clone(),
                            usage_page: agent.usage_page.clone(),
                            accounts: Vec::new(),
                        },
                        Vec::new(),
                    ));
                    agents.len() - 1
                }
            };
            let (usage_agent, keys) = &mut agents[index];
            for listed in agent.accounts.listed() {
                let Some(account) = listed else {
                    continue;
                };
                let entry = account_entry(&agent.accounts, listed);
                let Some(read) = agent.accounts.status(listed).cloned() else {
                    continue;
                };
                if entry.is_logged_out || read.status.windows.is_empty() {
                    continue;
                }
                let email = read.status.email.as_deref().or_else(|| {
                    email_label(
                        agent
                            .accounts
                            .choices(listed)
                            .and_then(|choices| choices.label.as_deref()),
                    )
                });
                let key = match email {
                    Some(email) => LoginKey::Email {
                        email: email.to_lowercase(),
                        plan: read.status.plan.clone(),
                    },
                    None => LoginKey::Only(machine.machine, account),
                };
                let copy = AccountCopy {
                    machine: machine.machine,
                    account,
                    read,
                };
                match keys.iter().position(|known| *known == key) {
                    Some(index) => usage_agent.accounts[index].copies.push(copy),
                    None => {
                        keys.push(key);
                        usage_agent.accounts.push(UsageAccount {
                            key: format!("{}-{}-{}", agent.id.0, machine.machine.slug(), account),
                            entry,
                            copies: vec![copy],
                            newest: 0,
                        });
                    }
                }
            }
        }
    }
    let mut agents: Vec<UsageAgent> = agents
        .into_iter()
        .map(|(mut agent, _)| {
            for account in &mut agent.accounts {
                account.take_newest_read();
            }
            agent
        })
        .filter(|agent| !agent.accounts.is_empty())
        .collect();
    agents.sort_by_key(|agent| agent.name.to_lowercase());
    agents
}

impl UsageAccount {
    /// Shows the newest of its copies' reads, the first machine's when they were read at once.
    fn take_newest_read(&mut self) {
        let mut newest = 0;
        let mut newest_at = SystemTime::UNIX_EPOCH;
        for (index, copy) in self.copies.iter().enumerate() {
            if index == 0 || copy.read.read_at > newest_at {
                newest = index;
                newest_at = copy.read.read_at;
            }
        }
        self.newest = newest;
        let status = &self.copies[newest].read.status;
        self.entry.plan = status.plan.clone();
        self.entry.email = status.email.clone();
        self.entry.windows = status.windows.clone();
        self.entry.limit_resets = status.limit_resets;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use agentz_protocol::accounts::{
        Account, AccountChoices, AccountStatus, LimitWindow, SettingsSource,
    };
    use agentz_protocol::agents::AgentSettings;

    use super::*;

    fn account(
        id: u64,
        label: Option<&str>,
        email: &str,
        plan: &str,
        used: f64,
        age: u64,
    ) -> Account {
        Account {
            id: AccountId(id),
            choices: AccountChoices {
                label: label.map(str::to_string),
                ..AccountChoices::default()
            },
            settings: AgentSettings::default(),
            logged_in: Some(true),
            logs_in_with_key: false,
            exit_error: None,
            status: Some(StatusRead {
                status: AccountStatus {
                    email: Some(email.to_string()),
                    plan: Some(plan.to_string()),
                    windows: vec![LimitWindow {
                        label: "5-hour".into(),
                        used_percent: used,
                        resets_at: None,
                        length: None,
                    }],
                    ..AccountStatus::default()
                },
                read_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age),
            }),
            read_error: None,
            sync_targets: Vec::new(),
            credential_revision: 0,
            credential_sha256: None,
            synced_from: None,
            long_lived_login: Default::default(),
            settings_from: SettingsSource::default(),
        }
    }

    fn machine(machine: MachineId, agent: &str, accounts: Vec<Account>) -> MachineAccounts {
        MachineAccounts {
            machine,
            agents: vec![AgentOnMachine {
                id: AgentId::new(agent),
                name: agent.to_uppercase().into(),
                usage_page: None,
                accounts: AgentAccounts {
                    last_id: accounts.len() as u64,
                    accounts,
                    ..AgentAccounts::default()
                },
            }],
        }
    }

    /// One email on one plan is one account on every machine that has it, named as the first
    /// machine names it and showing the newest read; the same email on another plan, or an
    /// account found logged out, is another or none.
    #[test]
    fn a_login_on_several_machines_is_one_account() {
        let mut logged_out = account(3, None, "old@example.com", "Pro", 0., 0);
        logged_out.logged_in = Some(false);
        let agents = usage_agents(&[
            machine(
                MachineId::Local,
                "codex",
                vec![
                    account(1, Some("Work"), "dana@example.com", "Plus", 35., 600),
                    account(2, None, "dana@example.com", "Team", 10., 60),
                    logged_out,
                ],
            ),
            machine(
                MachineId::Remote(1),
                "codex",
                vec![account(
                    1,
                    Some("Devbox"),
                    "Dana@Example.com",
                    "Plus",
                    52.,
                    5,
                )],
            ),
            machine(
                MachineId::Remote(2),
                "codex",
                vec![account(4, None, "dana@example.com", "Plus", 40., 300)],
            ),
        ]);
        assert_eq!(agents.len(), 1);
        let accounts = &agents[0].accounts;
        assert_eq!(accounts.len(), 2);
        let work = &accounts[0];
        assert_eq!(work.key, "codex-local-1");
        assert_eq!(work.entry.name.as_ref(), "Work");
        assert_eq!(
            work.machines().collect::<Vec<_>>(),
            vec![MachineId::Local, MachineId::Remote(1), MachineId::Remote(2)]
        );
        assert_eq!(work.newest_copy().machine, MachineId::Remote(1));
        assert_eq!(work.entry.windows[0].used_percent, 52.);
        assert_eq!(accounts[1].entry.plan.as_deref(), Some("Team"));
    }

    /// Agents are by name, wherever they're first found, and one with no account to show is
    /// left out.
    #[test]
    fn agents_are_by_name() {
        let agents = usage_agents(&[
            machine(
                MachineId::Local,
                "zeta",
                vec![account(1, None, "a@example.com", "Pro", 1., 1)],
            ),
            machine(MachineId::Local, "empty", Vec::new()),
            machine(
                MachineId::Remote(1),
                "alpha",
                vec![account(1, None, "a@example.com", "Pro", 1., 1)],
            ),
        ]);
        let names: Vec<&str> = agents.iter().map(|agent| agent.name.as_ref()).collect();
        assert_eq!(names, vec!["ALPHA", "ZETA"]);
    }

    /// When an agent's status carries no email, matching user-entered email labels (e.g.
    /// Antigravity logged in separately on two machines and labeled with the same email) merge
    /// into one account, while non-email labels stay separate.
    #[test]
    fn email_labeled_accounts_without_status_email_merge_across_machines() {
        let mut mac_same = account(4, Some("alexu3b@gmail.com"), "", "Free", 64., 10);
        mac_same.status.as_mut().expect("status").status.email = None;
        mac_same.status.as_mut().expect("status").status.plan = None;

        let mut laptop_same = account(2, Some("Alexu3b@gmail.com "), "", "Free", 73., 30);
        laptop_same.status.as_mut().expect("status").status.email = None;
        laptop_same.status.as_mut().expect("status").status.plan = None;

        let mut mac_named = account(5, Some("Work"), "", "Free", 10., 10);
        mac_named.status.as_mut().expect("status").status.email = None;
        mac_named.status.as_mut().expect("status").status.plan = None;

        let mut laptop_named = account(6, Some("Work"), "", "Free", 20., 10);
        laptop_named.status.as_mut().expect("status").status.email = None;
        laptop_named.status.as_mut().expect("status").status.plan = None;

        let agents = usage_agents(&[
            machine(
                MachineId::Local,
                "antigravity-acp",
                vec![mac_same, mac_named],
            ),
            machine(
                MachineId::Remote(1),
                "antigravity-acp",
                vec![laptop_same, laptop_named],
            ),
        ]);
        assert_eq!(agents.len(), 1);
        let accounts = &agents[0].accounts;
        assert_eq!(accounts.len(), 3);
        assert_eq!(
            accounts[0].machines().collect::<Vec<_>>(),
            vec![MachineId::Local, MachineId::Remote(1)]
        );
        assert_eq!(accounts[0].newest_copy().machine, MachineId::Local);
        assert_eq!(accounts[0].entry.windows[0].used_percent, 64.);
    }
}
