//! The catalog's settings and storage: the app's own settings and Shared's through
//! [`AppCall`], this machine's Storage page, terminal shell and thread order through
//! `Request::*`, projects' name and icon, workspaces, usage stats and artifacts, and the
//! activity log itself.

use serde_json::{Map, Value, json};

use agentz_protocol::agents::AgentId;
use agentz_protocol::artifacts::{ArtifactId, DesignSettings};
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::setup::{AppCall, SharedCall};
use agentz_protocol::storage::{CleanupRules, StorageCache};
use agentz_protocol::usage_stats::{ModelPrice, UsageRange, UsageStatsQuery};
use agentz_protocol::workspace::WorkspaceRemoval;
use agentz_protocol::{Request, Response};
use projects::ThreadOrder;

use agentz_protocol::setup::APP_SETTING_KEYS;

use super::{
    CatalogAction, Failure, Server, Tool, arg, bare, failure, invalid, request, request_then,
    via_app,
};

/// The settings tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_settings_get" => Some(settings_get(server, arguments)),
        "agentz_settings_set" => Some(settings_set(server, arguments)),
        "agentz_terminal_shell" => Some(terminal_shell(arguments)),
        "agentz_title_generation_set" => Some(title_generation_set(server, arguments)),
        "agentz_storage_status" => Some(storage_status()),
        "agentz_cleanup_rules" => Some(cleanup_rules(server, arguments)),
        "agentz_clean_up_now" => Some(clean_up_now()),
        "agentz_clean_build_output" => Some(clean_build_output(server, arguments)),
        "agentz_storage_clear" => Some(storage_clear(server, arguments)),
        "agentz_project_rename" => Some(project_rename(server, arguments)),
        "agentz_project_icon" => Some(project_icon(server, arguments)),
        "agentz_workspace_remove" => Some(workspace_remove(server, arguments)),
        "agentz_usage_stats" => Some(usage_stats(server, arguments)),
        "agentz_model_price" => Some(model_price(server, arguments)),
        "agentz_artifact_delete" => Some(artifact_delete(server, arguments)),
        "agentz_activity_list" => Some(activity_list(server, arguments)),
        "agentz_thread_order" => Some(thread_order(arguments)),
        _ => None,
    }
}

/// The `key` a `settings_*` call names.
fn key(arguments: &Map<String, Value>) -> Result<String, Failure> {
    let key = arg::text(arguments, "key");
    if key.is_empty() {
        Err(invalid("key can't be empty."))
    } else {
        Ok(key)
    }
}

/// The server-kept settings `settings_get`/`_set` name.
pub(super) const SERVER_KEYS: [&str; 12] = [
    "thread_order",
    "terminal_shell",
    "title_generation",
    "cleanup_rules",
    "model_preferences",
    "acp_v2",
    "prompt_suggestions",
    "continue_after_restarts",
    "native_subagents",
    "subthread_limit",
    "auto_archive",
    "design_settings",
];

fn settings_get(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let key = key(arguments)?;
    let shared = arg::opt_text(arguments, "scope").as_deref() == Some("shared");
    // The server-kept keys answer from the server itself; Shared's from the app.
    let value = match key.as_str() {
        "thread_order" if !shared => serde_json::to_value(match server.projects.thread_order() {
            ThreadOrder::LastActivity => "last_activity",
            ThreadOrder::Created => "created",
        })
        .unwrap_or_default(),
        "terminal_shell" if !shared => {
            serde_json::to_value(&server.chosen_shell).unwrap_or_default()
        }
        "title_generation" if !shared => {
            serde_json::to_value(&server.title_generation.settings).unwrap_or_default()
        }
        "cleanup_rules" if !shared => {
            serde_json::to_value(&server.storage.cleanup.rules).unwrap_or_default()
        }
        "model_preferences" if !shared => {
            serde_json::to_value(&server.model_preferences).unwrap_or_default()
        }
        "acp_v2" if !shared => json!(server.acp_v2),
        "prompt_suggestions" if !shared => json!(server.prompt_suggestions),
        "continue_after_restarts" if !shared => json!(server.restarts.enabled),
        "native_subagents" if !shared => json!(server.native_subagents),
        "subthread_limit" if !shared => json!(server.subthread_limit),
        "auto_archive" if !shared => json!(server.auto_archive_days),
        "design_settings" if !shared => {
            serde_json::to_value(server.artifacts.design_settings()).unwrap_or_default()
        }
        "title_generation" => {
            return Ok(via_app(
                String::new(),
                Vec::new(),
                String::new(),
                AppCall::Shared(SharedCall::GetTitleGeneration),
                None,
            ));
        }
        "cleanup_rules" => {
            return Ok(via_app(
                String::new(),
                Vec::new(),
                String::new(),
                AppCall::Shared(SharedCall::GetCleanupRules),
                None,
            ));
        }
        key if APP_SETTING_KEYS.contains(&key) => {
            return Ok(via_app(
                String::new(),
                Vec::new(),
                String::new(),
                AppCall::GetSetting {
                    key: key.to_string(),
                },
                None,
            ));
        }
        _ => {
            return Err(invalid(format!(
                "key must be one of the app's settings or {SERVER_KEYS:?}."
            )));
        }
    };
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        Box::new(move |server: &mut Server, finish| {
            finish(server, Ok(json!({"key": key, "value": value})));
        }),
    ))
}

