//! A machine's routes (design/network-access, round topic 1 A): its socket on this Mac, this
//! network, Tailscale and SSH, tried in that order ([`agentz_client::routes`]). The network's
//! come from what Bonjour and the tailnet found for the machine's id, and from where it was
//! paired; each is tried with the device token kept for the machine, pinning the certificate
//! it was given with. What each route did when last tried shows in the machine's row.

use std::collections::HashMap;
use std::time::Duration;

use agentz_client::routes::{Route, RouteKind, ordered};
use futures::channel::mpsc;
use gpui::Context;

use super::network::{KeptToken, this_mac_name};
use super::{ServerClient, Transport};

/// What's known of one route, for the machine's row and its hover.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteStatus {
    pub route: Route,
    /// Whether it answered when last tried; `None` before it was.
    pub answers: Option<bool>,
    pub round_trip: Option<Duration>,
    pub in_use: bool,
}

/// A route found on the network for the machine, with the certificate its server announced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRoute {
    pub route: Route,
    pub fingerprint: String,
}

/// What the client keeps of the machine's routes.
#[derive(Default)]
pub(super) struct RouteState {
    /// Found on the network for the machine's id.
    found: Vec<FoundRoute>,
    /// Where it was paired, from its profile.
    saved: Vec<Route>,
    /// The id its server reports, from its profile or its welcome.
    machine_id: Option<String>,
    statuses: HashMap<Route, (bool, Option<Duration>)>,
    pub(super) in_use: Option<Route>,
    /// Has the connection try the higher routes now.
    pub(super) probe_now: Option<mpsc::UnboundedSender<()>>,
}

/// What one attempt at connecting takes: the routes in order, and what lets the app in on the
/// network ones.
#[derive(Clone, Debug, Default)]
// A browser takes only the routes: it pins nothing and keeps its tokens by address.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(super) struct ConnectionPlan {
    pub(super) routes: Vec<Route>,
    pub(super) machine_id: Option<String>,
    /// Each network route's certificate, by its address, as found.
    pub(super) fingerprints: HashMap<String, String>,
    /// The device token the machine gave this Mac, read from `machine-tokens.json` as the
    /// attempt starts.
    pub(super) token: Option<KeptToken>,
    /// What this Mac is called among a machine's devices.
    pub(super) name: String,
}

impl ConnectionPlan {
    /// The certificate to pin on a network route: the one the token was given with, else
    /// the one found there.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    pub(super) fn fingerprint(&self, route: &Route) -> Option<String> {
        self.token
            .as_ref()
            .map(|token| token.fingerprint.as_str())
            .filter(|fp| !fp.is_empty())
            .map(str::to_string)
            .or_else(|| self.fingerprints.get(&route.address).cloned())
    }
}

/// A route of a network address kept in a profile: Tailscale's for a tailnet address,
/// Relay's for a managed Cloudflare Tunnel hostname (`t-<id>.1lc.uz`).
pub(crate) fn saved_route(address: &str) -> Route {
    let host = address
        .rsplit_once(':')
        .map_or(address, |(host, _)| host)
        .to_string();
    let kind = match host.parse::<std::net::IpAddr>() {
        Ok(ip) if is_tailnet(ip) => RouteKind::Tailscale,
        // A MagicDNS name, as `tailscale serve` serves the listener on (decision 11 D).
        Err(_) if host.ends_with(".ts.net") => RouteKind::Tailscale,
        // A managed Cloud Relay tunnel hostname (`t-<hex>.1lc.uz`).
        Err(_) if is_relay_host(&host) => RouteKind::Relay,
        _ => RouteKind::ThisNetwork,
    };
    Route::new(kind, address, host)
}

fn is_relay_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower.ends_with(".1lc.uz") && lower != "agent.1lc.uz"
}

