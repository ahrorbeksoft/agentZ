//! Devin's fusion model grammar end to end (`design/devin-fusion`, plan §6):
//! `agentz_agent_capabilities`' `fusion` section over `MOCK_MODELS_FILE`, launching on a
//! pairing with `sidekick`, a `model` asking for `fusion` or a lead, the shared
//! `default_fusion` and each account's remembered sidekick, and a requested effort the
//! target model doesn't have failing the launch as `effort_unavailable` instead of running
//! at another. The catalog is `agent_thread/test_support/devin_models.json` (the trimmed
//! fixture) or `design/devin-fusion/session-new.json` (the whole recorded session/new).

use std::path::PathBuf;

use agentz_protocol::models::ModelGrammar;

use super::*;

/// The trimmed Devin catalog the tests run against.
fn models_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../agent_thread/test_support/devin_models.json")
}

/// The whole recorded session/new.
fn models_recording() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../design/devin-fusion/session-new.json")
}

/// The mock agent speaking Devin's model grammar over a `MOCK_MODELS_FILE` catalog.
fn devin_agent(models_file: PathBuf) -> Option<AgentCommand> {
    assert!(
        models_file.is_file(),
        "{} not present",
        models_file.display()
    );
    let mut command = mock_agent()?;
    command.env.insert(
        "MOCK_MODELS_FILE".into(),
        models_file.to_string_lossy().into_owned(),
    );
    Some(command)
}

/// A server whose mock runs the Devin model catalog, with a project and a ready thread.
async fn devin_server(models_file: PathBuf) -> Option<(TestServer, TestClient, ThreadId)> {
    let mut description = mock_accounts();
    description.model_grammar = ModelGrammar::Devin;
    let server = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        devin_agent(models_file)?,
        description,
    )?;
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    // The account's advertised models come from what its session reported.
    client
        .wait_until(|client| {
            client.events.iter().any(|event| match event {
                Event::Accounts(update) => update
                    .changed
                    .get(&AgentId::new("mock"))
                    .and_then(|accounts| accounts.account(AccountId(1)))
                    .is_some_and(|account| !account.settings.known_config_options.is_empty()),
                _ => false,
            })
        })
        .await;
    Some((server, client, thread))
}

/// A delegated task in wait mode: its result once the task ends.
async fn delegate(client: &mut TestClient, parent: ThreadId, arguments: Value) -> Value {
    let mut arguments = arguments;
    arguments["mode"] = json!("wait");
    client
        .tool(parent, "agentz_subthread_start", arguments)
        .await
}

