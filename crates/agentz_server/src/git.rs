//! Running git for checkpoints and workspaces.

use std::path::Path;
use std::process::{Output, Stdio};

use anyhow::{Context as _, Result, anyhow};
use tokio::process::Command;

/// Set by a git hook or an outer git command, they would point git at another repository.
pub(crate) const INHERITED_GIT_VARIABLES: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

/// Keeps a command agentZ runs for itself, as a checkpoint is, from running the repository's
/// hooks: it isn't the user's git command (t3code). git has this for turning them off, on Windows
/// too, where the path names a folder that isn't there.
pub(crate) const NO_HOOKS: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];

pub(crate) async fn is_repository(cwd: &Path) -> bool {
    git(cwd, &["rev-parse", "--is-inside-work-tree"], &[])
        .await
        .is_ok_and(|output| output.trim() == "true")
}

/// How many git commands were started in each folder, for tests that count them: tests run
/// at once, each in folders of its own.
#[cfg(test)]
static COMMANDS: std::sync::Mutex<std::collections::BTreeMap<std::path::PathBuf, usize>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(test)]
pub(crate) fn commands_in(folder: &Path) -> usize {
    COMMANDS
        .lock()
        .map(|commands| commands.get(folder).copied().unwrap_or_default())
        .unwrap_or_default()
}

pub(crate) fn command(cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Command {
    #[cfg(test)]
    if let Ok(mut commands) = COMMANDS.lock() {
        *commands.entry(cwd.to_path_buf()).or_default() += 1;
    }
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for variable in INHERITED_GIT_VARIABLES {
        command.env_remove(variable);
    }
    #[cfg(test)]
    {
        // The machine's own rewrites and line-ending settings mustn't decide what a test sees.
        command.env("GIT_CONFIG_NOSYSTEM", "true").env(
            "GIT_CONFIG_GLOBAL",
            std::env::temp_dir().join("agentz-test-gitconfig"),
        );
    }
    command.envs(env.iter().copied());
    command
}

/// Runs git and returns what it printed, or an error with its message.
pub(crate) async fn git(cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String> {
    let output = succeeded(args, git_output(cwd, args, env, None).await?)?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// [`git`], given `input` and returning the bytes it printed: file names needn't be text.
pub(crate) async fn git_with_input(
    cwd: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    input: &[u8],
) -> Result<Vec<u8>> {
    Ok(succeeded(args, git_output(cwd, args, env, Some(input)).await?)?.stdout)
}

/// Runs git and returns how it ended, for a command whose failures aren't all errors.
pub(crate) async fn git_output(
    cwd: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    input: Option<&[u8]>,
) -> Result<Output> {
    let mut command = command(cwd, args, env);
    let output = match input {
        None => child_process::output(&mut command).await,
        Some(input) => {
            let child = command
                .stdin(child_process::input(input)?)
                .spawn()
                .context("running git")?;
            child_process::wait_with_output(child).await
        }
    };
    output.context("running git")
}

fn succeeded(args: &[&str], output: Output) -> Result<Output> {
    if !output.status.success() {
        return Err(anyhow!(
            "git {} failed: {}",
            args.iter()
                .find(|arg| !arg.starts_with('-') && !arg.contains('='))
                .unwrap_or(&""),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output)
}

/// Like [`git`], stopping after `limit` bytes. Returns whether the output was cut short.
pub(crate) async fn git_limited(
    cwd: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    limit: usize,
) -> Result<(String, bool)> {
    let child = command(cwd, args, env).spawn().context("running git")?;
    let mut output = child_process::wait_with_limited_output(child, limit).await?;
    // Stopped for printing more.
    let truncated = output.status.is_none();
    if truncated {
        // Up to the last whole line, so no line is cut in half.
        if let Some(end) = output.stdout.iter().rposition(|byte| *byte == b'\n') {
            output.stdout.truncate(end + 1);
        }
    } else if !output.status.is_some_and(|status| status.success()) {
        return Err(anyhow!(
            "git diff failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok((
        String::from_utf8_lossy(&output.stdout).into_owned(),
        truncated,
    ))
}

/// Whether the full reference, such as `refs/heads/main`, exists.
pub(crate) async fn ref_exists(cwd: &Path, reference: &str) -> bool {
    git(cwd, &["show-ref", "--verify", "--quiet", reference], &[])
        .await
        .is_ok()
}

/// The branch checked out, `None` when HEAD is detached.
pub(crate) async fn checked_out_branch(cwd: &Path) -> Option<String> {
    let branch = git(cwd, &["symbolic-ref", "--quiet", "--short", "HEAD"], &[])
        .await
        .ok()?;
    let branch = branch.trim();
    (!branch.is_empty()).then(|| branch.to_string())
}

/// The branch's upstream, such as `origin/feature`, if it tracks one.
pub(crate) async fn upstream(cwd: &Path) -> Option<String> {
    let upstream = git(
        cwd,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
        &[],
    )
    .await
    .ok()?;
    let upstream = upstream.trim();
    (!upstream.is_empty()).then(|| upstream.to_string())
}

/// t3code's base branch: the branch's `gh-merge-base`, else the remote's default branch, else
/// `main` or `master`, the remote's copy first.
///
/// Without `include_current` there's none on the base branch itself (or with HEAD detached),
/// as for [`agentz_protocol::diff::DiffScope::Branch`]. With it (t3code's
/// `allowRemoteOfCurrent`), the remote's copy of the branch checked out counts, so `main` is
/// compared with `origin/main`; then the branch's upstream; then the base branch itself when
/// it's checked out and has no remote copy.
pub(crate) async fn base_ref(cwd: &Path, include_current: bool) -> Option<String> {
    let branch = checked_out_branch(cwd).await;
    if branch.is_none() && !include_current {
        return None;
    }
    let branch = branch.unwrap_or_default();
    let configured = if branch.is_empty() {
        String::new()
    } else {
        git(
            cwd,
            &["config", "--get", &format!("branch.{branch}.gh-merge-base")],
            &[],
        )
        .await
        .unwrap_or_default()
    };
    let default_branch = git(cwd, &["symbolic-ref", "refs/remotes/origin/HEAD"], &[])
        .await
        .ok()
        .and_then(|head| {
            head.trim()
                .strip_prefix("refs/remotes/origin/")
                .map(str::to_string)
        });
    let candidates = [
        Some(configured.trim().to_string()).filter(|name| !name.is_empty()),
        default_branch,
        Some("main".to_string()),
        Some("master".to_string()),
    ];
    let mut on_base_branch = false;
    for candidate in candidates.into_iter().flatten() {
        let name = candidate
            .strip_prefix("origin/")
            .unwrap_or(&candidate)
            .to_string();
        if name.is_empty() {
            continue;
        }
        let current = name == branch;
        if current && !include_current {
            continue;
        }
        if ref_exists(cwd, &format!("refs/remotes/origin/{name}")).await {
            return Some(format!("origin/{name}"));
        }
        if current {
            on_base_branch = true;
        } else if ref_exists(cwd, &format!("refs/heads/{name}")).await {
            return Some(name);
        }
    }
    if !include_current {
        return None;
    }
    if let Some(upstream) = upstream(cwd).await {
        return Some(upstream);
    }
    on_base_branch.then_some(branch)
}
