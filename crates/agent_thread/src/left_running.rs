//! What an agent leaves running when it ends. Ending one kills its process group, but agents
//! start commands in groups and sessions of their own (Claude Code runs each so, and `nohup`
//! and `setsid` do), which lived on after the thread was gone.
//!
//! Each launch of an agent is marked with a variable of its own in the agent's environment
//! ([`LAUNCH_VARIABLE`]). What the agent starts inherits it, and keeps it once the system
//! adopts it. A moment after the agent ended ([`DELAY`]), a pass over the machine's processes
//! ends those that carry its mark, with SIGTERM and, after [`GRACE`], SIGKILL, as t3code does on
//! macOS (`agentScope.ts`). On Linux t3code runs agents in systemd scopes, which this server
//! can't count on (there's no user manager over plain SSH or in a container), so the same is
//! done there. Windows ends an agent with its job object, which holds all it started.
//!
//! An app the agent opened is the user's: it stays, with everything under it. So does what an
//! agent started that goes on in an updated server ([`AgentThread::release`]), whose snapshot
//! brings its mark.
//!
//! [`LAUNCH_VARIABLE`]: agentz_protocol::agents::LAUNCH_VARIABLE

#[cfg(any(target_os = "macos", test))]
mod launch_arguments;
#[cfg(target_os = "linux")]
#[path = "left_running/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "left_running/macos.rs"]
mod platform;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crate::{AgentProcess, AgentThread};

/// How long what an ended agent started has to end by itself (t3code's `MAC_REAP_DELAY`). One
/// pass then serves every agent that ended meanwhile.
const DELAY: Duration = Duration::from_secs(2);

/// How long a process asked to end has before it's killed (t3code's `MAC_TERMINATE_GRACE`).
const GRACE: Duration = Duration::from_secs(2);

/// How often a pass looks whether the processes it asked to end are gone.
const GRACE_POLL: Duration = Duration::from_millis(50);

/// A process, as a pass over them reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Process {
    parent: u32,
    /// The process group.
    group: u32,
    /// When it started, by the system's own clock ([`platform::now`]): with its id, it names
    /// the process.
    started: u64,
    launch: Launch,
    /// An app the user sees, or what one runs on away from it, as opposed to a job.
    is_app: bool,
}

/// What a process's environment says of the agent that started it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Launch {
    /// It carries the mark of an agent's launch.
    Marked(String),
    Unmarked,
    /// macOS hides the environment of its own programs, such as the `/bin/sleep` a job waits on.
    #[cfg_attr(
        not(any(target_os = "macos", test)),
        allow(
            dead_code,
            reason = "Linux hides no environment of the user's own processes"
        )
    )]
    Hidden,
    /// Not even its parent can be read: another user's on macOS, as the `login` a terminal's
    /// shell runs under is.
    #[cfg_attr(
        not(any(target_os = "macos", test)),
        allow(dead_code, reason = "Linux shows every process's parent")
    )]
    Unreadable,
}

/// The agents that ended, by their marks.
struct Ended {
    /// Since the last pass.
    waiting: BTreeSet<String>,
    /// What they left is being ended now.
    passing: BTreeSet<String>,
    pass_is_due: bool,
}

static ENDED: Mutex<Ended> = Mutex::new(Ended {
    waiting: BTreeSet::new(),
    passing: BTreeSet::new(),
    pass_is_due: false,
});

fn ended() -> MutexGuard<'static, Ended> {
    ENDED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A mark for one launch of an agent, never used before by any server on the machine.
pub(crate) fn new_mark() -> String {
    static LAUNCHES: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{}-{}-{}",
        std::process::id(),
        now.as_nanos(),
        LAUNCHES.fetch_add(1, Ordering::Relaxed)
    )
}

