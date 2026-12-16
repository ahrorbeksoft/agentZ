//! A machine's routes (design/network-access, round topic 1 A, t3code's environment routes):
//! the ways one machine is reached (its socket on this machine, this network, Tailscale, SSH),
//! tried in that order, each within a short deadline, keeping the first that connects. While
//! on a lower one, the app tries the higher ones again now and then, and moves up to the first
//! that connects. What connects is the caller's: here is only the order and the deadlines.
//! A browser reaches a machine at the one address it paired with, so it takes only the types.
//! The order is the user's (design/connections, topics 3 C and 4 B): a default for every
//! machine, which a machine's own replaces; [`ordered_by`] sorts by it.

#[cfg(not(target_family = "wasm"))]
use std::future::Future;
use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
use anyhow::{Result, anyhow};

/// How a route reaches the machine, in the order they're tried by default.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RouteKind {
    /// The server's socket, on this machine.
    Local,
    ThisNetwork,
    Tailscale,
    /// Managed Cloudflare Tunnel via `agent.1lc.uz` (`wss://t-<id>.1lc.uz/connect`).
    Relay,
    Ssh,
}

impl RouteKind {
    /// The order every machine's routes are tried in until it's changed. The socket isn't in
    /// it: it's this Mac's only route.
    pub const DEFAULT_ORDER: [RouteKind; 4] = [
        RouteKind::ThisNetwork,
        RouteKind::Tailscale,
        RouteKind::Relay,
        RouteKind::Ssh,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RouteKind::Local => "Local",
            RouteKind::ThisNetwork => "This network",
            RouteKind::Tailscale => "Tailscale",
            RouteKind::Relay => "Relay",
            RouteKind::Ssh => "SSH",
        }
    }

    /// How long connecting over it may take before the next is tried. The socket and SSH
    /// bound their own handshakes (SSH may first install the server).
    pub fn deadline(self) -> Option<Duration> {
        match self {
            RouteKind::Local | RouteKind::Ssh => None,
            RouteKind::ThisNetwork => Some(Duration::from_secs(3)),
            RouteKind::Tailscale => Some(Duration::from_secs(5)),
            RouteKind::Relay => Some(Duration::from_secs(8)),
        }
    }

    /// Whether it goes through the network listener, with a device's token.
    pub fn is_network(self) -> bool {
        matches!(
            self,
            RouteKind::ThisNetwork | RouteKind::Tailscale | RouteKind::Relay
        )
    }
}

/// One way to a machine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Route {
    pub kind: RouteKind,
    /// What's connected to: `host:port` on the network, the SSH target, or nothing for the
    /// socket.
    pub address: String,
    /// What's shown for it: "192.168.1.40", "devbox1.tail4c2e.ts.net", "devbox1".
    pub shown: String,
}

impl Route {
    pub fn new(kind: RouteKind, address: impl Into<String>, shown: impl Into<String>) -> Self {
        Self {
            kind,
            address: address.into(),
            shown: shown.into(),
        }
    }

    /// Whether it's reached over a secure WebSocket, as a browser reaches it: a Cloud Relay,
    /// or a name `tailscale serve` serves with no port (`web_address::connect_url`), rather
    /// than `host:port` with the server's own certificate.
    pub fn is_websocket(&self) -> bool {
        match self.kind {
            RouteKind::Relay => true,
            RouteKind::ThisNetwork | RouteKind::Tailscale => {
                let has_port = self.address.rsplit_once(':').is_some_and(|(_, port)| {
                    !port.is_empty() && port.chars().all(|character| character.is_ascii_digit())
                });
                match self.address.split_once("://") {
                    Some((scheme, _)) => matches!(scheme, "wss" | "https" | "ws" | "http"),
                    None => !has_port && self.address.parse::<std::net::IpAddr>().is_err(),
                }
            }
            RouteKind::Local | RouteKind::Ssh => false,
        }
    }
}

/// The routes in the default order, each address once.
pub fn ordered(routes: Vec<Route>) -> Vec<Route> {
    ordered_by(routes, &RouteKind::DEFAULT_ORDER)
}

/// The routes with their kinds in `order` (kinds it leaves out after, in the default order;
/// the socket always first), each address once.
pub fn ordered_by(mut routes: Vec<Route>, order: &[RouteKind]) -> Vec<Route> {
    let rank = |kind: RouteKind| -> (usize, RouteKind) {
        if kind == RouteKind::Local {
            return (0, kind);
        }
        let position = order
            .iter()
            .position(|ordered| *ordered == kind)
            .unwrap_or(order.len());
        (1 + position, kind)
    };
    // Stable, so routes of a kind keep the order they were found in.
    routes.sort_by_key(|route| rank(route.kind));
    let mut seen = std::collections::HashSet::new();
    routes.retain(|route| seen.insert((route.kind, route.address.clone())));
    routes
}

