//! Tests of the panel's Usage section and the Usage Popover (`design/usage-panel`,
//! `design/usage-panel-2` and `design/model-picker-4`): the selected model's pool, a model's
//! own window, a used-up window, the states with no windows, a window past its reset, the
//! hover's projection, and the pool-tabbed usage popover.

use super::*;

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::accounts::{AccountStatus, LimitPool, LimitResets, StatusRead};

const HOUR: Duration = Duration::from_secs(60 * 60);

fn window(label: &str, used_percent: f64, now: SystemTime) -> LimitWindow {
    LimitWindow {
        label: label.into(),
        used_percent,
        resets_at: Some(now + 3 * HOUR),
        length: Some(5 * HOUR),
    }
}

fn read(status: AccountStatus, now: SystemTime) -> StatusRead {
    StatusRead {
        status,
        read_at: now,
    }
}

/// Antigravity's two pools: Gemini's (78% and 34% left) and the third-party models' (100%
/// and 50% left).
fn antigravity_status(now: SystemTime) -> AccountStatus {
    AccountStatus {
        email: Some("personal@northwind.dev".into()),
        pool: Some("Gemini Models".into()),
        windows: vec![window("5-hour", 22., now), window("Weekly", 66., now)],
        other_pools: vec![LimitPool {
            label: "Claude and GPT models".into(),
            windows: vec![window("5-hour", 0., now), window("Weekly", 50., now)],
        }],
        ..AccountStatus::default()
    }
}

fn model_options(models: &[(&str, &str)], current: &str) -> Vec<acp::SessionConfigOption> {
    let choices: Vec<serde_json::Value> = models
        .iter()
        .map(|(value, name)| serde_json::json!({"value": value, "name": name}))
        .collect();
    serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": current, "options": choices},
    ]))
    .expect("options")
}

const ANTIGRAVITY_MODELS: &[(&str, &str)] = &[
    ("gemini-3-pro", "Gemini 3 Pro"),
    ("claude-opus-4-6", "Claude Opus 4.6"),
    ("gpt-oss-120b", "GPT-OSS 120B"),
];

const CLAUDE_MODELS: &[(&str, &str)] = &[("opus", "Opus 5.5"), ("fable", "Fable 5.2")];

/// A sent thread on the mock with `accounts`, its model `current` of `models`, its panel shown.
fn open_with_usage<'a>(
    accounts: AgentAccounts,
    models: &[(&str, &str)],
    current: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<AgentView>, &'a mut VisualTestContext) {
    let (view, cx) = open(2, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock")], cx));
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    select_model(&view, models, current, cx);
    (view, cx)
}

fn select_model(
    view: &Entity<AgentView>,
    models: &[(&str, &str)],
    current: &str,
    cx: &mut VisualTestContext,
) {
    let options = model_options(models, current);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.update_state_for_test(|state| state.config_options = options, cx);
    });
    cx.run_until_parked();
}

/// Asserts what's left of the window in the panel's row, from its fill's share of its track
/// (to a pixel's rounding).
fn assert_left(row: usize, left: f32, cx: &mut VisualTestContext) {
    let track = cx
        .debug_bounds(format!("panel-usage-{row}-track").leak())
        .unwrap_or_else(|| panic!("row {row}'s track"));
    let fill = cx
        .debug_bounds(format!("panel-usage-{row}-fill").leak())
        .map_or(0., |fill| fill.size.width / track.size.width);
    assert!(
        (fill * 100. - left).abs() <= 1.5,
        "row {row} shows {}% left, not {left}%",
        fill * 100.
    );
}

