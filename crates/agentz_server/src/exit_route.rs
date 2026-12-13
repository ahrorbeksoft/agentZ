//! The route to another machine's Agent HTTPS exit (design/account-sync, topics 4 A and 11 A):
//! while an account here has a Network exit, the server runs an HTTP proxy on 127.0.0.1 that
//! the account's agent, logins and usage reads are given as `HTTPS_PROXY` and the like
//! ([`proxy_variables`]). A `CONNECT` to a vendor's host
//! ([`agentz_protocol::https_exit::exits_through`]) goes on through that exit, with this
//! machine's credential for it; every other host, and plain HTTP, is connected to directly. A
//! vendor's host never goes direct: when the exit can't be reached, the client is answered 502
//! and the server hears of it, to fail the account's turns saying so.
//!
//! Each account has a user name and password of its own here, derived from a secret kept with
//! the exits' credentials (`network/exit-routes.json`, readable by the user alone), so the
//! proxy knows whose connection it is and nothing else on the machine can use the route. Its
//! port is kept, and a handoff passes its socket to the next server, since the agents handed
//! over keep their environment.

use std::collections::{BTreeMap, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
#[cfg(unix)]
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::https_exit::{EXIT_PORT, ExitGrant, exits_through};
use anyhow::{Context as _, Result, bail};
use futures::channel::mpsc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncWriteExt as _;
use tokio::net::{TcpListener, TcpStream};

use crate::proxy_connect::{
    self, ChainError, Dial, HEAD_TIMEOUT, Refusal, RequestHead, connect_through, read_request,
    refuse, splice, split_host_port, tunnel_opened,
};
use crate::server::Input;

/// The variables an account's agent is given the route in: both cases, as CLIs differ in which
/// they read (`design/account-sync/spec.md`, verified behaviors 1).
pub(crate) const PROXY_VARIABLES: [&str; 4] =
    ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"];

/// The variables for a route at `url`.
pub(crate) fn proxy_variables(url: &str) -> impl Iterator<Item = (String, String)> + '_ {
    PROXY_VARIABLES
        .into_iter()
        .map(move |variable| (variable.to_string(), url.to_string()))
}

/// What `network/exit-routes.json` keeps.
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    /// The proxy's port, once it has listened. 0 has the system pick one each time, for tests.
    #[serde(default)]
    port: Option<u16>,
    /// What each account's password is derived from.
    #[serde(default)]
    secret: String,
    /// This machine's credential for each machine's exit, by that machine's id.
    #[serde(default)]
    exits: BTreeMap<String, StoredExit>,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredExit {
    machine_name: String,
    addresses: Vec<String>,
    username: String,
    password: String,
}

/// An account whose vendor traffic goes through an exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AccountRoute {
    pub agent_id: AgentId,
    pub account: AccountId,
    /// The exit's machine.
    pub machine_id: String,
    pub machine_name: String,
    /// How the exit's Sharing lists it: "Claude Agent · Work".
    pub label: String,
}

/// What came of a tunnel through an exit, for the server: [`crate::server::Server`] fails the
/// account's turns on `Err`, with the reason logged.
pub(crate) struct RouteOutcome {
    pub agent_id: AgentId,
    pub account: AccountId,
    pub machine_name: String,
    pub result: Result<(), String>,
}

/// The route's proxy. Cloning it is cheap.
#[derive(Clone)]
pub(crate) struct ExitRoutes {
    inner: Arc<Inner>,
}

struct Inner {
    path: PathBuf,
    runtime: tokio::runtime::Handle,
    inputs: mpsc::UnboundedSender<Input>,
    state: Mutex<State>,
}

struct State {
    stored: Stored,
    /// The accounts with an exit, by their user name here.
    accounts: HashMap<String, AccountRoute>,
    listening: Option<Listening>,
    /// The socket the server before this one listened on.
    handed_over: Option<std::net::TcpListener>,
    /// Whether each account's tunnels last worked, so the server hears of each change.
    worked: HashMap<(AgentId, AccountId), bool>,
    dial: Dial,
}

struct Listening {
    address: SocketAddr,
    /// Kept to stop, and the socket to hand over, once the server hands off.
    #[cfg(unix)]
    accept: tokio::task::AbortHandle,
    #[cfg(unix)]
    socket: std::net::TcpListener,
}

impl ExitRoutes {
    pub(crate) fn new(
        data_dir: &Path,
        runtime: tokio::runtime::Handle,
        inputs: mpsc::UnboundedSender<Input>,
    ) -> Self {
        let path = data_dir.join("network").join("exit-routes.json");
        let stored = load(&path).unwrap_or_else(|error| {
            log::error!("{error:#}");
            Stored::default()
        });
        Self {
            inner: Arc::new(Inner {
                path,
                runtime,
                inputs,
                state: Mutex::new(State {
                    stored,
                    accounts: HashMap::new(),
                    listening: None,
                    handed_over: None,
                    worked: HashMap::new(),
                    dial: proxy_connect::direct_dial(),
                }),
            }),
        }
    }

