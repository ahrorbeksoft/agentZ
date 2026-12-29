//! Handing the terminals and agents to a newly installed server, so updating the server keeps
//! them running (herdr's live handoff, extended to ACP agents). The old server starts the new
//! binary with one end of a socket pair as its stdin, sends it a manifest, then the listening
//! socket, the pages server's, each terminal's PTY and each agent's pipes as file descriptors.
//! The new server takes them over and says it's ready; the old one says to commit, and exits
//! without ending the terminals' or agents' processes. Until the commit either side can give
//! up, and the old server carries on as before.

use std::io::{IoSlice, IoSliceMut, Read as _, Write as _};
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd, FromRawFd as _, OwnedFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_thread::AgentSnapshot;
use agentz_protocol::agents::AgentCommand;
use anyhow::{Context as _, Result, anyhow, bail};
use nix::sys::socket::{ControlMessage, ControlMessageOwned, MsgFlags, recvmsg, sendmsg};
use projects::ThreadId;
use serde::{Deserialize, Serialize};

use crate::terminals::TerminalHandoff;
use crate::workspace_shells::SavedTerminalKey;

const READY: u8 = b'R';
/// Ready, having taken over the agents too. A server from before agents were handed off answers
/// [`READY`] and ignores them, so they end with the old server, as they did then.
const READY_WITH_AGENTS: u8 = b'A';
const COMMIT: u8 = b'C';
/// The new server loads the state before it's ready, which may take a while on a busy machine.
const READY_TIMEOUT: Duration = Duration::from_secs(60);
const COMMIT_TIMEOUT: Duration = Duration::from_secs(10);
/// Screens with their scrollback are the bulk of it.
const MAX_MANIFEST_SIZE: u64 = 1 << 30;

#[derive(Serialize, Deserialize)]
pub(crate) struct Manifest {
    /// Whether the pages server's listening socket follows the server's.
    #[serde(default)]
    pub pages: bool,
    /// How many of the Agent HTTPS exit's sockets follow the pages server's.
    #[serde(default)]
    pub exit_listeners: usize,
    /// Whether the route to exits' socket follows them.
    #[serde(default)]
    pub route: bool,
    /// In the order their PTYs follow the listening sockets.
    pub terminals: Vec<HandedOffTerminal>,
    #[serde(default)]
    pub palette: Option<Vec<[u8; 3]>>,
    /// In the order their pipes follow the PTYs.
    #[serde(default)]
    pub agents: Vec<HandedOffThread>,
    /// Messages for threads to send their agents when their turns end.
    #[serde(default)]
    pub follow_ups: Vec<(ThreadId, Vec<crate::server::FollowUp>)>,
}

impl Manifest {
    /// Workspace mode's shells, from a server that still had it: each pane, and the folder its
    /// shell was last seen in.
    pub(crate) fn workspace_panes(&self) -> Vec<(u64, Option<PathBuf>)> {
        self.terminals
            .iter()
            .filter_map(|terminal| match &terminal.key {
                SavedTerminalKey::Pane { pane } => Some((*pane, terminal.folder.clone())),
                SavedTerminalKey::Terminal(_) => None,
            })
            .collect()
    }
}

/// A thread whose agent the new server goes on talking to.
#[derive(Serialize, Deserialize)]
pub(crate) struct HandedOffThread {
    pub thread_id: ThreadId,
    pub agent: AgentSnapshot,
    /// The credential its agent's MCP bridge calls the server's tools with.
    #[serde(default)]
    pub token: Option<String>,
    /// The credential its agent's remote MCP servers relay under (`mcp_proxy`).
    #[serde(default)]
    pub mcp_token: Option<String>,
}

