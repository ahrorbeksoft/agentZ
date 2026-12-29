#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "runs the server binary as `tests/binary.rs` does"
)]

//! What the web app's connection costs over a slow path, such as Cloud Relay from far away:
//! an ignored test that measures and prints, never asserts. Run it on a Linux box with
//!
//! ```sh
//! cargo test --release -p agentz_server --test web_latency -- --ignored --nocapture
//! ```
//!
//! It starts the real `agentz-server` on a scratch data directory with Browsers on, the mock
//! agent on an account, seeds a project with threads and one long thread, and pairs a
//! browser. Then, for each scenario, it connects as the browser does (a WebSocket at
//! `/connect` with agent.1lc.uz's origin, paired by token, as Cloud Relay takes only an
//! account's access, with the same frames; the server says who it is
//! as it opens, then the device's token, the handshake and the first requests go in one
//! flight, and frames after the welcome are compressed, binary messages) through a TCP proxy
//! that delays each chunk
//! one way, and paces it to a bandwidth cap, and prints each phase's time, the round trips
//! the client waited on, and the messages and bytes each way, raw and compressed.
//!
//! The proxy delays what it carries, not TCP's own handshake, slow start or acknowledgements.
//! For those, run the binary in a network namespace whose loopback `tc netem` delays only the
//! proxy's port, with `AGENTZ_LATENCY_NETEM_PORT` naming it (`tooling/web-latency.sh`).
//!
//! Settings, all optional: `AGENTZ_LATENCY_SCENARIOS` (`local,300ms,300ms+2mbit`, or
//! `netem` with `AGENTZ_LATENCY_NETEM_PORT`), `AGENTZ_LATENCY_TURNS` (the long thread's
//! turns, 40), `AGENTZ_LATENCY_THREADS` (other threads in the sidebar, 30),
//! `AGENTZ_LATENCY_REGISTRY` (an ACP registry index for the session, as a real server has)
//! and `AGENTZ_LATENCY_REPORT` (a file to write the report to as well).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use agentz_protocol::agents::AgentId;
use agentz_protocol::compression::{Compressor, Decompressor};
use agentz_protocol::network::{
    DeviceKind, IDENTITY_FIRST_QUERY, NetworkHello, NetworkRequest, NetworkWelcome, WEB_APP_ORIGIN,
};
use agentz_protocol::thread::{ConnectionStatus, ThreadView};
use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, ConnectionId, Event, PROTOCOL_VERSION,
    ProjectsRevision, PromptPart, Request, Response, ServerMessage, ServerWelcome,
};
use anyhow::{Context as _, Result, anyhow, bail};
use async_tungstenite::tungstenite::Message;
use async_tungstenite::tungstenite::client::IntoClientRequest as _;
use async_tungstenite::tungstenite::http::HeaderValue;
use flate2::{Compress, Compression, FlushCompress};
use futures::StreamExt as _;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::mpsc;

#[path = "web_latency/proxy.rs"]
mod proxy;
#[path = "web_latency/report.rs"]
mod report;
#[path = "web_latency/resume.rs"]
mod resume;

use proxy::{Link, Wire, start_proxy};

const SERVER: &str = env!("CARGO_BIN_EXE_agentz-server");
const VERSION: &str = "0.0.0-test";
const TURN_TIMEOUT: Duration = Duration::from_secs(60);
/// The long reply each scenario streams: chunks, milliseconds apart, file reads.
const STREAM_PROMPT: &str = "stream 300 20 6";

#[test]
#[ignore = "a measurement to run by hand; it prints and asserts nothing"]
fn web_latency() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let report = runtime.block_on(measure()).expect("measured");
    println!("{report}");
    if let Some(path) = std::env::var_os("AGENTZ_LATENCY_REPORT") {
        std::fs::write(path, &report).expect("write the report");
    }
}