    /// Keeps this machine's credential for the exit `grant` names, replacing the one before.
    pub(crate) fn add_exit(&self, grant: &ExitGrant) -> Result<()> {
        anyhow::ensure!(
            !grant.addresses.is_empty(),
            "{}'s exit doesn't listen anywhere",
            grant.machine_name
        );
        let mut state = self.inner.state.lock();
        state.stored.exits.insert(
            grant.machine_id.clone(),
            StoredExit {
                machine_name: grant.machine_name.clone(),
                addresses: grant.addresses.clone(),
                username: grant.username.clone(),
                password: grant.password.clone(),
            },
        );
        save(&self.inner.path, &state.stored)
    }

    /// The accounts with an exit now; a credential no account uses any more is forgotten.
    pub(crate) fn set_accounts(&self, routes: Vec<AccountRoute>) {
        let mut state = self.inner.state.lock();
        let secret = state.stored.secret.clone();
        state.accounts = routes
            .into_iter()
            .map(|route| (username(&route.agent_id, route.account, &secret).0, route))
            .collect();
        let used: Vec<String> = state
            .accounts
            .values()
            .map(|route| route.machine_id.clone())
            .collect();
        let before = state.stored.exits.len();
        state
            .stored
            .exits
            .retain(|machine_id, _| used.contains(machine_id));
        if state.stored.exits.len() != before
            && let Err(error) = save(&self.inner.path, &state.stored)
        {
            log::error!("{error:#}");
        }
        let accounts: Vec<(AgentId, AccountId)> = state
            .accounts
            .values()
            .map(|route| (route.agent_id.clone(), route.account))
            .collect();
        state.worked.retain(|account, _| accounts.contains(account));
    }

    /// Where the account's agent finds the route, listening first if it doesn't yet:
    /// `http://<user>:<password>@127.0.0.1:<port>`.
    pub(crate) fn proxy_url(&self, agent_id: &AgentId, account: AccountId) -> Result<String> {
        let port = self.listen()?;
        let mut state = self.inner.state.lock();
        if state.stored.secret.is_empty() {
            state.stored.secret = new_secret()?;
            save(&self.inner.path, &state.stored)?;
            let secret = state.stored.secret.clone();
            // The accounts' user names come from the secret.
            let routes: Vec<AccountRoute> =
                state.accounts.drain().map(|(_, route)| route).collect();
            state.accounts = routes
                .into_iter()
                .map(|route| (username(&route.agent_id, route.account, &secret).0, route))
                .collect();
        }
        let (user, password) = username(agent_id, account, &state.stored.secret);
        Ok(format!("http://{user}:{password}@127.0.0.1:{port}"))
    }

    /// Listens on 127.0.0.1 if it doesn't yet, on the port kept or the socket handed over:
    /// the port.
    fn listen(&self) -> Result<u16> {
        let mut state = self.inner.state.lock();
        if let Some(listening) = &state.listening {
            return Ok(listening.address.port());
        }
        let socket = match state.handed_over.take() {
            Some(socket) => socket,
            None => bind_port(state.stored.port)?,
        };
        let address = socket.local_addr().context("reading the route's address")?;
        socket
            .set_nonblocking(true)
            .context("readying the route's socket")?;
        #[cfg(unix)]
        let kept = socket.try_clone().context("readying the route's socket")?;
        let _entered = self.inner.runtime.enter();
        let listener = TcpListener::from_std(socket).context("readying the route's socket")?;
        if state.stored.port != Some(0) && state.stored.port != Some(address.port()) {
            state.stored.port = Some(address.port());
            save(&self.inner.path, &state.stored)?;
        }
        log::info!("the route to Agent HTTPS exits listens on {address}");
        let accepting = self.inner.runtime.spawn(accept(self.clone(), listener));
        state.listening = Some(Listening {
            address,
            #[cfg(unix)]
            accept: accepting.abort_handle(),
            #[cfg(unix)]
            socket: kept,
        });
        drop(accepting);
        Ok(address.port())
    }

    /// The socket the server this one hands off to takes over, while it listens.
    #[cfg(unix)]
    pub(crate) fn socket(&self) -> Option<OwnedFd> {
        let state = self.inner.state.lock();
        let listening = state.listening.as_ref()?;
        listening
            .socket
            .try_clone()
            .map(OwnedFd::from)
            .map_err(|error| log::error!("handing off the route's socket: {error}"))
            .ok()
    }

