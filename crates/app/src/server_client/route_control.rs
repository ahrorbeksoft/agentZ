//! The user's controls over a machine's connection (`design/connections`): Check Now tries
//! every route (topic 10 A), Reconnect connects again from the top of the order (10 E), Pair
//! asks the machine for a token over the connection there is (10 B), the routes its server
//! listens on are learned while connected (7 D), and a drop is quiet for five seconds while
//! another route is tried (6 A).

use std::time::Duration;

use agentz_client::routes::Route;
#[cfg(test)]
use agentz_client::routes::RouteKind;
use agentz_protocol::network::NetworkStatus;
use anyhow::{Result, anyhow};
use gpui::{Context, Task};
use web_time::Instant;

#[cfg(test)]
use super::MachineStatus;
use super::{ServerClient, ServerClientEvent, Transport};

/// How long a drop shows nothing while another route is tried (topic 6 A).
pub(super) const QUIET_WHILE_SWITCHING: Duration = Duration::from_secs(5);

impl ServerClient {
    /// The machine dropped and another route is being tried, for up to five seconds: the
    /// thread stays as it was meanwhile, its composer open (topic 6 A).
    pub fn is_switching(&self) -> bool {
        !self.is_online() && self.routes.dropped_at.is_some()
    }

    /// Whether the machine shows as offline: not connected, and not quietly switching.
    pub fn shows_offline(&self) -> bool {
        !self.is_online() && !self.is_switching()
    }

