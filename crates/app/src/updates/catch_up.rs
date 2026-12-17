//! The app catching up with its own machine's server, updated from elsewhere (the web app,
//! another machine's Update, or `agentz-server update --latest`): the server installed this
//! machine's app with its own update (`agentz_server`'s `self_update/machine_app.rs`), so the
//! app installed where this one runs is that version now. When the server speaks a newer
//! protocol, it refuses this app, which is of no use until it runs the new one: it relaunches
//! into it at once, as Restart to Update does, carrying what's typed in its composers. When
//! the protocols still match, Update in the title bar offers the restart.

use std::path::PathBuf;

use gpui::{Context, Entity, Subscription};

use super::{AppUpdate, Updates};
use crate::server_client::{ServerClient, VERSION};

/// What the app does about its server running a newer version.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CatchUp {
    Nothing,
    /// The protocols match: Update offers the restart into this version.
    OfferRestart(String),
    /// The server refuses this app: it relaunches into this version.
    Relaunch(String),
}

/// How This Mac's server stands, as its client last heard.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LocalServer {
    pub(crate) version: String,
    /// It refused this app for speaking a newer protocol.
    pub(crate) refuses: bool,
}

/// What to do about `server`, the app installed in this one's place being `installed`.
/// Nothing unless the server is newer than this app and the installed app is that version:
/// an app that doesn't update itself, or wasn't updated with the server, waits for its own
/// update check.
pub(crate) fn decide(running: &str, server: &LocalServer, installed: Option<&str>) -> CatchUp {
    let version = server.version.trim_start_matches('v');
    if !releases::is_newer(version, running) || installed != Some(version) {
        return CatchUp::Nothing;
    }
    if server.refuses {
        CatchUp::Relaunch(version.to_string())
    } else {
        CatchUp::OfferRestart(version.to_string())
    }
}

fn local_server(client: &ServerClient) -> Option<LocalServer> {
    if let Some(version) = client.newer_server() {
        return Some(LocalServer {
            version: version.to_string(),
            refuses: true,
        });
    }
    client
        .is_online()
        .then(|| client.server_version())
        .flatten()
        .map(|version| LocalServer {
            version: version.to_string(),
            refuses: false,
        })
}

impl Updates {
    /// Follows This Mac's server, to catch up when it moves past this app.
    pub(crate) fn watch_local_server(
        &mut self,
        client: &Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        let subscription = cx.observe(client, |this, client, cx| {
            this.local_server_changed(&client, cx);
        });
        self.local_server_changed(client, cx);
        subscription
    }

    fn local_server_changed(&mut self, client: &Entity<ServerClient>, cx: &mut Context<Self>) {
        let Some(server) = local_server(client.read(cx)) else {
            return;
        };
        if self.caught_up_with.as_ref() == Some(&server)
            || !releases::is_newer(&server.version, VERSION)
        {
            return;
        }
        let Ok(app) = self.installed_app.clone() else {
            return;
        };
        if self.catch_up_task.is_some() {
            return;
        }
        let installed = self.read_installed_version(app);
        self.catch_up_task = Some(cx.spawn(async move |this, cx| {
            let installed = installed.await;
            this.update(cx, |this, cx| {
                // This is that task, done but for this: detached, not dropped mid-run.
                if let Some(task) = this.catch_up_task.take() {
                    task.detach();
                }
                let decision = decide(VERSION, &server, installed.as_deref());
                // Not yet when the app isn't that version: a server that moved by a hand-off
                // installs it as it starts, and the client's next retry looks again.
                if decision != CatchUp::Nothing {
                    this.caught_up_with = Some(server);
                }
                this.catch_up(decision, cx);
            })
            .ok();
        }));
    }

    fn read_installed_version(
        &self,
        app: PathBuf,
    ) -> impl Future<Output = Option<String>> + 'static {
        #[cfg(test)]
        {
            drop(app);
            let version = self.installed_version_for_test.clone();
            async move { version }
        }
        #[cfg(not(test))]
        {
            let read =
                super::install::on_runtime(
                    async move { super::install::installed_version(&app).await },
                );
            async move {
                match read.await {
                    Ok(Ok(version)) => Some(version),
                    Ok(Err(error)) => {
                        log::warn!("reading the installed app's version: {error:#}");
                        None
                    }
                    Err(error) => {
                        log::warn!("reading the installed app's version stopped: {error}");
                        None
                    }
                }
            }
        }
    }

    fn catch_up(&mut self, decision: CatchUp, cx: &mut Context<Self>) {
        match decision {
            CatchUp::Nothing => {}
            CatchUp::OfferRestart(version) => {
                if self.is_busy_downloading() || self.ready_version() == Some(&version) {
                    return;
                }
                log::info!("this machine's server and app moved to agentZ {version}");
                self.app = AppUpdate::Ready { version };
                cx.notify();
            }
            CatchUp::Relaunch(version) => {
                log::info!(
                    "this machine's server moved to agentZ {version}, which refuses this app; \
                     relaunching into it"
                );
                self.app = AppUpdate::Ready { version };
                self.restart(cx);
            }
        }
    }

    fn is_busy_downloading(&self) -> bool {
        matches!(
            self.app,
            AppUpdate::Downloading { .. } | AppUpdate::Installing { .. }
        )
    }

    #[cfg(test)]
    pub(crate) fn set_installed_for_test(&mut self, app: PathBuf, version: &str) {
        self.installed_app = Ok(app);
        self.installed_version_for_test = Some(version.to_string());
    }
}