/// The agent launched with `mark` ended for good: what it left running ends soon. Returns at
/// once, on a thread of its own, since an agent also ends as its tasks are dropped with the
/// runtime.
pub(crate) fn agent_ended(mark: &str) {
    let mut agents = ended();
    agents.waiting.insert(mark.to_string());
    if std::mem::replace(&mut agents.pass_is_due, true) {
        return;
    }
    drop(agents);
    let pass = std::thread::Builder::new()
        .name("agent-left-running".into())
        .spawn(|| {
            std::thread::sleep(DELAY);
            let mut agents = ended();
            agents.pass_is_due = false;
            let marks = std::mem::take(&mut agents.waiting);
            agents.passing.extend(marks.iter().cloned());
            drop(agents);
            end(&marks);
            ended().passing.retain(|mark| !marks.contains(mark));
        });
    if let Err(error) = pass {
        log::error!("couldn't look for what an agent left running: {error}");
        ended().pass_is_due = false;
    }
}

/// Ends what the agents that ended left running, now: the server is about to exit, and no pass
/// comes after it. Takes up to [`GRACE`] when something doesn't end by itself.
pub fn end_left_running() {
    let mut agents = ended();
    let mut marks = std::mem::take(&mut agents.waiting);
    marks.append(&mut agents.passing);
    drop(agents);
    end(&marks);
}

fn end(marks: &BTreeSet<String>) {
    if marks.is_empty() {
        return;
    }
    let processes = platform::processes();
    let left: Vec<(u32, &Process)> = left_by(&processes, marks)
        .into_iter()
        .filter(|pid| *pid != std::process::id())
        .filter_map(|pid| Some((pid, processes.get(&pid)?)))
        .collect();
    if left.is_empty() {
        return;
    }
    let pids: Vec<u32> = left.iter().map(|(pid, _)| *pid).collect();
    log::info!("ending what an agent left running: {pids:?}");
    for (pid, process) in &left {
        signal(*pid, process, libc::SIGTERM);
    }
    let deadline = Instant::now() + GRACE;
    while Instant::now() < deadline && left.iter().any(|(pid, process)| still_runs(*pid, process)) {
        std::thread::sleep(GRACE_POLL);
    }
    for (pid, process) in &left {
        signal(*pid, process, libc::SIGKILL);
    }
}

/// Signals the process that was read as `process`, unless `pid` is another's by now.
fn signal(pid: u32, process: &Process, signal: libc::c_int) {
    let Ok(target) = libc::pid_t::try_from(pid) else {
        return;
    };
    if !still_runs(pid, process) {
        return;
    }
    // SAFETY: only sends a signal to that process.
    if unsafe { libc::kill(target, signal) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            log::warn!("couldn't end what an agent left running (pid {pid}): {error}");
        }
    }
}

/// Whether `pid` is still the process that was read as `process`, and still the agent's to end.
/// Its parent may be another meanwhile: the system adopts what the pass ended the parent of.
fn still_runs(pid: u32, process: &Process) -> bool {
    platform::read(pid).is_some_and(|now| {
        now.started == process.started
            && now.launch == process.launch
            && now.is_app == process.is_app
    })
}

/// The processes to end of those the agents launched with `marks` started: the ones that carry
/// a mark, and the children of those whose environment the system hides. One that runs without
/// the mark was started to outlive the agent (its environment cleaned) and is left alone, as
/// are the apps an agent opened, with everything under them.
fn left_by(processes: &HashMap<u32, Process>, marks: &BTreeSet<String>) -> Vec<u32> {
    let mut left: Vec<u32> = processes
        .iter()
        .filter(|(pid, process)| {
            matches!(&process.launch, Launch::Marked(mark) if marks.contains(mark))
                && !is_in_an_app(ancestry(processes, **pid))
        })
        .map(|(pid, _)| *pid)
        .collect();
    let mut looked_at = 0;
    while let Some(parent) = left.get(looked_at).copied() {
        looked_at += 1;
        let children = processes.iter().filter(|(_, process)| {
            process.parent == parent && process.launch == Launch::Hidden && !process.is_app
        });
        left.extend(children.map(|(pid, _)| *pid));
    }
    left
}

