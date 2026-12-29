use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::{
    Account, AccountChoices, AccountStatus, AgentAccounts, StatusRead,
};
use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{
    CostByType, PriceSource, ScanProgress, SourceStatus, UsageAccount, UsageBucket, UsagePeriod,
    UsagePlace, UsagePrices, UsageRange, UsageSession, UsageSource, UsageStats, UsageTokens,
};
use agentz_protocol::{CAPABILITY_USAGE_STATS, Request, Response};
use projects::{AccountId, ProjectId};
use ui::SharedString;

use super::*;
use crate::machines::GroupKey;
use crate::server_client::SharedAccounts;

const DEVBOX: MachineId = MachineId::Remote(1);

fn claude() -> AgentId {
    AgentId::new("claude-acp")
}

fn day(day: &str) -> UsagePeriod {
    UsagePeriod {
        day: day.into(),
        hour: None,
    }
}

fn bucket(
    account: UsageAccount,
    model: &str,
    place: UsagePlace,
    input: u64,
    cost: f64,
) -> UsageBucket {
    UsageBucket {
        period: day("2026-12-09"),
        agent: claude(),
        account,
        model: model.into(),
        place,
        tokens: UsageTokens {
            input,
            cache_read: 3 * input,
            ..UsageTokens::default()
        },
        cost_usd: cost,
        cost_by_type: CostByType {
            input: cost,
            ..CostByType::default()
        },
        cache_savings_usd: 0.0,
        unpriced_tokens: 0,
        calls: 1,
    }
}

fn session(account: UsageAccount, models: &[&str], place: UsagePlace) -> UsageSession {
    UsageSession {
        agent: claude(),
        account,
        place,
        models: models.iter().map(|model| model.to_string()).collect(),
        periods: vec![day("2026-12-09")],
    }
}

fn stats(machine_id: &str, buckets: Vec<UsageBucket>, sessions: Vec<UsageSession>) -> UsageStats {
    UsageStats {
        machine_id: machine_id.into(),
        read_at: SystemTime::UNIX_EPOCH,
        scanning: None,
        sources: Vec::new(),
        periods: vec![day("2026-12-08"), day("2026-12-09")],
        buckets,
        sessions,
        prices: UsagePrices {
            source: PriceSource::LiteLlm,
            updated_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1000)),
            set: BTreeMap::new(),
        },
        external_homes: BTreeMap::new(),
    }
}

/// Claude's accounts on a machine: `(id, email, Rename's label)`.
fn accounts(of: &[(u64, Option<&str>, Option<&str>)]) -> SharedAccounts {
    let accounts = of
        .iter()
        .map(|(id, email, label)| {
            serde_json::from_value::<Account>(serde_json::json!({"id": id}))
                .map(|account| Account {
                    choices: AccountChoices {
                        label: label.map(str::to_string),
                        ..account.choices
                    },
                    status: email.map(|email| StatusRead {
                        status: AccountStatus {
                            email: Some(email.to_string()),
                            plan: Some("Max".into()),
                            ..AccountStatus::default()
                        },
                        read_at: SystemTime::UNIX_EPOCH,
                    }),
                    ..account
                })
                .expect("an account")
        })
        .collect();
    BTreeMap::from([(
        claude(),
        Arc::new(AgentAccounts {
            accounts,
            ..AgentAccounts::default()
        }),
    )])
}

fn account(id: u64) -> UsageAccount {
    UsageAccount::Account(AccountId(id))
}

fn project(id: u64) -> UsagePlace {
    UsagePlace::Project(ProjectId(id))
}

