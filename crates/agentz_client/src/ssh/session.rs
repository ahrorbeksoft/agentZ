//! Running commands on the machine through a shared control master, reading the address ssh
//! dials, and installing the server and starting its proxy.

#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
#[cfg(unix)]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(unix)]
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use futures::channel::oneshot;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};

#[cfg(unix)]
use super::CONTROL_TIMEOUT;
use super::connect::UploadProgress;
use super::stream::{AbortOnDrop, SshOutput, SshStream};
use super::{
    BATCH_OPTIONS, COMMAND_TIMEOUT, INSTALL_DIRECTORY, OUTPUT_READY_MARKER, PROXY_READY_TIMEOUT,
    RemotePlatform, STDERR_LIMIT, Ssh, UPLOAD_CHUNK_SIZE, UPLOAD_STALL_TIMEOUT, discard_preamble,
    failure_message, finished_output, remote_script, shared_control_path, shell_quote, ssh_program,
    trim_carriage_return, validate_target, windows_host,
};

/// How long a shared connection's master has to answer before a connection of its own is
/// tried beside it: longer than most logins take, which would otherwise make two each time.
#[cfg(unix)]
const MASTER_HEAD_START: Duration = Duration::from_secs(3);

impl Ssh {
    pub fn new(target: &str) -> Result<Self> {
        Self::with_program(ssh_program(), target)
    }

    pub fn with_program(program: PathBuf, target: &str) -> Result<Self> {
        validate_target(target)?;
        Ok(Self {
            program,
            target: target.to_string(),
            terminal_command: format!("ssh {target}"),
            control_path: shared_control_path(),
        })
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn terminal_command(&self) -> &str {
        &self.terminal_command
    }

    /// The machine's target: what every command ends with.
    pub(super) fn destination(&self, command: &mut tokio::process::Command) {
        command.arg(&self.target);
    }

    /// `ssh` with herdr's options for background commands: never prompt, check host keys
    /// strictly, give up on a dead network, and share one connection per machine.
    pub(super) fn command(&self, remote_command: &str) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(&self.program);
        child_process::without_window(&mut command);
        // Compress the first connection too: multiplexed sessions inherit the master's.
        command.arg("-C");
        if let Some(control_path) = &self.control_path {
            command
                .arg("-o")
                .arg(format!("ControlPath={}", control_path.display()))
                .args(["-o", "ControlMaster=auto", "-o", "ControlPersist=600"]);
            #[cfg(unix)]
            super::note_shared_target(&self.target);
        }
        for option in BATCH_OPTIONS {
            command.arg("-o").arg(option);
        }
        command.arg("-T");
        self.destination(&mut command);
        command
            .arg(remote_command)
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env_remove("SSH_ASKPASS")
            .kill_on_drop(true);
        command
    }

