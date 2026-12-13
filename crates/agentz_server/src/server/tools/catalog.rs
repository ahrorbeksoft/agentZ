//! The setup catalog: `agentz_tool_search` finds the per-action tools
//! (`tools/catalog/definitions.rs`) and `agentz_tool_call` — or a catalog tool's own name,
//! which a Claude caller is given — runs them. A change needs the thread's own credential
//! (`AGENTZ_TOOL_TOKEN` for the CLI, the session's MCP credential otherwise) and a top-level
//! thread; `Asks` actions first raise a setup card the call waits on (`tools/setup.rs`).
//!
//! Each action runs the same [`Request`] as the Settings change it maps to, dispatched for a
//! client of the server's own ([`Server::run_catalog_request`]), so behavior, events and
//! persistence stay shared; its answer is projected onto the few fields the agent gets.

mod definitions;

use std::sync::atomic::Ordering;

use anyhow::anyhow;
use futures::StreamExt as _;
use futures::channel::mpsc;
use serde_json::{Map, Value, json};

use agentz_protocol::agents::InstallState;
use agentz_protocol::{Request, Response, ServerMessage};

use self::definitions::{Tier, Tool};
use super::super::Client;
use super::setup::{Finish, Start};
use super::{
    Caller, ClientId, Failure, Input, Server, failure, invalid, invalid_with_schema, tool_result,
};

/// The catalog's wrappers, which name the actions rather than act themselves.
pub(super) const SEARCH_TOOL: &str = "agentz_tool_search";
pub(super) const CALL_TOOL: &str = "agentz_tool_call";

/// The most a `tools/call` result carries: the bridge's bound on tool answers.
const RESULT_LIMIT: usize = 8_000;
/// Search answers at most this many tools (t3code's McpToolExposure).
const SEARCH_LIMIT: usize = 10;

/// Whether `name` is a catalog name, routing the call here before the ordinary tools' match.
pub(super) fn is_catalog_tool(name: &str) -> bool {
    name == SEARCH_TOOL || name == CALL_TOOL || definitions::tool(name).is_some()
}

/// `agentz_tool_search`/`agentz_tool_call`'s definitions, appended to `tools/list` by
/// `definitions()`.
pub(super) fn wrapper_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": SEARCH_TOOL,
            "title": "Search agentZ's tools",
            "description": "Find agentZ's tools for agents, accounts, skills, MCP servers, machines, sharing and settings. Returns up to 10 tools with their input schemas; run one with agentz_tool_call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "maxLength": 256,
                        "description": "What to find, such as \"install agent\" or \"delete skill\".",
                    },
                },
                "required": ["query"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        }),
        json!({
            "name": CALL_TOOL,
            "title": "Call an agentZ tool",
            "description": "Run one of agentZ's tools for agents, accounts, skills, MCP servers, machines, sharing and settings, found with agentz_tool_search: its name, and its arguments as an object.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "maxLength": 256,
                        "description": "A tool's name from agentz_tool_search.",
                    },
                    "arguments": {
                        "type": "object",
                        "description": "The tool's arguments, as its inputSchema describes them.",
                    },
                },
                "required": ["name"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": false},
        }),
    ]
}

/// The catalog tools as ordinary MCP definitions, for the one agent that gets them declared.
pub(super) fn catalog_definitions() -> Vec<Value> {
    definitions::tools()
        .iter()
        .map(|tool| tool.definition())
        .collect()
}

impl Server {
    /// Runs a catalog call and answers it, now or once the card it raised is answered or its
    /// action ends. `authenticated` says the raw caller held the session credential, checked
    /// before the caller was resolved.
    pub(super) fn call_catalog(
        &mut self,
        client: ClientId,
        id: u64,
        caller: Caller,
        authenticated: bool,
        name: &str,
        arguments: &Value,
    ) {
        let result = match name {
            SEARCH_TOOL => Some(self.catalog_search(arguments)),
            CALL_TOOL => self.catalog_call(caller, authenticated, arguments, (client, id)),
            _ => self.catalog_run(caller, authenticated, name, arguments, (client, id)),
        };
        self.send_changes();
        if let Some(result) = result {
            self.send_tool_result(client, id, tool_result(result));
        }
    }