/// Antigravity on Claude Opus spends the Claude and GPT models' pool, so the panel shows its
/// windows under the pool's chip; on a Gemini model it shows Gemini's. The model picker itself
/// shows zero usage pool headings (`design/model-picker-5`).
#[gpui::test]
fn the_panel_shows_the_selected_models_pool(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    let accounts = first_account(Some(read(antigravity_status(now), now)));
    let (view, cx) = open_with_usage(accounts, ANTIGRAVITY_MODELS, "claude-opus-4-6", cx);

    assert!(cx.debug_bounds("panel-usage-heading").is_some());
    assert!(cx.debug_bounds("panel-usage-pool").is_some());
    assert_left(0, 100., cx);
    assert_left(1, 50., cx);
    assert!(cx.debug_bounds("panel-usage-2-track").is_none());

    // The panel follows the model chip.
    select_model(&view, ANTIGRAVITY_MODELS, "gemini-3-pro", cx);
    assert_left(0, 78., cx);
    assert_left(1, 34., cx);
    // Only the row that runs out before its reset has the mark where even spending would be.
    assert!(cx.debug_bounds("panel-usage-0-tick").is_none());
    assert!(cx.debug_bounds("panel-usage-1-tick").is_some());

    click_on("who-answers", cx);
    assert!(
        cx.debug_bounds("picker-pool-heading-0-Gemini Models")
            .is_none()
    );
    assert!(
        cx.debug_bounds("picker-pool-heading-0-Claude and GPT models")
            .is_none()
    );
    assert!(cx.debug_bounds("picker-model-0-gemini-3-pro").is_some());
    assert!(cx.debug_bounds("picker-model-0-claude-opus-4-6").is_some());
}

/// Claude's "Weekly · Fable" limits Fable alone: the panel shows it only while Fable is
/// selected, beside the shared windows. Claude has one pool, so no chip, and the model picker
/// shows zero per-model usage badges (`design/model-picker-5`).
#[gpui::test]
fn a_models_own_window_shows_only_on_that_model(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    let status = AccountStatus {
        windows: vec![
            window("5-hour", 37., now),
            window("Weekly", 72., now),
            window("Weekly · Fable", 7., now),
        ],
        ..AccountStatus::default()
    };
    let accounts = first_account(Some(read(status, now)));
    let (view, cx) = open_with_usage(accounts, CLAUDE_MODELS, "opus", cx);
    assert!(cx.debug_bounds("panel-usage-1-track").is_some());
    assert!(cx.debug_bounds("panel-usage-2-track").is_none());
    assert!(cx.debug_bounds("panel-usage-pool").is_none());

    select_model(&view, CLAUDE_MODELS, "fable", cx);
    assert_left(2, 93., cx);

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-model-usage-0-fable").is_none());
    assert!(cx.debug_bounds("picker-model-usage-0-opus").is_none());
    assert!(
        cx.debug_bounds("picker-pool-heading-0-Gemini Models")
            .is_none()
    );
}

/// A used-up window fades with no tick, its reset in red where the value goes; Use Reset and
/// Switch Account are the popover's and the picker's, not the panel's (`design/usage-panel-2`,
/// topic 3 A with the user's comment). Logged out, the section says so, with no Log In.
#[gpui::test]
fn a_used_up_window_fades_with_its_reset(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    let status = AccountStatus {
        windows: vec![window("5-hour", 60., now), window("Weekly", 100., now)],
        limit_resets: Some(LimitResets {
            available: 1,
            next_expires_at: None,
        }),
        ..AccountStatus::default()
    };
    let mut accounts = first_account(Some(read(status, now)));
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("ci-bot".into());
        account.logged_in = Some(true);
    }
    let (view, cx) = open_with_usage(accounts.clone(), CLAUDE_MODELS, "opus", cx);
    assert_left(1, 0., cx);
    assert!(cx.debug_bounds("panel-usage-1-track").is_some());
    assert!(cx.debug_bounds("panel-usage-1-tick").is_none());
    assert!(cx.debug_bounds("panel-usage-0-tick").is_some());
    assert!(cx.debug_bounds("panel-usage-1-value").is_some());
    assert!(cx.debug_bounds("panel-usage-use-reset").is_none());
    assert!(cx.debug_bounds("panel-usage-switch-account").is_none());
    assert!(cx.debug_bounds("panel-usage-used-up").is_none());

    // The card offers the reset.
    click_on("panel-usage-1", cx);
    assert!(cx.debug_bounds("limit-resets-gauge").is_some());
    dismiss_menu(cx);

    // Logged out, it says so, and that's all.
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.logged_in = Some(false);
    }
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-usage-0-track").is_none());
    assert!(cx.debug_bounds("panel-usage-unknown").is_some());
    assert!(cx.debug_bounds("panel-usage-retry").is_none());
}

