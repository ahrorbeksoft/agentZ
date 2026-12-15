//! Tests of the model chip and cascading picker: effort keys, the cascade, search,
//! favorites across agents, starring and dragging, and the settings rows.

use super::*;

mod fusion;
mod reads;
mod tabs;

use std::cell::RefCell;
use std::rc::Rc;

fn model_options(
    models: &[(&str, &str)],
    current: &str,
    with_settings: bool,
) -> Vec<acp::SessionConfigOption> {
    let choices: Vec<serde_json::Value> = models
        .iter()
        .map(|(value, name)| serde_json::json!({"value": value, "name": name}))
        .collect();
    let mut options = vec![
        serde_json::json!({"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": current, "options": choices}),
        serde_json::json!({"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
         "currentValue": "medium",
         "options": [{"value": "low", "name": "Low"},
                     {"value": "medium", "name": "Medium"},
                     {"value": "high", "name": "High"}]}),
    ];
    if with_settings {
        options.push(
            serde_json::json!({"id": "mode", "name": "Mode", "category": "mode",
         "type": "select", "currentValue": "yolo",
         "options": [{"value": "yolo", "name": "YOLO", "description": "Run tools without asking"},
                     {"value": "plan", "name": "Plan", "description": "Draft a plan first"},
                     {"value": "ask", "name": "Ask", "description": "Confirm edits"}]}),
        );
        options.push(
            serde_json::json!({"id": "fast", "name": "Fast mode", "category": "speed",
         "type": "boolean", "currentValue": false}),
        );
        options.push(serde_json::json!({"id": "ultracode", "name": "Ultracode",
         "category": "model_config", "type": "boolean", "currentValue": false}));
    }
    serde_json::from_value(serde_json::Value::Array(options)).expect("options")
}

pub(super) fn mock_models(current: &str, with_settings: bool) -> Vec<acp::SessionConfigOption> {
    model_options(
        &[
            ("opus", "Opus 5.5"),
            ("sonnet", "Sonnet 4.6"),
            ("haiku", "Haiku 4.5"),
        ],
        current,
        with_settings,
    )
}

fn codex_models() -> Vec<acp::SessionConfigOption> {
    model_options(
        &[("gpt-5", "GPT 5"), ("café-ultra", "Café Ultra")],
        "gpt-5",
        true,
    )
}

/// Installs Mock and Codex, each with one account; Codex's account knows its models.
pub(super) fn install_picker_agents(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Entity<ServerClient> {
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("codex", "Codex")], cx));
    let mut codex_accounts = first_account(None);
    if let Some(account) = codex_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = codex_models();
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), first_account(None)),
                (AgentId::new("codex"), codex_accounts),
            ]
            .into(),
            cx,
        )
    });
    cx.run_until_parked();
    client
}

pub(super) fn offer_models(
    view: &Entity<AgentView>,
    options: Vec<acp::SessionConfigOption>,
    cx: &mut VisualTestContext,
) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.update_state_for_test(|state| state.config_options = options, cx);
    });
    cx.run_until_parked();
}

fn hover(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
}

fn click_selector(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn record_switch_requests(
    client: &Entity<ServerClient>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<Request>>> {
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let recorded = requests.clone();
        client.answer_for_test(move |request| {
            recorded.borrow_mut().push(request.clone());
            matches!(request, Request::SwitchAgent { .. }).then_some(Response::Ok)
        })
    });
    requests
}

pub(super) fn config_values_sent(
    client: &Entity<ServerClient>,
    config_id: &str,
    cx: &mut VisualTestContext,
) -> Vec<String> {
    sent(client, cx)
        .into_iter()
        .filter_map(|request| match request {
            Request::SetConfigOption {
                config_id: id,
                value,
                ..
            } if &*id.0 == config_id => value.as_value_id().map(|value| value.0.to_string()),
            _ => None,
        })
        .collect()
}

fn global_favorites(cx: &mut VisualTestContext) -> Vec<agentz_protocol::models::FavoriteModel> {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .favorite_models
            .clone()
    })
}

fn set_global_favorites(
    favorites: Vec<agentz_protocol::models::FavoriteModel>,
    cx: &mut VisualTestContext,
) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.favorite_models = favorites, cx)
        })
    });
    cx.run_until_parked();
}

/// t3code's Increase and Decrease Effort: Ctrl-' and Ctrl-" step through the levels the
/// agent offers, wrapping around at either end, as its picker sets them.
#[gpui::test]
fn effort_keys_step_through_the_agents_levels(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let offer = |current: &str, cx: &mut VisualTestContext| {
        let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
            {"id": "effort", "name": "Effort", "category": "thought_level",
             "type": "select", "currentValue": current,
             "options": [{"value": "low", "name": "Low"},
                         {"value": "medium", "name": "Medium"},
                         {"value": "high", "name": "High"}]},
        ]))
        .expect("options");
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.config_options = options, cx)
        });
        cx.run_until_parked();
    };
    let last_set = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .into_iter()
            .rev()
            .find_map(|request| match request {
                Request::SetConfigOption {
                    config_id, value, ..
                } if &*config_id.0 == "effort" => {
                    value.as_value_id().map(|value| value.0.to_string())
                }
                _ => None,
            })
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx)
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    offer("medium", cx);
    cx.simulate_keystrokes("ctrl-'");
    assert_eq!(last_set(cx).as_deref(), Some("high"));
    cx.simulate_keystrokes("ctrl-\"");
    assert_eq!(last_set(cx).as_deref(), Some("low"));
    offer("high", cx);
    cx.simulate_keystrokes("ctrl-'");
    assert_eq!(last_set(cx).as_deref(), Some("low"));
    offer("low", cx);
    cx.simulate_keystrokes("ctrl-\"");
    assert_eq!(last_set(cx).as_deref(), Some("high"));
}

