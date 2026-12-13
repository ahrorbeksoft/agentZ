//! Finding agentZ servers (design/network-access, round topic 2 A, t3code's LAN and Tailscale
//! discovery): Bonjour's `_agentz._tcp` on this network ([`agentz_client::bonjour`]), and the
//! tailnet's machines from this Mac's `tailscale status --json` that answer as agentZ on the
//! listener's port, asked every minute and as the Mac wakes. A server whose machine id is
//! known becomes a route of that machine ([`split_found`]); the rest are Found in Settings ›
//! Machines.

use std::time::Duration;

use agentz_client::bonjour::FoundServer;
use agentz_client::routes::{Route, RouteKind};
use agentz_client::tailscale::Tailscale;
use agentz_protocol::network::{DEFAULT_PORT, ServerIdentity};
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AppContext as _, Context, Entity, Global, Task};

use crate::machines::MachineId;
use crate::server_client::FoundRoute;

/// How often the tailnet's machines are asked again.
const TAILNET_INTERVAL: Duration = Duration::from_secs(60);
/// How long a tailnet machine has to answer as agentZ.
const TAILNET_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// A server found on the tailnet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TailnetServer {
    pub identity: ServerIdentity,
    pub fingerprint: String,
    /// Its tailnet address and the listener's port.
    pub address: String,
    /// "proton.tail4c2e.ts.net".
    pub dns_name: String,
}

/// A server found, by its machine id, with every route it was found on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundMachine {
    pub identity: ServerIdentity,
    pub fingerprint: String,
    /// This network's first, then the tailnet's.
    pub routes: Vec<Route>,
}

impl FoundMachine {
    /// Its name, without `.local`.
    pub fn name(&self) -> String {
        self.identity.name.trim_end_matches(".local").to_string()
    }
}

/// One entry per machine id: Bonjour's routes, then the tailnet's.
pub fn merge(bonjour: &[FoundServer], tailnet: &[TailnetServer]) -> Vec<FoundMachine> {
    let mut found: Vec<FoundMachine> = Vec::new();
    let mut add = |identity: &ServerIdentity, fingerprint: &str, route: Route| match found
        .iter_mut()
        .find(|machine| machine.identity.machine_id == identity.machine_id)
    {
        Some(machine) => {
            if !machine.routes.contains(&route) {
                machine.routes.push(route);
            }
        }
        None => found.push(FoundMachine {
            identity: identity.clone(),
            fingerprint: fingerprint.to_string(),
            routes: vec![route],
        }),
    };
    for server in bonjour {
        let route = Route::new(
            RouteKind::ThisNetwork,
            server.address(),
            server.host.clone(),
        );
        add(&server.identity, &server.fingerprint, route);
    }
    for server in tailnet {
        let route = Route::new(
            RouteKind::Tailscale,
            server.address.clone(),
            server.dns_name.clone(),
        );
        add(&server.identity, &server.fingerprint, route);
    }
    found
}

/// The routes found for each known machine (by the machine id its server reports), and the
/// machines found that aren't added. This Mac's own server is known and gets none: its socket
/// is always best.
pub fn split_found(
    found: Vec<FoundMachine>,
    known: &[(MachineId, String)],
) -> (Vec<(MachineId, Vec<FoundRoute>)>, Vec<FoundMachine>) {
    let mut routes: Vec<(MachineId, Vec<FoundRoute>)> = Vec::new();
    let mut unknown = Vec::new();
    for machine in found {
        let Some((id, _)) = known
            .iter()
            .find(|(_, machine_id)| *machine_id == machine.identity.machine_id)
        else {
            unknown.push(machine);
            continue;
        };
        if *id == MachineId::Local {
            continue;
        }
        let found_routes = machine.routes.iter().map(|route| FoundRoute {
            route: route.clone(),
            fingerprint: machine.fingerprint.clone(),
        });
        match routes.iter_mut().find(|(machine, _)| machine == id) {
            Some((_, existing)) => existing.extend(found_routes),
            None => routes.push((*id, found_routes.collect())),
        }
    }
    unknown.sort_by_key(FoundMachine::name);
    (routes, unknown)
}