#[test]
fn machines_add_up_with_one_login_one_row_and_external_apart() {
    let local = stats(
        "mac",
        vec![
            bucket(account(1), "claude-opus-4-5", project(1), 100, 1.0),
            bucket(
                UsageAccount::External,
                "claude-opus-4-5",
                project(1),
                1000,
                10.0,
            ),
            bucket(
                UsageAccount::ThreadTitles,
                "claude-haiku-4-5",
                UsagePlace::ThreadTitles,
                5,
                0.01,
            ),
        ],
        vec![
            session(account(1), &["claude-opus-4-5"], project(1)),
            session(UsageAccount::External, &["claude-opus-4-5"], project(1)),
        ],
    );
    let devbox = stats(
        "devbox",
        vec![
            bucket(account(3), "claude-opus-4-5", project(8), 200, 2.0),
            bucket(account(4), "claude-sonnet-4-5", project(9), 50, 0.5),
            bucket(
                UsageAccount::External,
                "claude-sonnet-4-5",
                UsagePlace::NotInProject,
                10,
                0.1,
            ),
        ],
        vec![
            // One session on two models counts once, and once for each model.
            session(
                account(3),
                &["claude-opus-4-5", "claude-sonnet-4-5"],
                project(8),
            ),
        ],
    );
    // The same login on both machines; a key login (no email) on the devbox.
    let local_accounts = accounts(&[(1, Some("Me@Example.com"), Some("Work"))]);
    let devbox_accounts = accounts(&[(3, Some("me@example.com"), None), (4, None, None)]);
    // The local project 1 and the devbox's 8 are one combined project.
    let app = (GroupKey("app".into()), SharedString::from("app"));
    let local_groups = HashMap::from([(ProjectId(1), app.clone())]);
    let devbox_groups = HashMap::from([
        (ProjectId(8), app),
        (ProjectId(9), (GroupKey("tool".into()), "tool".into())),
    ]);
    let answers = [
        Answer {
            machine: MachineId::Local,
            stats: &local,
            accounts: &local_accounts,
            groups: &local_groups,
        },
        Answer {
            machine: DEVBOX,
            stats: &devbox,
            accounts: &devbox_accounts,
            groups: &devbox_groups,
        },
    ];
    let merged = merge(&answers, &StatsFilter::default());

    // The big total is agentZ's; External is beside it.
    assert_eq!(merged.total.agentz.tokens.input, 100 + 5 + 200 + 50);
    assert!((merged.total.agentz.cost_usd - 3.51).abs() < 1e-9);
    assert_eq!(merged.total.external.tokens.input, 1010);
    assert_eq!(merged.total.agentz.sessions, 2);
    assert_eq!(merged.total.external.sessions, 1);
    assert_eq!(merged.total.agentz.cache_hit_rate(), Some(0.75));

    let account_rows: Vec<(&AccountKey, Option<&str>, Vec<MachineId>, u64)> = merged
        .accounts
        .iter()
        .map(|row| {
            (
                &row.key,
                row.label.as_deref(),
                row.machines.iter().copied().collect(),
                row.figures.agentz.tokens.input + row.figures.external.tokens.input,
            )
        })
        .collect();
    let login = AccountKey::Login {
        agent: claude(),
        email: "me@example.com".into(),
        plan: Some("Max".into()),
    };
    let key_login = AccountKey::Account {
        machine: DEVBOX,
        agent: claude(),
        account: AccountId(4),
    };
    assert_eq!(
        account_rows,
        vec![
            // Named by the first machine's Rename.
            (&login, Some("Work"), vec![MachineId::Local, DEVBOX], 300),
            (&key_login, None, vec![DEVBOX], 50),
            (
                &AccountKey::ThreadTitles(claude()),
                None,
                vec![MachineId::Local],
                5
            ),
            // Every machine's External as one row, after the accounts.
            (
                &AccountKey::External(claude()),
                None,
                vec![MachineId::Local, DEVBOX],
                1010
            ),
        ]
    );

    let project_rows: Vec<(&ProjectKey, u64, u64)> = merged
        .projects
        .iter()
        .map(|row| {
            (
                &row.key,
                row.figures.agentz.tokens.input,
                row.figures.external.tokens.input,
            )
        })
        .collect();
    assert_eq!(
        project_rows,
        vec![
            // A thread from before accounts counts as External, under its project.
            (&ProjectKey::Group(GroupKey("app".into())), 300, 1000),
            (&ProjectKey::Group(GroupKey("tool".into())), 50, 0),
            (&ProjectKey::ThreadTitles, 5, 0),
            (&ProjectKey::NotInProject, 0, 10),
        ]
    );
    let sonnet = merged
        .models
        .iter()
        .find(|row| row.key.model == "claude-sonnet-4-5")
        .expect("sonnet's row");
    assert_eq!(sonnet.figures.agentz.sessions, 1);
    assert_eq!(merged.machines.len(), 2);
    assert_eq!(merged.days.len(), 1);
    assert_eq!(merged.days[0].figures.agentz.sessions, 2);
    // Every period has its bar, empty ones too.
    assert_eq!(merged.chart.len(), 2);
    assert!(merged.chart[0].agents.is_empty());
    let bar = &merged.chart[1].agents[&claude()];
    assert_eq!(bar.agentz.tokens.input, 355);
    assert_eq!(bar.external.tokens.input, 1010);
}