    /// `ssh` through the given control socket only, never starting a master of its own, or
    /// over a connection of its own with `none` (herdr's `shared_control_command`).
    #[cfg(unix)]
    fn control_command(&self, control_path: &Path) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(&self.program);
        child_process::without_window(&mut command);
        command
            .arg("-C")
            .arg("-o")
            .arg(format!("ControlPath={}", control_path.display()))
            .args(["-o", "ControlMaster=no", "-o", "ControlPersist=no"]);
        for option in BATCH_OPTIONS {
            command.arg("-o").arg(option);
        }
        command
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env_remove("SSH_ASKPASS");
        command
    }

    /// What a local `ssh` command printed, once it ended within `timeout`.
    #[cfg(unix)]
    async fn output(
        &self,
        mut command: tokio::process::Command,
        timeout: Duration,
    ) -> Result<std::process::Output> {
        let output = child_process::output(command.kill_on_drop(true));
        tokio::time::timeout(timeout, output)
            .await
            .map_err(|_| {
                anyhow!(
                    "ssh {} didn't answer within {} seconds",
                    self.target,
                    timeout.as_secs()
                )
            })?
            .with_context(|| format!("running {}", self.program.display()))
    }

    /// herdr's `prepare_shared_transport`. A master whose network went away, as when the Mac
    /// slept or changed networks, keeps its socket, and every command sent through it waits
    /// out its timeout. This checks the master still answers. When it doesn't but a
    /// connection of its own does, the master is asked to stop taking sessions (`-O stop`;
    /// `-O exit` would also cut those it still carries), and the next command starts a new
    /// one. True when it will.
    ///
    /// One whose network went away says nothing for the whole of its 15 seconds, so after a
    /// moment's silence both are asked at once, and the one that answers first decides.
    pub(super) async fn prepare_shared_connection(&self) -> Result<bool> {
        #[cfg(windows)]
        {
            return Ok(false);
        }
        #[cfg(unix)]
        {
            let Some(control_path) = &self.control_path else {
                return Ok(false);
            };
            let Some(socket) = self.expanded_control_path(control_path).await else {
                return Ok(false);
            };
            if socket.parent() != control_path.parent() {
                return Ok(false);
            }
            let pinned = match PinnedControlSocket::new(&socket) {
                Ok(pinned) => pinned,
                // No master: the next command starts one.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(true),
                Err(error) => {
                    log::warn!(
                        "couldn't check the shared SSH connection to {}: {error}",
                        self.target
                    );
                    return Ok(false);
                }
            };
            let mut master = std::pin::pin!(self.check(&pinned.alias, true));
            let mut master_failed = match tokio::time::timeout(MASTER_HEAD_START, &mut master).await
            {
                Ok(Ok(())) => return Ok(false),
                Ok(Err(_)) => true,
                Err(_) => false,
            };
            if !pinned.is_current()? {
                return Ok(true);
            }
            // The same allowance as the master's check, so a slow login shell doesn't count
            // against the master.
            let mut fresh = std::pin::pin!(self.check(Path::new("none"), false));
            let fresh = loop {
                tokio::select! {
                    // The master's answer first, should both have come.
                    biased;
                    answer = &mut master, if !master_failed => match answer {
                        Ok(()) => return Ok(false),
                        Err(_) => master_failed = true,
                    },
                    answer = &mut fresh => break answer,
                }
            };
            // The machine may take no new login while the master still works.
            if fresh.is_err() && !master_failed && master.await.is_ok() {
                return Ok(false);
            }
            if !pinned.is_current()? {
                return Ok(true);
            }
            fresh?;
            log::info!(
                "stopping the shared SSH connection to {}, which stopped answering",
                self.target
            );
            let mut command = self.control_command(&pinned.alias);
            command.args(["-O", "stop"]);
            self.destination(&mut command);
            let output = self.output(command, CONTROL_TIMEOUT).await;
            if !pinned.is_current()? {
                return Ok(true);
            }
            let output = output?;
            if !output.status.success() {
                bail!(
                    "couldn't stop the shared SSH connection to {}: {}",
                    self.target,
                    failure_message(&output.status, &output.stderr)
                );
            }
            Ok(true)
        }
    }

    /// Runs `exit` on the machine through the control socket. With `master_only`, a master
    /// that refuses the session fails it, rather than ssh falling back to a connection of its
    /// own, which would prove nothing about the master.
    #[cfg(unix)]
    async fn check(&self, control_path: &Path, master_only: bool) -> Result<()> {
        let mut command = self.control_command(control_path);
        if master_only {
            command.args(["-o", "ProxyCommand=false"]);
        }
        command.arg("-T");
        self.destination(&mut command);
        command.arg("exit");
        let output = self.output(command, COMMAND_TIMEOUT).await?;
        if !output.status.success() {
            bail!("{}", failure_message(&output.status, &output.stderr));
        }
        Ok(())
    }

    /// Where the master's socket is once ssh expands `%C` for the machine (`ssh -G`).
    #[cfg(unix)]
    async fn expanded_control_path(&self, control_path: &Path) -> Option<PathBuf> {
        let mut command = tokio::process::Command::new(&self.program);
        child_process::without_window(&mut command);
        command
            .arg("-o")
            .arg(format!("ControlPath={}", control_path.display()))
            .arg("-G");
        self.destination(&mut command);
        let output = match self.output(command, CONTROL_TIMEOUT).await {
            Ok(output) if output.status.success() => output,
            Ok(output) => {
                log::warn!(
                    "ssh -G {} failed: {}",
                    self.target,
                    failure_message(&output.status, &output.stderr)
                );
                return None;
            }
            Err(error) => {
                log::warn!("ssh -G {} failed: {error:#}", self.target);
                return None;
            }
        };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("controlpath "))
            .map(PathBuf::from)
    }

    /// Runs the script under `/bin/sh` on the machine, whatever the user's login shell, and
    /// returns what it printed.
    pub async fn run(&self, script: &str) -> Result<String> {
        self.run_command(&remote_script(script)).await
    }

    /// Runs `remote_command` as it is and returns what it printed after the marker.
    async fn run_command(&self, remote_command: &str) -> Result<String> {
        let output = finished_output(self.run_output(remote_command).await?)?;
        String::from_utf8(output).context("the remote command printed invalid UTF-8")
    }

    /// Runs `remote_command` and returns how it ended, whether or not it succeeded.
    pub(super) async fn run_output(&self, remote_command: &str) -> Result<std::process::Output> {
        let child = self
            .command(remote_command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", self.program.display()))?;
        tokio::time::timeout(COMMAND_TIMEOUT, child_process::wait_with_output(child))
            .await
            .map_err(|_| {
                anyhow!(
                    "ssh {} didn't finish within {} seconds",
                    self.target,
                    COMMAND_TIMEOUT.as_secs()
                )
            })?
            .context("waiting for ssh")
    }

    /// Runs the installed `agentz-server` with `arguments` on the machine, in PowerShell on
    /// Windows, and returns what it printed.
    pub async fn run_server(&self, arguments: &[&str]) -> Result<String> {
        if self.is_windows_host().await? {
            return self
                .run_command(&windows_host::command(&windows_host::server_script(
                    arguments,
                )))
                .await;
        }
        let arguments: Vec<String> = arguments
            .iter()
            .map(|argument| shell_quote(argument))
            .collect();
        self.run(&format!(
            "{INSTALL_DIRECTORY}/agentz-server {}",
            arguments.join(" ")
        ))
        .await
    }

    /// Whether the machine is Windows, asked once per target.
    pub(super) async fn is_windows_host(&self) -> Result<bool> {
        if let Some(is_windows) = windows_host::known(&self.target) {
            return Ok(is_windows);
        }
        let (platform, _) = self.probe().await?;
        Ok(platform.os == super::RemoteOs::Windows)
    }

    /// The machine's platform, and the hash and size of the server installed there, in one
    /// round trip on Macs and Linux, and in a second, in PowerShell, on Windows (herdr's
    /// `detect_remote_platform`): when `/bin/sh` isn't there, or `uname` names MSYS.
    /// One known to be Windows is asked in PowerShell alone, while it still is.
    pub(super) async fn probe(&self) -> Result<(RemotePlatform, Option<(String, u64)>)> {
        if windows_host::known(&self.target) == Some(true)
            && let Ok(probed) = self.probe_windows().await
        {
            return Ok(probed);
        }
        let directory = INSTALL_DIRECTORY;
        let script = format!(
            "uname -s; uname -m\n\
             cat {directory}/agentz-server.sha256 2>/dev/null || echo\n\
             wc -c 2>/dev/null < {directory}/agentz-server || echo"
        );
        let output = self.run_output(&remote_script(&script)).await?;
        let unix_failure = if output.status.success() {
            let printed = String::from_utf8(discard_preamble(&output.stdout)?)
                .context("the remote command printed invalid UTF-8")?;
            let mut lines = printed.lines();
            let os = lines.next().unwrap_or_default();
            let arch = lines.next().unwrap_or_default();
            if !windows_host::looks_like_windows_uname(os) {
                let platform = RemotePlatform::from_uname(os, arch)?;
                windows_host::remember(&self.target, false);
                return Ok((platform, installed(lines)));
            }
            None
        } else if output.status.code() == Some(255) {
            // Ssh itself failed: PowerShell would fail the same way.
            bail!("{}", failure_message(&output.status, &output.stderr));
        } else {
            Some(failure_message(&output.status, &output.stderr))
        };
        self.probe_windows().await.map_err(|error| {
            // What the Unix shell said, unless there was one, as MSYS has.
            unix_failure.map_or(error, |unix_failure| anyhow!("{unix_failure}"))
        })
    }

    async fn probe_windows(&self) -> Result<(RemotePlatform, Option<(String, u64)>)> {
        let printed = self
            .run_command(&windows_host::command(&windows_host::probe_script()))
            .await?;
        let mut lines = printed.lines();
        if lines.next().map(str::trim) != Some("Windows") {
            bail!("the machine answered neither as Unix nor as Windows");
        }
        let platform = windows_host::platform(lines.next().unwrap_or_default())?;
        windows_host::remember(&self.target, true);
        Ok((platform, installed(lines)))
    }

    /// Copies the binary into place through ssh's stdin, as herdr does, then records its hash.
    /// A temporary name and a rename mean a server running from the old file keeps running.
    /// Reports how much of it ssh has taken as it goes.
    pub(super) async fn install(
        &self,
        binary: Vec<u8>,
        hash: &str,
        on_progress: &(dyn Fn(UploadProgress) + Send + Sync),
    ) -> Result<()> {
        let remote_command = if self.is_windows_host().await? {
            windows_host::command(&windows_host::install_script(binary.len(), hash))
        } else {
            remote_script(&install_script(binary.len(), hash))
        };
        let mut child = self
            .command(&remote_command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", self.program.display()))?;
        let mut stdin = child.stdin.take().context("ssh has no stdin")?;
        let output = child_process::wait_with_output(child);
        futures::pin_mut!(output);
        let total = binary.len() as u64;
        let upload = async {
            let mut sent = 0;
            on_progress(UploadProgress { sent, total });
            for chunk in binary.chunks(UPLOAD_CHUNK_SIZE) {
                tokio::time::timeout(UPLOAD_STALL_TIMEOUT, stdin.write_all(chunk))
                    .await
                    .map_err(|_| {
                        anyhow!(
                            "uploading to {} stopped for {} seconds",
                            self.target,
                            UPLOAD_STALL_TIMEOUT.as_secs()
                        )
                    })?
                    .context("sending to ssh")?;
                sent += chunk.len() as u64;
                on_progress(UploadProgress { sent, total });
            }
            stdin.shutdown().await.context("sending to ssh")?;
            drop(stdin);
            anyhow::Ok(())
        };
        // Ssh ending before it took everything has the reason in its output. Dropping it
        // stops it (`kill_on_drop`).
        let output = tokio::select! {
            uploaded = upload => {
                uploaded.context("uploading agentz-server")?;
                tokio::time::timeout(UPLOAD_STALL_TIMEOUT, &mut output)
                    .await
                    .map_err(|_| anyhow!("installing agentz-server on {} didn't finish", self.target))?
            }
            output = &mut output => output,
        };
        finished_output(output.context("waiting for ssh")?).context("uploading agentz-server")?;
        Ok(())
    }

    /// Starts `agentz-server proxy` on the machine, which starts the server if it isn't
    /// running, and returns the session as a byte stream once the proxy is about to run.
    pub(super) async fn proxy(&self) -> Result<SshStream> {
        // Known from the probe that comes first ([`connect`](super::connect),
        // [`connect_bare`](super::connect_bare)); a machine never probed is taken for Unix.
        let remote_command = if windows_host::known(&self.target) == Some(true) {
            windows_host::command(&windows_host::proxy_script())
        } else {
            remote_script(&format!("exec {INSTALL_DIRECTORY}/agentz-server proxy"))
        };
        let mut child = self
            .command(&remote_command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", self.program.display()))?;
        let stdin = child.stdin.take().context("ssh's stdin")?;
        let stdout = child.stdout.take().context("ssh's stdout")?;
        let mut stderr = child.stderr.take().context("ssh's stderr")?;
        // Its exit is watched beside its output, whose end can come long after it, or never,
        // when a process that inherited the pipe holds it open. Dropping the watch kills ssh
        // (`kill_on_drop`).
        let (exited, exit) = oneshot::channel();
        let watch = AbortOnDrop(tokio::spawn(async move {
            exited.send(child.wait().await).ok();
        }));
        let mut reader = tokio::io::BufReader::new(SshOutput {
            pipe: stdout,
            exit: Some(exit),
            status: None,
            ends_at: None,
        });
        let ready = tokio::time::timeout(PROXY_READY_TIMEOUT, async {
            let mut line = Vec::new();
            loop {
                line.clear();
                if reader.read_until(b'\n', &mut line).await? == 0 {
                    return anyhow::Ok(false);
                }
                if line.strip_suffix(b"\n").map(trim_carriage_return)
                    == Some(OUTPUT_READY_MARKER.as_bytes())
                {
                    return Ok(true);
                }
            }
        })
        .await
        .map_err(|_| anyhow!("ssh {} didn't start the proxy in time", self.target))??;
        if !ready {
            let error = child_process::read_rest(&mut stderr, STDERR_LIMIT).await;
            let status = reader.get_mut().exit_status().await?;
            bail!("{}", failure_message(&status, &error));
        }
        let target = self.target.clone();
        let log = AbortOnDrop(tokio::spawn(async move {
            let mut lines = tokio::io::BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                log::warn!("ssh {target}: {line}");
            }
        }));
        Ok(SshStream {
            _tasks: [watch, log],
            reader,
            writer: stdin,
        })
    }
}

/// The installed server's hash and size, from the probe's last two lines.
fn installed<'a>(mut lines: impl Iterator<Item = &'a str>) -> Option<(String, u64)> {
    let hash = lines.next().map(str::trim).filter(|hash| !hash.is_empty());
    let size = lines.next().and_then(|size| size.trim().parse().ok());
    hash.zip(size).map(|(hash, size)| (hash.to_string(), size))
}