/// The ids a capabilities list (`models`, `fusion.leads`, …) names, in order.
fn ids(list: &Value) -> Vec<String> {
    list.as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry["id"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// `agentz_subthread_start`'s failure as the tool's failure value.
async fn refusal(client: &mut TestClient, parent: ThreadId, arguments: Value) -> Value {
    let result = client
        .call_tool(
            ToolCaller::Thread(parent),
            "agentz_subthread_start",
            arguments,
        )
        .await;
    assert!(
        result.is_error,
        "agentz_subthread_start succeeded: {}",
        result.value
    );
    result.value
}

#[tokio::test(flavor = "multi_thread")]
async fn capabilities_advertise_fusion() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let capabilities = client
        .tool(thread, "agentz_agent_capabilities", json!({}))
        .await;
    let agent = &capabilities["agents"][0];
    // The `fusion-` pairings fold into `fusion`; every name loses its effort words.
    assert_eq!(
        ids(&agent["models"]),
        [
            "swe-2-high",
            "swe-2-flash-medium",
            "claude-opus-5-5-medium",
            "claude-sonnet-5-5-medium",
            "gemini-4-neon-high",
            "claude-opus-4-6",
            "claude-opus-4-6-thinking",
        ]
    );
    assert_eq!(agent["models"][0]["name"], json!("SWE-2"));
    assert_eq!(agent["models"][4]["name"], json!("Gemini 4 Neon"));
    assert_eq!(
        agent["models"][6]["name"],
        json!("Claude Opus 4.6 Thinking")
    );
    assert_eq!(
        agent["fusion"]["leads"],
        json!([
            {"id": "claude-opus-5-5", "name": "Claude Opus 5.5"},
            {"id": "claude-sonnet-5-5", "name": "Claude Sonnet 5.5"},
        ])
    );
    // A sidekick's name keeps its effort: SWE-2 Medium and SWE-2 High differ by it.
    assert_eq!(
        agent["fusion"]["sidekicks"],
        json!([
            {"id": "swe-2-medium", "name": "SWE-2 Medium"},
            {"id": "swe-2-high", "name": "SWE-2 High"},
            {"id": "claude-sonnet-5-5-medium", "name": "Claude Sonnet 5.5 Medium"},
        ])
    );
    // A model never pairs with itself: the one combination Devin doesn't make.
    assert_eq!(
        agent["fusion"]["unpaired"],
        json!([["claude-sonnet-5-5", "claude-sonnet-5-5-medium"]])
    );
    assert_eq!(agent["fusion"]["default"], json!(null));
    assert_eq!(ids(&agent["efforts"]), ["medium", "high", "max"]);
    assert!(agent.get("effortsDependOnModel").is_none(), "{agent}");
    // One account is nothing to choose between, so no `accounts` list.
    assert!(agent.get("accounts").is_none(), "{agent}");
}

/// The whole recorded session/new, as `devin-models.js` counted it: 67 plain models,
/// 11 leads, 11 sidekicks and 3 combinations Devin doesn't make.
#[tokio::test(flavor = "multi_thread")]
async fn capabilities_advertise_the_recording() {
    let Some((_server, mut client, thread)) = devin_server(models_recording()).await else {
        return;
    };
    let capabilities = client
        .tool(thread, "agentz_agent_capabilities", json!({}))
        .await;
    let agent = &capabilities["agents"][0];
    assert_eq!(agent["models"].as_array().map(Vec::len), Some(67));
    assert_eq!(agent["fusion"]["leads"].as_array().map(Vec::len), Some(11));
    assert_eq!(
        agent["fusion"]["sidekicks"].as_array().map(Vec::len),
        Some(11)
    );
    assert_eq!(
        agent["fusion"]["unpaired"].as_array().map(Vec::len),
        Some(3)
    );
    // The session's current model and effort, straight from the recording.
    assert_eq!(ids(&agent["efforts"]), ["medium", "high", "max"]);
    assert_eq!(agent["fusion"]["default"], json!(null));
}

/// `model` + `sidekick` runs that pairing, and `effort` lands on the lead's choices.
#[tokio::test(flavor = "multi_thread")]
async fn a_pairing_launch_echoes_its_settings() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let done = delegate(
        &mut client,
        thread,
        json!({
            "task": "settings",
            "model": "Claude Opus 5.5",
            "sidekick": "swe-2-high",
            "effort": "max",
        }),
    )
    .await;
    assert_eq!(done["status"], json!("completed"), "{done}");
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-high max")
    );
}

