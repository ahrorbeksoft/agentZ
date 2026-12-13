//! Keep running (`design/standalone-server` topics 7 A and 9 A): a machine's boot service
//! (`agentz-server service`), which starts its server at boot or login and again if it stops.
//! It's read, installed and removed through the server binary itself, this Mac's beside the
//! app, an SSH machine's where the app uploads it, so one set up from a shell shows too.

#[cfg(not(target_family = "wasm"))]
use agentz_client::ssh::Ssh;
use agentz_protocol::server_status::{ServiceManager, ServiceStatus};
use anyhow::{Context as _, Result, bail};
#[cfg(not(target_family = "wasm"))]
use gpui::AppContext as _;
use gpui::{App, SharedString, Task};

#[cfg(not(target_family = "wasm"))]
use crate::server_client::server_binary;

#[cfg(not(target_family = "wasm"))]
/// Where the server binary is on a machine reached over SSH.
const REMOTE_SERVER: &str = "\"$HOME\"/.agentz/server/agentz-server";

/// The machine whose service it is.
#[derive(Clone, Debug, PartialEq)]
pub enum ServiceHost {
    Local,
    /// Reached with this SSH target, through its shared connection; never from a browser.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    Ssh(String),
}

/// What a Keep running switch shows.
#[derive(Default)]
pub struct KeepRunning {
    /// As last read; `None` until it's been read.
    pub status: Option<ServiceStatus>,
    /// Installing (`true`) or removing it.
    pub changing_to: Option<bool>,
    /// Why reading or changing it failed.
    pub error: Option<SharedString>,
    /// When the server started, in milliseconds since the Unix epoch.
    pub up_since: Option<u64>,
    pub task: Option<Task<()>>,
}

impl KeepRunning {
    /// Whether the switch is on: the service is installed, or being installed.
    pub fn is_on(&self) -> bool {
        self.changing_to
            .unwrap_or_else(|| self.status.as_ref().is_some_and(|status| status.installed))
    }

    /// The service's first problem and the command that fixes it, run on `machine` when it's
    /// another.
    pub fn problem(&self, machine: Option<&str>) -> Option<SharedString> {
        let problem = self.status.as_ref()?.problems.first()?;
        let fix = problem.fix.as_ref().map(|fix| match machine {
            Some(machine) => format!(" Run `{fix}` on {machine}."),
            None => format!(" Run `{fix}`."),
        });
        Some(format!("{}{}", problem.text, fix.unwrap_or_default()).into())
    }

    /// How it runs, for a service with no problems: "Running as a service · up 3 days".
    pub fn running_line(&self) -> Option<SharedString> {
        let status = self.status.as_ref()?;
        if !status.installed || !status.active || !status.problems.is_empty() {
            return None;
        }
        let up = self.up_since.and_then(|started| {
            let started = i64::try_from(started).ok()?;
            let elapsed = chrono::Utc::now().timestamp_millis() - started;
            Some(format!(" · up {}", uptime(elapsed / 1000)))
        });
        Some(format!("Running as a service{}", up.unwrap_or_default()).into())
    }
}

/// "3 days", "5 hours", "12 minutes" or "a moment".
fn uptime(seconds: i64) -> String {
    let plural = |count: i64, unit: &str| {
        if count == 1 {
            format!("1 {unit}")
        } else {
            format!("{count} {unit}s")
        }
    };
    match seconds {
        seconds if seconds >= 86_400 => plural(seconds / 86_400, "day"),
        seconds if seconds >= 3_600 => plural(seconds / 3_600, "hour"),
        seconds if seconds >= 60 => plural(seconds / 60, "minute"),
        _ => "a moment".into(),
    }
}

/// When the service starts the server, for its description: from boot with systemd, from
/// login with a launch agent.
pub fn starts_at_boot(status: Option<&ServiceStatus>) -> bool {
    match status.and_then(|status| status.manager) {
        Some(manager) => manager == ServiceManager::Systemd,
        None => cfg!(target_os = "linux"),
    }
}

/// Reads the service's state.
pub fn read(host: ServiceHost, cx: &App) -> Task<Result<ServiceStatus>> {
    spawn(cx, async move {
        let output = run(&host, "status --json").await?;
        serde_json::from_str(&output).context("reading `agentz-server service status`")
    })
}

