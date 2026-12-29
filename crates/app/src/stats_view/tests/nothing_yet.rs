//! Activity & Cost before there's been any usage, and the empty ranges that keep the page.

use agentz_protocol::usage_stats::UsageRange;

use super::*;
use crate::usage_stats::{MachineState, MachineStats, UsageStatsStore};

const MESSAGE: &str = "empty-page-title-No usage yet";

fn nothing() -> UsageStats {
    UsageStats {
        buckets: Vec::new(),
        sessions: Vec::new(),
        ..mac_answer()
    }
}

/// The sheet on its past 24 hours, on This Mac alone, which answers for them with nothing and
/// for the longer ranges with `longest`, or not at all without one.
fn past_day(longest: Option<UsageStats>, cx: &mut TestAppContext) -> Sheet<'_> {
    let asked = Rc::new(RefCell::new(Vec::new()));
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![listing("mock", "Mock")],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
        let asked = asked.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.add_capability_for_test(CAPABILITY_USAGE_STATS);
            client.hold_unanswered_for_test();
            client.answer_for_test(move |request| {
                asked.borrow_mut().push(request.clone());
                match request {
                    Request::UsageStats(query) => match query.range {
                        UsageRange::Hours(_) => Some(Response::UsageStats(nothing())),
                        _ => longest.clone().map(Response::UsageStats),
                    },
                    _ => None,
                }
            });
        });
        crate::machines::init_for_test(vec![client], cx);
        StatsView::update_filters(|filters| filters.range = StatsRange::Day, cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| StatsView::new(cx));
    cx.simulate_resize(gpui::size(px(980.), px(1600.)));
    cx.run_until_parked();
    Sheet { view, cx, asked }
}

/// How often This Mac was asked for the longest range.
fn asked_longest(sheet: &Sheet) -> usize {
    sheet
        .asked
        .borrow()
        .iter()
        .filter(|request| {
            matches!(request, Request::UsageStats(query)
                if matches!(query.range, UsageRange::Days { .. }))
        })
        .count()
}

/// With no usage in 24 hours nor in 90 days, a message stands in place of the toolbar and the
/// page. Its New Thread asks for one; its other button includes the work outside agentZ, whose
/// switch then stays over the message to turn it off again, and Escape still closes the sheet.
#[gpui::test]
fn no_usage_at_all_is_a_message(cx: &mut TestAppContext) {
    let sheet = past_day(Some(nothing()), cx);
    assert_eq!(asked_longest(&sheet), 1);
    let (view, cx) = (sheet.view, sheet.cx);
    assert!(drawn(cx, MESSAGE));
    for part in ["stats-toolbar", "stats-tiles", "stats-foot"] {
        assert!(!drawn(cx, part), "{part}");
    }
    let events: Rc<RefCell<Vec<&'static str>>> = Rc::default();
    cx.update(|window, cx| {
        let events = events.clone();
        cx.subscribe(&view, move |_, event, _| {
            events.borrow_mut().push(match event {
                StatsViewEvent::Close => "close",
                StatsViewEvent::OpenUsage => "usage",
                StatsViewEvent::NewThread => "new thread",
            })
        })
        .detach();
        window.focus(&view.focus_handle(cx), cx);
    });
    click(cx, "stats-new-thread");
    assert_eq!(*events.borrow(), ["new thread"]);

    // Tab goes round its two buttons.
    let has_keys = |button: usize, cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, _| {
            view.button_focus[button].is_focused(window)
        })
    };
    cx.update(|window, cx| window.focus(&view.focus_handle(cx), cx));
    cx.simulate_keystrokes("tab");
    assert!(has_keys(0, cx));
    cx.simulate_keystrokes("tab");
    assert!(has_keys(1, cx));
    cx.simulate_keystrokes("tab");
    assert!(has_keys(0, cx));

    click(cx, "stats-include-external");
    assert!(cx.update(|_, cx| StatsView::filters(cx).include_external));
    assert!(drawn(cx, MESSAGE));
    assert!(drawn(
        cx,
        "empty-page-words-Costs and tokens show here once an agent has worked."
    ));
    assert!(drawn(cx, "stats-external"));
    assert!(!drawn(cx, "stats-include-external"));
    assert!(!drawn(cx, "stats-tiles"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(*events.borrow(), ["new thread", "close"]);
}

/// 24 hours with nothing keep the page while the 90 days have some, asked for only once.
#[gpui::test]
fn an_empty_day_with_older_usage_keeps_the_page(cx: &mut TestAppContext) {
    let sheet = past_day(Some(mac_answer()), cx);
    assert!(!drawn(sheet.cx, MESSAGE));
    for part in ["stats-toolbar", "stats-tiles", "stats-empty"] {
        assert!(drawn(sheet.cx, part), "{part}");
    }
    sheet.cx.update(|_, cx| {
        StatsView::update_filters(|filters| filters.metric = StatsMetric::Tokens, cx)
    });
    sheet.cx.run_until_parked();
    assert_eq!(asked_longest(&sheet), 1);
}

/// Until the 90 days are in, it isn't known: the page stays, not yet saying it's empty.
#[gpui::test]
fn the_page_waits_for_the_longest_range(cx: &mut TestAppContext) {
    let sheet = past_day(None, cx);
    let cx = sheet.cx;
    assert!(!drawn(cx, MESSAGE));
    assert!(drawn(cx, "stats-tiles"));
    assert!(!drawn(cx, "stats-empty"));
    assert!(
        sheet
            .view
            .read_with(cx, |view, cx| view.body.is_refreshing(cx))
    );
}

/// An agent left out in the menu may be the one that worked, so the page and its menu stay.
#[gpui::test]
fn leaving_an_agent_out_keeps_the_page(cx: &mut TestAppContext) {
    let sheet = past_day(Some(nothing()), cx);
    let cx = sheet.cx;
    assert!(drawn(cx, MESSAGE));
    cx.update(|_, cx| {
        StatsView::update_filters(
            |filters| filters.agents.set_shown(&AgentId::new("mock"), false),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(!drawn(cx, MESSAGE));
    assert!(drawn(cx, "stats-agents"));
    assert!(drawn(cx, "stats-empty"));
}

/// Cache hit and Cache savings are green only for what the cache saved.
#[test]
fn cache_figures_are_muted_with_nothing_saved() {
    use super::super::figures::cache_colors;
    let mut figures = crate::usage_stats::Figures::default();
    assert_eq!(cache_colors(&figures), (Color::Muted, Color::Muted));
    // Written "$0.00".
    figures.cache_savings_usd = 0.004;
    assert_eq!(cache_colors(&figures), (Color::Muted, Color::Muted));
    figures.cache_savings_usd = 1.5;
    figures.tokens.cache_read = 10;
    assert_eq!(cache_colors(&figures), (Color::Success, Color::Success));
}

/// A machine that can't be reached holds the message back only while the menu shows it.
#[gpui::test]
fn a_machine_left_out_that_cant_answer_isnt_waited_for(cx: &mut TestAppContext) {
    let store = cx.update(UsageStatsStore::new);
    store.update(cx, |store, _| {
        let stats = |machine, state, answer| MachineStats {
            machine,
            state,
            answer,
        };
        store.set_machines_for_test(vec![
            stats(MachineId::Local, MachineState::Answered, Some(nothing())),
            stats(MachineId::Remote(1), MachineState::CantBeReached, None),
        ]);
        assert!(!store.has_no_usage(false, |_| true));
        assert!(store.has_no_usage(false, |machine| *machine == MachineId::Local));
    });
}