/// `model: "fusion"` is the default pairing; a lead alone takes the default's sidekick while
/// it pairs with it, then the account's remembered one once a launch chose another.
#[tokio::test(flavor = "multi_thread")]
async fn a_lead_alone_uses_the_default_then_the_remembered_sidekick() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let mock = AgentId::new("mock");
    client
        .ok(Request::UpdateSharedAccountSettings {
            agent_id: mock.clone(),
            change: AgentSettingsChange::SetDefaultFusion(Some(
                "fusion-claude-opus-5-5-medium-sidekick-swe-2-high".into(),
            )),
        })
        .await;
    let capabilities = client
        .tool(thread, "agentz_agent_capabilities", json!({}))
        .await;
    assert_eq!(
        capabilities["agents"][0]["fusion"]["default"],
        json!({"lead": "claude-opus-5-5", "sidekick": "swe-2-high"})
    );

    // "fusion" is exactly the default pairing.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "fusion"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-high medium"),
        "{done}"
    );

    // A lead alone takes the default pairing's sidekick while it pairs with it.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "claude-sonnet-5-5"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-sonnet-5-5-high-sidekick-swe-2-high high"),
        "{done}"
    );

    // Naming another sidekick once is remembered for the lead, and wins over the default's.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "claude-opus-5-5", "sidekick": "SWE-2 Medium"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-medium medium"),
        "{done}"
    );
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "claude-opus-5-5"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-medium medium"),
        "{done}"
    );

    // Without a sidekick an ordinary name stays ordinary: "Claude Opus 5.5" is the plain
    // model, not a fusion lead.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "Claude Opus 5.5"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: claude-opus-5-5-medium medium"),
        "{done}"
    );
}

/// An effort the target model offers goes to it even when the calling session's model
/// doesn't (SWE-2 has no low; Gemini 4 Neon does).
#[tokio::test(flavor = "multi_thread")]
async fn an_effort_for_the_target_model() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "gemini-4-neon-high", "effort": "low"}),
    )
    .await;
    assert_eq!(done["status"], json!("completed"), "{done}");
    assert_eq!(done["summary"], json!("Settings: gemini-4-neon-high low"));

    // With two models' efforts learned and different, the capabilities say so.
    let capabilities = client
        .tool(thread, "agentz_agent_capabilities", json!({}))
        .await;
    assert_eq!(
        capabilities["agents"][0]["effortsDependOnModel"],
        json!(true)
    );
}

/// An effort the target model doesn't offer fails the launch rather than running at another:
/// at the session when its efforts aren't known yet, at the tool call once they are.
#[tokio::test(flavor = "multi_thread")]
async fn an_effort_the_model_doesnt_have_fails() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    // Gemini 4 Neon's efforts aren't learned yet: "max" goes through to the session, whose
    // real model rejects it, and the launch fails with what it does offer instead of
    // prompting it at high.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "write a haiku", "model": "gemini-4-neon-high", "effort": "max"}),
    )
    .await;
    assert_eq!(done["status"], json!("failed"), "{done}");
    let summary = done["summary"].as_str().unwrap_or_default();
    assert!(
        summary.contains("effort_unavailable") && summary.contains("low, medium, high, xhigh"),
        "{done}"
    );

    // Its efforts are learned now, so the same ask fails before a session even opens.
    let result = client
        .call_tool(
            ToolCaller::Thread(thread),
            "agentz_subthread_start",
            json!({"task": "write a haiku", "model": "gemini-4-neon-high", "effort": "max"}),
        )
        .await;
    assert!(result.is_error, "{result:?}");
    assert_eq!(result.value["code"], json!("effort_unavailable"));
    assert!(
        result.value["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Its efforts: low, medium, high, xhigh"),
        "{result:?}"
    );
}