fn setting(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

async fn measure() -> Result<String> {
    let data_dir = tempfile::Builder::new()
        .prefix("az-lat")
        .tempdir_in("/tmp")?;
    let server = Server::start(data_dir.path())?;
    let (port, token) = server.pair_browser().await?;

    let turns = setting("AGENTZ_LATENCY_TURNS", 40);
    let threads = setting("AGENTZ_LATENCY_THREADS", 30);
    // Kept connected and subscribed to the long thread, as the user's desktop app would be,
    // so its agent keeps running between the scenarios.
    let seeded = seed(&server.socket, turns, threads).await?;

    let scenarios = std::env::var("AGENTZ_LATENCY_SCENARIOS")
        .unwrap_or_else(|_| "local,300ms,300ms+2mbit".into());
    let mut report = String::new();
    writeln!(
        report,
        "# Web app over a slow path\n\nThe long thread: {turns} turns, {} entries. Other threads: {threads}.\n",
        seeded.entries
    )?;
    for scenario in scenarios.split(',') {
        let (link, listen_port) = match scenario {
            "local" => (Link::NONE, 0),
            "300ms" => (Link::rtt_300(None), 0),
            "300ms+2mbit" => (Link::rtt_300(Some(2_000_000)), 0),
            "netem" => {
                let port = std::env::var("AGENTZ_LATENCY_NETEM_PORT")
                    .context("netem needs AGENTZ_LATENCY_NETEM_PORT")?
                    .parse()?;
                (Link::NONE, port)
            }
            other => bail!("unknown scenario {other}"),
        };
        let label = match scenario {
            "netem" => {
                std::env::var("AGENTZ_LATENCY_NETEM_LABEL").unwrap_or_else(|_| "tc netem".into())
            }
            _ => scenario.to_string(),
        };
        let measured = run_scenario(port, &token, &seeded, link, listen_port).await?;
        measured.write(&label, &mut report)?;
    }
    drop(seeded);
    drop(server);
    Ok(report)
}

/// The real server binary, on a scratch data directory, stopped when dropped.
struct Server {
    data_dir: PathBuf,
    socket: PathBuf,
}

impl Server {
    fn command(data_dir: &Path, argument: &str) -> Command {
        let mut command = Command::new(SERVER);
        command
            .arg(argument)
            .env("AGENTZ_DATA_DIR", data_dir)
            .env_remove("AGENTZ_SOCKET")
            // Never the machine's Tailscale: Browsers would turn its `tailscale serve` on.
            .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "")
            .env("RUST_LOG", "warn");
        command
    }

    fn start(data_dir: &Path) -> Result<Self> {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../agent_thread/test_support/mock_agent.py")
            .canonicalize()?;
        let agents = data_dir.join("agents");
        std::fs::create_dir_all(&agents)?;
        std::fs::write(
            agents.join("custom.json"),
            serde_json::json!({"mock": {
                "name": "Mock",
                "command": {"path": "python3", "args": [script], "env": {}},
                "accounts": {"home_variables": {"MOCK_HOME": ""}, "login_variables": ["MOCK_API_KEY"]},
            }})
            .to_string(),
        )?;
        std::fs::write(
            agents.join("accounts.json"),
            r#"{"mock": {"accounts": [{"id": 1}], "last_id": 1}}"#,
        )?;
        std::fs::create_dir_all(data_dir.join("network"))?;
        std::fs::write(
            data_dir.join("network/settings.json"),
            r#"{"port": 0, "browsers": true}"#,
        )?;
        if let Some(registry) = std::env::var_os("AGENTZ_LATENCY_REGISTRY") {
            std::fs::create_dir_all(data_dir.join("agents/registry/icons"))?;
            std::fs::copy(registry, data_dir.join("agents/registry/registry.json"))?;
        }
        let status = Self::command(data_dir, "start").status()?;
        anyhow::ensure!(status.success(), "agentz-server start failed");
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            socket: data_dir.join("server.sock"),
        })
    }

    /// Pairs a browser with a code from `agentz-server pair --browsers`, as the web app's
    /// Add Machine does: the port the server listens on, and the browser's token.
    async fn pair_browser(&self) -> Result<(u16, String)> {
        let mut pair = Self::command(&self.data_dir, "pair")
            .arg("--browsers")
            .stdout(Stdio::piped())
            .spawn()?;
        let stdout = pair.stdout.take().context("pair's output")?;
        let (address, code) = tokio::task::spawn_blocking(move || -> Result<(String, String)> {
            let mut lines = std::io::BufReader::new(stdout).lines();
            let mut printed = Vec::new();
            for line in &mut lines {
                let line = line?;
                let done = line.contains("Waiting…");
                printed.push(line);
                if done {
                    break;
                }
            }
            // Drained meanwhile, so the command never blocks on a full pipe.
            std::thread::spawn(move || lines.for_each(drop));
            printed
                .iter()
                .find_map(|line| {
                    let mut words = line.split_whitespace();
                    let address = words.next()?;
                    let code: String = words.collect();
                    (address.contains(':') && code.len() == 6).then(|| (address.to_string(), code))
                })
                .with_context(|| format!("no address and code in {printed:#?}"))
        })
        .await??;
        let port: u16 = address.rsplit(':').next().context("a port")?.parse()?;
        let (mut socket, _) = open_socket(&format!("127.0.0.1:{port}"), "").await?;
        let hello = NetworkHello::Pair {
            code,
            name: "Chrome on macOS".into(),
            kind: DeviceKind::Browser,
        };
        socket
            .send(Message::Text(serde_json::to_string(&hello)?.into()))
            .await?;
        let welcome = next_text(&mut socket)
            .await?
            .context("no answer to pairing")?;
        let token = match serde_json::from_str(&welcome)? {
            NetworkWelcome::Accepted {
                token: Some(token), ..
            } => token,
            other => bail!("pairing answered {other:?}"),
        };
        socket.close(None).await.ok();
        tokio::task::spawn_blocking(move || pair.wait()).await??;
        Ok((port, token))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        match Self::command(&self.data_dir, "stop").status() {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("agentz-server stop: {status}"),
            Err(error) => eprintln!("agentz-server stop: {error}"),
        }
    }
}

