//! Secrets a catalog call leaves to the user, with `{"ask": true, "label": "…"}` as a value of
//! `env`, `headers` or `add` (`design/agent-control-everything`, topic 16 A): the call raises
//! `agentz_secret_request`'s card (`tools/secret_requests.rs`) with a field for each, waits as that
//! one does, and once the user saves, the tool's own action runs with the values in their
//! places. So nothing of the change is made before, its other values included, and it's made
//! by the same code as one that asks for nothing.
//!
//! What's to run is kept with the request as the call itself ([`SecretSetting`]), which holds
//! no secret, so the card outlives its call, a restart and a handoff. The values go from the
//! user's answer into the action alone, and from there into the setting's file: they're in
//! nothing agentZ tells the agent, puts in a thread or logs, an error's text included, as an
//! agent that doesn't start may print its variables (nor is such text told for a later change
//! of the same agent, `agents.rs`'s `save_error`).
//!
//! What isn't kept from them: Settings, whose fields show them to the user as any value there
//! (`server/setting_values.rs`), and what runs with the setting, a session's agent or MCP
//! server, which is given them and can print them itself.

use std::collections::BTreeMap;

use agentz_protocol::agents::AgentId;
use agentz_protocol::setup::settings_place;
use agentz_protocol::thread::{
    SECRET_NOT_STORED, SECRET_REQUEST_ANSWERED, SECRET_SETTING_GONE, SECRET_SETTING_NOT_SAVED,
    SecretAnswer, SecretField, SecretRequest, SecretSetting, SecretStatus, SecretValue,
};
use agentz_protocol::{ConnectionId, Response};
use anyhow::anyhow;
use projects::ThreadId;
use serde_json::{Map, Value, json};

use super::super::activity::Change;
use super::super::secret_requests::{MAX_FIELDS, MAX_VALUE_CHARS, values_for, wait_for};
use super::super::{Caller, ClientId, Failure, Server, failure, invalid, truncate};
use super::arguments::{AskedSecret, arg, check_arguments, with_secrets};
use super::definitions::{Tool, tool_named};
use super::remote_card::argument_lines;

const MAX_TITLE_CHARS: usize = 120;
const PLACEHOLDER: &str = "Paste the secret";

/// Who waits for an answer to be saved, and for which request.
struct Answered {
    client: ClientId,
    call: u64,
    thread_id: ThreadId,
    request: u64,
}

/// The refusal of a secret that would have to be sent to another machine: it's typed on the
/// one that keeps it.
pub(super) fn asked_elsewhere(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
    secret: &AskedSecret,
    machine: &str,
) -> Failure {
    failure(
        "capability_denied",
        format!(
            "{} can't be asked for here: it would have to be sent to {machine}, and a secret is \
             only typed for the machine that keeps it. Ask the user to enter it in {} on \
             {machine}, or do this from a thread there.",
            secret.name,
            kept_in(server, tool, arguments)
        ),
    )
}

/// The refusal of a secret a connected app asks for: it has no thread to show the card on.
pub(super) fn asked_by_an_app(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
    secret: &AskedSecret,
) -> Failure {
    failure(
        "capability_denied",
        format!(
            "{} can't be asked for from here: the card for it shows in a thread, which this call \
             has none of. Leave it out and ask the user to enter it in {}.",
            secret.name,
            kept_in(server, tool, arguments)
        ),
    )
}

/// Where in Settings the tool's values are kept.
fn kept_in(server: &Server, tool: &Tool, arguments: &Map<String, Value>) -> String {
    if arg::text(arguments, "scope") == "shared" {
        return "Settings › Shared".to_string();
    }
    settings_place(tool.name, arguments)
        .map_or("Settings".to_string(), |place| server.place_label(&place))
}

/// What the card says the secrets are for.
fn subject(server: &Server, tool: &Tool, arguments: &Map<String, Value>) -> String {
    match tool.name {
        "agentz_mcp_server_save" => format!("the MCP server {}", arg::text(arguments, "name")),
        "agentz_agent_custom_save" => format!("the custom agent {}", arg::text(arguments, "name")),
        _ => {
            let agent_id = AgentId::new(arg::text(arguments, "agentId"));
            format!("{}'s environment", server.agent_name(&agent_id))
        }
    }
}

impl Server {
    /// Raises the card for the secrets the call asks for, on the thread that asks, and has the
    /// call wait on it.
    pub(super) fn ask_for_setting(
        &mut self,
        caller: Caller,
        thread_id: ThreadId,
        tool: &'static Tool,
        arguments: &Map<String, Value>,
        asked: &[AskedSecret],
        (client, id): (ClientId, u64),
    ) -> Option<Result<Value, Failure>> {
        let card = self
            .setting_request(thread_id, tool, arguments, asked)
            .and_then(|request| self.open_secret_card(thread_id, request, true));
        match card {
            Ok(request) => {
                let step = wait_for(thread_id, request, self.card_wait());
                self.settle_tool_call(
                    client,
                    id,
                    caller,
                    tool.name.to_string(),
                    Value::Null,
                    Ok(step),
                );
                None
            }
            Err(failure) => Some(Err(failure)),
        }
    }