/// Opening the picker shows one fixed-size 496 × 316 px 3-column card (`design/model-picker-5`,
/// sized by `design/model-picker-6`): left 40 px icon rail with Favorites + targets + bottom ⚙
/// Manage button, middle search & scrollable models, and right 176 px docked column with
/// Thinking/Effort radios, single canonical Mode row + side flyout, Speed row + side flyout,
/// and inline Ultracode switch, each on one 28 px line.
#[gpui::test]
fn three_column_picker_keeps_fixed_size_and_exposes_effort_mode_and_settings(
    cx: &mut TestAppContext,
) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", true), cx);

    click_on("who-answers", cx);
    let card = cx.debug_bounds("model-picker").expect("the 3-column card");
    assert_eq!(card.size.width, px(496.));
    assert_eq!(card.size.height, px(316.));

    let rail = cx.debug_bounds("model-picker-rail").expect("the left rail");
    assert_eq!(rail.size.width, px(40.));
    let right_col = cx
        .debug_bounds("model-picker-right-col")
        .expect("the docked right column");
    assert_eq!(right_col.size.width, px(176.));
    assert!(cx.debug_bounds("picker-tab-favorites").is_some());
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-codex-1").is_some());
    let models = cx
        .debug_bounds("picker-models-0")
        .expect("current agent's models open immediately");
    assert!(models.left() >= rail.right() - px(1.));
    assert!(models.right() <= right_col.left() + px(1.));
    assert!(right_col.right() <= card.right() + px(1.));
    let search = cx
        .debug_bounds("model-picker-search")
        .expect("search is at the top of the middle column");
    assert!(search.left() >= rail.right() - px(1.) && search.bottom() <= models.top() + px(1.));
    assert!(cx.debug_bounds("picker-model-0-opus").is_some());
    assert!(cx.debug_bounds("picker-model-0-sonnet").is_some());

    // Manage gear sits pinned at the bottom of the left rail; no footer bar exists.
    let manage = cx
        .debug_bounds("picker-manage-0")
        .expect("Manage gear at bottom of left rail");
    assert!(rail.contains(&manage.center()));
    assert!(cx.debug_bounds("picker-footer").is_none());

    // Right column holds Effort radios, single Mode row, Speed row, and Ultracode switch.
    let effort = cx
        .debug_bounds("picker-setting-0-effort")
        .expect("Effort vertical radio list");
    let mode = cx
        .debug_bounds("picker-mode-0")
        .expect("Single canonical Mode row");
    let speed = cx.debug_bounds("picker-setting-0-fast").expect("Speed row");
    let ultracode = cx
        .debug_bounds("picker-setting-0-ultracode")
        .expect("Ultracode inline switch row");
    assert!(right_col.contains(&effort.center()));
    assert!(effort.bottom() <= mode.top() + px(1.));
    assert!(mode.bottom() <= speed.top() + px(1.));
    assert!(speed.bottom() <= ultracode.top() + px(1.));
    // Mode, Speed and switch rows are one line, as tall as the Effort and model rows.
    let effort_row = cx
        .debug_bounds("picker-setting-choice-0")
        .expect("an Effort row");
    let model_row = cx.debug_bounds("picker-model-0-opus").expect("a model row");
    for row in [effort_row, mode, speed, ultracode, model_row] {
        assert_eq!(row.size.height, px(28.), "{row:?}");
    }
    // Mode and Speed name themselves in a 22 px heading above their row, so a long value has
    // the whole row (`design/model-picker-7`, topic 1 D).
    for (heading, row) in [
        ("picker-mode-0-heading", mode),
        ("picker-setting-0-fast-heading", speed),
    ] {
        let heading = cx.debug_bounds(heading).expect("a heading");
        assert_eq!(heading.size.height, px(22.), "{heading:?}");
        assert!(
            (heading.bottom() - row.top()).abs() <= px(1.),
            "{heading:?} over {row:?}"
        );
    }

    // One click on an Effort radio row switches effort immediately without closing the picker.
    assert!(cx.debug_bounds("picker-setting-choice-0").is_some());
    click_selector("picker-setting-choice-2", cx);
    assert!(cx.debug_bounds("model-picker").is_some());
    assert_eq!(config_values_sent(&client, "effort", cx), ["high"]);

    // Clicking Mode opens the side flyout; choosing Plan sets mode and closes only the flyout.
    click_selector("picker-mode-0", cx);
    let mode_flyout = cx.debug_bounds("picker-flyout").expect("the Mode flyout");
    // 216 px wide, its 10 px descriptions on tight lines (round 7, topic 2 A).
    assert_eq!(mode_flyout.size.width, px(216.));
    let choice = cx
        .debug_bounds("picker-mode-choice-0")
        .expect("a mode choice");
    assert!(choice.size.height < px(44.), "{choice:?}");
    click_selector("picker-mode-choice-1", cx);
    assert!(cx.debug_bounds("picker-flyout").is_none());
    assert!(cx.debug_bounds("model-picker").is_some());
    assert_eq!(config_values_sent(&client, "mode", cx), ["plan"]);

    // Clicking Speed opens its flyout; choosing Fast turns Fast mode on without closing picker.
    click_selector("picker-setting-0-fast", cx);
    let speed_flyout = cx.debug_bounds("picker-flyout").expect("the Speed flyout");
    // Each flyout sits beside the row it came from, its top a few pixels over the row's.
    for (flyout, row) in [(mode_flyout, mode), (speed_flyout, speed)] {
        assert!(flyout.left() >= row.right(), "{flyout:?} beside {row:?}");
        assert!(
            (flyout.top() - row.top()).abs() <= px(8.),
            "{flyout:?} beside {row:?}"
        );
    }
    click_selector("picker-fast-on", cx);
    assert!(cx.debug_bounds("picker-flyout").is_none());
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::SetConfigOption {
            config_id,
            value: acp::SessionConfigOptionValue::Boolean { value: true },
            ..
        } if &*config_id.0 == "fast"
    )));

    // Hovering another rail tab never steals the active tab; clicking switches tabs and keeps
    // the exact 496 × 316 px card size.
    hover("picker-target-codex-1", cx);
    assert!(cx.debug_bounds("picker-models-0").is_some());
    assert!(cx.debug_bounds("picker-models-1").is_none());

    click_selector("picker-target-codex-1", cx);
    assert!(cx.debug_bounds("picker-models-1").is_some());
    assert!(cx.debug_bounds("picker-models-0").is_none());
    assert_eq!(
        cx.debug_bounds("model-picker").expect("card").size,
        gpui::size(px(496.), px(316.))
    );

    // Favorites keeps the exact 496 × 316 px card size and keeps the active model's right column.
    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            None,
            "opus",
        )],
        cx,
    );
    click_selector("picker-tab-favorites", cx);
    assert!(cx.debug_bounds("picker-favorite-0").is_some());
    assert!(cx.debug_bounds("picker-models-1").is_none());
    assert!(cx.debug_bounds("picker-setting-0-effort").is_some());
    assert!(cx.debug_bounds("picker-mode-0").is_some());
    assert_eq!(
        cx.debug_bounds("model-picker").expect("card").size,
        gpui::size(px(496.), px(316.))
    );
}

