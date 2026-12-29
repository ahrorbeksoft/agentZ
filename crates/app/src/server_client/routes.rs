//! A machine's routes (design/network-access, round topic 1 A): its socket on this Mac, this
//! network, Tailscale and SSH, tried in that order ([`agentz_client::routes`]). The network's
//! come from what Bonjour and the tailnet found for the machine's id, and from where it was
//! paired; each is tried with the device token kept for the machine, pinning the certificate
//! it was given with. What each route did when last tried shows in the machine's row.
//! The user's controls (`design/connections`): the order, a route held with Use Only and
//! routes switched off come from the machine's profile; learned routes are where its server
//! said it listens. What each did when last tried, and why it failed, shows in its routes.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, SystemTime};

use agentz_client::routes::{Route, RouteKind, ordered_by};
use futures::channel::mpsc;
use gpui::Context;
use web_time::Instant;

use super::network::{KeptToken, this_mac_name};
use super::{Retry, ServerClient, Transport};
use crate::app_settings::{MachineProfile, SavedRoute};

/// How many of a machine's route changes are kept (topic 10 D).
const KEPT_ROUTE_CHANGES: usize = 20;

/// What's known of one route, for the machine's routes.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteStatus {
    pub route: Route,
    /// Whether it answered when last tried; `None` before it was.
    pub answers: Option<bool>,
    pub round_trip: Option<Duration>,
    pub in_use: bool,
    /// Why it didn't answer, as the log says it (topic 2 A).
    pub reason: Option<String>,
    /// When it was last tried.
    pub tried_at: Option<SystemTime>,
    /// This Mac has no token for it (topic 10 B): Pair fixes it.
    pub needs_pairing: bool,
    pub source: RouteSource,
    /// Switched off (topic 8 B): never tried.
    pub is_off: bool,
    /// Held with Use Only This (topic 3 C).
    pub is_pinned: bool,
}

/// Where a route came from, which its line names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteSource {
    /// This Mac's own socket.
    Local,
    /// The SSH target typed in Edit Machine.
    Typed,
    /// Found on this network or the tailnet.
    Found,
    /// Where it was paired.
    Paired,
    /// Where its server said it listens, while connected.
    Learned,
}

/// What a route did when last tried.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RouteNote {
    pub(super) answers: bool,
    pub(super) round_trip: Option<Duration>,
    pub(super) reason: Option<String>,
    pub(super) needs_pairing: bool,
    pub(super) tried_at: SystemTime,
}

impl RouteNote {
    /// Whether both say the same where they're shown: round trips are in whole milliseconds.
    fn reads_as(&self, other: &Self) -> bool {
        let shown = |note: &Self| note.round_trip.map(|round_trip| round_trip.as_millis());
        self.answers == other.answers
            && self.reason == other.reason
            && self.needs_pairing == other.needs_pairing
            && shown(self) == shown(other)
    }
}