/// Takes the binary from ssh's input into place. `head -c` takes the binary's size, not
/// waiting for the end of ssh's input, which a process that inherited the pipe here can keep
/// from it. It ends the same way when ssh is cut off as when the upload is done, so what
/// arrived is checked before it's put in place.
fn install_script(size: usize, hash: &str) -> String {
    let directory = INSTALL_DIRECTORY;
    format!(
        "set -eu\n\
         dir={directory}\n\
         mkdir -p \"$dir\"\n\
         tmp=\"$dir/agentz-server.tmp.$$\"\n\
         head -c {size} > \"$tmp\"\n\
         size=$(wc -c < \"$tmp\" | tr -d ' ')\n\
         if [ \"$size\" != {size} ]; then\n\
           rm -f \"$tmp\"\n\
           echo \"the upload was cut short ($size of {size} bytes)\" >&2\n\
           exit 1\n\
         fi\n\
         if command -v sha256sum >/dev/null 2>&1; then\n\
           sum=$(sha256sum \"$tmp\" | cut -d ' ' -f 1)\n\
         elif command -v shasum >/dev/null 2>&1; then\n\
           sum=$(shasum -a 256 \"$tmp\" | cut -d ' ' -f 1)\n\
         else\n\
           sum={hash}\n\
         fi\n\
         if [ \"$sum\" != {hash} ]; then\n\
           rm -f \"$tmp\"\n\
           echo \"the upload arrived damaged\" >&2\n\
           exit 1\n\
         fi\n\
         chmod 755 \"$tmp\"\n\
         mv \"$tmp\" \"$dir/agentz-server\"\n\
         printf '%s\\n' {hash} > \"$dir/agentz-server.sha256\"\n",
        hash = shell_quote(hash),
    )
}

