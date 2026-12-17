//! Routes that flap (t3code's anti-flapping, its connection supervisor at eb79ee10d): a route
//! that connects and drops again before the connection settled is cooled down for five
//! minutes, so the next attempt goes to the next route rather than looping on it. A route is
//! cooled once it drops early twice in a row, or at once when the probe had moved up to it.
//!
//! The user's order still holds otherwise: while it cools, the route counts as failed. An
//! attempt tries it only once every other route failed (t3code's cooled tier, so a machine
//! whose only working route flaps is still reached), and the probe doesn't move up to it.
//! Once its cooldown ends it's in its place in the order again, and the probe that follows at
//! once moves back up to it if it connects. Reconnect, Check Now and the user's own changes to
//! the routes clear every cooldown: they ask for the order as it is, now.

use std::collections::HashMap;
use std::time::Duration;

use agentz_client::routes::Route;
use gpui::Context;
use web_time::Instant;

use super::{STABLE_CONNECTION_PERIOD, ServerClient};

/// How long a route that flapped is tried last (t3code's `BETTER_ROUTE_COOLDOWN_MS`).
pub(super) const COOLDOWN: Duration = Duration::from_secs(5 * 60);

/// The routes cooling down, and the route that last dropped early.
#[derive(Default)]
pub(super) struct Cooldowns {
    until: HashMap<Route, Instant>,
    /// The route that last dropped before its connection settled, and how many times in a
    /// row it did; a connection that settles clears it.
    early_drops: Option<(Route, u32)>,
}

/// What a drop means for the next attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Flap {
    /// The route was cooled down now.
    pub(super) cooled: bool,
    /// The next attempt starts at once, as after any drop (`design/connections`, topic 5 A),
    /// unless the route keeps dropping early with no other route to go to: then it waits
    /// out the backoff, so a server that keeps dropping isn't hammered.
    pub(super) at_once: bool,
}

impl Cooldowns {
    pub(super) fn is_cooling(&self, route: &Route, now: Instant) -> bool {
        self.until.get(route).is_some_and(|until| *until > now)
    }

    pub(super) fn clear(&mut self) {
        self.until.clear();
        self.early_drops = None;
    }

    /// `routes` in their order, the ones cooling down after the others.
    pub(super) fn cooled_last(&self, routes: Vec<Route>, now: Instant) -> Vec<Route> {
        let (mut ready, cooling): (Vec<Route>, Vec<Route>) = routes
            .into_iter()
            .partition(|route| !self.is_cooling(route, now));
        ready.extend(cooling);
        ready
    }

    /// The connection over `route` dropped `connected_for` after it connected. `moved_up`:
    /// the probe had moved up to it. `routes`: those an attempt tries.
    pub(super) fn dropped(
        &mut self,
        route: &Route,
        connected_for: Duration,
        moved_up: bool,
        routes: &[Route],
        now: Instant,
    ) -> Flap {
        self.until.retain(|_, until| *until > now);
        // t3code's "stable" is the time that resets its backoff; so it is here.
        if connected_for >= STABLE_CONNECTION_PERIOD {
            self.early_drops = None;
            return Flap {
                cooled: false,
                at_once: true,
            };
        }
        let drops = match &mut self.early_drops {
            Some((dropped, drops)) if dropped == route => {
                *drops += 1;
                *drops
            }
            _ => {
                self.early_drops = Some((route.clone(), 1));
                1
            }
        };
        if !moved_up && drops < 2 {
            return Flap {
                cooled: false,
                at_once: true,
            };
        }
        // With one route there's nothing to go to instead.
        let cooled = routes.len() > 1;
        if cooled {
            self.until.insert(route.clone(), now + COOLDOWN);
        }
        let another = routes
            .iter()
            .any(|other| other != route && !self.is_cooling(other, now));
        Flap {
            cooled,
            at_once: another,
        }
    }
}