/// One change of the route a machine is reached over (topic 10 D).
#[derive(Clone, Debug, PartialEq)]
pub struct RouteChange {
    pub at: SystemTime,
    pub text: String,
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
    /// Where its server said it listens, from its profile.
    learned: Vec<Route>,
    /// The id its server reports, from its profile or its welcome.
    machine_id: Option<String>,
    statuses: HashMap<Route, RouteNote>,
    pub(super) in_use: Option<Route>,
    /// Has the connection try the higher routes now; `true` checks every route (Check Now).
    pub(super) probe_now: Option<mpsc::UnboundedSender<bool>>,
    /// Check Now's tries are under way, on this connection or to connect.
    pub(super) checking: bool,
    /// The kinds in the order they're tried: the machine's own, or every machine's.
    order: Vec<RouteKind>,
    /// The machine has an order of its own.
    pub(super) has_own_order: bool,
    pinned: Option<SavedRoute>,
    off: Vec<SavedRoute>,
    /// The last route changes, the newest last.
    pub(super) changes: VecDeque<RouteChange>,
    /// When the route in use dropped, for the quiet while it switches (topic 6 A).
    pub(super) dropped_at: Option<Instant>,
    /// The next attempt tries the routes that answered the last check first (topic 5 A).
    pub(super) prefer_answered: bool,
    /// Reconnect closed the connection (topic 10 E).
    pub(super) reconnect_asked: bool,
    /// The next attempt tries the order from the top, not the route last used first:
    /// Reconnect asked for it, or the routes changed (switched on or off, held, reordered).
    pub(super) follow_order: bool,
    /// The machine's profile was applied once.
    has_settings: bool,
    /// The route the machine was last reached over, once read (`last_route.rs`).
    pub(super) last_used: Option<Option<SavedRoute>>,
    /// Routes that flapped, tried last for a while (`cooldowns.rs`).
    pub(super) cooldowns: super::cooldowns::Cooldowns,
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
    /// The signed-in account, which lets the device in over the relay routes
    /// ([`ConnectionPlan::with_relay_access`]).
    pub(super) relay_access: Option<super::relay_access::RelayAccess>,
    /// The route the machine was last reached over, by its index in `routes`: tried first.
    pub(super) first: Option<usize>,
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

/// Why a route didn't answer, for its line.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RouteFailure {
    pub(super) reason: String,
    /// This Mac has no token for the machine.
    pub(super) needs_pairing: bool,
}

/// Whether two routes reach the same host the same way, whatever their ports.
fn same_host(one: &Route, other: &Route) -> bool {
    one.kind == other.kind
        && one
            .shown
            .trim_end_matches('.')
            .eq_ignore_ascii_case(other.shown.trim_end_matches('.'))
}

/// A route of a network address kept in a profile: Tailscale's for a tailnet address,
/// Relay's for a managed Cloudflare Tunnel hostname (`t-<id>.1lc.uz`).
pub(crate) fn saved_route(address: &str) -> Route {
    let host = address_host(address).to_string();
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

/// The host of `host:port`, `[v6]:port` or a URL (`wss://t-abc.1lc.uz/connect`).
pub(super) fn address_host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if let Some(bracketed) = authority.strip_prefix('[') {
        return bracketed
            .split_once(']')
            .map_or(bracketed, |(host, _)| host);
    }
    match authority.rsplit_once(':') {
        // A bare IPv6 address has colons of its own and no port.
        Some((host, port))
            if !host.contains(':') && port.chars().all(|character| character.is_ascii_digit()) =>
        {
            host
        }
        _ => authority,
    }
}

