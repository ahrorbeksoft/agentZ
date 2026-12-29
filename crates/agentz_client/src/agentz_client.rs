//! A connection to `agentz-server`, for the app and other clients. Requests are sent as soon as
//! they're made and answered through futures. Events arrive in order on [`Events`], which also
//! delivers the answers, so keep polling it: an answer comes only after the events the server
//! sent before it were taken, which means a client that applies events as it takes them is up
//! to date when it hears back.
//!
//! Natively a connection runs over a byte stream (the socket, or SSH) on a tokio runtime; in a
//! browser, over a WebSocket ([`web`]).

#[cfg(not(target_family = "wasm"))]
pub mod bare;
#[cfg(not(target_family = "wasm"))]
pub mod bonjour;
#[cfg(all(test, not(target_family = "wasm")))]
mod first_flight_tests;
#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(not(target_family = "wasm"))]
pub mod network;
#[cfg(not(target_family = "wasm"))]
pub mod network_ws;
pub mod routes;
#[cfg(not(target_family = "wasm"))]
pub mod ssh;
#[cfg(not(target_family = "wasm"))]
pub mod tailscale;
#[cfg(all(test, unix))]
mod test_programs;
pub mod thread_move;
#[cfg(target_family = "wasm")]
pub mod web;
pub mod web_address;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentz_protocol::{
    ClientKind, ClientMessage, ErrorResponse, Event, PROTOCOL_VERSION, Request, Response,
    ServerMessage, ServerWelcome, ThreadId,
};
use anyhow::{Result, anyhow, bail};
use collections::HashMap;
use futures::channel::{mpsc, oneshot};
use futures::{FutureExt as _, StreamExt as _};
use parking_lot::Mutex;

#[cfg(not(target_family = "wasm"))]
pub use native::{
    BoxedByteStream, ByteStream, connect_local, connect_local_stream, hostname, start_local_server,
};

/// How long a server has to answer hello, as herdr bounds its handshakes. One on this machine
/// is already listening; one over SSH may first be started, which loads the login shell's
/// environment.
pub const LOCAL_WELCOME_TIMEOUT: Duration = Duration::from_secs(5);
pub const REMOTE_WELCOME_TIMEOUT: Duration = Duration::from_secs(60);

enum Incoming {
    Event(Event),
    Response {
        id: u64,
        result: Result<Response, ErrorResponse>,
    },
}

impl From<ServerMessage> for Incoming {
    fn from(message: ServerMessage) -> Self {
        match message {
            ServerMessage::Response { id, result } => Incoming::Response { id, result },
            ServerMessage::Event(event) => Incoming::Event(event),
        }
    }
}

/// The server speaks another protocol version, so the only thing a client can do there is
/// update it, over [`bare`] (round topic 9 A in `design/updates/`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolMismatch {
    pub server_protocol: u32,
    pub server_version: String,
}

impl ProtocolMismatch {
    /// Whether the server is the older one, so updating it lets this client connect.
    pub fn server_is_older(&self) -> bool {
        self.server_protocol < PROTOCOL_VERSION
    }
}

impl std::fmt::Display for ProtocolMismatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the server runs agentZ {} (protocol version {}), this client protocol version \
             {PROTOCOL_VERSION}",
            self.server_version, self.server_protocol
        )
    }
}

impl std::error::Error for ProtocolMismatch {}

/// The protocol mismatch `error` tells of, if that's why connecting failed.
pub fn protocol_mismatch(error: &anyhow::Error) -> Option<&ProtocolMismatch> {
    #[cfg(not(target_family = "wasm"))]
    if let Some(error) = error.downcast_ref::<ssh::SshError>() {
        return error.protocol_mismatch.as_ref();
    }
    error.downcast_ref()
}

/// The server hung up on a connection's first requests without an answer to its hello. One
/// of another protocol may have answered: it can't read the requests, so it closes with the
/// rest of them unread, which resets the connection and can take its answer along.
#[derive(Debug)]
pub struct Unanswered;

impl std::fmt::Display for Unanswered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the server hung up without answering")
    }
}

impl std::error::Error for Unanswered {}

