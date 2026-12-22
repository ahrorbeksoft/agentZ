//! Tests of what the composer shows while a session opens: the thread's settings, never the
//! agent's own on the way to them.

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::SessionDefaults;

use super::models::mock_models;
use super::*;

fn choices(model: &str, effort: &str) -> SessionDefaults {
    SessionDefaults {
        mode: None,
        config_options: [("model", model), ("effort", effort)]
            .map(|(id, value)| {
                (
                    acp::SessionConfigId::new(id),
                    acp::SessionConfigOptionValue::value_id(value.to_string()),
                )
            })
            .to_vec(),
    }
}

fn label(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| {
        let label = view.who_answers_label(cx);
        format!("{} {}", label.model_name, label.rest.unwrap_or_default())
    })
}

/// A session opens on the agent's own model and effort, then takes the thread's one at a time.
/// The chip shows the thread's all along: before the session's options are in, while they're
/// the agent's, half set, and once they're set.
#[gpui::test]
fn the_chip_never_shows_the_agents_own_model_as_a_session_opens(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    cx.update(|_, cx| install_agents(&client, &[("mock", "Mock")], cx));
    let mut accounts = first_account(None);
    if let Some(account) = accounts.account_mut(AccountId(1)) {
        account.settings.known_config_options = mock_models("haiku", true);
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let set = |options: Vec<acp::SessionConfigOption>,
               opening: Option<SessionDefaults>,
               cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.config_options = options;
                    state.opening_choices = opening;
                },
                cx,
            )
        });
        cx.run_until_parked();
        label(&view, cx)
    };

    let target = || Some(choices("opus", "low"));
    let settled = set(set_to("opus", "low"), None, cx);
    assert!(settled.starts_with("Opus 5.5"), "{settled}");
    // Nothing from the session yet: the thread's own, not its account's last model.
    assert_eq!(set(Vec::new(), target(), cx), settled);
    // The agent's own model and effort.
    assert_eq!(set(set_to("sonnet", "high"), target(), cx), settled);
    // The model is in, and the effort isn't.
    assert_eq!(set(set_to("opus", "high"), target(), cx), settled);
    // A model the agent no longer offers isn't promised: the session's own shows.
    let gone = set(set_to("sonnet", "low"), Some(choices("gone", "low")), cx);
    assert!(gone.starts_with("Sonnet 4.6"), "{gone}");
}

/// The mock's options with a model and effort in use.
fn set_to(model: &str, effort: &str) -> Vec<acp::SessionConfigOption> {
    let mut options = mock_models(model, true);
    for option in &mut options {
        if option.id.0.as_ref() == "effort"
            && let acp::SessionConfigKind::Select(select) = &mut option.kind
        {
            select.current_value = acp::SessionConfigValueId::new(effort.to_string());
        }
    }
    options
}