/// Models without Effort levels show a calm "No effort levels" row above Mode while keeping
/// the exact 496 × 316 px card dimensions (`design/model-picker-5`, topic 3 A).
#[gpui::test]
fn non_effort_model_shows_no_effort_levels_and_keeps_fixed_card_size(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_picker_agents(&view, cx);
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "haiku",
         "options": [{"value": "haiku", "name": "Haiku 5.5"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "yolo",
         "options": [{"value": "yolo", "name": "YOLO"}, {"value": "plan", "name": "Plan"}]},
    ]))
    .expect("options");
    offer_models(&view, options, cx);

    click_on("who-answers", cx);
    assert_eq!(
        cx.debug_bounds("model-picker").expect("card").size,
        gpui::size(px(496.), px(316.))
    );
    let no_effort = cx
        .debug_bounds("picker-no-effort")
        .expect("No effort levels row");
    let mode = cx.debug_bounds("picker-mode-0").expect("Mode row");
    assert!(no_effort.bottom() <= mode.top() + px(1.));
}

/// The whole card scales with the app's text size (`design/model-picker-6`, topic 6 B): every
/// size is in rems, so at 16 px text it's 567 × 361 px and at 12 px 425 × 271 px, in the same
/// proportion as at 14 px, its rows included.
#[gpui::test]
fn the_picker_scales_with_the_text_size(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", true), cx);
    click_on("who-answers", cx);

    // The window's rem follows the text size (`text_size::apply`).
    for (text_size, width, height) in [(16., 567., 361.), (12., 425., 271.), (14., 496., 316.)] {
        cx.update(|window, _| {
            window.set_rem_size(px(16. * text_size / 14.));
            window.refresh();
        });
        cx.run_until_parked();
        let scale = text_size / 14.;
        let card = cx.debug_bounds("model-picker").expect("the card");
        assert!(
            (f32::from(card.size.width) - width).abs() < 1.
                && (f32::from(card.size.height) - height).abs() < 1.,
            "{text_size} px text: {:?}",
            card.size
        );
        for row in [
            "picker-model-0-opus",
            "picker-setting-choice-0",
            "picker-mode-0",
        ] {
            let bounds = cx.debug_bounds(row).expect("the row");
            assert!(
                (f32::from(bounds.size.height) - 28. * scale).abs() < 0.5,
                "{text_size} px text, {row}: {bounds:?}"
            );
        }
    }
}