    /// The card's request, once the call would run with the secrets given: what's wrong with
    /// it otherwise is the agent's to mend, not something to tell the user as they save.
    fn setting_request(
        &self,
        thread_id: ThreadId,
        tool: &'static Tool,
        arguments: &Map<String, Value>,
        asked: &[AskedSecret],
    ) -> Result<SecretRequest, Failure> {
        let tried = with_secrets(arguments, |_| Some("secret".to_string()));
        let action = self.catalog_request(tool, &tried, Some(thread_id))?;
        if asked.len() > MAX_FIELDS {
            return Err(invalid(format!(
                "One card asks for {MAX_FIELDS} secrets at most. Ask the user to enter them in \
                 {}.",
                kept_in(self, tool, arguments)
            )));
        }
        if action.via_app
            && let Some(secret) = asked.first()
        {
            return Err(failure(
                "capability_denied",
                format!(
                    "{} can't be asked for here: the app keeps Shared's MCP servers, and it \
                     would have to be sent there. Ask the user to enter it in {}.",
                    secret.name,
                    kept_in(self, tool, arguments)
                ),
            ));
        }
        if tool.name == "agentz_mcp_server_save" {
            // The other one is left out of the server, so its secret would go nowhere.
            let (endpoint, taken) = if arguments.contains_key("url") {
                ("url", "headers")
            } else {
                ("command", "env")
            };
            if let Some(secret) = asked.iter().find(|secret| secret.argument != taken) {
                return Err(invalid(format!(
                    "{} is in {}, but a server with a {endpoint} takes {taken}.",
                    secret.name, secret.argument
                )));
            }
        }
        let changes_existing = self.setting_exists(tool.name, arguments);
        if tool.name == "agentz_agent_custom_save"
            && !changes_existing
            && let Some(agent_id) = arg::opt_text(arguments, "agentId")
        {
            return Err(invalid(format!("There's no custom agent {agent_id}.")));
        }
        let fields: Vec<SecretField> = asked
            .iter()
            .map(|secret| SecretField {
                name: secret.name.clone(),
                // The name it goes under always shows: the label is the agent's word for it.
                label: match &secret.label {
                    Some(label) if *label != secret.name => format!("{label} ({})", secret.name),
                    _ => secret.name.clone(),
                },
                placeholder: (asked.len() == 1).then(|| PLACEHOLDER.to_string()),
                secret: true,
            })
            .collect();
        let subject = subject(self, tool, arguments);
        let label = match fields.as_slice() {
            [field] => field.label.clone(),
            _ => format!("Secrets for {subject}"),
        };
        let lines = argument_lines(tool, arguments, &["machine", "name", "agentId"]);
        let mut arguments = arguments.clone();
        arguments.remove("machine");
        Ok(SecretRequest {
            id: 0,
            tool_call_id: None,
            label: truncate(&label, MAX_TITLE_CHARS).0,
            // What the change is, so an odd one (a key for an address of its own) shows.
            reason: format!("For {subject}. {}", lines.join(" · ")),
            url: None,
            placeholder: None,
            fields,
            status: SecretStatus::Pending,
            asked_at: projects::clock::now(),
            answered_at: None,
            files: Vec::new(),
            setting: Some(SecretSetting {
                tool: tool.name.to_string(),
                kept_in: kept_in(self, tool, &arguments),
                arguments: Value::Object(arguments),
                changes_existing,
                failed: false,
                result: None,
            }),
        })
    }

    /// Whether what the call changes is there already. An agent and an account the call names
    /// always are, or it's refused.
    fn setting_exists(&self, tool: &str, arguments: &Map<String, Value>) -> bool {
        match tool {
            "agentz_mcp_server_save" => {
                let name = arg::opt_text(arguments, "replacing")
                    .unwrap_or_else(|| arg::text(arguments, "name"));
                self.mcp_servers.iter().any(|server| server.name == name)
            }
            "agentz_agent_custom_save" => arg::opt_text(arguments, "agentId")
                .is_some_and(|agent_id| self.custom_agents.contains_key(&AgentId::new(agent_id))),
            _ => true,
        }
    }

    /// The user's answer to any secret card, which one for a setting gets only once the
    /// setting is saved: its card stays for another try if it isn't. Its errors are only the
    /// known messages, so none can repeat what was typed.
    pub(in crate::server) fn take_secret_answer(
        &mut self,
        client: ClientId,
        call: u64,
        connection: ConnectionId,
        id: u64,
        answer: SecretAnswer,
    ) {
        if let ConnectionId::Thread(thread_id) = connection {
            if self.saving_secrets.contains(&(thread_id, id)) {
                return self.respond(client, call, Err(anyhow!(SECRET_REQUEST_ANSWERED)));
            }
            if let SecretAnswer::Save { values } = &answer
                && let Some(request) = self
                    .threads
                    .get(&thread_id)
                    .and_then(|thread| thread.secret_request(id))
                    .filter(|request| request.is_pending())
                    .cloned()
                && let Some(setting) = &request.setting
            {
                let answered = Answered {
                    client,
                    call,
                    thread_id,
                    request: id,
                };
                return self.save_into_setting(answered, &request, setting, values);
            }
        }
        let result = self.answer_secret_request(connection, id, answer);
        self.respond(client, call, result);
    }

