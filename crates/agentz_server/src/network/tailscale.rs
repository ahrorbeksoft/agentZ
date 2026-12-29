//! Tailscale here (round topics 3 C and 6 A), through its CLI
//! ([`agentz_client::tailscale`]): `tailscale status` read while Sharing is open, once this
//! machine's tailnet address came, went or changed, and else every 10 minutes, for the tailnet
//! address the listener takes and what
//! Sharing says; `tailscale whois` for who comes in over the tailnet, let in with no code when
//! it's this machine's own Tailscale user; and `tailscale serve` turned on for browsers with
//! the Browsers switch, and off with it.

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use agentz_client::tailscale::{Status, Tailscale};
use agentz_protocol::network::{DeviceId, DeviceKind, TailscaleState as State, TailscaleStatus};

use super::{Network, addresses, now, save_settings};

/// How often this machine's addresses are looked at, which starts no process.
const LOOK_INTERVAL: Duration = Duration::from_secs(30);
/// How often `tailscale status` is read with nothing changed that the addresses show: HTTPS
/// certificates turned on, say, or a Tailscale with no interface of its own.
const READ_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// How old the status may be that says whose Tailscale account comes in with no code.
const TRUSTED_AGE: Duration = Duration::from_secs(60);

/// What the server knows of Tailscale here.
#[derive(Default)]
pub(super) struct TailscaleState {
    installed: bool,
    /// The last `tailscale status`; `None` when it failed, as when the daemon is stopped.
    status: Option<Status>,
    /// When it was read, and the tailnet address the interfaces had then.
    read: Option<(Instant, Option<Ipv4Addr>)>,
    /// The machine's name when this server process turned `tailscale serve` on, which goes on
    /// serving that name once the machine has another. Not saved on disk, so a fresh process
    /// heals any stale `tailscale serve` target.
    served_name: Option<String>,
    /// Why `tailscale serve` couldn't be turned on or off.
    serve_error: Option<String>,
}

impl TailscaleState {
    /// Whether to read `tailscale status` again, the interfaces having `address` now.
    fn is_due(&self, address: Option<Ipv4Addr>) -> bool {
        // The address can be there a moment before Tailscale says it runs.
        let starting = address.is_some() && self.address().is_none();
        self.read.is_none_or(|(at, before)| {
            before != address || starting || at.elapsed() >= READ_INTERVAL
        })
    }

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
        let address = addresses::tailnet();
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
        state.tailscale.read = Some((Instant::now(), address));
        let after = (state.tailscale.status(served), state.tailscale.address());
        let changed = before != after;
        if changed {
            state.changed = true;
        }
        changed
    }

    /// Looks every [`LOOK_INTERVAL`] whether Tailscale was installed, started, stopped or got
    /// another address, and listens, serves and announces anew when something changed, until
    /// the server stops.
    pub(super) async fn keep_up_with_tailscale(&self) {
        loop {
            tokio::time::sleep(LOOK_INTERVAL).await;
            if self.server().is_none() {
                return;
            }
            let installed = self.find_tailscale();
            let due = installed || {
                let address = addresses::tailnet();
                let state = self.inner.state.lock();
                // Sharing shows what it says.
                !state.watchers.is_empty() || state.tailscale.is_due(address)
            };
            if due && self.refresh_tailscale().await {
                self.apply(false).await;
                continue;
            }
            // Both name this network's addresses, which may have changed.
            if self.settings().https_exit {
                self.apply_exit(false).await;
            }
            let _applying = self.inner.applying.lock().await;
            self.sync_announcement();
        }
    }

    /// [`Self::apply`], beside what the caller goes on with: a listener's own connections, which
    /// applying may close, wait for nothing of it.
    fn apply_soon(&self) {
        let network = self.clone();
        self.inner
            .runtime
            .spawn(async move { network.apply(false).await });
    }

    /// Looks for the CLI where there was none; whether it's there now. Tests give theirs.
    fn find_tailscale(&self) -> bool {
        let mut cli = self.inner.tailscale_cli.lock();
        if cfg!(test) || cli.is_some() {
            return false;
        }
        *cli = Tailscale::find();
        cli.is_some()
    }

    /// Turns `tailscale serve` on for the listener's port while Browsers is on and Tailscale
    /// runs with HTTPS certificates, and off once Browsers is switched off.
    pub(super) async fn sync_serve(&self) {
        let Some(cli) = self.tailscale_cli() else {
            return;
        };
        let port = self.port();
        let (browsers, served, served_name, name, can_serve) = {
            let state = self.inner.state.lock();
            let can_serve = state
                .tailscale
                .status
                .as_ref()
                .is_some_and(|status| status.is_running() && status.https && status.magic_dns);
            (
                state.settings.switches.browsers,
                state.settings.served,
                state.tailscale.served_name.clone(),
                state
                    .tailscale
                    .status
                    .as_ref()
                    .and_then(|status| Some(status.this_node.as_ref()?.dns_name.clone()))
                    .filter(|name| !name.is_empty()),
                can_serve,
            )
        };
        let (result, served) = match (browsers, port) {
            (true, Some(port))
                if can_serve && name.is_some() && (served != Some(port) || served_name != name) =>
            {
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
                state.tailscale.served_name = name.filter(|_| served.is_some());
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
        // The account may have been switched since it was last read.
        let stale = self
            .inner
            .state
            .lock()
            .tailscale
            .read
            .is_none_or(|(at, _)| at.elapsed() >= TRUSTED_AGE);
        if stale && self.refresh_tailscale().await {
            self.apply_soon();
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_is_read_when_the_tailnet_address_changes_or_seldom() {
        let address = Some(Ipv4Addr::new(100, 101, 7, 12));
        let mut state = TailscaleState::default();
        assert!(state.is_due(None), "never read");
        state.read = Some((Instant::now(), address));
        assert!(state.is_due(address), "it doesn't run yet");
        state.status = Some(Status {
            backend_state: "Running".into(),
            this_node: Some(agentz_client::tailscale::Node {
                addresses: address.map(IpAddr::V4).into_iter().collect(),
                ..Default::default()
            }),
            ..Status::default()
        });
        assert!(!state.is_due(address));
        assert!(state.is_due(None), "Tailscale stopped");
        state.read = Instant::now()
            .checked_sub(READ_INTERVAL)
            .map(|at| (at, address));
        assert!(state.is_due(address));
    }
}