/// What's been found, kept up to date while the app runs.
pub struct Discovery {
    bonjour: Vec<FoundServer>,
    tailnet: Vec<TailnetServer>,
    /// Has the tailnet asked again now, as the Mac wakes.
    ask_tailnet: Option<mpsc::UnboundedSender<()>>,
    _browser: Option<agentz_client::bonjour::Browser>,
    _tasks: Vec<Task<()>>,
}

struct GlobalDiscovery(Entity<Discovery>);

impl Global for GlobalDiscovery {}

impl Discovery {
    /// Starts browsing on this network and asking the tailnet.
    pub fn init(cx: &mut App) {
        let discovery = cx.new(|cx| {
            let mut this = Self::empty();
            this.browse(cx);
            this.watch_tailnet(cx);
            this
        });
        cx.on_system_wake({
            let discovery = discovery.downgrade();
            move |cx| {
                discovery
                    .update(cx, |discovery, _| {
                        if let Some(ask) = &discovery.ask_tailnet {
                            ask.unbounded_send(()).ok();
                        }
                    })
                    .ok();
            }
        })
        .detach();
        cx.set_global(GlobalDiscovery(discovery));
    }

    fn empty() -> Self {
        Self {
            bonjour: Vec::new(),
            tailnet: Vec::new(),
            ask_tailnet: None,
            _browser: None,
            _tasks: Vec::new(),
        }
    }

    /// The app's, when it was started (tests have none, unless they set one).
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalDiscovery>()
            .map(|global| global.0.clone())
    }

    /// Every server found, merged by machine id.
    pub fn found(&self) -> Vec<FoundMachine> {
        merge(&self.bonjour, &self.tailnet)
    }

    fn browse(&mut self, cx: &mut Context<Self>) {
        let (found, mut updates) = mpsc::unbounded();
        match agentz_client::bonjour::browse(move |servers| {
            found.unbounded_send(servers).ok();
        }) {
            Ok(browser) => self._browser = Some(browser),
            Err(error) => {
                log::warn!("couldn't browse Bonjour: {error:#}");
                return;
            }
        }
        self._tasks.push(cx.spawn(async move |this, cx| {
            while let Some(servers) = updates.next().await {
                let applied = this.update(cx, |this, cx| {
                    if this.bonjour != servers {
                        this.bonjour = servers;
                        cx.notify();
                    }
                });
                if applied.is_err() {
                    return;
                }
            }
        }));
    }

    /// Asks the tailnet's machines every minute, and at once when asked.
    fn watch_tailnet(&mut self, cx: &mut Context<Self>) {
        let (ask, mut asked) = mpsc::unbounded();
        self.ask_tailnet = Some(ask);
        let runtime = reqwest_client::runtime().handle().clone();
        self._tasks.push(cx.spawn(async move |this, cx| {
            loop {
                let found = runtime.spawn(tailnet_servers()).await.unwrap_or_default();
                let applied = this.update(cx, |this, cx| {
                    if this.tailnet != found {
                        this.tailnet = found;
                        cx.notify();
                    }
                });
                if applied.is_err() {
                    return;
                }
                let timer = cx.background_executor().timer(TAILNET_INTERVAL);
                futures::select_biased! {
                    _ = asked.next() => {}
                    _ = futures::FutureExt::fuse(timer) => {}
                }
            }
        }));
    }

    #[cfg(test)]
    pub fn init_for_test(bonjour: Vec<FoundServer>, tailnet: Vec<TailnetServer>, cx: &mut App) {
        let discovery = cx.new(|_| Self {
            bonjour,
            tailnet,
            ..Self::empty()
        });
        cx.set_global(GlobalDiscovery(discovery));
    }
}