/// The picker reads every target's models once as it opens, and again only when the
/// thread's options, the accounts or the favorites change: not as the thread streams or the
/// machine's client notifies, nor as the selection moves or the rail is hovered.
#[gpui::test]
fn the_picker_reads_its_data_again_only_when_it_changes(cx: &mut TestAppContext) {
    use crate::model_picker::rebuilds_for_test;

    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", true), cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());

    click_on("who-answers", cx);
    let opened = rebuilds_for_test();
    cx.simulate_keystrokes("down down up");
    hover("picker-target-codex-1", cx);
    thread.update(cx, |thread, cx| {
        thread.push_entry_for_test(Entry::AgentMessage("Working on it".into()), cx)
    });
    client.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_some());
    assert_eq!(rebuilds_for_test(), opened);

    // The thread's session offers another model: it's listed, as the current one.
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.config_options = model_options(
                    &[
                        ("opus", "Opus 5.5"),
                        ("sonnet", "Sonnet 4.6"),
                        ("fable", "Fable 5.2"),
                    ],
                    "fable",
                    true,
                )
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(rebuilds_for_test(), opened + 1);
    assert!(cx.debug_bounds("picker-model-0-fable").is_some());

    // A new favorite resolves against what was read.
    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            None,
            "fable",
        )],
        cx,
    );
    assert_eq!(rebuilds_for_test(), opened + 2);
    click_selector("picker-tab-favorites", cx);
    assert!(cx.debug_bounds("picker-favorite-0").is_some());

    // Codex's account learns another model.
    let mut codex_accounts = first_account(None);
    if let Some(account) = codex_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options =
            model_options(&[("gpt-5", "GPT 5"), ("gpt-6", "GPT 6")], "gpt-5", false);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), first_account(None)),
                (AgentId::new("codex"), codex_accounts),
            ]
            .into(),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(rebuilds_for_test(), opened + 3);
    click_selector("picker-target-codex-1", cx);
    assert!(cx.debug_bounds("picker-model-1-gpt-6").is_some());
}

/// A switch in another target's menu is written to that account's last choices, since the
/// target has no session here; its next session starts with it.
#[gpui::test]
fn another_targets_switch_becomes_its_accounts_last_choice(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", true), cx);

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    click_selector("picker-setting-1-ultracode", cx);

    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::UpdateAgentSettings {
            agent_id,
            account: Some(AccountId(1)),
            change: agentz_protocol::AgentSettingsChange::SetLastConfigOption {
                config_id,
                value: Some(acp::SessionConfigOptionValue::Boolean { value: true }),
            },
        } if agent_id == &AgentId::new("codex") && config_id == "ultracode"
    )));
    assert!(cx.debug_bounds("model-picker").is_some());
}

/// ⌥⌘/ opens the unified picker on the current agent; ↑/↓ step through its models, ←/→ step
/// through the left-rail tabs, Enter picks the highlighted model and leaves the picker open,
/// and Escape dismisses it.
#[gpui::test]
fn keys_navigate_tabs_and_pick_models(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    cx.simulate_keystrokes("secondary-alt-/");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(cx.debug_bounds("picker-models-0").is_some());
    // Current model is Sonnet (index 1); ↑ moves to Opus (index 0) and Enter picks it.
    cx.simulate_keystrokes("up enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_some());
    assert_eq!(config_values_sent(&client, "model", cx), ["opus"]);

    // → moves to Codex's tab, ← back to Mock's tab, Escape closes.
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-models-1").is_some());
    cx.simulate_keystrokes("left");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-models-0").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
}

/// A click on a model picks it and leaves the picker open, on this agent or another, as
/// t3code's does; only a click outside closes it.
#[gpui::test]
fn clicking_a_model_keeps_the_picker_open(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_switch_requests(&client, cx);

    click_on("who-answers", cx);
    click_selector("picker-model-0-opus", cx);
    assert!(cx.debug_bounds("model-picker").is_some());
    assert_eq!(config_values_sent(&client, "model", cx), ["opus"]);

    click_selector("picker-target-codex-1", cx);
    click_selector("picker-model-1-gpt-5", cx);
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::SwitchAgent { agent_id, .. } if agent_id == &AgentId::new("codex")
    )));

    let card = cx.debug_bounds("model-picker").expect("the picker");
    cx.simulate_click(
        card.origin - gpui::point(px(8.), px(8.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
}

/// A model of another agent is only a pick: while the thread's switch to it is on its way, and
/// the thread offers its own agent alone, the rail keeps every tab and the one open.
#[gpui::test]
fn picking_another_agents_model_keeps_its_tab_open(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let recorded = requests.clone();
        client.hold_unanswered_for_test();
        client.answer_for_test(move |request| {
            recorded.borrow_mut().push(request.clone());
            None
        })
    });

    click_on("who-answers", cx);
    click_selector("picker-target-codex-1", cx);
    click_selector("picker-model-1-gpt-5", cx);
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::SwitchAgent { agent_id, .. } if agent_id == &AgentId::new("codex")
    )));
    assert!(view.read_with(cx, |view, _| view.switching_agent.is_some()));
    // The server's state comes in meanwhile, as it does all the time.
    let store = view.read_with(cx, |view, _| view.store.clone());
    store.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-models-1").is_some());
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-codex-1").is_some());
}