/// Installs the service (starting it now, keeping a server that runs) or removes it (stopping
/// the server), then reads its state.
pub fn set(host: ServiceHost, enabled: bool, cx: &App) -> Task<Result<ServiceStatus>> {
    spawn(cx, async move {
        run(&host, if enabled { "install" } else { "uninstall" }).await?;
        let output = run(&host, "status --json").await?;
        serde_json::from_str(&output).context("reading `agentz-server service status`")
    })
}

#[cfg_attr(target_family = "wasm", allow(unused_variables))]
fn spawn<T: Send + 'static>(
    cx: &App,
    work: impl Future<Output = Result<T>> + Send + 'static,
) -> Task<Result<T>> {
    // Tests never run the machine's real service commands, and work finishing on another
    // runtime would break their deterministic scheduler.
    if cfg!(test) {
        drop(work);
        return Task::ready(Err(anyhow::anyhow!("there's no boot service in tests")));
    }
    // A browser runs no commands on the machine; its server's own app or
    // `agentz-server service` sets it.
    #[cfg(target_family = "wasm")]
    {
        drop(work);
        Task::ready(Err(anyhow::anyhow!(
            "Keep running is set from the machine itself (`agentz-server service install`)"
        )))
    }
    #[cfg(not(target_family = "wasm"))]
    let runtime = reqwest_client::runtime().handle().clone();
    #[cfg(not(target_family = "wasm"))]
    cx.background_spawn(async move { runtime.spawn(work).await.context("the task ended")? })
}

#[cfg(not(target_family = "wasm"))]
/// Runs `agentz-server service <arguments>` on the machine and returns what it printed.
async fn run(host: &ServiceHost, arguments: &str) -> Result<String> {
    match host {
        ServiceHost::Local => {
            let binary = server_binary()?;
            let output = child_process::output(
                child_process::without_window(&mut tokio::process::Command::new(&binary))
                    .arg("service")
                    .args(arguments.split(' ')),
            )
            .await
            .with_context(|| format!("running {}", binary.display()))?;
            if !output.status.success() {
                bail!(
                    "`agentz-server service {arguments}` failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        }
        ServiceHost::Ssh(target) => {
            Ssh::new(target)?
                .run(&format!("{REMOTE_SERVER} service {arguments}"))
                .await
        }
    }
}

#[cfg(target_family = "wasm")]
async fn run(_host: &ServiceHost, _arguments: &str) -> Result<String> {
    bail!("a browser runs no commands on the machine")
}

#[cfg(test)]
mod tests {
    use agentz_protocol::server_status::Problem;

    use super::*;

    fn status(problems: Vec<Problem>) -> ServiceStatus {
        ServiceStatus {
            manager: Some(ServiceManager::Systemd),
            installed: true,
            file: None,
            active: true,
            enabled: Some(true),
            linger: Some(problems.is_empty()),
            launcher: None,
            problems,
        }
    }

    #[test]
    fn says_how_the_service_runs_or_what_to_fix() {
        let mut keep_running = KeepRunning {
            status: Some(status(Vec::new())),
            up_since: Some(
                u64::try_from(chrono::Utc::now().timestamp_millis()).expect("after 1970")
                    - 3 * 86_400_000
                    - 60_000,
            ),
            ..KeepRunning::default()
        };
        assert!(keep_running.is_on());
        assert_eq!(
            keep_running.running_line().as_deref(),
            Some("Running as a service · up 3 days")
        );
        assert_eq!(keep_running.problem(None), None);

        keep_running.status = Some(status(vec![Problem {
            name: "linger-disabled".into(),
            text: "Lingering is off.".into(),
            fix: Some("sudo loginctl enable-linger root".into()),
        }]));
        assert_eq!(keep_running.running_line(), None);
        assert_eq!(
            keep_running.problem(Some("devbox1")).as_deref(),
            Some("Lingering is off. Run `sudo loginctl enable-linger root` on devbox1.")
        );

        keep_running.changing_to = Some(false);
        assert!(!keep_running.is_on());
    }
}