struct Seeded {
    connection: ConnectionId,
    entries: usize,
    client: agentz_client::Connection,
    /// The long thread's finished turns, as this connection sees them.
    finished_turns: tokio::sync::watch::Receiver<usize>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Seeded {
    /// Runs a turn on the long thread from the desktop app's connection, as one the agent
    /// runs while the browser is away.
    async fn run_turn(&self, text: &str) -> Result<()> {
        let mut finished_turns = self.finished_turns.clone();
        let before = *finished_turns.borrow();
        self.client
            .request(Request::Prompt {
                connection: self.connection,
                prompt: vec![PromptPart::Text(text.into())],
                message_id: None,
            })
            .await?;
        tokio::time::timeout(
            TURN_TIMEOUT,
            finished_turns.wait_for(|turns| *turns > before),
        )
        .await
        .map_err(|_| anyhow!("the turn didn't end"))??;
        Ok(())
    }
}

impl Drop for Seeded {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// A project with `threads` short threads and one long thread of `turns` turns: replies with
/// thoughts, plans, file reads, edits and build output, and long streamed replies with reads.
async fn seed(socket: &Path, turns: usize, threads: usize) -> Result<Seeded> {
    let runtime = tokio::runtime::Handle::current();
    let (client, mut events) =
        agentz_client::connect_local(&runtime, socket, ClientKind::App, VERSION.into()).await?;
    let (event_sender, mut event_receiver) = mpsc::unbounded_channel();
    let pump = tokio::spawn(async move {
        while let Some(event) = events.next().await {
            if event_sender.send(event).is_err() {
                break;
            }
        }
    });
    let project_dir = socket.with_file_name("shop");
    fill_project(&project_dir)?;
    let Response::ProjectAdded(project_id) = client
        .request(Request::AddProject { path: project_dir })
        .await?
    else {
        bail!("expected a project");
    };

    let start_thread = async |client: &agentz_client::Connection,
                              events: &mut mpsc::UnboundedReceiver<Event>|
           -> Result<(ConnectionId, ThreadView)> {
        let Response::ThreadCreated(thread_id) = client
            .request(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),
                config_options: Vec::new(),
            })
            .await?
        else {
            bail!("expected a thread");
        };
        let connection = ConnectionId::Thread(thread_id);
        let Response::Thread(window) = client.request(Request::SubscribeThread(connection)).await?
        else {
            bail!("expected the thread");
        };
        let mut view = window.into_view();
        wait_for(events, connection, &mut view, |view| {
            view.state.status == ConnectionStatus::Ready
        })
        .await?;
        Ok((connection, view))
    };
    let prompt = async |client: &agentz_client::Connection,
                        events: &mut mpsc::UnboundedReceiver<Event>,
                        connection: ConnectionId,
                        view: &mut ThreadView,
                        text: &str|
           -> Result<()> {
        let ended = view.state.finished_turns.len();
        client
            .request(Request::Prompt {
                connection,
                prompt: vec![PromptPart::Text(text.into())],
                message_id: None,
            })
            .await?;
        wait_for(events, connection, view, |view| {
            view.state.finished_turns.len() > ended
        })
        .await
    };