/// In a new thread whose session has opened, a model of its own agent goes to that session:
/// the draft isn't made again.
#[gpui::test]
fn a_drafts_own_model_is_only_a_model(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    let client = install_picker_agents(&view, cx);
    let store = view.read_with(cx, |view, _| view.store.clone());
    let mut on_first = snapshot(Some("Fix the login"));
    on_first.threads[0].account = Some(AccountId(1));
    store.update(cx, |store, cx| store.set_snapshot(on_first, cx));
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.config_options = mock_models("sonnet", false),
            cx,
        )
    });
    cx.run_until_parked();
    let requests = record_switch_requests(&client, cx);

    click_on("who-answers", cx);
    click_selector("picker-model-0-opus", cx);
    assert_eq!(config_values_sent(&client, "model", cx), ["opus"]);
    assert!(
        !requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::CreateThread { .. }))
    );
    assert!(cx.debug_bounds("model-picker").is_some());
}

/// Opening another agent's tab starts that agent once, logged in on its account, with no
/// prompt, so the server learns the models it offers now; the tab shows the last ones until
/// then. The thread's own agent, whose session reports its own, isn't started.
#[gpui::test]
fn opening_another_agents_tab_reads_its_models_again(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests: Rc<RefCell<Vec<Request>>> = Rc::default();
    client.update(cx, |client, _| {
        let recorded = requests.clone();
        client.hold_unanswered_for_test();
        client.answer_for_test(move |request| {
            recorded.borrow_mut().push(request.clone());
            None
        })
    });
    let started = |requests: &RefCell<Vec<Request>>| {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                Request::OpenLoginSession { agent_id, account } => {
                    Some((agent_id.0.to_string(), *account))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    click_on("who-answers", cx);
    assert!(started(&requests).is_empty());
    click_selector("picker-target-codex-1", cx);
    // The last offer shows while the agent starts.
    assert!(cx.debug_bounds("picker-model-1-gpt-5").is_some());
    click_selector("picker-target-mock-1", cx);
    click_selector("picker-target-codex-1", cx);
    assert_eq!(
        started(&requests),
        vec![("codex".to_string(), Some(AccountId(1)))]
    );
}

/// While the agent starts, the picker shows the models the account's last session offered,
/// rather than waiting on the new session's.
#[gpui::test]
fn the_picker_shows_the_accounts_models_while_the_session_starts(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock")], cx));
    let mut mock_accounts = first_account(None);
    if let Some(account) = mock_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = mock_models("haiku", false);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), mock_accounts)].into(), cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.set_status_for_test(ConnectionStatus::Connecting, cx);
    });
    cx.run_until_parked();

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-model-0-haiku").is_some());
    assert!(cx.debug_bounds("picker-model-0-opus").is_some());
}

/// Typing in the search field searches across every agent and account at once
/// (`design/model-picker-3`, topic 5 A), even while another agent's tab is open; Escape
/// clears search first, and Enter picks the top match on its agent, leaving the picker open.
#[gpui::test]
fn search_filters_across_all_agents_and_accounts(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let requests = record_switch_requests(&client, cx);

    click_on("who-answers", cx);
    // Opens on Mock (target 0), yet typing "cafe" finds Codex's "Café Ultra" (target 1).
    assert!(cx.debug_bounds("picker-models-0").is_some());
    cx.simulate_input("cafe");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-model-1-café-ultra").is_some());
    assert!(cx.debug_bounds("picker-model-0-sonnet").is_none());
    assert!(cx.debug_bounds("picker-model-1-gpt-5").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::SwitchAgent {
            agent_id,
            account: AccountChoice::Account(AccountId(1)),
            config_options,
            ..
        } if agent_id == &AgentId::new("codex")
            && config_options == &vec![("model".to_string(), "café-ultra".to_string())]
    )));
}

/// Multi-account target rows display only the account name (keeping the full "Agent · Account"
/// for tooltips), and the models menu caps its width for long model names.
#[test]
fn multi_account_target_row_label_omits_agent_prefix() {
    let single = crate::model_picker::PickerTarget {
        agent_id: AgentId::new("claude"),
        account: Some(AccountId(1)),
        agent_name: "Claude Agent".into(),
        account_name: None,
        color: None,
        working: 0,
        is_current: true,
        has_session: true,
        multi_account: false,
        is_new_thread_account: true,
        pending_choices: Vec::new(),
    };
    assert_eq!(single.row_label(), "Claude Agent");
    assert_eq!(single.label(), "Claude Agent");

    let multi = crate::model_picker::PickerTarget {
        agent_id: AgentId::new("devin"),
        account: Some(AccountId(2)),
        agent_name: "Devin".into(),
        account_name: Some("alex.work@gmail.com".into()),
        color: Some("green".into()),
        working: 0,
        is_current: false,
        has_session: false,
        multi_account: true,
        is_new_thread_account: false,
        pending_choices: Vec::new(),
    };
    assert_eq!(multi.row_label(), "alex.work@gmail.com");
    assert_eq!(multi.label(), "Devin · alex.work@gmail.com");
}