    /// `agentz_tool_search`: the catalog tools the query matches, best first (t3code's
    /// ranking: the name itself, then a query token in the name or description), at most
    /// [`SEARCH_LIMIT`] of them and [`RESULT_LIMIT`] bytes, dropping the least-matching
    /// schema as needed.
    fn catalog_search(&self, arguments: &Value) -> Result<Value, Failure> {
        let Some(arguments) = arguments.as_object() else {
            return Err(invalid("The arguments must be an object."));
        };
        if let Some(key) = arguments.keys().find(|key| key.as_str() != "query") {
            return Err(invalid(format!("There is no argument {key}.")));
        }
        let query = match arguments.get("query") {
            Some(Value::String(query)) if !query.trim().is_empty() => query.trim().to_lowercase(),
            Some(Value::String(_)) => return Err(invalid("query can't be empty.")),
            Some(_) => return Err(invalid("query must be a string.")),
            None => {
                return Err(invalid_with_schema(
                    "query is required.",
                    json!({"type": "object", "required": ["query"]}),
                ));
            }
        };
        let tokens: Vec<&str> = query.split_whitespace().collect();
        let mut found: Vec<(u32, Tool)> = definitions::tools()
            .into_iter()
            .filter_map(|tool| {
                // The name itself counts most, as t3code's McpToolExposure ranks.
                if tool.name.eq_ignore_ascii_case(&query) {
                    return Some((100, tool));
                }
                let name = tool.name.to_lowercase();
                let description = tool.description.to_lowercase();
                let score: u32 = tokens
                    .iter()
                    .map(|token| {
                        if name.contains(token) {
                            3
                        } else if description.contains(token) {
                            1
                        } else {
                            0
                        }
                    })
                    .sum();
                (score > 0).then_some((score, tool))
            })
            .collect();
        found.sort_by(|(a, tool_a), (b, tool_b)| {
            b.cmp(a).then_with(|| tool_a.name.cmp(tool_b.name))
        });
        found.truncate(SEARCH_LIMIT);
        let mut tools: Vec<Value> = found.iter().map(|(_, tool)| tool.definition()).collect();
        // The least-matching tools' schemas are the first bytes to go.
        loop {
            let fits = serde_json::to_string(&tools).is_ok_and(|text| text.len() <= RESULT_LIMIT);
            if fits {
                break;
            }
            match tools.iter_mut().rev().find_map(|tool| {
                tool.as_object_mut()
                    .and_then(|tool| tool.remove("inputSchema"))
            }) {
                Some(_) => continue,
                None => break,
            }
        }
        Ok(json!({"tools": tools}))
    }