/// An agent's stdin, stdout and stderr.
pub(crate) struct AgentPipes {
    pub stdin: OwnedFd,
    pub stdout: OwnedFd,
    pub stderr: OwnedFd,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct HandedOffTerminal {
    pub key: SavedTerminalKey,
    pub terminal: TerminalHandoff,
    #[serde(default)]
    pub output_byte_limit: Option<usize>,
    #[serde(default)]
    pub released: bool,
    #[serde(default)]
    pub folder: Option<PathBuf>,
}

/// The terminals and agents a new server takes over, each with its PTY or pipes.
pub struct HandedOver {
    pub(crate) manifest: Manifest,
    /// The pages server's socket, so its port and the links to it stay the same.
    pub(crate) pages_listener: Option<OwnedFd>,
    /// The Agent HTTPS exit's sockets, so its port never closes.
    pub(crate) exit_listeners: Vec<OwnedFd>,
    /// The route to exits' socket, which the agents handed over were given.
    pub(crate) route_listener: Option<OwnedFd>,
    pub(crate) ptys: Vec<OwnedFd>,
    pub(crate) agent_pipes: Vec<AgentPipes>,
}

/// The new server's side of the handoff, to say when it's ready.
pub struct Takeover {
    connection: UnixStream,
    /// What to answer: [`READY_WITH_AGENTS`] only to a server that sent agents, since one from
    /// before agents were handed off accepts nothing but [`READY`].
    ready: u8,
}

/// The old server's side, once the new one is ready.
pub(crate) struct Handover {
    connection: UnixStream,
}

/// Reads what the old server sends on `connection`: the listening socket and the terminals.
pub fn receive(connection: UnixStream) -> Result<(UnixListener, HandedOver, Takeover)> {
    let mut length = [0u8; 8];
    (&connection)
        .read_exact(&mut length)
        .context("reading the handoff's manifest")?;
    let length = u64::from_be_bytes(length);
    if length > MAX_MANIFEST_SIZE {
        bail!("the handoff's manifest is too large ({length} bytes)");
    }
    let mut manifest = vec![0; length as usize];
    (&connection)
        .read_exact(&mut manifest)
        .context("reading the handoff's manifest")?;
    let manifest = read_manifest(&manifest).context("parsing the handoff's manifest")?;
    let listener = UnixListener::from(receive_fd(&connection).context("receiving the socket")?);
    let pages_listener = manifest
        .pages
        .then(|| receive_fd(&connection).context("receiving the pages socket"))
        .transpose()?;
    let exit_listeners = (0..manifest.exit_listeners)
        .map(|_| receive_fd(&connection).context("receiving the exit's socket"))
        .collect::<Result<Vec<_>>>()?;
    let route_listener = manifest
        .route
        .then(|| receive_fd(&connection).context("receiving the route's socket"))
        .transpose()?;
    let ptys = manifest
        .terminals
        .iter()
        .map(|_| receive_fd(&connection).context("receiving a terminal"))
        .collect::<Result<Vec<_>>>()?;
    let ready = ready_answer(&manifest);
    let agent_pipes = manifest
        .agents
        .iter()
        .map(|_| {
            Ok(AgentPipes {
                stdin: receive_fd(&connection).context("receiving an agent")?,
                stdout: receive_fd(&connection).context("receiving an agent")?,
                stderr: receive_fd(&connection).context("receiving an agent")?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((
        listener,
        HandedOver {
            manifest,
            pages_listener,
            exit_listeners,
            route_listener,
            ptys,
            agent_pipes,
        },
        Takeover { connection, ready },
    ))
}

impl Takeover {
    /// Tells the old server the terminals and agents are taken over, and waits for it to let
    /// them go.
    pub fn ready(self) -> Result<()> {
        // Before answering: the old server commits and closes its end at once, and macOS
        // refuses to set an option on a socket whose peer has gone (EINVAL), which lost both
        // servers.
        self.connection
            .set_read_timeout(Some(COMMIT_TIMEOUT))
            .context("waiting for the old server")?;
        (&self.connection)
            .write_all(&[self.ready])
            .context("telling the old server")?;
        let mut answer = [0u8; 1];
        (&self.connection)
            .read_exact(&mut answer)
            .context("the old server didn't let the terminals go")?;
        if answer[0] != COMMIT {
            bail!("the old server answered {:?}", answer[0]);
        }
        Ok(())
    }
}

impl Handover {
    /// Tells the new server it runs the terminals now.
    pub(crate) fn commit(self) -> Result<()> {
        (&self.connection)
            .write_all(&[COMMIT])
            .context("telling the new server to take over")
    }
}

fn read_manifest(json: &[u8]) -> Result<Manifest> {
    let mut manifest: Manifest = serde_json::from_slice(json)?;
    if manifest
        .agents
        .iter()
        .all(|handed| handed.agent.has_command())
    {
        return Ok(manifest);
    }
    // 0.8.3 had each agent's command in what clients see of its thread, without its credential
    // for agentZ's tools. An agent without its command couldn't be started again.
    let as_sent: serde_json::Value = serde_json::from_slice(json)?;
    for (index, handed) in manifest.agents.iter_mut().enumerate() {
        let command = as_sent.pointer(&format!("/agents/{index}/agent/view/state/command"));
        let Some(mut command) = command
            .map(Option::<AgentCommand>::deserialize)
            .transpose()?
            .flatten()
        else {
            continue;
        };
        if let Some(token) = &handed.token {
            command.env.insert(
                agentz_protocol::TOOL_TOKEN_VARIABLE.to_string(),
                token.clone(),
            );
        }
        handed.agent.set_command(command);
    }
    Ok(manifest)
}

fn ready_answer(manifest: &Manifest) -> u8 {
    if manifest.agents.is_empty() {
        READY
    } else {
        READY_WITH_AGENTS
    }
}

/// Starts `executable` to take over, and sends it the listening sockets, the terminals and the
/// agents. `manifest.pages` says whether `pages_listener` is sent, and `manifest.exit_listeners`
/// and `manifest.route` how many of `sockets` are. Returns once it's ready,
/// with whether it took the agents. A new server that isn't ready is stopped.
#[allow(
    clippy::disallowed_methods,
    reason = "runs on a blocking thread, and the new server's stdin must be the socket"
)]
pub(crate) fn send(
    executable: &Path,
    listener: OwnedFd,
    pages_listener: Option<OwnedFd>,
    sockets: Vec<OwnedFd>,
    manifest: &Manifest,
    ptys: Vec<OwnedFd>,
    agent_pipes: Vec<AgentPipes>,
) -> Result<(Handover, bool)> {
    let manifest = serde_json::to_vec(manifest).context("encoding the handoff's manifest")?;
    let (connection, theirs) = UnixStream::pair().context("connecting to the new server")?;
    let mut child = std::process::Command::new(executable)
        .args(["run", "--handoff"])
        .stdin(OwnedFd::from(theirs))
        // Its own process group, as `agentz-server start` gives the server.
        .process_group(0)
        .spawn()
        .with_context(|| format!("starting {}", executable.display()))?;
    let result = (|| {
        (&connection)
            .write_all(&(manifest.len() as u64).to_be_bytes())
            .and_then(|()| (&connection).write_all(&manifest))
            .context("sending the handoff's manifest")?;
        send_fd(&connection, listener.as_fd()).context("sending the socket")?;
        if let Some(pages_listener) = &pages_listener {
            send_fd(&connection, pages_listener.as_fd()).context("sending the pages socket")?;
        }
        for socket in &sockets {
            send_fd(&connection, socket.as_fd()).context("sending the exit's socket")?;
        }
        for pty in &ptys {
            send_fd(&connection, pty.as_fd()).context("sending a terminal")?;
        }
        for pipes in &agent_pipes {
            for pipe in [&pipes.stdin, &pipes.stdout, &pipes.stderr] {
                send_fd(&connection, pipe.as_fd()).context("sending an agent")?;
            }
        }
        connection
            .set_read_timeout(Some(READY_TIMEOUT))
            .context("waiting for the new server")?;
        let mut answer = [0u8; 1];
        (&connection)
            .read_exact(&mut answer)
            .context("the new server didn't take over; see its log")?;
        match answer[0] {
            READY => Ok(false),
            READY_WITH_AGENTS => Ok(true),
            answer => bail!("the new server answered {answer:?}"),
        }
    })();
    match result {
        Ok(took_agents) => Ok((Handover { connection }, took_agents)),
        Err(error) => {
            if child.try_wait().ok().flatten().is_none() {
                child.kill().ok();
            }
            child.wait().ok();
            Err(error)
        }
    }
}

fn send_fd(connection: &UnixStream, fd: BorrowedFd<'_>) -> Result<()> {
    let fds = [fd.as_raw_fd()];
    let byte = [0u8];
    sendmsg::<()>(
        connection.as_raw_fd(),
        &[IoSlice::new(&byte)],
        &[ControlMessage::ScmRights(&fds)],
        MsgFlags::empty(),
        None,
    )?;
    Ok(())
}

fn receive_fd(connection: &UnixStream) -> Result<OwnedFd> {
    let mut byte = [0u8];
    let mut buffers = [IoSliceMut::new(&mut byte)];
    let mut space = nix::cmsg_space!(RawFd);
    let message = recvmsg::<()>(
        connection.as_raw_fd(),
        &mut buffers,
        Some(&mut space),
        MsgFlags::empty(),
    )?;
    let mut received = None;
    for message in message.cmsgs()? {
        if let ControlMessageOwned::ScmRights(fds) = message {
            for fd in fds {
                // SAFETY: the kernel just gave this process the descriptor, and nothing else
                // holds it.
                let fd = unsafe { OwnedFd::from_raw_fd(fd) };
                if received.is_none() {
                    received = Some(fd);
                }
            }
        }
    }
    let fd = received.ok_or_else(|| anyhow!("the old server sent no file descriptor"))?;
    // Not for the terminals and agents this server starts. macOS has no `MSG_CMSG_CLOEXEC`.
    // SAFETY: only sets the descriptor's flag.
    if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
        return Err(std::io::Error::last_os_error()).context("receiving a file descriptor");
    }
    Ok(fd)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server from before agents were handed off sends none, and takes no other answer.
    #[test]
    fn answers_older_servers_as_they_expect() {
        let older: Manifest =
            serde_json::from_str(r#"{"terminals": [], "palette": null}"#).expect("parses");
        assert_eq!(ready_answer(&older), READY);
    }

    /// An agent 0.8.3 hands over can be started again: its command was in what clients saw,
    /// less the credential for agentZ's tools, which came beside it.
    #[test]
    fn an_agent_from_0_8_3_brings_its_command() {
        let command = serde_json::json!({
            "path": "/opt/agent", "args": ["acp"], "env": {"AGENT_API_KEY": "sk-secret"},
        });
        let manifest = serde_json::json!({
            "terminals": [],
            "agents": [{
                "thread_id": 4,
                "token": "the-token",
                "agent": {
                    "view": {"state": {"command": command}, "entries": []},
                    "session_id": "session",
                    "previous_session": null,
                    "pending_title": null,
                    "mcp_servers": [],
                    "defaults": agentz_protocol::thread::SessionDefaults::default(),
                    "stderr_lines": [],
                    "pid": 1,
                    "prompt_id": null,
                    "unanswered": [],
                    "stdout_rest": [],
                    "stderr_rest": [],
                },
            }],
        });
        let manifest = read_manifest(manifest.to_string().as_bytes()).expect("parses");
        let handed = serde_json::to_value(&manifest.agents[0].agent).expect("serializes");
        assert_eq!(
            handed["command"]["env"],
            serde_json::json!({"AGENT_API_KEY": "sk-secret", "AGENTZ_TOOL_TOKEN": "the-token"})
        );
        assert!(handed["view"]["state"].get("command").is_none());
    }
}
