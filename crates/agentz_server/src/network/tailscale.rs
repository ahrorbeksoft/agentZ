//! Tailscale here (round topics 3 C and 6 A), through its CLI
//! ([`agentz_client::tailscale`]): `tailscale status` read every 30 seconds while network
//! access is on or Sharing shows it, for the tailnet address the listener takes and what
//! Sharing says; `tailscale whois` for who comes in over the tailnet, let in with no code when
//! it's this machine's own Tailscale user; and `tailscale serve` turned on for browsers with
//! the Browsers switch, and off with it.

use std::net::IpAddr;
use std::time::Duration;

use agentz_client::tailscale::{Status, Tailscale};
use agentz_protocol::network::{DeviceId, DeviceKind, TailscaleState as State, TailscaleStatus};

use super::{Network, now, save_settings};

/// How often Tailscale is read again while it matters.
const REFRESH_INTERVAL: Duration = Duration::from_secs(30);

/// What the server knows of Tailscale here.
#[derive(Default)]
pub(super) struct TailscaleState {
    installed: bool,
    /// The last `tailscale status`; `None` when it failed, as when the daemon is stopped.
    status: Option<Status>,
    /// Whether this server process has synced `tailscale serve` to its current port yet.
    /// Not saved on disk, so a fresh process heals any stale `tailscale serve` target.
    serve_synced: bool,
    /// Why `tailscale serve` couldn't be turned on or off.
    serve_error: Option<String>,
}

impl TailscaleState {
    /// This machine's tailnet IPv4 address, while Tailscale runs.
    pub(super) fn address(&self) -> Option<IpAddr> {
        self.status.as_ref()?.address()
    }

    /// What Sharing shows, with where `tailscale serve` serves browsers while it does.
    pub(super) fn status(&self, served: Option<u16>) -> TailscaleStatus {
        let Some(status) = &self.status else {
            return TailscaleStatus {
                state: if self.installed {
                    State::Stopped
                } else {
                    State::NotInstalled
                },
                serve_error: self.serve_error.clone(),
                ..TailscaleStatus::default()
            };
        };
        let state = if status.is_running() {
            State::Running
        } else if status.needs_login() {
            State::SignedOut
        } else {
            State::Stopped
        };
        let dns_name = status
            .this_node
            .as_ref()
            .map(|node| node.dns_name.clone())
            .filter(|name| !name.is_empty());
        TailscaleStatus {
            state,
            login: status.login.clone(),
            serve_url: dns_name
                .as_ref()
                .filter(|_| served.is_some() && state == State::Running)
                .map(|name| format!("https://{name}")),
            dns_name,
            address: status.address().map(|address| address.to_string()),
            magic_dns: status.magic_dns,
            https: status.https,
            serve_error: self.serve_error.clone(),
        }
    }
}

impl Network {
    pub(super) fn tailscale_cli(&self) -> Option<Tailscale> {
        self.inner.tailscale_cli.lock().clone()
    }

    /// Reads `tailscale status` again; whether anything the listeners or Sharing take from it
    /// changed.
    pub(crate) async fn refresh_tailscale(&self) -> bool {
        let cli = self.tailscale_cli();
        let status = match &cli {
            Some(cli) => match cli.status().await {
                Ok(status) => Some(status),
                Err(error) => {
                    log::debug!("tailscale status: {error:#}");
                    None
                }
            },
            None => None,
        };
        let mut state = self.inner.state.lock();
        let served = state.settings.served;
        let before = (state.tailscale.status(served), state.tailscale.address());
        state.tailscale.installed = cli.is_some();
        state.tailscale.status = status;
        let after = (state.tailscale.status(served), state.tailscale.address());
        let changed = before != after;
        if changed {
            state.changed = true;
        }
        changed
    }

