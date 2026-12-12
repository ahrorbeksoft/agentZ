//! macOS: a launch agent running the launcher (t3code's `renderBootServicePlist` and
//! `launchdManager`), from login with `KeepAlive`. It has the label of the login item of
//! before, which it replaces. A launch agent runs from login, not boot: a Mac nobody logs in
//! to needs automatic login. A launch daemon would run from boot, but as root, outside the
//! user's keychain and logins.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentz_protocol::server_status::{Problem, ServiceStatus};
use anyhow::{Result, bail};
use util::ResultExt as _;

use super::{ServiceDefinition, remove_file, run, write_file};

pub(super) const LABEL: &str = "dev.agentz.server";
/// How long a stopping launch agent gets to unload before starting it again gives up.
const UNLOAD_TIMEOUT: Duration = Duration::from_secs(90);

pub(super) fn file(definition: &ServiceDefinition) -> Result<PathBuf> {
    Ok(util::paths::home_dir()
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{}.plist", definition.name)))
}

/// The launch agent. `AbandonProcessGroup` keeps launchd from killing what the launcher
/// started when it exits: a server that handed off runs in its own process group, as do its
/// agents and terminals, and the launcher stops the server itself.
pub(super) fn render(definition: &ServiceDefinition) -> String {
    let environment = definition
        .data_dir
        .as_ref()
        .map(|data_dir| {
            format!(
                "\t<key>EnvironmentVariables</key>\n\t<dict>\n\t\t<key>{}</key>\n\t\t<string>{}</string>\n\t</dict>\n",
                super::DATA_DIR_ENV_VAR,
                xml_escape(&data_dir.to_string_lossy())
            )
        })
        .unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{label}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
		<string>service</string>
		<string>run</string>
	</array>
{environment}	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ThrottleInterval</key>
	<integer>5</integer>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>AbandonProcessGroup</key>
	<true/>
	<key>StandardOutPath</key>
	<string>{log}</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#,
        label = xml_escape(&definition.name),
        program = xml_escape(&definition.program.to_string_lossy()),
        log = xml_escape(&definition.log.to_string_lossy()),
    )
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn domain() -> String {
    // SAFETY: getuid can't fail.
    format!("gui/{}", unsafe { libc::getuid() })
}

fn target(definition: &ServiceDefinition) -> String {
    format!("{}/{}", domain(), definition.name)
}

/// What `launchctl print` says of the job, or `None` while it isn't loaded.
async fn print(definition: &ServiceDefinition) -> Option<String> {
    run("launchctl", &["print", &target(definition)]).await.ok()
}

async fn bootstrap(file: &Path) -> Result<()> {
    run(
        "launchctl",
        &["bootstrap", &domain(), &file.to_string_lossy()],
    )
    .await?;
    Ok(())
}

pub(super) async fn install(definition: &ServiceDefinition) -> Result<Vec<Problem>> {
    let file = file(definition)?;
    write_file(&file, &render(definition))?;
    if print(definition).await.is_some() {
        if super::running_launcher(paths::data_dir()).is_some() {
            // Unloading it would stop the server; the new file applies from the next login or
            // `service restart`.
            return Ok(Vec::new());
        }
        // The login item of before, which ran `agentz-server start` once and isn't running:
        // nothing stops with it.
        run("launchctl", &["bootout", &target(definition)])
            .await
            .log_err();
        wait_until_unloaded(definition).await?;
    }
    // A `launchctl disable` left from before refuses the bootstrap.
    run("launchctl", &["enable", &target(definition)])
        .await
        .log_err();
    bootstrap(&file).await?;
    Ok(Vec::new())
}

pub(super) async fn uninstall(definition: &ServiceDefinition) -> Result<()> {
    if print(definition).await.is_some() {
        run("launchctl", &["bootout", &target(definition)])
            .await
            .log_err();
    }
    remove_file(&file(definition)?)
}

pub(super) async fn start(definition: &ServiceDefinition) -> Result<()> {
    if print(definition).await.is_some() {
        // Starts it if it isn't running; one that is keeps running.
        run("launchctl", &["kickstart", &target(definition)]).await?;
    } else {
        bootstrap(&file(definition)?).await?;
    }
    Ok(())
}

/// Unloads the job, which signals the launcher to stop the server. It's loaded again by
/// `start` or the next login.
pub(super) async fn stop(definition: &ServiceDefinition) -> Result<()> {
    if print(definition).await.is_some() {
        run("launchctl", &["bootout", &target(definition)]).await?;
        wait_until_unloaded(definition).await?;
    }
    Ok(())
}

pub(super) async fn restart(definition: &ServiceDefinition) -> Result<()> {
    stop(definition).await?;
    bootstrap(&file(definition)?).await
}

/// Bootstrapping a job that's still unloading fails, so this waits for it to be gone.
async fn wait_until_unloaded(definition: &ServiceDefinition) -> Result<()> {
    let deadline = Instant::now() + UNLOAD_TIMEOUT;
    while print(definition).await.is_some() {
        if Instant::now() >= deadline {
            bail!("{} didn't stop", definition.name);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(())
}

pub(super) async fn read_status(definition: &ServiceDefinition, status: &mut ServiceStatus) {
    status.active = print(definition)
        .await
        .is_some_and(|printed| printed.lines().any(|line| line.trim() == "state = running"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(data_dir: Option<&str>) -> ServiceDefinition {
        ServiceDefinition {
            name: match data_dir {
                Some(_) => "dev.agentz.server.tmp-a-b".into(),
                None => LABEL.into(),
            },
            program: PathBuf::from("/Applications/agentZ & Co.app/Contents/MacOS/agentz-server"),
            data_dir: data_dir.map(PathBuf::from),
            log: PathBuf::from("/Users/me/Library/Application Support/agentZ/logs/server.log"),
        }
    }

    #[test]
    fn the_launch_agent_keeps_the_launcher_running() {
        let plist = render(&definition(None));
        assert!(plist.contains("\t<key>Label</key>\n\t<string>dev.agentz.server</string>\n"));
        assert!(plist.contains(
            "\t\t<string>/Applications/agentZ &amp; Co.app/Contents/MacOS/agentz-server</string>\n\t\t<string>service</string>\n\t\t<string>run</string>\n\t</array>\n\t<key>RunAtLoad</key>"
        ));
        assert!(plist.contains("<key>KeepAlive</key>\n\t<true/>"));
        assert!(plist.contains("<key>ThrottleInterval</key>\n\t<integer>5</integer>"));
        assert!(plist.contains("<key>ProcessType</key>\n\t<string>Interactive</string>"));
        assert!(plist.contains("<key>AbandonProcessGroup</key>\n\t<true/>"));
        assert!(plist.contains(
            "<key>StandardOutPath</key>\n\t<string>/Users/me/Library/Application Support/agentZ/logs/server.log</string>"
        ));
        assert!(!plist.contains("AGENTZ_DATA_DIR"));
    }

    #[test]
    fn a_scratch_data_directory_names_itself() {
        let plist = render(&definition(Some("/tmp/a&b")));
        assert!(plist.contains("<string>dev.agentz.server.tmp-a-b</string>"));
        assert!(plist.contains(
            "\t<key>EnvironmentVariables</key>\n\t<dict>\n\t\t<key>AGENTZ_DATA_DIR</key>\n\t\t<string>/tmp/a&amp;b</string>\n\t</dict>\n\t<key>RunAtLoad</key>"
        ));
    }

    #[test]
    #[cfg(target_os = "macos")]
    #[allow(
        clippy::disallowed_methods,
        reason = "a test, with nothing else to block"
    )]
    fn the_launch_agent_is_a_valid_property_list() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("agent.plist");
        std::fs::write(&path, render(&definition(Some("/tmp/a&b")))).expect("writes");
        let output = std::process::Command::new("/usr/bin/plutil")
            .arg("-lint")
            .arg(&path)
            .output()
            .expect("runs plutil");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}