#[test]
fn one_machine_added_twice_counts_once() {
    let answer = stats(
        "mac",
        vec![bucket(account(1), "m", project(1), 100, 1.0)],
        vec![session(account(1), &["m"], project(1))],
    );
    let no_accounts = BTreeMap::new();
    let no_groups = HashMap::new();
    let answers = [MachineId::Local, DEVBOX].map(|machine| Answer {
        machine,
        stats: &answer,
        accounts: &no_accounts,
        groups: &no_groups,
    });
    let merged = merge(&answers, &StatsFilter::default());
    assert_eq!(merged.total.agentz.tokens.input, 100);
    assert_eq!(merged.total.agentz.sessions, 1);
    assert_eq!(merged.machines.len(), 1);
}

#[test]
fn the_menus_picks_filter_the_figures() {
    let mut other = bucket(account(1), "gpt-5-codex", project(1), 7, 0.0);
    other.agent = AgentId::new("codex-acp");
    let local = stats(
        "mac",
        vec![bucket(account(1), "m", project(1), 100, 1.0), other],
        Vec::new(),
    );
    let devbox = stats(
        "devbox",
        vec![bucket(account(1), "m", project(1), 1000, 1.0)],
        Vec::new(),
    );
    let no_accounts = BTreeMap::new();
    let no_groups = HashMap::new();
    let answers = [(MachineId::Local, &local), (DEVBOX, &devbox)].map(|(machine, stats)| Answer {
        machine,
        stats,
        accounts: &no_accounts,
        groups: &no_groups,
    });
    let only_local_claude = StatsFilter {
        machines: Some(BTreeSet::from([MachineId::Local])),
        agents: Some(BTreeSet::from([claude()])),
    };
    let merged = merge(&answers, &only_local_claude);
    assert_eq!(merged.total.agentz.tokens.input, 100);
}

#[test]
fn uncounted_agents_and_prices_are_told() {
    let mut local = stats("mac", Vec::new(), Vec::new());
    local.sources.push(UsageSource {
        agent: AgentId::new("antigravity-acp"),
        account: account(1),
        folder: "/data/accounts/antigravity-acp/1".into(),
        status: SourceStatus::NotCounted,
        files: 0,
    });
    let mut devbox = stats("devbox", Vec::new(), Vec::new());
    devbox.prices.source = PriceSource::BuiltIn;
    devbox.prices.updated_at = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(10));
    let no_accounts = BTreeMap::new();
    let no_groups = HashMap::new();
    let answers = [(MachineId::Local, &local), (DEVBOX, &devbox)].map(|(machine, stats)| Answer {
        machine,
        stats,
        accounts: &no_accounts,
        groups: &no_groups,
    });
    let merged = merge(&answers, &StatsFilter::default());
    assert_eq!(
        merged.not_counted,
        BTreeSet::from([(MachineId::Local, AgentId::new("antigravity-acp"))])
    );
    assert!(merged.built_in_prices);
    assert_eq!(
        merged.prices_updated_at,
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(10))
    );
}

#[test]
fn ranges_end_today() {
    let today: jiff::civil::Date = "2026-12-10".parse().expect("a date");
    assert_eq!(usage_range(StatsRange::Day, today), UsageRange::Hours(24));
    assert_eq!(
        usage_range(StatsRange::Week, today),
        UsageRange::Days {
            since: "2026-12-04".into(),
            until: "2026-12-10".into()
        }
    );
    assert_eq!(
        usage_range(StatsRange::Quarter, today),
        UsageRange::Days {
            since: "2026-09-12".into(),
            until: "2026-12-10".into()
        }
    );
}

