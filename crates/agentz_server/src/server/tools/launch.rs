//! Starting threads (`agentz_thread_launch`, `agentz_thread_launch_many`): the agent, model, mode,
//! account and workspace a new thread gets, and its start once its workspace is ready.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::ConnectionId;
use agentz_protocol::agents::{AgentId, AgentSettings, is_speed_option, names_speed};
use agentz_protocol::models::ModelGrammar;
use agentz_protocol::thread::SessionDefaults;
use projects::{AccountId, ProjectId, ThreadCreator, ThreadId};
use serde_json::{Value, json};

use super::{
    Arguments, AskedWorkspace, Caller, Failure, Folder, MAX_BATCH_THREADS, MAX_PROMPT_CHARS,
    MAX_TITLE_CHARS, Outcome, Placement, Server, Step, account_key, asked_workspace, failure,
    fusion, invalid, model_choices, select_choices, workspace_strategy,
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
        let asked: Vec<Option<AskedWorkspace>> = requests
            .iter()
            .map(|request| match request {
                Value::Object(request) => asked_workspace(&Arguments(request)),
                _ => None,
            })
            .collect();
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
                .zip(asked)
                .map(|((spec, folder), asked)| {
                    server.launch_noting_workspace(caller, spec, folder, asked.as_ref())
                })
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
        if !registry.install_state(&agent_id).is_installed() {
            let installed: Vec<String> = registry
                .agents
                .iter()
                .filter(|agent| agent.install_state.is_installed())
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
        let offered_by = match self.accounts.get(&agent_id).offered().len() {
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
        let settings = self.account_settings(&agent_id, account);
        let known_options = if caller_options.is_empty() || !same_account_as_caller {
            settings.known_config_options.clone()
        } else {
            caller_options.clone()
        };
        let grammar = self
            .account_description(&agent_id)
            .map(|description| description.model_grammar)
            .unwrap_or_default();
        let requested_model = arguments.string("model", 256)?;
        let sidekick = arguments.string("sidekick", 256)?;
        if sidekick.is_some() && requested_model.is_none() {
            return Err(invalid(
                "sidekick needs a model: its lead, or \"fusion\" for the default pairing.",
            ));
        }
        if sidekick.is_some() && grammar != ModelGrammar::Devin {
            return Err(invalid(format!("{offered_by} has no fusion sidekicks.")));
        }
        let model = match requested_model {
            Some(requested) => Some(fusion::launch_model(
                &settings,
                &self.followed_model_preferences(&agent_id, account),
                &known_options,
                requested,
                sidekick,
                &offered_by,
                grammar,
            )?),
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
            Some(requested) => Some(fusion::launch_effort(
                &settings,
                &known_options,
                model.as_ref(),
                requested,
                &offered_by,
            )?),
            None => None,
        };
        let speed = caller_thread.map(|_| {
            let caller_model = model_choices(&caller_options).map(|(_, _, current)| current);
            let runs_callers_model = same_agent_as_caller
                && model.as_ref().map(|(_, model)| model) == caller_model.as_ref();
            if runs_callers_model {
                current_speed(&caller_options)
            } else {
                Vec::new()
            }
        });
        Ok(LaunchSpec {
            prompt,
            title,
            agent_id,
            account,
            model,
            effort,
            speed,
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

    /// The account a launched thread runs on: the `account` argument (an offered account's id
    /// or name, not a paused one), else the agent's account for new threads.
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
        let named = |account: Option<AccountId>| {
            account_key(account).eq_ignore_ascii_case(&requested)
                || accounts
                    .name(account)
                    .is_some_and(|name| name.eq_ignore_ascii_case(&requested))
        };
        let offered = accounts.offered();
        if !offered.iter().copied().any(named)
            && let Some(paused) = accounts
                .listed()
                .into_iter()
                .find(|&account| named(account))
        {
            return Err(failure(
                "account_unavailable",
                format!(
                    "{}'s account {} is paused, so it takes no new threads. Leave out account \
                     for the default.",
                    agent_id.0,
                    account_key(paused)
                ),
            ));
        }
        offered
            .iter()
            .copied()
            .find(|&account| named(account))
            .ok_or_else(|| {
                let keys: Vec<String> = offered.iter().copied().map(account_key).collect();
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

    /// [`Self::launch`], its answer naming the new worktree or pasture `asked` for.
    pub(super) fn launch_noting_workspace(
        &mut self,
        caller: Caller,
        spec: LaunchSpec,
        folder: Folder,
        asked: Option<&AskedWorkspace>,
    ) -> Value {
        let mut summary = self.launch(caller, spec, folder);
        let thread_id = summary["threadId"].as_u64().map(ThreadId);
        self.note_made_workspace(&mut summary, thread_id, asked);
        summary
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
        } else if let Some(prompt) = &spec.prompt {
            // The caller is told of the thread at once, before its conversation is looked for.
            self.projects
                .rename_thread(thread_id, super::super::thread_title_from_prompt(prompt));
        }
        self.projects.set_thread_account(thread_id, spec.account);
        let settings = self.account_settings(&spec.agent_id, spec.account);
        let mut defaults = settings.session_defaults();
        // The model before the caller's mode option, since an agent's choices can change
        // with it. A named effort isn't a default: `require_launch_effort` has the session
        // land it once the settings settle, and its real setting's id is what's sent.
        for (config_id, value) in spec.model.iter().chain(&spec.mode_option) {
            defaults.config_options.retain(|(id, _)| id != config_id);
            defaults.config_options.push((
                config_id.clone(),
                acp::SessionConfigOptionValue::value_id(value.clone()),
            ));
        }
        if let Some(speed) = spec.speed {
            replace_last_speed(&settings, &mut defaults, speed);
        }
        if spec.mode.is_some() {
            defaults.mode = spec.mode;
        }
        if let Err(error) = self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.set_defaults(defaults);
            // An effort the spec named is the session's to land once its settings settle:
            // a model switch first changes what it offers.
            if let Some((_, effort)) = &spec.effort {
                thread.require_launch_effort(effort.clone());
            }
            if let Some(prompt) = spec.prompt {
                thread.send_from(prompt, creator);
            }
        }) {
            log::error!("failed to start a launched thread: {error:#}");
        }
    }
}

/// What a thread's speed settings are on now.
fn current_speed(
    options: &[acp::SessionConfigOption],
) -> Vec<(acp::SessionConfigId, acp::SessionConfigOptionValue)> {
    options
        .iter()
        .filter(|option| is_speed_option(option))
        .filter_map(|option| {
            let value = match &option.kind {
                acp::SessionConfigKind::Select(select) => {
                    acp::SessionConfigOptionValue::value_id(select.current_value.clone())
                }
                acp::SessionConfigKind::Boolean(switch) => {
                    acp::SessionConfigOptionValue::boolean(switch.current_value)
                }
                _ => return None,
            };
            Some((option.id.clone(), value))
        })
        .collect()
}

/// Puts the calling thread's speed in place of the account's last pick, which may come from
/// any other thread. A speed set in Settings stays. With none to take, the setting is left
/// out, so the agent starts on its own default: naming Standard would override what the user's
/// own config says (Codex's `config.toml`).
fn replace_last_speed(
    settings: &AgentSettings,
    defaults: &mut SessionDefaults,
    speed: Vec<(acp::SessionConfigId, acp::SessionConfigOptionValue)>,
) {
    let is_set = |id: &acp::SessionConfigId| settings.default_config_options.contains_key(&*id.0);
    // The model the account last ran may not have had the setting its last pick is for, and
    // then only the id says what it is.
    let is_speed = |id: &acp::SessionConfigId| {
        speed.iter().any(|(speed_id, _)| speed_id == id)
            || settings
                .known_config_options
                .iter()
                .find(|option| option.id == *id)
                .map_or_else(|| names_speed(&id.0), is_speed_option)
    };
    defaults
        .config_options
        .retain(|(id, _)| is_set(id) || !is_speed(id));
    let taken: Vec<_> = speed
        .iter()
        .filter(|(id, _)| !is_set(id))
        .cloned()
        .collect();
    defaults.config_options.extend(taken);
}

pub(super) struct LaunchSpec {
    pub(super) prompt: Option<String>,
    pub(super) title: Option<String>,
    pub(super) agent_id: AgentId,
    pub(super) account: Option<AccountId>,
    pub(super) model: Option<(acp::SessionConfigId, String)>,
    /// The reasoning effort it names: its thought-level setting and value.
    pub(super) effort: Option<(acp::SessionConfigId, String)>,
    /// The calling thread's speed, for a thread on the same agent and model; empty on another
    /// one. `None` with no calling thread here, for the account's last pick.
    pub(super) speed: Option<Vec<(acp::SessionConfigId, acp::SessionConfigOptionValue)>>,
    /// The caller's mode, for a thread of the same agent: a delegated task never gets more
    /// room than its parent.
    pub(super) mode: Option<acp::SessionModeId>,
    pub(super) mode_option: Option<(acp::SessionConfigId, String)>,
    pub(super) placement: Placement,
}