    /// The route in use dropped. Returns whether Reconnect asked for it, which starts from the
    /// top of the order; otherwise the routes that answered the last check go first, at once,
    /// and nothing shows for five seconds.
    pub(super) fn dropped(&mut self, route: &Route, status: &str, cx: &mut Context<Self>) -> bool {
        let asked = std::mem::take(&mut self.routes.reconnect_asked);
        if asked {
            self.note_route_change(
                format!("reconnecting from {}, as asked", route.kind.label()),
                cx,
            );
            self.routes.prefer_answered = false;
            self.routes.dropped_at = None;
            return true;
        }
        if self.transport == Transport::Local {
            return true;
        }
        self.note_route_change(format!("lost {}: {status}", route.kind.label()), cx);
        // Left as its route was switched off, the order is followed, not what answered.
        self.routes.prefer_answered = !self.routes.follow_order;
        let dropped_at = Instant::now();
        self.routes.dropped_at = Some(dropped_at);
        // Shown as offline once the quiet is over, if it's still not back.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(QUIET_WHILE_SWITCHING).await;
            this.update(cx, |this, cx| {
                if this.routes.dropped_at == Some(dropped_at) {
                    this.routes.dropped_at = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        false
    }

    /// What the change log says as the machine connects over `route`: why the routes above it
    /// weren't taken.
    pub(super) fn connected_over_text(&self, route: &Route) -> String {
        let above = self
            .routes()
            .into_iter()
            .take_while(|status| status.route != *route)
            .filter(|status| !status.is_off && status.answers == Some(false))
            .find_map(|status| {
                status
                    .reason
                    .map(|reason| format!("{}: {reason}", status.route.kind.label()))
            });
        let to = format!("connected over {} {}", route.kind.label(), route.shown)
            .trim_end()
            .to_string();
        match above {
            Some(reason) => format!("{to} · {reason}"),
            None => to,
        }
    }

    /// Check Now (topic 10 A): tries every route now, connected or not, a route that flapped
    /// included.
    pub fn check_routes(&mut self, cx: &mut Context<Self>) {
        self.clear_cooldowns();
        if self.is_online() {
            if let Some(probe_now) = &self.routes.probe_now {
                self.routes.checking = probe_now.unbounded_send(true).is_ok();
                cx.notify();
            }
        } else {
            // An attempt to connect under way already is the check.
            self.routes.checking = self.retry_now.is_some() || self.is_connecting();
            self.retry();
            cx.notify();
        }
    }

    /// Settings shows the machine's routes: each is timed now, as those that take a whole
    /// connection to ask aren't again while the machine stays connected (`ProbeDepth`), and one
    /// that didn't answer as it connected would say so for days.
    pub fn time_routes(&self) {
        if self.is_online()
            && let Some(probe_now) = &self.routes.probe_now
        {
            probe_now.unbounded_send(false).ok();
        }
    }

    /// Whether Check Now is trying the routes: each of them while connected, else to connect.
    /// Not while a machine that's away is tried again by itself.
    pub fn is_checking_routes(&self) -> bool {
        self.routes.checking
    }

    /// Reconnect (topic 10 E): closes the connection and connects again from the top of the
    /// order, a route that flapped included; while offline, Retry Now.
    pub fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.routes.follow_order = true;
        self.clear_cooldowns();
        match &self.connection {
            Some(connection) if self.is_online() => {
                self.routes.reconnect_asked = true;
                connection.close();
                cx.notify();
            }
            _ => self.retry(),
        }
    }

    /// Pair on a route this Mac has no token for (topic 10 B): connected another way, the
    /// token is asked for over that connection, then the routes are checked again. Offline,
    /// it fails, and the machine's code is needed.
    pub fn pair_over_connection(&mut self, cx: &mut Context<Self>) -> Task<Result<()>> {
        if !self.is_online() {
            return Task::ready(Err(anyhow!("it isn't connected")));
        }
        let issued = self.issue_device_token(cx);
        cx.spawn(async move |this, cx| {
            issued.await?;
            this.update(cx, |this, cx| this.check_routes(cx))
        })
    }

    /// Learns where the machine's server listens (topic 7 D): this network's addresses, its
    /// tailnet address and its relay host, which are kept as the machine's routes.
    pub(super) fn learn_routes(&mut self, cx: &mut Context<Self>) {
        if self.transport == Transport::Local {
            return;
        }
        let status = self.status_this_connection();
        cx.spawn(async move |this, cx| {
            let Some(status) = status.await else {
                return;
            };
            let addresses = learned_addresses(&status);
            this.update(cx, |_, cx| {
                cx.emit(ServerClientEvent::LearnedAddresses(addresses))
            })
            .ok();
        })
        .detach();
    }

    /// Drops the connection as a lost route does, for tests.
    #[cfg(test)]
    pub fn drop_for_test(&mut self, cx: &mut Context<Self>) {
        let route = self
            .routes
            .in_use
            .clone()
            .unwrap_or_else(|| Route::new(RouteKind::Ssh, "devbox1", "devbox1"));
        self.dropped(&route, "the connection closed", cx);
        self.status = MachineStatus::Connecting;
        self.connection = None;
        self.last_machine_load = None;
        cx.notify();
    }
}

/// The addresses a server says it listens at, as routes keep them: this network's and the
/// tailnet's with its port, and its relay host.
pub(super) fn learned_addresses(status: &NetworkStatus) -> Vec<String> {
    let mut addresses = Vec::new();
    if let Some(port) = status.port {
        addresses.extend(
            status
                .addresses
                .iter()
                .map(|address| join_port(address, port)),
        );
        if let Some(address) = &status.tailscale.address {
            addresses.push(join_port(address, port));
        }
    }
    if let Some(hostname) = status
        .relay
        .hostname
        .as_ref()
        .filter(|_| status.relay.enabled)
    {
        addresses.push(hostname.clone());
    }
    addresses.dedup();
    addresses
}

fn join_port(address: &str, port: u16) -> String {
    if address.contains(':') {
        format!("[{address}]:{port}")
    } else {
        format!("{address}:{port}")
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::network::{RelayStatus, TailscaleStatus};
    use gpui::TestAppContext;

    use super::*;
    use crate::app_settings::{MachineProfile, SavedRoute};
    use crate::machines::MachineId;
    use crate::server_client::connection::ProbeDepth;
    use crate::server_client::{FoundRoute, Retry};

    fn devbox(cx: &mut TestAppContext) -> gpui::Entity<ServerClient> {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(MachineId::Remote(1), "devbox1".into(), cx);
            client.update(cx, |client, _| {
                client.set_transport_for_test(Transport::Ssh("root@devbox1".into()))
            });
            client
        })
    }

    fn profile() -> MachineProfile {
        MachineProfile {
            id: 1,
            target: "root@devbox1".into(),
            enabled: true,
            addresses: vec!["100.101.7.12:7400".into()],
            learned_addresses: vec!["192.168.1.40:7400".into()],
            ..MachineProfile::default()
        }
    }

    fn planned(client: &gpui::Entity<ServerClient>, cx: &mut TestAppContext) -> Vec<RouteKind> {
        client.read_with(cx, |client, _| {
            client
                .connection_plan()
                .routes
                .iter()
                .map(|route| route.kind)
                .collect()
        })
    }

    /// Check Now's ↻ turns for its own tries: not while a machine that's away is tried again by
    /// itself, and no longer once its attempt has ended.
    #[gpui::test]
    fn check_now_checks_until_its_attempt_ends(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let checking =
            |cx: &mut TestAppContext| client.read_with(cx, |client, _| client.is_checking_routes());
        let away = MachineStatus::Reconnecting("no route answered".into());
        client.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Connecting, cx)
        });
        assert!(!checking(cx));

        client.update(cx, |client, cx| client.disconnected(away.clone(), cx));
        let _retries = client.update(cx, |client, _| client.retry_requests_for_test());
        client.update(cx, |client, cx| client.check_routes(cx));
        assert!(checking(cx));
        client.update(cx, |client, cx| client.disconnected(away.clone(), cx));
        assert!(!checking(cx));

        // Connected, it tries each route, over a connection that can end meanwhile.
        let _probes = client.update(cx, |client, _| client.probe_requests_for_test());
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.check_routes(cx);
        });
        assert!(checking(cx));
        client.update(cx, |client, cx| client.disconnected(away, cx));
        assert!(!checking(cx));
    }

    /// The tailnet IP a server says it listens at isn't a second Tailscale route beside the
    /// tailnet name it was paired at; this network's address it learned still is a route.
    #[gpui::test]
    fn a_learned_address_doesnt_double_a_route_it_has(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let profile = MachineProfile {
            addresses: vec!["devbox1.tail7f203f.ts.net".into()],
            learned_addresses: vec!["100.101.7.12:7400".into(), "192.168.1.40:7400".into()],
            ..profile()
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&profile, &RouteKind::DEFAULT_ORDER, cx)
        });
        let routes = client.read_with(cx, |client, _| client.routes());
        assert_eq!(
            routes
                .iter()
                .map(|status| (status.route.kind, status.route.address.as_str()))
                .collect::<Vec<_>>(),
            [
                (RouteKind::ThisNetwork, "192.168.1.40:7400"),
                (RouteKind::Tailscale, "devbox1.tail7f203f.ts.net"),
                (RouteKind::Ssh, "root@devbox1"),
            ]
        );
    }

    fn shown_routes(
        client: &gpui::Entity<ServerClient>,
        cx: &mut TestAppContext,
    ) -> Vec<(RouteKind, String)> {
        client.read_with(cx, |client, _| {
            client
                .routes()
                .iter()
                .map(|status| (status.route.kind, status.route.address.clone()))
                .collect()
        })
    }

    /// A tailnet name it was paired at, found again with its port, is one Tailscale route,
    /// the one found.
    #[gpui::test]
    fn a_paired_name_found_again_is_one_route(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let profile = MachineProfile {
            addresses: vec!["devbox1.tail7f203f.ts.net".into()],
            learned_addresses: Vec::new(),
            ..profile()
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&profile, &RouteKind::DEFAULT_ORDER, cx);
            client.set_found_routes(
                vec![FoundRoute {
                    route: Route::new(
                        RouteKind::Tailscale,
                        "100.101.7.12:7400",
                        "devbox1.tail7f203f.ts.net",
                    ),
                    fingerprint: "ab".into(),
                }],
                cx,
            );
        });
        assert_eq!(
            shown_routes(&client, cx),
            [
                (RouteKind::Tailscale, "100.101.7.12:7400".into()),
                (RouteKind::Ssh, "root@devbox1".into()),
            ]
        );
    }

    /// A machine found on the network again is tried at once: away, it was known to be there
    /// and still waited out up to two minutes. Connected, a way above the one in use in the
    /// user's own order is.
    #[gpui::test]
    fn a_machine_found_again_is_tried_at_once(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let found = |kind, address: &str| FoundRoute {
            route: Route::new(kind, address, address),
            fingerprint: "ab".into(),
        };
        let here = found(RouteKind::ThisNetwork, "192.168.1.40:7400");
        let tailnet = found(RouteKind::Tailscale, "100.101.7.12:7400");
        let profile = MachineProfile {
            addresses: Vec::new(),
            learned_addresses: Vec::new(),
            route_order: Some(vec![RouteKind::Tailscale, RouteKind::ThisNetwork]),
            ..profile()
        };
        let away = MachineStatus::Reconnecting("no route answered".into());
        let waiting = |client: &mut ServerClient| {
            let (retry_now, retries) = futures::channel::oneshot::channel();
            client.retry_now = Some(retry_now);
            retries
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&profile, &RouteKind::DEFAULT_ORDER, cx);
            client.set_status_for_test(away, cx);
            let mut retries = waiting(client);
            client.set_found_routes(vec![here.clone()], cx);
            assert_eq!(retries.try_recv(), Ok(Some(Retry::Found)), "tried now");

            let mut retries = waiting(client);
            client.set_found_routes(Vec::new(), cx);
            assert_eq!(retries.try_recv(), Ok(None), "nothing to try");

            client.set_online_for_test(cx);
            client.routes.in_use = Some(here.route.clone());
            let mut probes = client.probe_requests_for_test();
            client.set_found_routes(vec![here.clone()], cx);
            assert!(probes.try_recv().is_err(), "it's the one in use");
            client.set_found_routes(vec![here, tailnet], cx);
            assert!(probes.try_recv().is_ok(), "the user has it above");
        });
    }

    /// A Cloud Relay below the route in use was connected to every 30 seconds, only to time it.
    #[test]
    fn regular_probes_leave_routes_that_take_a_connection() {
        let this_network = Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "");
        let relay = Route::new(RouteKind::Relay, "t-0123.1lc.uz", "");
        let ssh = Route::new(RouteKind::Ssh, "root@devbox1", "");
        let checked =
            |depth: ProbeDepth| [&this_network, &relay, &ssh].map(|route| depth.checks(route));
        assert_eq!(checked(ProbeDepth::Regular), [true, false, false]);
        assert_eq!(checked(ProbeDepth::Network), [true, true, false]);
        assert_eq!(checked(ProbeDepth::Full), [true, true, true]);
    }

    /// A network's address the server says it listens at now is a route beside the one it
    /// was paired at on another network.
    #[gpui::test]
    fn a_learned_address_on_a_new_network_is_kept(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let profile = MachineProfile {
            addresses: vec!["10.0.0.5:7400".into()],
            learned_addresses: vec!["192.168.1.40:7400".into()],
            ..profile()
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&profile, &RouteKind::DEFAULT_ORDER, cx)
        });
        assert_eq!(
            shown_routes(&client, cx),
            [
                (RouteKind::ThisNetwork, "10.0.0.5:7400".into()),
                (RouteKind::ThisNetwork, "192.168.1.40:7400".into()),
                (RouteKind::Ssh, "root@devbox1".into()),
            ]
        );
    }

    #[gpui::test]
    fn the_plan_follows_the_order_the_pin_and_the_switches(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let default = RouteKind::DEFAULT_ORDER;
        client.update(cx, |client, cx| {
            client.set_route_settings(&profile(), &default, cx)
        });
        // Learned and paired routes join SSH, in the default order.
        assert_eq!(
            planned(&client, cx),
            [RouteKind::ThisNetwork, RouteKind::Tailscale, RouteKind::Ssh]
        );
        assert!(!client.read_with(cx, |client, _| client.has_own_route_order()));

        // Every machine's order puts SSH first.
        let ssh_first = [RouteKind::Ssh, RouteKind::ThisNetwork];
        client.update(cx, |client, cx| {
            client.set_route_settings(&profile(), &ssh_first, cx)
        });
        assert_eq!(
            planned(&client, cx),
            [RouteKind::Ssh, RouteKind::ThisNetwork, RouteKind::Tailscale]
        );

        // A route switched off isn't tried.
        let mut off = profile();
        off.routes_off = vec![SavedRoute {
            kind: RouteKind::ThisNetwork,
            address: "192.168.1.40:7400".into(),
        }];
        client.update(cx, |client, cx| {
            client.set_route_settings(&off, &default, cx)
        });
        assert_eq!(planned(&client, cx), [RouteKind::Tailscale, RouteKind::Ssh]);

        // A route held is the only one tried, and the machine has an order of its own.
        let mut pinned = profile();
        pinned.pinned_route = Some(SavedRoute {
            kind: RouteKind::Tailscale,
            address: "100.101.7.12:7400".into(),
        });
        client.update(cx, |client, cx| {
            client.set_route_settings(&pinned, &default, cx)
        });
        assert_eq!(planned(&client, cx), [RouteKind::Tailscale]);
        assert!(client.read_with(cx, |client, _| client.has_own_route_order()));
        let sources = client.read_with(cx, |client, _| {
            client
                .routes()
                .into_iter()
                .map(|status| status.source)
                .collect::<Vec<_>>()
        });
        assert_eq!(
            sources,
            [
                crate::server_client::RouteSource::Learned,
                crate::server_client::RouteSource::Paired,
                crate::server_client::RouteSource::Typed,
            ]
        );
    }

    /// Reconnect, and a route switched on, try the order from the top rather than the route
    /// last used; an ordinary reconnect starts the route last used at once.
    #[gpui::test]
    fn reconnect_and_a_route_switched_on_follow_the_order(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let tailscale = Route::new(RouteKind::Tailscale, "100.101.7.12:7400", "100.101.7.12");
        let relay = Route::new(
            RouteKind::Relay,
            "t-0123456789ab.1lc.uz",
            "t-0123456789ab.1lc.uz",
        );
        let with_tailscale_off = MachineProfile {
            addresses: vec![tailscale.address.clone(), relay.address.clone()],
            learned_addresses: Vec::new(),
            routes_off: vec![SavedRoute::of(&tailscale)],
            ..profile()
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&with_tailscale_off, &RouteKind::DEFAULT_ORDER, cx);
            client.set_last_route_for_test(&relay);
        });
        // The settings it starts with aren't a change: the relay last used starts at once.
        let next = client.update(cx, |client, _| client.next_attempt_for_test());
        assert_eq!(
            next,
            (
                vec![RouteKind::Relay, RouteKind::Ssh],
                Some(RouteKind::Relay)
            )
        );

        // Tailscale switched on: tried first, not after the relay last used.
        let switched_on = MachineProfile {
            routes_off: Vec::new(),
            ..with_tailscale_off.clone()
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&switched_on, &RouteKind::DEFAULT_ORDER, cx)
        });
        let next = client.update(cx, |client, _| client.next_attempt_for_test());
        assert_eq!(
            next,
            (
                vec![RouteKind::Tailscale, RouteKind::Relay, RouteKind::Ssh],
                None
            )
        );

        // Reconnect does the same.
        let next = client.update(cx, |client, _| client.next_attempt_for_test());
        assert_eq!(next.1, Some(RouteKind::Relay));
        client.update(cx, |client, cx| client.reconnect(cx));
        let next = client.update(cx, |client, _| client.next_attempt_for_test());
        assert_eq!(next.1, None);
    }

    /// A route switched off while in use is left, and the drop that follows tries the order,
    /// not the routes that answered last.
    #[gpui::test]
    fn a_route_switched_off_in_use_is_left(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let relay = Route::new(
            RouteKind::Relay,
            "t-0123456789ab.1lc.uz",
            "t-0123456789ab.1lc.uz",
        );
        let with_relay = MachineProfile {
            addresses: vec![relay.address.clone()],
            ..profile()
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&with_relay, &RouteKind::DEFAULT_ORDER, cx);
            client.set_routes_for_test(Vec::new(), Some(relay.clone()), Vec::new(), cx);
            client.set_online_for_test(cx);
        });
        assert!(!client.read_with(cx, |client, _| client.is_left_behind(&relay)));
        let mut probe_requests = client.update(cx, |client, _| client.probe_requests_for_test());
        let relay_off = MachineProfile {
            routes_off: vec![SavedRoute::of(&relay)],
            ..with_relay
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&relay_off, &RouteKind::DEFAULT_ORDER, cx)
        });
        assert_eq!(probe_requests.try_recv().ok(), Some(false));
        assert!(client.read_with(cx, |client, _| client.is_left_behind(&relay)));
        client.update(cx, |client, cx| {
            client.dropped(&relay, "its route was switched off", cx)
        });
        assert!(!client.read_with(cx, |client, _| client.routes.prefer_answered));
        let next = client.update(cx, |client, _| client.next_attempt_for_test());
        assert_eq!(next, (vec![RouteKind::ThisNetwork, RouteKind::Ssh], None));
    }

    #[gpui::test]
    fn a_drop_is_quiet_for_five_seconds(cx: &mut TestAppContext) {
        let client = devbox(cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        assert!(!client.read_with(cx, |client, _| client.shows_offline()));
        client.update(cx, |client, cx| client.drop_for_test(cx));
        assert!(client.read_with(cx, |client, _| client.is_switching()));
        assert!(!client.read_with(cx, |client, _| client.shows_offline()));
        // The routes that answered go first on the next attempt.
        assert!(client.read_with(cx, |client, _| client.routes.prefer_answered));
        cx.executor().advance_clock(QUIET_WHILE_SWITCHING);
        cx.run_until_parked();
        assert!(client.read_with(cx, |client, _| client.shows_offline()));
        let changes = client.read_with(cx, |client, _| client.route_changes());
        assert_eq!(changes.len(), 1);
        assert!(
            changes[0].text.starts_with("lost SSH"),
            "{}",
            changes[0].text
        );
    }

    #[test]
    fn learns_this_network_the_tailnet_and_the_relay() {
        let status = NetworkStatus {
            port: Some(7400),
            addresses: vec!["192.168.1.40".into()],
            tailscale: TailscaleStatus {
                address: Some("100.101.7.12".into()),
                ..TailscaleStatus::default()
            },
            relay: RelayStatus {
                enabled: true,
                hostname: Some("t-0123456789ab.1lc.uz".into()),
                ..RelayStatus::default()
            },
            ..NetworkStatus::default()
        };
        assert_eq!(
            learned_addresses(&status),
            [
                "192.168.1.40:7400",
                "100.101.7.12:7400",
                "t-0123456789ab.1lc.uz"
            ]
        );
        let kinds: Vec<RouteKind> = learned_addresses(&status)
            .iter()
            .map(|address| super::super::routes::saved_route(address).kind)
            .collect();
        assert_eq!(
            kinds,
            [
                RouteKind::ThisNetwork,
                RouteKind::Tailscale,
                RouteKind::Relay
            ]
        );
    }
}
