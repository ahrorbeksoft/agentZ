//! Tests of the panel's Usage section and the picker's usage (`design/usage-panel`): the
//! selected model's pool, a model's own window, the rail tab's %, and a used-up window's ways
//! on.

use super::*;

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::accounts::{AccountStatus, LimitPool, LimitResets, StatusRead};

use crate::agent_view::agent_picker::PickerFor;
use crate::model_picker::TargetData;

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

/// The rail tab's % for the thread's account: its data as the picker reads it.
fn rail_usage(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Option<u8> {
    view.read_with(cx, |view, cx| {
        let targets = view.model_picker_targets(PickerFor::SentThread, cx);
        let target = targets.iter().find(|target| target.has_session)?;
        TargetData::read(target, &view.thread, &view.client, cx)
            .usage
            .map(|window| window.left_percent())
    })
}

/// Antigravity on Claude Opus spends the Claude and GPT models' pool, so the panel shows its
/// windows under the pool's chip, and the rail's tab its tightest (Weekly's 50%); on a Gemini
/// model it shows Gemini's, and the tab 34%. The picker groups the models under each pool's
/// heading.
#[gpui::test]
fn the_panel_shows_the_selected_models_pool(cx: &mut TestAppContext) {
    let now = SystemTime::now();
    let accounts = first_account(Some(read(antigravity_status(now), now)));
    let (view, cx) = open_with_usage(accounts, ANTIGRAVITY_MODELS, "claude-opus-4-6", cx);

    assert!(cx.debug_bounds("panel-usage-heading").is_some());
    assert!(cx.debug_bounds("panel-usage-pool").is_some());
    assert_left(0, 100., cx);
    assert_left(1, 50., cx);
    assert!(cx.debug_bounds("panel-usage-2-track").is_none());
    assert_eq!(rail_usage(&view, cx), Some(50));

    // The panel follows the model chip.
    select_model(&view, ANTIGRAVITY_MODELS, "gemini-3-pro", cx);
    assert_left(0, 78., cx);
    assert_left(1, 34., cx);
    assert_eq!(rail_usage(&view, cx), Some(34));
    // Each row has the tick where even spending would be.
    assert!(cx.debug_bounds("panel-usage-0-tick").is_some());

    click_on("who-answers", cx);
    let gemini = cx
        .debug_bounds("picker-pool-heading-0-Gemini Models")
        .expect("Gemini's heading");
    let others = cx
        .debug_bounds("picker-pool-heading-0-Claude and GPT models")
        .expect("the third-party models' heading");
    let gemini_row = cx
        .debug_bounds("picker-model-0-gemini-3-pro")
        .expect("Gemini 3 Pro");
    let opus_row = cx
        .debug_bounds("picker-model-0-claude-opus-4-6")
        .expect("Claude Opus 4.6");
    assert!(gemini.bottom() <= gemini_row.top());
    assert!(gemini_row.bottom() <= others.top());
    assert!(others.bottom() <= opus_row.top());
}

/// Claude's "Weekly · Fable" limits Fable alone: the panel shows it only while Fable is
/// selected, beside the shared windows, and the picker shows its % at the end of Fable's row.
/// Claude has one pool, so no headings and no chip.
#[gpui::test]
fn a_models_own_window_shows_only_on_that_model(cx: &mut TestAppContext) {
    let now = SystemTime::now();
    let status = AccountStatus {
        windows: vec![
            window("Session", 37., now),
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
    assert_eq!(rail_usage(&view, cx), Some(28));

    select_model(&view, CLAUDE_MODELS, "fable", cx);
    assert_left(2, 93., cx);
    assert_eq!(rail_usage(&view, cx), Some(28));

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-model-usage-0-fable").is_some());
    assert!(cx.debug_bounds("picker-model-usage-0-opus").is_none());
    assert!(
        cx.debug_bounds("picker-pool-heading-0-Gemini Models")
            .is_none()
    );
}

/// A used-up window says so with Use Reset, which asks first, and Switch Account, which opens
/// the picker of agents and accounts. Another account is named in one quiet line.
#[gpui::test]
fn a_used_up_window_offers_a_reset_and_another_account(cx: &mut TestAppContext) {
    let now = SystemTime::now();
    let status = AccountStatus {
        windows: vec![window("5-hour", 30., now), window("Weekly", 100., now)],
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
        account.status = Some(read(
            AccountStatus {
                windows: vec![window("Weekly", 39., now)],
                ..AccountStatus::default()
            },
            now,
        ));
    }
    let (view, cx) = open_with_usage(accounts.clone(), CLAUDE_MODELS, "opus", cx);
    let confirms: Rc<RefCell<usize>> = Rc::default();
    cx.update(|_, cx| {
        let confirms = confirms.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::Confirm(_) = event {
                *confirms.borrow_mut() += 1;
            }
        })
        .detach();
    });
    assert_left(1, 0., cx);
    assert!(cx.debug_bounds("panel-usage-used-up").is_some());
    assert!(cx.debug_bounds("panel-usage-others").is_some());

    click_on("panel-usage-use-reset", cx);
    assert_eq!(*confirms.borrow(), 1);

    click_on("panel-usage-switch-account", cx);
    assert!(cx.debug_bounds("model-picker").is_some());
    dismiss_menu(cx);

    // With room left, nothing to do.
    if let Some(account) = accounts.account_mut(AccountId(1))
        && let Some(read) = &mut account.status
    {
        read.status.windows[1].used_percent = 40.;
    }
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts.clone())].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-usage-used-up").is_none());

    // Logged out, the section says so, with Refresh on hover.
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.logged_in = Some(false);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-usage-0-track").is_none());
    assert!(cx.debug_bounds("panel-usage-unknown").is_some());
}

/// The redesigned UsagePopover (`design/model-picker-4`, topics 5 B & 6 A): multi-pool accounts
/// show segmented pool tabs with a red dot on any used-up pool, open on the active model's pool,
/// switch pools without closing, and single-pool accounts omit the tabs.
#[gpui::test]
fn usage_popover_uses_pool_tabs_and_two_line_rows(cx: &mut TestAppContext) {
    let now = SystemTime::now();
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