/// Connects with `first_requests` in the opening flight, and once more without them when
/// the server hung up on them ([`Unanswered`]): with nothing left unread its answer comes,
/// which says whether it needs an update.
pub async fn connect_asking_first<T, Connecting>(
    first_requests: Vec<Request>,
    connect: impl Fn(Vec<Request>) -> Connecting,
) -> Result<T>
where
    Connecting: Future<Output = Result<T>>,
{
    match connect(first_requests).await {
        Err(error) if error.is::<Unanswered>() => {
            log::info!("{error:#}; connecting again with only the hello");
            connect(Vec::new()).await
        }
        result => result,
    }
}

/// Ends when the connection does.
pub struct Events {
    incoming: mpsc::UnboundedReceiver<Incoming>,
    pending: PendingResponses,
}

impl Events {
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            match self.incoming.next().await {
                Some(Incoming::Event(event)) => return Some(event),
                Some(Incoming::Response { id, result }) => self.answer(id, result),
                None => {
                    self.ended();
                    return None;
                }
            }
        }
    }

    /// Takes in what comes until no request sent over the connection waits for its answer,
    /// or the connection ends: a connection the app leaves for a better route still answers
    /// what was asked over it (a prompt, a file, an upload), rather than failing it. Its
    /// events are dropped meanwhile: the connection taking over subscribed again.
    pub async fn answer_waiting(&mut self) {
        loop {
            let waits = self
                .pending
                .lock()
                .as_ref()
                .is_some_and(|pending| !pending.is_empty());
            if !waits {
                return;
            }
            match self.incoming.next().await {
                Some(Incoming::Event(_)) => {}
                Some(Incoming::Response { id, result }) => self.answer(id, result),
                None => {
                    self.ended();
                    return;
                }
            }
        }
    }

    fn answer(&self, id: u64, result: Result<Response, ErrorResponse>) {
        let responder = self
            .pending
            .lock()
            .as_mut()
            .and_then(|pending| pending.remove(&id));
        if let Some(responder) = responder {
            responder.send(result).ok();
        }
    }

    /// Dropping the responders fails the requests still waiting.
    fn ended(&self) {
        self.pending.lock().take();
    }
}

type PendingResponses =
    Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Response, ErrorResponse>>>>>>;

/// A request's answer.
pub type ResponseFuture = futures::future::BoxFuture<'static, Result<Response>>;

/// The server turned the device away: its token was revoked or ran out, or the code was
/// wrong. Retrying won't help; it must pair again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "the machine refused this device: {}", self.0)
    }
}

impl std::error::Error for Refused {}

/// When a frame last came in: any frame, a big message's parts included, shows the server
/// is alive, so a slow link busy with a long download isn't taken for a dead one.
#[derive(Clone)]
struct Activity {
    started: web_time::Instant,
    /// Nanoseconds after `started`. Not milliseconds: an answer from this machine's server
    /// comes within the millisecond its request went in, and truncated it read as older than
    /// the request, so a ping looked unanswered and the connection was dropped.
    last: Arc<AtomicU64>,
}

impl Activity {
    fn new() -> Self {
        Self {
            started: web_time::Instant::now(),
            last: Arc::new(AtomicU64::new(0)),
        }
    }

    fn touch(&self) {
        let now = u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.last.fetch_max(now, Ordering::Relaxed);
    }

    fn since(&self) -> Duration {
        self.started
            .elapsed()
            .saturating_sub(Duration::from_nanos(self.last.load(Ordering::Relaxed)))
    }
}

/// What a connection keeps from its first byte: the requests waiting for answers, and when
/// a frame last came in.
struct Pipeline {
    pending: PendingResponses,
    next_id: Arc<AtomicU64>,
    activity: Activity,
}

impl Pipeline {
    fn new() -> Self {
        Self {
            pending: Arc::new(Mutex::new(Some(HashMap::default()))),
            next_id: Arc::new(AtomicU64::new(1)),
            activity: Activity::new(),
        }
    }

    /// Registers requests sent before the welcome, in the hello's flight: the messages to
    /// send, and their answers, in order.
    fn first(&self, requests: Vec<Request>) -> (Vec<ClientMessage>, Vec<ResponseFuture>) {
        requests
            .into_iter()
            .map(|request| {
                let (id, response) = register(&self.pending, &self.next_id);
                (ClientMessage::Request { id, request }, response)
            })
            .unzip()
    }
}

