//! Carrying out a restart the server stopped for, to update a server that can't hand off
//! ([`agentz_server::restart_update`], round topic 8 A in `design/windows/`): with this
//! server's socket let go of, it starts the new binary as `start` does and waits for it to
//! listen. One that doesn't is stopped, the binary before is put back
//! ([`agentz_server::previous_binary`]) and started, and the clients hear why.

use std::path::Path;
use std::time::Duration;

use agentz_server::previous_binary;
use agentz_server::restart_update::{Restart, RestartAnswer};
use anyhow::{Context as _, Result, bail};

/// How long the new server has to listen. It binds its socket before it reads its state, so
/// this is only slow when something is wrong.
const LISTEN_TIMEOUT: Duration = Duration::from_secs(30);
/// The answers go out on the clients' connections, which end with this process.
const ANSWER_GRACE: Duration = Duration::from_millis(300);

/// Starts the new server in this one's place and tells the clients that asked how it went.
pub(crate) async fn carry_out(restart: Restart, socket: &Path) {
    let executable = restart.executable.clone();
    let own = restart.own.clone();
    let socket = socket.to_path_buf();
    let answer = tokio::task::spawn_blocking(move || start_in_place(&executable, &own, &socket))
        .await
        .unwrap_or_else(|error| RestartAnswer::Failed(format!("restarting failed: {error}")));
    match &answer {
        RestartAnswer::Failed(reason) => log::error!("{reason}"),
        _ => log::info!("restarted to update"),
    }
    restart.answer(answer);
    tokio::time::sleep(ANSWER_GRACE).await;
}

/// Starts `executable`; when it doesn't listen, puts the binary before back at `own` (the
/// path it was installed over) and starts that.
fn start_in_place(executable: &Path, own: &Path, socket: &Path) -> RestartAnswer {
    let error = match start_server(executable, socket) {
        Ok(pid) => {
            log::info!("{} listens as pid {pid}", executable.display());
            return RestartAnswer::Restarted;
        }
        Err(error) => error,
    };
    log::error!("the new server didn't start: {error:#}");
    // A binary the client named left the server's own in place.
    let put_back = if executable == own {
        previous_binary::put_back(own)
    } else {
        Ok(true)
    };
    let reason = format!("the new server didn't start: {error:#}");
    match put_back {
        Ok(true) => match start_server(own, socket) {
            Ok(pid) => RestartAnswer::Failed(format!(
                "{reason}. The binary before is back at {} and runs as pid {pid}, continuing \
                 the turns",
                own.display()
            )),
            Err(again) => RestartAnswer::Failed(format!(
                "{reason}. The binary before, put back at {}, didn't start either: {again:#}",
                own.display()
            )),
        },
        Ok(false) => RestartAnswer::Failed(format!(
            "{reason}. There's no binary before it to put back, so no server runs; \
             `agentz-server start` starts the one at {}",
            own.display()
        )),
        Err(put_back) => RestartAnswer::Failed(format!(
            "{reason}. Putting the binary before back failed, so no server runs: {put_back:#}"
        )),
    }
}

/// Starts `executable run` detached, as `start` does, and returns the pid that listens on the
/// socket. One that exits or doesn't listen in time is stopped.
#[allow(
    clippy::disallowed_methods,
    reason = "runs on a blocking thread, polling the child it started"
)]
fn start_server(executable: &Path, socket: &Path) -> Result<u32> {
    let mut child = crate::spawn_server(executable)?;
    let listening = crate::wait_for_socket(socket, LISTEN_TIMEOUT, || {
        match child.try_wait().context("waiting for the new server")? {
            Some(status) => bail!(
                "it exited ({status}); see {}",
                paths::server_log_file().display()
            ),
            None => Ok(()),
        }
    });
    if let Err(error) = listening {
        // Ended, so its binary can be replaced (Windows keeps a running one's file).
        child.kill().ok();
        child.wait().ok();
        return Err(error);
    }
    // The pid file names the server that listens, which may be one the app started
    // meanwhile.
    let pid = std::fs::read_to_string(paths::server_pid_file())
        .ok()
        .and_then(|pid| pid.trim().parse().ok())
        .unwrap_or(child.id());
    Ok(pid)
}