/// A second name for a master's socket (herdr's `PinnedSshControlSocket`). A command sent to
/// it reaches the master that was checked even once a new master has taken the socket's
/// name, so stopping a stale master can't stop its replacement.
#[cfg(unix)]
struct PinnedControlSocket {
    alias: PathBuf,
    original: PathBuf,
    device: u64,
    inode: u64,
}

#[cfg(unix)]
impl PinnedControlSocket {
    fn new(path: &Path) -> std::io::Result<Self> {
        use std::os::unix::fs::{DirBuilderExt as _, FileTypeExt as _, MetadataExt as _};

        static NEXT_PIN: AtomicU64 = AtomicU64::new(0);
        let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
        let metadata = std::fs::symlink_metadata(path)?;
        // SAFETY: geteuid has no preconditions and can't fail.
        let uid = unsafe { libc::geteuid() };
        if !metadata.file_type().is_socket() || metadata.uid() != uid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("{} isn't a socket of this user", path.display()),
            ));
        }
        let directory = parent.join(format!(
            "r-{}-{}",
            std::process::id(),
            NEXT_PIN.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&directory)?;
        let pinned = Self {
            alias: directory.join("ctl"),
            original: path.to_path_buf(),
            device: metadata.dev(),
            inode: metadata.ino(),
        };
        std::fs::hard_link(path, &pinned.alias)?;
        let linked = std::fs::symlink_metadata(&pinned.alias)?;
        if (linked.dev(), linked.ino()) != (pinned.device, pinned.inode) {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        Ok(pinned)
    }

    /// Whether the socket's name still belongs to the master that was pinned.
    fn is_current(&self) -> std::io::Result<bool> {
        use std::os::unix::fs::MetadataExt as _;

        match std::fs::symlink_metadata(&self.original) {
            Ok(metadata) => Ok((metadata.dev(), metadata.ino()) == (self.device, self.inode)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
}

#[cfg(unix)]
impl Drop for PinnedControlSocket {
    fn drop(&mut self) {
        match std::fs::remove_file(&self.alias) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("removing {}: {error}", self.alias.display()),
        }
        if let Some(directory) = self.alias.parent()
            && let Err(error) = std::fs::remove_dir(directory)
        {
            log::warn!("removing {}: {error}", directory.display());
        }
    }
}