/// Each state with no windows says what it is (`design/usage-panel-2`, topic 4 B): the first
/// read draws grey rows; a failed read says so with Retry, which reads again with the heading's
/// spinner turning till it fails or lands; an API key's login is quiet text.
#[gpui::test]
fn each_state_without_windows_says_what_it_is(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    let mut accounts = first_account(None);
    let (view, cx) = open_with_usage(accounts.clone(), CLAUDE_MODELS, "opus", cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let set = |accounts: &AgentAccounts, cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_accounts_for_test([(AgentId::new("mock"), accounts.clone())].into(), cx)
        });
        cx.run_until_parked();
    };
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            matches!(request, Request::RefreshUsage { .. }).then_some(Response::Ok)
        });
    });
    assert!(cx.debug_bounds("panel-usage-reading").is_some());
    assert!(cx.debug_bounds("panel-usage-unknown").is_none());

    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.read_error = Some("HTTP 500".into());
    }
    set(&accounts, cx);
    assert!(cx.debug_bounds("panel-usage-failed").is_some());
    assert!(cx.debug_bounds("panel-usage-spinner").is_none());
    click_on("panel-usage-retry", cx);
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::RefreshUsage { .. }))
    );
    assert!(cx.debug_bounds("panel-usage-spinner").is_some());
    // The server clears the error as it reads, then the read fails again.
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.read_error = None;
    }
    set(&accounts, cx);
    assert!(cx.debug_bounds("panel-usage-spinner").is_some());
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.read_error = Some("HTTP 500".into());
    }
    set(&accounts, cx);
    assert!(cx.debug_bounds("panel-usage-spinner").is_none());
    assert!(cx.debug_bounds("panel-usage-failed").is_some());

    // A read with windows shows them, though the last read's error lingers.
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.status = Some(read(
            AccountStatus {
                windows: vec![window("Weekly", 40., now)],
                ..AccountStatus::default()
            },
            now,
        ));
    }
    set(&accounts, cx);
    assert!(cx.debug_bounds("panel-usage-0-track").is_some());

    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.status = None;
        account.read_error = None;
        account.logs_in_with_key = true;
    }
    set(&accounts, cx);
    assert!(cx.debug_bounds("panel-usage-unknown").is_some());
    assert!(cx.debug_bounds("panel-usage-retry").is_none());
    assert!(cx.debug_bounds("panel-usage-reading").is_none());
}

