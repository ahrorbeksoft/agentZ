//! What a thread's agent reports, applied to the projects and its account's settings.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agent_thread::{AgentThreadEvent, ReturnedMessage};
use agentz_protocol::ConnectionId;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::{AgentId, AgentSettings, RememberedSidekick};
use agentz_protocol::models::ModelGrammar;
use agentz_protocol::models::devin::{self, DevinModel};
use agentz_protocol::skills::{FoundKind, FoundSkill};
use projects::{ThreadId, TurnFailure};
use util::ResultExt as _;

use crate::accounts::{self, AccountStore};
use crate::agent_settings::AgentSettingsStore;
use crate::continuations;
use crate::skills;

use super::{FollowUp, Server, thread_title_from_prompt};

/// The skills an account's folders held when a thread's turn began, so its end can tell the
/// skills the turn made (design/skills-sharing topic 2 B).
pub(super) struct SkillBaseline {
    agent_id: AgentId,
    account: AccountId,
    paths: BTreeSet<PathBuf>,
}

/// The settings the account keeps for itself (the agent's, for the External account),
/// borrowed.
fn known_settings<'a>(
    accounts: &'a AccountStore,
    agent_settings: &'a AgentSettingsStore,
    agent_id: &AgentId,
    account: Option<AccountId>,
) -> Option<&'a AgentSettings> {
    match account {
        None => agent_settings.all().get(agent_id),
        Some(id) => accounts
            .all()
            .get(agent_id)?
            .account(id)
            .map(|account| &account.settings),
    }
}

/// The settings and modes a session offers, and the account it taught them.
#[derive(Clone)]
pub(super) struct Offers {
    account: Option<AccountId>,
    config_options: Vec<acp::SessionConfigOption>,
    modes: Option<acp::SessionModeState>,
}

impl Offers {
    /// Whether a session offers the same settings and choices, whatever it has chosen: a
    /// thread switching its own model teaches its account nothing new.
    fn same_as(
        &self,
        account: Option<AccountId>,
        config_options: &[acp::SessionConfigOption],
        modes: Option<&acp::SessionModeState>,
    ) -> bool {
        self.account == account
            && self.config_options.len() == config_options.len()
            && self
                .config_options
                .iter()
                .zip(config_options)
                .all(|(taught, offered)| same_option(taught, offered))
            && match (&self.modes, modes) {
                (Some(taught), Some(offered)) => taught.available_modes == offered.available_modes,
                (None, None) => true,
                _ => false,
            }
    }
}

/// Whether two settings offer the same choices, whichever is chosen.
fn same_option(taught: &acp::SessionConfigOption, offered: &acp::SessionConfigOption) -> bool {
    taught.id == offered.id
        && taught.name == offered.name
        && taught.description == offered.description
        && taught.category == offered.category
        && match (&taught.kind, &offered.kind) {
            (acp::SessionConfigKind::Select(taught), acp::SessionConfigKind::Select(offered)) => {
                taught.options == offered.options
            }
            (acp::SessionConfigKind::Boolean(_), acp::SessionConfigKind::Boolean(_)) => true,
            (taught, offered) => taught == offered,
        }
}

impl Server {
    /// Keeps what the session just taught its account. Connections that have gone are dropped
    /// here, as each new one is first kept, so the map stays as long as the live ones.
    fn remember_taught_offers(&mut self, connection: ConnectionId, offers: Offers) {
        if !self.taught_offers.contains_key(&connection) {
            let (threads, login_sessions) = (&self.threads, &self.login_sessions);
            self.taught_offers.retain(|connection, _| match connection {
                ConnectionId::Thread(thread_id) => threads.contains_key(thread_id),
                ConnectionId::LoginSession(id) => login_sessions.contains_key(id),
            });
        }
        self.taught_offers.insert(connection, offers);
    }