impl ServerClient {
    /// The connection over `route` dropped, `connected_for` after it connected, which the
    /// probe had moved up to with `moved_up`: a route that flapped is cooled down, noted in
    /// the route changes, and once its cooldown ends the routes above the one in use are
    /// tried, so the connection moves back up to it as soon as it works.
    pub(super) fn note_flap(
        &mut self,
        route: &Route,
        connected_for: Duration,
        moved_up: bool,
        cx: &mut Context<Self>,
    ) -> Flap {
        let routes = self.routes_to_try();
        let flap = self.routes.cooldowns.dropped(
            route,
            connected_for,
            moved_up,
            &routes,
            Instant::now(),
        );
        if flap.cooled {
            self.note_route_change(
                format!(
                    "{} {} dropped {} seconds after connecting: tried last for {} minutes",
                    route.kind.label(),
                    route.shown,
                    connected_for.as_secs(),
                    COOLDOWN.as_secs() / 60
                ),
                cx,
            );
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(COOLDOWN).await;
                this.update(cx, |this, _| {
                    if this.is_online()
                        && let Some(probe_now) = &this.routes.probe_now
                    {
                        probe_now.unbounded_send(false).ok();
                    }
                })
                .ok();
            })
            .detach();
        }
        flap
    }

    /// The user asked for the routes as they are now (Reconnect, Check Now, a change to the
    /// routes): no route is tried last for having flapped.
    pub(super) fn clear_cooldowns(&mut self) {
        self.routes.cooldowns.clear();
    }

    /// Whether `route` is tried last for having flapped, for tests.
    #[cfg(test)]
    pub(crate) fn is_cooling_for_test(&self, route: &Route) -> bool {
        self.routes.cooldowns.is_cooling(route, Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use agentz_client::routes::RouteKind;
    use agentz_protocol::spaces::SpacesSnapshot;
    use gpui::{Entity, TestAppContext};

    use super::*;
    use crate::app_settings::MachineProfile;
    use crate::machines::MachineId;
    use crate::server_client::Transport;

    fn lan() -> Route {
        Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "192.168.1.40")
    }

    fn tailscale() -> Route {
        Route::new(RouteKind::Tailscale, "100.101.7.12:7400", "devbox1.ts.net")
    }

    fn ssh() -> Route {
        Route::new(RouteKind::Ssh, "root@devbox1", "root@devbox1")
    }

    const EARLY: Duration = Duration::from_secs(4);

    /// One early drop is tried again at once on the same route; a second in a row cools it,
    /// and the next attempt tries it after the others until the cooldown ends.
    #[test]
    fn a_route_that_drops_early_twice_is_tried_last_for_a_while() {
        let routes = vec![lan(), tailscale(), ssh()];
        let now = Instant::now();
        let mut cooldowns = Cooldowns::default();
        let flap = cooldowns.dropped(&lan(), EARLY, false, &routes, now);
        assert_eq!(
            flap,
            Flap {
                cooled: false,
                at_once: true
            }
        );
        assert_eq!(cooldowns.cooled_last(routes.clone(), now), routes);

        let flap = cooldowns.dropped(&lan(), EARLY, false, &routes, now);
        assert_eq!(
            flap,
            Flap {
                cooled: true,
                at_once: true
            }
        );
        assert!(cooldowns.is_cooling(&lan(), now));
        assert_eq!(
            cooldowns.cooled_last(routes.clone(), now),
            [tailscale(), ssh(), lan()]
        );

        // Its cooldown over, it's in its place again.
        let later = now + COOLDOWN;
        assert!(!cooldowns.is_cooling(&lan(), later));
        assert_eq!(cooldowns.cooled_last(routes.clone(), later), routes);
    }

    /// A connection that settled clears the count: drops far apart aren't flapping.
    #[test]
    fn drops_after_the_connection_settled_arent_flapping() {
        let routes = vec![lan(), tailscale()];
        let now = Instant::now();
        let mut cooldowns = Cooldowns::default();
        cooldowns.dropped(&lan(), EARLY, false, &routes, now);
        cooldowns.dropped(&lan(), STABLE_CONNECTION_PERIOD, false, &routes, now);
        let flap = cooldowns.dropped(&lan(), EARLY, false, &routes, now);
        assert!(!flap.cooled);
        // Another route dropping between them starts its own count.
        cooldowns.dropped(&tailscale(), EARLY, false, &routes, now);
        let flap = cooldowns.dropped(&lan(), EARLY, false, &routes, now);
        assert!(!flap.cooled);
    }

    /// The probe moved up to a route that then dropped early: it's cooled at once, so the
    /// connection doesn't bounce between it and the route below.
    #[test]
    fn a_route_moved_up_to_that_drops_early_is_cooled_at_once() {
        let routes = vec![lan(), tailscale()];
        let now = Instant::now();
        let mut cooldowns = Cooldowns::default();
        let flap = cooldowns.dropped(&lan(), EARLY, true, &routes, now);
        assert_eq!(
            flap,
            Flap {
                cooled: true,
                at_once: true
            }
        );
    }

    /// With one route, or every other route cooling too, there's nowhere else to go: the next
    /// attempt waits out the backoff instead of reconnecting at once.
    #[test]
    fn with_nowhere_else_to_go_the_backoff_holds() {
        let now = Instant::now();
        let mut cooldowns = Cooldowns::default();
        let only = vec![ssh()];
        cooldowns.dropped(&ssh(), EARLY, false, &only, now);
        let flap = cooldowns.dropped(&ssh(), EARLY, false, &only, now);
        assert_eq!(
            flap,
            Flap {
                cooled: false,
                at_once: false
            }
        );

        let routes = vec![lan(), tailscale()];
        cooldowns.dropped(&lan(), EARLY, true, &routes, now);
        let flap = cooldowns.dropped(&tailscale(), EARLY, true, &routes, now);
        assert_eq!(
            flap,
            Flap {
                cooled: true,
                at_once: false
            }
        );
        // Every route cooling, they're tried in their order.
        assert_eq!(cooldowns.cooled_last(routes.clone(), now), routes);
        cooldowns.clear();
        assert!(!cooldowns.is_cooling(&lan(), now));
    }

    fn devbox(cx: &mut TestAppContext) -> Entity<ServerClient> {
        let client = cx.update(|cx| {
            crate::init_for_test(cx);
            let client = ServerClient::new_for_test(
                MachineId::Remote(1),
                "devbox1".into(),
                SpacesSnapshot::default(),
                cx,
            );
            client.update(cx, |client, _| {
                client.set_transport_for_test(Transport::Ssh("root@devbox1".into()))
            });
            client
        });
        client.update(cx, |client, cx| {
            client.set_route_settings(&profile(), &RouteKind::DEFAULT_ORDER, cx);
            client.set_routes_for_test(Vec::new(), Some(lan()), Vec::new(), cx);
            client.set_online_for_test(cx);
        });
        client
    }

    fn profile() -> MachineProfile {
        MachineProfile {
            id: 1,
            target: "root@devbox1".into(),
            enabled: true,
            addresses: vec![tailscale().address],
            learned_addresses: vec![lan().address],
            ..MachineProfile::default()
        }
    }

    fn next_attempt(
        client: &Entity<ServerClient>,
        cx: &mut TestAppContext,
    ) -> (Vec<RouteKind>, Option<RouteKind>) {
        client.update(cx, |client, _| client.next_attempt_for_test())
    }

    /// This network flaps: the next attempt tries it after Tailscale and SSH, not first as the
    /// route last used, the change is noted, and once its cooldown ends the routes above the
    /// one in use are tried, to move back up to it.
    #[gpui::test]
    fn a_flapping_route_is_tried_last_until_its_cooldown_ends(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let mut probes = client.update(cx, |client, _| client.probe_requests_for_test());
        client.update(cx, |client, _| client.set_last_route_for_test(&lan()));
        assert_eq!(
            next_attempt(&client, cx),
            (
                vec![RouteKind::ThisNetwork, RouteKind::Tailscale, RouteKind::Ssh],
                Some(RouteKind::ThisNetwork)
            )
        );
        let flaps = client.update(cx, |client, cx| {
            [
                client.note_flap(&lan(), EARLY, false, cx),
                client.note_flap(&lan(), EARLY, false, cx),
            ]
        });
        assert_eq!(
            flaps.map(|flap| flap.cooled),
            [false, true],
            "the second early drop in a row cools it"
        );
        assert_eq!(
            next_attempt(&client, cx),
            (
                vec![RouteKind::Tailscale, RouteKind::Ssh, RouteKind::ThisNetwork],
                None
            )
        );
        let changes = client.read_with(cx, |client, _| client.route_changes());
        assert!(
            changes[0]
                .text
                .starts_with("This network 192.168.1.40 dropped 4 seconds after connecting"),
            "{}",
            changes[0].text
        );
        assert!(probes.try_recv().is_err());
        cx.executor().advance_clock(COOLDOWN);
        cx.run_until_parked();
        assert_eq!(probes.try_recv().ok(), Some(false));
    }

    /// Reconnect, Check Now and the user's own changes to the routes try them as they are,
    /// the route that flapped included; an address learned by itself keeps the cooldown.
    #[gpui::test]
    fn the_users_asks_clear_the_cooldowns(cx: &mut TestAppContext) {
        let client = devbox(cx);
        let cool = |client: &Entity<ServerClient>, cx: &mut TestAppContext| {
            client.update(cx, |client, cx| {
                client.note_flap(&lan(), EARLY, true, cx);
                assert!(client.is_cooling_for_test(&lan()));
            })
        };
        let cooling = |client: &Entity<ServerClient>, cx: &mut TestAppContext| {
            client.read_with(cx, |client, _| client.is_cooling_for_test(&lan()))
        };

        cool(&client, cx);
        client.update(cx, |client, cx| client.reconnect(cx));
        assert!(!cooling(&client, cx));

        cool(&client, cx);
        client.update(cx, |client, _| client.check_routes());
        assert!(!cooling(&client, cx));

        cool(&client, cx);
        let learned_more = MachineProfile {
            learned_addresses: vec![lan().address, "10.0.0.5:7400".into()],
            ..profile()
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&learned_more, &RouteKind::DEFAULT_ORDER, cx)
        });
        assert!(cooling(&client, cx));
        let reordered = MachineProfile {
            route_order: Some(vec![RouteKind::Tailscale, RouteKind::ThisNetwork]),
            ..learned_more
        };
        client.update(cx, |client, cx| {
            client.set_route_settings(&reordered, &RouteKind::DEFAULT_ORDER, cx)
        });
        assert!(!cooling(&client, cx));
    }
}