/// Past its reset a row says "Resetting" across its bar, with no stale figure; the popover's
/// Refresh keeps the rows and turns its own ↻ and the heading's spinner till the read is in
/// (`design/usage-panel-2`, topic 7 A).
#[gpui::test]
fn past_its_reset_a_row_says_resetting_and_refresh_keeps_it(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    let mut past = window("Weekly", 96., now);
    past.resets_at = Some(now - Duration::from_secs(60));
    let mut accounts = first_account(Some(read(
        AccountStatus {
            windows: vec![window("5-hour", 37., now), past],
            ..AccountStatus::default()
        },
        now,
    )));
    let (view, cx) = open_with_usage(accounts.clone(), CLAUDE_MODELS, "opus", cx);
    assert!(cx.debug_bounds("panel-usage-1-resetting").is_some());
    assert!(cx.debug_bounds("panel-usage-1-track").is_none());
    let value = cx
        .debug_bounds("panel-usage-1-value")
        .expect("its value's cell");
    let shown = cx.debug_bounds("panel-usage-0-value").expect("a value");
    assert!(value.size.width < shown.size.width, "{value:?} {shown:?}");

    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::RefreshUsage { .. }).then_some(Response::Ok)
        })
    });
    click_on("panel-usage-0", cx);
    click_on("usage-gauge-refresh", cx);
    assert!(cx.debug_bounds("usage-gauge-refreshing").is_some());
    assert!(cx.debug_bounds("panel-usage-spinner").is_some());
    assert!(cx.debug_bounds("panel-usage-0-track").is_some());
    assert!(cx.debug_bounds("panel-usage-reading").is_none());

    // The read lands.
    if let Some(account) = accounts.account_mut(AccountId(1))
        && let Some(read) = &mut account.status
    {
        read.read_at = now + Duration::from_secs(1);
        read.status.windows[1].resets_at = Some(now + 168 * HOUR);
        read.status.windows[1].used_percent = 0.;
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-gauge-refreshing").is_none());
    assert!(cx.debug_bounds("usage-gauge-refresh").is_some());
    assert!(cx.debug_bounds("panel-usage-spinner").is_none());
    assert!(cx.debug_bounds("panel-usage-1-resetting").is_none());
    assert_left(1, 100., cx);
}