/// A Cloud Relay tunnel's hostname (`t-<id>.1lc.uz`), not the account's own site.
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
            .filter(usable_here)
            .map(|route| {
                let note = self.routes.statuses.get(&route);
                RouteStatus {
                    in_use: self.routes.in_use.as_ref() == Some(&route) && self.is_online(),
                    answers: note.map(|note| note.answers),
                    round_trip: note.and_then(|note| note.round_trip),
                    reason: note.and_then(|note| note.reason.clone()),
                    tried_at: note.map(|note| note.tried_at),
                    needs_pairing: note.is_some_and(|note| note.needs_pairing),
                    source: self.route_source(&route),
                    is_off: self.routes.off.iter().any(|off| off.is(&route)),
                    is_pinned: self
                        .routes
                        .pinned
                        .as_ref()
                        .is_some_and(|pinned| pinned.is(&route)),
                    route,
                }
            })
            .collect()
    }

    fn route_source(&self, route: &Route) -> RouteSource {
        match route.kind {
            RouteKind::Local => RouteSource::Local,
            RouteKind::Ssh => RouteSource::Typed,
            _ if self.routes.found.iter().any(|found| found.route == *route) => RouteSource::Found,
            _ if self.routes.saved.contains(route) => RouteSource::Paired,
            _ => RouteSource::Learned,
        }
    }

    /// The kinds in the order this machine's routes are tried.
    pub fn route_order(&self) -> &[RouteKind] {
        &self.routes.order
    }

    /// Whether the machine has an order of its own, or a route held, rather than following
    /// every machine's order.
    pub fn has_own_route_order(&self) -> bool {
        self.routes.has_own_order
    }

    /// The last route changes, the newest first.
    pub fn route_changes(&self) -> Vec<RouteChange> {
        self.routes.changes.iter().rev().cloned().collect()
    }

    pub(super) fn note_route_change(&mut self, text: String, cx: &mut Context<Self>) {
        log::info!("{}: {text}", self.label);
        self.routes.changes.push_back(RouteChange {
            at: crate::clock::now(),
            text,
        });
        while self.routes.changes.len() > KEPT_ROUTE_CHANGES {
            self.routes.changes.pop_front();
        }
        cx.notify();
    }

    /// Follows the machine's profile: where it was paired and learned, its order, the route
    /// it's held on and those switched off. A change that leaves the route in use behind, or
    /// puts another above it, has the connection try the routes again now.
    pub(crate) fn set_route_settings(
        &mut self,
        profile: &MachineProfile,
        default_order: &[RouteKind],
        cx: &mut Context<Self>,
    ) {
        let saved: Vec<Route> = profile
            .addresses
            .iter()
            .map(|address| saved_route(address))
            .collect();
        let learned: Vec<Route> = profile
            .learned_addresses
            .iter()
            .map(|address| saved_route(address))
            .collect();
        let order = agentz_client::routes::complete_order(
            profile.route_order.as_deref().unwrap_or(default_order),
        );
        // Held on one route, it's off the order every machine follows too (topic 4 B).
        let has_own_order = profile.route_order.is_some() || profile.pinned_route.is_some();
        // The user's own changes, apart from the addresses found and learned by themselves.
        let changed_by_user = order != self.routes.order
            || has_own_order != self.routes.has_own_order
            || profile.pinned_route != self.routes.pinned
            || profile.routes_off != self.routes.off;
        let changed =
            changed_by_user || saved != self.routes.saved || learned != self.routes.learned;
        if !changed {
            return;
        }
        let plan_before = self.connection_plan().routes;
        self.routes.saved = saved;
        self.routes.learned = learned;
        self.routes.order = order;
        self.routes.has_own_order = has_own_order;
        self.routes.pinned = profile.pinned_route.clone();
        self.routes.off = profile.routes_off.clone();
        // The settings it starts with aren't a change: the first attempt still starts the
        // route last used at once.
        let first_settings = !std::mem::replace(&mut self.routes.has_settings, true);
        // Reordered, held or switched, the routes are tried as the user has them now, a
        // route that flapped included.
        if changed_by_user && !first_settings {
            self.clear_cooldowns();
        }
        if self.connection_plan().routes != plan_before && !first_settings {
            self.routes_changed();
        }
        cx.notify();
    }

    /// The routes to try changed: the next attempt follows the order from the top, and they're
    /// tried now. Connected, the routes above the one in use are tried at once, and one no
    /// longer to be tried is left (`connection.rs`); waiting to reconnect, it's tried now.
    fn routes_changed(&mut self) {
        self.routes.follow_order = true;
        self.routes.prefer_answered = false;
        if self.is_online() {
            if let Some(probe_now) = &self.routes.probe_now {
                probe_now.unbounded_send(false).ok();
            }
        } else {
            self.retry();
        }
    }

    /// Whether the connection over `route` should be left: it's switched off, or another is
    /// held. A found route that discovery stopped seeing for a while is kept while it works.
    pub(super) fn is_left_behind(&self, route: &Route) -> bool {
        route.kind != RouteKind::Local
            && (self.routes.off.iter().any(|off| off.is(route))
                || self
                    .routes
                    .pinned
                    .as_ref()
                    .is_some_and(|pinned| !pinned.is(route)))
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

    /// The routes found on the network for the machine. One above the route in use is tried
    /// at once, so the app moves up by itself (you come home), and a machine that's away is
    /// tried again as a way to it shows up (it woke).
    pub(crate) fn set_found_routes(&mut self, found: Vec<FoundRoute>, cx: &mut Context<Self>) {
        if self.transport == Transport::Local || self.routes.found == found {
            return;
        }
        let before = std::mem::replace(&mut self.routes.found, found);
        let gained = |route: &Route| !before.iter().any(|known| known.route == *route);
        if self.is_online() {
            // In the user's order, not the kinds' own.
            let in_use = self.routes.in_use.as_ref();
            let found = &self.routes.found;
            let higher = self
                .routes_to_try()
                .iter()
                .take_while(|route| Some(*route) != in_use)
                .any(|route| found.iter().any(|found| found.route == *route));
            if higher && let Some(probe_now) = &self.routes.probe_now {
                probe_now.unbounded_send(false).ok();
            }
        } else if self.routes.found.iter().any(|found| gained(&found.route)) {
            self.stop_waiting(Retry::Found);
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
        // A host paired at and found again (the name it was paired at, found with its
        // port) is one way, kept as found, with the certificate seen there.
        let saved: Vec<Route> = self
            .routes
            .saved
            .iter()
            .filter(|saved| !routes.iter().any(|known| same_host(known, saved)))
            .cloned()
            .collect();
        routes.extend(saved);
        // A learned address adds a way only where it isn't one already: the tailnet's IP the
        // server says it listens at is the same way as the tailnet name it was paired at,
        // while a new network's address beside one paired on another is a way of its own.
        let learned: Vec<Route> = self
            .routes
            .learned
            .iter()
            .filter(|learned| {
                !routes.iter().any(|known| {
                    same_host(known, learned)
                        || (learned.kind == RouteKind::Tailscale
                            && known.kind == RouteKind::Tailscale)
                })
            })
            .cloned()
            .collect();
        routes.extend(learned);
        if self.routes.order.is_empty() {
            return agentz_client::routes::ordered(routes);
        }
        ordered_by(routes, &self.routes.order)
    }

    /// The routes an attempt tries, in order: the one held, else every one not switched
    /// off, those that answered the last check first right after a drop (topic 5 A), and
    /// those that flapped last while they cool down (`cooldowns.rs`).
    pub(super) fn routes_to_try(&self) -> Vec<Route> {
        let routes = self.all_routes();
        if let Some(pinned) = &self.routes.pinned {
            let held = routes
                .iter()
                .find(|route| pinned.is(route))
                .cloned()
                .unwrap_or_else(|| Route::new(pinned.kind, &pinned.address, &pinned.address));
            return vec![held];
        }
        let mut routes: Vec<Route> = routes
            .into_iter()
            .filter(|route| !self.routes.off.iter().any(|off| off.is(route)))
            .collect();
        if self.routes.prefer_answered {
            routes.sort_by_key(|route| {
                self.routes
                    .statuses
                    .get(route)
                    .is_none_or(|note| !note.answers)
            });
        }
        self.routes.cooldowns.cooled_last(routes, Instant::now())
    }

    /// What the next attempt tries; the token is read from its file by the attempt.
    pub(super) fn connection_plan(&self) -> ConnectionPlan {
        ConnectionPlan {
            routes: self.routes_to_try(),
            machine_id: self.machine_id(),
            fingerprints: self
                .routes
                .found
                .iter()
                .map(|found| (found.route.address.clone(), found.fingerprint.clone()))
                .collect(),
            token: None,
            name: this_mac_name(),
            relay_access: None,
            first: None,
        }
    }

    /// [`Self::connection_plan`] for an attempt at connecting: with the route the machine was
    /// last reached over to start at once, unless Reconnect or a change to the routes asked
    /// for the order from the top, or it flapped (t3code skips its startup route then too).
    pub(super) fn plan_for_attempt(&mut self) -> ConnectionPlan {
        let mut plan = self.connection_plan();
        if !std::mem::take(&mut self.routes.follow_order) {
            let now = Instant::now();
            plan.first = self
                .last_route_index(&plan.routes)
                .filter(|index| !self.routes.cooldowns.is_cooling(&plan.routes[*index], now));
        }
        plan
    }

    /// Notes what a route did: whether it answered, its round trip, and why not.
    pub(super) fn note_route(
        &mut self,
        route: &Route,
        answers: bool,
        round_trip: Option<Duration>,
        failure: Option<RouteFailure>,
        cx: &mut Context<Self>,
    ) {
        let round_trip = round_trip.or_else(|| {
            self.routes
                .statuses
                .get(route)
                .and_then(|note| note.round_trip)
                .filter(|_| answers)
        });
        let (reason, needs_pairing) = match failure {
            Some(failure) if !answers => (Some(failure.reason), failure.needs_pairing),
            _ => (None, false),
        };
        let note = RouteNote {
            answers,
            round_trip,
            reason,
            needs_pairing,
            tried_at: crate::clock::now(),
        };
        // A check every half minute that found what the last one did changes nothing shown, and
        // everything that watches the machines would be drawn again for it.
        let is_news = self
            .routes
            .statuses
            .insert(route.clone(), note.clone())
            .is_none_or(|before| !before.reads_as(&note));
        if is_news {
            cx.notify();
        }
    }

    /// What the connection is asked to probe, for tests: `true` for Check Now.
    #[cfg(test)]
    pub(crate) fn probe_requests_for_test(&mut self) -> mpsc::UnboundedReceiver<bool> {
        let (probe_now, requests) = mpsc::unbounded();
        self.routes.probe_now = Some(probe_now);
        requests
    }

    /// Whether and why the wait before the next attempt is cut short, for tests.
    #[cfg(test)]
    pub(crate) fn retry_requests_for_test(&mut self) -> futures::channel::oneshot::Receiver<Retry> {
        let (retry_now, requests) = futures::channel::oneshot::channel();
        self.retry_now = Some(retry_now);
        requests
    }

    /// Where the next attempt starts: the route last used, unless the order was asked for.
    #[cfg(test)]
    pub(crate) fn next_attempt_for_test(&mut self) -> (Vec<RouteKind>, Option<RouteKind>) {
        let plan = self.plan_for_attempt();
        let first = plan.first.map(|index| plan.routes[index].kind);
        (plan.routes.iter().map(|route| route.kind).collect(), first)
    }

    /// The machine was last reached over `route`, for tests.
    #[cfg(test)]
    pub(crate) fn set_last_route_for_test(&mut self, route: &Route) {
        self.routes.last_used = Some(Some(SavedRoute::of(route)));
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
            self.routes.statuses.insert(
                route,
                RouteNote {
                    answers,
                    round_trip,
                    reason: None,
                    needs_pairing: false,
                    tried_at: crate::clock::now(),
                },
            );
        }
        cx.notify();
    }
}