/// An order with every kind once: `order`'s first, then the rest in the default order.
pub fn complete_order(order: &[RouteKind]) -> Vec<RouteKind> {
    let mut complete: Vec<RouteKind> = Vec::new();
    for kind in order.iter().chain(RouteKind::DEFAULT_ORDER.iter()) {
        if *kind != RouteKind::Local && !complete.contains(kind) {
            complete.push(*kind);
        }
    }
    complete
}

#[cfg(not(target_family = "wasm"))]
/// What came of trying routes: the first that connected, by its index, and why each tried
/// before it didn't.
pub struct Attempt<T> {
    pub connected: Option<(usize, T)>,
    pub failures: Vec<(usize, anyhow::Error)>,
}

#[cfg(not(target_family = "wasm"))]
impl<T> Attempt<T> {
    /// The last failure's error, for a machine none of whose routes connected.
    pub fn error(&self) -> Option<&anyhow::Error> {
        self.failures.last().map(|(_, error)| error)
    }
}

#[cfg(not(target_family = "wasm"))]
/// Tries `routes` in order, each within its deadline, until one connects.
pub async fn connect_first<T, Connect, Connecting>(
    routes: &[Route],
    mut connect: Connect,
) -> Attempt<T>
where
    Connect: FnMut(usize, &Route) -> Connecting,
    Connecting: Future<Output = Result<T>>,
{
    let mut failures = Vec::new();
    for (index, route) in routes.iter().enumerate() {
        let connecting = connect(index, route);
        let result = match route.kind.deadline() {
            Some(deadline) => tokio::time::timeout(deadline, connecting)
                .await
                .unwrap_or_else(|_| {
                    Err(anyhow!(
                        "{} didn't answer within {} seconds",
                        route.shown,
                        deadline.as_secs()
                    ))
                }),
            None => connecting.await,
        };
        match result {
            Ok(connected) => {
                return Attempt {
                    connected: Some((index, connected)),
                    failures,
                };
            }
            Err(error) => failures.push((index, error)),
        }
    }
    Attempt {
        connected: None,
        failures,
    }
}

