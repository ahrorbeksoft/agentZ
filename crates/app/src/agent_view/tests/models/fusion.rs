//! Tests of Devin's fusion picker (`design/devin-fusion`): its `fusion-` pairings fold into
//! one row per lead — a muted "+ sidekick" suffix, a Sidekick flyout over Mode — plain
//! models group by maker and what follows the last pairing lists under "Older models";
//! a model that takes no images is marked, and warns when the composer holds an image.

use super::*;

use agentz_protocol::accounts::AccountSupport;
use agentz_protocol::agents::RememberedSidekick;
use agentz_protocol::models::ModelGrammar;

const DEVIN_MODELS: &str =
    include_str!("../../../../../agent_thread/test_support/devin_models.json");

/// Devin's recorded model list as the session's `model` select, with Effort and Mode.
pub(super) fn devin_options(current: &str) -> Vec<acp::SessionConfigOption> {
    let fixture: serde_json::Value = serde_json::from_str(DEVIN_MODELS).expect("the fixture");
    let models = fixture["options"].clone();
    serde_json::from_value(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": current, "options": models},
        {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select",
         "currentValue": "high",
         "options": [{"value": "medium", "name": "Medium"},
                     {"value": "high", "name": "High"},
                     {"value": "max", "name": "Max"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
         "currentValue": "yolo",
         "options": [{"value": "yolo", "name": "YOLO"}, {"value": "plan", "name": "Plan"}]},
    ]))
    .expect("options")
}

/// A thread of Devin's: the snapshot's threads on it, the view's agent Devin.
fn open_devin(
    thread_id: u64,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    for thread in &mut snapshot.threads {
        thread.agent_id = Some("devin".to_string());
    }
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| store.set_snapshot(snapshot, cx));
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|_, cx| {
        let thread_id = ThreadId(thread_id);
        let thread = AgentThread::shared(&client, thread_id, cx);
        AgentView::new(
            thread_id,
            thread,
            "New thread".into(),
            Some(AgentId::new("devin")),
            cx,
        )
    });
    cx.run_until_parked();
    (view, cx)
}

/// Devin installed with the Devin grammar and one account whose settings are `adjust`'s.
fn install_devin(
    view: &Entity<AgentView>,
    options: Vec<acp::SessionConfigOption>,
    adjust: impl FnOnce(&mut agentz_protocol::agents::AgentSettings),
    cx: &mut VisualTestContext,
) -> Entity<ServerClient> {
    use agentz_protocol::agents::{AgentListing, RegistryAgentMetadata, RegistrySnapshot};

    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| {
        let listing = AgentListing {
            metadata: RegistryAgentMetadata {
                id: AgentId::new("devin"),
                name: "Devin".into(),
                description: "For tests".into(),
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
            accounts: Some(AccountSupport {
                model_grammar: ModelGrammar::Devin,
                ..AccountSupport::default()
            }),
        };
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| {
            registry.set_snapshot(
                RegistrySnapshot {
                    agents: vec![listing],
                    is_fetching: false,
                    fetch_error: None,
                },
                cx,
            )
        });
    });
    let mut accounts = first_account(None);
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = options;
        adjust(&mut account.settings);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("devin"), accounts)].into(), cx)
    });
    cx.run_until_parked();
    client
}

/// Devin's real list — the session recording's `configOptions` — with the model select's
/// current set to a pairing.
fn recording_options() -> Vec<acp::SessionConfigOption> {
    let recording: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../design/devin-fusion/session-new.json"
    ))
    .expect("the recording");
    let mut options: Vec<acp::SessionConfigOption> =
        serde_json::from_value(recording["configOptions"].clone()).expect("its options");
    for option in &mut options {
        if option.category == Some(acp::SessionConfigOptionCategory::Model)
            && let acp::SessionConfigKind::Select(select) = &mut option.kind
        {
            select.current_value =
                acp::SessionConfigValueId::new("fusion-claude-opus-5-5-medium-sidekick-swe-2-high");
        }
    }
    options
}