/// `sidekick` needs a `model` and a Devin agent; a pair Devin doesn't make, a `fusion` with
/// no default and an unknown model are compact failures.
#[tokio::test(flavor = "multi_thread")]
async fn launch_args_are_checked() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let message = |value: &Value| value["message"].as_str().unwrap_or_default().to_string();

    let failure = refusal(
        &mut client,
        thread,
        json!({"task": "hi", "sidekick": "swe-2-high"}),
    )
    .await;
    assert!(
        message(&failure).contains("sidekick needs a model"),
        "{failure}"
    );

    // A model never leads or follows itself.
    let failure = refusal(
        &mut client,
        thread,
        json!({"task": "hi", "model": "claude-sonnet-5-5", "sidekick": "claude-sonnet-5-5-medium"}),
    )
    .await;
    assert_eq!(failure["code"], json!("model_unavailable"));
    assert_eq!(
        message(&failure),
        "mock has no pairing of claude-sonnet-5-5 with claude-sonnet-5-5-medium. Its \
         sidekicks for claude-sonnet-5-5: swe-2-medium, swe-2-high."
    );

    let failure = refusal(
        &mut client,
        thread,
        json!({"task": "hi", "model": "fusion"}),
    )
    .await;
    assert_eq!(
        message(&failure),
        "mock has no default fusion pairing. Name a lead and a sidekick."
    );

    let failure = refusal(
        &mut client,
        thread,
        json!({"task": "hi", "model": "nonexistent"}),
    )
    .await;
    assert!(
        message(&failure).contains("mock has no model nonexistent. Its models: "),
        "{failure}"
    );

    // A value that merely reads as a pairing isn't repaired into one: the error names the
    // models and leads, never the pairings' full ids.
    let failure = refusal(
        &mut client,
        thread,
        json!({"task": "hi", "model": "fusion-claude-opus-5-5-sidekick-swe-2-medium"}),
    )
    .await;
    assert_eq!(failure["code"], json!("model_unavailable"));
    let detail = message(&failure);
    let models = detail.split("Its models: ").nth(1).unwrap_or_default();
    assert!(!models.contains("fusion-"), "{failure}");
    assert_eq!(
        models,
        "SWE-2, SWE-2 Flash, Claude Opus 5.5, Claude Sonnet 5.5, Gemini 4 Neon, \
         Claude Opus 4.6, Claude Opus 4.6 Thinking, Fusion: Claude Opus 5.5, \
         Claude Sonnet 5.5."
    );

    // An agent on the plain grammar has no sidekicks at all.
    let Some(plain) = TestServer::start() else {
        return;
    };
    let mut client = plain.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(plain.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let failure = refusal(
        &mut client,
        thread,
        json!({"task": "hi", "model": "opus", "sidekick": "haiku"}),
    )
    .await;
    assert_eq!(message(&failure), "mock has no fusion sidekicks.");
}

/// Full fusion ids, plain ids and plain or stripped display names all resolve.
#[tokio::test(flavor = "multi_thread")]
async fn model_values_and_names() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let done = delegate(
        &mut client,
        thread,
        json!({
            "task": "settings",
            "model": "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        }),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-high medium"),
        "{done}"
    );
    // A `sidekick` swaps a full fusion id's own.
    let done = delegate(
        &mut client,
        thread,
        json!({
            "task": "settings",
            "model": "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
            "sidekick": "swe-2-medium",
        }),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-medium medium"),
        "{done}"
    );
    // Plain names, and the effort-stripped names capabilities shows, resolve to the value.
    for (requested, expected) in [
        ("Claude Opus 4.6 Thinking", "claude-opus-4-6-thinking"),
        ("SWE-2 Flash", "swe-2-flash-medium"),
        ("SWE-2", "swe-2-high"),
    ] {
        let done = delegate(
            &mut client,
            thread,
            json!({"task": "settings", "model": requested}),
        )
        .await;
        assert_eq!(
            done["summary"],
            json!(format!("Settings: {expected} {}", effort_of(expected))),
            "{done}"
        );
    }
}

/// The effort the model's Thinking starts on, as `devin_models.json`'s catalog says it.
fn effort_of(model: &str) -> &'static str {
    match model {
        // Claude Opus 4.6 Thinking only offers none.
        "claude-opus-4-6-thinking" => "none",
        "swe-2-high" => "high",
        _ => "medium",
    }
}