fn settings_set(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let key = key(arguments)?;
    if !arg::has(arguments, "value") {
        return Err(invalid("value is required (null clears what takes it)."));
    }
    let value = arguments["value"].clone();
    // The server-kept keys route to the dedicated actions, so their own checks run.
    match key.as_str() {
        "thread_order" => {
            let mut routed = Map::new();
            routed.insert("order".to_string(), value);
            return thread_order(&routed);
        }
        "terminal_shell" => {
            let mut routed = Map::new();
            routed.insert("shell".to_string(), value);
            return terminal_shell(&routed);
        }
        "title_generation" => {
            let Some(patch) = value.as_object() else {
                return Err(invalid("value is a title-generation object."));
            };
            let mut routed = patch.clone();
            if let Some(scope) = arguments.get("scope") {
                routed.insert("scope".to_string(), scope.clone());
            }
            return title_generation_set(server, &routed);
        }
        "cleanup_rules" => {
            let mut routed = Map::new();
            routed.insert("rules".to_string(), value);
            if let Some(scope) = arguments.get("scope") {
                routed.insert("scope".to_string(), scope.clone());
            }
            return cleanup_rules(server, &routed);
        }
        "model_preferences" => {
            let preferences: std::collections::BTreeMap<AgentId, ModelPreferences> =
                serde_json::from_value(value.clone())
                    .map_err(|error| invalid(format!("model_preferences: {error}")))?;
            return Ok(server_setting(
                "model_preferences",
                Request::SetModelPreferences(preferences),
                value,
            ));
        }
        "acp_v2" => {
            let enabled: bool = serde_json::from_value(value.clone())
                .map_err(|error| invalid(format!("acp_v2: {error}")))?;
            return Ok(server_setting("acp_v2", Request::SetAcpV2(enabled), value));
        }
        "prompt_suggestions" => {
            let enabled: bool = serde_json::from_value(value.clone())
                .map_err(|error| invalid(format!("prompt_suggestions: {error}")))?;
            return Ok(server_setting(
                "prompt_suggestions",
                Request::SetPromptSuggestions(enabled),
                value,
            ));
        }
        "continue_after_restarts" => {
            let enabled: bool = serde_json::from_value(value.clone())
                .map_err(|error| invalid(format!("continue_after_restarts: {error}")))?;
            return Ok(server_setting(
                "continue_after_restarts",
                Request::SetContinueAfterRestarts(enabled),
                value,
            ));
        }
        "native_subagents" => {
            let enabled: bool = serde_json::from_value(value.clone())
                .map_err(|error| invalid(format!("native_subagents: {error}")))?;
            return Ok(server_setting(
                "native_subagents",
                Request::SetNativeSubagents(enabled),
                value,
            ));
        }
        "subthread_limit" => {
            let limit: Option<u32> = serde_json::from_value(value.clone())
                .map_err(|error| invalid(format!("subthread_limit: {error}")))?;
            if limit == Some(0) {
                return Err(invalid(
                    "subthread_limit must be at least 1, or null for no limit.",
                ));
            }
            return Ok(server_setting(
                "subthread_limit",
                Request::SetSubthreadLimit(limit),
                value,
            ));
        }
        "auto_archive" => {
            let days: Option<u32> = serde_json::from_value(value.clone())
                .map_err(|error| invalid(format!("auto_archive: {error}")))?;
            return Ok(server_setting(
                "auto_archive",
                Request::SetAutoArchive(days),
                value,
            ));
        }
        "design_settings" => {
            let settings: DesignSettings = serde_json::from_value(value.clone())
                .map_err(|error| invalid(format!("design_settings: {error}")))?;
            return Ok(server_setting(
                "design_settings",
                Request::SetDesignDefaults(settings),
                value,
            ));
        }
        _ => {}
    }
    if !APP_SETTING_KEYS.contains(&key.as_str()) {
        return Err(invalid(format!(
            "key must be one of the app's settings or {SERVER_KEYS:?}."
        )));
    }
    let _ = server;
    let action = via_app(
        format!("Set the app's {key}"),
        vec!["The app's own setting changes on the device the app runs on.".to_string()],
        format!("agentz_settings_set:{key}"),
        AppCall::SetSetting { key: key, value },
        None,
    );
    Ok(action)
}

