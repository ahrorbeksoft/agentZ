//! Agent CLIs to start again where they ran, after a restart ended their processes (herdr's
//! `src/agent_resume.rs`): which agent ran in each terminal thread, in which
//! folder and session, saved in `terminal-agents.json`, and the command that resumes it.
//!
//! herdr learns sessions from its hook integrations, which agentZ doesn't have. Here a session
//! comes from the agent's own files where they name it ([`agent_files`]: Claude Code's and
//! Codex's), else from the command line the user ran it with (`claude --resume <id>`,
//! `codex resume <id>`, …).
//!
//! Ported from herdr (https://github.com/herdrdev/herdr), licensed under the Apache License,
//! Version 2.0 (see `LICENSE-APACHE`). Changed: no hook reports, so no paths and no commands an
//! agent reports itself.

pub(crate) mod agent_files;

use std::path::PathBuf;

use agentz_protocol::terminal::TerminalKey;
use projects::Saver;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use crate::detect::Agent;
use crate::workspace_shells::SavedTerminalKey;

/// herdr's limit on a session id.
const MAX_SESSION_ID_LEN: usize = 512;

/// An agent CLI that ran in a terminal, and the session to resume there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AgentSession {
    /// herdr's label for the agent ([`Agent::label`]), such as `claude`.
    pub agent: String,
    /// Where it ran, and starts again.
    pub folder: PathBuf,
    pub session_id: String,
}