#[cfg(not(target_family = "wasm"))]
/// While connected over `routes[current]`, tries the routes above it in order; the first
/// that connects is the one to move to.
pub async fn move_up<T, Connect, Connecting>(
    routes: &[Route],
    current: usize,
    connect: Connect,
) -> Attempt<T>
where
    Connect: FnMut(usize, &Route) -> Connecting,
    Connecting: Future<Output = Result<T>>,
{
    connect_first(&routes[..current.min(routes.len())], connect).await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use anyhow::bail;

    use super::*;

    #[test]
    fn websocket_routes_are_relays_and_names_without_a_port() {
        let route = |kind, address: &str| Route::new(kind, address, address);
        assert!(route(RouteKind::Relay, "t-0123456789ab.1lc.uz").is_websocket());
        assert!(route(RouteKind::Tailscale, "mac.tail7f203f.ts.net").is_websocket());
        assert!(route(RouteKind::ThisNetwork, "wss://devbox1.example.com").is_websocket());
        assert!(!route(RouteKind::Tailscale, "mac.tail7f203f.ts.net:7400").is_websocket());
        assert!(!route(RouteKind::Tailscale, "100.101.7.12").is_websocket());
        assert!(!route(RouteKind::ThisNetwork, "192.168.1.40:7400").is_websocket());
        assert!(!route(RouteKind::Ssh, "root@devbox1").is_websocket());
    }

    fn routes() -> Vec<Route> {
        ordered(vec![
            Route::new(RouteKind::Ssh, "devbox1", "devbox1"),
            Route::new(
                RouteKind::Tailscale,
                "100.101.7.12:7400",
                "devbox1.tail4c2e.ts.net",
            ),
            Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "192.168.1.40"),
            Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "192.168.1.40"),
        ])
    }

    #[test]
    fn routes_are_tried_this_network_first() {
        let kinds: Vec<RouteKind> = routes().iter().map(|route| route.kind).collect();
        assert_eq!(
            kinds,
            [RouteKind::ThisNetwork, RouteKind::Tailscale, RouteKind::Ssh]
        );
        let with_relay: Vec<RouteKind> = ordered(vec![
            Route::new(RouteKind::Ssh, "devbox1", "devbox1"),
            Route::new(
                RouteKind::Relay,
                "t-abcdef012345.1lc.uz",
                "t-abcdef012345.1lc.uz",
            ),
            Route::new(RouteKind::Tailscale, "100.101.7.12:7400", "devbox1.ts.net"),
            Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "192.168.1.40"),
        ])
        .into_iter()
        .map(|route| route.kind)
        .collect();
        assert_eq!(
            with_relay,
            [
                RouteKind::ThisNetwork,
                RouteKind::Tailscale,
                RouteKind::Relay,
                RouteKind::Ssh,
            ]
        );
    }

    #[test]
    fn a_chosen_order_puts_ssh_first() {
        let kinds: Vec<RouteKind> = ordered_by(routes(), &[RouteKind::Ssh, RouteKind::Tailscale])
            .into_iter()
            .map(|route| route.kind)
            .collect();
        assert_eq!(
            kinds,
            [RouteKind::Ssh, RouteKind::Tailscale, RouteKind::ThisNetwork]
        );
        assert_eq!(
            complete_order(&[RouteKind::Ssh, RouteKind::Ssh]),
            [
                RouteKind::Ssh,
                RouteKind::ThisNetwork,
                RouteKind::Tailscale,
                RouteKind::Relay,
            ]
        );
    }

    /// A fake network: which routes answer, and how long they take.
    #[derive(Clone)]
    struct FakeNetwork {
        answers: Arc<Mutex<Vec<RouteKind>>>,
        hangs: Arc<Mutex<Vec<RouteKind>>>,
        tried: Arc<Mutex<Vec<RouteKind>>>,
    }

    impl FakeNetwork {
        fn new(answers: &[RouteKind]) -> Self {
            Self {
                answers: Arc::new(Mutex::new(answers.to_vec())),
                hangs: Arc::default(),
                tried: Arc::default(),
            }
        }

        fn connect(&self, route: &Route) -> impl Future<Output = Result<RouteKind>> + use<> {
            let kind = route.kind;
            let this = self.clone();
            async move {
                this.tried.lock().expect("lock").push(kind);
                if this.hangs.lock().expect("lock").contains(&kind) {
                    std::future::pending::<()>().await;
                }
                if this.answers.lock().expect("lock").contains(&kind) {
                    Ok(kind)
                } else {
                    bail!("{} refused", kind.label())
                }
            }
        }

        fn tried(&self) -> Vec<RouteKind> {
            std::mem::take(&mut *self.tried.lock().expect("lock"))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_first_that_connects_past_one_that_hangs() {
        let routes = routes();
        let network = FakeNetwork::new(&[RouteKind::Ssh]);
        network
            .hangs
            .lock()
            .expect("lock")
            .push(RouteKind::ThisNetwork);
        let started = tokio::time::Instant::now();
        let attempt = connect_first(&routes, |_, route| network.connect(route)).await;
        let (index, kind) = attempt.connected.expect("SSH connects");
        assert_eq!((index, kind), (2, RouteKind::Ssh));
        // This network's deadline ran out; Tailscale refused at once.
        assert_eq!(started.elapsed(), Duration::from_secs(3));
        let failed: Vec<usize> = attempt.failures.iter().map(|(index, _)| *index).collect();
        assert_eq!(failed, [0, 1]);
        assert!(format!("{:#}", attempt.failures[0].1).contains("didn't answer within 3 seconds"));
        assert_eq!(
            network.tried(),
            [RouteKind::ThisNetwork, RouteKind::Tailscale, RouteKind::Ssh]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn moves_up_once_a_higher_route_answers() {
        let routes = routes();
        let network = FakeNetwork::new(&[RouteKind::Ssh]);
        let attempt = connect_first(&routes, |_, route| network.connect(route)).await;
        let (current, _) = attempt.connected.expect("SSH connects");
        network.tried();

        // Away from home: nothing above SSH answers, and SSH itself isn't tried again.
        let attempt = move_up(&routes, current, |_, route| network.connect(route)).await;
        assert!(attempt.connected.is_none());
        assert_eq!(
            network.tried(),
            [RouteKind::ThisNetwork, RouteKind::Tailscale]
        );

        // Tailscale comes up: it's moved to.
        network
            .answers
            .lock()
            .expect("lock")
            .push(RouteKind::Tailscale);
        let attempt = move_up(&routes, current, |_, route| network.connect(route)).await;
        let (current, kind) = attempt.connected.expect("Tailscale connects");
        assert_eq!((current, kind), (1, RouteKind::Tailscale));

        // Home again: this network is tried above Tailscale, and moved to.
        network
            .answers
            .lock()
            .expect("lock")
            .push(RouteKind::ThisNetwork);
        network.tried();
        let attempt = move_up(&routes, current, |_, route| network.connect(route)).await;
        assert_eq!(network.tried(), [RouteKind::ThisNetwork]);
        let (current, kind) = attempt.connected.expect("this network connects");
        assert_eq!((current, kind), (0, RouteKind::ThisNetwork));

        // On the top route there's nothing to try.
        let attempt = move_up(&routes, current, |_, route| network.connect(route)).await;
        assert!(attempt.connected.is_none() && attempt.failures.is_empty());
        assert!(network.tried().is_empty());
    }
}
