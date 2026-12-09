//! Starting threads (`agentz_thread_launch`, `create_threads`): the agent, model, mode,
//! account and workspace a new thread gets, and its start once its workspace is ready.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::ConnectionId;
use agentz_protocol::agents::{AgentId, InstallState};
use projects::{AccountId, ProjectId, ThreadCreator, ThreadId};
use serde_json::{Value, json};

use super::{
    Arguments, Caller, Failure, Folder, MAX_BATCH_THREADS, MAX_PROMPT_CHARS, MAX_TITLE_CHARS,
    Outcome, Placement, Server, Step, account_key, failure, invalid, model_choices, select_choices,
    workspace_strategy,
};

impl Server {
    pub(super) fn create_threads(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let requests = arguments
            .array("threads")?
            .ok_or_else(|| invalid("threads is required."))?;
        if requests.is_empty() || requests.len() > MAX_BATCH_THREADS {
            return Err(invalid(format!(
                "threads must have 1 to {MAX_BATCH_THREADS} entries."
            )));
        }
        // All are checked before any is created.
        let mut specs = requests
            .iter()
            .map(|request| match request {
                Value::Object(request) => self.launch_spec(caller, &Arguments(request), "prompt"),
                _ => Err(invalid("Each thread must be an object.")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let placements = specs
            .iter_mut()
            .map(|spec| std::mem::take(&mut spec.placement))
            .collect();
        self.with_folders(caller, placements, move |server, folders| {
            let threads: Vec<Value> = specs
                .into_iter()
                .zip(folders)
                .map(|(spec, folder)| server.launch(caller, spec, folder))
                .collect();
            Ok(Step::Done(json!({ "threads": threads })))
        })
    }

    /// What a launched thread or delegated task starts with: the agent, account, model and
    /// effort it names, else the calling thread's agent and, for that agent, its model.
    pub(super) fn launch_spec(
        &self,
        caller: Caller,
        arguments: &Arguments,
        prompt_key: &str,
    ) -> Result<LaunchSpec, Failure> {
        caller.project()?;
        let prompt = arguments
            .string(prompt_key, MAX_PROMPT_CHARS)?
            .map(String::from);
        let title = arguments
            .string("title", MAX_TITLE_CHARS)?
            .map(String::from);
        let caller_thread = caller
            .thread_id
            .and_then(|thread_id| self.projects.thread(thread_id));
        let agent_id = match arguments.string("agentId", 256)? {
            Some(agent_id) => AgentId::new(agent_id.to_string()),
            None => caller_thread
                .and_then(|thread| thread.agent_id.clone())
                .map(AgentId::new)
                .ok_or_else(|| invalid("agentId is required outside a thread."))?,
        };
        let registry = self.registry_snapshot();
        if !matches!(
            registry.install_state(&agent_id),
            InstallState::Installed { .. }
        ) {
            let installed: Vec<String> = registry
                .agents
                .iter()
                .filter(|agent| matches!(agent.install_state, InstallState::Installed { .. }))
                .map(|agent| agent.id().0.to_string())
                .collect();
            return Err(failure(
                "provider_unavailable",
                format!(
                    "{} isn't installed. Installed agents: {}.",
                    agent_id.0,
                    installed.join(", ")
                ),
            ));
        }

        let account = self.launch_account(&agent_id, arguments)?;
        if let Err(error) = self.runs_on(&agent_id, account) {
            return Err(failure("account_unavailable", format!("{error:#}")));
        }
        // Named in errors only when the agent has accounts to tell apart.
        let offered_by = match self.accounts.get(&agent_id).listed().len() {
            0 | 1 => agent_id.0.to_string(),
            _ => format!("{}'s account {}", agent_id.0, account_key(account)),
        };

        let same_agent_as_caller = caller_thread
            .is_some_and(|thread| thread.agent_id.as_deref() == Some(agent_id.0.as_ref()));
        let caller_options = caller
            .thread_id
            .and_then(|thread_id| self.threads.get(&thread_id))
            .filter(|_| same_agent_as_caller)
            .map(|thread| thread.config_options().to_vec())
            .unwrap_or_default();
        let (mode, mode_option) = self.caller_mode(caller, &agent_id);
        // Another account may offer other models (its plan's), so the caller's are its own.
        let same_account_as_caller = caller_thread.is_some_and(|thread| thread.account == account);
        let known_options = if caller_options.is_empty() || !same_account_as_caller {
            self.account_settings(&agent_id, account)
                .known_config_options
        } else {
            caller_options.clone()
        };
        let model = match arguments.string("model", 256)? {
            Some(requested) => {
                let Some((config_id, choices, _)) = model_choices(&known_options) else {
                    return Err(failure(
                        "model_unavailable",
                        format!(
                            "{offered_by} hasn't reported its models yet. Leave model out to use \
                             its default."
                        ),
                    ));
                };
                let Some((value, _)) = choices.iter().find(|(id, name)| {
                    id.eq_ignore_ascii_case(requested) || name.eq_ignore_ascii_case(requested)
                }) else {
                    let names: Vec<&str> = choices.iter().map(|(id, _)| id.as_str()).collect();
                    return Err(failure(
                        "model_unavailable",
                        format!(
                            "{offered_by} has no model {requested}. Its models: {}.",
                            names.join(", ")
                        ),
                    ));
                };
                Some((config_id, value.clone()))
            }
            // t3code's rule: the caller's model carries over to a thread of the same agent, when
            // its account offers it.
            None if same_agent_as_caller => {
                let caller_model = model_choices(&caller_options).map(|(_, _, current)| current);
                model_choices(&known_options).and_then(|(config_id, choices, current)| {
                    let model = caller_model.unwrap_or(current);
                    choices
                        .iter()
                        .any(|(id, _)| *id == model)
                        .then_some((config_id, model))
                })
            }
            None => None,
        };
        let effort = match arguments.string("effort", 256)? {
            Some(requested) => {
                let Some((config_id, choices, _)) = select_choices(
                    &known_options,
                    acp::SessionConfigOptionCategory::ThoughtLevel,
                ) else {
                    return Err(failure(
                        "effort_unavailable",
                        if known_options.is_empty() {
                            format!(
                                "{offered_by} hasn't reported its settings yet. Leave effort \
                                 out to use its default."
                            )
                        } else {
                            format!("{offered_by} has no effort setting. Leave effort out.")
                        },
                    ));
                };
                let Some((value, _)) = choices.iter().find(|(id, name)| {
                    id.eq_ignore_ascii_case(requested) || name.eq_ignore_ascii_case(requested)
                }) else {
                    let names: Vec<&str> = choices.iter().map(|(id, _)| id.as_str()).collect();
                    return Err(failure(
                        "effort_unavailable",
                        format!(
                            "{offered_by} has no effort {requested}. Its efforts: {}.",
                            names.join(", ")
                        ),
                    ));
                };
                Some((config_id, value.clone()))
            }
            None => None,
        };
        Ok(LaunchSpec {
            prompt,
            title,
            agent_id,
            account,
            model,
            effort,
            mode,
            mode_option,
            placement: workspace_strategy(arguments)?,
        })
    }

    /// The calling thread's mode, for a thread of the same agent: a delegated task never gets
    /// more room than its parent. Some agents put their permission mode in a setting rather
    /// than an ACP mode.
    pub(super) fn caller_mode(
        &self,
        caller: Caller,
        agent_id: &AgentId,
    ) -> (
        Option<acp::SessionModeId>,
        Option<(acp::SessionConfigId, String)>,
    ) {
        let Some(thread) = caller.thread_id.and_then(|thread_id| {
            let stored = self.projects.thread(thread_id)?;
            (stored.agent_id.as_deref() == Some(agent_id.0.as_ref()))
                .then(|| self.threads.get(&thread_id))
                .flatten()
        }) else {
            return (None, None);
        };
        let mode = thread.modes().map(|modes| modes.current_mode_id.clone());
        let mode_option = select_choices(
            thread.config_options(),
            acp::SessionConfigOptionCategory::Mode,
        )
        .map(|(config_id, _, current)| (config_id, current));
        (mode, mode_option)
    }

    /// The account a launched thread runs on: the `account` argument (a listed account's id
    /// or name), else the agent's account for new threads.
    fn launch_account(
        &self,
        agent_id: &AgentId,
        arguments: &Arguments,
    ) -> Result<Option<AccountId>, Failure> {
        let accounts = self.accounts.get(agent_id);
        let requested = match arguments.0.get("account") {
            // Ids are numbers, though they're listed as strings.
            Some(Value::Number(number)) => number.to_string(),
            _ => match arguments.string("account", 256)? {
                Some(requested) => requested.to_string(),
                None => return Ok(accounts.new_thread_account()),
            },
        };
        let listed = accounts.listed();
        listed
            .iter()
            .copied()
            .find(|account| {
                account_key(*account).eq_ignore_ascii_case(&requested)
                    || accounts
                        .name(*account)
                        .is_some_and(|name| name.eq_ignore_ascii_case(&requested))
            })
            .ok_or_else(|| {
                let keys: Vec<String> = listed.iter().copied().map(account_key).collect();
                failure(
                    "account_unavailable",
                    format!(
                        "{} has no account {requested}. Its accounts: {}.",
                        agent_id.0,
                        keys.join(", ")
                    ),
                )
            })
    }

    pub(super) fn launch(&mut self, caller: Caller, spec: LaunchSpec, folder: Folder) -> Value {
        let Some(thread_id) = caller.project_id.and_then(|project_id| {
            self.projects.add_thread(
                project_id,
                projects::NEW_THREAD_TITLE,
                Some(spec.agent_id.0.to_string()),
            )
        }) else {
            return json!({"error": "The project was removed."});
        };
        // A launched thread doesn't inherit the caller's workspace, as in t3code. Outside every
        // project there's no checkout to start in, so it works where the caller does.
        let folder = match folder {
            Folder::Chosen(folder) => Some(folder),
            Folder::Default if caller.project_id == Some(ProjectId::WORKSPACES) => Some(
                caller
                    .thread_id
                    .and_then(|thread_id| self.projects.thread_folder(thread_id)),
            ),
            Folder::Default => None,
        };
        if let Some(folder) = folder {
            self.projects.set_thread_workspace(thread_id, folder);
        }
        self.projects
            .set_thread_creator(thread_id, caller.creator());
        let model = spec.model.as_ref().map(|(_, value)| value.clone());
        self.start_launched(thread_id, caller.creator(), spec);
        let mut summary = self
            .projects
            .thread(thread_id)
            .map(|thread| self.thread_summary(caller, thread))
            .unwrap_or_default();
        if let Some(model) = model {
            summary["model"] = json!(model);
        }
        summary
    }

    /// Starts a new thread's agent with the spec's title, settings and prompt.
    pub(super) fn start_launched(
        &mut self,
        thread_id: ThreadId,
        creator: ThreadCreator,
        spec: LaunchSpec,
    ) {
        if let Some(title) = spec.title {
            self.projects.set_custom_title(thread_id, title);
        }
        self.projects.set_thread_account(thread_id, spec.account);
        let mut defaults = self
            .account_settings(&spec.agent_id, spec.account)
            .session_defaults();
        // The effort after the model, since an agent's effort choices can change with it.
        for (config_id, value) in spec
            .model
            .iter()
            .chain(&spec.effort)
            .chain(&spec.mode_option)
        {
            defaults.config_options.retain(|(id, _)| id != config_id);
            defaults.config_options.push((
                config_id.clone(),
                acp::SessionConfigOptionValue::value_id(value.clone()),
            ));
        }
        if spec.mode.is_some() {
            defaults.mode = spec.mode;
        }
        if let Err(error) = self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.set_defaults(defaults);
            if let Some(prompt) = spec.prompt {
                thread.send_from(prompt, creator);
            }
        }) {
            log::error!("failed to start a launched thread: {error:#}");
        }
    }
}

pub(super) struct LaunchSpec {
    pub(super) prompt: Option<String>,
    pub(super) title: Option<String>,
    pub(super) agent_id: AgentId,
    pub(super) account: Option<AccountId>,
    pub(super) model: Option<(acp::SessionConfigId, String)>,
    /// The reasoning effort it names: its thought-level setting and value.
    pub(super) effort: Option<(acp::SessionConfigId, String)>,
    /// The caller's mode, for a thread of the same agent: a delegated task never gets more
    /// room than its parent.
    pub(super) mode: Option<acp::SessionModeId>,
    pub(super) mode_option: Option<(acp::SessionConfigId, String)>,
    pub(super) placement: Placement,
}