    for index in 0..threads {
        let (connection, mut view) = start_thread(&client, &mut event_receiver).await?;
        let text = format!("Fix the flaky test number {index} in the orders suite");
        prompt(&client, &mut event_receiver, connection, &mut view, &text).await?;
        client
            .request(Request::UnsubscribeThread(connection))
            .await?;
    }
    let (connection, mut view) = start_thread(&client, &mut event_receiver).await?;
    for turn in 0..turns {
        // Mostly replies that read files, as an agent's turns do, between the user's notes.
        let text = match turn % 5 {
            0 => "demo".to_string(),
            1 | 3 => "stream 150 0 3".to_string(),
            2 => "stream 60 0 1".to_string(),
            _ => format!(
                "Now make step {turn} of the checkout show a spinner while the order is placed"
            ),
        };
        prompt(&client, &mut event_receiver, connection, &mut view, &text).await?;
    }
    let entries = view.entries.len();
    // Keeps reading events, so they never pile up for this client, and counts the long
    // thread's turns.
    let (turns_sender, finished_turns) =
        tokio::sync::watch::channel(view.state.finished_turns.len());
    let drain = tokio::spawn(async move {
        while let Some(event) = event_receiver.recv().await {
            if let Event::Thread {
                connection: updated,
                update,
            } = event
                && updated == connection
            {
                view.apply(update);
                turns_sender.send_modify(|turns| *turns = view.state.finished_turns.len());
            }
        }
    });
    Ok(Seeded {
        connection,
        entries,
        client,
        finished_turns,
        tasks: vec![pump, drain],
    })
}

/// The project the mock works in: this repository's architecture document, whose words its
/// streamed replies go through, and the server's sources, which its reads return, so the
/// conversation compresses as a real one does rather than as one sentence repeated.
fn fill_project(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::copy(
        repository.join("docs/architecture.md"),
        folder.join("architecture.md"),
    )?;
    for file in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/server"))? {
        let path = file?.path();
        if path.extension().is_some_and(|extension| extension == "rs")
            && let Some(name) = path.file_name()
        {
            std::fs::copy(&path, folder.join(name))?;
        }
    }
    Ok(())
}

async fn wait_for(
    events: &mut mpsc::UnboundedReceiver<Event>,
    connection: ConnectionId,
    view: &mut ThreadView,
    done: impl Fn(&ThreadView) -> bool,
) -> Result<()> {
    tokio::time::timeout(TURN_TIMEOUT, async {
        while !done(view) {
            match events.recv().await {
                Some(Event::Thread {
                    connection: updated,
                    update,
                }) if updated == connection => view.apply(update),
                Some(_) => {}
                None => bail!("the server closed the connection"),
            }
        }
        Ok(())
    })
    .await
    .map_err(|_| anyhow!("timed out waiting for the agent"))?
}

type Socket = async_tungstenite::WebSocketStream<async_tungstenite::tokio::TokioAdapter<TcpStream>>;

/// A WebSocket to `/connect` (with `query`) as agent.1lc.uz's page opens it: the time to
/// connect, and the time to upgrade. Without Cloud Relay's `cf-ray`, which takes only an
/// account's short-lived access, not the paired token; the frames are the same.
async fn open_socket(address: &str, query: &str) -> Result<(Socket, [Duration; 2])> {
    let started = Instant::now();
    let tcp = TcpStream::connect(address).await?;
    tcp.set_nodelay(true)?;
    let connected = started.elapsed();
    let mut request = format!("ws://{address}/connect{query}").into_client_request()?;
    request
        .headers_mut()
        .insert("Origin", HeaderValue::from_static(WEB_APP_ORIGIN));
    let (socket, _) = async_tungstenite::tokio::client_async(request, tcp).await?;
    Ok((socket, [connected, started.elapsed() - connected]))
}

async fn next_text(socket: &mut Socket) -> Result<Option<String>> {
    Ok(next_body(socket)
        .await?
        .map(String::from_utf8)
        .transpose()?)
}