/// Hidden models leave `models` and `fusion` out but still launch when named exactly.
#[tokio::test(flavor = "multi_thread")]
async fn hidden_models_stay_launchable() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let mock = AgentId::new("mock");
    client
        .ok(Request::SetModelPreferences(BTreeMap::from([(
            mock.clone(),
            ModelPreferences {
                hidden: [
                    "swe-2-high".to_string(),
                    "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium".to_string(),
                ]
                .into_iter()
                .collect(),
                ..ModelPreferences::default()
            },
        )])))
        .await;
    let capabilities = client
        .tool(thread, "agentz_agent_capabilities", json!({}))
        .await;
    let agent = &capabilities["agents"][0];
    assert!(!ids(&agent["models"]).iter().any(|id| id == "swe-2-high"));
    // A hidden pairing is a combination left out; the sidekick stays for other leads'
    // pairs, and Sonnet leads the shown list now that Opus's first pair is hidden.
    assert_eq!(
        agent["fusion"]["unpaired"],
        json!([
            ["claude-sonnet-5-5", "claude-sonnet-5-5-medium"],
            ["claude-opus-5-5", "swe-2-medium"],
        ])
    );

    // A bare lead ask resolves among the shown pairings: Opus Medium hidden, it picks
    // Opus High — agreeing with what the picker's lead row offers.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "claude-opus-5-5"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-high medium"),
        "{done}"
    );

    // Naming hidden models still launches them.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "swe-2-high"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: swe-2-high high"),
        "{done}"
    );
    let done = delegate(
        &mut client,
        thread,
        json!({
            "task": "settings",
            "model": "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        }),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-medium medium"),
        "{done}"
    );
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "claude-opus-5-5", "sidekick": "swe-2-medium"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-medium medium"),
        "{done}"
    );
}

/// The remembered sidekick and learned efforts are the account's own.
#[tokio::test(flavor = "multi_thread")]
async fn fusion_memory_is_per_account() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let mock = AgentId::new("mock");
    let Response::AccountAdded(side) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    // A launch on an account only names models its own sessions have reported.
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "account": 2}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: swe-2-high high"),
        "{done}"
    );
    // Account 2 launches on a pairing; only it remembers the sidekick.
    let done = delegate(
        &mut client,
        thread,
        json!({
            "task": "settings",
            "account": 2,
            "model": "claude-opus-5-5",
            "sidekick": "swe-2-high",
        }),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-high medium"),
        "{done}"
    );
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "model": "claude-opus-5-5"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-medium medium"),
        "{done}"
    );
    let done = delegate(
        &mut client,
        thread,
        json!({"task": "settings", "account": 2, "model": "claude-opus-5-5"}),
    )
    .await;
    assert_eq!(
        done["summary"],
        json!("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-high medium"),
        "{done}"
    );

    // And in capabilities each account's entry only gets `sameAsAgent` when it offers what
    // the agent's does.
    let capabilities = client
        .tool(thread, "agentz_agent_capabilities", json!({}))
        .await;
    let accounts = capabilities["agents"][0]["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(accounts.len(), 2);
    assert_eq!(accounts[0]["account"], json!("1"));
    assert_eq!(accounts[0]["sameAsAgent"], json!(true));
    assert_eq!(accounts[1]["account"], json!(side.to_string()));
    // Account 2's known options are its own session's once it has run; same catalog, so the
    // same offering.
    assert_eq!(accounts[1]["sameAsAgent"], json!(true));
}

/// `agentz_thread_launch` takes the same `model`/`sidekick`/`effort` as `agentz_subthread_start`.
#[tokio::test(flavor = "multi_thread")]
async fn thread_launch_takes_a_pairing() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let launched = client
        .tool(
            thread,
            "agentz_thread_launch",
            json!({
                "prompt": "settings",
                "title": "Paired",
                "model": "claude-sonnet-5-5",
                "sidekick": "swe-2-medium",
                "effort": "low",
            }),
        )
        .await;
    let launched = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    let connection = ConnectionId::Thread(launched);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let view = client.thread(connection);
            !view.is_working()
                && agent_text(view)
                    .contains("Settings: fusion-claude-sonnet-5-5-high-sidekick-swe-2-medium low")
        })
        .await;
}