fn server_setting(key: &str, set: Request, value: Value) -> CatalogAction {
    bare(
        format!("Set this machine's {key}"),
        Vec::new(),
        format!("agentz_settings_set:{key}"),
        request(set, json!({"key": key, "value": value})),
    )
}

fn terminal_shell(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let shell = arguments.get("shell").cloned().unwrap_or(Value::Null);
    let shell: Option<agentz_protocol::terminal::TerminalShell> =
        serde_json::from_value(shell).map_err(|error| invalid(format!("shell: {error}")))?;
    Ok(bare(
        "Set the terminal's shell".to_string(),
        Vec::new(),
        "agentz_terminal_shell".to_string(),
        request_then(
            Request::SetTerminalShell(shell),
            |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::TerminalShells(_)) | Ok(Response::Ok) => {
                            Ok(json!({"set": true}))
                        }
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
    ))
}

fn title_generation_set(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    // A patch: the fields the call leaves out keep what the destination has.
    let mut patch = Map::new();
    for key in ["enabled", "provider", "model", "effort"] {
        if let Some(value) = arguments.get(key).filter(|value| !value.is_null()) {
            patch.insert(key.to_string(), value.clone());
        }
    }
    let patch: agentz_protocol::title_generation::TitleGenerationPatch =
        serde_json::from_value(Value::Object(patch))
            .map_err(|error| invalid(format!("the title settings don't fit: {error}")))?;
    if patch == Default::default() {
        return Err(invalid("Nothing changes: give a title setting."));
    }
    if arg::opt_text(arguments, "scope").as_deref() == Some("shared") {
        let _ = server;
        return Ok(via_app(
            "Set Shared's title generation".to_string(),
            vec!["Every machine that follows Shared titles threads by it.".to_string()],
            "agentz_title_generation_set".to_string(),
            AppCall::Shared(SharedCall::SetTitleGeneration(patch)),
            None,
        ));
    }
    let parsed = patch.applied_to(&server.title_generation.settings);
    Ok(bare(
        "Set this machine's title generation".to_string(),
        Vec::new(),
        "agentz_title_generation_set".to_string(),
        request(
            Request::SetTitleGeneration(parsed),
            json!({"set": "titleGeneration"}),
        ),
    ))
}

fn storage_status() -> Result<CatalogAction, Failure> {
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        Box::new(|server: &mut Server, finish| {
            let storage = &server.storage;
            finish(
                server,
                Ok(json!({
                    "dataFolder": storage.data_folder,
                    "measured": storage.measured,
                    "threads": storage.threads.len(),
                    "checkouts": storage.checkouts.len(),
                    "agents": storage.agents.len(),
                    "registryCache": storage.registry_cache,
                    "serverLog": storage.server_log,
                    "node": storage.node.as_ref().map(|node| node.bytes),
                })),
            );
        }),
    ))
}

fn cleanup_rules(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let rules = arguments.get("rules").cloned().unwrap_or(Value::Null);
    let parsed: CleanupRules =
        serde_json::from_value(rules).map_err(|error| invalid(format!("rules: {error}")))?;
    if arg::opt_text(arguments, "scope").as_deref() == Some("shared") {
        let _ = server;
        return Ok(via_app(
            "Set Shared's cleanup rules".to_string(),
            vec![
                "Worktrees and pastures are removed on their own by it, now and every hour while any is on.".to_string(),
            ],
            "agentz_cleanup_rules".to_string(),
            AppCall::Shared(SharedCall::SetCleanupRules(parsed)),
            None,
        ));
    }
    Ok(bare(
        "Set this machine's cleanup rules".to_string(),
        vec![
            "Worktrees and pastures are removed on their own by it, now and every hour while any is on.".to_string(),
        ],
        "agentz_cleanup_rules".to_string(),
        request(
            Request::SetCleanupRules(parsed),
            json!({"set": "cleanupRules"}),
        ),
    ))
}

fn clean_up_now() -> Result<CatalogAction, Failure> {
    Ok(bare(
        "Clean up now".to_string(),
        Vec::new(),
        "agentz_clean_up_now".to_string(),
        request(Request::CleanUpNow, json!({"cleaned": true})),
    ))
}

