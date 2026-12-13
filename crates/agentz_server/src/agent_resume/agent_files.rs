//! The session an agent CLI runs, read from its own files, where herdr's hooks would report
//! it: Claude Code's record of each running process (`sessions/<pid>.json` in its config
//! folder), and Codex's newest rollout in the folder it runs in (`sessions/YYYY/MM/DD/` in its
//! home). Both are found where the agent's own environment puts them.

use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;

use crate::detect::{Agent, process};

/// A rollout's first line, its session's metadata, holds the agent's instructions too.
const MAX_FIRST_LINE: u64 = 4 << 20;
/// How many days of Codex's folders a long-running agent's session is looked for in.
const MAX_DAYS: u32 = 31;

/// An agent CLI running in a terminal, to find its session.
pub(crate) struct RunningAgent {
    pub agent: Agent,
    /// Its terminal's foreground process group, which the agent leads.
    pub process_group: u32,
    pub folder: PathBuf,
    /// When it was first seen, a little before which it started.
    pub since: SystemTime,
    /// Sessions the agents in other terminals run, which this one doesn't.
    pub claimed: Vec<String>,
    /// The home to look in where the agent's environment names no folder of its own, in
    /// place of the user's and the server's environment ([`crate::ServerConfig::agent_cli_home`]).
    pub home: Option<PathBuf>,
}

/// The session the agent runs, from its own files. Blocks on the file system.
///
/// Its folders are where its environment puts them, which only Linux shows of another
/// process; on macOS, where the server's own environment and the home do.
pub(crate) fn session_id(running: &RunningAgent) -> Option<String> {
    let folder = |variable: &str, default: &str| -> PathBuf {
        let set = |value: String| (!value.is_empty()).then(|| PathBuf::from(value));
        process::environment_variable(running.process_group, variable)
            .and_then(set)
            .or_else(|| match &running.home {
                Some(home) => Some(home.join(default)),
                None => std::env::var(variable).ok().and_then(set),
            })
            .unwrap_or_else(|| {
                process::environment_variable(running.process_group, "HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| util::paths::home_dir().clone())
                    .join(default)
            })
    };
    match running.agent {
        Agent::Claude => claude_session(
            &folder("CLAUDE_CONFIG_DIR", ".claude").join("sessions"),
            running.process_group,
        ),
        Agent::Codex => codex_session(&folder("CODEX_HOME", ".codex").join("sessions"), running),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeProcess {
    pid: u32,
    session_id: String,
}

/// Claude Code keeps a file for each process it runs as, named by its pid, with the session
/// it's in now (also after `/clear` or `/resume`). The agent leads its process group, or runs
/// in it under a launcher.
fn claude_session(sessions: &Path, process_group: u32) -> Option<String> {
    let read = |path: &Path| -> Option<ClaudeProcess> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    };
    if let Some(record) = read(&sessions.join(format!("{process_group}.json"))) {
        return Some(record.session_id);
    }
    std::fs::read_dir(sessions)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| read(&entry.path()))
        .find(|record| process::process_group(record.pid) == Some(process_group))
        .map(|record| record.session_id)
}

#[derive(Deserialize)]
struct RolloutLine {
    #[serde(rename = "type")]
    kind: String,
    payload: RolloutMeta,
}

#[derive(Deserialize)]
struct RolloutMeta {
    id: String,
    cwd: PathBuf,
}

/// Codex writes each session's rollout in the folder of the day it began, as it goes: the
/// session is the newest one in the agent's folder written since it started that another
/// terminal's agent doesn't run. A session it resumed from an older day's folder is only
/// found by its command line.
fn codex_session(sessions: &Path, running: &RunningAgent) -> Option<String> {
    let today = chrono::Local::now().date_naive();
    let first = chrono::DateTime::<chrono::Local>::from(running.since)
        .date_naive()
        .max(today - chrono::Days::new(MAX_DAYS.into()));
    let folder = dunce::canonicalize(&running.folder)
        .unwrap_or_else(|_| running.folder.clone());
    let mut newest: Option<(SystemTime, String)> = None;
    for day in first.iter_days().take_while(|day| *day <= today) {
        let dir = sessions.join(day.format("%Y/%m/%d").to_string());
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("rollout-") && name.ends_with(".jsonl"))
            {
                continue;
            }
            let Some(modified) = entry.metadata().ok().and_then(|meta| meta.modified().ok()) else {
                continue;
            };
            if modified < running.since
                || newest.as_ref().is_some_and(|(time, _)| *time >= modified)
            {
                continue;
            }
            let Some(meta) = rollout_meta(&path) else {
                continue;
            };
            let in_folder =
                meta.cwd == folder || dunce::canonicalize(&meta.cwd).is_ok_and(|cwd| cwd == folder);
            if in_folder && !running.claimed.contains(&meta.id) {
                newest = Some((modified, meta.id));
            }
        }
    }
    newest.map(|(_, id)| id)
}

fn rollout_meta(path: &Path) -> Option<RolloutMeta> {
    let file = std::fs::File::open(path).ok()?;
    let mut line = String::new();
    std::io::BufReader::new(std::io::Read::take(file, MAX_FIRST_LINE))
        .read_line(&mut line)
        .ok()?;
    let line: RolloutLine = serde_json::from_str(&line).ok()?;
    (line.kind == "session_meta").then_some(line.payload)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("folder");
        std::fs::write(path, contents).expect("write");
    }

    #[test]
    fn claude_names_the_session_of_its_process() {
        let sessions = tempfile::tempdir().expect("temp dir");
        write(
            &sessions.path().join("4242.json"),
            r#"{"pid": 4242, "sessionId": "abc", "cwd": "/tmp"}"#,
        );
        assert_eq!(
            claude_session(sessions.path(), 4242).as_deref(),
            Some("abc")
        );
        assert_eq!(claude_session(sessions.path(), 4343), None);
    }

    #[test]
    fn codex_names_the_newest_session_in_the_folder() {
        let sessions = tempfile::tempdir().expect("temp dir");
        let folder = tempfile::tempdir().expect("temp dir");
        let folder = dunce::canonicalize(folder.path()).expect("canonical");
        let day = sessions
            .path()
            .join(chrono::Local::now().format("%Y/%m/%d").to_string());
        let rollout = |name: &str, id: &str, cwd: &Path| {
            write(
                &day.join(format!("rollout-{name}.jsonl")),
                &format!(
                    "{}\n{{\"type\":\"event\"}}\n",
                    serde_json::json!({"type": "session_meta", "payload": {"id": id, "cwd": cwd}})
                ),
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        let since = SystemTime::now() - Duration::from_secs(1);
        rollout("a", "first", &folder);
        rollout("b", "elsewhere", Path::new("/"));
        rollout("c", "taken", &folder);
        let running = |claimed: &[&str]| RunningAgent {
            agent: Agent::Codex,
            process_group: 0,
            folder: folder.clone(),
            since,
            claimed: claimed.iter().map(|id| id.to_string()).collect(),
            home: None,
        };
        assert_eq!(
            codex_session(sessions.path(), &running(&[])).as_deref(),
            Some("taken")
        );
        assert_eq!(
            codex_session(sessions.path(), &running(&["taken"])).as_deref(),
            Some("first")
        );
        // Written before the agent started.
        let later = RunningAgent {
            since: SystemTime::now() + Duration::from_secs(60),
            ..running(&[])
        };
        assert_eq!(codex_session(sessions.path(), &later), None);
    }
}