    /// The socket the server before this one handed over, which it listens on from now.
    #[cfg(unix)]
    pub(crate) fn adopt_socket(&self, socket: OwnedFd) -> Result<()> {
        self.inner.state.lock().handed_over = Some(std::net::TcpListener::from(socket));
        self.listen().map(drop)
    }

    /// The server this one handed off to accepts on the socket now.
    #[cfg(unix)]
    pub(crate) fn handed_off(&self) {
        if let Some(listening) = self.inner.state.lock().listening.take() {
            listening.accept.abort();
        }
    }

    /// The account whose credential this is.
    fn account(&self, user: &str, password: &str) -> Option<AccountRoute> {
        let state = self.inner.state.lock();
        let route = state.accounts.get(user)?;
        let (_, expected) = username(&route.agent_id, route.account, &state.stored.secret);
        crate::network::constant_time_eq(&expected, password).then(|| route.clone())
    }

    fn exit(&self, machine_id: &str) -> Option<StoredExit> {
        self.inner
            .state
            .lock()
            .stored
            .exits
            .get(machine_id)
            .cloned()
    }

    fn dial(&self) -> Dial {
        self.inner.state.lock().dial.clone()
    }

    /// Tells the server how a tunnel through the account's exit went: every failure, and a
    /// success after one.
    fn report(&self, route: &AccountRoute, result: Result<(), String>) {
        let account = (route.agent_id.clone(), route.account);
        let worked = result.is_ok();
        let changed = self.inner.state.lock().worked.insert(account, worked) != Some(worked);
        if worked && !changed {
            return;
        }
        let outcome = RouteOutcome {
            agent_id: route.agent_id.clone(),
            account: route.account,
            machine_name: route.machine_name.clone(),
            result,
        };
        self.inner
            .inputs
            .unbounded_send(Input::Run(Box::new(move |server| {
                server.exit_route_outcome(outcome)
            })))
            .ok();
    }

    /// Connects to hosts as `dial` does, in place of the hosts themselves.
    #[cfg(test)]
    pub(crate) fn set_dial_for_test(&self, dial: Dial) {
        self.inner.state.lock().dial = dial;
    }
}

/// The account's user name and password on the route.
fn username(agent_id: &AgentId, account: AccountId, secret: &str) -> (String, String) {
    let agent: String = agent_id
        .0
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let user = format!("{agent}-{}", account.0);
    let digest = Sha256::digest(format!("{secret}\0{}\0{}", agent_id.0, account.0).as_bytes());
    let password = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    (user, password)
}

fn new_secret() -> Result<String> {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0u8; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("reading random bytes"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The port kept, waiting a little for a server that's exiting to let it go, else any.
fn bind_port(port: Option<u16>) -> Result<std::net::TcpListener> {
    if let Some(port) = port.filter(|port| *port != 0) {
        for attempt in 0..20 {
            match std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
                Ok(socket) => return Ok(socket),
                Err(error) if attempt == 19 => {
                    log::warn!("couldn't take the route's port {port} again: {error}");
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
    }
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).context("listening on 127.0.0.1")
}

fn load(path: &Path) -> Result<Stored> {
    match std::fs::read(path) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

fn save(path: &Path, stored: &Stored) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(stored).context("encoding the exits' routes")?;
    crate::network::write_private(path, &bytes)
}

async fn accept(routes: ExitRoutes, listener: TcpListener) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let routes = routes.clone();
                tokio::spawn(async move {
                    if let Err(error) = connection(routes, stream).await {
                        log::debug!("a connection on the exit route: {error:#}");
                    }
                });
            }
            Err(error) => {
                log::error!("failed to accept a connection on the exit route: {error}");
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }
    }
}

async fn connection(routes: ExitRoutes, mut stream: TcpStream) -> Result<()> {
    let (head, rest) = tokio::time::timeout(HEAD_TIMEOUT, read_request(&mut stream))
        .await
        .context("it sent no request")??;
    let Some(route) = head
        .proxy_credentials()
        .and_then(|(user, password)| routes.account(&user, &password))
    else {
        refuse(&mut stream, Refusal::AuthenticationRequired).await?;
        bail!("refused: no account's credentials");
    };
    if head.method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = head.connect_target() else {
            refuse(&mut stream, Refusal::BadRequest).await?;
            bail!("refused: {:?} isn't host:port", head.target);
        };
        if exits_through(&host) {
            return through_exit(&routes, &route, stream, rest, &host, port).await;
        }
        let upstream = match (routes.dial())(host.clone(), port).await {
            Ok(upstream) => upstream,
            Err(error) => {
                refuse(&mut stream, Refusal::BadGateway).await?;
                bail!("couldn't reach {host}:{port}: {error}");
            }
        };
        tunnel_opened(&mut stream).await?;
        return splice(stream, rest, upstream, Vec::new()).await;
    }
    plain_http(&routes, head, stream, rest).await
}