/// A star writes the global favorites. A single-account agent's favorite has no account; a
/// second click removes it, without picking the model.
#[gpui::test]
fn starring_a_model_adds_and_removes_a_global_favorite(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);

    click_on("who-answers", cx);
    hover("picker-target-mock-1", cx);
    hover("picker-model-0-opus", cx);
    click_selector("picker-star-0-opus", cx);
    assert_eq!(
        global_favorites(cx),
        [agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            None,
            "opus"
        )]
    );
    assert!(cx.debug_bounds("model-picker").is_some());
    assert!(config_values_sent(&client, "model", cx).is_empty());

    click_selector("picker-star-0-opus", cx);
    assert!(global_favorites(cx).is_empty());
}

/// Favorites drag into their global order in the first menu.
#[gpui::test]
fn dragging_favorites_orders_the_global_list(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    set_global_favorites(
        vec![
            agentz_protocol::models::FavoriteModel::new(AgentId::new("mock"), None, "opus"),
            agentz_protocol::models::FavoriteModel::new(AgentId::new("mock"), None, "haiku"),
        ],
        cx,
    );

    click_on("who-answers", cx);
    click_selector("picker-tab-favorites", cx);
    let first = cx
        .debug_bounds("picker-favorite-0")
        .expect("the first favorite")
        .center();
    let second = cx
        .debug_bounds("picker-favorite-1")
        .expect("the second favorite")
        .center();
    cx.simulate_mouse_down(first, gpui::MouseButton::Left, gpui::Modifiers::none());
    for step in 1..=4 {
        let position = gpui::point(
            first.x + (second.x - first.x) * (step as f32 / 4.),
            first.y + (second.y - first.y) * (step as f32 / 4.),
        );
        cx.simulate_mouse_move(position, gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(second, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        global_favorites(cx)
            .iter()
            .map(|favorite| favorite.model.as_str())
            .collect::<Vec<_>>(),
        ["haiku", "opus"]
    );
}

/// ⌘1–⌘9 pick a favorite without opening the menu, and ⌥⇥ cycles into another agent's
/// favorite through the same switch request as picking it in the menu.
#[gpui::test]
fn favorite_keys_pick_and_cycle_across_agents(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    set_global_favorites(
        vec![
            agentz_protocol::models::FavoriteModel::new(AgentId::new("mock"), None, "sonnet"),
            agentz_protocol::models::FavoriteModel::new(AgentId::new("codex"), None, "gpt-5"),
        ],
        cx,
    );
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let requests = record_switch_requests(&client, cx);
    let codex_switches =
        |_cx: &mut VisualTestContext| {
            requests
            .borrow()
            .iter()
            .filter(|request| matches!(
                request,
                Request::SwitchAgent { agent_id, config_options, .. }
                    if agent_id == &AgentId::new("codex")
                        && config_options == &vec![("model".to_string(), "gpt-5".to_string())]
            ))
            .count()
        };

    cx.simulate_keystrokes("secondary-2");
    cx.run_until_parked();
    assert!(cx.debug_bounds("model-picker").is_none());
    assert_eq!(codex_switches(cx), 1);
    cx.simulate_keystrokes("alt-tab");
    cx.run_until_parked();
    assert_eq!(codex_switches(cx), 2);
}

/// A favorite of an agent with several accounts keeps its account; one carried without an
/// account resolves to the account new threads use.
#[gpui::test]
fn favorites_of_a_multi_account_agent_keep_or_resolve_their_account(cx: &mut TestAppContext) {
    // The thread is on the legacy External account, so picking either account is a switch.
    let mut projects = snapshot(Some("Fix the login"));
    projects.threads[1].account = None;
    let (view, cx) = open_in(projects, 2, false, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("sonnet", false), cx);
    let mut accounts = first_account(None);
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = mock_models("sonnet", false);
    }
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
        account.settings.known_config_options = mock_models("sonnet", false);
    }
    accounts.default_account = Some(work);
    let mut codex_accounts = first_account(None);
    if let Some(account) = codex_accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = codex_models();
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), accounts),
                (AgentId::new("codex"), codex_accounts),
            ]
            .into(),
            cx,
        )
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let requests = record_switch_requests(&client, cx);
    let account_picks = |_cx: &mut VisualTestContext| {
        requests
            .borrow()
            .iter()
            .filter_map(|request| match request {
                Request::SwitchAgent {
                    account: AccountChoice::Account(account),
                    ..
                } => Some(*account),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            Some(AccountId(1)),
            "opus",
        )],
        cx,
    );
    cx.simulate_keystrokes("secondary-1");
    cx.run_until_parked();
    assert_eq!(account_picks(cx), [AccountId(1)]);

    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("mock"),
            None,
            "opus",
        )],
        cx,
    );
    cx.simulate_keystrokes("secondary-1");
    cx.run_until_parked();
    assert_eq!(account_picks(cx), [AccountId(1), work]);
}

