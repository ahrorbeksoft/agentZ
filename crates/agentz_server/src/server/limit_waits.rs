//! Continue at reset: a thread stopped by its account's limit gets "Continue." when the limit
//! resets, as t3code's "Resume at reset" does. The account's "When a limit is reached" choice
//! has every thread on it wait, and the limit notice's button one thread. The server keeps the
//! time in the thread ([`projects::Thread::continues_at`]) and sends the message itself, so it
//! goes with the app closed and after a restart.
//!
//! A limit is a turn that ended with an error while the account's next read has a window used
//! up, as the app's notice takes it: the agents' error texts aren't parsed. An agent that ends
//! the turn with ACP's quota-exceeded error (-32003) says so itself, with the reset.

use std::time::{Duration, Instant, SystemTime};

use agent_thread::AgentThread;
use agentz_protocol::accounts::{AccountId, AtLimit, used_up_window};
use agentz_protocol::agents::AgentId;
use agentz_protocol::{ConnectionId, PromptPart, Request};
use anyhow::{Context as _, Result};
use projects::{ThreadId, TurnFailure};
use util::ResultExt as _;

use super::Server;

const CONTINUE_MESSAGE: &str = "Continue.";
/// The longest a wait sleeps before it looks at the clock again: the reset is a time of day,
/// and the clock a sleep runs on stops while the Mac sleeps.
const CLOCK_CHECK: Duration = Duration::from_secs(60);

impl Server {
    /// A turn that starts, by the user or by the wait, ends the wait. One the agent starts on
    /// its own doesn't: Claude Agent goes on once a background task ends, and at the limit that
    /// turn stops at once, with the limit in its text rather than as an error.
    pub(super) fn turn_started(&mut self, thread_id: ThreadId) {
        if self
            .threads
            .get(&thread_id)
            .is_some_and(AgentThread::works_on_its_own)
        {
            return;
        }
        self.failed_turns.remove(&thread_id);
        self.forget_failed_move(thread_id);
        self.projects.set_continues_at(thread_id, None);
        self.projects.set_thread_failure(thread_id, None);
    }

    /// The turn ended with an error: the read that follows says whether a limit stopped it.
    pub(super) fn turn_failed(
        &mut self,
        thread_id: ThreadId,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) {
        // The agent said it's a limit, and when it resets (ACP's quota-exceeded error).
        let now = SystemTime::now();
        if self.waits_for_reset(thread_id, agent_id, account)
            && let Some(resets_at) = self
                .threads
                .get(&thread_id)
                .and_then(AgentThread::quota_exceeded)
                .and_then(|exceeded| exceeded.resets_at)
                .filter(|resets_at| *resets_at > now)
        {
            self.continue_at(thread_id, resets_at);
            return;
        }
        if self.usage_reader(agent_id, account).is_some() {
            self.failed_turns.insert(thread_id, Instant::now());
        }
    }

    /// Whether the thread goes on by itself once a limit that stopped it resets. A subthread
    /// takes only its task, and its parent sees it stop.
    fn waits_for_reset(
        &self,
        thread_id: ThreadId,
        agent_id: &AgentId,
        account: Option<AccountId>,
    ) -> bool {
        self.projects
            .thread(thread_id)
            .is_some_and(|thread| thread.task.is_none())
            && self.continues_at_reset(agent_id, account)
    }

    /// After a read of the account that started at `started`: its threads whose turns failed
    /// before then were stopped by a limit if the read has a window used up, which their
    /// state then says, and wait for the reset if they're to.
    pub(super) fn wait_for_limits_found(
        &mut self,
        agent_id: &AgentId,
        account: Option<AccountId>,
        started: Instant,
    ) {
        let projects = &self.projects;
        self.failed_turns
            .retain(|thread_id, _| projects.thread(*thread_id).is_some());
        let failed: Vec<(ThreadId, Instant)> = self
            .failed_turns
            .iter()
            .filter(|(thread_id, _)| {
                self.projects.thread(**thread_id).is_some_and(|thread| {
                    thread.agent_id.as_deref() == Some(&*agent_id.0) && thread.account == account
                })
            })
            .map(|(thread_id, failed_at)| (*thread_id, *failed_at))
            .collect();
        if failed.is_empty() {
            return;
        }
        let resets_at = self.used_up_until(agent_id, account);
        let is_used_up = self
            .accounts
            .get(agent_id)
            .status(account)
            .is_some_and(|read| used_up_window(&read.status.windows, SystemTime::now()).is_some());
        let mut read_again = false;
        for (thread_id, failed_at) in failed {
            // A read under way when the turn ended was the only one, and may have missed the
            // limit.
            let waits = self.waits_for_reset(thread_id, agent_id, account);
            if failed_at > started && waits {
                read_again = true;
                continue;
            }
            self.failed_turns.remove(&thread_id);
            if is_used_up {
                self.stopped_at_limit(thread_id);
            }
            if waits && let Some(resets_at) = resets_at {
                self.continue_at(thread_id, resets_at);
            }
        }
        if read_again {
            self.read_usage(agent_id, account);
        }
    }