async fn next_body(socket: &mut Socket) -> Result<Option<Vec<u8>>> {
    while let Some(message) = socket.next().await {
        match message? {
            Message::Text(text) => return Ok(Some(text.as_bytes().to_vec())),
            Message::Binary(bytes) => return Ok(Some(bytes.to_vec())),
            Message::Close(_) => return Ok(None),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
    Ok(None)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
}

/// One WebSocket message, as sent and as it would be compressed.
struct Record {
    phase: usize,
    direction: Direction,
    kind: String,
    bytes: usize,
    /// Kept to be compressed once the scenario is over, outside the times measured.
    text: String,
    /// Gzipped by itself.
    gzip: usize,
    /// Deflated in a stream kept across messages, as `permessage-deflate` does.
    deflate: usize,
    at: Instant,
}

/// Fills in each record's compressed sizes, each way's in the order sent.
fn compress(records: &mut [Record]) {
    let (mut up, mut down) = (DeflateStream::new(), DeflateStream::new());
    for record in records {
        let bytes = std::mem::take(&mut record.text).into_bytes();
        record.gzip = gzip_size(&bytes);
        record.deflate = match record.direction {
            Direction::Up => up.size(&bytes),
            Direction::Down => down.size(&bytes),
        };
    }
}

/// A raw deflate stream that each message is flushed through, as `permessage-deflate` with
/// context takeover sends it (without the flush's last four bytes, which it drops).
struct DeflateStream(Compress);

impl DeflateStream {
    fn new() -> Self {
        Self(Compress::new(Compression::default(), false))
    }

    fn size(&mut self, mut input: &[u8]) -> usize {
        let before = self.0.total_out();
        let mut output = Vec::with_capacity(input.len() / 2 + 64);
        loop {
            let consumed_before = self.0.total_in();
            if let Err(error) = self.0.compress_vec(input, &mut output, FlushCompress::Sync) {
                eprintln!("deflate: {error}");
                return input.len();
            }
            input = &input[(self.0.total_in() - consumed_before) as usize..];
            if input.is_empty() && output.len() < output.capacity() {
                break;
            }
            output.clear();
            output.reserve(output.capacity().max(1024) * 2);
        }
        ((self.0.total_out() - before) as usize).saturating_sub(4)
    }
}

fn gzip_size(bytes: &[u8]) -> usize {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), Compression::default());
    if encoder.write_all(bytes).is_err() {
        return bytes.len();
    }
    encoder
        .finish()
        .map_or(bytes.len(), |gzipped| gzipped.len())
}

fn variant(value: &Value) -> String {
    match value {
        Value::String(name) => name.clone(),
        Value::Object(fields) => fields.keys().next().cloned().unwrap_or_default(),
        _ => "?".into(),
    }
}

/// What a message is, by its variants: `Request::Prompt`, `Response::Thread`, or for thread
/// events, what the update carries.
fn kind_of(value: &Value) -> String {
    if let Some(request) = value.pointer("/Request/request") {
        return format!("Request::{}", variant(request));
    }
    if let Some(result) = value.pointer("/Response/result") {
        return match result.get("Ok") {
            Some(response) => format!("Response::{}", variant(response)),
            None => "Response::Err".into(),
        };
    }
    if let Some(event) = value.get("Event") {
        let name = variant(event);
        if let Some(update) = event.pointer("/Thread/update") {
            let mut parts = Vec::new();
            if update.get("state").is_some_and(|state| !state.is_null()) {
                parts.push("state");
            }
            if update["entries"]
                .as_array()
                .is_some_and(|it| !it.is_empty())
            {
                parts.push("entries");
            }
            if update["appended"]
                .as_array()
                .is_some_and(|it| !it.is_empty())
            {
                parts.push("appended");
            }
            return format!("Event::Thread[{}]", parts.join("+"));
        }
        return format!("Event::{name}");
    }
    variant(value)
}

/// A browser's connection that records every message it sends and receives, as JSON; once
/// welcomed, what goes on the wire is compressed.
struct WebClient {
    socket: Socket,
    records: Vec<Record>,
    phase: usize,
    next_id: u64,
    compressor: Option<Compressor>,
    decompressor: Option<Decompressor>,
    /// The revision of the server's copy of the thread this client holds, from the updates
    /// it got, to resume from ([`Request::ResumeThread`]).
    thread_revision: u64,
    /// The projects' revision, from the session and the updates since.
    projects_revision: Option<ProjectsRevision>,
}

impl WebClient {
    fn record(&mut self, direction: Direction, kind: String, text: &str) {
        self.records.push(Record {
            phase: self.phase,
            direction,
            kind,
            bytes: text.len(),
            text: text.to_string(),
            gzip: 0,
            deflate: 0,
            at: Instant::now(),
        });
    }

    async fn send(&mut self, kind: &str, message: &impl serde::Serialize) -> Result<()> {
        let text = serde_json::to_string(message)?;
        self.record(Direction::Up, kind.into(), &text);
        self.socket.send(Message::Text(text.into())).await?;
        Ok(())
    }

