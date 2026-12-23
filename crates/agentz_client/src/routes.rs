//! A machine's routes (design/network-access, round topic 1 A, t3code's environment routes):
//! the ways one machine is reached (its socket on this machine, this network, Tailscale, SSH),
//! tried in that order, each within a short deadline. Each next one starts after a short head
//! start rather than once the one before gave up (Happy Eyeballs, RFC 8305), and the route
//! last used starts at once beside those above it, while SSH, which may install the server,
//! starts only once every route before it failed. The order wins: a route that connects
//! waits a moment for a higher one still trying. While on a lower one, the app tries
//! the higher ones again now and then, and moves up to the first that connects. What connects
//! is the caller's: here is only the order and the deadlines.
//! A browser reaches a machine at the one address it paired with, so it takes only the types.
//! The order is the user's (design/connections, topics 3 C and 4 B): a default for every
//! machine, which a machine's own replaces; [`ordered_by`] sorts by it.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures::stream::FuturesUnordered;
use futures::{FutureExt as _, StreamExt as _};

/// How long a route has to itself before the next one starts too, as RFC 8305's connection
/// attempt delay: long enough that a route that answers (this network, a few milliseconds;
/// a relay, a few round trips) usually wins before another starts, short enough that one
/// that hangs costs little.
pub const HEAD_START: Duration = Duration::from_millis(500);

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

/// What came of trying routes: the first that connected, by its index, and why each tried
/// before it didn't, in the routes' order.
pub struct Attempt<T> {
    pub connected: Option<(usize, T)>,
    pub failures: Vec<(usize, anyhow::Error)>,
}

impl<T> Attempt<T> {
    /// Why none of the machine's routes connected: a server that answered speaking another
    /// protocol, over whichever route, else the last one's error. The machine is there then
    /// and needs an update, whatever keeps the routes after it from connecting.
    pub fn error(&self) -> Option<&anyhow::Error> {
        let mut errors = self.failures.iter().map(|(_, error)| error);
        errors
            .clone()
            .find(|error| crate::protocol_mismatch(error).is_some())
            .or_else(|| errors.next_back())
    }
}

/// `Send` where routes race on a thread pool (the desktop app's tokio runtime); nothing in a
/// browser, whose futures aren't.
#[cfg(not(target_family = "wasm"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_family = "wasm"))]
impl<T: Send> MaybeSend for T {}
#[cfg(target_family = "wasm")]
pub trait MaybeSend {}
#[cfg(target_family = "wasm")]
impl<T> MaybeSend for T {}

#[cfg(not(target_family = "wasm"))]
type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
#[cfg(target_family = "wasm")]
type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;

fn boxed<'a, F: Future + MaybeSend + 'a>(future: F) -> Boxed<'a, F::Output> {
    Box::pin(future)
}

type Trying<'a, T> = Boxed<'a, (usize, Result<T>)>;