impl AgentSession {
    /// The command line that resumes it, typed into the terminal's shell or run as its
    /// command.
    pub(crate) fn resume_command(&self) -> Option<String> {
        let agent = Agent::from_label(&self.agent)?;
        Some(resume_argv(agent, &self.session_id)?.join(" "))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct SavedSessions {
    terminals: Vec<SavedSession>,
}

#[derive(Serialize, Deserialize)]
struct SavedSession {
    terminal: SavedTerminalKey,
    session: AgentSession,
}

/// The agent session of each terminal that runs one, saved after every change.
#[derive(Default)]
pub(crate) struct AgentSessions {
    /// In the order they were learned, which is the order they're resumed in.
    sessions: Vec<(TerminalKey, AgentSession)>,
    /// Those that ran in Workspace mode's panes, until [`Self::forget_panes`].
    panes: Vec<(u64, AgentSession)>,
    saver: Option<Saver<SavedSessions>>,
}

impl AgentSessions {
    /// Loads the sessions saved at `path`, and saves every change there.
    pub(crate) fn load(path: PathBuf) -> Self {
        let saved = projects::read_state::<SavedSessions>(&path)
            .log_err()
            .flatten()
            .unwrap_or_default();
        let mut this = Self {
            saver: Some(Saver::new(path, "agent-sessions-saver")),
            ..Self::default()
        };
        for SavedSession { terminal, session } in saved.terminals {
            match terminal {
                SavedTerminalKey::Terminal(key) => this.sessions.push((key, session)),
                SavedTerminalKey::Pane { pane } => this.panes.push((pane, session)),
            }
        }
        this
    }

    /// The pane's shell is a terminal thread's now, `key`. The pane keeps its session too, for
    /// the next server if this one ends before the thread is saved.
    pub(crate) fn move_pane(&mut self, pane: u64, key: TerminalKey) {
        if self.get(&key).is_some() {
            return;
        }
        let session = self.panes.iter().find(|(other, _)| *other == pane);
        if let Some(session) = session.map(|(_, session)| session.clone()) {
            self.set(key, session);
        }
    }

    /// Workspace mode's shells are all saved as threads.
    pub(crate) fn forget_panes(&mut self) {
        if !self.panes.is_empty() {
            self.panes.clear();
            self.save();
        }
    }

    pub(crate) fn get(&self, key: &TerminalKey) -> Option<&AgentSession> {
        self.sessions
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, session)| session)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &(TerminalKey, AgentSession)> {
        self.sessions.iter()
    }

    pub(crate) fn set(&mut self, key: TerminalKey, session: AgentSession) {
        match self
            .sessions
            .iter_mut()
            .find(|(candidate, _)| *candidate == key)
        {
            Some((_, existing)) if *existing == session => return,
            Some((_, existing)) => *existing = session,
            None => self.sessions.push((key, session)),
        }
        self.save();
    }

    pub(crate) fn forget(&mut self, key: &TerminalKey) {
        let count = self.sessions.len();
        self.sessions.retain(|(candidate, _)| candidate != key);
        if self.sessions.len() != count {
            self.save();
        }
    }

    /// Writes the sessions now, and returns once they're written: whether they reached the
    /// disk.
    pub(crate) fn flush_saves(&self) -> bool {
        self.saver.as_ref().is_none_or(Saver::flush)
    }

    /// Stops writing the sessions: another process owns them now.
    #[cfg(unix)]
    pub(crate) fn stop_saving(&mut self) {
        if let Some(saver) = self.saver.take() {
            saver.discard();
        }
    }

    fn save(&self) {
        if let Some(saver) = &self.saver {
            saver.save(SavedSessions {
                terminals: self
                    .sessions
                    .iter()
                    .map(|(key, session)| (SavedTerminalKey::Terminal(key.clone()), session))
                    .chain(
                        self.panes.iter().map(|(pane, session)| {
                            (SavedTerminalKey::Pane { pane: *pane }, session)
                        }),
                    )
                    .map(|(terminal, session)| SavedSession {
                        terminal,
                        session: session.clone(),
                    })
                    .collect(),
            });
        }
    }
}

/// herdr's resume commands (`agent_resume::plan`), for the agents agentZ detects. Each starts
/// with a bare command name, as herdr's do, since it's typed into the user's shell.
pub(crate) fn resume_argv(agent: Agent, session_id: &str) -> Option<Vec<String>> {
    if !valid_session_id(session_id) {
        return None;
    }
    let id = session_id.to_string();
    let argv = match agent {
        Agent::Claude => vec!["claude".into(), "--resume".into(), id],
        Agent::Codex => vec!["codex".into(), "resume".into(), id],
        Agent::GithubCopilot => vec!["copilot".into(), format!("--resume={id}")],
        Agent::Devin => vec!["devin".into(), "--resume".into(), id],
        Agent::Droid => vec!["droid".into(), "--resume".into(), id],
        Agent::Kimi => vec!["kimi".into(), "--session".into(), id],
        Agent::Pi => vec!["pi".into(), "--session".into(), id],
        Agent::Hermes => vec!["hermes".into(), "--resume".into(), id],
        Agent::OpenCode => vec!["opencode".into(), "--session".into(), id],
        Agent::Qodercli => vec!["qodercli".into(), "--resume".into(), id],
        Agent::Qwen => vec!["qwen".into(), "--resume".into(), id],
        Agent::Kilo => vec!["kilo".into(), "--session".into(), id],
        Agent::Cursor => vec!["cursor-agent".into(), "--resume".into(), id],
        Agent::Antigravity => vec!["agy".into(), "--conversation".into(), id],
        Agent::Grok => vec!["grok".into(), "--resume".into(), id],
        Agent::Letta => vec!["letta".into(), "--conversation".into(), id],
        Agent::Gemini | Agent::Cline | Agent::Kiro | Agent::Amp | Agent::Maki | Agent::Muse => {
            return None;
        }
    };
    Some(argv)
}

/// The session an agent's command line names, as `claude --resume <id>` or
/// `codex resume <id>` do: the flag its resume command passes (or a short or other form of
/// it), with the id after it or after `=`. `argv` is the process's, which may start with the
/// runtime running the agent's script (`node …/codex resume <id>`).
pub(crate) fn session_id_from_argv(agent: Agent, argv: &[String]) -> Option<String> {
    let start = argv
        .iter()
        .position(|word| Agent::from_label(word) == Some(agent))
        .unwrap_or(0);
    let args = argv.get(start + 1..)?;
    let id = if agent == Agent::Codex {
        let mut positional = args.iter().filter(|word| !word.starts_with('-'));
        (positional.next()? == "resume")
            .then(|| positional.next())
            .flatten()?
            .clone()
    } else {
        let flags: &[&str] = match agent {
            Agent::Claude => &["--resume", "-r", "--session-id"],
            Agent::OpenCode => &["--session", "-s"],
            Agent::Kimi | Agent::Pi | Agent::Kilo => &["--session"],
            Agent::Antigravity | Agent::Letta => &["--conversation"],
            _ => &["--resume"],
        };
        args.iter().enumerate().find_map(|(index, word)| {
            flags.iter().find_map(|flag| {
                if word == flag {
                    args.get(index + 1).cloned()
                } else {
                    word.strip_prefix(flag)?
                        .strip_prefix('=')
                        .map(str::to_string)
                }
            })
        })?
    };
    valid_session_id(&id).then_some(id)
}

/// An id that's safe to type into a shell as it is: no spaces, quotes or anything a shell
/// reads, which every agent's ids (UUIDs, `ses_…`) are without. A word that isn't one (a
/// prompt after `--resume`, which opens a picker) names no session.
fn valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_SESSION_ID_LEN
        && !id.starts_with('-')
        && id
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || matches!(char, '-' | '_' | '.' | ':'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn command_lines_name_sessions() {
        let id = |agent, words: &[&str]| session_id_from_argv(agent, &argv(words));
        assert_eq!(
            id(Agent::Claude, &["claude", "--resume", "abc-1"]).as_deref(),
            Some("abc-1")
        );
        assert_eq!(
            id(
                Agent::Claude,
                &["/bin/sh", "/tmp/bin/claude", "--session-id=abc"]
            )
            .as_deref(),
            Some("abc")
        );
        // A picker, then a prompt.
        assert_eq!(id(Agent::Claude, &["claude", "-r", "fix the bug"]), None);
        assert_eq!(id(Agent::Claude, &["claude", "--continue"]), None);
        assert_eq!(
            id(
                Agent::Codex,
                &["node", "/opt/bin/codex", "--yolo", "resume", "0199"]
            )
            .as_deref(),
            Some("0199")
        );
        assert_eq!(id(Agent::Codex, &["codex", "resume", "--last"]), None);
        assert_eq!(id(Agent::Codex, &["codex", "exec", "resume"]), None);
        assert_eq!(
            id(Agent::OpenCode, &["opencode", "-s", "ses_1"]).as_deref(),
            Some("ses_1")
        );
        assert_eq!(
            id(Agent::Antigravity, &["agy", "--conversation", "c1"]).as_deref(),
            Some("c1")
        );
    }

    #[test]
    fn sessions_resume_with_their_agents_commands() {
        let session = |agent: &str, id: &str| AgentSession {
            agent: agent.into(),
            folder: PathBuf::from("/tmp"),
            session_id: id.into(),
        };
        assert_eq!(
            session("claude", "abc").resume_command().as_deref(),
            Some("claude --resume abc")
        );
        assert_eq!(
            session("codex", "abc").resume_command().as_deref(),
            Some("codex resume abc")
        );
        assert_eq!(
            session("copilot", "abc").resume_command().as_deref(),
            Some("copilot --resume=abc")
        );
        assert_eq!(session("gemini", "abc").resume_command(), None);
        assert_eq!(session("claude", "a b; rm").resume_command(), None);
    }
}