    /// `agentz_tool_call`: its `name` is a catalog tool's (never a wrapper's) and `arguments`
    /// its call's.
    fn catalog_call(
        &mut self,
        caller: Caller,
        authenticated: bool,
        arguments: &Value,
        waiting: (ClientId, u64),
    ) -> Option<Result<Value, Failure>> {
        let Some(arguments) = arguments.as_object() else {
            return Some(Err(invalid("The arguments must be an object.")));
        };
        if let Some(key) = arguments
            .keys()
            .find(|key| !matches!(key.as_str(), "name" | "arguments"))
        {
            return Some(Err(invalid(format!("There is no argument {key}."))));
        }
        let name = match arguments.get("name") {
            Some(Value::String(name)) if !name.trim().is_empty() => name.trim().to_string(),
            Some(Value::String(_)) => return Some(Err(invalid("name can't be empty."))),
            Some(_) => return Some(Err(invalid("name must be a string."))),
            None => return Some(Err(invalid("name is required."))),
        };
        if name == SEARCH_TOOL || name == CALL_TOOL {
            return Some(Err(invalid(format!(
                "{name} runs by its own name, never through {CALL_TOOL}."
            ))));
        }
        let inner = match arguments.get("arguments") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(inner)) => inner.clone(),
            Some(_) => return Some(Err(invalid("arguments must be an object."))),
        };
        self.catalog_run(caller, authenticated, &name, &Value::Object(inner), waiting)
    }

    /// Runs one catalog action's checks in the design's order (§3: the caller's credential,
    /// a top-level thread, the machine it names, secrets, the tier), then the action: a read
    /// answered now, a change dispatched as the Settings request it is (`Runs`), or the card
    /// the user answers first (`Asks`). `None` when the answer waits on either.
    fn catalog_run(
        &mut self,
        caller: Caller,
        authenticated: bool,
        name: &str,
        arguments: &Value,
        waiting: (ClientId, u64),
    ) -> Option<Result<Value, Failure>> {
        let Some(tool) = definitions::tool(name) else {
            return Some(Err(invalid(format!("There is no tool named {name}."))));
        };
        let Some(arguments) = arguments.as_object() else {
            return Some(Err(invalid("The arguments must be an object.")));
        };
        if let Err(failure) = reject_secrets(arguments) {
            return Some(Err(failure));
        }
        if let Err(message) = check_arguments(&tool.schema, arguments) {
            return Some(Err(invalid_with_schema(message, tool.schema.clone())));
        }
        if let Some(machine) = arguments.get("machine").and_then(Value::as_str)
            && self.is_other_machine(machine)
        {
            return Some(Err(invalid(
                "The catalog changes only this machine for now.",
            )));
        }
        match tool.tier {
            Tier::Read => Some(self.run_catalog_read(&tool)),
            _ => {
                if !authenticated {
                    return Some(Err(failure(
                        "capability_denied",
                        format!(
                            "Changing agentZ takes the session's own credential, which this \
                             call has none of; {name} may only be read that way."
                        ),
                    )));
                }
                let Some(thread_id) = caller.thread_id else {
                    return Some(Err(failure(
                        "capability_denied",
                        "The credential's thread is gone.",
                    )));
                };
                let Some(thread) = self.projects.thread(thread_id) else {
                    return Some(Err(failure(
                        "capability_denied",
                        "The credential's thread is gone.",
                    )));
                };
                if thread.task.is_some() {
                    return Some(Err(failure(
                        "capability_denied",
                        "Only top-level threads change agentZ; tell your parent thread what's \
                         needed.",
                    )));
                }
                let start = match self.catalog_request(&tool, arguments) {
                    Ok(start) => start,
                    Err(failure) => return Some(Err(failure)),
                };
                match tool.tier {
                    Tier::Runs => {
                        let (client, id) = waiting;
                        let finish: Finish = Box::new(move |server, result| {
                            server.send_tool_result(client, id, tool_result(result));
                        });
                        start(self, finish);
                        None
                    }
                    Tier::Asks => {
                        match self.raise_setup_card(thread_id, tool.name, arguments, start, waiting)
                        {
                            Ok(()) => None,
                            Err(failure) => Some(Err(failure)),
                        }
                    }
                    // Reads are answered above, before the credential and thread checks.
                    Tier::Read => Some(Err(failure(
                        "orchestration_error",
                        format!("{name} is no change."),
                    ))),
                }
            }
        }
    }

    /// The read a `Read` tool is, answered straight from the server's state.
    fn run_catalog_read(&self, tool: &Tool) -> Result<Value, Failure> {
        match tool.name {
            "agentz_skill_list" => Ok(json!({
                "skills": self.skills.iter().map(|skill| json!({
                    "name": skill.name,
                    "description": skill.description,
                    "keptOff": skill.kept_off.iter().map(|kept_off| json!({
                        "agentId": kept_off.agent_id.to_string(),
                        "account": super::account_key(kept_off.account),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })),
            "agentz_agent_list" => {
                let snapshot = self.registry_snapshot();
                Ok(json!({
                    "agents": snapshot.agents().iter().map(|agent| json!({
                        "agentId": agent.metadata.id.to_string(),
                        "name": agent.metadata.name,
                        "description": agent.metadata.description,
                        "installState": match &agent.install_state {
                            InstallState::NotInstalled => "not_installed",
                            InstallState::Installing => "installing",
                            InstallState::Installed { .. } => "installed",
                            InstallState::Failed(_) => "failed",
                        },
                    })).collect::<Vec<_>>(),
                }))
            }
            name => Err(failure(
                "orchestration_error",
                format!("{name} is no read."),
            )),
        }
    }

    /// The action's start: the typed [`Request`] the Settings change it maps to takes, checked
    /// against what exists, run by [`Server::run_catalog_request`]. Only a safe projection of
    /// the answer ever reaches the caller.
    fn catalog_request(
        &self,
        tool: &Tool,
        arguments: &Map<String, Value>,
    ) -> Result<Start, Failure> {
        /// A checked argument's string.
        fn text(arguments: &Map<String, Value>, key: &str) -> String {
            arguments
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        }
        match tool.name {
            "agentz_skill_create" => {
                let name = text(arguments, "name");
                let description = text(arguments, "description");
                let body = text(arguments, "body");
                if self.skills.iter().any(|skill| skill.name == name) {
                    return Err(invalid(format!(
                        "There's already a skill named \"{name}\"."
                    )));
                }
                Ok(Box::new(move |server, finish| {
                    server.run_catalog_request(
                        Request::CreateSkill {
                            name: name.clone(),
                            description,
                            body,
                        },
                        move |server, result| {
                            finish(
                                server,
                                result
                                    .map_err(|error| {
                                        failure("orchestration_error", error.to_string())
                                    })
                                    .and_then(|response| match response {
                                        Response::Ok => {
                                            Ok(json!({"status": "created", "name": name}))
                                        }
                                        response => Err(failure(
                                            "orchestration_error",
                                            format!("unexpected response: {response:?}"),
                                        )),
                                    }),
                            );
                        },
                    );
                }))
            }
            "agentz_skill_delete" => {
                let name = text(arguments, "name");
                if !self.skills.iter().any(|skill| skill.name == name) {
                    return Err(invalid(format!("There's no skill named \"{name}\".")));
                }
                Ok(Box::new(move |server, finish| {
                    server.run_catalog_request(
                        Request::DeleteSkill(name.clone()),
                        move |server, result| {
                            finish(
                                server,
                                result
                                    .map_err(|error| {
                                        failure("orchestration_error", error.to_string())
                                    })
                                    .and_then(|response| match response {
                                        Response::Ok => {
                                            Ok(json!({"status": "deleted", "name": name}))
                                        }
                                        response => Err(failure(
                                            "orchestration_error",
                                            format!("unexpected response: {response:?}"),
                                        )),
                                    }),
                            );
                        },
                    );
                }))
            }
            "agentz_agent_install" => {
                let id = text(arguments, "agentId");
                let agent_id = agentz_protocol::agents::AgentId::new(id.clone());
                let snapshot = self.registry_snapshot();
                let Some(agent) = snapshot.agent(&agent_id) else {
                    return Err(invalid(format!("There's no agent named \"{id}\".")));
                };
                let status = match agent.install_state {
                    InstallState::Installed { .. } => "installed",
                    _ => "installing",
                };
                Ok(Box::new(move |server, finish| {
                    server.run_catalog_request(
                        Request::InstallAgent(agent_id),
                        move |server, result| {
                            finish(
                                server,
                                result
                                    .map_err(|error| {
                                        failure("orchestration_error", error.to_string())
                                    })
                                    .and_then(|response| match response {
                                        Response::Ok => Ok(json!({
                                            "status": status,
                                            "agentId": id,
                                        })),
                                        response => Err(failure(
                                            "orchestration_error",
                                            format!("unexpected response: {response:?}"),
                                        )),
                                    }),
                            );
                        },
                    );
                }))
            }
            name => Err(failure(
                "orchestration_error",
                format!("{name} starts nothing."),
            )),
        }
    }

    /// Runs a [`Request`] for a catalog action through the same dispatch a client's takes,
    /// on a client of the server's own (hello `None`, as the MCP-over-ACP ones) whose answer
    /// `done` gets here — never a second implementation of the action.
    pub(in crate::server) fn run_catalog_request(
        &mut self,
        request: Request,
        done: impl FnOnce(&mut Server, anyhow::Result<Response>) + Send + 'static,
    ) {
        let client = self.next_client_id.fetch_add(1, Ordering::Relaxed);
        let (outgoing, mut messages) = mpsc::unbounded();
        self.clients.insert(client, Client::internal(outgoing));
        let inputs = self.inputs.clone();
        self.runtime.spawn(async move {
            let mut answer = None;
            while let Some(message) = messages.next().await {
                if let ServerMessage::Response { result, .. } = message {
                    answer = Some(result.map_err(|error| anyhow!(error.message)));
                    break;
                }
            }
            inputs
                .unbounded_send(Input::Run(Box::new(move |server: &mut Server| {
                    server.clients.remove(&client);
                    done(
                        server,
                        answer.unwrap_or_else(|| Err(anyhow!("the request was never answered"))),
                    );
                })))
                .ok();
        });
        self.inputs
            .unbounded_send(Input::Request {
                client,
                id: 0,
                request,
            })
            .ok();
    }
}

/// What the card of an `Asks` tool asks, and the target a declined retry is refused by.
pub(super) fn card(tool: &str, arguments: &Map<String, Value>) -> Option<(String, Vec<String>)> {
    match tool {
        "agentz_skill_delete" => {
            let name = arguments
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            Some((
                format!("Delete the skill \"{name}\"?"),
                vec![
                    "Its SKILL.md is deleted, and its link from every account's skills folder."
                        .to_string(),
                ],
            ))
        }
        _ => None,
    }
}

/// What identifies the change, for a refused retry's key: the thing it acts on.
pub(super) fn card_target(tool: &str, arguments: &Map<String, Value>) -> String {
    match tool {
        "agentz_skill_delete" => arguments
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    }
}

/// Refuses a call that asks for a secret in place (`{"ask": true}` anywhere, the key-card
/// seam the Secrets build answers) or holds what looks like one in a secret-named field.
fn reject_secrets(arguments: &Map<String, Value>) -> Result<(), Failure> {
    const KEY_CARD: &str = "Ask for it with a key card; don't pass secrets.";
    fn has_secret(map: &Map<String, Value>) -> bool {
        map.iter().any(|(key, value)| {
            if key == "ask" && *value == true {
                return true;
            }
            if is_secret_named(key) && value.as_str().is_some_and(looks_secret) {
                return true;
            }
            match value {
                Value::Object(map) => has_secret(map),
                Value::Array(values) => values
                    .iter()
                    .any(|value| value.as_object().is_some_and(has_secret)),
                _ => false,
            }
        })
    }
    if has_secret(arguments) {
        Err(failure("capability_denied", KEY_CARD))
    } else {
        Ok(())
    }
}

/// A field whose value would be a secret: keys, tokens, secrets, passwords, credentials.
fn is_secret_named(key: &str) -> bool {
    let key = key.to_lowercase();
    [
        "key",
        "token",
        "secret",
        "password",
        "authorization",
        "credential",
    ]
    .iter()
    .any(|name| key.contains(name))
}

/// Text that looks like a key: a known token prefix, or 24+ characters of key-like text.
fn looks_secret(text: &str) -> bool {
    const PREFIXES: [&str; 7] = [
        "sk-",
        "ghp_",
        "gho_",
        "xox",
        "sntrys_",
        "github_pat_",
        "Bearer ",
    ];
    PREFIXES.iter().any(|prefix| text.starts_with(prefix))
        || (text.len() >= 24
            && text
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "_-.".contains(character)))
}

/// Checks the call against the tool's schema: the keys `required` names, no keys the schema
/// doesn't declare, and each value's type and length, as the slice's schemas declare them.
fn check_arguments(schema: &Value, arguments: &Map<String, Value>) -> Result<(), String> {
    let required = schema["required"].as_array();
    for key in required.into_iter().flatten().filter_map(Value::as_str) {
        if arguments.get(key).is_none_or(Value::is_null) {
            return Err(format!("{key} is required."));
        }
    }
    let empty = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&empty);
    for (key, value) in arguments {
        if value.is_null() {
            continue;
        }
        let Some(property) = properties.get(key) else {
            return Err(format!("There is no argument {key}."));
        };
        check_value(key, property, value)?;
    }
    Ok(())
}

fn check_value(key: &str, schema: &Value, value: &Value) -> Result<(), String> {
    match schema["type"].as_str() {
        Some("string") => {
            let Some(text) = value.as_str() else {
                return Err(format!("{key} must be a string."));
            };
            if text.trim().is_empty() {
                return Err(format!("{key} can't be empty."));
            }
            if let Some(max) = schema["maxLength"].as_u64()
                && text.chars().count() > max as usize
            {
                return Err(format!("{key} is over {max} characters long."));
            }
            if let Some(pattern) = schema["pattern"].as_str()
                && !regex::Regex::new(pattern).is_ok_and(|pattern| pattern.is_match(text))
            {
                return Err(format!("{key} doesn't match its pattern."));
            }
            if let Some(choices) = schema["enum"].as_array()
                && !choices.iter().any(|choice| choice.as_str() == Some(text))
            {
                return Err(format!("{key} isn't one of its choices."));
            }
            Ok(())
        }
        Some("boolean") => {
            if value.is_boolean() {
                Ok(())
            } else {
                Err(format!("{key} must be true or false."))
            }
        }
        Some("integer") => {
            if value.is_i64() || value.is_u64() {
                Ok(())
            } else {
                Err(format!("{key} must be a number."))
            }
        }
        Some("object") => match value.as_object() {
            Some(value) => check_arguments(schema, value),
            None => Err(format!("{key} must be an object.")),
        },
        Some("array") => {
            if value.is_array() {
                Ok(())
            } else {
                Err(format!("{key} must be an array."))
            }
        }
        _ => Ok(()),
    }
}
