//! Linux: a systemd user unit running the launcher (t3code's `renderBootServiceUnit` and
//! `systemdManager`), started at boot once lingering is on, so the server runs with nobody
//! logged in.

use std::path::PathBuf;

use agentz_protocol::server_status::{Problem, ServiceStatus};
use anyhow::Result;
use util::ResultExt as _;

use super::{ServiceDefinition, linger_problem, remove_file, run, write_file};

pub(crate) const UNIT: &str = "agentz-server";

pub(super) fn file(definition: &ServiceDefinition) -> Result<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|config| config.is_absolute())
        .unwrap_or_else(|| util::paths::home_dir().join(".config"));
    Ok(config
        .join("systemd")
        .join("user")
        .join(unit_file(definition)))
}

fn unit_file(definition: &ServiceDefinition) -> String {
    format!("{}.service", definition.name)
}

/// The unit. `KillMode=mixed` sends the stop's SIGTERM to the launcher alone, which stops the
/// server itself; what's left of the unit once it has ended (agents, terminals) is killed. A
/// program the user opened isn't in it ([`crate::detached`]).
/// A server that hands off starts the next one in the same unit, so systemd keeps them all.
pub(super) fn render(definition: &ServiceDefinition) -> String {
    let environment = definition
        .data_dir
        .as_ref()
        .map(|data_dir| {
            format!(
                "Environment={}\n",
                quote(&format!(
                    "{}={}",
                    super::DATA_DIR_ENV_VAR,
                    data_dir.to_string_lossy()
                ))
            )
        })
        .unwrap_or_default();
    format!(
        "[Unit]
Description=agentZ server
StartLimitIntervalSec=300
StartLimitBurst=5

[Service]
Type=simple
ExecStart={program} service run
{environment}Restart=always
RestartSec=5
# The launcher marks an asked-for stop before it signals the server; what's left
# of the rest (agents, terminals) once it has ended is killed.
KillMode=mixed

[Install]
WantedBy=default.target
",
        program = quote(&definition.program.to_string_lossy()),
    )
}

/// A value quoted as systemd reads `ExecStart=` and `Environment=`: in double quotes, with
/// quotes and backslashes escaped, `%` doubled so it isn't a specifier, and `$` doubled so it
/// isn't a variable.
fn quote(value: &str) -> String {
    let mut quoted = String::from("\"");
    for character in value.chars() {
        match character {
            '"' | '\\' => {
                quoted.push('\\');
                quoted.push(character);
            }
            '%' => quoted.push_str("%%"),
            '$' => quoted.push_str("$$"),
            _ => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

fn systemctl_arguments<'a>(arguments: &[&'a str]) -> Vec<&'a str> {
    let mut all = vec!["--user"];
    all.extend_from_slice(arguments);
    all
}

async fn systemctl(arguments: &[&str]) -> Result<String> {
    run("systemctl", &systemctl_arguments(arguments)).await
}

/// What a `systemctl --user` query printed, whatever its exit code (`is-enabled` exits 1 for a
/// disabled unit); `None` when it couldn't run.
async fn query(arguments: &[&str]) -> Option<String> {
    let output = child_process::output(
        tokio::process::Command::new("systemctl").args(systemctl_arguments(arguments)),
    )
    .await
    .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub(super) async fn install(definition: &ServiceDefinition) -> Result<Vec<Problem>> {
    let unit = unit_file(definition);
    write_file(&file(definition)?, &render(definition))?;
    systemctl(&["daemon-reload"]).await?;
    // Once StartLimitBurst trips, systemd refuses every start until it's cleared.
    systemctl(&["reset-failed", &unit]).await.ok();
    systemctl(&["enable", "--now", &unit]).await?;
    match linger().await {
        Some(false) => {
            // Allowed for one's own user on most systems; otherwise it needs `sudo`.
            let enabled = run("loginctl", &["enable-linger", "--no-ask-password"])
                .await
                .log_err()
                .is_some();
            if enabled && linger().await == Some(true) {
                Ok(Vec::new())
            } else {
                Ok(vec![linger_problem()])
            }
        }
        _ => Ok(Vec::new()),
    }
}

/// Whether logind runs this user's manager with nobody logged in; `None` when it can't tell.
async fn linger() -> Option<bool> {
    // SAFETY: getuid can't fail.
    let uid = unsafe { libc::getuid() }.to_string();
    let output = match run(
        "loginctl",
        &["show-user", &uid, "--property=Linger", "--value"],
    )
    .await
    {
        Ok(output) => output,
        // logind knows only users with a session or lingering, so it can't show one who
        // has neither, such as a service account whose manager was started by hand.
        Err(error) if error.to_string().contains("not logged in or lingering") => {
            return Some(false);
        }
        Err(_) => return None,
    };
    match output.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

pub(super) async fn uninstall(definition: &ServiceDefinition) -> Result<()> {
    let unit = unit_file(definition);
    systemctl(&["disable", "--now", &unit]).await.log_err();
    remove_file(&file(definition)?)?;
    systemctl(&["daemon-reload"]).await?;
    Ok(())
}

pub(super) async fn start(definition: &ServiceDefinition) -> Result<()> {
    let unit = unit_file(definition);
    systemctl(&["reset-failed", &unit]).await.ok();
    systemctl(&["start", &unit]).await?;
    Ok(())
}

pub(super) async fn stop(definition: &ServiceDefinition) -> Result<()> {
    systemctl(&["stop", &unit_file(definition)]).await?;
    Ok(())
}

pub(super) async fn restart(definition: &ServiceDefinition) -> Result<()> {
    let unit = unit_file(definition);
    systemctl(&["reset-failed", &unit]).await.ok();
    systemctl(&["restart", &unit]).await?;
    Ok(())
}

pub(super) async fn read_status(definition: &ServiceDefinition, status: &mut ServiceStatus) {
    let unit = unit_file(definition);
    status.enabled = query(&["is-enabled", &unit])
        .await
        .map(|state| state == "enabled");
    status.active = query(&["is-active", &unit]).await.as_deref() == Some("active");
    status.linger = linger().await;
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_unit_runs_the_launcher() {
        let definition = ServiceDefinition::for_data_dir(
            PathBuf::from("/home/me/.agentz/server/agentz-server"),
            None,
            PathBuf::from("/home/me/.agentz/logs/server.log"),
        );
        assert_eq!(
            render(&definition),
            "[Unit]
Description=agentZ server
StartLimitIntervalSec=300
StartLimitBurst=5

[Service]
Type=simple
ExecStart=\"/home/me/.agentz/server/agentz-server\" service run
Restart=always
RestartSec=5
# The launcher marks an asked-for stop before it signals the server; what's left
# of the rest (agents, terminals) once it has ended is killed.
KillMode=mixed

[Install]
WantedBy=default.target
"
        );
    }

    #[test]
    fn a_scratch_data_directory_names_itself() {
        let definition = ServiceDefinition {
            name: "agentz-server-tmp-az-1".into(),
            program: PathBuf::from("/opt/a b/50%$x\"/agentz-server"),
            data_dir: Some(PathBuf::from("/tmp/az 1")),
            log: PathBuf::from("/tmp/az 1/logs/server.log"),
        };
        let unit = render(&definition);
        assert!(unit.contains(
            "ExecStart=\"/opt/a b/50%%$$x\\\"/agentz-server\" service run\n\
             Environment=\"AGENTZ_DATA_DIR=/tmp/az 1\"\nRestart=always\n"
        ));
        assert!(
            file(&definition)
                .expect("a path")
                .ends_with(Path::new("systemd/user/agentz-server-tmp-az-1.service"))
        );
    }
}