    async fn request(&mut self, request: Request) -> Result<u64> {
        self.next_id += 1;
        let id = self.next_id;
        let message = ClientMessage::Request { id, request };
        let text = serde_json::to_string(&message)?;
        let kind = kind_of(&serde_json::from_str(&text)?);
        self.record(Direction::Up, kind, &text);
        match &mut self.compressor {
            Some(compressor) => {
                for body in compressor.encode(text.as_bytes())? {
                    self.socket.send(Message::binary(body)).await?;
                }
            }
            None => self.socket.send(Message::Text(text.into())).await?,
        }
        Ok(id)
    }

    /// The next message, recorded, with its JSON.
    async fn receive_raw(&mut self) -> Result<(String, Value)> {
        let text = loop {
            let body = next_body(&mut self.socket)
                .await?
                .context("the server closed the connection")?;
            match &mut self.decompressor {
                Some(decompressor) => {
                    if let Some(json) = decompressor.decode(&body)? {
                        break String::from_utf8(json)?;
                    }
                }
                None => break String::from_utf8(body)?,
            }
        };
        let value: Value = serde_json::from_str(&text)?;
        let kind = kind_of(&value);
        self.record(Direction::Down, kind, &text);
        // As the app notes them: each update's revision of what it holds.
        if let Some(revision) = value
            .pointer("/Event/Thread/update/revision")
            .and_then(Value::as_u64)
        {
            self.thread_revision = revision;
        }
        if let Some(revision) = value
            .pointer("/Event/Projects/revision")
            .and_then(Value::as_u64)
            && let Some(projects) = &mut self.projects_revision
        {
            projects.revision = revision;
        }
        Ok((text, value))
    }

    async fn receive(&mut self) -> Result<(ServerMessage, Value)> {
        let (text, value) = self.receive_raw().await?;
        Ok((serde_json::from_str(&text)?, value))
    }

    /// Reads messages until the answer to `id`, handing each event to `on_event`.
    async fn answer(
        &mut self,
        id: u64,
        mut on_event: impl FnMut(Event),
    ) -> Result<(Response, Value)> {
        loop {
            match self.receive().await? {
                (
                    ServerMessage::Response {
                        id: answered,
                        result,
                    },
                    value,
                ) if answered == id => {
                    let response = result.map_err(|error| anyhow!(error.message))?;
                    return Ok((response, value));
                }
                (ServerMessage::Response { .. }, _) => {}
                (ServerMessage::Event(event), _) => on_event(event),
                (ServerMessage::Closing { reason }, _) => bail!("{reason}"),
            }
        }
    }

    /// Reads, and records, whatever comes for `duration`.
    async fn drain(&mut self, duration: Duration) -> Result<()> {
        let deadline = tokio::time::Instant::now() + duration;
        while let Ok(received) = tokio::time::timeout_at(deadline, self.receive_raw()).await {
            received?;
        }
        Ok(())
    }
}

/// One phase's milestones and round trips; its messages are the records of its index.
struct Phase {
    name: &'static str,
    started: Instant,
    duration: Duration,
    round_trips: u32,
    /// Round trips the proxy doesn't simulate but the real path has, added to `duration`.
    modeled_round_trips: u32,
    milestones: Vec<(String, Duration)>,
    wire: (u64, u64),
}

impl Phase {
    fn begin(name: &'static str, wire: &Wire) -> Self {
        Phase {
            name,
            started: Instant::now(),
            duration: Duration::ZERO,
            round_trips: 0,
            modeled_round_trips: 0,
            milestones: Vec::new(),
            wire: wire.read(),
        }
    }

    fn end(mut self, wire: &Wire) -> Self {
        self.duration = self.started.elapsed();
        let (up, down) = wire.read();
        self.wire = (up - self.wire.0, down - self.wire.1);
        self
    }
}

struct Scenario {
    link: Link,
    simulates_tcp: bool,
    phases: Vec<Phase>,
    records: Vec<Record>,
    session: Option<Value>,
    thread: Option<Value>,
    stream: Option<StreamStats>,
}

struct StreamStats {
    first_update: Duration,
    first_text: Duration,
    end: Duration,
    messages: usize,
    bytes: usize,
    streaming: Duration,
}

