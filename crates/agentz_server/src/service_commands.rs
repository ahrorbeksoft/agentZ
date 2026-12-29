//! `agentz-server service install|uninstall|restart|status|run` and `agentz-server uninstall`
//! (t3code's `t3 service`): the boot service from a shell, for a machine with no app.

use std::path::Path;

use agentz_protocol::server_status::{Problem, ServiceManager, ServiceStatus};
use agentz_server::service::{self, ServiceDefinition};
use anyhow::{Context as _, Result};
use clap::Subcommand;
use util::ResultExt as _;

use crate::block_on;

/// Where the install script and the app's SSH upload put the server, whatever the data
/// directory.
const INSTALL_DIRECTORY: &str = ".agentz/server";

#[derive(Subcommand)]
pub(crate) enum ServiceCommand {
    /// Installs the service and starts it now: a systemd user unit with lingering on Linux, a
    /// launch agent on macOS. A server that's running is kept, not restarted.
    Install,
    /// Stops the service, and the server with it, and removes it.
    Uninstall,
    /// Stops the service and the server and starts them again, picking up a new launcher.
    Restart,
    /// Shows whether the service is installed and running, and its problems.
    Status {
        /// Prints it as JSON.
        #[arg(long)]
        json: bool,
    },
    /// What the service manager runs: starts the server, follows it as it hands off to a new
    /// one, and starts it again if it exits otherwise.
    Run,
}

pub(crate) fn run(command: ServiceCommand) -> Result<()> {
    // Loaded by the app's helper, the launch agent isn't listed as the app's (`helper_app`).
    #[cfg(target_os = "macos")]
    if let Some(arguments) = match command {
        ServiceCommand::Install => Some(["service", "install"]),
        ServiceCommand::Restart => Some(["service", "restart"]),
        _ => None,
    } && let Some(helper) = crate::helper_app::helper_to_run_in()
    {
        match crate::helper_app::run_in(&helper, &arguments) {
            Ok(0) => return Ok(()),
            // It said why.
            Ok(code) => std::process::exit(code),
            Err(error) => log::warn!(
                "couldn't run this in {}, so it runs here: {error:#}",
                helper.display()
            ),
        }
    }
    let definition = ServiceDefinition::current()?;
    match command {
        ServiceCommand::Run => service::launcher::run(
            definition.program,
            paths::data_dir().clone(),
            paths::server_socket(),
            paths::server_log_file(),
        ),
        ServiceCommand::Install => block_on(install(definition)),
        ServiceCommand::Uninstall => block_on(async move {
            if !service::is_installed(&definition) {
                println!("The service isn't installed.");
                return Ok(());
            }
            service::uninstall(&definition).await?;
            println!(
                "Removed the service {}; the server stopped.",
                definition.name
            );
            Ok(())
        }),
        ServiceCommand::Restart => block_on(async move {
            service::restart(&definition).await?;
            match crate::status::wait_for_server(&paths::server_socket()).await {
                Some(pid) => println!("Restarted the service; the server runs (pid {pid})."),
                None => println!(
                    "Restarted the service, but the server doesn't answer yet; see {}",
                    paths::server_log_file().display()
                ),
            }
            Ok(())
        }),
        ServiceCommand::Status { json } => block_on(async move {
            let status = service::status(&definition, paths::data_dir()).await;
            if json {
                let text = serde_json::to_string_pretty(&status).context("encoding the status")?;
                println!("{text}");
            } else {
                println!("Service:  {}", describe(&status, &definition));
                print_problems(&status.problems);
            }
            Ok(())
        }),
    }
}