/// The cascade keeps the picker's working dots: an agent with several accounts marks the
/// account working, another marks its one row, and the tooltip says how many threads.
#[gpui::test]
fn target_rows_mark_the_agents_and_accounts_that_are_working(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    let mut on_work = thread(5, Some("session-5"));
    let work = AccountId(2);
    on_work.account = Some(work);
    let mut codex = thread(6, Some("session-6"));
    codex.agent_id = Some("codex".into());
    snapshot.threads.extend([on_work, codex]);
    snapshot.working_threads = vec![ThreadId(5), ThreadId(6)];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| {
        install_agents(
            &client,
            &[("mock", "Mock"), ("codex", "Codex"), ("pi", "Pi")],
            cx,
        )
    });
    let mut mock_accounts = first_account(None);
    let added = mock_accounts.add();
    assert_eq!(added, work);
    if let Some(account) = mock_accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), mock_accounts),
                (AgentId::new("codex"), first_account(None)),
            ]
            .into(),
            cx,
        )
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    cx.run_until_parked();

    let store = view.read_with(cx, |view, _| view.store.clone());
    store.read_with(cx, |store, _| {
        let mock = AgentId::new("mock");
        assert_eq!(working_threads(store, &mock, None), 1);
        assert_eq!(working_threads(store, &mock, Some(Some(AccountId(1)))), 0);
        assert_eq!(working_threads(store, &mock, Some(Some(work))), 1);
    });
    assert_eq!(working_tooltip(1), "Working in 1 thread");
    assert_eq!(working_tooltip(2), "Working in 2 threads");

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-target-working-mock-2").is_some());
    assert!(cx.debug_bounds("picker-target-working-mock-1").is_none());
    assert!(cx.debug_bounds("picker-target-working-codex-1").is_some());
    assert!(
        cx.debug_bounds("picker-target-working-pi-default")
            .is_none()
    );
    let row = cx
        .debug_bounds("picker-target-mock-2")
        .expect("the working account's row");
    let dot = cx
        .debug_bounds("picker-target-working-mock-2")
        .expect("the working account's dot");
    assert!(row.contains(&dot.center()));
}

/// The model picker displays zero usage percentages or reset dates (`design/model-picker-5`):
/// usage belongs in the Usage popover and thread panel, not the rail or model rows.
#[gpui::test]
fn model_picker_shows_no_usage_anywhere(cx: &mut TestAppContext) {
    use agentz_protocol::accounts::{AccountStatus, StatusRead};

    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock"), ("codex", "Codex")], cx));
    let now = crate::clock::now();
    let read = |used_percent| StatusRead {
        status: AccountStatus {
            windows: vec![LimitWindow {
                label: "5-hour".into(),
                used_percent,
                resets_at: Some(now + Duration::from_secs(60 * 60)),
                length: None,
            }],
            ..AccountStatus::default()
        },
        read_at: now,
    };
    let mut accounts = first_account(Some(read(31.)));
    let work = accounts.add();
    if let Some(account) = accounts.account_mut(work) {
        account.choices.label = Some("Work".into());
        account.logged_in = Some(true);
        account.status = Some(read(100.));
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test(
            [
                (AgentId::new("mock"), accounts),
                (AgentId::new("codex"), first_account(Some(read(90.)))),
            ]
            .into(),
            cx,
        )
    });
    offer_models(&view, mock_models("sonnet", false), cx);

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-target-mock-1").is_some());
    assert!(cx.debug_bounds("picker-target-mock-2").is_some());
    assert!(cx.debug_bounds("picker-target-codex-1").is_some());
    assert!(cx.debug_bounds("picker-target-usage-mock-1").is_none());
    assert!(cx.debug_bounds("picker-target-usage-mock-2").is_none());
    assert!(cx.debug_bounds("picker-target-usage-codex-1").is_none());
}