/// Whether the process of this ancestry is an app an agent opened, or runs under one: a
/// terminal in an editor the agent opened is the user's. An app that doesn't carry a mark
/// isn't the agent's (a desktop's own programs may adopt processes), and under a process
/// nothing can be read of, nothing says whose it is.
fn is_in_an_app<'a>(mut ancestry: impl Iterator<Item = (u32, &'a Process)>) -> bool {
    ancestry.any(|(_, process)| match process.launch {
        Launch::Marked(_) | Launch::Hidden => process.is_app,
        Launch::Unmarked => false,
        Launch::Unreadable => true,
    })
}

/// The process, its parent, and so on, up to the one the system runs.
fn ancestry(
    processes: &HashMap<u32, Process>,
    pid: u32,
) -> impl Iterator<Item = (u32, &Process)> + '_ {
    let mut seen = HashSet::new();
    let mut next = Some(pid);
    std::iter::from_fn(move || {
        // A parent's id may be another process's by now, so the walk can come round.
        let pid = next.filter(|pid| *pid > 1 && seen.insert(*pid))?;
        let process = processes.get(&pid)?;
        next = Some(process.parent);
        Some((pid, process))
    })
}

/// What the agent `agent`, launched with `mark`, started since `since` and still runs.
fn started_since<'a>(
    processes: &'a HashMap<u32, Process>,
    agent: u32,
    mark: &'a str,
    since: u64,
) -> impl Iterator<Item = &'a Process> {
    processes.iter().filter_map(move |(pid, process)| {
        let is_the_agents = || {
            matches!(&process.launch, Launch::Marked(carried) if carried == mark)
                || ancestry(processes, *pid).any(|(ancestor, _)| ancestor == agent)
        };
        // The agent's own program may come in an app's bundle.
        let under_the_agent =
            || ancestry(processes, *pid).take_while(|(ancestor, _)| *ancestor != agent);
        let is_left = *pid != agent
            && process.started >= since
            && is_the_agents()
            && !is_in_an_app(under_the_agent());
        is_left.then_some(process)
    })
}

impl AgentProcess {
    /// The agent ended for good, and what it left running ends too.
    pub(crate) fn end_left_running(&self) {
        if let Some(mark) = &self.mark {
            agent_ended(mark);
        }
    }
}

impl AgentThread {
    /// Whether the agent started the process `pid`, or something it started did.
    pub fn started(&self, pid: u32) -> bool {
        let Some(mark) = self
            .running_process()
            .and_then(|process| process.mark.as_ref())
        else {
            return false;
        };
        platform::read(pid).is_some_and(
            |process| matches!(&process.launch, Launch::Marked(carried) if carried == mark),
        )
    }

    /// Whether anything the agent started since its first message still runs, which would end
    /// with it: a command it left in the background, which it doesn't tell of on ACP v1, or a
    /// dev server. What it started before is its own, such as its MCP servers. An agent that
    /// an older server started, with no mark, is taken to have left something.
    pub fn left_commands_running(&self) -> bool {
        self.running_process()
            .is_some_and(|agent| agent.mark.is_none())
            || self.runs_a_command(|_, _| true)
    }

    /// Whether a turn left a command running that starting the agent again would end: one of
    /// [`Self::left_commands_running`] in a group of its own, as agents run commands. The
    /// agent's own group doesn't count: its MCP servers are there, which can still be starting
    /// as the first message goes, and start again with it.
    pub fn restart_ends_commands(&self) -> bool {
        self.runs_a_command(|agent, command| command.group != agent.pid)
    }

    /// Whether anything the agent started since its first message still runs that `counts`.
    fn runs_a_command(&self, counts: impl Fn(&AgentProcess, &Process) -> bool) -> bool {
        let (Some(agent), Some(since)) = (self.running_process(), self.first_prompt_at) else {
            return false;
        };
        let Some(mark) = &agent.mark else {
            return false;
        };
        started_since(&platform::processes(), agent.pid, mark, since)
            .any(|command| counts(agent, command))
    }

    /// Notes when the agent got its first message, for [`Self::left_commands_running`].
    pub(crate) fn note_first_prompt(&mut self) {
        self.first_prompt_at.get_or_insert_with(platform::now);
    }
}