/// Takes the next id and waits for its answer.
fn register(pending: &PendingResponses, next_id: &AtomicU64) -> (u64, ResponseFuture) {
    let id = next_id.fetch_add(1, Ordering::Relaxed);
    let (responder, response) = oneshot::channel();
    let registered = match pending.lock().as_mut() {
        Some(pending) => {
            pending.insert(id, responder);
            true
        }
        None => false,
    };
    let response = async move {
        if !registered {
            bail!("not connected to the server");
        }
        match response.await {
            Ok(Ok(response)) => Ok(response),
            Ok(Err(error)) => Err(anyhow!(error.message)),
            Err(_) => Err(anyhow!("the connection to the server closed")),
        }
    }
    .boxed();
    (id, response)
}

/// What a connection says as it opens, all in one flight: the device's hello over the
/// network, the protocol's hello, and the first requests, sent without waiting for answers.
pub struct Handshake {
    pub client_kind: ClientKind,
    pub client_version: String,
    pub welcome_timeout: Duration,
    /// Over the network, who this device is ([`agentz_protocol::network::NetworkHello`]),
    /// whose answer comes before the welcome. Sent only where the server is known to be the
    /// machine's: its pinned certificate, or the identity a WebSocket opened with.
    pub device: Option<agentz_protocol::network::NetworkHello>,
    /// Frames after the welcome are compressed: over a network or SSH.
    pub compress: bool,
    /// The connection runs over SSH from this computer ([`ClientHello::over_ssh`]).
    ///
    /// [`ClientHello::over_ssh`]: agentz_protocol::ClientHello::over_ssh
    pub over_ssh: bool,
    /// Sent behind the hello; their answers are [`Started::first_responses`].
    pub first_requests: Vec<Request>,
}

impl Handshake {
    pub fn new(client_kind: ClientKind, client_version: String, welcome_timeout: Duration) -> Self {
        Self {
            client_kind,
            client_version,
            welcome_timeout,
            device: None,
            compress: false,
            over_ssh: false,
            first_requests: Vec::new(),
        }
    }
}

/// A connection the server welcomed.
pub struct Started {
    pub connection: Connection,
    pub events: Events,
    /// [`Handshake::first_requests`]' answers, in order.
    pub first_responses: Vec<ResponseFuture>,
    /// What the device was let in as, and its new token after pairing, when it said who
    /// it is.
    pub device: Option<(agentz_protocol::network::DeviceId, Option<String>)>,
}

/// The answer to the device's hello: let in, or refused ([`Refused`]).
fn admitted(
    welcome: agentz_protocol::network::NetworkWelcome,
) -> Result<(agentz_protocol::network::DeviceId, Option<String>)> {
    use agentz_protocol::network::NetworkWelcome;
    match welcome {
        NetworkWelcome::Accepted { device, token } => Ok((device, token)),
        NetworkWelcome::Refused(reason) => Err(Refused(reason).into()),
        NetworkWelcome::Server(_)
        | NetworkWelcome::SyncedLogin(_)
        | NetworkWelcome::SyncStopped => {
            bail!("the server answered out of turn")
        }
    }
}

/// Cloning shares the connection.
#[derive(Clone)]
pub struct Connection {
    welcome: Arc<ServerWelcome>,
    outgoing: mpsc::UnboundedSender<ClientMessage>,
    /// `None` once the connection has closed.
    pending: PendingResponses,
    next_id: Arc<AtomicU64>,
    activity: Activity,
    /// The reading and writing tasks, which hold the stream.
    #[cfg(not(target_family = "wasm"))]
    tasks: Arc<[tokio::task::AbortHandle]>,
}

/// A connection whose handshake is done: the transport sends what goes out and delivers what
/// comes in, and the events end when `incoming`'s sender is dropped.
struct Parts {
    welcome: ServerWelcome,
    outgoing: mpsc::UnboundedSender<ClientMessage>,
    incoming: mpsc::UnboundedReceiver<Incoming>,
    pipeline: Pipeline,
}

