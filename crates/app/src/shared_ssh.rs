//! Ends the app's shared SSH connections as it quits
//! (`agentz_client::ssh::end_shared_connection_commands`): otherwise each master stays up ten
//! minutes, and macOS shows agentZ in the Dock as "Running in Background" until it ends. Where there are none (Windows), it stops the
//! ssh of each forward.

use std::process::Stdio;

use gpui::App;

pub(crate) fn init(cx: &mut App) {
    cx.on_app_quit(|_| async {
        agentz_client::ssh::stop_own_connections();
        let ending = agentz_client::ssh::end_shared_connection_commands()
            .into_iter()
            .map(|command| async move {
                let mut command = smol::process::Command::from(command);
                command
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                if let Err(error) = command.status().await {
                    log::warn!("ending a shared SSH connection: {error}");
                }
            });
        futures::future::join_all(ending).await;
    })
    .detach();
}