/// Hidden models stay out of the cascade except the one in use, dimmed and tagged. Favorites
/// are rows of the first menu, not repeated before the models, and Manage Models… opens the
/// agent's Models tab.
#[gpui::test]
fn the_cascade_hides_models_and_manage_models_opens_settings(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    install_picker_agents(&view, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_model_preferences_for_test(
            [(
                AgentId::new("mock"),
                ModelPreferences {
                    hidden: ["haiku".to_string()].into(),
                    ..ModelPreferences::default()
                },
            )]
            .into(),
            cx,
        )
    });
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.favorite_models = vec![agentz_protocol::models::FavoriteModel::new(
                        AgentId::new("mock"),
                        None,
                        "opus",
                    )];
                },
                cx,
            )
        })
    });
    offer_models(&view, mock_models("haiku", false), cx);
    let events: Rc<RefCell<Vec<AgentId>>> = Rc::default();
    cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenAgentModels { agent_id } = event {
                events.borrow_mut().push(agent_id.clone());
            }
        })
        .detach();
    });
    cx.run_until_parked();

    click_on("who-answers", cx);
    assert!(cx.debug_bounds("picker-model-0-haiku").is_some());
    assert!(cx.debug_bounds("picker-model-0-opus").is_some());
    click_selector("picker-tab-favorites", cx);
    assert!(cx.debug_bounds("picker-favorite-0").is_some());
    click_selector("picker-target-mock-1", cx);
    click_selector("picker-manage-0", cx);
    assert_eq!(*events.borrow(), [AgentId::new("mock")]);
    assert!(cx.debug_bounds("model-picker").is_none());
}

/// Zed's CycleModeSelector: Shift-Tab in the composer moves the agent to its next mode,
/// wrapping around, in its mode setting or, for an agent that reports its modes separately,
/// in those.
#[gpui::test]
fn shift_tab_cycles_the_agents_mode(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let offer = |current: &str, cx: &mut VisualTestContext| {
        let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
             "currentValue": current,
             "options": [{"value": "default", "name": "Default"},
                         {"value": "plan", "name": "Plan"},
                         {"value": "accept", "name": "Accept Edits"}]},
        ]))
        .expect("options");
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.config_options = options, cx)
        });
        cx.run_until_parked();
    };
    let last_set = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .into_iter()
            .rev()
            .find_map(|request| match request {
                Request::SetConfigOption {
                    config_id, value, ..
                } if &*config_id.0 == "mode" => {
                    value.as_value_id().map(|value| value.0.to_string())
                }
                Request::SetMode { mode_id, .. } => Some(format!("legacy {}", mode_id.0)),
                _ => None,
            })
    };
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx)
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    offer("plan", cx);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(last_set(cx).as_deref(), Some("accept"));
    offer("accept", cx);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(last_set(cx).as_deref(), Some("default"));

    let modes: acp::SessionModeState = serde_json::from_value(serde_json::json!({
        "currentModeId": "ask",
        "availableModes": [{"id": "ask", "name": "Ask"}, {"id": "code", "name": "Code"}],
    }))
    .expect("modes");
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.config_options = Vec::new();
                state.modes = Some(modes);
            },
            cx,
        )
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(last_set(cx).as_deref(), Some("legacy code"));
}

/// Claude Agent's Agent setting is hidden: its adapter offers Claude Code's web-fetch
/// agent there, which Claude Code refuses. Other agents' settings of that id still show.
#[gpui::test]
fn claude_agents_agent_setting_is_hidden(cx: &mut TestAppContext) {
    let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
        {"id": "agent", "name": "Agent", "type": "select", "currentValue": "default",
         "options": [{"value": "default", "name": "Default"},
                     {"value": "web-fetch", "name": "web-fetch"}]},
    ]))
    .expect("options");
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Plan it".into())], cx);
        thread.update_state_for_test(|state| state.config_options = options, cx);
    });
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.render_session_settings(cx).len())
    };
    assert_eq!(shown(cx), 1);
    view.update(cx, |view, _| {
        view.agent_id = Some(AgentId::new("claude-acp"))
    });
    assert_eq!(shown(cx), 0);
}

/// Composer hides Mode in default modes and shows a quiet violet `Plan ×` pill only while in
/// Plan mode; clicking the pill exits back to the previous non-Plan mode (`design/model-picker-5`,
/// topic 4 A).
#[gpui::test]
fn plan_pill_appears_only_in_plan_mode_and_exits_in_one_click(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    let set_mode = |current: &str, cx: &mut VisualTestContext| {
        let options: Vec<acp::SessionConfigOption> = serde_json::from_value(serde_json::json!([
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
             "currentValue": current,
             "options": [{"value": "ask", "name": "Ask"},
                         {"value": "yolo", "name": "YOLO"},
                         {"value": "plan", "name": "Plan"}]},
        ]))
        .expect("mode options");
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(|state| state.config_options = options, cx);
        });
        cx.run_until_parked();
    };

    // Everyday non-Plan modes show no Mode chip in the composer footer.
    set_mode("ask", cx);
    assert!(cx.debug_bounds("composer-mode-chip").is_none());
    assert!(cx.debug_bounds("composer-mode-plan").is_none());

    set_mode("yolo", cx);
    assert!(cx.debug_bounds("composer-mode-chip").is_none());
    assert!(cx.debug_bounds("composer-mode-plan").is_none());

    // Switching to Plan reveals the quiet `Plan ×` pill; clicking it exits back to `yolo`.
    set_mode("plan", cx);
    assert!(cx.debug_bounds("composer-mode-plan").is_some());
    assert!(cx.debug_bounds("composer-mode-chip").is_none());

    click_selector("composer-mode-plan", cx);
    assert_eq!(config_values_sent(&client, "mode", cx), ["yolo"]);
}
