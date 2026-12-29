//! Starting the server: its saved state loaded, its stores and the agents' registry opened,
//! and the timers that keep projects, branches, usage and remote tasks current started.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant};

use agent_thread::Attachments;
use agentz_protocol::agents::{AgentId, RegistrySnapshot};
use agentz_protocol::storage::{Storage, WorkspaceCleanup};
use agentz_protocol::title_generation::TitleGenerationState;
use agentz_protocol::{MachineIcon, MachineInfo};
use anyhow::{Context as _, Result};
use collections::{HashMap, HashSet};
use futures::channel::mpsc;
use projects::ProjectStore;
use registry::AgentRegistryStore;
use tokio::task::JoinSet;
use util::ResultExt as _;

use crate::ServerConfig;
use crate::accounts::AccountStore;
use crate::agent_resume::AgentSessions;
use crate::agent_settings::AgentSettingsStore;
use crate::artifacts::ArtifactStore;
use crate::browser;
use crate::continuations;
use crate::keep_awake::KeepAwake;
use crate::machine_kind;
use crate::mcp_servers;
use crate::pages::{self};
use crate::repositories::RepositoryChecks;
use crate::transcripts;

use super::{
    Input, OPEN_GRACE, Server, Terminals, ToolResults, acp_v2, always_allowed, approve_in_bypass,
    auto_archive, instructions, local_server_scans, model_preferences, native_subagents,
    prompt_suggestions, queue_requests, restarts, storage_reads, subthread_limit, terminal_shells,
    tools, workspace_cleanup, workspace_setup,
};

/// t3code sweeps every project each minute; lookups that aren't stale are skipped.
const REPOSITORY_SWEEP_INTERVAL: Duration = Duration::from_secs(60);
/// How often the branches checked out where projects and threads work, projects' icons, and
/// how combined projects' copies stand in git are read again, so a change made outside agentZ
/// shows soon.
const GIT_HEAD_INTERVAL: Duration = Duration::from_secs(5);