impl Connection {
    fn from_parts(
        parts: Parts,
        #[cfg(not(target_family = "wasm"))] tasks: Arc<[tokio::task::AbortHandle]>,
    ) -> (Self, Events) {
        let Pipeline {
            pending,
            next_id,
            activity,
        } = parts.pipeline;
        let events = Events {
            incoming: parts.incoming,
            pending: pending.clone(),
        };
        let connection = Self {
            welcome: Arc::new(parts.welcome),
            outgoing: parts.outgoing,
            pending,
            next_id,
            activity,
            #[cfg(not(target_family = "wasm"))]
            tasks,
        };
        (connection, events)
    }

    /// How long ago a frame last came in, an answer, an event or part of either.
    pub fn since_last_frame(&self) -> Duration {
        self.activity.since()
    }

    pub fn welcome(&self) -> &ServerWelcome {
        &self.welcome
    }

    /// Drops the connection now, as when it went quiet: the events end, waiting requests fail
    /// and the stream closes (over SSH, ssh is stopped). The server and its agents keep
    /// running.
    pub fn close(&self) {
        #[cfg(not(target_family = "wasm"))]
        for task in self.tasks.iter() {
            task.abort();
        }
        // In a browser the WebSocket's task ends with the messages to send, closing it.
        self.outgoing.close_channel();
    }

    pub fn is_closed(&self) -> bool {
        self.pending.lock().is_none()
    }

    /// Sends the request now. The future only waits for the answer, so dropping it doesn't
    /// take the request back.
    pub fn request(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<Response>> + Send + 'static {
        let (id, response) = register(&self.pending, &self.next_id);
        if self
            .outgoing
            .unbounded_send(ClientMessage::Request { id, request })
            .is_err()
            && let Some(pending) = self.pending.lock().as_mut()
        {
            // Never sent: fails at once rather than waiting for the connection to end.
            pending.remove(&id);
        }
        response
    }

    /// Opens a subchat beside `thread_id` ([`Request::ForkSubchat`], t3code's side chat): a
    /// thread linked to it as its parent ([`projects::Thread::subchat`]), so it opens full
    /// screen under it, with the same lineage as a subthread. `prompt` is sent at once; `draft`
    /// is left in its composer. Answers with the subchat.
    pub fn fork_subchat(
        &self,
        thread_id: ThreadId,
        prompt: Option<String>,
        draft: Option<String>,
    ) -> impl Future<Output = Result<ThreadId>> + Send + 'static {
        let response = self.request(Request::ForkSubchat {
            thread_id,
            prompt,
            draft,
        });
        async move {
            match response.await? {
                Response::ThreadCreated(subchat) => Ok(subchat),
                response => Err(anyhow!("unexpected answer to a subchat: {response:?}")),
            }
        }
    }

    /// The local branches in the thread's checkout ([`Request::ListBranches`]): which is
    /// checked out, what its changes are compared with, and all of them.
    pub fn list_branches(
        &self,
        thread_id: ThreadId,
    ) -> impl Future<Output = Result<Branches>> + Send + 'static {
        let response = self.request(Request::ListBranches { thread_id });
        async move {
            match response.await? {
                Response::Branches {
                    current,
                    base_ref,
                    branches,
                } => Ok(Branches {
                    current,
                    base_ref,
                    branches,
                }),
                response => Err(anyhow!(
                    "unexpected answer to listing branches: {response:?}"
                )),
            }
        }
    }

    /// Checks out `branch` in the thread's checkout, or with `create` makes it first
    /// ([`Request::SwitchBranch`]).
    pub fn switch_branch(
        &self,
        thread_id: ThreadId,
        branch: String,
        create: bool,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let response = self.request(Request::SwitchBranch {
            thread_id,
            branch,
            create,
        });
        async move {
            match response.await? {
                Response::Ok => Ok(()),
                response => Err(anyhow!(
                    "unexpected answer to switching branch: {response:?}"
                )),
            }
        }
    }

    /// Commits all of the thread's checkout's changes, and with `push` pushes them
    /// ([`Request::GitCommit`]). Answers with the commit.
    pub fn git_commit(
        &self,
        thread_id: ThreadId,
        message: String,
        push: bool,
    ) -> impl Future<Output = Result<GitCommitted>> + Send + 'static {
        let response = self.request(Request::GitCommit {
            thread_id,
            message,
            push,
        });
        async move {
            match response.await? {
                Response::GitCommitted { sha, pushed } => Ok(GitCommitted { sha, pushed }),
                response => Err(anyhow!("unexpected answer to a commit: {response:?}")),
            }
        }
    }
}