/// The tailnet's online machines that answer as agentZ on the listener's port. Nothing where
/// Tailscale isn't running. Call it on the runtime.
async fn tailnet_servers() -> Vec<TailnetServer> {
    let Some(tailscale) = Tailscale::find() else {
        return Vec::new();
    };
    let status = match tailscale.status().await {
        Ok(status) if status.is_running() => status,
        Ok(_) => return Vec::new(),
        Err(error) => {
            log::debug!("tailscale status: {error:#}");
            return Vec::new();
        }
    };
    let probes = status
        .peers
        .iter()
        .filter(|peer| peer.online)
        .filter_map(|peer| {
            let address = format!("{}:{DEFAULT_PORT}", peer.ipv4()?);
            let dns_name = peer.dns_name.clone();
            Some(async move {
                let probed = tokio::time::timeout(
                    TAILNET_PROBE_TIMEOUT,
                    agentz_client::network::probe(&address, None),
                )
                .await;
                match probed {
                    Ok(Ok((identity, fingerprint))) => Some(TailnetServer {
                        identity,
                        fingerprint,
                        address,
                        dns_name,
                    }),
                    _ => None,
                }
            })
        });
    futures::future::join_all(probes)
        .await
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(machine_id: &str, name: &str) -> ServerIdentity {
        ServerIdentity {
            machine_id: machine_id.into(),
            name: name.into(),
            version: "0.5.0".into(),
        }
    }

    fn bonjour(machine_id: &str, name: &str, host: &str) -> FoundServer {
        FoundServer {
            identity: identity(machine_id, name),
            fingerprint: format!("{machine_id}-fp"),
            host: host.into(),
            port: 7400,
        }
    }

    fn tailnet(machine_id: &str, name: &str, address: &str, dns_name: &str) -> TailnetServer {
        TailnetServer {
            identity: identity(machine_id, name),
            fingerprint: format!("{machine_id}-fp"),
            address: format!("{address}:7400"),
            dns_name: dns_name.into(),
        }
    }

    /// devbox1 is on this network and the tailnet, studio on this network alone, proton on
    /// the tailnet alone, and this Mac announces itself too.
    #[test]
    fn found_servers_merge_by_machine_id_and_join_known_machines() {
        let found = merge(
            &[
                bonjour("devbox1-id", "devbox1", "192.168.1.40"),
                bonjour("studio-id", "studio.local", "192.168.1.52"),
                bonjour("this-mac-id", "macbook.local", "192.168.1.10"),
            ],
            &[
                tailnet(
                    "devbox1-id",
                    "devbox1",
                    "100.101.7.12",
                    "devbox1.tail4c2e.ts.net",
                ),
                tailnet(
                    "proton-id",
                    "proton",
                    "100.88.1.20",
                    "proton.tail4c2e.ts.net",
                ),
            ],
        );
        let devbox1 = &found[0];
        let kinds: Vec<(RouteKind, &str)> = devbox1
            .routes
            .iter()
            .map(|route| (route.kind, route.shown.as_str()))
            .collect();
        assert_eq!(
            kinds,
            [
                (RouteKind::ThisNetwork, "192.168.1.40"),
                (RouteKind::Tailscale, "devbox1.tail4c2e.ts.net")
            ]
        );
        assert_eq!(devbox1.routes[1].address, "100.101.7.12:7400");

        let known = [
            (MachineId::Local, "this-mac-id".to_string()),
            (MachineId::Remote(1), "devbox1-id".to_string()),
        ];
        let (routes, unknown) = split_found(found, &known);
        // devbox1's new routes join its row; this Mac takes none.
        assert_eq!(routes.len(), 1);
        let (machine, devbox1_routes) = &routes[0];
        assert_eq!(*machine, MachineId::Remote(1));
        assert_eq!(devbox1_routes.len(), 2);
        assert_eq!(devbox1_routes[0].fingerprint, "devbox1-id-fp");
        // What isn't added is Found, by name.
        let names: Vec<String> = unknown.iter().map(FoundMachine::name).collect();
        assert_eq!(names, ["proton", "studio"]);
    }
}