fn clean_build_output(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let pasture = arg::opt_text(arguments, "path").map(std::path::PathBuf::from);
    let _ = server;
    Ok(bare(
        match &pasture {
            Some(pasture) => format!("Clean build output of {}", pasture.display()),
            None => "Clean every pasture's build output".to_string(),
        },
        vec![
            "Build output is deleted, the pastures stay; one whose thread is working is skipped."
                .to_string(),
        ],
        "agentz_clean_build_output".to_string(),
        request_then(
            Request::CleanBuildOutput(pasture),
            |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::BuildOutputCleaned(bytes)) => Ok(json!({"freedBytes": bytes})),
                        Ok(Response::Ok) => Ok(json!({"cleaned": true})),
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
    ))
}

fn storage_clear(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let cache = match arg::text(arguments, "cache").as_str() {
        "node" => StorageCache::Node,
        "server_log" => StorageCache::ServerLog,
        "registry_cache" => StorageCache::RegistryCache,
        other => return Err(invalid(format!("cache can't be {other}."))),
    };
    let _ = server;
    Ok(bare(
        match cache {
            StorageCache::Node => "Delete the downloaded Node.js",
            StorageCache::ServerLog => "Clear the server's log",
            StorageCache::RegistryCache => "Clear the registry cache",
        }
        .to_string(),
        Vec::new(),
        format!("agentz_storage_clear:{cache:?}"),
        request(Request::ClearStorage(cache), json!({"cleared": true})),
    ))
}

/// The project `project` names, by its number — the same number the project list shows.
fn project(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<projects::ProjectId, Failure> {
    let id = arg::opt_int(arguments, "project")
        .ok_or_else(|| invalid("project must be the project's number."))?;
    let id = projects::ProjectId(id);
    if server.projects.project(id).is_none() {
        return Err(invalid(format!("There's no project {}.", id.0)));
    }
    Ok(id)
}

fn project_rename(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let project_id = project(server, arguments)?;
    // An empty or missing name goes back to the folder's — the app's "reset".
    let name = arg::opt_text(arguments, "name").unwrap_or_default();
    Ok(bare(
        match name.is_empty() {
            true => "Reset the project's name".to_string(),
            false => format!("Rename the project to \"{name}\""),
        },
        Vec::new(),
        format!("agentz_project_rename:{}", project_id.0),
        request(
            Request::SetProjectName {
                project_id,
                name: name.clone(),
            },
            json!({"renamed": name}),
        ),
    ))
}

fn project_icon(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let project_id = project(server, arguments)?;
    let icon_value = arguments.get("icon").cloned().unwrap_or(Value::Null);
    let icon: Option<projects::ProjectIcon> =
        serde_json::from_value(icon_value).map_err(|error| invalid(format!("icon: {error}")))?;
    Ok(bare(
        "Set the project's icon".to_string(),
        Vec::new(),
        format!("agentz_project_icon:{}", project_id.0),
        request(
            Request::SetProjectIcon { project_id, icon },
            json!({"set": true}),
        ),
    ))
}

fn workspace_remove(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let path = arg::text(arguments, "path");
    let force = arg::boolean(arguments, "force");
    let _ = server;
    Ok(bare(
        format!("Remove the workspace {path}"),
        vec![if force {
            "Uncommitted changes, stashes and commits the project doesn't have go with it."
                .to_string()
        } else {
            "Refused while it has work that would go with it.".to_string()
        }],
        format!("agentz_workspace_remove:{path}"),
        // Removing answers with how it went, not a bare `Ok`: a folder with work it would
        // lose is kept until asked again with `force`.
        request_then(
            Request::RemoveWorkspace {
                path: std::path::PathBuf::from(path),
                force,
            },
            |server, result, finish| {
                let answer = match result {
                    Ok(Response::WorkspaceRemoval(WorkspaceRemoval::Removed)) => {
                        Ok(json!({"removed": true}))
                    }
                    Ok(Response::WorkspaceRemoval(WorkspaceRemoval::NeedsConfirmation(reason))) => {
                        Ok(json!({"removed": false, "needsForce": reason}))
                    }
                    Ok(_) => Err(failure(
                        "orchestration_error",
                        "the request answered with an unexpected response kind".to_string(),
                    )),
                    Err(error) => Err(failure("orchestration_error", error.to_string())),
                };
                finish(server, answer);
            },
        ),
    ))
}

fn usage_stats(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let days: i64 = match arg::opt_text(arguments, "range").as_deref() {
        None | Some("week") => 7,
        Some("day") => 1,
        Some("month") => 30,
        Some("year") => 365,
        Some(range) => return Err(invalid(format!("{range} isn't a range."))),
    };
    let time_zone = arg::opt_text(arguments, "timeZone").unwrap_or_default();
    let mut external = std::collections::BTreeSet::new();
    if let Some(agents) = arguments.get("external") {
        let Some(agents) = agents.as_array() else {
            return Err(invalid("external must be a list of agent ids."));
        };
        for agent in agents {
            let Some(agent) = agent.as_str() else {
                return Err(invalid("external's entries are agent ids."));
            };
            external.insert(AgentId::new(agent));
        }
    }
    let refresh = arg::boolean(arguments, "refresh");
    let _ = server;
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
    let since = today
        .checked_sub(jiff::Span::new().days(days.max(1) - 1))
        .unwrap_or(today);
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        request_then(
            Request::UsageStats(UsageStatsQuery {
                range: UsageRange::Days {
                    since: since.to_string(),
                    until: today.to_string(),
                },
                time_zone,
                external,
                refresh,
            }),
            |server, result, finish| {
                finish(
                    server,
                    match result {
                        Ok(Response::UsageStats(stats)) => Ok(json!({
                            "machineId": stats.machine_id,
                            "scanning": stats.scanning.is_some(),
                            "sources": stats.sources.len(),
                            "periods": serde_json::to_value(&stats.periods).unwrap_or_default(),
                            "sessions": serde_json::to_value(&stats.sessions).unwrap_or_default(),
                        })),
                        Ok(_) => Err(failure("orchestration_error", "unexpected response")),
                        Err(error) => Err(failure("orchestration_error", error.to_string())),
                    },
                );
            },
        ),
    ))
}