    /// Reads Tailscale every [`REFRESH_INTERVAL`] while network access is on or Sharing
    /// shows it, and listens and serves anew when it changed (it started, or its address
    /// moved), until the server stops.
    pub(super) async fn keep_up_with_tailscale(&self) {
        loop {
            tokio::time::sleep(REFRESH_INTERVAL).await;
            if self.server().is_none() {
                return;
            }
            let matters = {
                let state = self.inner.state.lock();
                state.settings.switches.is_on() || !state.watchers.is_empty()
            };
            if matters && self.refresh_tailscale().await {
                self.apply(false).await;
            } else if self.settings().https_exit {
                // The exit listens on this network's addresses, which may have changed.
                self.apply_exit(false).await;
            }
        }
    }

    /// Turns `tailscale serve` on for the listener's port while Browsers is on and Tailscale
    /// runs with HTTPS certificates, and off once Browsers is switched off.
    pub(super) async fn sync_serve(&self) {
        let Some(cli) = self.tailscale_cli() else {
            return;
        };
        let port = self.port();
        let (browsers, served, serve_synced, can_serve) = {
            let state = self.inner.state.lock();
            let can_serve = state
                .tailscale
                .status
                .as_ref()
                .is_some_and(|status| status.is_running() && status.https && status.magic_dns);
            (
                state.settings.switches.browsers,
                state.settings.served,
                state.tailscale.serve_synced,
                can_serve,
            )
        };
        let (result, served) = match (browsers, port) {
            (true, Some(port)) if can_serve && (served != Some(port) || !serve_synced) => {
                log::info!("turning on tailscale serve for port {port}");
                (cli.serve_on(port).await, Some(port))
            }
            (false, _) if served.is_some() => {
                log::info!("turning off tailscale serve");
                (cli.serve_off().await, None)
            }
            _ => return,
        };
        let mut state = self.inner.state.lock();
        state.changed = true;
        match result {
            Ok(()) => {
                state.tailscale.serve_error = None;
                state.tailscale.serve_synced = served.is_some();
                state.settings.served = served;
                if let Err(error) = save_settings(&self.inner.folder, &state.settings) {
                    log::error!("{error:#}");
                }
            }
            Err(error) => {
                log::warn!("tailscale serve failed: {error:#}");
                state.tailscale.serve_error = Some(format!("{error:#}"));
            }
        }
    }

    /// Lets a device in over the tailnet with no code, given a token, when it's the same
    /// Tailscale user as this machine's and Trust my Tailscale account is on: `login` is the
    /// one `tailscale serve` named, else `tailscale whois` is asked about `peer`.
    pub(super) async fn admit_tailnet(
        &self,
        peer: IpAddr,
        login: Option<String>,
        name: String,
        kind: DeviceKind,
    ) -> Result<(DeviceId, Option<String>), String> {
        let (trusts, own) = {
            let state = self.inner.state.lock();
            (
                state.settings.switches.trust_tailscale,
                state.tailscale.status.clone(),
            )
        };
        if !trusts {
            return Err("This machine lets devices in over Tailscale with a code only.".into());
        }
        let Some(own) = own.filter(Status::is_running) else {
            return Err("Tailscale isn't running on this machine.".into());
        };
        let same_user = match login {
            Some(login) => {
                own.login
                    .as_deref()
                    .is_some_and(|own| own.eq_ignore_ascii_case(&login))
                    && login != "tagged-devices"
            }
            None => {
                let Some(cli) = self.tailscale_cli() else {
                    return Err("Tailscale isn't running on this machine.".into());
                };
                let whois = cli
                    .whois(peer)
                    .await
                    .map_err(|error| format!("Tailscale doesn't know {peer}: {error:#}"))?;
                if !own.same_user(&whois) {
                    log::warn!(
                        "{} ({}) isn't this machine's Tailscale user",
                        whois.node,
                        whois.login
                    );
                    return Err(format!(
                        "{} isn't this machine's Tailscale account. Pair with a code.",
                        whois.login
                    ));
                }
                true
            }
        };
        if !same_user {
            return Err("That isn't this machine's Tailscale account. Pair with a code.".into());
        }
        let (device, token) = self
            .inner
            .state
            .lock()
            .devices
            .add(&name, kind, now())
            .map_err(|error| format!("{error:#}"))?;
        log::info!(
            "let in {} ({}) as this machine's Tailscale user",
            device.name,
            kind.label()
        );
        self.poke();
        Ok((device.id, Some(token)))
    }
}
