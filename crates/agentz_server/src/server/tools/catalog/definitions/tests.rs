//! The definitions hold to what else names the tools: their tiers, wordings, places in Settings
//! and arguments, and the room agents give them.

use agentz_protocol::setup::{CATALOG_WORDINGS, SettingsPlace, settings_place};

use super::*;

/// The app lists the tools that ask, for Settings › Activity's Always Allow, from
/// `ASKING_TOOLS`, which must be exactly the catalog's `Asks` tier.
#[test]
fn the_asking_tools_are_the_catalogs() {
    let asking: Vec<&str> = TOOLS
        .iter()
        .filter(|tool| tool.tier == Tier::Asks)
        .map(|tool| tool.name)
        .collect();
    assert_eq!(asking, agentz_protocol::setup::ASKING_TOOLS.to_vec());
}

/// A row can name only what its tool is called with, and every tool has its own words.
#[test]
fn every_tool_has_a_wording_that_names_its_arguments() {
    let worded: Vec<&str> = CATALOG_WORDINGS.iter().map(|(name, _)| *name).collect();
    for tool in tools() {
        assert!(worded.contains(&tool.name), "{} has no wording", tool.name);
    }
    for (name, wording) in CATALOG_WORDINGS {
        let tool = tool_named(name).unwrap_or_else(|| panic!("there is no tool {name}"));
        for key in wording.subject {
            let argument = &tool.schema["properties"][key];
            assert!(!argument.is_null(), "{name} has no argument {key}");
        }
    }
}

/// The link beside a change opens the page the setting is on: a new one has to be placed,
/// or named here as one that no page has.
#[test]
fn every_setting_and_section_opens_its_page() {
    let choices = |tool: &str, argument: &str| -> Vec<Value> {
        let tool = tool_named(tool).expect("the tool");
        tool.schema["properties"][argument]["enum"]
            .as_array()
            .expect("choices")
            .clone()
    };
    let place = |tool: &str, argument: &str, choice: &Value| {
        let arguments = json!({argument: choice});
        settings_place(tool, arguments.as_object().expect("arguments"))
    };
    let without_page: Vec<Value> = choices("agentz_settings_set", "key")
        .into_iter()
        .filter(|key| place("agentz_settings_set", "key", key).is_none())
        .collect();
    assert_eq!(
        json!(without_page),
        json!([
            "is_sidebar_hidden",
            "last_editor",
            "scope",
            "stats_filters",
            "thread_panel_items",
            "thread_panel_order",
            "thread_panel_parts",
            "usage_filters",
        ])
    );
    let sections: Vec<Option<SettingsPlace>> = choices("agentz_settings_use_shared", "section")
        .iter()
        .map(|section| place("agentz_settings_use_shared", "section", section))
        .collect();
    assert_eq!(
        sections,
        [
            Some(SettingsPlace::ThreadTitles),
            Some(SettingsPlace::Storage),
            Some(SettingsPlace::Skills),
            Some(SettingsPlace::McpServers),
        ]
    );
}

/// The machine a call may name: another to change on every tool a server runs, the one a
/// target tool acts on, and none where only the app or a card does it.
#[test]
fn tools_take_a_machine_only_where_it_is_used() {
    for tool in TOOLS.iter() {
        let machine = &tool.schema["properties"]["machine"];
        let is_targets = super::super::MACHINE_TARGET_TOOLS.contains(&tool.name);
        let runs_here = super::super::APP_TOOLS.contains(&tool.name) || tool.tier == Tier::Card;
        if runs_here && !is_targets {
            assert!(machine.is_null(), "{}", tool.name);
        } else {
            assert_eq!(*machine != super::machine(), is_targets, "{}", tool.name);
        }
    }
    for name in super::super::MACHINE_TARGET_TOOLS
        .iter()
        .chain(&super::super::APP_TOOLS)
    {
        assert!(tool_named(name).is_some(), "{name}");
    }
}

/// The declared definitions together fit a `tools/list` bound the agents' own tools
/// already keep ([`crate::server::tools::catalog::DECLARED_LIMIT`]).
#[test]
fn the_declared_definitions_fit_the_budget() {
    let definitions: Vec<Value> = TOOLS.iter().map(|tool| tool.definition()).collect();
    let bytes = serde_json::to_string(&definitions).expect("JSON").len();
    assert!(
        bytes <= crate::server::tools::catalog::DECLARED_LIMIT,
        "the catalog declares {bytes} bytes"
    );
}