async fn run_scenario(
    upstream: u16,
    token: &str,
    seeded: &Seeded,
    link: Link,
    listen_port: u16,
) -> Result<Scenario> {
    let (port, wire) = start_proxy(listen_port, upstream, link).await?;
    let mut phases = Vec::new();
    let begin = Phase::begin;
    let end = Phase::end;

    // Connecting: TCP, the upgrade, the device's hello, the handshake, then what the app asks
    // at once (`ServerClient::connected`, `learn_routes`, the route's first ping), until the
    // session snapshot that the sidebar shows.
    let mut phase = begin("connect", &wire);
    let simulates_tcp = listen_port != 0;
    let mut client = connect(port, token, &mut phase, link, simulates_tcp, Vec::new(), 0).await?;
    let session_id = client.request(Request::SubscribeSession).await?;
    let thread_id = client
        .request(Request::SubscribeThread(seeded.connection))
        .await?;
    welcome(&mut client, &mut phase).await?;
    // What the app asks once welcomed: its routes and Cloud Relay's status, a round trip.
    let status_id = client
        .request(Request::Network(NetworkRequest::Status))
        .await?;
    let ping_id = client.request(Request::Ping).await?;
    let mut answered = BTreeMap::new();
    let mut session = None;
    let mut registry_hash = None;
    while answered.len() < 4 {
        let (message, value) = client.receive().await?;
        if let ServerMessage::Response { id, result } = message {
            let name = match id {
                id if id == session_id => {
                    session = value.pointer("/Response/result/Ok/Session").cloned();
                    if let Ok(Response::Session(snapshot)) = result {
                        registry_hash = snapshot.registry.map(|registry| registry.content_hash());
                        client.projects_revision = Some(snapshot.projects_revision);
                    }
                    "Session (sidebar usable)"
                }
                id if id == thread_id => "Thread from the address",
                id if id == status_id => "Network status",
                id if id == ping_id => "Ping",
                _ => continue,
            };
            answered.insert(id, ());
            phase
                .milestones
                .push((name.into(), phase.started.elapsed()));
        }
    }
    phases.push(end(phase, &wire));

    // The thread list again on a live connection: the sidebar's snapshot alone.
    client.phase = 1;
    let mut phase = begin("thread list", &wire);
    let id = client.request(Request::SubscribeSession).await?;
    client.answer(id, drop).await?;
    phase.round_trips += 1;
    phases.push(end(phase, &wire));

    // Opening the long thread: a window of its newest entries.
    client.phase = 2;
    let mut phase = begin("open long thread", &wire);
    let connection = seeded.connection;
    let id = client.request(Request::SubscribeThread(connection)).await?;
    let (response, value) = client.answer(id, drop).await?;
    let Response::Thread(window) = response else {
        bail!("expected the thread");
    };
    // The server's copy of what this client holds starts again with the window.
    let copy = window.copy;
    client.thread_revision = 0;
    let mut view = window.into_view();
    let thread = value.pointer("/Response/result/Ok/Thread").cloned();
    phase.round_trips += 1;
    phases.push(end(phase, &wire));

    // A short turn: the prompt, its first update, and the end of the turn.
    client.phase = 3;
    let mut phase = begin("send prompt (short reply)", &wire);
    let (first, ended) = prompt_turn(&mut client, connection, &mut view, "hello").await?;
    phase.round_trips += 1;
    phase.milestones.push(("first update".into(), first));
    phase.milestones.push(("turn ended".into(), ended));
    client
        .drain(link.round_trip() + Duration::from_millis(300))
        .await?;
    phases.push(end(phase, &wire));

    // A long streamed reply with file reads.
    client.phase = 4;
    let mut phase = begin("stream a long reply", &wire);
    let started = Instant::now();
    let from_record = client.records.len();
    let (first, ended) = prompt_turn(&mut client, connection, &mut view, STREAM_PROMPT).await?;
    let first_text = client.records[from_record..]
        .iter()
        .find(|record| record.kind.contains("appended"))
        .map_or(Duration::ZERO, |record| record.at - started);
    let streamed: Vec<_> = client.records[from_record..]
        .iter()
        .filter(|record| record.direction == Direction::Down)
        .collect();
    let streaming = match (streamed.first(), streamed.last()) {
        (Some(first), Some(last)) => last.at - first.at,
        _ => Duration::ZERO,
    };
    let stream = StreamStats {
        first_update: first,
        first_text,
        end: ended,
        messages: streamed.len(),
        bytes: streamed.iter().map(|record| record.bytes).sum(),
        streaming,
    };
    phase.round_trips += 1;
    phase.milestones.push(("first update".into(), first));
    phase.milestones.push(("first text".into(), first_text));
    phase.milestones.push(("turn ended".into(), ended));
    client
        .drain(link.round_trip() + Duration::from_millis(300))
        .await?;
    phases.push(end(phase, &wire));

    // Opening the long thread again from the copy the app keeps, then connecting again
    // after a turn ran while the browser was away.
    let copy = resume::reopen(&mut client, &mut phases, &wire, connection, copy).await?;
    let mut client = resume::reconnect(
        client,
        &mut phases,
        resume::Reconnect {
            port,
            token,
            wire: &wire,
            link,
            simulates_tcp,
            seeded,
            registry_hash,
            copy,
        },
    )
    .await?;
    client.socket.close(None).await.ok();
    let mut records = client.records;
    compress(&mut records);
    Ok(Scenario {
        link,
        simulates_tcp,
        phases,
        records,
        session,
        thread,
        stream: Some(stream),
    })
}