/// Picking another sidekick of the same lead keeps the session's effort: the model change
/// resets Thinking to the lead's, so the session's own is sent again once the model's
/// answer lands.
#[tokio::test(flavor = "multi_thread")]
async fn a_sidekick_pick_keeps_the_sessions_effort() {
    let Some((_server, mut client, thread)) = devin_server(models_fixture()).await else {
        return;
    };
    let connection = ConnectionId::Thread(thread);
    let set = |config_id: &str, value: &str| Request::SetConfigOption {
        connection,
        config_id: acp::SessionConfigId::new(config_id),
        value: acp::SessionConfigOptionValue::value_id(value.to_string()),
    };
    client
        .ok(set(
            "model",
            "fusion-claude-opus-5-5-medium-sidekick-swe-2-high",
        ))
        .await;
    client.ok(set("thought_level", "max")).await;
    client
        .ok(set(
            "model",
            "fusion-claude-opus-5-5-medium-sidekick-swe-2-medium",
        ))
        .await;
    client.prompt_and_wait(thread, "settings").await;
    client
        .wait_until(|client| {
            agent_text(client.thread(connection))
                .contains("Settings: fusion-claude-opus-5-5-medium-sidekick-swe-2-medium max")
        })
        .await;
}

/// The Speed a task ran on, started from `parent`.
async fn speed_of_task(client: &mut TestClient, parent: ThreadId, arguments: Value) -> String {
    let done = delegate(client, parent, arguments).await;
    assert_eq!(done["status"], json!("completed"), "{done}");
    let task = ThreadId(done["threadId"].as_u64().expect("a task id"));
    client.wait_until_ready(task).await;
    speed_of(client, task).expect("the model has speeds")
}

fn speed_of(client: &TestClient, thread: ThreadId) -> Option<String> {
    client
        .thread(ConnectionId::Thread(thread))
        .config_options()
        .iter()
        .find(|option| &*option.id.0 == "speed")
        .and_then(|option| match &option.kind {
            acp::SessionConfigKind::Select(select) => Some(select.current_value.0.to_string()),
            _ => None,
        })
}

/// A task takes the speed of the thread that starts it, not the one last picked in some other
/// thread; on another model it starts at the agent's own. A speed set in Settings comes first.
#[tokio::test(flavor = "multi_thread")]
async fn a_task_takes_its_threads_speed() {
    let Some((_server, mut client, standard)) = devin_server(models_fixture()).await else {
        return;
    };
    let project_id = client
        .project_thread(standard)
        .map(|thread| thread.project_id)
        .expect("the thread");
    let fast = client.create_thread_in(project_id).await;
    client.wait_until_ready(fast).await;
    client
        .ok(Request::SetConfigOption {
            connection: ConnectionId::Thread(fast),
            config_id: acp::SessionConfigId::new("speed"),
            value: acp::SessionConfigOptionValue::value_id("ultrafast".to_string()),
        })
        .await;
    client
        .wait_until(|client| speed_of(client, fast).as_deref() == Some("ultrafast"))
        .await;

    let hello = json!({"task": "hello"});
    let speed = speed_of_task(&mut client, standard, hello.clone()).await;
    assert_eq!(speed, "standard");
    let speed = speed_of_task(&mut client, fast, hello.clone()).await;
    assert_eq!(speed, "ultrafast");
    let another_model = json!({"task": "hello", "model": "swe-2-flash-medium"});
    let speed = speed_of_task(&mut client, fast, another_model).await;
    assert_eq!(speed, "standard");

    client
        .ok(Request::UpdateAgentSettings {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
            change: AgentSettingsChange::SetDefaultConfigOption {
                config_id: "speed".into(),
                value: Some(acp::SessionConfigOptionValue::value_id(
                    "ultrafast".to_string(),
                )),
            },
        })
        .await;
    let speed = speed_of_task(&mut client, standard, hello).await;
    assert_eq!(speed, "ultrafast");
}