    /// Applies what the thread reports to the projects and its account's settings.
    pub(super) fn thread_changed(&mut self, connection: ConnectionId) {
        self.changed_connections.insert(connection);
        // Set before a turn's end is applied, so it doesn't complete the thread; cleared after,
        // once the thread's working is up to date.
        let waiting = match connection {
            ConnectionId::Thread(thread_id) => {
                self.note_agent_connection(thread_id);
                let waiting = self.is_waiting(thread_id);
                if waiting {
                    self.projects.set_thread_waiting(thread_id, true);
                }
                Some((thread_id, waiting))
            }
            ConnectionId::LoginSession(_) => None,
        };
        // A subagent's turn is its parent's agent's, which reads the account as it ends.
        let mut runs_in_parent = false;
        let (thread, agent_id, account) = match connection {
            ConnectionId::Thread(thread_id) => {
                let record = self.projects.thread(thread_id);
                let agent_id = record
                    .and_then(|thread| thread.agent_id.clone())
                    .map(AgentId::new);
                let account = record.and_then(|thread| thread.account);
                runs_in_parent = record
                    .and_then(|thread| thread.task.as_ref())
                    .is_some_and(projects::Task::is_agents_own);
                (self.threads.get_mut(&thread_id), agent_id, account)
            }
            ConnectionId::LoginSession(login_session_id) => {
                match self.login_sessions.get_mut(&login_session_id) {
                    Some(login_session) => (
                        Some(&mut login_session.thread),
                        Some(login_session.agent_id.clone()),
                        login_session.account,
                    ),
                    None => (None, None, None),
                }
            }
        };
        let Some(thread) = thread else {
            return;
        };
        let events = thread.take_events();
        // What still waits, once a handoff went or was dropped, for its file.
        let pending_handoffs = events
            .iter()
            .any(|event| {
                matches!(
                    event,
                    AgentThreadEvent::HandoffSent | AgentThreadEvent::HandoffDropped
                )
            })
            .then(|| thread.state.pending_handoffs.clone());
        let mut paused = false;
        let model = thread.model_name();
        // This runs for every message the agent sends, streamed chunks included, so what the
        // account already knows isn't copied and compared through its whole settings again.
        let known = agent_id.as_ref().and_then(|agent_id| {
            known_settings(&self.accounts, &self.agent_settings, agent_id, account)
        });
        // Only what this session offers anew is taught: the account's sessions can each offer
        // something else (one of Devin's started earlier lists other models, and each has its
        // own model chosen), and teaching whichever reported last swapped the account's models
        // back and forth with every message its threads streamed.
        let has_offers = !thread.config_options().is_empty() || thread.modes().is_some();
        let offers_changed = has_offers
            && (known.is_none_or(|known| known.copied_defaults)
                || self.taught_offers.get(&connection).is_none_or(|taught| {
                    !taught.same_as(account, thread.config_options(), thread.modes())
                }));
        let offers = offers_changed.then(|| Offers {
            account,
            config_options: thread.config_options().to_vec(),
            modes: thread.modes().cloned(),
        });
        let logged_in = thread.state.logged_in;
        let turn_failed = thread.turn_error().is_some();
        // Read once here: the events only say when it's news.
        let failure = thread.failure();
        let stopped_at_block = thread.stopped_at_blocked_action();
        let mut logged_in_or_out = false;
        let mut logged_in_here = false;
        // Told now, unlike `logged_in`, which another thread's logout can have outdated.
        let mut found_logged_in = false;
        let mut logout_done = false;
        let mut reported_login = None;
        let mut turn_ended = false;
        let mut subagent_events = Vec::new();
        // The session's latest actual model report: a change's optimistic view already has
        // the new model with the old one's efforts, so per-model efforts and fusion
        // sidekicks are learned from confirmed reports only.
        let mut model_report = None;
        let mut quota = None;
        let mut returned = Vec::new();
        let mut message_sent = false;

        for event in events {
            match (connection, event) {
                (_, AgentThreadEvent::QuotaUpdated(pools)) => quota = Some(pools),
                (ConnectionId::Thread(thread_id), AgentThreadEvent::WorkingChanged(working)) => {
                    self.projects.set_thread_working(thread_id, working);
                    if let Some(since) = self
                        .threads
                        .get(&thread_id)
                        .and_then(|thread| thread.turn_started_at())
                    {
                        self.projects.set_working_since(thread_id, since);
                    }
                    message_sent |= working;
                    if working {
                        self.turn_started(thread_id);
                        self.skill_baseline(thread_id, agent_id.as_ref(), account);
                    }
                    turn_ended |= !working;
                    if !working && failure.is_some() {
                        self.projects.set_thread_failure(thread_id, failure);
                    }
                    // A subthread's parent goes on from its end, which names the block.
                    let is_subthread = self
                        .projects
                        .thread(thread_id)
                        .is_some_and(|thread| thread.task.is_some());
                    self.projects.set_thread_stopped_at_block(
                        thread_id,
                        !working && stopped_at_block && !is_subthread,
                    );
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::MessageFailed) => {
                    self.projects.set_thread_failure(thread_id, failure);
                    message_sent = true;
                }
                (ConnectionId::Thread(_), AgentThreadEvent::MessagesReturned(messages)) => {
                    returned.extend(messages)
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::SessionStarted(session)) => {
                    self.projects
                        .set_thread_session(thread_id, session.0.to_string())
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::SessionLogin(login)) => {
                    self.projects.set_session_login(thread_id, login)
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::TitleChanged(title)) => {
                    if self.takes_agents_title(thread_id, &title) {
                        self.projects
                            .rename_thread(thread_id, thread_title_from_prompt(&title));
                        self.name_branch_after_title(thread_id);
                    }
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::FirstPrompt(title)) => {
                    self.projects
                        .rename_thread(thread_id, thread_title_from_prompt(&title));
                }
                // As in Zed, the user's last choice becomes the default, here the account's,
                // but only where Settings doesn't set one ([`AgentSettings::last_mode`]).
                (
                    ConnectionId::Thread(_),
                    AgentThreadEvent::ConfigOptionChanged(config_id, value),
                ) => {
                    if let Some(agent_id) = &agent_id {
                        self.change_account_choices(agent_id, account, |settings| {
                            settings
                                .last_config_options
                                .insert(config_id.0.to_string(), value);
                        });
                    }
                }
                (
                    _,
                    AgentThreadEvent::ModelReported {
                        model,
                        efforts,
                        changed,
                        restoring,
                    },
                ) => {
                    // The latest report wins, keeping whether any of them was a new model
                    // the session stays on — a change mid-turn counts too; one still
                    // being superseded by the session's own settings doesn't.
                    let confirmed_change = changed && !restoring;
                    model_report = Some(match model_report {
                        Some((_, _, any)) => (model, efforts, any || confirmed_change),
                        None => (model, efforts, confirmed_change),
                    });
                }
                (ConnectionId::Thread(_), AgentThreadEvent::ModeChanged(mode)) => {
                    if let Some(agent_id) = &agent_id {
                        self.change_account_choices(agent_id, account, |settings| {
                            settings.last_mode = Some(mode)
                        });
                    }
                }
                (ConnectionId::Thread(thread_id), AgentThreadEvent::ModeBeforePlan(mode)) => {
                    self.projects.set_mode_before_plan(thread_id, mode)
                }
                // What agentZ logged in, until the agent is logged out or in again elsewhere.
                (_, AgentThreadEvent::LoggedIn(method)) => {
                    logged_in_or_out = true;
                    logged_in_here = true;
                    found_logged_in = true;
                    if let Some(agent_id) = &agent_id {
                        self.update_account_settings(agent_id, account, |settings| {
                            settings.logged_in(method.to_string())
                        });
                    }
                }
                (_, AgentThreadEvent::LoggedOut) => {
                    logged_in_or_out = true;
                    if let Some(agent_id) = &agent_id {
                        self.update_account_settings(agent_id, account, AgentSettings::logged_out);
                        self.reader_logged_out(agent_id, account);
                    }
                }
                (_, AgentThreadEvent::SessionProvedLogin) => found_logged_in = true,
                (_, AgentThreadEvent::LogoutDone) => logout_done = true,
                (_, AgentThreadEvent::AccountReported(status)) => {
                    reported_login = Some(status.is_logged_in());
                    found_logged_in |= status.is_logged_in();
                    if let Some(agent_id) = &agent_id {
                        self.update_account_settings(agent_id, account, |settings| {
                            settings.account_reported(&status)
                        });
                    }
                }
                (ConnectionId::Thread(_), AgentThreadEvent::Paused) => paused = true,
                (
                    ConnectionId::Thread(_),
                    AgentThreadEvent::HandoffSent | AgentThreadEvent::HandoffDropped,
                ) => {}
                // Unless more work was sent to it since: then its next end is told.
                (ConnectionId::Thread(_), AgentThreadEvent::TaskNoticeSent(tasks)) => {
                    for task in tasks {
                        self.projects.update_task(task, |task| {
                            if task.outcome.is_some() {
                                task.delivered = true;
                            }
                        });
                    }
                }
                (
                    ConnectionId::Thread(_),
                    event @ (AgentThreadEvent::WorkflowLaunched { .. }
                    | AgentThreadEvent::SubagentStarted(_)
                    | AgentThreadEvent::SubagentUpdate { .. }
                    | AgentThreadEvent::SubagentPrompted { .. }
                    | AgentThreadEvent::SubagentEnded { .. }),
                ) => subagent_events.push(event),
                (ConnectionId::LoginSession(_), _) => {}
            }
        }
        // What the session actually reports, not the optimistic view: per model, so an
        // effort for another than the current one is checked against its own list
        // (`AgentSettings::model_efforts`) — a login session's teaches too — and a
        // confirmed fusion model on a thread remembers its sidekick for the lead.
        if let (Some(agent_id), Some((model, efforts, confirmed_change))) =
            (&agent_id, model_report)
        {
            let pairing = match (
                confirmed_change && matches!(connection, ConnectionId::Thread(_)),
                devin::parse(&model),
            ) {
                (true, DevinModel::Fusion { lead, sidekick, .. })
                    if self
                        .account_description(agent_id)
                        .is_some_and(|description| {
                            description.model_grammar == ModelGrammar::Devin
                        }) =>
                {
                    Some((lead.to_string(), sidekick.to_string()))
                }
                _ => None,
            };
            // Read once; write only when the account doesn't already have this. A confirmed
            // pairing always refreshes its `used_at`, the same sidekick reused too.
            let new_report = pairing.is_some()
                || known_settings(&self.accounts, &self.agent_settings, agent_id, account)
                    .is_none_or(|settings| settings.model_efforts.get(&model) != Some(&efforts));
            if new_report {
                self.update_account_settings(agent_id, account, |settings| {
                    if settings.model_efforts.get(&model) != Some(&efforts) {
                        settings
                            .model_efforts
                            .insert(model.clone(), efforts.clone());
                    }
                    if let Some((lead, sidekick)) = pairing {
                        settings.fusion_sidekicks.insert(
                            lead,
                            RememberedSidekick {
                                sidekick,
                                used_at: SystemTime::now(),
                            },
                        );
                    }
                });
            }
        }
        if let ConnectionId::Thread(thread_id) = connection {
            if message_sent {
                // A message, whether it got through or not, makes a draft a thread.
                self.projects.set_draft(thread_id, false);
                self.draft_due.remove(&thread_id);
                // Kept at once: the app that sent it keeps no copy once the thread shows it.
                self.save_transcript(thread_id);
            }
            if !returned.is_empty() {
                self.queue_returned_messages(thread_id, returned);
            }
            for event in subagent_events {
                self.subagent_event(thread_id, event);
            }
            if let Some(pending_handoffs) = pending_handoffs {
                continuations::save(&self.data_dir, thread_id, &pending_handoffs).log_err();
            }
        }
        if let Some((thread_id, false)) = waiting {
            self.projects.set_thread_waiting(thread_id, false);
        }
        if turn_ended
            && !runs_in_parent
            && let ConnectionId::Thread(thread_id) = connection
        {
            self.title_after_first_turn(thread_id);
            self.made_skills(thread_id);
        }
        if paused && let ConnectionId::Thread(thread_id) = connection {
            self.move_paused(thread_id);
            #[cfg(unix)]
            self.thread_paused(thread_id);
        }

        // Remembered so clients can name the model of threads that aren't open.
        if let (ConnectionId::Thread(thread_id), Some(model)) = (connection, model) {
            self.projects.set_thread_model(thread_id, model);
        }
        // And so the account's settings can list its options without starting it.
        if let Some(agent_id) = &agent_id
            && let Some(offers) = offers
        {
            self.remember_taught_offers(connection, offers.clone());
            self.update_account_settings(agent_id, account, |settings| {
                settings.learn_offers(offers.config_options, offers.modes)
            });
        }
        if let Some(agent_id) = &agent_id {
            if logged_in_here {
                if let ConnectionId::Thread(thread_id) = connection
                    && failure == Some(TurnFailure::LoginNeeded)
                {
                    self.projects.set_thread_failure(thread_id, None);
                }
                self.keep_key_of_login(connection, agent_id, account);
                // The new login has its own identity and limits, and with a key, maybe its
                // own reader.
                self.read_account_if_it_can(agent_id, account);
            }
            self.thread_login_changed(
                agent_id,
                account,
                logged_in,
                logged_in_or_out,
                reported_login,
            );
            if found_logged_in {
                self.account_logged_in(agent_id, account, Some(connection));
            }
            if logout_done && let Some(account) = account {
                self.end_logged_out_threads(agent_id, account, connection);
            }
            if let Some(pools) = quota {
                self.keep_quota(agent_id, account, &pools);
            }
            // The turn moved its account's limits.
            if turn_ended && !runs_in_parent {
                if turn_failed && let ConnectionId::Thread(thread_id) = connection {
                    self.quota_exceeded(thread_id, agent_id, account);
                    self.turn_failed(thread_id, agent_id, account);
                }
                self.read_usage(agent_id, account);
            }
        }
    }