/// Whether this app can use `route`. A browser connects only over the network routes it's
/// paired at and the relay (`web.rs`), so it lists no others: no SSH, no address learned
/// without a token. The relay takes the account's short-lived access, never a device token,
/// so it's listed without one, as `web.rs` tries it; otherwise the route a browser was
/// connected over went missing from its machine's routes.
#[cfg(target_family = "wasm")]
fn usable_here(route: &Route) -> bool {
    route.kind.is_network()
        && (route.kind == RouteKind::Relay
            || crate::web_storage::token_for(&route.address).is_some())
}

/// The app reaches a machine over every kind of route.
#[cfg(not(target_family = "wasm"))]
fn usable_here(_: &Route) -> bool {
    true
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

    #[test]
    fn saved_route_reads_the_host_of_ipv6_and_urls() {
        let tailnet_v6 = saved_route("[fd7a:115c:a1e0::1]:7400");
        assert_eq!(tailnet_v6.kind, RouteKind::Tailscale);
        assert_eq!(tailnet_v6.shown, "fd7a:115c:a1e0::1");
        let relay = saved_route("wss://t-0123456789ab.1lc.uz/connect");
        assert_eq!(relay.kind, RouteKind::Relay);
        assert_eq!(relay.shown, "t-0123456789ab.1lc.uz");
        let served = saved_route("https://mac.tail7f203f.ts.net");
        assert_eq!(served.kind, RouteKind::Tailscale);
        assert_eq!(served.shown, "mac.tail7f203f.ts.net");
    }
}