impl Server {
    pub(crate) fn new(
        runtime: tokio::runtime::Handle,
        config: ServerConfig,
        machine: MachineInfo,
        inputs: mpsc::UnboundedSender<Input>,
        next_client_id: Arc<AtomicU64>,
        handed_off: Arc<AtomicBool>,
        network: crate::network::Network,
    ) -> Result<Self> {
        #[cfg(unix)]
        let mut config = config;
        let data_dir = config.data_dir;
        // Started empty instead, the server would take every thread for deleted, and remove
        // their transcripts and attachments as it starts.
        let mut projects = ProjectStore::load(Some(data_dir.join("state.json")))
            .context("the threads can't be read, so the server won't start")?;
        projects.set_chats_folder(data_dir.join("chats"));
        let unfinished_work = restarts::load(&data_dir).log_err().unwrap_or_default();
        let secret_files = crate::secret_files::SecretFiles::load(&data_dir);
        let restarts = restarts::Restarts::new(
            &data_dir,
            restarts::load_setting(&data_dir).log_err().unwrap_or(true),
        );
        let agent_settings = AgentSettingsStore::load(
            Some(data_dir.join("agents").join("settings.json")),
            Some(&data_dir.join("settings.json")),
        );
        let accounts = AccountStore::load(Some(data_dir.join("agents").join("accounts.json")));
        let mcp_servers = mcp_servers::load(&data_dir).log_err().unwrap_or_default();
        let mcp_auth = crate::mcp_auth::SignIns::load(&data_dir, &mcp_servers)
            .log_err()
            .unwrap_or_default();
        let http_client = config.http_client;
        let (mut registry, registry_inbox) = AgentRegistryStore::new(
            runtime.clone(),
            http_client.clone(),
            config.shell_environment_ready.clone(),
            registry_dir(&data_dir),
            data_dir.join("node"),
        );
        registry.refresh_if_stale();
        let agent_sessions = AgentSessions::load(data_dir.join("terminal-agents.json"));
        let mut queues = queue_requests::Queues::load(data_dir.join("queues.json"));
        queues.retain(|thread_id| projects.thread(thread_id).is_some());
        let saved_workspace_setups = workspace_setup::SavedSetups::new(&data_dir);
        let machine_icon = MachineIcon {
            detected: None,
            chosen: machine_kind::load_choice(&data_dir.join("machine.json")),
        };
        let title_generation = TitleGenerationState {
            settings: crate::title_generation::load(&data_dir)
                .log_err()
                .unwrap_or_default(),
            providers: Vec::new(),
        };
        let auto_archive_days = auto_archive::load(&data_dir).log_err().flatten();
        let subthread_limit = subthread_limit::load(&data_dir)
            .log_err()
            .unwrap_or(Some(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT));
        let always_allowed_tools = always_allowed::load(&data_dir)
            .log_err()
            .unwrap_or_default();
        let acp_v2 = acp_v2::load(&data_dir).log_err().unwrap_or(false);
        let chosen_shell = terminal_shells::load(&data_dir).log_err().flatten();
        let prompt_suggestions = prompt_suggestions::load(&data_dir)
            .log_err()
            .unwrap_or(false);
        let approve_in_bypass = approve_in_bypass::load(&data_dir)
            .log_err()
            .unwrap_or(false);
        let native_subagents = native_subagents::load(&data_dir).log_err().unwrap_or(true);
        let instructions = instructions::load(&data_dir).log_err().unwrap_or_default();
        let model_preferences = model_preferences::load(&data_dir)
            .log_err()
            .unwrap_or_default();
        let cleanup_file = workspace_cleanup::load(&data_dir)
            .log_err()
            .unwrap_or_default();
        let artifacts = ArtifactStore::load(&data_dir);
        let moves = super::thread_moves::ThreadMoves::load(&data_dir);
        // The log of the catalog's changes (`tools/activity.rs`).
        let activities = tools::Activities::load(data_dir.join("activity.jsonl"));
        let transcript_saver = transcripts::TranscriptSaver::new(data_dir.clone());
        let attachment_writer = agent_thread::AttachmentWriter::start();
        // A handed-over socket keeps the port open links name; binding it again would fail
        // while the server before still holds it.
        #[cfg(unix)]
        let pages_socket = match config.handed_over.as_mut() {
            Some(handed_over) => {
                pages::PagesListener::HandedOver(handed_over.pages_listener.take())
            }
            None => pages::PagesListener::Bind,
        };
        #[cfg(not(unix))]
        let pages_socket = pages::PagesListener::Bind;
        let artifact_pages = pages::start(&runtime, &data_dir, inputs.clone(), pages_socket);
        network.set_pages_address(artifact_pages.as_ref().map(|pages| pages.address.clone()));
        let exit_routes =
            crate::exit_route::ExitRoutes::new(&data_dir, runtime.clone(), inputs.clone());
        // Handed over, the exit's and the route's ports stay open through the update.
        #[cfg(unix)]
        if let Some(handed_over) = config.handed_over.as_mut() {
            network.adopt_exit_sockets(std::mem::take(&mut handed_over.exit_listeners));
            if let Some(socket) = handed_over.route_listener.take() {
                exit_routes.adopt_socket(socket).log_err();
            }
        }
        let browser_programs = config.agent_control.as_ref().and_then(|control| {
            let directory = data_dir.join("browser");
            browser::install(&directory, &control.executable)
                .log_err()
                .map(|()| directory)
        });
        let mut server = Self {
            runtime,
            inputs,
            next_client_id,
            machine,
            data_dir,
            custom_agents: config.custom_agents,
            agent_control: config.agent_control,
            browser_programs,
            hands_pages_to_clients: config.hands_pages_to_clients,
            remote_logins: HashSet::default(),
            terminal_shell: config.terminal_shell,
            chosen_shell,
            agent_cli_home: config.agent_cli_home,
            shell_environment_ready: config.shell_environment_ready,
            #[cfg(unix)]
            listener: config.listener,
            handing_off: false,
            #[cfg(unix)]
            pending_hand_off: None,
            #[cfg(unix)]
            pausing_threads: HashSet::default(),
            handed_off,
            restart: Default::default(),
            restarts_to_update: config.restarts_to_update,
            started_at: super::server_status::now_millis(),
            tool_sessions: HashMap::default(),
            mcp_proxy: crate::mcp_proxy::Sessions::default(),
            renewals: collections::HashMap::default(),
            mcp_sign_in_waits: Vec::new(),
            mcp_sign_in_wait_generation: 0,
            follow_ups: HashMap::default(),
            moving_threads: HashMap::default(),
            moves,
            cloning: HashSet::default(),
            git_pushes: HashMap::default(),
            pending_session_choices: HashMap::default(),
            pending_tool_calls: Vec::new(),
            pending_prompts: Vec::new(),
            message_ids: Default::default(),
            pending_mention_reads: Vec::new(),
            workspace_setups: HashMap::default(),
            saved_workspace_setups,
            branches_to_name: HashMap::default(),
            reading_prompts: Vec::new(),
            queues,
            tool_results: ToolResults::default(),
            connected_apps: Default::default(),
            setup: tools::SetupState::default(),
            app_calls: tools::AppCalls::default(),
            activities,
            secret_files,
            secret_calls: HashMap::default(),
            saving_secrets: Default::default(),
            relays: tools::Relays::default(),
            projects_revision_sent: projects.revision(),
            projects_sent: projects.client_snapshot(),
            projects_log: super::session_resume::ProjectsLog::new(projects.revision()),
            kept_copies: Default::default(),
            registry_sent: RegistrySnapshot::default(),
            agent_settings_revision_sent: agent_settings.revision(),
            accounts_revision_sent: accounts.revision(),
            accounts_sent: accounts.all().clone(),
            skills_sent: Vec::new(),
            instructions_sent: instructions.clone(),
            instructions_warnings_sent: Vec::new(),
            mcp_servers_sent: mcp_servers.clone(),
            projects,
            repository_checks: RepositoryChecks::default(),
            git_head_folders: BTreeSet::new(),
            git_head_folders_checked: None,
            reading_git_heads: false,
            favicon_projects: BTreeMap::new(),
            reading_favicons: false,
            favicons_asked_again: false,
            reading_copy_statuses: false,
            reading_terminal_folders: false,
            terminal_folder_gits: BTreeMap::new(),
            storage: Storage {
                cleanup: WorkspaceCleanup {
                    rules: cleanup_file.rules.clone(),
                    last_run: cleanup_file.last_run.clone(),
                    running: false,
                },
                ..Storage::default()
            },
            storage_reads: storage_reads::StorageReads::default(),
            usage_stats: Default::default(),
            machine_load: Default::default(),
            scanning_local_servers: false,
            local_servers_read_at: None,
            cleanups: workspace_cleanup::Cleanups::new(&cleanup_file),
            artifacts,
            pages: artifact_pages,
            artifacts_revision_sent: 0,
            registry,
            agent_settings,
            accounts,
            reading_accounts: HashSet::default(),
            accounts_to_read_again: HashSet::default(),
            account_locks: HashMap::default(),
            account_sync: Default::default(),
            limit_reset_attempts: HashMap::default(),
            quota_limits: HashMap::default(),
            reset_reads: HashMap::default(),
            usage_backoffs: HashMap::default(),
            added_accounts: HashSet::default(),
            failed_turns: HashMap::default(),
            http_client,
            skills: Vec::new(),
            skills_synced: false,
            skill_targets_synced: Vec::new(),
            skill_accounts_revision: 0,
            mcp_servers,
            mcp_auth,
            threads: HashMap::default(),
            login_sessions: HashMap::default(),
            next_login_session_id: 1,
            login_check_generations: HashMap::default(),
            terminals: Terminals::new(agent_sessions),
            kept_shells: None,
            machine_icon_sent: machine_icon.clone(),
            https_exit_sent: false,
            machine_icon,
            title_generation_sent: title_generation.clone(),
            title_generation,
            storage_sent: Storage::default(),
            network,
            exit_routes,
            title_generation_path: config.title_generation_path,
            generated_titles: HashSet::default(),
            title_tries: HashMap::default(),
            auto_archive_days,
            subthread_limit,
            starting_tasks: Vec::new(),
            always_allowed_tools,
            model_preferences,
            acp_v2,
            prompt_suggestions,
            approve_in_bypass,
            native_subagents,
            instructions,
            instructions_warnings: Vec::new(),
            instructions_synced: false,
            instructions_accounts_revision: 0,
            reading_task_changes: HashSet::default(),
            told_questions: HashMap::default(),
            left_running_since: HashMap::default(),
            tasks_looked_at: None,
            clients: HashMap::default(),
            registry_changed: false,
            changed_connections: HashSet::default(),
            thread_frame_scheduled: false,
            taught_offers: HashMap::default(),
            skill_baselines: HashMap::default(),
            project_skills_tail: None,
            project_skills_failures: Default::default(),
            repo_skills_tail: None,
            repo_skills_checked_at: None,
            repo_skills_looked_at: Default::default(),
            draft_due: HashMap::default(),
            agents_idle_since: HashMap::default(),
            agent_connections: Default::default(),
            updates_waiting_for_commands: Default::default(),
            agent_sweep_at: None,
            draft_sweep_at: None,
            saved_transcripts: HashMap::default(),
            transcript_saver,
            message_index: Default::default(),
            attachment_writer,
            transcript_save_scheduled: false,
            restarts,
            keep_awake: KeepAwake::new(config.keep_awake),
            stopping: false,
            forwarders: JoinSet::new(),
        };
        let sharing_to_start: Vec<AgentId> = server
            .accounts
            .all()
            .iter()
            .filter(|(_, accounts)| accounts.shared.is_none() && !accounts.accounts.is_empty())
            .map(|(agent_id, _)| agent_id.clone())
            .collect();
        for agent_id in sharing_to_start {
            server.start_account_sharing(&agent_id);
        }
        server.recover_moves();
        server.sync_exit_routes();
        server.forward(registry_inbox, Input::Registry);
        server.registry_sent = server.registry_snapshot();
        server.list_skills();
        server.skills_sent = server.skills.clone();
        server.forget_gone_workspaces();
        server.refresh_repositories();
        // Before the threads handed over, which show them.
        server.load_workspace_setups();
        #[cfg(unix)]
        let handed_follow_ups = config.handed_over.map(|handed_over| {
            let crate::handoff::HandedOver {
                manifest,
                ptys,
                pages_listener: _,
                exit_listeners: _,
                route_listener: _,
                agent_pipes,
            } = handed_over;
            let panes = manifest.workspace_panes();
            let shells = server.keep_workspace_shells(panes);
            server.adopt_terminals(manifest.terminals, &shells, manifest.palette, ptys);
            server.adopt_agents(manifest.agents, agent_pipes);
            manifest.follow_ups
        });
        #[cfg(not(unix))]
        let handed_follow_ups = None;
        if handed_follow_ups.is_none() {
            server.keep_workspace_shells(Vec::new());
        }
        // After a handoff, once the server before has let go of its agents (`main`'s
        // takeover); at once otherwise.
        let after_takeover = handed_follow_ups.is_some();
        // A continued agent is a new process, which doesn't run the subagents of the one before.
        server.end_orphaned_subagents();
        server.plan_continuations(unfinished_work, handed_follow_ups);
        // Tasks whose agents were handed over or are continued go on, and report as usual.
        let Server {
            projects,
            threads,
            restarts,
            ..
        } = &mut server;
        tools::interrupt_unfinished_tasks(projects, |thread_id| {
            threads.contains_key(&thread_id) || restarts.will_continue(thread_id)
        });
        if !after_takeover {
            server
                .inputs
                .unbounded_send(Input::Run(Box::new(Server::continue_after_restart)))
                .log_err();
        }
        server.queue_agent_resumes();
        server.start_next_agent_resume();
        let opened_by = Instant::now() + OPEN_GRACE;
        for thread in server.projects.threads() {
            if thread.is_draft {
                server.draft_due.insert(thread.id, opened_by);
            }
        }
        for thread_id in continuations::list(&server.data_dir) {
            if server.projects.thread(thread_id).is_none() {
                continuations::remove(&server.data_dir, thread_id).log_err();
            }
        }
        // Those of threads removed along with their project.
        let orphaned = Attachments::threads_with_attachments(&server.data_dir)
            .into_iter()
            .filter(|thread_id| server.projects.thread(*thread_id).is_none())
            .collect();
        server.delete_attachments(orphaned);
        for thread_id in transcripts::list(&server.data_dir) {
            if server.projects.thread(thread_id).is_none() {
                server.transcript_saver.remove(thread_id);
            }
        }
        server.sweep_drafts();
        server.archive_stale_threads();
        server.spawn_then(machine_kind::detect(), |server, detected| {
            server.machine_icon.detected = detected;
        });
        server.find_title_providers();
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(REPOSITORY_SWEEP_INTERVAL).await;
                let sweep = Input::Run(Box::new(|server: &mut Server| {
                    server.refresh_repositories();
                    // An icon put in a project's folder, while an app shows them. A new
                    // project or a chosen icon is looked at at once.
                    if server.has_session_subscribers() {
                        server.refresh_favicons();
                    }
                }));
                if inputs.unbounded_send(sweep).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(GIT_HEAD_INTERVAL).await;
                let refresh = Input::Run(Box::new(|server: &mut Server| {
                    server.refresh_git_heads();
                    server.refresh_copy_statuses();
                    server.refresh_terminal_folders();
                }));
                if inputs.unbounded_send(refresh).is_err() {
                    break;
                }
            }
        });
        server.trim_log();
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(storage_reads::LOG_CHECK_INTERVAL).await;
                let trim = Input::Run(Box::new(|server: &mut Server| server.trim_log()));
                if inputs.unbounded_send(trim).is_err() {
                    break;
                }
            }
        });
        server.sweep_secret_files();
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(crate::secret_files::SWEEP_INTERVAL).await;
                let sweep = Input::Run(Box::new(|server: &mut Server| server.sweep_secret_files()));
                if inputs.unbounded_send(sweep).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(auto_archive::AUTO_ARCHIVE_INTERVAL).await;
                let sweep = Input::Run(Box::new(|server: &mut Server| {
                    server.archive_stale_threads();
                    server.forget_old_arrivals();
                }));
                if inputs.unbounded_send(sweep).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        let data_dir = server.data_dir.clone();
        server.runtime.spawn(async move {
            tokio::time::sleep(workspace_cleanup::FIRST_CLEANUP_DELAY).await;
            loop {
                crate::workspaces::delete_leftovers(&data_dir).await;
                let cleanup =
                    Input::Run(Box::new(|server: &mut Server| server.clean_up_workspaces()));
                if inputs.unbounded_send(cleanup).is_err() {
                    break;
                }
                tokio::time::sleep(workspace_cleanup::CLEANUP_INTERVAL).await;
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(local_server_scans::SCAN_INTERVAL).await;
                let scan = Input::Run(Box::new(|server: &mut Server| server.scan_local_servers()));
                if inputs.unbounded_send(scan).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(storage_reads::STORAGE_CHECK_INTERVAL).await;
                let refresh = Input::Run(Box::new(|server: &mut Server| server.refresh_storage()));
                if inputs.unbounded_send(refresh).is_err() {
                    break;
                }
            }
        });
        let inputs = server.inputs.clone();
        server.runtime.spawn(async move {
            loop {
                tokio::time::sleep(tools::REMOTE_TASK_POLL_INTERVAL).await;
                let poll = Input::Run(Box::new(|server: &mut Server| server.poll_remote_tasks()));
                if inputs.unbounded_send(poll).is_err() {
                    break;
                }
            }
        });
        server.refresh_git_heads();
        server.refresh_favicons();
        // The sign-ins kept on disk go onto the rows, and the servers that need one are
        // probed as the plan's "when it's saved and when a session starts" says.
        server.refresh_sign_in_statuses();
        server.probe_sign_ins();
        server.start_usage_refreshes();
        server.start_account_sync();
        server.resume_limit_waits();
        Ok(server)
    }
}

fn registry_dir(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("agents").join("registry")
}