/// Every machine is asked; one that can't be reached or is too old says so, and one still
/// scanning is asked again until it's done.
#[gpui::test]
fn every_machine_is_asked_and_says_where_it_is(cx: &mut gpui::TestAppContext) {
    let asked = Rc::new(Cell::new(0));
    let store = cx.update(|cx| {
        crate::init_for_test(cx);
        let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let devbox = ServerClient::new_for_test(DEVBOX, "devbox1".into(), cx);
        let old = ServerClient::new_for_test(MachineId::Remote(2), "old".into(), cx);
        local.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.add_capability_for_test(CAPABILITY_USAGE_STATS);
            let asked = asked.clone();
            client.answer_for_test(move |request| {
                let Request::UsageStats(query) = request else {
                    return None;
                };
                assert!(matches!(query.range, UsageRange::Days { .. }));
                asked.set(asked.get() + 1);
                let mut answer = stats(
                    "mac",
                    vec![bucket(account(1), "m", project(1), 100, 1.0)],
                    Vec::new(),
                );
                // The first answer comes while it scans.
                if asked.get() == 1 {
                    answer.scanning = Some(ScanProgress {
                        files_read: 3,
                        files: 10,
                    });
                }
                Some(Response::UsageStats(answer))
            });
        });
        old.update(cx, |client, cx| client.set_online_for_test(cx));
        crate::machines::init_for_test(vec![local, devbox, old], cx);
        let store = UsageStatsStore::new(cx);
        store.update(cx, |store, cx| {
            store.ask(StatsRange::Week, BTreeSet::new(), false, cx)
        });
        store
    });
    cx.run_until_parked();
    let states = |cx: &mut gpui::TestAppContext| {
        store.read_with(cx, |store, _| {
            store
                .machines()
                .iter()
                .map(|machine| (machine.machine, machine.state.clone()))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        states(cx),
        vec![
            (
                MachineId::Local,
                MachineState::Scanning(ScanProgress {
                    files_read: 3,
                    files: 10
                })
            ),
            (DEVBOX, MachineState::CantBeReached),
            (MachineId::Remote(2), MachineState::UpdateRequired),
        ]
    );
    cx.executor().advance_clock(SCANNING_ASK_AGAIN);
    cx.run_until_parked();
    assert_eq!(asked.get(), 2);
    assert_eq!(states(cx)[0], (MachineId::Local, MachineState::Answered));
    let merged = cx.update(|cx| store.read(cx).merged(&StatsFilter::default(), cx));
    assert_eq!(merged.total.agentz.tokens.input, 100);
    assert_eq!(store.read_with(cx, |store, _| store.partial().count()), 2);
}

/// A machine that connects after Stats asked is asked then, once.
#[gpui::test]
fn a_machine_that_connects_later_is_asked(cx: &mut gpui::TestAppContext) {
    let asked = Rc::new(Cell::new(0));
    let (store, devbox) = cx.update(|cx| {
        crate::init_for_test(cx);
        let devbox = ServerClient::new_for_test(DEVBOX, "devbox1".into(), cx);
        crate::machines::init_for_test(vec![devbox.clone()], cx);
        let store = UsageStatsStore::new(cx);
        store.update(cx, |store, cx| {
            store.ask(StatsRange::Week, BTreeSet::new(), false, cx)
        });
        devbox.update(cx, |client, _| {
            client.add_capability_for_test(CAPABILITY_USAGE_STATS);
            let asked = asked.clone();
            client.answer_for_test(move |request| {
                matches!(request, Request::UsageStats(_)).then(|| {
                    asked.set(asked.get() + 1);
                    Response::UsageStats(stats(
                        "devbox",
                        vec![bucket(account(1), "m", project(1), 100, 1.0)],
                        Vec::new(),
                    ))
                })
            });
        });
        (store, devbox)
    });
    let state = |cx: &mut gpui::TestAppContext| {
        store.read_with(cx, |store, _| store.machines()[0].state.clone())
    };
    let changed = |cx: &mut gpui::TestAppContext| {
        store.update(cx, |store, cx| store.machines_changed(cx));
        cx.run_until_parked();
    };
    changed(cx);
    assert_eq!(state(cx), MachineState::CantBeReached);
    assert_eq!(asked.get(), 0);

    devbox.update(cx, |client, cx| client.set_online_for_test(cx));
    changed(cx);
    assert_eq!(state(cx), MachineState::Answered);
    assert_eq!(asked.get(), 1);
    changed(cx);
    assert_eq!(asked.get(), 1, "one ask per connection");
}