/// Tries `routes` in order, each within its deadline, until one connects; the others still
/// trying are dropped. The order is the user's and always wins (their word of December 17,
/// 2026: "use the available first option … if fail then next one"): a route that connects
/// while one above it is still trying is kept only once every route above it has failed or
/// run out its deadline, and a route above it that connects meanwhile wins.
///
/// Each route starts once the one before has had [`HEAD_START`] or failed, but SSH only once
/// nothing else is trying, and the routes after it only once it failed. `first`, the route
/// last used, starts at once beside every route above it, so a reload in the café reaches
/// the relay without waiting out this network's head start, while home again, this network
/// still wins. SSH last used is tried alone first, as it may install the server. Reconnect
/// and a change to the routes pass no `first`. `sleep` is the caller's timer.
pub async fn connect_first<T, Connect, Connecting, Sleep, Sleeping>(
    routes: &[Route],
    first: Option<usize>,
    mut connect: Connect,
    sleep: Sleep,
) -> Attempt<T>
where
    T: MaybeSend,
    Connect: FnMut(usize, &Route) -> Connecting + MaybeSend,
    Connecting: Future<Output = Result<T>> + MaybeSend,
    Sleep: Fn(Duration) -> Sleeping + MaybeSend,
    Sleeping: Future<Output = ()> + MaybeSend,
{
    let first = first.filter(|first| *first < routes.len());
    let at_once: Vec<usize> = match first {
        Some(first) if routes[first].kind == RouteKind::Ssh => vec![first],
        Some(first) => (0..=first)
            .filter(|index| routes[*index].kind != RouteKind::Ssh)
            .collect(),
        None => Vec::new(),
    };
    let mut waiting = (0..routes.len())
        .filter(|index| !at_once.contains(index))
        .peekable();
    let mut trying: FuturesUnordered<Trying<'_, T>> = FuturesUnordered::new();
    let mut in_flight: Vec<usize> = Vec::new();
    let mut ssh_trying = false;
    let mut failures = Vec::new();
    let mut head_start = futures::future::Fuse::terminated();
    for index in &at_once {
        let route = &routes[*index];
        ssh_trying = route.kind == RouteKind::Ssh;
        trying.push(within_deadline(
            *index,
            route,
            connect(*index, route),
            &sleep,
        ));
        in_flight.push(*index);
    }
    if !at_once.is_empty() && !ssh_trying {
        head_start = boxed(sleep(HEAD_START)).fuse();
    }
    // A route that connected, waiting for those above it.
    let mut held: Option<(usize, T)> = None;
    let connected = loop {
        if let Some((held_index, _)) = &held
            && !in_flight.iter().any(|index| index < held_index)
        {
            break held;
        }
        if trying.is_empty() {
            let Some(index) = waiting.next() else {
                break None;
            };
            let route = &routes[index];
            ssh_trying = route.kind == RouteKind::Ssh;
            trying.push(within_deadline(index, route, connect(index, route), &sleep));
            in_flight.push(index);
            head_start = if ssh_trying {
                futures::future::Fuse::terminated()
            } else {
                boxed(sleep(HEAD_START)).fuse()
            };
        }
        futures::select_biased! {
            (index, result) = trying.select_next_some() => {
                in_flight.retain(|trying| *trying != index);
                match result {
                    Ok(connected) => {
                        if held.as_ref().is_none_or(|(held_index, _)| index < *held_index) {
                            held = Some((index, connected));
                        }
                    }
                    Err(error) => failures.push((index, error)),
                }
            },
            () = head_start => {
                let races = held.is_none()
                    && !ssh_trying
                    && waiting.peek().is_some_and(|next| routes[*next].kind != RouteKind::Ssh);
                if races && let Some(index) = waiting.next() {
                    let route = &routes[index];
                    trying.push(within_deadline(index, route, connect(index, route), &sleep));
                    in_flight.push(index);
                    head_start = boxed(sleep(HEAD_START)).fuse();
                }
            }
        }
    };
    failures.sort_by_key(|(index, _)| *index);
    Attempt {
        connected,
        failures,
    }
}

/// `connecting`, failed once the route's deadline passes.
fn within_deadline<'a, T, Sleeping>(
    index: usize,
    route: &Route,
    connecting: impl Future<Output = Result<T>> + MaybeSend + 'a,
    sleep: &impl Fn(Duration) -> Sleeping,
) -> Trying<'a, T>
where
    T: MaybeSend + 'a,
    Sleeping: Future<Output = ()> + MaybeSend + 'a,
{
    let deadline = route
        .kind
        .deadline()
        .map(|deadline| (deadline, route.shown.clone(), sleep(deadline)));
    boxed(async move {
        let result = match deadline {
            Some((deadline, shown, expired)) => {
                futures::select_biased! {
                    result = connecting.fuse() => result,
                    () = expired.fuse() => Err(anyhow!(
                        "{shown} didn't answer within {} seconds",
                        deadline.as_secs()
                    )),
                }
            }
            None => connecting.await,
        };
        (index, result)
    })
}