    /// A limit is what failed the thread's turn, as the app's limit notice takes it.
    fn stopped_at_limit(&mut self, thread_id: ThreadId) {
        let Some(thread) = self.threads.get_mut(&thread_id) else {
            return;
        };
        if thread.failed_at_limit() {
            self.projects
                .set_thread_failure(thread_id, Some(TurnFailure::LimitReached));
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
    }

    /// [`Request::ContinueAtReset`].
    pub(super) fn continue_at_reset(&mut self, thread_id: ThreadId, on: bool) -> Result<()> {
        self.queue_thread(ConnectionId::Thread(thread_id))?;
        if !on {
            self.projects.set_continues_at(thread_id, None);
            return Ok(());
        }
        let thread = self.projects.thread(thread_id).context("no such thread")?;
        let account = thread.account;
        let agent_id = thread
            .agent_id
            .clone()
            .map(AgentId::new)
            .context("the thread has no agent")?;
        let resets_at = self
            .used_up_until(&agent_id, account)
            .context("the account isn't at a limit that resets")?;
        self.continue_at(thread_id, resets_at);
        Ok(())
    }

    /// The waits of threads that were waiting when the server stopped. Those past their time
    /// continue now.
    pub(super) fn resume_limit_waits(&self) {
        for thread in self.projects.threads() {
            if let Some(at) = thread.continues_at {
                self.wait_until(thread.id, at);
            }
        }
    }

    fn continues_at_reset(&self, agent_id: &AgentId, account: Option<AccountId>) -> bool {
        self.accounts
            .get(agent_id)
            .choices(account)
            .is_some_and(|choices| choices.at_limit == AtLimit::ContinueAtReset)
    }

    /// When the window that stops the account resets: the later of what its last read says
    /// and what its agent said as a turn ran into the limit.
    fn used_up_until(&self, agent_id: &AgentId, account: Option<AccountId>) -> Option<SystemTime> {
        let accounts = self.accounts.get(agent_id);
        let read = accounts
            .status(account)
            .and_then(|read| used_up_window(&read.status.windows, SystemTime::now())?.resets_at);
        read.max(self.quota_limit(agent_id, account))
    }

    fn continue_at(&mut self, thread_id: ThreadId, at: SystemTime) {
        self.projects.set_continues_at(thread_id, Some(at));
        self.wait_until(thread_id, at);
    }

    pub(super) fn wait_until(&self, thread_id: ThreadId, at: SystemTime) {
        let wait = async move {
            loop {
                let remaining = at.duration_since(SystemTime::now()).unwrap_or_default();
                if remaining.is_zero() {
                    break;
                }
                tokio::time::sleep(remaining.min(CLOCK_CHECK)).await;
            }
        };
        self.spawn_then(wait, move |server, ()| {
            server.continue_if_due(thread_id, at)
        });
    }

    /// Queues "Continue." in the thread, unless its wait was cancelled or moved meanwhile. The
    /// queue starts its agent if it was stopped, and sends the message once it's free. An
    /// archived thread doesn't continue.
    fn continue_if_due(&mut self, thread_id: ThreadId, at: SystemTime) {
        let Some(thread) = self.projects.thread(thread_id) else {
            return;
        };
        if thread.continues_at != Some(at) {
            return;
        }
        // It continues here if it couldn't go, and on the other machine otherwise.
        if thread.is_moving() {
            return self.spawn_then(
                tokio::time::sleep(super::thread_moves::RESET_RETRY),
                move |server, ()| server.continue_if_due(thread_id, at),
            );
        }
        let is_archived = thread.archived_at.is_some();
        self.projects.set_continues_at(thread_id, None);
        if is_archived {
            return;
        }
        self.queue_request(Request::QueueMessage {
            connection: ConnectionId::Thread(thread_id),
            prompt: PromptPart::text(CONTINUE_MESSAGE),
            message_id: None,
        })
        .context("continuing at the reset")
        .log_err();
    }
}