/// Tailscale's addresses: 100.64.0.0/10.
fn is_tailnet(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(address) => {
            let [first, second, ..] = address.octets();
            first == 100 && (64..128).contains(&second)
        }
        std::net::IpAddr::V6(address) => address.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// The mark beside a machine's name for the route it's reached over (round topic 5 C): Wi-Fi
/// for this network, the network mark for Tailscale, a terminal for SSH, none on this Mac.
pub fn route_mark(kind: RouteKind) -> Option<ui::IconName> {
    match kind {
        RouteKind::Local => None,
        RouteKind::ThisNetwork => Some(ui::IconName::Wifi),
        RouteKind::Tailscale => Some(ui::IconName::Network),
        RouteKind::Relay => Some(ui::IconName::Cloud),
        RouteKind::Ssh => Some(ui::IconName::Terminal),
    }
}

/// The icon a route is named with in the machine's row: its mark, or a laptop for the socket.
pub fn route_icon(kind: RouteKind) -> ui::IconName {
    route_mark(kind).unwrap_or(ui::IconName::Laptop)
}

impl ServerClient {
    /// Every route the machine has, in the order they're tried, with what each did when last
    /// tried.
    pub fn routes(&self) -> Vec<RouteStatus> {
        self.all_routes()
            .into_iter()
            .map(|route| {
                let (answers, round_trip) = self
                    .routes
                    .statuses
                    .get(&route)
                    .map_or((None, None), |(answers, round_trip)| {
                        (Some(*answers), *round_trip)
                    });
                RouteStatus {
                    in_use: self.routes.in_use.as_ref() == Some(&route) && self.is_online(),
                    route,
                    answers,
                    round_trip,
                }
            })
            .collect()
    }

    /// The route the connection runs over, while connected.
    pub fn route_in_use(&self) -> Option<&Route> {
        self.routes.in_use.as_ref().filter(|_| self.is_online())
    }

    /// The id the machine's server reports: from its welcome, else from its profile.
    pub fn machine_id(&self) -> Option<String> {
        self.connection
            .as_ref()
            .map(|connection| connection.welcome().machine.id.clone())
            .or_else(|| self.routes.machine_id.clone())
    }

    pub(crate) fn set_machine_id(&mut self, machine_id: Option<String>) {
        if self.routes.machine_id.is_none() || machine_id.is_some() {
            self.routes.machine_id = machine_id;
        }
    }

    /// The addresses the machine was paired at.
    pub(crate) fn set_saved_addresses(&mut self, addresses: &[String]) {
        self.routes.saved = addresses
            .iter()
            .map(|address| saved_route(address))
            .collect();
    }

    /// The routes found on the network for the machine. One above the route in use is tried
    /// at once, so the app moves up by itself (you come home).
    pub(crate) fn set_found_routes(&mut self, found: Vec<FoundRoute>, cx: &mut Context<Self>) {
        if self.transport == Transport::Local || self.routes.found == found {
            return;
        }
        self.routes.found = found;
        let in_use = self.routes.in_use.as_ref().map(|route| route.kind);
        let higher = self
            .routes
            .found
            .iter()
            .any(|found| in_use.is_none_or(|in_use| found.route.kind < in_use));
        if higher && let Some(probe_now) = &self.routes.probe_now {
            probe_now.unbounded_send(()).ok();
        }
        cx.notify();
    }

    fn all_routes(&self) -> Vec<Route> {
        let mut routes = Vec::new();
        match &self.transport {
            Transport::Local => return vec![Route::new(RouteKind::Local, "", "")],
            Transport::Ssh(target) => {
                routes.push(Route::new(RouteKind::Ssh, target.clone(), target.clone()))
            }
            Transport::Network => {}
        }
        routes.extend(self.routes.found.iter().map(|found| found.route.clone()));
        routes.extend(self.routes.saved.iter().cloned());
        ordered(routes)
    }

    /// What the next attempt tries; the token is read from its file by the attempt.
    pub(super) fn connection_plan(&self) -> ConnectionPlan {
        ConnectionPlan {
            routes: self.all_routes(),
            machine_id: self.machine_id(),
            fingerprints: self
                .routes
                .found
                .iter()
                .map(|found| (found.route.address.clone(), found.fingerprint.clone()))
                .collect(),
            token: None,
            name: this_mac_name(),
        }
    }

    pub(super) fn note_route(
        &mut self,
        route: &Route,
        answers: bool,
        round_trip: Option<Duration>,
        cx: &mut Context<Self>,
    ) {
        let round_trip = round_trip.or_else(|| {
            self.routes
                .statuses
                .get(route)
                .and_then(|(_, kept)| *kept)
                .filter(|_| answers)
        });
        if self.routes.statuses.get(route) != Some(&(answers, round_trip)) {
            self.routes
                .statuses
                .insert(route.clone(), (answers, round_trip));
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn set_routes_for_test(
        &mut self,
        found: Vec<FoundRoute>,
        in_use: Option<Route>,
        statuses: Vec<(Route, bool, Option<Duration>)>,
        cx: &mut Context<Self>,
    ) {
        self.routes.found = found;
        self.routes.in_use = in_use;
        for (route, answers, round_trip) in statuses {
            self.routes.statuses.insert(route, (answers, round_trip));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_route_classifies_relay_tailscale_and_lan() {
        assert_eq!(saved_route("t-0123456789ab.1lc.uz").kind, RouteKind::Relay);
        assert_eq!(
            saved_route("mac.tail7f203f.ts.net").kind,
            RouteKind::Tailscale
        );
        assert_eq!(
            saved_route("192.168.1.40:7400").kind,
            RouteKind::ThisNetwork
        );
    }
}
