//! What a browser tries over a machine's routes (`web.rs`), apart from the browser so it's
//! tested natively: only the routes it can get in at (the relay with the account's access,
//! the others with the device token it paired with there), and while connected, the routes
//! above the one in use to move up to, and with Check Now those below it, each noted with its
//! round trip or why it didn't answer.

use std::time::Duration;

use agentz_client::routes::{Route, RouteKind};

use super::connection::ProbeNote;
use super::routes::RouteFailure;

/// A route a browser can get in at, with the device token it holds there; the relay takes
/// the account's access instead.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Usable {
    pub(super) route: Route,
    pub(super) token: Option<String>,
}

/// The network routes of `routes`, in their order, that a browser can get in at:
/// `token_for` gives the token it holds for an address.
pub(super) fn usable_routes(
    routes: &[Route],
    has_relay_access: bool,
    token_for: impl Fn(&str) -> Option<String>,
) -> Vec<Usable> {
    routes
        .iter()
        .filter(|route| route.kind.is_network())
        .filter_map(|route| {
            if route.kind == RouteKind::Relay {
                return has_relay_access.then(|| Usable {
                    route: route.clone(),
                    token: None,
                });
            }
            Some(Usable {
                route: route.clone(),
                token: Some(token_for(&route.address)?),
            })
        })
        .collect()
}

/// What a probe tries while connected over a route.
#[derive(Debug, PartialEq)]
pub(super) struct ProbeSteps {
    /// How many of the usable routes are above the one in use, tried to move up to: every
    /// one when it's no longer to be tried (switched off, or another held), so it's left.
    pub(super) above: usize,
    /// The usable routes below it, checked with a connection and a ping (Check Now).
    pub(super) checked: Vec<usize>,
}

/// The routes to try while connected over `in_use`; `full` is Check Now's.
pub(super) fn probe_steps(usable: &[Usable], in_use: &Route, full: bool) -> ProbeSteps {
    let current = usable.iter().position(|usable| usable.route == *in_use);
    ProbeSteps {
        above: current.unwrap_or(usable.len()),
        checked: match current {
            Some(current) if full => (current + 1..usable.len()).collect(),
            _ => Vec::new(),
        },
    }
}

/// What a route's line notes of a check: its round trip, or why it didn't answer.
pub(super) fn check_note(route: Route, checked: Result<Duration, RouteFailure>) -> ProbeNote {
    match checked {
        Ok(round_trip) => ProbeNote {
            route,
            answers: true,
            round_trip: Some(round_trip),
            failure: None,
        },
        Err(failure) => ProbeNote {
            route,
            answers: false,
            round_trip: None,
            failure: Some(failure),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tailscale() -> Route {
        Route::new(
            RouteKind::Tailscale,
            "mac.tail7f203f.ts.net",
            "mac.tail7f203f.ts.net",
        )
    }

    fn relay() -> Route {
        Route::new(
            RouteKind::Relay,
            "t-0123456789ab.1lc.uz",
            "t-0123456789ab.1lc.uz",
        )
    }

    fn lan() -> Route {
        Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "192.168.1.40")
    }

    fn token_for_tailscale(address: &str) -> Option<String> {
        (address == "mac.tail7f203f.ts.net").then(|| "token".to_string())
    }

    /// A browser tries the relay with the account's access, and the others only where it
    /// holds a token; never SSH.
    #[test]
    fn a_browser_uses_the_relay_and_routes_it_holds_a_token_for() {
        let ssh = Route::new(RouteKind::Ssh, "root@mac", "root@mac");
        let routes = [lan(), tailscale(), relay(), ssh];
        let usable = usable_routes(&routes, true, token_for_tailscale);
        assert_eq!(
            usable,
            [
                Usable {
                    route: tailscale(),
                    token: Some("token".into()),
                },
                Usable {
                    route: relay(),
                    token: None,
                },
            ]
        );
        let signed_out = usable_routes(&routes, false, token_for_tailscale);
        assert_eq!(signed_out.len(), 1);
    }

    /// On the relay with Tailscale switched on above it, Tailscale is tried to move up to; on
    /// Tailscale, nothing is above, and Check Now checks the relay below.
    #[test]
    fn a_probe_tries_the_routes_above_and_checks_those_below() {
        let usable = usable_routes(&[tailscale(), relay()], true, token_for_tailscale);
        assert_eq!(
            probe_steps(&usable, &relay(), false),
            ProbeSteps {
                above: 1,
                checked: Vec::new(),
            }
        );
        assert_eq!(
            probe_steps(&usable, &tailscale(), false),
            ProbeSteps {
                above: 0,
                checked: Vec::new(),
            }
        );
        assert_eq!(
            probe_steps(&usable, &tailscale(), true),
            ProbeSteps {
                above: 0,
                checked: vec![1],
            }
        );
        // The relay switched off while in use: every route left is tried, so it's left.
        let without_relay = usable_routes(&[tailscale()], true, token_for_tailscale);
        assert_eq!(
            probe_steps(&without_relay, &relay(), false),
            ProbeSteps {
                above: 1,
                checked: Vec::new(),
            }
        );
    }

    #[test]
    fn a_check_notes_its_round_trip_or_why_not() {
        let answered = check_note(relay(), Ok(Duration::from_millis(42)));
        assert!(answered.answers);
        assert_eq!(answered.round_trip, Some(Duration::from_millis(42)));
        let failed = check_note(
            tailscale(),
            Err(RouteFailure {
                reason: "mac.tail7f203f.ts.net didn't answer".into(),
                needs_pairing: false,
            }),
        );
        assert!(!failed.answers);
        assert_eq!(failed.round_trip, None);
        assert_eq!(
            failed.failure.map(|failure| failure.reason),
            Some("mac.tail7f203f.ts.net didn't answer".into())
        );
    }
}
