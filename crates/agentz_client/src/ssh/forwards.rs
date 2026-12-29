//! Ports on this machine forwarded to the machine, as `ssh -L` does, for logins whose page
//! sends the browser back to `localhost`: through the shared master, or where there's none (the
//! Windows app, `design/windows` decision 16 A), by an `ssh -N -L` of its own for each.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};

use super::{BATCH_OPTIONS, COMMAND_TIMEOUT, Ssh, failure_message};

#[cfg(windows)]
mod listeners;

/// A port on this machine forwarded to the same port on the machine, as `ssh -L` does. A login
/// page on the machine sends the browser back to `localhost` there, where the agent waits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalForward {
    /// `localhost`, `127.0.0.1` or `::1`, as the page names it: on both ends, so the browser
    /// finds the port where it looks and reaches the agent where it listens.
    pub host: String,
    pub port: u16,
}

impl LocalForward {
    /// `-L`'s argument.
    fn specification(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        format!("{host}:{port}:{host}:{port}", port = self.port)
    }
}

/// How long a forward stays once nobody holds it: the browser may still be loading the page the
/// agent sends it to once the login is done.
const FORWARD_LINGER: Duration = Duration::from_secs(30);

/// The forwards held through [`Ssh::hold_forward`], by machine: how many hold each, and which
/// release last let go of it, so only the latest one's cancel runs.
static HELD_FORWARDS: std::sync::LazyLock<
    parking_lot::Mutex<collections::HashMap<(String, LocalForward), (usize, u64)>>,
> = std::sync::LazyLock::new(Default::default);

/// The `ssh -N -L` holding each forward made without a master, by machine. Dropping one stops
/// it (`kill_on_drop`).
static OWN_CONNECTIONS: std::sync::LazyLock<
    parking_lot::Mutex<collections::HashMap<(String, LocalForward), tokio::process::Child>>,
> = std::sync::LazyLock::new(Default::default);

/// Stops them as the app quits: nothing drops a static then, and they'd hold their ports, which
/// the next login may need, for as long as their connections last.
pub fn stop_own_connections() {
    for (_, mut connection) in OWN_CONNECTIONS.lock().drain() {
        if let Err(error) = connection.start_kill() {
            log::debug!("stopping a forward's ssh: {error}");
        }
    }
}

/// How often a forward of its own is checked for its port while ssh logs in.
const LISTEN_POLL: Duration = Duration::from_millis(100);

/// A forward someone needs. Dropping it cancels the forward a while after the last holder
/// does.
pub struct HeldForward {
    ssh: Ssh,
    forward: LocalForward,
    runtime: tokio::runtime::Handle,
}

impl Drop for HeldForward {
    fn drop(&mut self) {
        let key = (self.ssh.target.clone(), self.forward.clone());
        let release = {
            let mut held = HELD_FORWARDS.lock();
            let Some((holders, release)) = held.get_mut(&key) else {
                return;
            };
            *holders = holders.saturating_sub(1);
            if *holders > 0 {
                return;
            }
            *release += 1;
            *release
        };
        let ssh = self.ssh.clone();
        let forward = self.forward.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(FORWARD_LINGER).await;
            let still_released = {
                let mut held = HELD_FORWARDS.lock();
                let unchanged = held.get(&key) == Some(&(0, release));
                if unchanged {
                    held.remove(&key);
                }
                unchanged
            };
            if still_released && let Err(error) = ssh.cancel_forward(&forward).await {
                log::warn!(
                    "couldn't stop forwarding port {} from {}: {error:#}",
                    forward.port,
                    ssh.target
                );
            }
        });
    }
}

impl Ssh {
    /// Forwards the port until the returned holder and every other one for it are dropped.
    /// Call it on `runtime`.
    pub async fn hold_forward(
        &self,
        forward: LocalForward,
        runtime: tokio::runtime::Handle,
    ) -> Result<HeldForward> {
        let key = (self.target.clone(), forward.clone());
        HELD_FORWARDS.lock().entry(key.clone()).or_default().0 += 1;
        let held = HeldForward {
            ssh: self.clone(),
            forward: forward.clone(),
            runtime,
        };
        // Asked again even when held: the connection may have started over since.
        self.forward(&forward).await?;
        Ok(held)
    }

    /// Adds the forward to the shared connection (`ssh -O forward`), which keeps it until it's
    /// cancelled or the connection ends. Asking for one it has already succeeds. `-O` never
    /// starts a connection, and a machine reached another way (this network, Tailscale, the
    /// relay) has none ten minutes after the last command over SSH, so one is started first.
    pub async fn forward(&self, forward: &LocalForward) -> Result<()> {
        if self.control_path.is_none() {
            return self
                .forward_on_own_connection(forward)
                .await
                .with_context(|| format!("forwarding port {} from {}", forward.port, self.target));
        }
        // One left from before the network changed would take the port here, and the browser's
        // request would never arrive there.
        let has_none = self.prepare_shared_connection().await?;
        if has_none {
            self.start_shared_connection().await?;
        }
        let mut result = self.control("forward", forward).await;
        if let Err(error) = &result
            && !has_none
            && !is_port_in_use(error)
        {
            log::info!(
                "starting the shared SSH connection to {} again to forward a port: {error:#}",
                self.target
            );
            self.start_shared_connection().await?;
            result = self.control("forward", forward).await;
        }
        match result {
            Ok(()) => Ok(()),
            Err(error) if is_port_in_use(&error) => {
                bail!("port {} is in use on this computer", forward.port)
            }
            Err(error) => Err(error)
                .with_context(|| format!("forwarding port {} from {}", forward.port, self.target)),
        }
    }