fn model_price(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let model = arg::text(arguments, "model");
    // The price object: {input, output, cacheRead?, cacheWrite?} dollars per million,
    // {sameAs: model} to price as another, or null to clear.
    let price: Option<ModelPrice> = match arguments.get("price") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let map = value
                .as_object()
                .ok_or_else(|| invalid("price is an object, or null to clear."))?;
            if let Some(same) = map.get("sameAs") {
                let same = same
                    .as_str()
                    .ok_or_else(|| invalid("sameAs is a model's id."))?;
                Some(ModelPrice::SameAs(same.to_string()))
            } else {
                let dollars = |key: &str| -> Result<f64, Failure> {
                    map.get(key)
                        .and_then(Value::as_f64)
                        .ok_or_else(|| invalid(format!("price.{key} is required, a number.")))
                };
                Some(ModelPrice::PerMillion {
                    input: dollars("input")?,
                    output: dollars("output")?,
                    cache_read: map.get("cacheRead").and_then(Value::as_f64),
                    cache_write: map.get("cacheWrite").and_then(Value::as_f64),
                })
            }
        }
    };
    let _ = server;
    Ok(bare(
        format!("Set the price of {model}"),
        Vec::new(),
        format!("agentz_model_price:{model}"),
        request(
            Request::SetModelPrice { model, price },
            json!({"set": true}),
        ),
    ))
}

fn artifact_delete(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let id = ArtifactId(arg::text(arguments, "id"));
    let artifact = server
        .artifacts
        .get(&id)
        .ok_or_else(|| invalid(format!("There's no artifact {}.", id.0)))?;
    Ok(bare(
        format!("Delete the artifact \"{}\"", artifact.title),
        vec!["It and all its versions are deleted.".to_string()],
        format!("agentz_artifact_delete:{}", id.0),
        request(Request::DeleteArtifact(id), json!({"deleted": true})),
    ))
}

fn activity_list(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let since = arg::opt_int(arguments, "since");
    let entries = server.activities.since(since);
    Ok(bare(
        String::new(),
        Vec::new(),
        String::new(),
        Box::new(move |server: &mut Server, finish| {
            let _ = server;
            finish(
                server,
                Ok(json!({
                    "activity": entries
                        .iter()
                        .map(|entry| serde_json::to_value(entry).unwrap_or_default())
                        .collect::<Vec<_>>(),
                })),
            );
        }),
    ))
}

fn thread_order(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let order = match arg::text(arguments, "order").as_str() {
        "last_activity" => ThreadOrder::LastActivity,
        "created" => ThreadOrder::Created,
        other => return Err(invalid(format!("order can't be {other}."))),
    };
    Ok(bare(
        match order {
            ThreadOrder::LastActivity => "Order threads by latest activity",
            ThreadOrder::Created => "Order threads newest first",
        }
        .to_string(),
        Vec::new(),
        "agentz_thread_order".to_string(),
        request(Request::SetThreadOrder(order), json!({"order": true})),
    ))
}
