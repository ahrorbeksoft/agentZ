//! Cloning a repository into a new project's folder, for a thread that moves to a machine that
//! doesn't have its project ([`agentz_protocol::Request::CloneProject`]). git never asks for
//! anything: nobody would see it, so what needs a login fails with git's words.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail, ensure};

use crate::git::{NO_HOOKS, command, git};

/// A clone that's still going after this is ended.
const CLONE_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// How much of git's words are told.
const MAX_ERROR_LINES: usize = 4;

/// The protocols a remote may name. git has others that run a command (`ext::`).
#[cfg(not(test))]
const PROTOCOLS: &str = "https:http:ssh:git";
#[cfg(test)]
const PROTOCOLS: &str = "file:http";

/// Where the clone is made until it's whole: beside the folder, so it's a rename away.
fn staging(folder: &Path) -> Result<PathBuf> {
    let name = folder.file_name().context("that isn't a folder's path")?;
    Ok(folder.with_file_name(format!(".{}.cloning", name.to_string_lossy())))
}

/// Clones into `folder`, which mustn't be there, or be empty. Nothing is left when it fails.
pub(crate) async fn clone(url: &str, folder: &Path) -> Result<()> {
    ensure!(folder.is_absolute(), "The folder needs a full path.");
    let is_taken = match std::fs::read_dir(folder) {
        Ok(mut entries) => entries.next().is_some(),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    };
    ensure!(!is_taken, "{} is there already.", folder.display());
    let parent = folder.parent().context("that isn't a folder's path")?;
    std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    let staging = staging(folder)?;
    // One that a stopped server left.
    remove(&staging)?;
    let cloned = clone_into(url, parent, &staging).await.and_then(|()| {
        std::fs::rename(&staging, folder)
            .with_context(|| format!("moving the clone to {}", folder.display()))
    });
    if cloned.is_err() {
        remove(&staging).unwrap_or_else(|error| log::error!("{error:#}"));
    }
    cloned
}

fn remove(folder: &Path) -> Result<()> {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removing {}", folder.display())),
    }
}

async fn clone_into(url: &str, parent: &Path, staging: &Path) -> Result<()> {
    // The user's own ssh command, which the variable would replace.
    let ssh = git(parent, &["config", "--get", "core.sshCommand"], &[])
        .await
        .map(|command| command.trim().to_string())
        .ok()
        .filter(|command| !command.is_empty())
        .or_else(|| std::env::var("GIT_SSH_COMMAND").ok())
        .unwrap_or_else(|| "ssh".into());
    let ssh = format!("{ssh} -o BatchMode=yes -o ConnectTimeout=20 -o ServerAliveInterval=15");
    let staging = staging
        .to_str()
        .context("the folder's name isn't in Unicode")?;
    let args = [
        NO_HOOKS[0],
        NO_HOOKS[1],
        "-c",
        "http.lowSpeedLimit=1",
        "-c",
        "http.lowSpeedTime=60",
        "clone",
        "--quiet",
        "--",
        url,
        staging,
    ];
    let env = [
        ("GIT_TERMINAL_PROMPT", "0"),
        // An empty one is none: a window asking for a password would show on that machine.
        ("GIT_ASKPASS", ""),
        ("SSH_ASKPASS_REQUIRE", "never"),
        ("GCM_INTERACTIVE", "never"),
        ("GIT_SSH_COMMAND", ssh.as_str()),
        ("GIT_ALLOW_PROTOCOL", PROTOCOLS),
        ("LC_ALL", "C"),
    ];
    let output = tokio::time::timeout(
        CLONE_TIMEOUT,
        child_process::output(&mut command(parent, &args, &env)),
    )
    .await
    .map_err(|_| anyhow!("Cloning took too long."))?
    .context("running git")?;
    if !output.status.success() {
        bail!("{}", words(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(())
}

/// What git said went wrong, for the user.
fn words(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("Cloning into"))
        .map(|line| line.strip_prefix("fatal: ").unwrap_or(line))
        .take(MAX_ERROR_LINES)
        .collect();
    match lines.as_slice() {
        [] => "git couldn't clone it.".into(),
        lines => lines.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(folder: &Path, args: &[&str]) -> String {
        git(folder, args, &[]).await.expect("git runs")
    }

    /// A clone is whole or not there, in a folder that was free, and works as any checkout.
    #[tokio::test]
    async fn a_clone_is_whole_or_not_there() {
        let root = tempfile::tempdir().expect("temp dir");
        let origin = root.path().join("origin");
        std::fs::create_dir(&origin).expect("a folder");
        run(&origin, &["init", "--quiet", "--initial-branch=main"]).await;
        std::fs::write(origin.join("file.txt"), "one\n").expect("write");
        run(&origin, &["add", "-A"]).await;
        let commit = [
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--quiet",
            "-m",
            "first",
        ];
        run(&origin, &commit).await;
        let bare = root.path().join("shop.git");
        let (origin, bare) = (origin.to_string_lossy(), bare.to_string_lossy());
        run(root.path(), &["clone", "--quiet", "--bare", &origin, &bare]).await;

        let folder = root.path().join("projects/shop");
        // What a server that was killed had of it.
        std::fs::create_dir_all(root.path().join("projects/.shop.cloning/half")).expect("left");
        clone(&bare, &folder).await.expect("clones");
        assert_eq!(
            std::fs::read_to_string(folder.join("file.txt")).expect("read"),
            "one\n"
        );
        assert_eq!(
            run(&folder, &["remote", "get-url", "origin"]).await.trim(),
            bare
        );
        let taken = clone(&bare, &folder).await.expect_err("it's there");
        assert!(taken.to_string().contains("is there already"), "{taken}");

        let missing = root.path().join("gone.git");
        let other = root.path().join("projects/other");
        let failed = clone(&missing.to_string_lossy(), &other)
            .await
            .expect_err("no such repository");
        assert!(failed.to_string().contains("does not"), "{failed}");
        let left: Vec<_> = std::fs::read_dir(root.path().join("projects"))
            .expect("read")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(left, ["shop"]);
        assert!(clone("ext::sh -c true", &other).await.is_err());
        assert!(clone("--upload-pack=true", &other).await.is_err());
    }

    /// One that needs a login says so at once, without asking anybody.
    #[tokio::test]
    async fn a_login_isnt_asked_for() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listens");
        let address = listener.local_addr().expect("an address");
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0; 4096];
                // What was asked doesn't matter.
                if stream.read(&mut request).await.is_err() {
                    continue;
                }
                stream
                    .write_all(
                        b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"x\"\r\n\
                          Content-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await
                    .ok();
            }
        });
        let root = tempfile::tempdir().expect("temp dir");
        let folder = root.path().join("shop");
        let failed = tokio::time::timeout(
            Duration::from_secs(20),
            clone(&format!("http://{address}/shop.git"), &folder),
        )
        .await
        .expect("it doesn't wait")
        .expect_err("it needs a login");
        assert!(failed.to_string().contains("Username"), "{failed}");
        assert!(!folder.exists());
    }
}