    /// Runs a command that does nothing, which leaves a master behind it. Not through
    /// `/bin/sh`: a Windows machine has none.
    async fn start_shared_connection(&self) -> Result<()> {
        let output = self.run_output("exit").await?;
        if !output.status.success() {
            bail!("{}", failure_message(&output.status, &output.stderr));
        }
        Ok(())
    }

    pub async fn cancel_forward(&self, forward: &LocalForward) -> Result<()> {
        if self.control_path.is_none() {
            let key = (self.target.clone(), forward.clone());
            if let Some(mut connection) = OWN_CONNECTIONS.lock().remove(&key) {
                connection.start_kill().ok();
            }
            return Ok(());
        }
        self.control("cancel", forward).await
    }

    /// Starts `ssh -N -L` for the forward unless one still runs, and waits until it listens
    /// here or ends, which with `ExitOnForwardFailure` it does when it can't forward.
    async fn forward_on_own_connection(&self, forward: &LocalForward) -> Result<()> {
        let key = (self.target.clone(), forward.clone());
        {
            let mut connections = OWN_CONNECTIONS.lock();
            if let Some(connection) = connections.get_mut(&key) {
                if matches!(connection.try_wait(), Ok(None)) {
                    return Ok(());
                }
                connections.remove(&key);
            }
        }
        let mut command = tokio::process::Command::new(&self.program);
        child_process::without_window(&mut command);
        for option in BATCH_OPTIONS {
            command.arg("-o").arg(option);
        }
        command
            .args(["-o", "ExitOnForwardFailure=yes", "-N", "-L"])
            .arg(forward.specification());
        self.destination(&mut command);
        let mut child = command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .env("SSH_ASKPASS_REQUIRE", "never")
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("running {}", self.program.display()))?;
        let pid = child.id();
        let listening = async {
            loop {
                if let Some(status) = child.try_wait()? {
                    let mut stderr = Vec::new();
                    if let Some(mut pipe) = child.stderr.take() {
                        use tokio::io::AsyncReadExt as _;
                        pipe.read_to_end(&mut stderr).await.ok();
                    }
                    let message = failure_message(&status, &stderr);
                    if message.contains("Address already in use")
                        || message.contains("cannot listen")
                    {
                        bail!("port {} is in use on this computer", forward.port);
                    }
                    bail!("{message}");
                }
                if listens(pid, forward).await? {
                    return anyhow::Ok(());
                }
                tokio::time::sleep(LISTEN_POLL).await;
            }
        };
        tokio::time::timeout(COMMAND_TIMEOUT, listening)
            .await
            .map_err(|_| anyhow!("ssh {} didn't forward the port in time", self.target))??;
        // Read as it goes, so a full pipe never holds ssh up.
        if let Some(stderr) = child.stderr.take() {
            let target = self.target.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncBufReadExt as _;
                let mut lines = tokio::io::BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    log::warn!("ssh {target}: {line}");
                }
            });
        }
        OWN_CONNECTIONS.lock().insert(key, child);
        Ok(())
    }

    /// Asks the shared connection's master to forward a port, or stop.
    async fn control(&self, operation: &str, forward: &LocalForward) -> Result<()> {
        let control_path = self
            .control_path
            .as_ref()
            .context("there's no shared SSH connection to forward it through")?;
        let mut command = tokio::process::Command::new(&self.program);
        child_process::without_window(&mut command);
        command
            .arg("-o")
            .arg(format!("ControlPath={}", control_path.display()))
            .args(["-O", operation, "-L", &forward.specification()]);
        self.destination(&mut command);
        let output = child_process::output(
            command
                .env("SSH_ASKPASS_REQUIRE", "never")
                .kill_on_drop(true),
        );
        let output = tokio::time::timeout(COMMAND_TIMEOUT, output)
            .await
            .map_err(|_| anyhow!("ssh {} didn't answer in time", self.target))?
            .with_context(|| format!("running {}", self.program.display()))?;
        if !output.status.success() {
            bail!("{}", failure_message(&output.status, &output.stderr));
        }
        Ok(())
    }
}

/// Whether the master couldn't listen on the port here.
fn is_port_in_use(error: &anyhow::Error) -> bool {
    format!("{error}").contains("Port forwarding failed")
}

/// Whether the `ssh -N -L` with this pid listens on the forward's port here yet. On Windows,
/// from the table of listening sockets, so nothing connects through to the machine
/// (`listeners`).
#[cfg(windows)]
async fn listens(pid: Option<u32>, forward: &LocalForward) -> Result<bool> {
    let Some(pid) = pid else {
        return Ok(false);
    };
    listeners::listens(pid, forward.port).context("reading the listening ports")
}

/// Elsewhere this runs only when there's no shared master to forward through, and connecting
/// is how it's told: the connection reaches the machine's port too.
#[cfg(not(windows))]
async fn listens(_pid: Option<u32>, forward: &LocalForward) -> Result<bool> {
    let address = if forward.host.contains(':') {
        format!("[{}]:{}", forward.host, forward.port)
    } else {
        format!("{}:{}", forward.host, forward.port)
    };
    Ok(tokio::net::TcpStream::connect(&address).await.is_ok())
}
