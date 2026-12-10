//! The Stats sheet's tests, on machines answering with stubbed figures: the total and lines,
//! Cost | Tokens, the breakdown switch, the dialog and Set price, External kept apart and its
//! switches, the chart's hover list, the partial line and the empty state.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use agentz_protocol::agents::{
    AgentListing, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::usage_stats::{
    CostByType, ModelPrice, PriceSource, ScanProgress, UsageAccount, UsageBucket, UsagePeriod,
    UsagePlace, UsagePrices, UsageSession, UsageStats, UsageTokens,
};
use agentz_protocol::{CAPABILITY_USAGE_STATS, Request, Response};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use projects::{AccountId, ProjectId};
use ui::prelude::*;

use super::breakdown::lines;
use super::filters::StatsBreakdown;
use super::format::{self, Names};
use super::*;
use crate::server_client::ServerClient;

const DEVBOX: MachineId = MachineId::Remote(1);
const PROTON: MachineId = MachineId::Remote(2);

fn listing(id: &str, name: &str) -> AgentListing {
    AgentListing {
        metadata: RegistryAgentMetadata {
            id: AgentId::new(id),
            name: name.into(),
            description: "".into(),
            version: "1.0.0".into(),
            repository: None,
            website: None,
            license_url: None,
            icon: None,
        },
        supports_current_platform: true,
        install_state: InstallState::Installed {
            version: "1.0.0".into(),
            update_available: false,
        },
        custom_command: None,
        accounts: None,
    }
}

fn day(day: &str) -> UsagePeriod {
    UsagePeriod {
        day: day.into(),
        hour: None,
    }
}

/// `input` uncached tokens and three times as many read from the cache, for `cost`.
fn bucket(agent: &str, account: UsageAccount, model: &str, input: u64, cost: f64) -> UsageBucket {
    let tokens = UsageTokens {
        input,
        cache_read: 3 * input,
        ..UsageTokens::default()
    };
    UsageBucket {
        period: day("2026-12-09"),
        agent: AgentId::new(agent),
        account,
        model: model.into(),
        place: UsagePlace::Project(ProjectId(1)),
        tokens,
        cost_usd: cost,
        cost_by_type: CostByType {
            input: cost,
            ..CostByType::default()
        },
        cache_savings_usd: 0.,
        // Nothing priced it.
        unpriced_tokens: if cost == 0. { tokens.total() } else { 0 },
        calls: 1,
    }
}

fn session(agent: &str, account: UsageAccount, model: &str) -> UsageSession {
    UsageSession {
        agent: AgentId::new(agent),
        account,
        place: UsagePlace::Project(ProjectId(1)),
        models: vec![model.into()],
        periods: vec![day("2026-12-09")],
    }
}

fn account(id: u64) -> UsageAccount {
    UsageAccount::Account(AccountId(id))
}

/// This Mac's answer: Mock's account on opus ($2) and its External ($1), Devin's swe-2 with
/// no price.
fn mac_answer() -> UsageStats {
    UsageStats {
        machine_id: "mac".into(),
        read_at: SystemTime::UNIX_EPOCH,
        scanning: None,
        sources: Vec::new(),
        periods: vec![day("2026-12-08"), day("2026-12-09")],
        buckets: vec![
            bucket("mock", account(1), "opus", 1000, 2.),
            bucket("mock", UsageAccount::External, "opus", 500, 1.),
            bucket("devin", account(1), "swe-2", 200, 0.),
        ],
        sessions: vec![
            session("mock", account(1), "opus"),
            session("mock", UsageAccount::External, "opus"),
            session("devin", account(1), "swe-2"),
        ],
        prices: UsagePrices {
            source: PriceSource::LiteLlm,
            updated_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1000)),
            set: BTreeMap::new(),
        },
        external_homes: BTreeMap::from([(AgentId::new("mock"), "~/.mock".into())]),
    }
}

struct Sheet<'a> {
    view: Entity<StatsView>,
    cx: &'a mut VisualTestContext,
    /// What This Mac was asked.
    asked: Rc<RefCell<Vec<Request>>>,
}