/// While connected over `routes[current]`, tries the routes above it; the first that
/// connects is the one to move to.
pub async fn move_up<T, Connect, Connecting, Sleep, Sleeping>(
    routes: &[Route],
    current: usize,
    connect: Connect,
    sleep: Sleep,
) -> Attempt<T>
where
    T: MaybeSend,
    Connect: FnMut(usize, &Route) -> Connecting + MaybeSend,
    Connecting: Future<Output = Result<T>> + MaybeSend,
    Sleep: Fn(Duration) -> Sleeping + MaybeSend,
    Sleeping: Future<Output = ()> + MaybeSend,
{
    connect_first(&routes[..current.min(routes.len())], None, connect, sleep).await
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
        /// How long each kind takes to answer or refuse.
        delays: Arc<Mutex<Vec<(RouteKind, Duration)>>>,
        tried: Arc<Mutex<Vec<RouteKind>>>,
    }

    impl FakeNetwork {
        fn new(answers: &[RouteKind]) -> Self {
            Self {
                answers: Arc::new(Mutex::new(answers.to_vec())),
                hangs: Arc::default(),
                delays: Arc::default(),
                tried: Arc::default(),
            }
        }

        fn connect(&self, route: &Route) -> impl Future<Output = Result<RouteKind>> + use<> {
            let kind = route.kind;
            let this = self.clone();
            async move {
                this.tried.lock().expect("lock").push(kind);
                let delay = this
                    .delays
                    .lock()
                    .expect("lock")
                    .iter()
                    .find(|(delayed, _)| *delayed == kind)
                    .map(|(_, delay)| *delay);
                if let Some(delay) = delay {
                    tokio::time::sleep(delay).await;
                }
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

    /// A machine found over the network whose server is older needs an update, though SSH
    /// then fails for reasons of its own.
    #[test]
    fn an_older_server_is_why_nothing_connected() {
        let older = crate::ProtocolMismatch {
            server_protocol: 1,
            server_version: "0.1.0".into(),
        };
        let mut attempt = Attempt::<()> {
            connected: None,
            failures: vec![(0, older.clone().into()), (1, anyhow!("no route to host"))],
        };
        let error = attempt.error().expect("an error");
        assert_eq!(crate::protocol_mismatch(error), Some(&older));
        attempt.failures.remove(0);
        let error = attempt.error().expect("an error");
        assert_eq!(error.to_string(), "no route to host");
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
        let attempt = connect_first(
            &routes,
            None,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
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

    fn routes_with_relay() -> Vec<Route> {
        ordered(vec![
            Route::new(RouteKind::Ssh, "devbox1", "devbox1"),
            Route::new(
                RouteKind::Relay,
                "t-abcdef012345.1lc.uz",
                "t-abcdef012345.1lc.uz",
            ),
            Route::new(RouteKind::Tailscale, "100.101.7.12:7400", "devbox1.ts.net"),
            Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "192.168.1.40"),
        ])
    }

    /// Away from home, this network and Tailscale hang: the relay starts a head start after
    /// each, not once their deadlines ran out, but is kept only once both above it ran out
    /// theirs.
    #[tokio::test(start_paused = true)]
    async fn the_next_route_starts_after_a_head_start() {
        let routes = routes_with_relay();
        let network = FakeNetwork::new(&[RouteKind::Relay, RouteKind::Ssh]);
        network
            .hangs
            .lock()
            .expect("lock")
            .extend([RouteKind::ThisNetwork, RouteKind::Tailscale]);
        let started = tokio::time::Instant::now();
        let attempt = connect_first(
            &routes,
            None,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        let (index, kind) = attempt.connected.expect("the relay connects");
        assert_eq!((index, kind), (2, RouteKind::Relay));
        let tailscale_deadline = RouteKind::Tailscale.deadline().expect("a deadline");
        assert_eq!(started.elapsed(), HEAD_START + tailscale_deadline);
        let failed: Vec<usize> = attempt.failures.iter().map(|(index, _)| *index).collect();
        assert_eq!(failed, [0, 1]);
        assert_eq!(
            network.tried(),
            [
                RouteKind::ThisNetwork,
                RouteKind::Tailscale,
                RouteKind::Relay
            ]
        );
    }

    /// The route last used starts at once beside those above it: home again, this network
    /// still wins over the relay last used.
    #[tokio::test(start_paused = true)]
    async fn the_route_last_used_starts_beside_those_above() {
        let routes = routes_with_relay();
        let network = FakeNetwork::new(&[RouteKind::ThisNetwork, RouteKind::Relay]);
        let started = tokio::time::Instant::now();
        let attempt = connect_first(
            &routes,
            Some(2),
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(attempt.connected.map(|(index, _)| index), Some(0));
        assert_eq!(started.elapsed(), Duration::ZERO);
        assert_eq!(network.tried(), [RouteKind::ThisNetwork]);

        // In the café: this network and Tailscale refuse, and the relay is kept at once.
        network
            .answers
            .lock()
            .expect("lock")
            .retain(|kind| *kind == RouteKind::Relay);
        let started = tokio::time::Instant::now();
        let attempt = connect_first(
            &routes,
            Some(2),
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(attempt.connected.map(|(index, _)| index), Some(2));
        assert_eq!(started.elapsed(), Duration::ZERO);
        let failed: Vec<usize> = attempt.failures.iter().map(|(index, _)| *index).collect();
        assert_eq!(failed, [0, 1]);

        // This network hangs: the relay, above which it is, waits out its deadline.
        network
            .hangs
            .lock()
            .expect("lock")
            .push(RouteKind::ThisNetwork);
        network.tried();
        let started = tokio::time::Instant::now();
        let attempt = connect_first(
            &routes,
            Some(2),
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(attempt.connected.map(|(index, _)| index), Some(2));
        assert_eq!(Some(started.elapsed()), RouteKind::ThisNetwork.deadline());

        // Gone, the relay fails at once, and SSH follows once nothing else is trying.
        network.hangs.lock().expect("lock").clear();
        network.answers.lock().expect("lock").push(RouteKind::Ssh);
        network
            .answers
            .lock()
            .expect("lock")
            .retain(|kind| *kind != RouteKind::Relay);
        network.tried();
        let attempt = connect_first(
            &routes,
            Some(2),
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(attempt.connected.map(|(index, _)| index), Some(3));
        let failed: Vec<usize> = attempt.failures.iter().map(|(index, _)| *index).collect();
        assert_eq!(failed, [0, 1, 2]);
    }

    fn tailscale_and_relay() -> Vec<Route> {
        ordered(vec![
            Route::new(
                RouteKind::Relay,
                "t-abcdef012345.1lc.uz",
                "t-abcdef012345.1lc.uz",
            ),
            Route::new(RouteKind::Tailscale, "100.101.7.12:7400", "devbox1.ts.net"),
        ])
    }

    /// The relay last used answers first, but Tailscale, above it, wins whenever it answers
    /// within its deadline.
    #[tokio::test(start_paused = true)]
    async fn a_higher_route_that_answers_wins() {
        let routes = tailscale_and_relay();
        let network = FakeNetwork::new(&[RouteKind::Tailscale, RouteKind::Relay]);
        network.delays.lock().expect("lock").extend([
            (RouteKind::Relay, Duration::from_millis(50)),
            (RouteKind::Tailscale, Duration::from_millis(250)),
        ]);
        let started = tokio::time::Instant::now();
        let attempt = connect_first(
            &routes,
            Some(1),
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(
            attempt.connected.map(|(_, kind)| kind),
            Some(RouteKind::Tailscale)
        );
        assert_eq!(started.elapsed(), Duration::from_millis(250));

        network.delays.lock().expect("lock")[1].1 = Duration::from_secs(4);
        let started = tokio::time::Instant::now();
        let attempt = connect_first(
            &routes,
            Some(1),
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(
            attempt.connected.map(|(_, kind)| kind),
            Some(RouteKind::Tailscale)
        );
        assert_eq!(started.elapsed(), Duration::from_secs(4));
    }

    /// Reconnect and a route switched on try the order from the top, with no route last
    /// used: Tailscale, just switched on, is tried first and kept, and the relay never starts.
    #[tokio::test(start_paused = true)]
    async fn with_no_route_last_used_the_order_goes_from_the_top() {
        let routes = tailscale_and_relay();
        let network = FakeNetwork::new(&[RouteKind::Tailscale, RouteKind::Relay]);
        network
            .delays
            .lock()
            .expect("lock")
            .push((RouteKind::Tailscale, Duration::from_millis(200)));
        let attempt = connect_first(
            &routes,
            None,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(
            attempt.connected.map(|(_, kind)| kind),
            Some(RouteKind::Tailscale)
        );
        assert_eq!(network.tried(), [RouteKind::Tailscale]);
    }

    /// SSH last used is tried alone first: it may install the server, so it never races.
    #[tokio::test(start_paused = true)]
    async fn ssh_last_used_is_tried_alone_first() {
        let routes = routes();
        let network = FakeNetwork::new(&[RouteKind::ThisNetwork, RouteKind::Ssh]);
        let attempt = connect_first(
            &routes,
            Some(2),
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(attempt.connected.map(|(index, _)| index), Some(2));
        assert_eq!(network.tried(), [RouteKind::Ssh]);
    }

    #[tokio::test(start_paused = true)]
    async fn moves_up_once_a_higher_route_answers() {
        let routes = routes();
        let network = FakeNetwork::new(&[RouteKind::Ssh]);
        let attempt = connect_first(
            &routes,
            None,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        let (current, _) = attempt.connected.expect("SSH connects");
        network.tried();

        // Away from home: nothing above SSH answers, and SSH itself isn't tried again.
        let attempt = move_up(
            &routes,
            current,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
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
        let attempt = move_up(
            &routes,
            current,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        let (current, kind) = attempt.connected.expect("Tailscale connects");
        assert_eq!((current, kind), (1, RouteKind::Tailscale));

        // Home again: this network is tried above Tailscale, and moved to.
        network
            .answers
            .lock()
            .expect("lock")
            .push(RouteKind::ThisNetwork);
        network.tried();
        let attempt = move_up(
            &routes,
            current,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert_eq!(network.tried(), [RouteKind::ThisNetwork]);
        let (current, kind) = attempt.connected.expect("this network connects");
        assert_eq!((current, kind), (0, RouteKind::ThisNetwork));

        // On the top route there's nothing to try.
        let attempt = move_up(
            &routes,
            current,
            |_, route| network.connect(route),
            tokio::time::sleep,
        )
        .await;
        assert!(attempt.connected.is_none() && attempt.failures.is_empty());
        assert!(network.tried().is_empty());
    }
}