fn shown(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// The fixture's pairings fold to one row per lead under "Fusion", its plain models group
/// by maker in the agent's order — GLM and the rest under Other — and what follows the
/// last pairing lists under "Older models". The current lead row keeps its pairing; the
/// other's resolves to its first, and no raw pair rows show.
#[gpui::test]
fn the_picker_folds_pairings_into_lead_rows(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    install_devin(
        &view,
        devin_options("fusion-claude-opus-5-5-medium-sidekick-swe-2-high"),
        |_| {},
        cx,
    );
    offer_models(
        &view,
        devin_options("fusion-claude-opus-5-5-medium-sidekick-swe-2-high"),
        cx,
    );

    click_on("who-answers", cx);
    for selector in [
        "picker-heading-SWE",
        "picker-heading-Claude",
        "picker-heading-Gemini",
        "picker-heading-Fusion",
        "picker-heading-Older models",
    ] {
        assert!(shown(selector, cx), "{selector}");
    }
    let swe = cx.debug_bounds("picker-heading-SWE").expect("SWE");
    let claude = cx.debug_bounds("picker-heading-Claude").expect("Claude");
    let fusion = cx.debug_bounds("picker-heading-Fusion").expect("Fusion");
    let older = cx
        .debug_bounds("picker-heading-Older models")
        .expect("Older models");
    assert!(swe.bottom() <= claude.top());
    assert!(claude.bottom() <= fusion.top());
    assert!(fusion.bottom() <= older.top());

    // One row per lead, on its resolved pairing — never a raw pair row.
    assert!(shown("picker-model-0-swe-2-high", cx));
    assert!(shown("picker-model-0-claude-sonnet-5-5-medium", cx));
    assert!(shown("picker-model-0-gemini-4-neon-high", cx));
    assert!(shown(
        "picker-model-0-fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        cx
    ));
    assert!(shown(
        "picker-model-0-fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium",
        cx
    ));
    assert!(!shown(
        "picker-model-0-fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        cx
    ));
    assert!(!shown(
        "picker-model-0-fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium",
        cx
    ));
    assert!(shown("picker-model-0-claude-opus-4-6", cx));
    assert!(shown("picker-model-0-claude-opus-4-6-thinking", cx));

    // Sidekick sits over Mode in the right column, its row beside the rail's.
    let sidekick = cx
        .debug_bounds("picker-sidekick-0")
        .expect("the Sidekick row");
    let mode = cx.debug_bounds("picker-mode-0").expect("the Mode row");
    assert!(sidekick.bottom() <= mode.top() + px(1.));
}

/// On Devin's real 185-model list the current pairing's row — headings counted — is inside
/// the list's bounds on open and after a tab switch, and the fold's sections and counts
/// are the session's.
#[gpui::test]
fn opening_and_tabs_scroll_the_current_model_into_view(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    install_devin(&view, recording_options(), |_| {}, cx);
    offer_models(&view, recording_options(), cx);

    click_on("who-answers", cx);
    for selector in [
        "picker-heading-SWE",
        "picker-heading-Claude",
        "picker-heading-GPT",
        "picker-heading-Gemini",
        "picker-heading-Other",
        "picker-heading-Fusion",
        "picker-heading-Older models",
    ] {
        assert!(shown(selector, cx), "{selector}");
    }
    let visible = |cx: &mut VisualTestContext| {
        let list = cx.debug_bounds("picker-models-0").expect("the models list");
        let row = cx
            .debug_bounds("picker-model-0-fusion-claude-opus-5-5-medium-sidekick-swe-2-high")
            .expect("the current model's row");
        assert!(
            row.top() >= list.top() - px(1.) && row.bottom() <= list.bottom() + px(1.),
            "{row:?} not inside {list:?}"
        );
    };
    visible(cx);

    click_selector("picker-tab-favorites", cx);
    click_selector("picker-target-devin-1", cx);
    visible(cx);

    // The same fold's real counts: 11 lead rows, an 11-choice sidekick flyout, 16 models
    // in Older, and 10 rows marked as taking no images.
    use crate::model_picker::devin;
    let options = recording_options();
    let (model, _) = crate::model_picker::model_and_effort(&options);
    let model = model.expect("the model");
    let acp::SessionConfigKind::Select(select) = &model.kind else {
        panic!("a select");
    };
    let fold = devin::fold(
        &select.options,
        &ModelPreferences::default(),
        Some(&select.current_value),
        Some(&model.id),
        None,
    );
    let groups: Vec<&str> = {
        let mut groups = Vec::new();
        for model in &fold.models {
            let group = model.group.as_deref().unwrap_or_default();
            if groups.last() != Some(&group) {
                groups.push(group);
            }
        }
        groups
    };
    assert_eq!(
        groups,
        [
            "SWE",
            "Claude",
            "GPT",
            "Gemini",
            "Other",
            "Fusion",
            "Older models"
        ]
    );
    assert_eq!(
        fold.models
            .iter()
            .filter(|model| model.group.as_deref() == Some("Fusion"))
            .count(),
        11
    );
    assert_eq!(
        fold.models
            .iter()
            .filter(|model| model.group.as_deref() == Some("Older models"))
            .count(),
        16
    );
    assert_eq!(
        fold.models
            .iter()
            .filter(|model| model.takes_images == Some(false))
            .count(),
        10
    );
    assert_eq!(fold.sidekick.expect("the flyout").choices.len(), 11);
}

/// A fusion model adds Sidekick to the right column: it overflows, and scrolling reaches
/// Speed at its bottom.
#[gpui::test]
fn fusion_options_overflow_and_scroll(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    let mut options = recording_options();
    // Devin's mock offers low through max for a lead with none of its own, as the live
    // fixture does; a fourth Thinking row is what takes the column past its fixed height.
    for option in &mut options {
        if option.id.0.as_ref() == "thought_level"
            && let acp::SessionConfigKind::Select(select) = &mut option.kind
            && let acp::SessionConfigSelectOptions::Ungrouped(choices) = &mut select.options
        {
            choices.insert(0, acp::SessionConfigSelectOption::new("low", "Low"));
        }
    }
    install_devin(&view, options.clone(), |_| {}, cx);
    offer_models(&view, options, cx);

    click_on("who-answers", cx);
    let max_offset = view.update(cx, |view, cx| {
        let open = view.open_model_picker.borrow();
        open.as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("the picker")
            .read(cx)
            .options_scroll
            .max_offset()
            .y
    });
    assert!(max_offset > px(0.), "the right column overflows");

    let body = cx
        .debug_bounds("model-picker-options-body")
        .expect("the options body");
    let speed = cx
        .debug_bounds("picker-setting-0-speed")
        .expect("the Speed row");
    assert!(speed.bottom() > body.bottom(), "{speed:?} {body:?}");

    view.update(cx, |view, cx| {
        let open = view.open_model_picker.borrow();
        open.as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("the picker")
            .read(cx)
            .options_scroll
            .set_offset(gpui::point(px(0.), -max_offset));
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let speed = cx
        .debug_bounds("picker-setting-0-speed")
        .expect("the Speed row");
    assert!(
        speed.bottom() <= body.bottom() + px(1.),
        "{speed:?} {body:?}"
    );
}

/// The Sidekick flyout lists every sidekick the agent offers — the one the current lead
/// can't pair with dimmed, inert — and an enabled pick sends the real pairing value and
/// closes just the flyout.
#[gpui::test]
fn the_sidekick_flyout_picks_a_pair(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    let client = install_devin(
        &view,
        devin_options("fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium"),
        |_| {},
        cx,
    );
    offer_models(
        &view,
        devin_options("fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium"),
        cx,
    );

    click_on("who-answers", cx);
    click_selector("picker-sidekick-0", cx);
    assert!(shown("picker-flyout", cx));
    for selector in [
        "picker-sidekick-choice-0",
        "picker-sidekick-choice-1",
        "picker-sidekick-choice-2",
    ] {
        assert!(shown(selector, cx), "{selector}");
    }

    // Claude Sonnet 5.5 Medium doesn't pair with its own lead: the click sends nothing.
    click_selector("picker-sidekick-choice-2", cx);
    assert!(config_values_sent(&client, "model", cx).is_empty());
    assert!(shown("picker-flyout", cx));

    click_selector("picker-sidekick-choice-1", cx);
    assert_eq!(
        config_values_sent(&client, "model", cx),
        ["fusion-claude-sonnet-5-5-high-sidekick-swe-2-high"]
    );
    assert!(!shown("picker-flyout", cx));
    assert!(shown("model-picker", cx));
}

/// A lead row's pick keeps the account's remembered sidekick for it, else its default
/// pairing's sidekick when that pairs with the lead, else the lead's first pairing — the
/// account the target names, live session or not.
#[gpui::test]
fn a_lead_pick_uses_the_remembered_or_default_sidekick(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    let client = install_devin(
        &view,
        devin_options("swe-2-high"),
        |settings| {
            settings.fusion_sidekicks.insert(
                "claude-sonnet-5-5".to_string(),
                RememberedSidekick {
                    sidekick: "swe-2-high".to_string(),
                    used_at: std::time::SystemTime::now(),
                },
            );
            settings.default_fusion =
                Some("fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium".to_string());
        },
        cx,
    );
    offer_models(&view, devin_options("swe-2-high"), cx);

    click_on("who-answers", cx);
    // Opus's default pairing pairs with Claude Sonnet 5.5; Sonnet remembers SWE-2 High.
    assert!(shown(
        "picker-model-0-fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium",
        cx
    ));
    // The lead rows sit below the list's fold while SWE-2 is in use: search brings the row
    // up to click it.
    cx.simulate_input("sonnet");
    cx.run_until_parked();
    click_selector(
        "picker-model-0-fusion-claude-sonnet-5-5-high-sidekick-swe-2-high",
        cx,
    );
    assert_eq!(
        config_values_sent(&client, "model", cx),
        ["fusion-claude-sonnet-5-5-high-sidekick-swe-2-high"]
    );
}

/// A lead hides only when every pair it makes is hidden — and the pairing in use stays,
/// tagged "Hidden".
#[gpui::test]
fn a_lead_hides_only_when_all_its_pairs_do(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    install_devin(
        &view,
        devin_options("fusion-claude-opus-5-5-medium-sidekick-swe-2-high"),
        |_| {},
        cx,
    );
    let pairs = [
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        "fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium",
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        "fusion-claude-sonnet-5-5-high-sidekick-swe-2-high",
        "fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium",
    ];
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_model_preferences_for_test(
            [(
                AgentId::new("devin"),
                ModelPreferences {
                    hidden: pairs.iter().map(|pair| pair.to_string()).collect(),
                    ..ModelPreferences::default()
                },
            )]
            .into(),
            cx,
        )
    });
    offer_models(
        &view,
        devin_options("fusion-claude-opus-5-5-medium-sidekick-swe-2-high"),
        cx,
    );

    click_on("who-answers", cx);
    // Every Sonnet pair is hidden: no Sonnet lead row. Opus's pairs are all hidden too,
    // but its pairing is in use — the row stays.
    assert!(!shown(
        "picker-model-0-fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium",
        cx
    ));
    assert!(shown(
        "picker-model-0-fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        cx
    ));
    assert!(shown("picker-model-0-swe-2-high", cx));
}

/// A favorited pairing names both its models and sends its real value; a favorited plain
/// model sends its own.
#[gpui::test]
fn a_favorite_pairing_sends_its_real_value(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    let client = install_devin(&view, devin_options("swe-2-high"), |_| {}, cx);
    offer_models(&view, devin_options("swe-2-high"), cx);
    set_global_favorites(
        vec![agentz_protocol::models::FavoriteModel::new(
            AgentId::new("devin"),
            None,
            "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        )],
        cx,
    );

    click_on("who-answers", cx);
    click_selector("picker-tab-favorites", cx);
    click_selector("picker-favorite-0", cx);
    assert_eq!(
        config_values_sent(&client, "model", cx),
        ["fusion-claude-opus-5-5-medium-sidekick-swe-2-high"]
    );
}

/// The cross-agent search finds a lead by its sidekick's name as by its own, and an
/// older model by its group.
#[gpui::test]
fn search_finds_leads_by_sidekick_and_group(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    install_devin(&view, devin_options("swe-2-high"), |_| {}, cx);
    offer_models(&view, devin_options("swe-2-high"), cx);

    click_on("who-answers", cx);
    cx.simulate_input("swe-2 medium");
    cx.run_until_parked();
    assert!(shown(
        "picker-model-0-fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        cx
    ));
    assert!(shown(
        "picker-model-0-fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium",
        cx
    ));
    assert!(!shown("picker-model-0-gemini-4-neon-high", cx));

    let search = cx
        .debug_bounds("model-picker-search")
        .expect("the search field");
    cx.simulate_click(search.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        let open = view.open_model_picker.borrow();
        open.as_ref()
            .and_then(|(_, picker)| picker.upgrade())
            .expect("the picker")
            .update(cx, |picker, cx| {
                picker.clear_search(cx);
            })
    });
    cx.simulate_input("older");
    cx.run_until_parked();
    assert!(shown("picker-model-0-claude-opus-4-6", cx));
}

/// A model whose `_meta` flags no image support marks its picker row and warns over the
/// composer once it mentions an image; the notice follows the model.
#[gpui::test]
fn a_no_images_model_marks_its_row_and_warns(cx: &mut TestAppContext) {
    let (view, cx) = open_devin(2, cx);
    let client = install_devin(&view, devin_options("swe-2-flash-medium"), |_| {}, cx);
    offer_models(&view, devin_options("swe-2-flash-medium"), cx);
    serve_images(&client, cx);

    // No image mentioned: no notice, whatever the model takes.
    assert!(!shown("no-images-notice", cx));
    let png = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(TINY_PNG)
            .expect("a PNG")
    };
    view.update(cx, |view, cx| {
        view.insert_image(gpui::ImageFormat::Png, png, cx)
    });
    cx.run_until_parked();
    assert!(shown("no-images-notice", cx));

    click_on("who-answers", cx);
    assert!(shown("picker-no-images-swe-2-flash-medium", cx));
    dismiss_menu(cx);

    // A model that takes images clears the notice.
    offer_models(&view, devin_options("swe-2-high"), cx);
    assert!(!shown("no-images-notice", cx));
}

/// The fold itself: names, suffixes, groups, favorites and the sidekick flyout's choices,
/// against the recorded fixture.
#[test]
fn the_fold_names_groups_pairings_and_sidekicks() {
    use crate::model_picker::devin;

    let options = devin_options("fusion-claude-opus-5-5-medium-sidekick-swe-2-high");
    let (model, _) = crate::model_picker::model_and_effort(&options);
    let model = model.expect("the model");
    let acp::SessionConfigKind::Select(select) = &model.kind else {
        panic!("a select");
    };
    let fold = devin::fold(
        &select.options,
        &ModelPreferences::default(),
        Some(&select.current_value),
        Some(&model.id),
        None,
    );

    let groups: Vec<&str> = {
        let mut groups = Vec::new();
        for model in &fold.models {
            let group = model.group.as_deref().unwrap_or_default();
            if groups.last() != Some(&group) {
                groups.push(group);
            }
        }
        groups
    };
    assert_eq!(
        groups,
        ["SWE", "Claude", "Gemini", "Fusion", "Older models"]
    );

    let opus = fold
        .models
        .iter()
        .find(|model| model.value.0.as_ref() == "fusion-claude-opus-5-5-medium-sidekick-swe-2-high")
        .expect("Opus's lead row");
    assert_eq!(opus.name.as_ref(), "Claude Opus 5.5");
    assert_eq!(opus.suffix.as_deref(), Some("+ SWE-2 High"));

    let sonnet = fold
        .models
        .iter()
        .find(|model| {
            model.value.0.as_ref() == "fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium"
        })
        .expect("Sonnet's lead row");
    assert_eq!(sonnet.name.as_ref(), "Claude Sonnet 5.5");
    assert_eq!(sonnet.suffix.as_deref(), Some("+ SWE-2 Medium"));

    // Effort words strip from plain names; the no-images flag rides its row.
    let flash = fold
        .models
        .iter()
        .find(|model| model.value.0.as_ref() == "swe-2-flash-medium")
        .expect("SWE-2 Flash's row");
    assert_eq!(flash.name.as_ref(), "SWE-2 Flash");
    assert_eq!(flash.takes_images, Some(false));

    // Favorites name each pair "Lead + Sidekick", on its real value.
    let favorite_names: Vec<&str> = fold
        .favorite_models
        .iter()
        .map(|model| model.name.as_ref())
        .collect();
    assert_eq!(
        favorite_names,
        [
            "Claude Opus 5.5 + SWE-2 Medium",
            "Claude Sonnet 5.5 + SWE-2 Medium",
            "Claude Opus 5.5 + SWE-2 High",
            "Claude Sonnet 5.5 + SWE-2 High",
            "Claude Opus 5.5 + Claude Sonnet 5.5 Medium",
        ]
    );

    // The sidekick flyout offers every sidekick; only ones the current lead pairs with
    // carry a value.
    let sidekick = fold.sidekick.expect("the sidekick flyout");
    assert_eq!(sidekick.current_name.as_ref(), "SWE-2 High");
    let choices: Vec<(&str, bool)> = sidekick
        .choices
        .iter()
        .map(|(name, value)| (name.as_ref(), value.is_some()))
        .collect();
    assert_eq!(
        choices,
        [
            ("SWE-2 Medium", true),
            ("SWE-2 High", true),
            ("Claude Sonnet 5.5 Medium", true),
        ]
    );
    assert_eq!(
        fold.current_model_name.as_deref(),
        Some("Claude Opus 5.5 + SWE-2 High")
    );
}

/// A remembered sidekick and the default pairing resolve lead rows, in that order.
#[test]
fn the_fold_prefers_remembered_then_default_sidekicks() {
    use crate::model_picker::devin;

    let options = devin_options("swe-2-high");
    let (model, _) = crate::model_picker::model_and_effort(&options);
    let model = model.expect("the model");
    let acp::SessionConfigKind::Select(select) = &model.kind else {
        panic!("a select");
    };
    let mut settings = agentz_protocol::agents::AgentSettings::default();
    settings.fusion_sidekicks.insert(
        "claude-sonnet-5-5".to_string(),
        RememberedSidekick {
            sidekick: "swe-2-high".to_string(),
            used_at: std::time::SystemTime::now(),
        },
    );
    settings.default_fusion =
        Some("fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium".to_string());
    let fold = devin::fold(
        &select.options,
        &ModelPreferences::default(),
        Some(&select.current_value),
        Some(&model.id),
        Some(&settings),
    );
    let value_of = |lead_id: &str| {
        fold.models
            .iter()
            .find(
                |model| match agentz_protocol::models::devin::parse(&model.value.0) {
                    agentz_protocol::models::devin::DevinModel::Fusion { lead, .. } => {
                        lead == lead_id
                    }
                    _ => false,
                },
            )
            .map(|model| model.value.0.to_string())
    };
    assert_eq!(
        value_of("claude-opus-5-5").as_deref(),
        Some("fusion-claude-opus-5-5-medium-sidekick-claude-sonnet-5-5-medium")
    );
    assert_eq!(
        value_of("claude-sonnet-5-5").as_deref(),
        Some("fusion-claude-sonnet-5-5-high-sidekick-swe-2-high")
    );
}

/// Hiding one pairing doesn't hide its lead: not in use, the row resolves to the next
/// shown pair; in use, it stays on the hidden pair, still shown. Only a lead whose every
/// pairing is hidden is tagged Hidden while in use.
#[test]
fn a_hidden_pairing_moves_its_leads_row() {
    use crate::model_picker::devin;

    let preferences = ModelPreferences {
        hidden: ["fusion-claude-opus-5-5-medium-sidekick-swe-2-medium"]
            .iter()
            .map(|value| value.to_string())
            .collect(),
        ..ModelPreferences::default()
    };
    let folded_with = |preferences: &ModelPreferences, current: &str| {
        let options = devin_options(current);
        let (model, _) = crate::model_picker::model_and_effort(&options);
        let model = model.expect("the model");
        let acp::SessionConfigKind::Select(select) = &model.kind else {
            panic!("a select");
        };
        devin::fold(
            &select.options,
            preferences,
            Some(&select.current_value),
            Some(&model.id),
            None,
        )
    };
    let folded = |current: &str| folded_with(&preferences, current);
    let opus_row = |fold: &devin::DevinFold| {
        fold.models
            .iter()
            .find(|model| {
                model
                    .value
                    .0
                    .starts_with("fusion-claude-opus-5-5-medium-sidekick-")
            })
            .cloned()
            .expect("Opus's lead row")
    };
    // Not in use: Opus resolves to the next shown pair — SWE-2 High, not the hidden Medium.
    // (The plain "Claude Opus 5.5" row shares the lead's name; match on the pair value.)
    let fold = folded("swe-2-high");
    let row = fold
        .models
        .iter()
        .find(|model| {
            model
                .value
                .0
                .starts_with("fusion-claude-opus-5-5-medium-sidekick-")
        })
        .expect("Opus's lead row");
    assert_eq!(
        row.value.0.as_ref(),
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-high"
    );
    assert!(!row.is_hidden);

    // In use on the hidden pair: the row stays on it, shown, as its lead is.
    let row = opus_row(&folded(
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
    ));
    assert_eq!(
        row.value.0.as_ref(),
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium"
    );
    assert!(!row.is_hidden);

    // Every Opus pairing hidden: in use, the lead's row stays, tagged Hidden.
    let all_hidden = ModelPreferences {
        hidden: devin_options("swe-2-high")
            .iter()
            .filter_map(|option| match &option.kind {
                acp::SessionConfigKind::Select(select) if option.id.0.as_ref() == "model" => {
                    Some(crate::model_picker::select_choices(&select.options))
                }
                _ => None,
            })
            .flatten()
            .map(|(_, value, _)| value.0.to_string())
            .filter(|value| value.starts_with("fusion-claude-opus-5-5-medium-sidekick-"))
            .collect(),
        ..ModelPreferences::default()
    };
    let row = opus_row(&folded_with(
        &all_hidden,
        "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
    ));
    assert!(row.is_hidden);
}

/// The chip's label: a pairing splits to "Claude Opus 5.5" + muted "+ SWE-2 High · High",
/// a plain Devin model drops its effort word, another grammar keeps the choice's name.
#[test]
fn the_chip_label_splits_a_pairing() {
    let options = devin_options("fusion-claude-opus-5-5-medium-sidekick-swe-2-high");
    let (model, effort) = crate::model_picker::model_and_effort(&options);
    let label = crate::agent_view::model_settings::model_chip_label(
        model.expect("the model"),
        effort,
        &options,
        ModelGrammar::Devin,
    );
    assert!(label.fusion);
    assert_eq!(label.model_name.as_ref(), "Claude Opus 5.5");
    assert_eq!(label.rest.as_deref(), Some("+ SWE-2 High · High"));

    let options = devin_options("swe-2-high");
    let (model, effort) = crate::model_picker::model_and_effort(&options);
    let label = crate::agent_view::model_settings::model_chip_label(
        model.expect("the model"),
        effort,
        &options,
        ModelGrammar::Devin,
    );
    assert!(!label.fusion);
    assert_eq!(label.model_name.as_ref(), "SWE-2");
    assert_eq!(label.rest.as_deref(), Some("· High"));

    let label = crate::agent_view::model_settings::model_chip_label(
        model.expect("the model"),
        effort,
        &options,
        ModelGrammar::Plain,
    );
    assert!(!label.fusion);
    assert_eq!(label.model_name.as_ref(), "SWE-2 High");
}