/// This Mac answers with `answer`, its requests kept in `asked`; devbox1 is still scanning
/// when `devbox_scans`, else not added; proton can't be reached.
fn install_machines(
    answer: UsageStats,
    devbox_scans: bool,
    asked: Rc<RefCell<Vec<Request>>>,
    cx: &mut App,
) {
    crate::init_for_test(cx);
    let mut machines = vec![(MachineId::Local, "This Mac")];
    if devbox_scans {
        machines.push((DEVBOX, "devbox1"));
    }
    machines.push((PROTON, "proton"));
    let agents: Vec<AgentListing> =
        std::iter::once(("mock", "Mock"))
            .chain(answer.buckets.iter().filter_map(
                |bucket| match bucket.agent.to_string().as_str() {
                    "claude-acp" => Some(("claude-acp", "Claude Agent")),
                    "codex-acp" => Some(("codex-acp", "Codex")),
                    "devin" => Some(("devin", "Devin")),
                    _ => None,
                },
            ))
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_iter()
            .map(|(id, name)| listing(id, name))
            .collect();
    let clients = machines
        .into_iter()
        .map(|(machine, label)| {
            let client =
                ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx);
            client
                .read(cx)
                .registry()
                .clone()
                .update(cx, |registry, cx| {
                    registry.set_snapshot(
                        RegistrySnapshot {
                            agents: agents.clone(),
                            is_fetching: false,
                            fetch_error: None,
                        },
                        cx,
                    )
                });
            if machine != PROTON {
                let asked = asked.clone();
                let answer = answer.clone();
                client.update(cx, |client, cx| {
                    client.set_online_for_test(cx);
                    client.add_capability_for_test(CAPABILITY_USAGE_STATS);
                    client.answer_for_test(move |request| {
                        if machine == MachineId::Local {
                            asked.borrow_mut().push(request.clone());
                        }
                        match request {
                            Request::UsageStats(_) if machine == DEVBOX => {
                                Some(Response::UsageStats(UsageStats {
                                    machine_id: "devbox".into(),
                                    scanning: Some(ScanProgress {
                                        files_read: 1,
                                        files: 9,
                                    }),
                                    buckets: Vec::new(),
                                    sessions: Vec::new(),
                                    ..answer.clone()
                                }))
                            }
                            Request::UsageStats(_) => Some(Response::UsageStats(answer.clone())),
                            Request::SetModelPrice { .. } => Some(Response::Ok),
                            _ => None,
                        }
                    });
                });
            }
            client
        })
        .collect();
    crate::machines::init_for_test(clients, cx);
}

fn stats_sheet(cx: &mut TestAppContext, answer: UsageStats, devbox_scans: bool) -> Sheet<'_> {
    let asked = Rc::new(RefCell::new(Vec::new()));
    cx.update(|cx| install_machines(answer, devbox_scans, asked.clone(), cx));
    let (view, cx) = cx.add_window_view(|_, cx| StatsView::new(cx));
    cx.simulate_resize(gpui::size(px(980.), px(1600.)));
    cx.run_until_parked();
    Sheet { view, cx, asked }
}

fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn merged(sheet: &mut Sheet) -> crate::usage_stats::MergedStats {
    sheet.view.read_with(sheet.cx, |view, cx| {
        view.body.merged(&StatsView::filters(cx), cx)
    })
}