    /// Makes the change the request was raised for, with the user's values in their places.
    fn save_into_setting(
        &mut self,
        answered: Answered,
        request: &SecretRequest,
        setting: &SecretSetting,
        values: &BTreeMap<String, SecretValue>,
    ) {
        let Answered {
            client,
            call,
            thread_id,
            request: id,
        } = answered;
        let values = values_for(request, values).filter(|values| {
            values
                .iter()
                .all(|(_, value)| value.chars().count() <= MAX_VALUE_CHARS)
        });
        let Some(values) = values else {
            return self.respond(client, call, Err(anyhow!(SECRET_NOT_STORED)));
        };
        // Built only now, on what's there now. The call was good as it was asked, so one that
        // isn't any more lost what it was for: its server, agent or account.
        let change = setting.arguments.as_object().and_then(|arguments| {
            let tool = tool_named(&setting.tool)?;
            check_arguments(&tool.schema, arguments).ok()?;
            if self.setting_exists(tool.name, arguments) != setting.changes_existing {
                return None;
            }
            let filled = with_secrets(arguments, |name| {
                values
                    .iter()
                    .find(|(field, _)| field == name)
                    .map(|(_, value)| value.to_string())
            });
            let action = self.catalog_request(tool, &filled, Some(thread_id)).ok()?;
            (!action.via_app).then(|| (tool, action, settings_place(tool.name, arguments)))
        });
        let Some((tool, action, place)) = change else {
            self.settle_secret(thread_id, id, true, |request| {
                request.status = SecretStatus::Cancelled;
            });
            return self.respond(client, call, Err(anyhow!(SECRET_SETTING_GONE)));
        };
        let change = Change {
            thread_id: Some(thread_id),
            app: None,
            tool: tool.name,
            summary: action.summary,
            allowed: true,
            machine: self.machine.hostname.clone(),
            place,
        };
        self.saving_secrets.insert((thread_id, id));
        (action.start)(
            self,
            Box::new(move |server, result| server.saved_into_setting(answered, change, result)),
        );
    }

    /// The change was made, or failed: the card says saved only for the first.
    fn saved_into_setting(
        &mut self,
        answered: Answered,
        change: Change,
        result: Result<Value, Failure>,
    ) {
        let Answered {
            client,
            call,
            thread_id,
            request: id,
        } = answered;
        self.saving_secrets.remove(&(thread_id, id));
        let mut value = match result {
            Ok(value) => value,
            Err(failure) => {
                // Without its message, which may repeat the value.
                log::warn!(
                    "{} couldn't be saved with what the user typed ({})",
                    change.tool,
                    failure.code
                );
                if let Some(thread) = self.secret_thread(thread_id) {
                    thread.set_secret_request(id, |request| {
                        if let Some(setting) = &mut request.setting {
                            setting.failed = true;
                        }
                    });
                }
                return self.respond(client, call, Err(anyhow!(SECRET_SETTING_NOT_SAVED)));
            }
        };
        let place = change.place.as_ref().map(|place| self.place_label(place));
        let activity_id = self.log_activity(change);
        if let Some(object) = value.as_object_mut() {
            object.insert("activityId".to_string(), json!(activity_id));
            if let Some(place) = place {
                object.insert("setting".to_string(), json!(place));
            }
        }
        // An archived thread isn't started again to hear of it.
        let tells = self
            .projects
            .thread(thread_id)
            .is_some_and(|thread| thread.archived_at.is_none());
        // Whatever became of the card while it was saved (its turn stopped): it was.
        self.settle_secret(thread_id, id, tells, |request| {
            request.status = SecretStatus::Set;
            if let Some(setting) = &mut request.setting {
                setting.result = Some(value);
            }
        });
        self.respond(client, call, Ok(Response::Ok));
    }

    /// Settles an answered request, and tells the agent (if `tells`) when no call of its waits
    /// to hear.
    fn settle_secret(
        &mut self,
        thread_id: ThreadId,
        id: u64,
        tells: bool,
        settle: impl FnOnce(&mut SecretRequest),
    ) {
        let still_asked = self.secret_still_asked(thread_id, id);
        if let Some(thread) = self.secret_thread(thread_id) {
            thread.set_secret_request(id, |request| {
                settle(request);
                request.answered_at = Some(projects::clock::now());
            });
        }
        if tells && !still_asked {
            self.tell_agent_of_secret(thread_id, id);
        }
    }
}