async fn install(definition: ServiceDefinition) -> Result<()> {
    let problems = service::install(&definition).await?;
    let file = service::file(&definition)?;
    match service::manager() {
        Some(ServiceManager::Systemd) => println!(
            "Installed {} ({}): it starts the server at boot and again if it stops.",
            definition.name,
            file.display()
        ),
        None if cfg!(windows) => println!(
            "Installed {} ({}): it starts the server when you log in.",
            definition.name,
            file.display()
        ),
        _ => println!(
            "Installed {} ({}): it starts the server when you log in and again if it stops. A \
             Mac nobody logs in to needs automatic login.",
            definition.name,
            file.display()
        ),
    }
    print_problems(&problems);
    Ok(())
}

/// One line for the service: how it runs, or that it isn't installed.
pub(crate) fn describe(status: &ServiceStatus, definition: &ServiceDefinition) -> String {
    if !status.installed {
        return "not installed (`agentz-server service install` keeps the server running)".into();
    }
    let mut parts = vec![match status.manager {
        Some(ServiceManager::Systemd) => format!("systemd {}.service", definition.name),
        Some(ServiceManager::Launchd) => format!("launch agent {}", definition.name),
        None => definition.name.clone(),
    }];
    match status.enabled {
        Some(true) => parts.push("enabled".into()),
        Some(false) => parts.push("disabled".into()),
        None => {}
    }
    parts.push(if status.active { "running" } else { "stopped" }.into());
    match status.linger {
        Some(true) => parts.push("lingering (runs from boot)".into()),
        Some(false) => parts.push("not lingering".into()),
        None if status.manager == Some(ServiceManager::Launchd) || cfg!(windows) => {
            parts.push("runs from login".into())
        }
        None => {}
    }
    if let Some(launcher) = &status.launcher {
        parts.push(format!("launcher pid {}", launcher.pid));
    }
    parts.join(", ")
}

pub(crate) fn print_problems(problems: &[Problem]) {
    if problems.is_empty() {
        return;
    }
    println!();
    println!("Problems:");
    for problem in problems {
        println!("  {}: {}", problem.name, problem.text);
        if let Some(fix) = &problem.fix {
            println!("    Fix: {fix}");
        }
    }
}

/// Stops the server and removes the service, the installed binary and its link, keeping the
/// data directory.
pub(crate) async fn uninstall() -> Result<()> {
    let definition = ServiceDefinition::current()?;
    if service::is_installed(&definition) {
        service::uninstall(&definition).await?;
        println!("Removed the service {}.", definition.name);
    }
    crate::server_requests::stop().await?;
    let home = util::paths::home_dir();
    let install_directory = home.join(INSTALL_DIRECTORY);
    let program = install_directory.join(format!("agentz-server{}", std::env::consts::EXE_SUFFIX));
    for file in [
        program.clone(),
        install_directory.join("agentz-server.sha256"),
        agentz_server::previous_binary::previous_path(&program),
    ] {
        match remove(&file) {
            Ok(true) => println!("Removed {}", file.display()),
            Ok(false) => {}
            // Windows deletes no running program, which this one usually is.
            Err(_) if cfg!(windows) && file == program => println!(
                "Couldn't remove {}: it's running. Delete it once this command ends.",
                file.display()
            ),
            Err(error) => log::error!("{error:#}"),
        }
    }
    #[cfg(windows)]
    for name in crate::windows_conpty::runtime_file_names() {
        let file = install_directory.join(name);
        if remove(&file).log_err() == Some(true) {
            println!("Removed {}", file.display());
        }
    }
    // The link goes whatever it points to: on a Mac with the app, the app's own server, which
    // stays with the app.
    let link = home.join(".local").join("bin").join("agentz-server");
    if std::fs::symlink_metadata(&link).is_ok_and(|metadata| metadata.file_type().is_symlink())
        && remove(&link).log_err() == Some(true)
    {
        println!("Removed {}", link.display());
    }
    println!(
        "Kept agentZ's data (threads, accounts and logins) in {}; remove it to delete them.",
        paths::data_dir().display()
    );
    Ok(())
}

/// Removes a file, returning whether there was one.
fn remove(path: &Path) -> Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("removing {}", path.display())),
    }
}