/// Hovering a row draws where spending at this rate lands by the reset on its bar, with a short
/// tooltip beside the panel, not over its rows (topic 5 D); a click opens the account's windows
/// beside the panel too, a row each with its reset lane (topic 6 C). The heading's mark starts
/// where the rows' labels do (topic 1 A).
#[gpui::test]
fn hovering_a_row_projects_its_pace_beside_the_panel(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    // Two hours into a 5-hour window, 72% used: it runs out before its reset.
    let accounts = first_account(Some(read(
        AccountStatus {
            plan: Some("Max".into()),
            windows: vec![window("5-hour", 72., now), window("Weekly", 10., now)],
            ..AccountStatus::default()
        },
        now,
    )));
    let (view, cx) = open_with_usage(accounts, CLAUDE_MODELS, "opus", cx);
    let mark = cx
        .debug_bounds("panel-usage-mark")
        .expect("the heading's mark");
    let label = cx
        .debug_bounds("panel-usage-0-label")
        .expect("a row's label");
    assert_eq!(mark.left(), label.left());
    assert!(cx.debug_bounds("panel-usage-0-projection").is_none());
    assert!(cx.debug_bounds("panel-usage-tooltip").is_none());

    let row = cx.debug_bounds("panel-usage-0").expect("the 5-hour row");
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let projection = cx
        .debug_bounds("panel-usage-0-projection")
        .expect("the hovered row's projection");
    let track = cx.debug_bounds("panel-usage-0-track").expect("its track");
    // It runs out, so the hatching covers all that's left.
    assert!(
        (projection.left() - track.left()).abs() < px(1.),
        "{projection:?} {track:?}"
    );
    assert!(cx.debug_bounds("panel-usage-1-projection").is_none());
    let panel = cx.debug_bounds("thread-inspector").expect("the panel");
    let tooltip = cx
        .debug_bounds("panel-usage-tooltip")
        .expect("the row's tooltip");
    assert!(tooltip.right() <= panel.left(), "{tooltip:?} {panel:?}");

    // Leaving the thread drops it, as the row goes with no word of the pointer's leaving.
    view.update(cx, |view, cx| {
        view.set_kept(true, cx);
        view.set_kept(false, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-usage-tooltip").is_none());
    cx.simulate_mouse_move(gpui::point(px(4.), px(400.)), None, gpui::Modifiers::none());
    cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-usage-tooltip").is_some());

    // Off the rows, it goes.
    cx.simulate_mouse_move(gpui::point(px(4.), px(400.)), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-usage-0-projection").is_none());
    assert!(cx.debug_bounds("panel-usage-tooltip").is_none());

    click_on("panel-usage-0", cx);
    let popover = cx
        .debug_bounds("usage-gauge-popover")
        .expect("the account's windows");
    assert!(popover.right() <= panel.left(), "{popover:?} {panel:?}");
    let rows = (
        cx.debug_bounds("limit-gauge-window-0").expect("a row"),
        cx.debug_bounds("limit-gauge-window-1").expect("a row"),
    );
    // Off pace, the 5-hour row has its note on a line under it.
    assert!(cx.debug_bounds("limit-gauge-pace-0").is_some());
    assert!(cx.debug_bounds("limit-gauge-pace-1").is_none());
    assert!(rows.1.top() - rows.0.top() > px(24.), "{rows:?}");
    assert!(cx.debug_bounds("limit-gauge-reset-0").is_some());
    assert!(cx.debug_bounds("limit-gauge-0-track").is_some());
}

/// The UsagePopover's pool tabs (`design/model-picker-4`, topic 5 B): multi-pool accounts show
/// segmented pool tabs with a red dot on any used-up pool, open on the active model's pool,
/// switch pools without closing, and single-pool accounts omit the tabs.
#[gpui::test]
fn usage_popover_uses_pool_tabs(cx: &mut TestAppContext) {
    let now = crate::clock::now();
    let mut status = antigravity_status(now);
    status.plan = Some("AI Pro".into());
    // Mark the second pool (Claude & GPT) used up so its tab carries the red dot.
    status.other_pools[0].windows = vec![window("Weekly", 100., now)];
    let accounts = first_account(Some(read(status, now)));
    let (view, cx) = open_with_usage(accounts, ANTIGRAVITY_MODELS, "claude-opus-4-6", cx);

    click_on("panel-usage-0", cx);
    assert!(cx.debug_bounds("usage-gauge-popover").is_some());
    assert!(cx.debug_bounds("usage-gauge-header").is_some());
    assert!(cx.debug_bounds("usage-gauge-plan").is_some());
    assert!(cx.debug_bounds("usage-gauge-footer").is_some());
    assert!(cx.debug_bounds("usage-gauge-pool-tabs").is_some());
    assert!(cx.debug_bounds("usage-gauge-pool-dot-0").is_none());
    assert!(cx.debug_bounds("usage-gauge-pool-dot-1").is_some());
    // Opens on Claude & GPT (pool 1), which has 1 window.
    assert!(cx.debug_bounds("limit-gauge-window-0").is_some());
    assert!(cx.debug_bounds("limit-gauge-window-1").is_none());

    // Switching to Gemini Models (pool 0) keeps the popover open and shows its 2 windows.
    click_on("usage-gauge-pool-tab-0", cx);
    assert!(cx.debug_bounds("usage-gauge-popover").is_some());
    assert!(cx.debug_bounds("limit-gauge-window-0").is_some());
    assert!(cx.debug_bounds("limit-gauge-window-1").is_some());
    dismiss_menu(cx);

    // Single-pool account omits the pool tab switcher.
    let single = first_account(Some(read(
        AccountStatus {
            email: Some("alex@example.com".into()),
            windows: vec![window("5-hour", 37., now), window("Weekly", 72., now)],
            ..AccountStatus::default()
        },
        now,
    )));
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), single)].into(), cx)
    });
    select_model(&view, CLAUDE_MODELS, "opus", cx);
    click_on("panel-usage-0", cx);
    assert!(cx.debug_bounds("usage-gauge-popover").is_some());
    assert!(cx.debug_bounds("usage-gauge-pool-tabs").is_none());
    assert!(cx.debug_bounds("limit-gauge-window-0").is_some());
    assert!(cx.debug_bounds("limit-gauge-window-1").is_some());
}