/// The total, the lines and Totals are agentZ's; External shows beside them, under the
/// total, under its agent's line and in Totals' second line, never added in. Cost | Tokens
/// switches what each leads with.
#[gpui::test]
fn the_total_is_agentzs_with_external_beside_it(cx: &mut TestAppContext) {
    let mut sheet = stats_sheet(cx, mac_answer(), false);
    let merged = merged(&mut sheet);
    assert_eq!(
        format::lead(StatsMetric::Cost, &merged.total.agentz),
        "$2.00"
    );
    assert_eq!(
        format::lead(StatsMetric::Cost, &merged.total.external),
        "$1.00"
    );
    let cx = &mut *sheet.cx;
    for selector in [
        "stats-total",
        "stats-total-external",
        "stats-agent-mock",
        "stats-agent-mock-external",
        "stats-agent-devin",
        "stats-totals",
        "stats-totals-external",
        "stats-chart",
        "stats-breakdown",
        "stats-foot",
    ] {
        assert!(drawn(cx, selector), "{selector} is drawn");
    }
    // Devin has no External.
    assert!(!drawn(cx, "stats-agent-devin-external"));
    assert!(!drawn(cx, "stats-empty"));

    assert_eq!(
        format::lead(StatsMetric::Tokens, &merged.total.agentz),
        "4.8K"
    );
    assert_eq!(
        format::other(StatsMetric::Tokens, &merged.total.agentz),
        "$2.00"
    );
    cx.update(|_, cx| {
        StatsView::update_filters(|filters| filters.metric = StatsMetric::Tokens, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| StatsView::filters(cx).metric),
        StatsMetric::Tokens
    );
    assert!(drawn(cx, "stats-total"));
}

/// The switch picks the breakdown, kept with the filters; External's rows come after
/// agentZ's ("Mock External" after the accounts).
#[gpui::test]
fn the_breakdown_switch_lists_external_last(cx: &mut TestAppContext) {
    let mut sheet = stats_sheet(cx, mac_answer(), false);
    let merged = merged(&mut sheet);
    let cx = &mut *sheet.cx;
    let rows = |breakdown, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let names = Names::new(&merged, cx);
            lines(breakdown, &merged, &names, cx)
                .into_iter()
                .map(|line| (line.name.to_string(), line.external))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        rows(StatsBreakdown::Model, cx),
        vec![
            ("opus".into(), false),
            ("swe-2".into(), false),
            ("opus".into(), true)
        ]
    );
    assert!(drawn(cx, "stats-row-2"));

    cx.update(|_, cx| {
        StatsView::update_filters(|filters| filters.breakdown = StatsBreakdown::Account, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        rows(StatsBreakdown::Account, cx),
        vec![
            ("Account 1".into(), false),
            ("Account 1".into(), false),
            ("Mock".into(), true)
        ]
    );
    assert!(drawn(cx, "stats-row-2"));
    assert!(!drawn(cx, "stats-row-3"));
    let kept = cx.update(|_, cx| StatsView::filters(cx));
    let written = serde_json::to_value(&kept).expect("filters serialize");
    let read: StatsFilters = serde_json::from_value(written).expect("filters deserialize");
    assert_eq!(read.breakdown, StatsBreakdown::Account);
}

/// A row opens its dialog over the sheet, and Escape closes the dialog, not the sheet. An
/// unpriced model's has Set price, which goes to the machines whose figures have it, and
/// the machines are asked again.
#[gpui::test]
fn a_row_opens_its_dialog_and_an_unpriced_model_sets_a_price(cx: &mut TestAppContext) {
    let sheet = stats_sheet(cx, mac_answer(), false);
    let (view, asked) = (sheet.view, sheet.asked);
    let cx = sheet.cx;
    let closed = Rc::new(RefCell::new(false));
    cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&view, move |_, event, _| match event {
            StatsViewEvent::Close => *closed.borrow_mut() = true,
        })
        .detach();
    });

    click(cx, "stats-row-0");
    assert!(drawn(cx, "stats-details"));
    // opus is priced.
    assert!(!drawn(cx, "stats-set-price"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!drawn(cx, "stats-details"));
    assert!(!*closed.borrow());

    click(cx, "stats-row-1");
    click(cx, "stats-set-price");
    assert!(drawn(cx, "stats-price-form"));
    view.update(cx, |view, cx| {
        let form = view
            .body
            .details
            .as_ref()
            .and_then(|details| details.price.as_ref())
            .expect("the form");
        let [input, output, _, _] = form.inputs.clone();
        input.update(cx, |input, cx| input.set_text("3", cx));
        output.update(cx, |output, cx| output.set_text("$15", cx));
    });
    let asks_before = asked.borrow().len();
    click(cx, "stats-price-save");
    let requests = asked.borrow();
    assert!(requests.iter().any(|request| *request
        == Request::SetModelPrice {
            model: "swe-2".into(),
            price: Some(ModelPrice::PerMillion {
                input: 3.,
                output: 15.,
                cache_read: None,
                cache_write: None,
            }),
        }));
    assert!(
        requests[asks_before..]
            .iter()
            .any(|request| matches!(request, Request::UsageStats(_)))
    );
    drop(requests);
    assert!(!drawn(cx, "stats-price-form"));
    assert!(drawn(cx, "stats-details"));
}

/// The agent menu ends in External's switches, with the folder each reads; turning one on
/// keeps it in the app's settings and asks the machines again with it.
#[gpui::test]
fn external_is_switched_on_in_the_agent_menu(cx: &mut TestAppContext) {
    let sheet = stats_sheet(cx, mac_answer(), false);
    let asked = sheet.asked;
    let cx = sheet.cx;
    click(cx, "stats-agents");
    assert!(drawn(cx, "stats-external-0"));
    assert!(!drawn(cx, "stats-external-1"));
    click(cx, "stats-external-0");
    let external = cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .external_usage
            .clone()
    });
    assert!(external.contains(&AgentId::new("mock")));
    assert!(matches!(
        asked.borrow().last(),
        Some(Request::UsageStats(query)) if query.external.contains(&AgentId::new("mock"))
    ));
}

/// Hovering a bar lists its period's agents.
#[gpui::test]
fn hovering_a_bar_lists_its_agents(cx: &mut TestAppContext) {
    let sheet = stats_sheet(cx, mac_answer(), false);
    let cx = sheet.cx;
    assert!(!drawn(cx, "stats-chart-hover"));
    let bar = cx.debug_bounds("stats-bar-1").expect("the bar");
    cx.simulate_mouse_move(bar.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert!(drawn(cx, "stats-chart-hover"));
}

/// A machine still scanning and one out of reach show in the partial line, which goes once
/// they're left out; an empty range says so in the table, not while a machine scans.
#[gpui::test]
fn the_partial_line_and_the_empty_state(cx: &mut TestAppContext) {
    let empty = UsageStats {
        buckets: Vec::new(),
        sessions: Vec::new(),
        ..mac_answer()
    };
    let sheet = stats_sheet(cx, empty, true);
    let cx = sheet.cx;
    assert!(drawn(cx, "stats-partial"));
    assert!(!drawn(cx, "stats-empty"));

    cx.update(|_, cx| {
        StatsView::update_filters(
            |filters| {
                filters.machines.set_shown(&DEVBOX, false);
                filters.machines.set_shown(&PROTON, false);
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(!drawn(cx, "stats-partial"));
    assert!(drawn(cx, "stats-empty"));
}