/// Opens a socket as the page does (TCP, the upgrade, the server saying who it is) and sends
/// the device's token and the handshake, with the requests the caller adds to the same
/// flight; [`welcome`] reads the answers.
async fn connect(
    port: u16,
    token: &str,
    phase: &mut Phase,
    link: Link,
    simulates_tcp: bool,
    records: Vec<Record>,
    phase_index: usize,
) -> Result<WebClient> {
    let query = format!("?{IDENTITY_FIRST_QUERY}");
    let (socket, [connected, upgraded]) = open_socket(&format!("127.0.0.1:{port}"), &query).await?;
    let mut client = WebClient {
        socket,
        records,
        phase: phase_index,
        next_id: 0,
        compressor: None,
        decompressor: None,
        thread_revision: 0,
        projects_revision: None,
    };
    phase.round_trips += 2;
    if !simulates_tcp && link.one_way > Duration::ZERO {
        phase.modeled_round_trips += 1;
    }
    phase.milestones.push(("TCP".into(), connected));
    phase
        .milestones
        .push(("WebSocket upgrade".into(), connected + upgraded));
    // The server says who it is as the socket opens, in the upgrade's round trip.
    let (identity, _) = client.receive_raw().await?;
    match serde_json::from_str(&identity)? {
        NetworkWelcome::Server(_) => {}
        other => bail!("the server didn't say who it is: {other:?}"),
    }
    phase
        .milestones
        .push(("identity".into(), phase.started.elapsed()));
    client
        .send("NetworkHello::Token", &NetworkHello::Token(token.into()))
        .await?;
    client
        .send(
            "ClientHello",
            &ClientHello {
                protocol_version: PROTOCOL_VERSION,
                client_version: VERSION.into(),
                client_kind: ClientKind::App,
                bare: false,
                machine: None,
                compress: true,
                over_ssh: false,
            },
        )
        .await?;
    client.compressor = Some(Compressor::new());
    Ok(client)
}

/// The device's acceptance and the server's welcome, after [`connect`]'s flight.
async fn welcome(client: &mut WebClient, phase: &mut Phase) -> Result<()> {
    let (welcome, _) = client.receive_raw().await?;
    match serde_json::from_str(&welcome)? {
        NetworkWelcome::Accepted { .. } => {}
        other => bail!("the device was refused: {other:?}"),
    }
    phase.round_trips += 1;
    phase
        .milestones
        .push(("NetworkWelcome".into(), phase.started.elapsed()));
    let (welcome, _) = client.receive_raw().await?;
    let _: ServerWelcome = serde_json::from_str(&welcome)?;
    client.decompressor = Some(Decompressor::new());
    phase
        .milestones
        .push(("ServerWelcome".into(), phase.started.elapsed()));
    Ok(())
}

/// Sends `text` and reads until the turn ends: when its first update came, and its end.
async fn prompt_turn(
    client: &mut WebClient,
    connection: ConnectionId,
    view: &mut ThreadView,
    text: &str,
) -> Result<(Duration, Duration)> {
    let started = Instant::now();
    let ended_turns = view.state.finished_turns.len();
    client
        .request(Request::Prompt {
            connection,
            prompt: vec![PromptPart::Text(text.into())],
            message_id: None,
        })
        .await?;
    let mut first = None;
    tokio::time::timeout(TURN_TIMEOUT, async {
        while view.state.finished_turns.len() <= ended_turns {
            if let (
                ServerMessage::Event(Event::Thread {
                    connection: updated,
                    update,
                }),
                _,
            ) = client.receive().await?
                && updated == connection
            {
                first.get_or_insert_with(|| started.elapsed());
                view.apply(update);
            }
        }
        anyhow::Ok(())
    })
    .await
    .map_err(|_| anyhow!("the turn didn't end"))??;
    Ok((first.unwrap_or_default(), started.elapsed()))
}