/// [`Connection::list_branches`]'s answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Branches {
    /// `None` when HEAD is detached.
    pub current: Option<String>,
    /// What [`agentz_protocol::diff::DiffScope::AgainstBase`] compares with, such as
    /// `origin/main`.
    pub base_ref: Option<String>,
    /// The local branches, the most recently committed to first.
    pub branches: Vec<String>,
}

/// [`Connection::git_commit`]'s answer.
#[derive(Clone, Debug, PartialEq)]
pub struct GitCommitted {
    pub sha: String,
    pub pushed: bool,
}

/// Refuses a server the client can't talk to: another protocol version, or one that turned
/// the connection away in its welcome.
fn check_welcome(welcome: &ServerWelcome) -> Result<()> {
    if welcome.protocol_version != PROTOCOL_VERSION {
        return Err(ProtocolMismatch {
            server_protocol: welcome.protocol_version,
            server_version: welcome.server_version.clone(),
        }
        .into());
    }
    if let Some(error) = &welcome.error {
        bail!("the server refused the connection: {error}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use agentz_protocol::agents::AgentId;
    use agentz_protocol::thread::{Entry, ThreadView};
    use agentz_protocol::{ClientKind, ConnectionId};

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(10);

    /// A frame reads as coming after what came before it, though within the same
    /// millisecond: this machine's server answers a ping that quickly.
    #[test]
    fn a_frame_reads_as_after_what_came_before_it() {
        let activity = Activity::new();
        for _ in 0..200 {
            let sent = web_time::Instant::now();
            activity.touch();
            assert!(activity.since() <= sent.elapsed());
        }
    }

    fn start_server(
        data_dir: &Path,
        custom_agents: BTreeMap<AgentId, agentz_server::CustomAgent>,
    ) -> agentz_server::ServerHandle {
        // agentZ runs agents only on accounts it keeps.
        let agents = data_dir.join("agents");
        std::fs::create_dir_all(&agents).expect("agents folder");
        std::fs::write(
            agents.join("accounts.json"),
            r#"{"mock": {"accounts": [{"id": 1}], "last_id": 1}}"#,
        )
        .expect("the mock's account");
        agentz_server::start(
            tokio::runtime::Handle::current(),
            agentz_server::ServerConfig {
                data_dir: data_dir.to_path_buf(),
                version: "0.0.0-test".into(),
                http_client: Arc::new(http_client::BlockedHttpClient),
                releases_url: "http://127.0.0.1:9".into(),
                machine_app: agentz_server::self_update::MachineApp::none(),
                shell_environment_ready: futures::future::ready(()).boxed().shared(),
                custom_agents,
                agent_control: None,
                hands_pages_to_clients: false,
                terminal_shell: None,
                agent_cli_home: None,
                title_generation_path: None,
                keep_awake: Vec::new(),
                restarts_to_update: false,
                #[cfg(unix)]
                listener: None,
                #[cfg(unix)]
                handed_over: None,
            },
        )
        .expect("server starts")
    }

    async fn connect(server: &agentz_server::ServerHandle) -> (Connection, Events) {
        let (client_stream, server_stream) = tokio::io::duplex(1 << 16);
        server.serve(server_stream);
        Connection::new(
            &tokio::runtime::Handle::current(),
            client_stream,
            ClientKind::App,
            "0.0.0-test".into(),
            TIMEOUT,
        )
        .await
        .expect("connects")
    }

    /// herdr's handshake deadline: a server that says nothing, sends part of its answer, or
    /// trickles it in a byte at a time is given up on once the deadline passes.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_server_that_doesnt_answer_hello_is_given_up_on() {
        use tokio::io::AsyncWriteExt as _;

        let deadline = Duration::from_millis(200);
        for (prefix, trickles) in [
            (vec![], false),
            (vec![100, 0], false),
            (vec![100, 0, 0, 0, b'{'], false),
            (vec![100, 0, 0, 0], true),
        ] {
            let (client_stream, mut server_stream) = tokio::io::duplex(1 << 16);
            let server = tokio::spawn(async move {
                server_stream.write_all(&prefix).await.ok();
                for _ in 0..if trickles { 50 } else { 0 } {
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    if server_stream.write_all(b" ").await.is_err() {
                        return;
                    }
                }
                // Keeps the stream open past the deadline.
                tokio::time::sleep(Duration::from_secs(2)).await;
            });
            let started = std::time::Instant::now();
            let result = Connection::new(
                &tokio::runtime::Handle::current(),
                client_stream,
                ClientKind::App,
                "0.0.0-test".into(),
                deadline,
            )
            .await;
            let elapsed = started.elapsed();
            let Err(error) = result else {
                panic!("connected to a server that never answered");
            };
            assert!(
                format!("{error:#}").contains("didn't answer within"),
                "{error:#}"
            );
            assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
            server.abort();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn closing_a_connection_ends_its_events_and_requests() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let server = start_server(data_dir.path(), BTreeMap::new());
        let (connection, mut events) = connect(&server).await;
        connection.close();
        assert!(
            tokio::time::timeout(TIMEOUT, events.next())
                .await
                .expect("in time")
                .is_none()
        );
        assert!(connection.is_closed());
        assert!(connection.request(Request::SubscribeSession).await.is_err());
    }

    /// A connection the app leaves for a better route answers what was asked over it before
    /// it closes: what's waiting gets its answer, the events coming meanwhile are dropped,
    /// and with nothing waiting, it's done at once.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_connection_left_answers_what_was_asked_over_it() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let project_dir = tempfile::tempdir().expect("temp dir");
        let server = start_server(data_dir.path(), BTreeMap::new());
        let (connection, mut events) = connect(&server).await;
        let mut received = Vec::new();
        request(
            &connection,
            &mut events,
            &mut received,
            Request::SubscribeSession,
        )
        .await
        .expect("subscribes");
        // Adding a project sends an event before its answer.
        let added = connection.request(Request::AddProject {
            path: project_dir.path().to_path_buf(),
        });
        let pinged = connection.request(Request::Ping);
        tokio::time::timeout(TIMEOUT, events.answer_waiting())
            .await
            .expect("in time");
        assert!(matches!(added.await, Ok(Response::ProjectAdded(_))));
        assert!(pinged.await.is_ok());
        tokio::time::timeout(TIMEOUT, events.answer_waiting())
            .await
            .expect("nothing waits");
        connection.close();
    }

    /// `None` without python3 to run the mock agent.
    fn mock_agent() -> Option<agentz_server::CustomAgent> {
        let path = std::env::var_os("PATH")?;
        let Some(python) = std::env::split_paths(&path)
            .map(|dir| dir.join("python3"))
            .find(|candidate| candidate.is_file())
        else {
            eprintln!("skipping: python3 not found");
            return None;
        };
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../agent_thread/test_support/mock_agent.py");
        Some(agentz_server::CustomAgent {
            name: "Mock".into(),
            command: registry::AgentCommand {
                path: python,
                args: vec![script.to_string_lossy().into_owned()],
                env: Default::default(),
                env_remove: Vec::new(),
            },
            info: None,
            accounts: Some(agentz_server::AgentDescription {
                home_variables: BTreeMap::from([("MOCK_HOME".into(), String::new())]),
                ..agentz_server::AgentDescription::default()
            }),
        })
    }

    fn agent_text(view: &ThreadView) -> String {
        view.entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::AgentMessage(text) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    fn apply(view: &mut ThreadView, connection: ConnectionId, events: Vec<Event>) {
        for event in events {
            if let Event::Thread {
                connection: updated,
                update,
            } = event
                && updated == connection
            {
                view.apply(update);
            }
        }
    }

    /// Applies the thread's updates until `done` holds.
    async fn follow(
        events: &mut Events,
        view: &mut ThreadView,
        connection: ConnectionId,
        done: impl Fn(&ThreadView) -> bool,
    ) {
        tokio::time::timeout(TIMEOUT, async {
            while !done(view) {
                let event = events.next().await.expect("the connection stays open");
                apply(view, connection, vec![event]);
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out; thread {view:#?}"));
    }

    /// Waits for the answer, keeping the events that come first.
    async fn request(
        connection: &Connection,
        events: &mut Events,
        received: &mut Vec<Event>,
        request: Request,
    ) -> Result<Response> {
        let response = connection.request(request);
        futures::pin_mut!(response);
        loop {
            futures::select_biased! {
                response = response.as_mut().fuse() => return response,
                event = events.next().fuse() => match event {
                    Some(event) => received.push(event),
                    None => return response.await,
                },
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn requests_and_events() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let project_dir = tempfile::tempdir().expect("temp dir");
        let server = start_server(data_dir.path(), BTreeMap::new());
        let (connection, mut events) = connect(&server).await;
        assert_eq!(connection.welcome().pid, std::process::id());
        let mut received = Vec::new();

        let session = request(
            &connection,
            &mut events,
            &mut received,
            Request::SubscribeSession,
        )
        .await;
        assert!(matches!(session, Ok(Response::Session(_))));
        let added = request(
            &connection,
            &mut events,
            &mut received,
            Request::AddProject {
                path: project_dir.path().to_path_buf(),
            },
        )
        .await;
        assert!(matches!(added, Ok(Response::ProjectAdded(_))));
        // The change came before the answer.
        assert!(
            received.iter().any(
                |event| matches!(event, Event::Projects(update) if update.changed.projects.len() == 1)
            ),
            "{received:?}"
        );
        let refused = request(
            &connection,
            &mut events,
            &mut received,
            Request::DeleteThread(projects::ThreadId(99)),
        )
        .await;
        assert!(refused.is_err());

        request(&connection, &mut events, &mut received, Request::Shutdown)
            .await
            .expect("shuts down");
        assert!(events.next().await.is_none());
        assert!(connection.request(Request::SubscribeSession).await.is_err());
        assert!(connection.is_closed());
    }

    /// What the app goes through when it restarts mid-turn: the turn keeps going, and the new
    /// connection's copy of the thread catches up without losing or repeating any text.
    #[tokio::test(flavor = "multi_thread")]
    async fn reattaches_to_a_turn_in_progress() {
        let Some(mock_agent) = mock_agent() else {
            return;
        };
        let data_dir = tempfile::tempdir().expect("temp dir");
        let project_dir = tempfile::tempdir().expect("temp dir");
        let server = start_server(
            data_dir.path(),
            BTreeMap::from_iter([(AgentId::new("mock"), mock_agent)]),
        );

        let (connection, mut events) = connect(&server).await;
        let mut received = Vec::new();
        let Ok(Response::ProjectAdded(project_id)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::AddProject {
                path: project_dir.path().to_path_buf(),
            },
        )
        .await
        else {
            panic!("expected a project");
        };
        let Ok(Response::ThreadCreated(thread_id)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),
                config_options: Vec::new(),
            },
        )
        .await
        else {
            panic!("expected a thread");
        };
        let thread = ConnectionId::Thread(thread_id);
        let Ok(Response::Thread(window)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::SubscribeThread(thread),
        )
        .await
        else {
            panic!("expected the thread's snapshot");
        };
        let mut view = window.into_view();
        received.clear();
        request(
            &connection,
            &mut events,
            &mut received,
            Request::Prompt {
                connection: thread,
                prompt: agentz_protocol::PromptPart::text("slow"),
                message_id: None,
            },
        )
        .await
        .expect("prompts");
        apply(&mut view, thread, std::mem::take(&mut received));
        follow(&mut events, &mut view, thread, |view| {
            !agent_text(view).is_empty()
        })
        .await;
        drop((connection, events));

        let (connection, mut events) = connect(&server).await;
        let Ok(Response::Thread(window)) = request(
            &connection,
            &mut events,
            &mut received,
            Request::SubscribeThread(thread),
        )
        .await
        else {
            panic!("expected the thread's snapshot");
        };
        let mut view = window.into_view();
        assert!(view.is_working());
        let partial = agent_text(&view);
        assert!(
            !partial.is_empty() && partial != "One two three four five",
            "{partial:?}"
        );
        apply(&mut view, thread, std::mem::take(&mut received));
        follow(&mut events, &mut view, thread, |view| !view.is_working()).await;
        assert_eq!(agent_text(&view), "One two three four five");
    }
}