/// A vendor's host: through the account's exit, or nowhere.
async fn through_exit(
    routes: &ExitRoutes,
    route: &AccountRoute,
    mut stream: TcpStream,
    rest: Vec<u8>,
    host: &str,
    port: u16,
) -> Result<()> {
    if port != EXIT_PORT {
        refuse(&mut stream, Refusal::Forbidden).await?;
        bail!("refused {host}:{port}: the exit takes only port {EXIT_PORT}");
    }
    let Some(exit) = routes.exit(&route.machine_id) else {
        refuse(&mut stream, Refusal::BadGateway).await?;
        let reason = format!("no credential for {}'s exit", route.machine_name);
        routes.report(route, Err(reason.clone()));
        bail!(reason);
    };
    let tunnel = open_through(routes, &exit, route, host, port).await;
    let (tunnel, tunnel_rest) = match tunnel {
        Ok(tunnel) => tunnel,
        Err(error) => {
            refuse(&mut stream, Refusal::BadGateway).await?;
            match &error {
                // The exit works; the vendor didn't answer it, which the agent reports.
                ChainError::HostUnreachable(_) => routes.report(route, Ok(())),
                ChainError::Unreachable(_) | ChainError::Refused(_) => {
                    routes.report(route, Err(error.to_string()))
                }
            }
            bail!("{}'s exit: {error}", route.machine_name);
        }
    };
    routes.report(route, Ok(()));
    tunnel_opened(&mut stream).await?;
    splice(stream, rest, tunnel, tunnel_rest).await
}

/// A tunnel through the first of the exit's addresses that answers.
async fn open_through(
    routes: &ExitRoutes,
    exit: &StoredExit,
    route: &AccountRoute,
    host: &str,
    port: u16,
) -> Result<(TcpStream, Vec<u8>), ChainError> {
    let mut last_error = None;
    for address in &exit.addresses {
        let Some((exit_host, exit_port)) = split_host_port(address) else {
            continue;
        };
        let proxy = match (routes.dial())(exit_host, exit_port).await {
            Ok(proxy) => proxy,
            Err(error) => {
                last_error = Some(ChainError::Unreachable(anyhow::anyhow!(
                    "connecting to {address}: {error}"
                )));
                continue;
            }
        };
        return connect_through(
            proxy,
            host,
            port,
            (&exit.username, &exit.password),
            Some(&route.label),
        )
        .await;
    }
    Err(last_error.unwrap_or_else(|| ChainError::Unreachable(anyhow::anyhow!("no address"))))
}

/// A plain HTTP request (`GET http://host/path`): sent straight to the host, which closes
/// after answering it, so a second request on the connection can't go to the wrong host.
async fn plain_http(
    routes: &ExitRoutes,
    head: RequestHead,
    mut stream: TcpStream,
    rest: Vec<u8>,
) -> Result<()> {
    let Some((host, port, path)) = absolute_target(&head.target) else {
        refuse(&mut stream, Refusal::MethodNotAllowed).await?;
        bail!("refused {} {}", head.method, head.target);
    };
    if exits_through(&host) {
        // A vendor's host never goes out from here.
        refuse(&mut stream, Refusal::Forbidden).await?;
        bail!("refused plain HTTP to {host}");
    }
    let mut upstream = match (routes.dial())(host.clone(), port).await {
        Ok(upstream) => upstream,
        Err(error) => {
            refuse(&mut stream, Refusal::BadGateway).await?;
            bail!("couldn't reach {host}:{port}: {error}");
        }
    };
    let mut request = format!("{} {path} {}\r\n", head.method, head.version);
    for (name, value) in &head.headers {
        let lowered = name.to_ascii_lowercase();
        if lowered.starts_with("proxy-") || lowered == "connection" || lowered == "keep-alive" {
            continue;
        }
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("Connection: close\r\n\r\n");
    upstream.write_all(request.as_bytes()).await?;
    splice(stream, rest, upstream, Vec::new()).await
}

/// The host, port and path of `http://host[:port]/path`.
fn absolute_target(target: &str) -> Option<(String, u16, String)> {
    let url = url::Url::parse(target).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    let host = match url.host()? {
        url::Host::Ipv6(address) => address.to_string(),
        host => host.to_string(),
    };
    let mut path = url.path().to_string();
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    Some((host, url.port_or_known_default()?, path))
}

#[cfg(test)]
mod tests;
