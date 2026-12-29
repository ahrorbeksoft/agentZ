//! The thread's tests, by topic, with what they share: [`TestThread`], which pumps a thread's
//! inbox, and the mock agents they start (`test_support/mock_agent.py`).

mod answers;
mod blocked_actions;
mod choices;
mod entries;
mod failures;
#[cfg(unix)]
mod hand_off;
mod instructions;
#[cfg(target_os = "linux")]
mod left_running;
mod logins;
mod modes;
mod permissions;
mod prompt_suggestions;
mod sessions;
mod steering;
mod subagents;
mod turn_endings;
mod v2;

use futures::{FutureExt as _, StreamExt as _};

use super::*;
use crate::client_handlers::without_terminal_escapes;
use crate::connection::client_capabilities;
use crate::message_parts::{mention_link, message_markdown};
use crate::modes::{
    ANTIGRAVITY_AGENT_NAMES, antigravity_steers_with_prompt, antigravity_version, chosen_mode,
    is_antigravity, is_mode_option,
};
use crate::sessions::servers_the_agent_takes;
use crate::subagents::subagent_card_id;
use crate::tool_calls::{number_diffs, set_locations};

/// A thread under test, with its inbox pumped by [`Self::wait_until`].
struct TestThread {
    thread: AgentThread,
    inbox: ThreadInbox,
    events: Vec<AgentThreadEvent>,
}

impl TestThread {
    fn new((thread, inbox): (AgentThread, ThreadInbox)) -> Self {
        Self {
            thread,
            inbox,
            events: Vec::new(),
        }
    }

    fn update(&mut self, change: impl FnOnce(&mut AgentThread)) {
        change(&mut self.thread);
        self.events.extend(self.thread.take_events());
    }

    async fn wait_until(&mut self, done: impl Fn(&AgentThread) -> bool) {
        self.wait_up_to(Duration::from_secs(5), done).await
    }

    /// Lets the thread hear what the agent says for a while.
    async fn handle_messages_for(&mut self, duration: Duration) {
        tokio::time::timeout(duration, async {
            loop {
                let message = self.inbox.next().await.expect("the inbox closed");
                self.thread.handle(message);
                self.events.extend(self.thread.take_events());
            }
        })
        .await
        .ok();
    }

    async fn wait_up_to(&mut self, timeout: Duration, done: impl Fn(&AgentThread) -> bool) {
        let waited = tokio::time::timeout(timeout, async {
            while !done(&self.thread) {
                let message = self.inbox.next().await.expect("the inbox closed");
                self.thread.handle(message);
                self.events.extend(self.thread.take_events());
            }
        })
        .await;
        if waited.is_err() {
            panic!("timed out; status {:?}", self.thread.status());
        }
    }
}

fn mock_agent(args: &[String]) -> Option<AgentCommand> {
    let Some(python) = which_python() else {
        eprintln!("skipping: python3 not found");
        return None;
    };
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test_support/mock_agent.py");
    let mut command_args = vec![script.to_string_lossy().into_owned()];
    command_args.extend(args.iter().cloned());
    Some(AgentCommand {
        path: python,
        args: command_args,
        env: Default::default(),
        env_remove: Vec::new(),
    })
}

/// Ends the thread's agent as a crash does.
#[cfg(unix)]
fn kill_agent(thread: &TestThread) {
    let pid = thread.thread.agent_pid().expect("the agent runs");
    // SAFETY: only sends a signal to the mock agent.
    assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0);
}

fn ready(command: AgentCommand) -> CommandFuture {
    futures::future::ready(Ok(command)).boxed()
}

fn start(command: AgentCommand, previous_session: Option<acp::SessionId>) -> TestThread {
    start_asking(command, previous_session, true)
}

fn start_asking(
    command: AgentCommand,
    previous_session: Option<acp::SessionId>,
    acp_v2: bool,
) -> TestThread {
    TestThread::new(AgentThread::start(
        tokio::runtime::Handle::current(),
        "Mock".into(),
        ready(command),
        std::env::temp_dir(),
        previous_session,
        None,
        None,
        acp_v2,
        false,
    ))
}

fn user_messages(thread: &AgentThread) -> Vec<String> {
    thread
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::UserMessage(text) => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

fn last_agent_message(thread: &AgentThread) -> Option<String> {
    thread.entries().iter().rev().find_map(|entry| match entry {
        Entry::AgentMessage(text) => Some(text.to_string()),
        _ => None,
    })
}

fn agent_messages(thread: &AgentThread) -> Vec<String> {
    thread
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.to_string()),
            _ => None,
        })
        .collect()
}

fn v2_mock_agent(args: &[String]) -> Option<AgentCommand> {
    let mut command = mock_agent(args)?;
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    Some(command)
}

fn which_python() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("python3"))
        .find(|candidate| candidate.is_file())
}

fn antigravity_mock_agent(version: &str) -> Option<AgentCommand> {
    let mut command = mock_agent(&[])?;
    command
        .env
        .insert("MOCK_ANTIGRAVITY".into(), version.into());
    Some(command)
}

fn agent_text(thread: &AgentThread) -> String {
    thread
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}