    /// Queues again the messages sent into the thread's turn whose agent went away before it
    /// took them in, before those that came since.
    fn queue_returned_messages(&mut self, thread_id: ThreadId, returned: Vec<ReturnedMessage>) {
        let mut queued = Vec::new();
        for message in returned.into_iter().rev() {
            match message {
                ReturnedMessage::Queued(id) => queued.push(id),
                ReturnedMessage::FromAgent { text, from, notice } => self
                    .follow_ups
                    .entry(thread_id)
                    .or_default()
                    .push_front(FollowUp {
                        text,
                        from,
                        task: None,
                        question: None,
                        mcp_notice: notice,
                    }),
            }
        }
        self.return_to_queue(thread_id, |sending| queued.contains(&sending.id));
    }

    /// The skills folders of the account's home, none of the agent's outside ones: where a
    /// skill the agent makes is its account's (topic 2 B).
    fn account_skill_folders(&self, agent_id: &AgentId, account: AccountId) -> Vec<PathBuf> {
        let Some(description) = self.account_description(agent_id) else {
            return Vec::new();
        };
        let Ok(home) = accounts::home(&self.data_dir, agent_id, account) else {
            return Vec::new();
        };
        description
            .skill_folders(self.skills_user_home(), Some(&home))
            .log_err()
            .flatten()
            .map(|(folder, others)| {
                std::iter::once(folder)
                    .chain(others)
                    .filter(|folder| {
                        folder.starts_with(&home)
                            && skills::found::check_directory(&home, folder)
                                .log_err()
                                .is_some()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Remembers the skills the thread's account already has as its turn starts, so the turn's
    /// end tells what it made.
    fn skill_baseline(
        &mut self,
        thread_id: ThreadId,
        agent_id: Option<&AgentId>,
        account: Option<AccountId>,
    ) {
        let (Some(agent_id), Some(account)) = (agent_id, account) else {
            return;
        };
        let folders = self.account_skill_folders(agent_id, account);
        if folders.is_empty() {
            return;
        }
        let paths = skills::found::account_skills(&folders, &skills::folder(&self.data_dir));
        self.skill_baselines.insert(
            thread_id,
            SkillBaseline {
                agent_id: agent_id.clone(),
                account,
                paths,
            },
        );
    }

    /// Reports the skills the thread's turn left in its account's folders: those its baseline
    /// didn't have. Another turn running on the account at once learns them too, so it doesn't
    /// report them again.
    fn made_skills(&mut self, thread_id: ThreadId) {
        let Some(baseline) = self.skill_baselines.remove(&thread_id) else {
            return;
        };
        let folders = self.account_skill_folders(&baseline.agent_id, baseline.account);
        let now = skills::found::account_skills(&folders, &skills::folder(&self.data_dir));
        let made: Vec<PathBuf> = now.difference(&baseline.paths).cloned().collect();
        if made.is_empty() {
            return;
        }
        for other in self.skill_baselines.values_mut() {
            if other.agent_id == baseline.agent_id && other.account == baseline.account {
                other.paths.extend(made.iter().cloned());
            }
        }
        let already: Vec<String> = self.skills.iter().map(|skill| skill.name.clone()).collect();
        if let Some(thread) = self.threads.get_mut(&thread_id) {
            for path in made {
                let Some((name, description)) = skills::found::skill_at(&path) else {
                    continue;
                };
                thread.made_skill(FoundSkill {
                    already_added: already.contains(&name),
                    name,
                    description,
                    path,
                    agents: vec![baseline.agent_id.clone()],
                    account: Some(baseline.account),
                    kind: FoundKind::Skill,
                });
            }
        }
    }
}
