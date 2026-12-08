//! The server driven over in-memory streams, with `agent_thread`'s mock agent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::{
    AccountChange, AccountChoice, AccountId, AgentAccounts, AtLimit, DuplicateLogin,
    SettingsSource, SharedAccountSection,
};
use agentz_protocol::agents::{AgentId, AgentSessions, CustomAgentChange};
use agentz_protocol::diff::{DiffScope, DiffStatus, FileChange, RestoreAvailability, ThreadDiff};
use agentz_protocol::layout::{Direction, Node};
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::spaces::{
    LayoutNode, PaneAgentState, PaneContent, PaneLocation, PaneTerminal, SpaceRequest,
    SpacesSnapshot,
};
use agentz_protocol::terminal::{
    TerminalCommand, TerminalFrame, TerminalInput, TerminalKey, TerminalPoint,
    TerminalSelectionKind, TerminalSelectionUpdate,
};
use agentz_protocol::thread::{
    ConnectionStatus, Entry, FailedMessage, HandoffSource, LoginInput, LostHistory, ModeSwitch,
    QueuedMessage, SessionRestore, ThreadView, api_key_meta, login_input,
};
use agentz_protocol::workspace::{WorkspaceChoice, WorkspaceRemoval};
use agentz_protocol::{
    AgentSettingsChange, ClientHello, ClientKind, ClientMessage, ConnectionId, ErrorResponse,
    Event, MachineKind, PROTOCOL_VERSION, PeerCheckout, PeerCheckouts, PeerMachine, Peers,
    PromptPart, Request, Response, ServerMessage, ServerWelcome, ToolCaller, ToolResult,
    read_message, write_message,
};
use futures::FutureExt as _;
use projects::{
    ProjectId, ProjectsSnapshot, RemoteThread, TaskEnd, ThreadCreator, ThreadId, WorkspaceKind,
};
use registry::AgentCommand;
use serde_json::{Value, json};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

use crate::{CustomAgent, ServerConfig, ServerHandle};

const TIMEOUT: Duration = Duration::from_secs(10);

struct TestServer {
    handle: ServerHandle,
    data_dir: tempfile::TempDir,
    project_dir: tempfile::TempDir,
}

impl TestServer {
    /// `None` without python3 to run the mock agent.
    fn start() -> Option<Self> {
        Self::start_with(
            tempfile::tempdir().expect("temp dir"),
            tempfile::tempdir().expect("temp dir"),
        )
    }

    fn start_with(data_dir: tempfile::TempDir, project_dir: tempfile::TempDir) -> Option<Self> {
        Self::start_with_agent(data_dir, project_dir, mock_agent()?)
    }

    fn start_with_agent(
        data_dir: tempfile::TempDir,
        project_dir: tempfile::TempDir,
        command: AgentCommand,
    ) -> Option<Self> {
        Self::start_with_description(data_dir, project_dir, command, mock_accounts())
    }

    fn start_with_description(
        data_dir: tempfile::TempDir,
        project_dir: tempfile::TempDir,
        command: AgentCommand,
        description: crate::AgentDescription,
    ) -> Option<Self> {
        Self::start_with_control(data_dir, project_dir, command, description, None)
    }

    fn start_with_control(
        data_dir: tempfile::TempDir,
        project_dir: tempfile::TempDir,
        command: AgentCommand,
        description: crate::AgentDescription,
        agent_control: Option<crate::AgentControl>,
    ) -> Option<Self> {
        Self::start_with_config(
            data_dir,
            project_dir,
            command,
            description,
            agent_control,
            |_| {},
        )
    }

    fn start_with_config(
        data_dir: tempfile::TempDir,
        project_dir: tempfile::TempDir,
        command: AgentCommand,
        description: crate::AgentDescription,
        agent_control: Option<crate::AgentControl>,
        configure: impl FnOnce(&mut ServerConfig),
    ) -> Option<Self> {
        give_the_mock_an_account(data_dir.path());
        let custom_agents = BTreeMap::from_iter([(
            AgentId::new("mock"),
            CustomAgent {
                name: "Mock".into(),
                command,
                info: None,
                accounts: Some(description),
            },
        )]);
        let mut config = ServerConfig {
            data_dir: data_dir.path().to_path_buf(),
            version: "0.0.0-test".into(),
            http_client: Arc::new(http_client::BlockedHttpClient),
            shell_environment_ready: futures::future::ready(()).boxed().shared(),
            custom_agents,
            agent_control,
            hands_pages_to_clients: false,
            terminal_shell: Some("/bin/sh".into()),
            title_generation_path: None,
            cloud_path: None,
            keep_awake: Vec::new(),
            listener: None,
            handed_over: None,
        };
        configure(&mut config);
        give_the_mock_an_account(data_dir.path());
        let handle =
            crate::start(tokio::runtime::Handle::current(), config).expect("server starts");
        Some(Self {
            handle,
            data_dir,
            project_dir,
        })
    }

    async fn connect(&self) -> TestClient {
        TestClient::connect(&self.handle).await
    }
}

struct TestClient {
    reader: ReadHalf<DuplexStream>,
    writer: WriteHalf<DuplexStream>,
    welcome: ServerWelcome,
    next_id: u64,
    projects: Option<ProjectsSnapshot>,
    threads: BTreeMap<ConnectionId, ThreadView>,
    terminals: BTreeMap<TerminalKey, TerminalFrame>,
    events: Vec<Event>,
}

impl TestClient {
    async fn connect(server: &ServerHandle) -> Self {
        Self::connect_with_version(server, PROTOCOL_VERSION).await
    }

    async fn connect_with_version(server: &ServerHandle, protocol_version: u32) -> Self {
        let (client, server_side) = tokio::io::duplex(1 << 20);
        server.serve(server_side);
        let (mut reader, mut writer) = tokio::io::split(client);
        let hello = ClientHello {
            protocol_version,
            client_version: "0.0.0-test".into(),
            client_kind: ClientKind::App,
        };
        write_message(&mut writer, &hello).await.expect("hello");
        let welcome: ServerWelcome = read_message(&mut reader)
            .await
            .expect("welcome")
            .expect("a welcome before the stream ends");
        Self {
            reader,
            writer,
            welcome,
            next_id: 1,
            projects: None,
            threads: BTreeMap::new(),
            terminals: BTreeMap::new(),
            events: Vec::new(),
        }
    }

    async fn request(&mut self, request: Request) -> Result<Response, ErrorResponse> {
        let id = self.next_id;
        self.next_id += 1;
        write_message(&mut self.writer, &ClientMessage::Request { id, request })
            .await
            .expect("request");
        tokio::time::timeout(TIMEOUT, async {
            loop {
                match self.next_message().await {
                    ServerMessage::Response {
                        id: response_id,
                        result,
                    } if response_id == id => return result,
                    ServerMessage::Event(event) => self.apply(event),
                    message => panic!("unexpected message: {message:?}"),
                }
            }
        })
        .await
        .expect("timed out waiting for a response")
    }

    async fn ok(&mut self, request: Request) -> Response {
        let description = format!("{request:?}");
        match self.request(request).await {
            Ok(response) => response,
            Err(error) => panic!("{description} failed: {}", error.message),
        }
    }

    async fn subscribe_thread(&mut self, connection: ConnectionId) {
        match self.ok(Request::SubscribeThread(connection)).await {
            Response::Thread(view) => {
                self.threads.insert(connection, view);
            }
            response => panic!("unexpected response: {response:?}"),
        }
    }

    async fn next_message(&mut self) -> ServerMessage {
        read_message(&mut self.reader)
            .await
            .expect("a message")
            .expect("the server closed the connection")
    }

    fn apply(&mut self, event: Event) {
        match &event {
            Event::Projects(update) => self.projects.get_or_insert_default().apply(update.clone()),
            Event::Thread { connection, update } => {
                if let Some(view) = self.threads.get_mut(connection) {
                    view.apply(update.clone());
                }
            }
            Event::TerminalFrame { terminal, frame } => {
                if let Some(screen) = self.terminals.get_mut(terminal) {
                    screen.apply(frame.clone());
                }
            }
            Event::TerminalClosed(terminal) => {
                self.terminals.remove(terminal);
            }
            _ => {}
        }
        self.events.push(event);
    }

    /// Reads events until `done` holds.
    async fn wait_until(&mut self, done: impl Fn(&Self) -> bool) {
        let waited = tokio::time::timeout(TIMEOUT, async {
            while !done(self) {
                match self.next_message().await {
                    ServerMessage::Event(event) => self.apply(event),
                    message => panic!("unexpected message: {message:?}"),
                }
            }
        })
        .await;
        if waited.is_err() {
            panic!("timed out; threads {:#?}", self.threads);
        }
    }

    fn thread(&self, connection: ConnectionId) -> &ThreadView {
        &self.threads[&connection]
    }

    /// The agent's accounts, as the server last sent them.
    fn accounts(&self, agent_id: &str) -> AgentAccounts {
        self.events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::Accounts(accounts) => Some(
                    accounts
                        .get(&AgentId::new(agent_id))
                        .cloned()
                        .unwrap_or_default(),
                ),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Whether the server last found the account logged in, `None` being the External one.
    fn account_logged_in(&self, account: Option<AccountId>) -> Option<bool> {
        self.accounts("mock").logged_in(account)
    }

    async fn create_thread(&mut self, server: &TestServer) -> ThreadId {
        let project_id = match self
            .ok(Request::AddProject {
                path: server.project_dir.path().to_path_buf(),
            })
            .await
        {
            Response::ProjectAdded(project_id) => project_id,
            response => panic!("unexpected response: {response:?}"),
        };
        match self
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),
            })
            .await
        {
            Response::ThreadCreated(thread_id) => thread_id,
            response => panic!("unexpected response: {response:?}"),
        }
    }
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

/// agentZ runs agents only on accounts it keeps, so the mock has one to run on, unless the
/// test wrote its own accounts.
fn give_the_mock_an_account(data_dir: &Path) {
    let path = data_dir.join("agents").join("accounts.json");
    if path.exists() {
        return;
    }
    std::fs::create_dir_all(data_dir.join("agents")).expect("agents folder");
    std::fs::write(
        &path,
        r#"{"mock": {"accounts": [{"id": 1}], "last_id": 1, "colors_given": true}}"#,
    )
    .expect("the mock's account");
}

/// The mock agent keeps an account's login in `MOCK_HOME`, and takes `MOCK_API_KEY` as one, as
/// its "mock-env-key" login does.
fn mock_accounts() -> crate::AgentDescription {
    crate::AgentDescription {
        home_variables: BTreeMap::from([("MOCK_HOME".into(), String::new())]),
        shared_folders: BTreeMap::new(),
        external_links: Vec::new(),
        file_storage: BTreeMap::new(),
        home_files: BTreeMap::from([(".mock/settings.json".into(), r#"{"sync": false}"#.into())]),
        // Tests that copy them name a normal home of their own, outside the user's.
        settings_files: Vec::new(),
        login_settings: BTreeMap::new(),
        normal_home: String::new(),
        login_variables: vec!["MOCK_API_KEY".into()],
        // Its External account's home is the user's: tests that link skills name their own.
        variables: BTreeMap::new(),
        acp_v2_variables: BTreeMap::new(),
        skills_folders: Vec::new(),
        outside_skills_folders: Vec::new(),
        login_check: crate::LoginCheck::Session,
        reader: None,
        key_login: Some(crate::KeyLogin {
            method: "mock-env-key".into(),
            variable: "MOCK_API_KEY".into(),
            reader: None,
        }),
        usage_page: None,
        no_usage_polling: false,
    }
}

/// The mock agent's `--usage`, which also says whether `MOCK_API_KEY` is a key that works.
fn mock_usage_reader(command: &AgentCommand) -> crate::Reader {
    let mut args = command.args.clone();
    args.push("--usage".into());
    crate::Reader::Command(crate::ReaderCommand {
        program: Some(command.path.to_string_lossy().into_owned()),
        args,
    })
}

fn mock_agent() -> Option<AgentCommand> {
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
    Some(AgentCommand {
        path: python,
        args: vec![script.to_string_lossy().into_owned()],
        env: Default::default(),
        env_remove: Vec::new(),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_other_protocol_versions() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let client = server.connect().await;
    assert_eq!(client.welcome.error, None);
    assert_eq!(client.welcome.pid, std::process::id());
    assert!(!client.welcome.machine.id.is_empty());

    let mut client = TestClient::connect_with_version(&server.handle, PROTOCOL_VERSION + 1).await;
    assert!(client.welcome.error.is_some());
    let closed: Option<ServerMessage> = read_message(&mut client.reader).await.expect("read");
    assert_eq!(closed, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_the_editors_installed_and_refuses_one_it_doesnt_know() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    match client.ok(Request::ListEditors).await {
        Response::Editors(installed) => {
            for id in installed {
                assert!(agentz_protocol::editors::find(&id).is_some(), "{id}");
            }
        }
        response => panic!("unexpected response: {response:?}"),
    }
    let error = client
        .request(Request::OpenInEditor {
            editor: "notepad".into(),
            path: server.project_dir.path().to_path_buf(),
            line: None,
        })
        .await
        .expect_err("an editor agentZ doesn't know");
    assert!(
        error.message.contains("unknown editor"),
        "{}",
        error.message
    );
}

/// A state file it can't read stops the server, which would otherwise start with no threads
/// and remove every thread's transcript and attachments as those of deleted threads.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_state_stops_the_server_and_keeps_the_threads_files() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let state = data_dir.path().join("state.json");
    std::fs::write(&state, b"{broken").expect("state");
    let transcript = data_dir.path().join("transcripts").join("42.json");
    let attachment = data_dir
        .path()
        .join("attachments")
        .join("42")
        .join("shot.png");
    for path in [&transcript, &attachment] {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder");
        std::fs::write(path, b"the user's").expect("file");
    }
    let config = ServerConfig {
        data_dir: data_dir.path().to_path_buf(),
        version: "0.0.0-test".into(),
        http_client: Arc::new(http_client::BlockedHttpClient),
        shell_environment_ready: futures::future::ready(()).boxed().shared(),
        custom_agents: BTreeMap::new(),
        agent_control: None,
        hands_pages_to_clients: false,
        terminal_shell: Some("/bin/sh".into()),
        title_generation_path: None,
        cloud_path: None,
        keep_awake: Vec::new(),
        listener: None,
        handed_over: None,
    };
    let Err(error) = crate::start(tokio::runtime::Handle::current(), config) else {
        panic!("the server started without its threads");
    };
    assert!(format!("{error:#}").contains("state.json"), "{error:#}");
    assert_eq!(std::fs::read(&state).expect("state"), b"{broken");
    assert!(transcript.exists() && attachment.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn prompts_a_thread_and_names_it() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(session.projects.projects.is_empty());

    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello there"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello there"
        })
        .await;
    // The first prompt names the thread, and the session subscription hears about it.
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects
                    .threads
                    .iter()
                    .any(|thread| thread.id == thread_id && thread.title == "hello there")
            })
        })
        .await;
    // The account's settings remember the options it offered.
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| !account.settings.known_config_options.is_empty())
        })
        .await;

    client.ok(Request::DeleteThread(thread_id)).await;
    client
        .wait_until(|client| {
            client
                .events
                .iter()
                .any(|event| *event == Event::ConnectionClosed(connection))
        })
        .await;
    let error = client
        .request(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
        })
        .await;
    assert!(error.is_err());
}

/// A thread from when agents ran on their own login (no account) keeps its conversation to
/// read, and its agent never starts there.
#[tokio::test(flavor = "multi_thread")]
async fn threads_on_the_agents_own_login_are_kept_to_read() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    // As a thread from before was kept: on no account.
    let state_path = server.data_dir.path().join("state.json");
    let mut state: Value =
        serde_json::from_str(&std::fs::read_to_string(&state_path).expect("state")).expect("json");
    for thread in state["threads"].as_array_mut().expect("threads") {
        thread["account"] = Value::Null;
    }
    std::fs::write(&state_path, state.to_string()).expect("state");
    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            matches!(
                client.thread(connection).status(),
                ConnectionStatus::Failed(reason) if reason.contains("Mock's own login")
            )
        })
        .await;
    assert_eq!(agent_text(client.thread(connection)), "Echo: hello");
    assert!(
        client
            .request(Request::Prompt {
                connection,
                prompt: PromptPart::text("again"),
            })
            .await
            .is_err()
    );
    assert_eq!(agent_text(client.thread(connection)), "Echo: hello");
}

/// An agent agentZ can't keep accounts for doesn't run: its threads say why, and take no
/// messages.
#[tokio::test(flavor = "multi_thread")]
async fn agents_without_accounts_of_agentzs_dont_run() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        |config| {
            for agent in config.custom_agents.values_mut() {
                agent.accounts = None;
            }
        },
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            matches!(
                client.thread(connection).status(),
                ConnectionStatus::Failed(error)
                    if error.starts_with("agentZ can't keep Mock's logins itself")
            )
        })
        .await;
    assert!(
        client
            .request(Request::Prompt {
                connection,
                prompt: PromptPart::text("hello"),
            })
            .await
            .is_err()
    );
}

/// Retry sends a message whose turn failed again, with the conversation a fork brings, which
/// went with it the first time. The thread shows the message once.
#[tokio::test(flavor = "multi_thread")]
async fn retries_a_failed_message() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let old = ConnectionId::Thread(thread_id);
    client.subscribe_thread(old).await;
    client
        .ok(Request::Prompt {
            connection: old,
            prompt: PromptPart::text("build the page"),
        })
        .await;
    client
        .wait_until(|client| {
            !client.thread(old).is_working() && !agent_text(client.thread(old)).is_empty()
        })
        .await;
    let Response::ThreadCreated(new_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: 1,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let new = ConnectionId::Thread(new_id);
    client.subscribe_thread(new).await;

    client
        .ok(Request::Prompt {
            connection: new,
            prompt: PromptPart::text("network-error"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(new);
            !thread.is_working() && thread.failed_message() == Some(FailedMessage::TurnFailed)
        })
        .await;
    client.ok(Request::RetryMessage(new)).await;
    client
        .wait_until(|client| {
            let thread = client.thread(new);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: network-error [with agentz://handoff]")
        })
        .await;
    let thread = client.thread(new);
    assert_eq!(thread.failed_message(), None);
    assert_eq!(thread.turn_error(), None);
    let user_messages = thread
        .entries()
        .iter()
        .filter(|entry| matches!(entry, Entry::UserMessage(_)))
        .count();
    // The one the fork began with, and the retried one once.
    assert_eq!(user_messages, 2);
}

/// A thread goes on with another account between turns, in a session of its own, which its next
/// message tells the conversation so far. Back on the first account, the thread's first session
/// loads again and is told only what happened since it left.
#[tokio::test(flavor = "multi_thread")]
async fn switches_a_threads_account_between_turns() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("build the page"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: build the page"
        })
        .await;
    let record = |client: &TestClient| {
        client
            .projects
            .as_ref()
            .and_then(|projects| {
                projects
                    .threads
                    .iter()
                    .find(|thread| thread.id == thread_id)
            })
            .cloned()
            .expect("the thread")
    };
    client
        .wait_until(|client| record(client).session_id.is_some())
        .await;
    let first_session = record(&client).session_id;

    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    client
        .ok(Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(work),
        })
        .await;
    client
        .wait_until(|client| record(client).account == Some(work))
        .await;
    let thread = record(&client);
    assert_eq!(thread.session_id, None);
    assert_eq!(thread.other_sessions.len(), 1);
    assert_eq!(
        thread.other_sessions[0].session_id,
        first_session.clone().expect("a session")
    );
    // It saw the whole conversation.
    assert_eq!(
        thread.other_sessions[0].seen,
        client.thread(connection).entries().len()
    );
    client
        .wait_until(|client| !client.thread(connection).pending_handoffs().is_empty())
        .await;
    let handoff = client
        .thread(connection)
        .pending_handoffs()
        .first()
        .cloned()
        .expect("what the new account hasn't seen waits for the next message");
    assert_eq!(handoff.messages, 2);
    assert!(handoff.text.contains("you're taking over agentZ thread"));
    assert!(
        handoff.text.contains(
            "<message from=\"user\" turn=\"1\" position=\"0\">\nbuild the page\n</message>"
        )
    );
    let saved = server
        .data_dir
        .path()
        .join(format!("handoffs/{}.json", thread_id.0));
    assert!(saved.exists());
    // The conversation stays as it was.
    assert_eq!(
        agent_text(client.thread(connection)),
        "Echo: build the page"
    );

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("next"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: next [with agentz://handoff]")
        })
        .await;
    let thread = client.thread(connection);
    assert!(thread.pending_handoffs().is_empty());
    let message = thread
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the message");
    assert!(thread.handoff_mark(message).is_some());
    assert!(!saved.exists());
    client
        .wait_until(|client| record(client).session_id.is_some())
        .await;

    // Back on the first account, its session is the thread's again.
    client
        .ok(Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(AccountId(1)),
        })
        .await;
    client
        .wait_until(|client| record(client).account == Some(AccountId(1)))
        .await;
    assert_eq!(record(&client).session_id, first_session);
    client
        .wait_until(|client| !client.thread(connection).pending_handoffs().is_empty())
        .await;
    let handoff = client
        .thread(connection)
        .pending_handoffs()
        .first()
        .cloned()
        .expect("what happened since");
    assert_eq!(handoff.messages, 2);
    assert!(handoff.text.contains("you worked on agentZ thread"));
    // At its place in the thread, for agentz_thread_read.
    assert!(handoff.text.contains(&format!(
        "<message from=\"user\" turn=\"2\" position=\"{message}\">\nnext\n</message>"
    )));
    assert!(!handoff.text.contains("turn=\"1\""));

    // Its own account again, with nothing new to tell.
    client
        .ok(Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(work),
        })
        .await;
    client
        .wait_until(|client| {
            record(client).account == Some(work)
                && client.thread(connection).pending_handoffs().is_empty()
        })
        .await;
    assert!(!saved.exists());
}

/// The thread's agent changes only between turns.
#[tokio::test(flavor = "multi_thread")]
async fn refuses_to_switch_a_working_threads_agent() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("slow"),
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    let error = client
        .request(Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(work),
        })
        .await
        .expect_err("a working thread keeps its agent");
    assert!(error.message.contains("working"), "{}", error.message);
}

/// An agent that forks sessions forks the source's for a fork from its last reply, which then
/// knows the conversation: none waits for the fork's first message, and the fork goes on in
/// that session. A fork from an earlier reply, which the source's session can't be, brings the
/// conversation with its first message as before.
#[tokio::test(flavor = "multi_thread")]
async fn forks_the_agents_session_from_the_last_reply() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    command.env.insert("MOCK_FORK".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let source = ConnectionId::Thread(thread_id);
    client.subscribe_thread(source).await;
    for (prompt, reply) in [
        ("build the page", "Echo: build the page"),
        ("add a test", "Echo: add a test"),
    ] {
        client
            .ok(Request::Prompt {
                connection: source,
                prompt: PromptPart::text(prompt),
            })
            .await;
        client
            .wait_until(|client| {
                let thread = client.thread(source);
                !thread.is_working() && agent_text(thread).ends_with(reply)
            })
            .await;
    }
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .is_some_and(|thread| thread.session_id.is_some())
        })
        .await;
    let entries = client.thread(source).entries().to_vec();
    let first_reply = entries
        .iter()
        .position(|entry| matches!(entry, Entry::AgentMessage(_)))
        .expect("the first reply");
    let last_reply = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::AgentMessage(_)))
        .expect("the last reply");

    let Response::ThreadCreated(fork_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: last_reply,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let fork = ConnectionId::Thread(fork_id);
    client.subscribe_thread(fork).await;
    client
        .wait_until(|client| {
            let thread = client.thread(fork);
            thread.session_restore() == Some(SessionRestore::Forked)
                && thread.pending_handoffs().is_empty()
                && client
                    .project_thread(fork_id)
                    .and_then(|thread| thread.session_id.as_deref())
                    == Some("session-1-fork")
        })
        .await;
    // It keeps the conversation it began with, and its source.
    assert_eq!(client.thread(fork).entries(), entries.as_slice());
    assert_eq!(
        client
            .project_thread(fork_id)
            .and_then(|thread| thread.forked_from),
        Some(projects::ForkPoint {
            thread: thread_id,
            entries: entries.len(),
        })
    );
    let saved = server
        .data_dir
        .path()
        .join(format!("handoffs/{}.json", fork_id.0));
    assert!(!saved.exists());
    client
        .ok(Request::Prompt {
            connection: fork,
            prompt: PromptPart::text("recall"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(fork);
            !thread.is_working()
                && agent_text(thread).ends_with("Remembered: build the page, add a test")
        })
        .await;

    let Response::ThreadCreated(early_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: first_reply,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let early = ConnectionId::Thread(early_id);
    client.subscribe_thread(early).await;
    client
        .wait_until(|client| client.thread(early).status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        client.thread(early).session_restore(),
        Some(SessionRestore::New)
    );
    let handoff = client
        .thread(early)
        .pending_handoffs()
        .first()
        .cloned()
        .expect("the conversation waits for the fork's first message");
    assert_eq!(handoff.source, HandoffSource::Fork { source: thread_id });
    client
        .ok(Request::Prompt {
            connection: early,
            prompt: PromptPart::text("try another way"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(early);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: try another way [with agentz://handoff]")
        })
        .await;
}
/// Fork from This Response: a thread in the same folder that begins with the conversation up
/// to the end of that reply's turn, which its first message brings. Merge Back hands what
/// happened in the fork since to the source's next message.
#[tokio::test(flavor = "multi_thread")]
async fn forks_a_thread_from_a_reply_and_merges_it_back() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let source = ConnectionId::Thread(thread_id);
    client.subscribe_thread(source).await;
    for (prompt, reply) in [
        ("build the page", "Echo: build the page"),
        ("add a test", "Echo: add a test"),
    ] {
        client
            .ok(Request::Prompt {
                connection: source,
                prompt: PromptPart::text(prompt),
            })
            .await;
        client
            .wait_until(|client| {
                let thread = client.thread(source);
                !thread.is_working() && agent_text(thread).ends_with(reply)
            })
            .await;
    }
    let entries = client.thread(source).entries().to_vec();
    let reply = entries
        .iter()
        .position(|entry| matches!(entry, Entry::AgentMessage(_)))
        .expect("the first reply");
    let end = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the second message");

    let error = client
        .request(Request::ForkThread {
            thread_id,
            entry: end,
        })
        .await
        .expect_err("a message isn't a reply");
    assert!(error.message.contains("reply"), "{}", error.message);
    let error = client
        .request(Request::MergeBack(thread_id))
        .await
        .expect_err("the thread isn't a fork");
    assert!(error.message.contains("isn't a fork"), "{}", error.message);

    let Response::ThreadCreated(fork_id) = client
        .ok(Request::ForkThread {
            thread_id,
            entry: reply,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let fork = ConnectionId::Thread(fork_id);
    client.subscribe_thread(fork).await;
    let record = |client: &TestClient, id: ThreadId| {
        client
            .projects
            .as_ref()
            .and_then(|projects| projects.threads.iter().find(|thread| thread.id == id))
            .cloned()
            .expect("the thread")
    };
    let fork_record = record(&client, fork_id);
    assert_eq!(
        fork_record.title,
        format!("{} fork", record(&client, thread_id).title)
    );
    assert_eq!(
        fork_record.forked_from,
        Some(projects::ForkPoint {
            thread: thread_id,
            entries: end,
        })
    );
    assert!(!fork_record.is_draft);
    assert_eq!(client.thread(fork).entries(), &entries[..end]);
    let handoff = client
        .thread(fork)
        .pending_handoffs()
        .first()
        .cloned()
        .expect("the conversation waits for the fork's first message");
    assert_eq!(handoff.source, HandoffSource::Fork { source: thread_id });
    assert_eq!(handoff.messages, 2);
    assert!(handoff.text.contains("is a fork of thread"));
    assert!(!handoff.text.contains("add a test"));
    let saved = server
        .data_dir
        .path()
        .join(format!("handoffs/{}.json", fork_id.0));
    assert!(saved.exists());

    client
        .ok(Request::Prompt {
            connection: fork,
            prompt: PromptPart::text("try another way"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(fork);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: try another way [with agentz://handoff]")
        })
        .await;
    assert!(client.thread(fork).pending_handoffs().is_empty());
    client.wait_until(|_| !saved.exists()).await;

    // Merged twice before the source's next message, it brings the latest once.
    client.ok(Request::MergeBack(fork_id)).await;
    client.ok(Request::MergeBack(fork_id)).await;
    let pending = client.thread(source).pending_handoffs().to_vec();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(matches!(
        &pending[0].source,
        HandoffSource::Merge { fork, .. } if *fork == fork_id
    ));
    assert_eq!(pending[0].messages, 2);
    assert!(pending[0].text.contains("Merged back"));
    assert!(pending[0].text.contains("try another way"));
    assert!(!pending[0].text.contains("turn=\"1\""));

    client
        .ok(Request::Prompt {
            connection: source,
            prompt: PromptPart::text("keep it"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(source);
            !thread.is_working()
                && agent_text(thread).ends_with("Echo: keep it [with agentz://handoff]")
        })
        .await;
    let thread = client.thread(source);
    assert!(thread.pending_handoffs().is_empty());
    let message = thread
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
        .expect("the message");
    assert!(matches!(
        thread.handoff_mark(message).map(|mark| &mark.source),
        Some(HandoffSource::Merge { fork, .. }) if *fork == fork_id
    ));
}

/// An archived thread's agent stops once nothing needs it and no client has the thread open,
/// and opening the thread again starts it.
#[tokio::test(flavor = "multi_thread")]
async fn stops_the_agent_of_an_archived_thread_left_idle() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let closed = dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    client.ok(Request::ArchiveThread(thread_id)).await;
    // It runs while it's open, past the moment a view takes to be rebuilt.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!closed.exists());

    client.ok(Request::UnsubscribeThread(connection)).await;
    // The file is there as soon as the mock opens it, before it has written the session.
    let deadline = Instant::now() + Duration::from_secs(10);
    let closed_sessions = loop {
        let closed_sessions = std::fs::read_to_string(&closed).unwrap_or_default();
        if !closed_sessions.is_empty() || Instant::now() >= deadline {
            break closed_sessions;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(
        closed_sessions.lines().count(),
        1,
        "the agent closed its session once"
    );

    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| client.thread(connection).status() == &ConnectionStatus::Ready)
        .await;
}

/// An agent that goes on sending after its turn, as Claude Agent does once a background task
/// ends, keeps running while it sends: it stops once it has been quiet for as long as its
/// thread allows.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_an_agent_that_works_after_its_turn() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let closed = dir.path().join("closed");
    command.env.insert(
        "MOCK_CLOSED_FILE".into(),
        closed.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("Working in the background.")
        })
        .await;
    // Archived, so 3 seconds without work would stop it.
    client.ok(Request::ArchiveThread(thread_id)).await;
    client.ok(Request::UnsubscribeThread(connection)).await;

    // It goes on for six seconds after its turn.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!closed.exists(), "the agent stopped while it worked");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !closed.exists() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(closed.exists(), "the agent kept running once it went quiet");
}

/// A new thread is a draft until its first message, as in t3code: one left with nothing typed
/// is removed, and one with typed text stays until that's cleared.
#[tokio::test(flavor = "multi_thread")]
async fn removes_drafts_left_empty() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let old = ConnectionId::Thread(thread_id);
    client.subscribe_thread(old).await;
    let thread = |client: &TestClient, thread_id: ThreadId| {
        client
            .projects
            .as_ref()
            .and_then(|projects| {
                projects
                    .threads
                    .iter()
                    .find(|thread| thread.id == thread_id)
            })
            .cloned()
    };
    assert!(thread(&client, thread_id).is_some_and(|thread| thread.is_draft));
    client
        .ok(Request::Prompt {
            connection: old,
            prompt: PromptPart::text("build the page"),
        })
        .await;
    client
        .wait_until(|client| {
            let view = client.thread(old);
            !view.is_working() && agent_text(view) == "Echo: build the page"
        })
        .await;
    assert!(thread(&client, thread_id).is_some_and(|thread| !thread.is_draft));

    let project_id = thread(&client, thread_id)
        .expect("the thread exists")
        .project_id;
    let mut drafts = Vec::new();
    for _ in 0..2 {
        match client
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),
            })
            .await
        {
            Response::ThreadCreated(thread_id) => drafts.push(thread_id),
            response => panic!("unexpected response: {response:?}"),
        }
    }
    let [left, typed] = drafts[..] else {
        panic!("expected two threads");
    };
    for thread_id in drafts.iter().copied() {
        client
            .subscribe_thread(ConnectionId::Thread(thread_id))
            .await;
    }
    client
        .ok(Request::SetUnsentText {
            thread_id: typed,
            text: Some("fix the header".into()),
            mentions: Vec::new(),
        })
        .await;
    let mention = projects::UnsentMention {
        range: 8..19,
        target: projects::Mentioned::Path("/tmp/footer.css".into()),
    };
    client
        .ok(Request::SetUnsentText {
            thread_id,
            text: Some("and the @footer.css".into()),
            mentions: vec![mention.clone()],
        })
        .await;
    for thread_id in drafts.iter().copied() {
        client
            .ok(Request::UnsubscribeThread(ConnectionId::Thread(thread_id)))
            .await;
    }
    client
        .wait_until(|client| thread(client, left).is_none())
        .await;
    let typed_thread = thread(&client, typed).expect("typed text keeps a draft");
    assert!(typed_thread.is_draft);
    assert_eq!(typed_thread.unsent_text.as_deref(), Some("fix the header"));
    let typed_in_thread = thread(&client, thread_id).expect("the thread");
    assert_eq!(
        typed_in_thread.unsent_text.as_deref(),
        Some("and the @footer.css")
    );
    assert_eq!(typed_in_thread.unsent_mentions, vec![mention]);
    // Cleared, the draft goes like any other left empty.
    client
        .ok(Request::SetUnsentText {
            thread_id: typed,
            text: None,
            mentions: Vec::new(),
        })
        .await;
    client
        .wait_until(|client| thread(client, typed).is_none())
        .await;
    assert!(thread(&client, thread_id).is_some());
}

/// The point of the server: a turn keeps going without a client, and the next client sees
/// where it got to.
#[tokio::test(flavor = "multi_thread")]
async fn threads_outlive_their_clients() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("permission"),
        })
        .await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    drop(client);

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert_eq!(session.projects.blocked_threads, vec![thread_id]);
    assert_eq!(session.projects.working_threads, vec![thread_id]);
    client.projects = Some(session.projects);
    client.subscribe_thread(connection).await;
    let thread = client.thread(connection);
    assert!(thread.is_working());
    let request = thread
        .state
        .permission_requests
        .first()
        .expect("the request is still waiting")
        .clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id: request.tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).ends_with("(chose allow)")
        })
        .await;
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects.blocked_threads.is_empty()
                    && projects.working_threads.is_empty()
                    && projects
                        .threads
                        .iter()
                        .any(|thread| thread.id == thread_id && thread.completed_at.is_some())
            })
        })
        .await;
}

/// The server keeps the machine awake while an agent works (Zed's idle sleep prevention), and
/// lets it sleep once the turn is over, or while it waits for the user.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_machine_awake_while_agents_work() {
    let Some(command) = mock_agent() else {
        return;
    };
    let holds = tempfile::tempdir().expect("temp dir");
    let log = holds.path().join("holds");
    let hold = crate::KeepAwakeCommand::new(
        "/bin/sh",
        [
            "-c".to_string(),
            r#"echo start >> "$0"; cat; echo end >> "$0""#.to_string(),
            log.display().to_string(),
        ],
    );
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.keep_awake = vec![hold],
    ) else {
        return;
    };
    // How many holds were taken, and how many of them let go.
    let holds = || {
        let log = std::fs::read_to_string(&log).unwrap_or_default();
        let count = |line: &str| log.lines().filter(|logged| *logged == line).count();
        (count("start"), count("end"))
    };

    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("slow"),
        })
        .await;
    eventually("it's held", || {
        let (started, ended) = holds();
        started > ended
    })
    .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "One two three four five"
        })
        .await;
    eventually("it's let go", || holds() == (1, 1)).await;

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("permission"),
        })
        .await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    eventually("it's let go while asking", || {
        let (started, ended) = holds();
        started == ended
    })
    .await;
    // A hold taken before the question would have shown by now.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (started, ended) = holds();
    assert_eq!(
        started, ended,
        "nothing holds the machine awake while the agent asks"
    );
}

/// Waits until `done`, checking every 20 milliseconds.
async fn eventually(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(TIMEOUT, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
}

/// A tool call the agent left running when its turn was stopped shows as stopped.
#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_turn_stops_its_tool_calls() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
        })
        .await;
    let running = |thread: &ThreadView| {
        thread.entries().iter().find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.title == "sleep 60" => Some(tool_call.clone()),
            _ => None,
        })
    };
    client
        .wait_until(|client| running(client.thread(connection)).is_some())
        .await;
    assert!(running(client.thread(connection)).is_some_and(|tool_call| tool_call.is_running()));
    client.ok(Request::Cancel(connection)).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    let stopped = running(client.thread(connection)).expect("the tool call");
    assert!(stopped.stopped);
    assert!(!stopped.is_running());
    assert_eq!(stopped.status, acp::ToolCallStatus::InProgress);
}

/// An approved plan notes the mode it left, as Claude Agent's ExitPlanMode leaves plan mode.
#[tokio::test(flavor = "multi_thread")]
async fn an_approved_plan_notes_its_mode_switch() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("plan"),
        })
        .await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    assert_eq!(
        config_value(client.thread(connection), "mode").as_deref(),
        Some("plan")
    );
    let request = client.thread(connection).state.permission_requests[0].clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id: request.tool_call_id,
            option_id: acp::PermissionOptionId::new("exit-plan-default"),
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    let switch = client
        .thread(connection)
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.kind == acp::ToolKind::SwitchMode => {
                tool_call.mode_switch.clone()
            }
            _ => None,
        });
    assert_eq!(
        switch,
        Some(ModeSwitch {
            from: "Plan".into(),
            to: "Default".into(),
        })
    );
}

/// The sidebar shows a thread whose agent asked for input as awaiting it, until it's answered.
#[tokio::test(flavor = "multi_thread")]
async fn threads_waiting_for_input_are_marked() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("form"),
        })
        .await;
    let awaiting_input = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.awaiting_input_threads.contains(&thread_id))
    };
    client
        .wait_until(move |client| {
            awaiting_input(client) && !client.thread(connection).elicitations().is_empty()
        })
        .await;
    let elicitation = client
        .thread(connection)
        .elicitations()
        .first()
        .expect("the agent asked for input")
        .clone();
    client
        .ok(Request::RespondToElicitation {
            connection,
            elicitation: elicitation.id,
            action: acp::ElicitationAction::Decline,
        })
        .await;
    client
        .wait_until(move |client| !awaiting_input(client))
        .await;
}

/// A snoozed thread keeps its wake time until a message brings it back, and one waiting on the
/// user isn't snoozed (t3code's snooze).
#[tokio::test(flavor = "multi_thread")]
async fn snoozed_threads_wake_when_messaged() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    let snoozed_until = move |client: &TestClient| client.project_thread(thread_id)?.snoozed_until;

    let error = client
        .request(Request::SnoozeThread {
            thread_id,
            until: SystemTime::now() - Duration::from_secs(60),
        })
        .await
        .expect_err("a wake time that has passed");
    assert_eq!(error.message, "the wake time has passed");
    let until = SystemTime::now() + Duration::from_secs(3600);
    client.ok(Request::SnoozeThread { thread_id, until }).await;
    client
        .wait_until(move |client| snoozed_until(client) == Some(until))
        .await;

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("form"),
        })
        .await;
    client
        .wait_until(move |client| {
            snoozed_until(client).is_none()
                && client
                    .project_thread(thread_id)
                    .is_some_and(|thread| thread.woke_at.is_some())
        })
        .await;
    client
        .wait_until(move |client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.awaiting_input_threads.contains(&thread_id))
        })
        .await;
    let error = client
        .request(Request::SnoozeThread { thread_id, until })
        .await
        .expect_err("waiting for input");
    assert_eq!(
        error.message,
        "the thread is waiting for your answer, so it can't be snoozed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn login_sessions_log_in_and_close_with_their_client() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    // Never on the agent's own login.
    let error = client
        .request(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: None,
        })
        .await
        .expect_err("not on the agent's own login");
    assert!(
        error.message.contains("only on accounts it keeps"),
        "{error:?}"
    );
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let connection = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| !client.thread(connection).auth_methods().is_empty())
        .await;
    client
        .ok(Request::Authenticate {
            connection,
            method_id: acp::AuthMethodId::new("mock-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| account.settings.login_method.as_deref() == Some("Log In"))
        })
        .await;
    drop(client);

    let mut client = server.connect().await;
    // Closed when its client went away; give the server a moment to hear about it.
    let mut closed = false;
    for _ in 0..50 {
        if client
            .request(Request::SubscribeThread(connection))
            .await
            .is_err()
        {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(closed);
}

/// An agent's sessions list with the project each would go to, import as threads in that
/// project (once), and load their conversation when opened.
#[tokio::test(flavor = "multi_thread")]
async fn lists_and_imports_an_agents_sessions() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    // Agents report folders as they were given, which may not be canonical (`/var` on macOS
    // is `/private/var`).
    let project_path = project_dir.path().to_path_buf();
    let elsewhere = data_dir.path().to_path_buf();
    let sessions_file = data_dir.path().join("sessions.json");
    let sessions = json!([
        {"sessionId": "fix-login", "cwd": project_path, "title": "Fix the login",
         "updatedAt": "2026-05-01T10:00:00Z",
         "history": [{"sessionUpdate": "agent_message_chunk",
                      "content": {"type": "text", "text": "Fixed it earlier."}}]},
        {"sessionId": "untitled", "cwd": project_path},
        {"sessionId": "other-folder", "cwd": elsewhere, "title": "Somewhere else"},
    ]);
    std::fs::write(&sessions_file, sessions.to_string()).expect("writing sessions");
    command.env.insert(
        "MOCK_SESSIONS_FILE".into(),
        sessions_file.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(data_dir, project_dir, command) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::ProjectAdded(project_id) = client
        .ok(Request::AddProject {
            path: project_path.clone(),
        })
        .await
    else {
        panic!("expected a project");
    };
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_IMPORT_SESSIONS)
    );

    let list = async |client: &mut TestClient| match client
        .ok(Request::ListAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    {
        Response::AgentSessions(AgentSessions::Listed(sessions)) => sessions,
        response => panic!("unexpected response: {response:?}"),
    };
    let sessions = list(&mut client).await;
    let summary: Vec<_> = sessions
        .iter()
        .map(|session| {
            (
                session.session_id.as_str(),
                session.title.as_deref(),
                session.project_id,
                session.thread_id,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("fix-login", Some("Fix the login"), Some(project_id), None),
            ("untitled", None, Some(project_id), None),
            ("other-folder", Some("Somewhere else"), None, None),
        ]
    );
    let updated_at = sessions[0].updated_at.expect("a time");
    assert_eq!(
        updated_at
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after the epoch")
            .as_secs(),
        1_777_629_600
    );

    let Response::ThreadsImported(imported) = client
        .ok(Request::ImportAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
            sessions: sessions.clone(),
            archived: false,
        })
        .await
    else {
        panic!("expected imported threads");
    };
    assert_eq!(imported.len(), 2, "the session outside a project stays out");
    let projects = client.projects.clone().expect("projects");
    let titles: Vec<_> = imported
        .iter()
        .map(|id| {
            let thread = projects
                .threads
                .iter()
                .find(|thread| thread.id == *id)
                .expect("an imported thread");
            (thread.title.as_str(), thread.last_activity_at)
        })
        .collect();
    assert_eq!(titles[0], ("Fix the login", Some(updated_at)));
    assert_eq!(titles[1].0, "Imported thread");

    let listed_again = list(&mut client).await;
    assert_eq!(listed_again[0].thread_id, Some(imported[0]));
    let Response::ThreadsImported(again) = client
        .ok(Request::ImportAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
            sessions,
            archived: false,
        })
        .await
    else {
        panic!("expected imported threads");
    };
    assert!(again.is_empty(), "sessions are imported once");

    let connection = ConnectionId::Thread(imported[0]);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| agent_text(client.thread(connection)) == "Fixed it earlier.")
        .await;
}

/// Threads left alone for as many days as the setting says are archived, but not those used
/// since, nor one a client has open. The server keeps the setting.
#[tokio::test(flavor = "multi_thread")]
async fn threads_left_alone_are_archived_when_asked() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let project_path = project_dir.path().to_path_buf();
    let sessions_file = data_dir.path().join("sessions.json");
    let sessions = json!([
        {"sessionId": "forgotten", "cwd": project_path, "title": "Forgotten",
         "updatedAt": "2020-01-01T00:00:00Z"},
        {"sessionId": "open", "cwd": project_path, "title": "Open",
         "updatedAt": "2020-01-01T00:00:00Z"},
        {"sessionId": "recent", "cwd": project_path, "title": "Recent",
         "updatedAt": "2999-01-01T00:00:00Z"},
    ]);
    std::fs::write(&sessions_file, sessions.to_string()).expect("writing sessions");
    command.env.insert(
        "MOCK_SESSIONS_FILE".into(),
        sessions_file.to_string_lossy().into_owned(),
    );
    let Some(server) = TestServer::start_with_agent(data_dir, project_dir, command) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
        .ok(Request::AddProject {
            path: project_path.clone(),
        })
        .await;
    let Response::AgentSessions(AgentSessions::Listed(sessions)) = client
        .ok(Request::ListAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected sessions");
    };
    let Response::ThreadsImported(imported) = client
        .ok(Request::ImportAgentSessions {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
            sessions,
            archived: false,
        })
        .await
    else {
        panic!("expected imported threads");
    };
    let [forgotten, open, recent] = imported[..] else {
        panic!("expected three threads");
    };
    client.subscribe_thread(ConnectionId::Thread(open)).await;

    client.ok(Request::SetAutoArchive(Some(3))).await;
    let is_archived = |client: &TestClient, thread_id: ThreadId| {
        client
            .projects
            .as_ref()
            .and_then(|projects| {
                projects
                    .threads
                    .iter()
                    .find(|thread| thread.id == thread_id)
            })
            .is_some_and(|thread| thread.archived_at.is_some())
    };
    client
        .wait_until(|client| is_archived(client, forgotten))
        .await;
    assert!(!is_archived(&client, open), "a client has it open");
    assert!(!is_archived(&client, recent), "it was used lately");
    let kept = std::fs::read_to_string(server.data_dir.path().join("auto-archive.json"))
        .expect("the setting is kept");
    assert_eq!(kept.trim(), "3");
}

/// Custom agents are added, changed and removed while the server runs. Saving starts the agent
/// once: its name fills a blank one, its version shows, and one that doesn't start says why.
#[tokio::test(flavor = "multi_thread")]
async fn custom_agents_are_saved_after_they_start() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let Some(mut mock) = mock_agent() else {
        return;
    };
    let mut client = server.connect().await;
    let session = async |client: &mut TestClient| match client.ok(Request::SubscribeSession).await {
        Response::Session(session) => session,
        response => panic!("unexpected response: {response:?}"),
    };
    let save = |agent_id: Option<&AgentId>, name: &str, command: &AgentCommand| {
        Request::SaveCustomAgent(CustomAgentChange {
            agent_id: agent_id.cloned(),
            name: name.to_string(),
            command: command.clone(),
        })
    };

    mock.env.insert("TOKEN".into(), "secret".into());
    let Response::CustomAgentSaved(agent_id) = client.ok(save(None, " ", &mock)).await else {
        panic!("expected a saved agent");
    };
    assert_eq!(agent_id, AgentId::new("custom-mock-agent"));
    let snapshot = session(&mut client).await;
    let listing = snapshot.registry.agent(&agent_id).expect("listed");
    assert_eq!(listing.name().as_ref(), "Mock Agent");
    assert_eq!(listing.version().as_ref(), "1.2.3");
    let command = listing.custom_command.clone().expect("a custom agent");
    assert_eq!(command.path, mock.path);
    assert!(
        command.env.is_empty(),
        "the environment is the agent's settings'"
    );
    assert_eq!(
        snapshot.agent_settings[&agent_id].env.get("TOKEN"),
        Some(&"secret".to_string())
    );
    let stored = crate::load_custom_agents(server.data_dir.path()).expect("custom.json");
    assert_eq!(stored[&agent_id].name.as_ref(), "Mock Agent");

    // Two installed agents by one name would look the same in pickers.
    let taken = client
        .request(save(None, "mock", &mock))
        .await
        .expect_err("the name is taken");
    assert!(
        taken.message.contains("already called mock"),
        "{}",
        taken.message
    );

    let broken = AgentCommand {
        path: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            "echo 'no such column: project_id' >&2; exit 3".into(),
        ],
        env: Default::default(),
        env_remove: Vec::new(),
    };
    let failed = client
        .request(save(None, "Broken", &broken))
        .await
        .expect_err("it doesn't start");
    assert!(
        failed.message.starts_with("It didn't start"),
        "{}",
        failed.message
    );
    assert!(
        failed.message.contains("no such column: project_id"),
        "{}",
        failed.message
    );

    // Its id stays, since threads keep it.
    let Response::CustomAgentSaved(renamed) =
        client.ok(save(Some(&agent_id), "Renamed", &mock)).await
    else {
        panic!("expected a saved agent");
    };
    assert_eq!(renamed, agent_id);
    let snapshot = session(&mut client).await;
    assert_eq!(
        snapshot
            .registry
            .agent(&agent_id)
            .map(|agent| agent.name().to_string()),
        Some("Renamed".to_string())
    );

    client
        .ok(Request::RemoveCustomAgent(agent_id.clone()))
        .await;
    let snapshot = session(&mut client).await;
    assert!(snapshot.registry.agent(&agent_id).is_none());
    assert!(snapshot.registry.agent(&AgentId::new("mock")).is_some());
    let stored = crate::load_custom_agents(server.data_dir.path()).expect("custom.json");
    assert!(!stored.contains_key(&agent_id));
}

/// New threads start on Use for New Threads' account, else the first one, and keep it. With
/// none, agentZ never runs the agent on its own login: a new thread waits for an account, and
/// starts on the first one added.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_decide_where_new_threads_run() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents folder");
    std::fs::write(data_dir.path().join("agents/accounts.json"), "{}").expect("no accounts");
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(session.accounts.is_empty());
    let project_id = client.add_project(server.project_dir.path()).await;
    let create = |account| Request::CreateThread {
        project_id,
        agent_id: AgentId::new("mock"),
        workspace: Default::default(),
        account,
    };
    let account_of = |client: &TestClient, thread_id: ThreadId| {
        client
            .projects
            .as_ref()
            .and_then(|projects| {
                projects
                    .threads
                    .iter()
                    .find(|thread| thread.id == thread_id)
            })
            .expect("the thread")
            .account
    };

    let Response::ThreadCreated(waiting) = client.ok(create(AccountChoice::Default)).await else {
        panic!("expected a thread");
    };
    assert_eq!(account_of(&client, waiting), None);
    let connection = ConnectionId::Thread(waiting);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            matches!(
                client.thread(connection).status(),
                ConnectionStatus::Failed(error) if error.contains("only on accounts it keeps")
            )
        })
        .await;

    let mut added = Vec::new();
    for _ in 0..2 {
        match client.ok(Request::AddAccount(mock.clone())).await {
            Response::AccountAdded(id) => added.push(id),
            response => panic!("unexpected response: {response:?}"),
        }
    }
    let [work, side] = added[..] else {
        panic!("expected two accounts");
    };
    // The draft starts on the first.
    client
        .wait_until(|client| {
            account_of(client, waiting) == Some(work)
                && client.thread(connection).status() == &ConnectionStatus::Ready
        })
        .await;
    client
        .ok(Request::UpdateAccount {
            agent_id: mock.clone(),
            account: Some(work),
            change: AccountChange::Rename(Some("Work".into())),
        })
        .await;

    let Response::ThreadCreated(on_work) = client.ok(create(AccountChoice::Default)).await else {
        panic!("expected a thread");
    };
    assert_eq!(account_of(&client, on_work), Some(work));
    client
        .ok(Request::UpdateAccount {
            agent_id: mock.clone(),
            account: Some(side),
            change: AccountChange::MakeDefault,
        })
        .await;
    let Response::ThreadCreated(on_side) = client.ok(create(AccountChoice::Default)).await else {
        panic!("expected a thread");
    };
    assert_eq!(account_of(&client, on_side), Some(side));
    assert!(
        client
            .request(create(AccountChoice::Account(AccountId(99))))
            .await
            .is_err()
    );

    // A new account's folder starts with its agent's files. Removing the account deletes the
    // folder; its threads keep it.
    let home = server
        .data_dir
        .path()
        .join("accounts")
        .join("mock")
        .join(side.to_string());
    assert_eq!(
        std::fs::read_to_string(home.join(".mock/settings.json")).expect("the starting file"),
        r#"{"sync": false}"#
    );
    client
        .ok(Request::RemoveAccount {
            agent_id: mock.clone(),
            account: side,
        })
        .await;
    assert!(!home.exists());
    assert_eq!(account_of(&client, on_side), Some(side));
    let Response::ThreadCreated(after) = client.ok(create(AccountChoice::Default)).await else {
        panic!("expected a thread");
    };
    assert_eq!(account_of(&client, after), Some(work));

    let saved = std::fs::read_to_string(server.data_dir.path().join("agents/accounts.json"))
        .expect("accounts.json");
    let saved: serde_json::Value = serde_json::from_str(&saved).expect("json");
    assert_eq!(saved["mock"]["accounts"][0]["label"], "Work");
    assert_eq!(saved["mock"]["accounts"].as_array().map(Vec::len), Some(1));
}

/// An agent's accounts share their defaults for new threads, and a choice made in a thread
/// becomes the default of every account that uses Shared's. An account that sets its own
/// starts from a copy of Shared's, and the choices in its threads stay its own.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_share_defaults_unless_they_set_their_own() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let value = |value: &str| acp::SessionConfigOptionValue::value_id(value.to_string());
    // Both use Shared's, so one's default is the other's too.
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(work),
            change: AgentSettingsChange::SetDefaultConfigOption {
                config_id: "model".into(),
                value: Some(value("opus")),
            },
        })
        .await;
    assert!(
        client
            .request(Request::UpdateAgentSettings {
                agent_id: mock.clone(),
                account: Some(AccountId(99)),
                change: AgentSettingsChange::SetDefaultMode(None),
            })
            .await
            .is_err()
    );
    let create = async |client: &mut TestClient, account| match client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: Default::default(),
            account,
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let on_work = create(&mut client, AccountChoice::Account(work)).await;
    let first = create(&mut client, AccountChoice::Account(AccountId(1))).await;
    client.wait_until_ready(on_work).await;
    client.wait_until_ready(first).await;
    let model = |client: &TestClient, thread_id| {
        config_value(client.thread(ConnectionId::Thread(thread_id)), "model")
    };
    assert_eq!(model(&client, on_work).as_deref(), Some("opus"));
    assert_eq!(model(&client, first).as_deref(), Some("opus"));

    // Work's own start as a copy of Shared's, and the choices in its threads stay its own,
    // while the first account's thread changes Shared's.
    client
        .ok(Request::UseSharedAccountSettings {
            agent_id: mock.clone(),
            account: Some(work),
            section: SharedAccountSection::Defaults,
            on: false,
        })
        .await;
    for (thread_id, effort) in [(on_work, "high"), (first, "low")] {
        client
            .ok(Request::SetConfigOption {
                connection: ConnectionId::Thread(thread_id),
                config_id: acp::SessionConfigId::new("effort"),
                value: value(effort),
            })
            .await;
    }
    let defaults = |client: &TestClient| {
        let accounts = client.accounts("mock");
        let own = accounts
            .account(work)
            .map(|account| account.settings.default_config_options.clone())
            .unwrap_or_default();
        let shared = accounts
            .shared
            .map(|shared| shared.default_config_options)
            .unwrap_or_default();
        (own, shared)
    };
    client
        .wait_until(|client| {
            let (own, shared) = defaults(client);
            own.get("effort") == Some(&value("high")) && shared.get("effort") == Some(&value("low"))
        })
        .await;
    let (own, shared) = defaults(&client);
    assert_eq!(own.get("model"), Some(&value("opus")));
    assert_eq!(shared.get("model"), Some(&value("opus")));
    let accounts = client.accounts("mock");
    assert!(accounts.sets_own(Some(work), SharedAccountSection::Defaults));
    assert!(!accounts.sets_own(Some(AccountId(1)), SharedAccountSection::Defaults));

    // Back on, its copy goes.
    client
        .ok(Request::UseSharedAccountSettings {
            agent_id: mock.clone(),
            account: Some(work),
            section: SharedAccountSection::Defaults,
            on: true,
        })
        .await;
    client
        .wait_until(|client| {
            !client
                .accounts("mock")
                .sets_own(Some(work), SharedAccountSection::Defaults)
                && defaults(client).0.is_empty()
        })
        .await;
}

/// A new account starts with the default account's Environment, defaults and settings files,
/// but not its login: Shared's where that account uses them, else a copy of its own, whose
/// defaults its first session doesn't offer are dropped. Copy settings from puts another
/// account's in their place, or Shared's.
#[tokio::test(flavor = "multi_thread")]
async fn new_accounts_copy_another_accounts_settings() {
    let Some(command) = mock_agent() else {
        return;
    };
    // The first account, kept from before its accounts shared settings, with a key of its
    // own.
    let data_dir = tempfile::tempdir().expect("temp dir");
    let first_home = data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(first_home.join(".mock")).expect("create");
    // The mock reads it only in an account's home, where it then offers two models.
    std::fs::write(
        first_home.join(".mock/settings.json"),
        r#"{"models": ["sonnet", "haiku"], "sync": true}"#,
    )
    .expect("write");
    std::fs::write(first_home.join("login"), "").expect("write");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents folder");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        json!({"mock": {"last_id": 1, "colors_given": true, "accounts": [{"id": 1, "settings": {
            "env": {"HTTPS_PROXY": "http://proxy:3128", "MOCK_API_KEY": "first-key"},
            "default_config_options": {"model": {"value": "opus"}, "effort": {"value": "high"}},
        }}]}})
        .to_string(),
    )
    .expect("accounts");
    let description = crate::AgentDescription {
        settings_files: vec![".mock/settings.json".into()],
        ..mock_accounts()
    };
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let first = AccountId(1);
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let proxy = BTreeMap::from([("HTTPS_PROXY".to_string(), "http://proxy:3128".to_string())]);
    let add = async |client: &mut TestClient| match client
        .ok(Request::AddAccount(AgentId::new("mock")))
        .await
    {
        Response::AccountAdded(id) => id,
        response => panic!("unexpected response: {response:?}"),
    };
    let settings_of = |client: &TestClient, id| {
        client
            .accounts("mock")
            .account(id)
            .map(|account| (account.settings_from, account.settings.clone()))
    };
    let home = |id: AccountId| {
        server
            .data_dir
            .path()
            .join("accounts/mock")
            .join(id.to_string())
    };
    let settings_file = |id: AccountId| -> Value {
        let text = std::fs::read_to_string(home(id).join(".mock/settings.json")).expect("read");
        serde_json::from_str(&text).expect("json")
    };

    let sets_own =
        |client: &TestClient, account, section| client.accounts("mock").sets_own(account, section);

    // The first account's login variable stays its own, so Shared starts from its
    // Environment without it, and from its defaults, which it then uses. The new account
    // copies its own Environment and uses Shared's defaults.
    let work = add(&mut client).await;
    client
        .wait_until(|client| settings_of(client, work).is_some())
        .await;
    let (from, settings) = settings_of(&client, work).expect("account");
    assert_eq!(from, SettingsSource::Account(first));
    assert_eq!(settings.env, proxy);
    assert!(settings.default_config_options.is_empty());
    let shared = client
        .accounts("mock")
        .shared
        .expect("the accounts share settings");
    assert_eq!(shared.env, proxy);
    assert_eq!(shared.default_config_options.len(), 2);
    assert!(sets_own(
        &client,
        Some(first),
        SharedAccountSection::Environment
    ));
    assert!(!sets_own(
        &client,
        Some(first),
        SharedAccountSection::Defaults
    ));
    assert!(sets_own(
        &client,
        Some(work),
        SharedAccountSection::Environment
    ));
    assert!(!sets_own(
        &client,
        Some(work),
        SharedAccountSection::Defaults
    ));
    // The file the home starts with keeps sessions to itself.
    assert_eq!(
        settings_file(work),
        json!({"models": ["sonnet", "haiku"], "sync": false})
    );
    assert!(!home(work).join("login").exists());

    // Its first session offers no Opus, so it takes the agent's model and Shared keeps Opus.
    let on_work = match client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
            workspace: Default::default(),
            account: AccountChoice::Account(work),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    client.wait_until_ready(on_work).await;
    client
        .wait_until(|client| {
            settings_of(client, work)
                .is_some_and(|(_, settings)| !settings.known_config_options.is_empty())
                && config_value(client.thread(ConnectionId::Thread(on_work)), "effort").as_deref()
                    == Some("high")
        })
        .await;
    assert_eq!(
        config_value(client.thread(ConnectionId::Thread(on_work)), "model").as_deref(),
        Some("sonnet")
    );
    assert_eq!(client.accounts("mock").shared, Some(shared.clone()));
    // Its own copy of Shared's leaves out what it doesn't offer.
    client
        .ok(Request::UseSharedAccountSettings {
            agent_id: mock.clone(),
            account: Some(work),
            section: SharedAccountSection::Defaults,
            on: false,
        })
        .await;
    client
        .wait_until(|client| sets_own(client, Some(work), SharedAccountSection::Defaults))
        .await;
    let (_, settings) = settings_of(&client, work).expect("account");
    assert_eq!(
        settings.default_config_options.keys().collect::<Vec<_>>(),
        ["effort"]
    );

    // The next one copies the account for new threads, which now sets its own of both.
    client
        .ok(Request::UpdateAccount {
            agent_id: mock.clone(),
            account: Some(work),
            change: AccountChange::MakeDefault,
        })
        .await;
    let side = add(&mut client).await;
    client
        .wait_until(|client| settings_of(client, side).is_some())
        .await;
    let (from, settings) = settings_of(&client, side).expect("account");
    assert_eq!(from, SettingsSource::Account(work));
    assert_eq!(settings.env, proxy);
    assert_eq!(
        settings.default_config_options.keys().collect::<Vec<_>>(),
        ["effort"]
    );
    assert!(sets_own(
        &client,
        Some(side),
        SharedAccountSection::Defaults
    ));
    assert_eq!(settings_file(side), settings_file(work));

    // Nothing leaves both to Shared, and keeps the file a new home starts with.
    client
        .ok(Request::CopyAccountSettings {
            agent_id: mock.clone(),
            account: side,
            from: SettingsSource::Nothing,
        })
        .await;
    client
        .wait_until(|client| {
            settings_of(client, side).is_some_and(|(from, _)| from == SettingsSource::Nothing)
        })
        .await;
    let (_, settings) = settings_of(&client, side).expect("account");
    assert!(settings.env.is_empty() && settings.default_config_options.is_empty());
    assert!(!sets_own(
        &client,
        Some(side),
        SharedAccountSection::Environment
    ));
    assert!(!sets_own(
        &client,
        Some(side),
        SharedAccountSection::Defaults
    ));
    assert_eq!(settings_file(side), json!({"sync": false}));
    for from in [
        SettingsSource::Account(side),
        SettingsSource::Account(AccountId(99)),
    ] {
        assert!(
            client
                .request(Request::CopyAccountSettings {
                    agent_id: mock.clone(),
                    account: side,
                    from,
                })
                .await
                .is_err()
        );
    }
}

/// Each agentZ account runs the agent in a home of its own and logs in there, without the
/// login in the server's environment unless its Environment sets one. Removing an account
/// stops its agents before its folder goes, and its threads can't start again.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_run_in_homes_of_their_own() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let external_login = data_dir.path().join("external-login");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        external_login.to_string_lossy().into_owned(),
    );
    // Stands for a key in the server's environment, which logs in the normal home.
    command
        .env
        .insert("MOCK_API_KEY".into(), "from-the-server".into());
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let add = async |client: &mut TestClient| match client
        .ok(Request::AddAccount(AgentId::new("mock")))
        .await
    {
        Response::AccountAdded(id) => id,
        response => panic!("unexpected response: {response:?}"),
    };
    let work = add(&mut client).await;
    let side = add(&mut client).await;
    let keyed = add(&mut client).await;
    let create = async |client: &mut TestClient, account| match client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: Default::default(),
            account,
        })
        .await
    {
        Response::ThreadCreated(thread_id) => ConnectionId::Thread(thread_id),
        response => panic!("unexpected response: {response:?}"),
    };
    let open = async |client: &mut TestClient, account| {
        let connection = create(client, account).await;
        client.subscribe_thread(connection).await;
        client
            .wait_until(|client| {
                let view = client.thread(connection);
                *view.status() == ConnectionStatus::AuthRequired
                    || !view.config_options().is_empty()
            })
            .await;
        connection
    };
    let logged_in = |client: &TestClient, connection| {
        *client.thread(connection).status() != ConnectionStatus::AuthRequired
    };
    let home = |account: AccountId| {
        server
            .data_dir
            .path()
            .join("accounts")
            .join("mock")
            .join(account.to_string())
    };

    let on_work = open(&mut client, AccountChoice::Account(work)).await;
    assert!(!logged_in(&client, on_work));
    client
        .wait_until(|client| client.account_logged_in(Some(work)) == Some(false))
        .await;
    client
        .ok(Request::Authenticate {
            connection: on_work,
            method_id: acp::AuthMethodId::new("mock-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| !client.thread(on_work).config_options().is_empty())
        .await;
    assert!(home(work).join("login").exists());
    assert!(!external_login.exists());
    // Each account's threads tell whether it's logged in.
    client
        .wait_until(|client| client.account_logged_in(Some(work)) == Some(true))
        .await;

    // The other account shares nothing. The agent's settings log it in, here with a terminal
    // login, which runs without the server's key too.
    let on_side = open(&mut client, AccountChoice::Account(side)).await;
    assert!(!logged_in(&client, on_side));
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: mock.clone(),
            account: Some(side),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(login).await;
    let method_id = acp::AuthMethodId::new("mock-terminal-login");
    client
        .wait_until(|client| {
            let thread = client.thread(login);
            thread.logged_in() == Some(false)
                && thread
                    .auth_methods()
                    .iter()
                    .any(|method| *method.id() == method_id)
        })
        .await;
    client
        .ok(Request::TerminalLogin {
            connection: login,
            method_id,
        })
        .await;
    let key = TerminalKey::Login(login);
    client.subscribe_terminal(key.clone()).await;
    client
        .wait_for_screen(&key, "Press Enter to log in to the mock agent.")
        .await;
    client.type_into(&key, "\r").await;
    client
        .wait_until(|client| {
            client.thread(login).logged_in() == Some(true)
                && client.account_logged_in(Some(side)) == Some(true)
        })
        .await;
    assert!(home(side).join("login").exists());

    // A key an account's own Environment sets on purpose stays.
    client
        .ok(Request::UseSharedAccountSettings {
            agent_id: mock.clone(),
            account: Some(keyed),
            section: SharedAccountSection::Environment,
            on: false,
        })
        .await;
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(keyed),
            change: AgentSettingsChange::SetEnv(BTreeMap::from([(
                "MOCK_API_KEY".to_string(),
                "on-purpose".to_string(),
            )])),
        })
        .await;
    let on_keyed = open(&mut client, AccountChoice::Account(keyed)).await;
    assert!(logged_in(&client, on_keyed));
    assert!(!home(keyed).join("login").exists());

    client
        .ok(Request::RemoveAccount {
            agent_id: mock.clone(),
            account: side,
        })
        .await;
    assert!(!home(side).exists());
    client
        .wait_until(|client| {
            matches!(
                client.thread(on_side).status(),
                ConnectionStatus::Failed(error) if error.contains("account was removed")
            ) && client
                .events
                .iter()
                .any(|event| matches!(event, Event::ConnectionClosed(closed) if *closed == login))
        })
        .await;
    assert!(home(work).join("login").exists());
    assert!(
        client
            .request(Request::OpenLoginSession {
                agent_id: mock.clone(),
                account: Some(side),
            })
            .await
            .is_err()
    );
}

/// An account can log in with a key its agent reads from its environment, as with Qoder's API
/// key: agentZ asks for the key, keeps it in the account's folder for the user only, and starts
/// the account's agents with it. A key its reader refuses isn't tried, as the agent might take
/// any key, and Log Out forgets it.
#[tokio::test(flavor = "multi_thread")]
async fn api_key_accounts_keep_their_key() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        data_dir
            .path()
            .join("external-login")
            .to_string_lossy()
            .into_owned(),
    );
    let description = crate::AgentDescription {
        key_login: Some(crate::KeyLogin {
            method: "mock-env-key".into(),
            variable: "MOCK_API_KEY".into(),
            reader: Some(mock_usage_reader(&command)),
        }),
        ..mock_accounts()
    };
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::AccountAdded(account) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let key_file = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(account.to_string())
        .join("agentz-api-key");
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: mock.clone(),
            account: Some(account),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(login).await;
    let key_method = acp::AuthMethodId::new("mock-env-key");
    client
        .wait_until(|client| {
            let thread = client.thread(login);
            thread.logged_in() == Some(false)
                && thread.auth_methods().iter().any(|method| {
                    *method.id() == key_method && login_input(method) == LoginInput::ApiKey
                })
        })
        .await;
    let log_in = |key: Option<&str>| Request::Authenticate {
        connection: login,
        method_id: key_method.clone(),
        meta: key.map(api_key_meta),
    };
    assert!(client.request(log_in(None)).await.is_err());

    let refused = client.request(log_in(Some("refused"))).await;
    assert!(
        refused
            .as_ref()
            .is_err_and(|error| error.message.contains("refused")),
        "{refused:?}"
    );
    assert!(!key_file.exists());

    client.ok(log_in(Some(" mk-good "))).await;
    client
        .wait_until(|client| {
            client.account_logged_in(Some(account)) == Some(true)
                && client.accounts("mock").logs_in_with_key(Some(account))
        })
        .await;
    assert_eq!(
        std::fs::read_to_string(&key_file).expect("the key"),
        "mk-good"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&key_file)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // The account's threads start with it.
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
            workspace: Default::default(),
            account: AccountChoice::Account(account),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let thread = ConnectionId::Thread(thread_id);
    client.subscribe_thread(thread).await;
    client
        .wait_until(|client| *client.thread(thread).status() == ConnectionStatus::Ready)
        .await;

    client.ok(Request::Logout(login)).await;
    client
        .wait_until(|client| {
            client.account_logged_in(Some(account)) == Some(false)
                && !client.accounts("mock").logs_in_with_key(Some(account))
        })
        .await;
    assert!(!key_file.exists());
}

/// agentZ's skills are linked into every account's skills folder, the External one's included,
/// except where the agent has a skill of its own by that name, and the links follow as skills
/// and accounts come and go.
/// agentZ's MCP servers go to every session that's opened, but those turned off, and remote
/// ones only to agents that take them. Each agent's settings keep what it takes.
#[tokio::test(flavor = "multi_thread")]
async fn mcp_servers_go_to_every_session() {
    use agentz_protocol::mcp_servers::{McpServer, McpTransport};

    for takes_http in [false, true] {
        let Some(mut command) = mock_agent() else {
            return;
        };
        if takes_http {
            command.env.insert("MOCK_MCP_HTTP".into(), "1".into());
        }
        let Some(server) = TestServer::start_with_agent(
            tempfile::tempdir().expect("temp dir"),
            tempfile::tempdir().expect("temp dir"),
            command,
        ) else {
            return;
        };
        let mut client = server.connect().await;
        client.ok(Request::SubscribeSession).await;
        let local = || McpTransport::Local {
            command: "true".into(),
            args: vec!["--stdio".into()],
            env: vec![("TOKEN".into(), "secret".into())],
        };
        for (name, transport) in [
            ("github", local()),
            (
                "linear",
                McpTransport::Remote {
                    url: "https://mcp.linear.app/mcp".into(),
                    headers: vec![("Authorization".into(), "Bearer key".into())],
                },
            ),
            ("postgres", local()),
        ] {
            client
                .ok(Request::SaveMcpServer {
                    replacing: None,
                    server: McpServer {
                        name: name.into(),
                        enabled: true,
                        transport,
                        kept_off: Vec::new(),
                    },
                })
                .await;
        }
        client
            .ok(Request::SetMcpServerEnabled {
                name: "postgres".into(),
                enabled: false,
            })
            .await;
        client
            .wait_until(|client| {
                client.events.iter().rev().find_map(|event| match event {
                    Event::McpServers(servers) => Some(
                        servers
                            .iter()
                            .map(|server| (server.name.as_str(), server.enabled))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                }) == Some(vec![
                    ("agentz", true),
                    ("github", true),
                    ("linear", true),
                    ("postgres", false),
                ])
            })
            .await;
        let error = client
            .request(Request::SaveMcpServer {
                replacing: None,
                server: McpServer {
                    name: "github".into(),
                    enabled: true,
                    transport: local(),
                    kept_off: Vec::new(),
                },
            })
            .await
            .expect_err("a second github");
        assert_eq!(error.message, "A server named \"github\" already exists.");

        let thread_id = client.create_thread(&server).await;
        let connection = ConnectionId::Thread(thread_id);
        client.subscribe_thread(connection).await;
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("mcp-servers"),
            })
            .await;
        let expected = if takes_http {
            "MCP servers: github, linear (http)"
        } else {
            "MCP servers: github"
        };
        client
            .wait_until(|client| {
                let thread = client.thread(connection);
                !thread.is_working() && agent_text(thread) == expected
            })
            .await;
        client
            .wait_until(|client| {
                client.events.iter().rev().find_map(|event| match event {
                    Event::AgentSettings(settings) => Some(
                        settings
                            .get(&AgentId::new("mock"))
                            .and_then(|settings| settings.mcp_capabilities.as_ref())
                            .is_some_and(|capabilities| capabilities.http == takes_http),
                    ),
                    _ => None,
                }) == Some(true)
            })
            .await;
        if takes_http {
            continue;
        }

        // Kept off the thread's account, a server doesn't reach its new sessions.
        client
            .ok(Request::SetMcpServerKeptOff {
                name: "github".into(),
                kept_off: vec![agentz_protocol::accounts::AgentAccount {
                    agent_id: AgentId::new("mock"),
                    account: Some(AccountId(1)),
                }],
            })
            .await;
        let thread_id = client.create_thread(&server).await;
        let connection = ConnectionId::Thread(thread_id);
        client.subscribe_thread(connection).await;
        client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("mcp-servers"),
            })
            .await;
        client
            .wait_until(|client| {
                let thread = client.thread(connection);
                !thread.is_working() && agent_text(thread) == "MCP servers: none"
            })
            .await;
    }
}

/// agentZ's own server is listed with the user's, on at first, and its switch keeps it out of
/// sessions started afterwards, though it can't be configured or removed.
#[tokio::test(flavor = "multi_thread")]
async fn agentz_server_is_switched_off_in_its_list() {
    use agentz_protocol::mcp_servers::{AGENTZ_SERVER_NAME, McpServer};

    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        executable: PathBuf::from("/bin/true"),
        socket: data_dir.path().join("server.sock"),
    };
    let Some(server) = TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    expect_mcp_servers(&mut client, &server, "MCP servers: agentz").await;

    let error = client
        .request(Request::DeleteMcpServer(AGENTZ_SERVER_NAME.into()))
        .await
        .expect_err("agentz can't be removed");
    assert_eq!(error.message, "agentZ's own server can't be removed.");
    client
        .ok(Request::SetMcpServerEnabled {
            name: AGENTZ_SERVER_NAME.into(),
            enabled: false,
        })
        .await;
    client
        .wait_until(|client| {
            client.events.iter().rev().find_map(|event| match event {
                Event::McpServers(servers) => Some(servers.clone()),
                _ => None,
            }) == Some(vec![McpServer {
                enabled: false,
                ..McpServer::agentz()
            }])
        })
        .await;
    expect_mcp_servers(&mut client, &server, "MCP servers: none").await;
    let saved = std::fs::read_to_string(server.data_dir.path().join("mcp-servers.json"))
        .expect("mcp-servers.json is written");
    assert!(saved.contains("\"enabled\": false") || saved.contains("\"enabled\":false"));
}

/// An agent that takes MCP servers on its ACP connection gets agentZ's tools there, in place of
/// the bridge: its calls are the thread's, failures come back as tool errors, and a call it
/// cancels is answered as cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn agents_call_tools_on_their_acp_connection() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_MCP_ACP".into(), "1".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        // Never run: the agent takes the tools on its ACP connection.
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    let Some(server) = TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;

    assert_eq!(
        prompt_for_answer(&mut client, connection, "mcp-servers").await,
        "MCP servers: agentz (acp)"
    );
    let capabilities = prompt_for_answer(&mut client, connection, "mcp").await;
    let capabilities: Value =
        serde_json::from_str(capabilities.strip_prefix("MCP: ").expect("a tool result"))
            .expect("JSON");
    assert_eq!(capabilities["currentThreadId"], json!(thread_id.0));
    let failure = prompt_for_answer(
        &mut client,
        connection,
        r#"mcp agentz_thread_read {"threadId": 999}"#,
    )
    .await;
    let failure: Value =
        serde_json::from_str(failure.strip_prefix("MCP: ").expect("a tool result")).expect("JSON");
    assert_eq!(failure["code"], json!("thread_not_found"));
    assert_eq!(
        prompt_for_answer(
            &mut client,
            connection,
            r#"mcp-cancel agentz_command_run {"command": "sleep 5"}"#,
        )
        .await,
        "MCP: error -32800"
    );
}

/// Sends the prompt and waits for the agent's answer to it.
async fn prompt_for_answer(
    client: &mut TestClient,
    connection: ConnectionId,
    prompt: &str,
) -> String {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(prompt),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && matches!(
                    thread.entries(),
                    [.., Entry::UserMessage(sent), Entry::AgentMessage(_)] if sent == prompt
                )
        })
        .await;
    match client.thread(connection).entries() {
        [.., Entry::AgentMessage(answer)] => answer.to_string(),
        entries => panic!("no answer: {entries:?}"),
    }
}

/// Starts a thread and has the mock agent name the MCP servers its session got.
async fn expect_mcp_servers(client: &mut TestClient, server: &TestServer, expected: &str) {
    let thread_id = client.create_thread(server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("mcp-servers"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == expected
        })
        .await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn skills_are_linked_into_every_account() {
    use agentz_protocol::skills::{Skill, SkillFile};
    use base64::Engine as _;

    let Some(command) = mock_agent() else {
        return;
    };
    // The agent's own home, which agentZ no longer runs it in, gets none of agentZ's.
    let normal_home = tempfile::tempdir().expect("temp dir");
    let normal_skills = normal_home.path().join(".mock/skills");
    std::fs::create_dir_all(&normal_skills).expect("create");
    let data_dir = tempfile::tempdir().expect("temp dir");
    let first_skills = data_dir.path().join("accounts/mock/1/.mock/skills");
    std::fs::create_dir_all(first_skills.join("review")).expect("create");
    let description = crate::AgentDescription {
        normal_home: normal_home.path().to_string_lossy().into_owned(),
        skills_folders: vec![".mock/skills".into()],
        ..mock_accounts()
    };
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(session.skills.is_empty());
    let skills_folder = server.data_dir.path().join("skills");
    let linked = |folder: &Path, name: &str| {
        std::fs::read_link(folder.join(name)).ok() == Some(skills_folder.join(name))
    };
    let skills = |client: &TestClient| -> Vec<Skill> {
        client
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::Skills(skills) => Some(skills.clone()),
                _ => None,
            })
            .unwrap_or_default()
    };

    client
        .ok(Request::CreateSkill {
            name: "review".into(),
            description: "Review a diff.".into(),
            body: "Read it.".into(),
        })
        .await;
    let encode = |text: &str| base64::engine::general_purpose::STANDARD.encode(text);
    client
        .ok(Request::AddSkill(vec![
            SkillFile {
                path: "SKILL.md".into(),
                data: encode("---\nname: release-notes\ndescription: Write them.\n---\nSteps.\n"),
                executable: false,
            },
            SkillFile {
                path: "template.md".into(),
                data: encode("# Notes\n"),
                executable: false,
            },
        ]))
        .await;
    client.wait_until(|client| skills(client).len() == 2).await;
    let listed = skills(&client);
    assert_eq!(listed[0].name, "release-notes");
    assert!(listed[0].skipped.is_empty());
    // The first account has its own review.
    assert_eq!(listed[1].name, "review");
    assert_eq!(listed[1].description, "Review a diff.");
    assert_eq!(
        listed[1].skipped,
        [agentz_protocol::skills::SkippedSkill {
            agent_id: mock.clone(),
            account: Some(AccountId(1)),
            own: first_skills.join("review"),
        }]
    );
    assert!(linked(&first_skills, "release-notes"));
    assert!(first_skills.join("review").is_dir());
    assert!(
        std::fs::read_dir(&normal_skills)
            .expect("read")
            .next()
            .is_none()
    );
    let error = client
        .request(Request::CreateSkill {
            name: "review".into(),
            description: "Again.".into(),
            body: "Read it.".into(),
        })
        .await
        .expect_err("a second review");
    assert!(
        error.message.contains("already exists"),
        "{}",
        error.message
    );

    // A new account gets them all.
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let work_skills = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(work.to_string())
        .join(".mock/skills");
    assert!(linked(&work_skills, "review") && linked(&work_skills, "release-notes"));

    // Kept off the work account, review leaves it, and an account added later still loads it.
    let kept_off = vec![agentz_protocol::accounts::AgentAccount {
        agent_id: mock.clone(),
        account: Some(work),
    }];
    client
        .ok(Request::SetSkillKeptOff {
            name: "review".into(),
            kept_off: kept_off.clone(),
        })
        .await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "review" && skill.kept_off == kept_off)
        })
        .await;
    assert!(std::fs::symlink_metadata(work_skills.join("review")).is_err());
    assert!(linked(&work_skills, "release-notes"));
    let Response::AccountAdded(side) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let side_skills = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(side.to_string())
        .join(".mock/skills");
    assert!(linked(&side_skills, "review"));

    client
        .ok(Request::DeleteSkill("release-notes".into()))
        .await;
    client.wait_until(|client| skills(client).len() == 1).await;
    assert!(!skills_folder.join("release-notes").exists());
    assert!(std::fs::symlink_metadata(first_skills.join("release-notes")).is_err());
    assert!(std::fs::symlink_metadata(work_skills.join("release-notes")).is_err());
    assert!(linked(&side_skills, "review"));
}

/// Gives the mock agent an agentZ account before the server starts.
fn add_an_account_before_start(data_dir: &Path) -> AccountId {
    let agents = data_dir.join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}], "last_id": 1}}).to_string(),
    )
    .expect("write accounts.json");
    AccountId(1)
}

/// The mock agent's home for an agentZ account, with a login of its own.
fn account_home(data_dir: &Path, account: AccountId) -> PathBuf {
    let home = data_dir.join("accounts/mock").join(account.to_string());
    std::fs::create_dir_all(&home).expect("create the account's home");
    std::fs::write(home.join("email"), "work@example.com").expect("give it its own login");
    home
}

/// Where the agent's sessions open while it's logged out, as Claude's do, its status command
/// checks the login instead: as the agent's settings open, and after a login or logout.
#[tokio::test(flavor = "multi_thread")]
async fn status_commands_check_logins_where_sessions_open_logged_out() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let external_login = data_dir.path().join("external-login");
    std::fs::write(&external_login, "").expect("log in the normal home");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        external_login.to_string_lossy().into_owned(),
    );
    command
        .env
        .insert("MOCK_OPENS_LOGGED_OUT".into(), "1".into());
    // As Claude's adapter takes `--cli auth status --json` after its script.
    let description = crate::AgentDescription {
        login_check: crate::LoginCheck::Command(crate::StatusCommand {
            program: None,
            args: vec!["--status".into()],
            after_agent_args: true,
            logged_in: crate::LoggedIn::Pointer("/logged_in".into()),
        }),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(work),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(login).await;
    // Its session opened, but neither the account nor its login session claims to be logged in.
    client
        .wait_until(|client| {
            client.thread(login).status() == &ConnectionStatus::Ready
                && client.thread(login).logged_in() == Some(false)
                && client.account_logged_in(Some(work)) == Some(false)
        })
        .await;

    client
        .ok(Request::Authenticate {
            connection: login,
            method_id: acp::AuthMethodId::new("mock-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(login).logged_in() == Some(true)
                && client.account_logged_in(Some(work)) == Some(true)
        })
        .await;
    client.ok(Request::Logout(login)).await;
    client
        .wait_until(|client| {
            client.thread(login).logged_in() == Some(false)
                && client.account_logged_in(Some(work)) == Some(false)
        })
        .await;
}

/// Each account's identity and limits are read with its agent's reader: as an app opens, after
/// each turn on the account, and on demand. A logged-out account keeps what was read before.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_read_their_identity_and_limits() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let external_login = data_dir.path().join("external-login");
    std::fs::write(&external_login, "").expect("log in the normal home");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        external_login.to_string_lossy().into_owned(),
    );
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let used = |client: &TestClient, account| {
        client.accounts("mock").status(account).and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
    };

    // An app opened, so every account is read.
    client.ok(Request::SubscribeSession).await;
    client
        .wait_until(|client| used(client, Some(work)) == Some(0.0))
        .await;
    let read = client
        .accounts("mock")
        .status(Some(work))
        .cloned()
        .expect("a read");
    assert_eq!(read.status.email.as_deref(), Some("work@example.com"));
    assert_eq!(read.status.plan.as_deref(), Some("Pro"));
    assert!(read.status.windows[0].resets_at.is_some());
    assert_eq!(client.account_logged_in(Some(work)), Some(true));

    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
            workspace: Default::default(),
            account: AccountChoice::Account(work),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
    client
        .wait_until(|client| used(client, Some(work)) == Some(10.0))
        .await;

    std::fs::write(home.join("usage"), "55").expect("use more elsewhere");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await;
    client
        .wait_until(|client| used(client, Some(work)) == Some(55.0))
        .await;

    std::fs::remove_file(home.join("login")).expect("log out elsewhere");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await;
    client
        .wait_until(|client| client.account_logged_in(Some(work)) == Some(false))
        .await;
    assert_eq!(used(&client, Some(work)), Some(55.0));
    assert!(
        client
            .request(Request::RefreshUsage {
                agent_id: mock,
                account: Some(AccountId(9)),
            })
            .await
            .is_err()
    );
}

/// An added account whose first read finds the email of one already listed is that account
/// again: it's removed with its folder, and named as the duplicate. Another login stays.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_logged_in_twice_is_not_added() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let external_login = data_dir.path().join("external-login");
    std::fs::write(&external_login, "").expect("log in the normal home");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        external_login.to_string_lossy().into_owned(),
    );
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let first = add_an_account_before_start(data_dir.path());
    let first_home = data_dir
        .path()
        .join("accounts/mock")
        .join(first.to_string());
    std::fs::create_dir_all(&first_home).expect("create the account's home");
    std::fs::write(first_home.join("login"), "").expect("log in the account");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let email = |client: &TestClient, account| {
        client
            .accounts("mock")
            .status(account)
            .and_then(|read| read.status.email.clone())
    };
    client
        .wait_until(|client| email(client, Some(first)).is_some())
        .await;

    let log_in = async |client: &mut TestClient, account: AccountId| {
        let Response::LoginSessionOpened(login_session_id) = client
            .ok(Request::OpenLoginSession {
                agent_id: mock.clone(),
                account: Some(account),
            })
            .await
        else {
            panic!("expected a login session");
        };
        let login = ConnectionId::LoginSession(login_session_id);
        client.subscribe_thread(login).await;
        client
            .wait_until(|client| client.thread(login).status() == &ConnectionStatus::AuthRequired)
            .await;
        client
            .ok(Request::Authenticate {
                connection: login,
                method_id: acp::AuthMethodId::new("mock-login"),
                meta: None,
            })
            .await;
    };

    // The same login as the first account's.
    let Response::AccountAdded(again) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(again.to_string());
    assert!(home.exists());
    log_in(&mut client, again).await;
    client
        .wait_until(|client| client.accounts("mock").account(again).is_none())
        .await;
    assert_eq!(
        client.accounts("mock").duplicate,
        Some(DuplicateLogin {
            account: again,
            email: "mock@example.com".into(),
        })
    );
    assert!(!home.exists());

    // Another login.
    let Response::AccountAdded(work) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(work.to_string());
    std::fs::write(home.join("email"), "work@example.com").expect("give it its own login");
    log_in(&mut client, work).await;
    client
        .wait_until(|client| email(client, Some(work)).as_deref() == Some("work@example.com"))
        .await;
    assert_eq!(
        client
            .accounts("mock")
            .duplicate
            .map(|duplicate| duplicate.account),
        Some(again)
    );
}

/// A read that fails says why on the account until one works, which Refresh Usage starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_says_why_until_one_works() {
    let Some(command) = mock_agent() else {
        return;
    };
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let Some(server) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::AccountAdded(account) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(account.to_string());
    std::fs::write(home.join("email"), "work@example.com").expect("give it its own login");
    std::fs::write(home.join("usage_fails"), "").expect("make its reads fail");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock.clone(),
            account: Some(account),
        })
        .await;
    let read_error = |client: &TestClient| {
        client
            .accounts("mock")
            .account(account)
            .and_then(|account| account.read_error.clone())
    };
    client
        .wait_until(|client| read_error(client).is_some())
        .await;
    assert!(
        read_error(&client).is_some_and(|error| error.contains("exited")),
        "{:?}",
        read_error(&client)
    );
    assert_eq!(client.accounts("mock").status(Some(account)), None);

    std::fs::remove_file(home.join("usage_fails")).expect("let its reads work");
    client
        .ok(Request::RefreshUsage {
            agent_id: mock,
            account: Some(account),
        })
        .await;
    client
        .wait_until(|client| client.accounts("mock").status(Some(account)).is_some())
        .await;
    assert_eq!(read_error(&client), None);
}

/// Only an account Add Account made is taken for a duplicate: one listed before, whose read
/// finds another listed account's login, stays with its folder.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_listed_before_is_never_removed_as_a_duplicate() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let external_login = data_dir.path().join("external-login");
    std::fs::write(&external_login, "").expect("log in the normal home");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        external_login.to_string_lossy().into_owned(),
    );
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("create agents");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        json!({"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}).to_string(),
    )
    .expect("write accounts.json");
    let (first, work) = (AccountId(1), AccountId(2));
    // Without an `email` file, each is mock@example.com.
    let home = data_dir.path().join("accounts/mock").join(work.to_string());
    for account in [first, work] {
        let home = data_dir
            .path()
            .join("accounts/mock")
            .join(account.to_string());
        std::fs::create_dir_all(&home).expect("create the account's home");
        std::fs::write(home.join("login"), "").expect("log in the account");
    }
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let email = |client: &TestClient, account| {
        client
            .accounts("mock")
            .status(account)
            .and_then(|read| read.status.email.clone())
    };
    client
        .wait_until(|client| {
            email(client, Some(first)).is_some() && email(client, Some(work)).is_some()
        })
        .await;
    assert_eq!(email(&client, Some(work)), email(&client, Some(first)));
    assert!(client.accounts("mock").account(work).is_some());
    assert_eq!(client.accounts("mock").duplicate, None);
    assert!(home.exists());
}

/// An account is read again soon after the earliest reset its read names, so the app doesn't
/// show what was used before the reset until the next 5-minute refresh.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_are_read_again_at_their_reset() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    std::fs::write(home.join("usage"), "40").expect("use some of the window");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let used = |client: &TestClient| {
        client.accounts("mock").status(Some(work)).and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
    };
    // After the first read, which comes as the app opens. It's read again 5 seconds after.
    let resets_at = SystemTime::now() + Duration::from_secs(3);
    let seconds = resets_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    std::fs::write(home.join("resets_at"), seconds.to_string()).expect("set the reset");

    client.ok(Request::SubscribeSession).await;
    client.wait_until(|client| used(client) == Some(40.0)).await;
    // Without another read, it would say 40% until the refresh 5 minutes on.
    client.wait_until(|client| used(client) == Some(0.0)).await;
    let read_at = client
        .accounts("mock")
        .status(Some(work))
        .map(|read| read.read_at)
        .expect("a read");
    assert!(read_at >= resets_at);
}

/// An agent whose vendor asks not to be polled (Antigravity's) isn't read as an app opens nor
/// at a reset: only when asked, and after logins and turns.
#[tokio::test(flavor = "multi_thread")]
async fn agents_that_arent_polled_are_read_only_when_asked() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        no_usage_polling: true,
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("login"), "").expect("log in the account");
    std::fs::write(home.join("usage"), "40").expect("use some of the window");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let read = |client: &TestClient| {
        client.accounts("mock").status(Some(work)).and_then(|read| {
            let used = read.status.windows.first()?.used_percent;
            Some((used, read.read_at))
        })
    };

    client.ok(Request::SubscribeSession).await;
    // A polled agent's accounts would be read by now, a few seconds apart.
    tokio::time::sleep(Duration::from_secs(5)).await;
    // Takes in what the server sent meanwhile.
    client.ok(Request::SubscribeSession).await;
    assert_eq!(read(&client), None);

    let resets_at = SystemTime::now() + Duration::from_secs(3);
    let seconds = resets_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    std::fs::write(home.join("resets_at"), seconds.to_string()).expect("set the reset");
    client
        .ok(Request::RefreshUsage {
            agent_id: AgentId::new("mock"),
            account: Some(work),
        })
        .await;
    client
        .wait_until(|client| read(client).is_some_and(|(used, _)| used == 40.0))
        .await;
    let first = read(&client);
    // A polled agent's account would be read again 5 seconds past its reset.
    tokio::time::sleep(Duration::from_secs(10)).await;
    client.ok(Request::SubscribeSession).await;
    assert_eq!(read(&client), first);
}

/// Use Reset spends one of the account's limit resets through its reader, as Codex's does,
/// and is answered with the account read again. Without any left, or with nothing used, it
/// fails and spends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn limit_resets_are_used_through_the_reader() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("usage"), "100").expect("use the account up");
    std::fs::write(home.join("limit_resets"), "2").expect("grant resets");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let resets = |client: &TestClient| {
        client
            .accounts("mock")
            .status(Some(work))
            .and_then(|read| read.status.limit_resets)
    };
    let used = |client: &TestClient, account| {
        client.accounts("mock").status(account).and_then(|read| {
            read.status
                .windows
                .first()
                .map(|window| window.used_percent)
        })
    };
    client.ok(Request::SubscribeSession).await;
    client.wait_until(|client| resets(client).is_some()).await;
    let granted = resets(&client).expect("resets");
    assert_eq!(granted.available, 2);
    assert!(granted.next_expires_at.is_some());
    assert_eq!(used(&client, Some(work)), Some(100.0));

    client
        .ok(Request::UseLimitReset {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await;
    assert_eq!(used(&client, Some(work)), Some(0.0));
    assert_eq!(resets(&client).map(|resets| resets.available), Some(1));

    // Short of a limit, Codex has nothing to reset, and the reset stays.
    std::fs::write(home.join("usage"), "30").expect("use some of the account");
    let error = client
        .request(Request::UseLimitReset {
            agent_id: mock.clone(),
            account: Some(work),
        })
        .await
        .expect_err("nothing to reset");
    assert!(
        error.message.contains("nothing to reset right now"),
        "{}",
        error.message
    );
    assert_eq!(
        std::fs::read_to_string(home.join("limit_resets")).expect("resets"),
        "1"
    );

    // The External account has none, and an account that isn't there can't have any.
    for account in [None, Some(AccountId(9))] {
        assert!(
            client
                .request(Request::UseLimitReset {
                    agent_id: mock.clone(),
                    account,
                })
                .await
                .is_err()
        );
    }
}

/// A thread stopped by its account's limit gets "Continue." from the server when the limit
/// resets: every thread on an account set to Continue at reset, or one the limit notice asked
/// for. On an account set to Stop, it waits for the user.
#[tokio::test(flavor = "multi_thread")]
async fn threads_stopped_by_a_limit_continue_at_the_reset() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    std::fs::write(home.join("usage"), "100").expect("use the account up");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
            workspace: Default::default(),
            account: AccountChoice::Account(work),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    let continues_at = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.continues_at)
    };
    let used_up = |client: &TestClient| {
        client
            .accounts("mock")
            .status(Some(work))
            .is_some_and(|read| read.status.windows[0].used_percent == 100.)
    };

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.turn_error().is_some() && !thread.is_working() && used_up(client)
        })
        .await;
    assert_eq!(continues_at(&client), None);

    // The notice's button, then its cancel.
    client
        .ok(Request::ContinueAtReset {
            thread_id,
            on: true,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_some())
        .await;
    client
        .ok(Request::ContinueAtReset {
            thread_id,
            on: false,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_none())
        .await;

    client
        .ok(Request::UpdateAccount {
            agent_id: mock,
            account: Some(work),
            change: AccountChange::SetAtLimit(AtLimit::ContinueAtReset),
        })
        .await;
    let resets_at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("time")
        .as_secs()
        + 3;
    std::fs::write(home.join("resets_at"), resets_at.to_string()).expect("set the reset");
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_some())
        .await;
    assert_eq!(
        continues_at(&client),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(resets_at))
    );
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("Echo: Continue.") && !thread.is_working()
        })
        .await;
    assert_eq!(
        client.user_messages(thread_id),
        ["hello", "again", "Continue."]
    );
    assert_eq!(continues_at(&client), None);
}

/// The agent going on by itself while the thread waits for the reset, as Claude Agent does
/// once a background task ends, doesn't call the wait off.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_waiting_for_the_reset_still_continues_after_the_agent_goes_on_by_itself() {
    let Some(command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    let description = crate::AgentDescription {
        reader: Some(mock_usage_reader(&command)),
        ..mock_accounts()
    };
    let work = add_an_account_before_start(data_dir.path());
    let home = account_home(data_dir.path(), work);
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let Response::ThreadCreated(thread_id) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: Default::default(),
            account: AccountChoice::Account(work),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    let continues_at = |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|thread| thread.continues_at)
    };

    // The account runs out as the turn that starts the command ends, with the command running.
    let resets_at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("time")
        .as_secs()
        + 8;
    std::fs::write(home.join("resets_at"), resets_at.to_string()).expect("set the reset");
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background-task 4 limit"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.turn_error().is_some()
                && !thread.is_working()
                && client
                    .accounts("mock")
                    .status(Some(work))
                    .is_some_and(|read| read.status.windows[0].used_percent == 100.)
        })
        .await;
    client
        .ok(Request::ContinueAtReset {
            thread_id,
            on: true,
        })
        .await;
    client
        .wait_until(|client| continues_at(client).is_some())
        .await;

    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("The command finished.") && !thread.is_working()
        })
        .await;
    assert_eq!(
        continues_at(&client),
        Some(SystemTime::UNIX_EPOCH + Duration::from_secs(resets_at))
    );
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            agent_text(thread).contains("Echo: Continue.") && !thread.is_working()
        })
        .await;
    assert_eq!(
        client.user_messages(thread_id),
        ["background-task 4 limit", "Continue."]
    );
}

/// Codex's device-code login asks the client to open a URL (an elicitation) while
/// `authenticate` waits. The request reaches the app through the server, and so does the
/// answer.
#[tokio::test(flavor = "multi_thread")]
async fn url_logins_relay_the_agents_elicitation() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    // In the account's home, it's `login` there.
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let login_file = data_dir.path().join("accounts/mock/1/login");
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let connection = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(connection).await;
    // The agent's words when its session asked for a login.
    client
        .wait_until(|client| client.thread(connection).auth_description().is_some())
        .await;
    assert_eq!(
        client
            .thread(connection)
            .auth_description()
            .map(|description| description.as_ref()),
        Some("Your code: MOCK-1234\n\nClick Log In.")
    );
    assert_eq!(client.thread(connection).logged_in(), Some(false));

    client
        .ok(Request::Authenticate {
            connection,
            method_id: acp::AuthMethodId::new("mock-browser-login"),
            meta: None,
        })
        .await;
    client
        .wait_until(|client| !client.thread(connection).elicitations().is_empty())
        .await;
    let thread = client.thread(connection);
    assert!(thread.is_authenticating());
    let elicitation = thread.elicitations()[0].clone();
    assert_eq!(
        elicitation.url(),
        Some("https://example.com/device?code=MOCK-1234")
    );

    client
        .ok(Request::RespondToElicitation {
            connection,
            elicitation: elicitation.id,
            action: acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new()),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.logged_in() == Some(true)
                && !thread.is_authenticating()
                && thread.elicitations().is_empty()
        })
        .await;
    assert!(login_file.exists());
    let status = client.thread(connection).auth_status().cloned();
    assert_eq!(
        status
            .and_then(|status| status.account)
            .and_then(|account| account.email),
        Some("mock@example.com".to_string())
    );
}

/// Claude Agent and others log in by running a command in a terminal. It runs on the server's
/// machine, where the agent keeps its login, and the agent restarts logged in once it exits.
#[tokio::test(flavor = "multi_thread")]
async fn terminal_logins_run_on_the_server_and_restart_the_agent() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let data_dir = tempfile::tempdir().expect("temp dir");
    // In the account's home, it's `login` there.
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let login_file = data_dir.path().join("accounts/mock/1/login");
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::LoginSessionOpened(login_session_id) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let connection = ConnectionId::LoginSession(login_session_id);
    client.subscribe_thread(connection).await;
    let method_id = acp::AuthMethodId::new("mock-terminal-login");
    // The agent reports its account apart from answering `initialize`, so it can say it's
    // logged out before its login methods are known.
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.logged_in() == Some(false)
                && thread
                    .auth_methods()
                    .iter()
                    .any(|method| *method.id() == method_id)
        })
        .await;

    client
        .ok(Request::TerminalLogin {
            connection,
            method_id,
        })
        .await;
    let key = TerminalKey::Login(connection);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "Press Enter to log in").await;
    client.type_into(&key, "\r").await;

    client
        .wait_until(|client| {
            !client.terminals.contains_key(&key)
                && client.thread(connection).logged_in() == Some(true)
        })
        .await;
    assert!(login_file.exists());
    assert_eq!(
        client
            .thread(connection)
            .login_notice()
            .map(|notice| notice.as_ref()),
        Some("Logged in.")
    );
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| {
                    account.settings.login_method.as_deref() == Some("Log in in a terminal")
                })
        })
        .await;

    // A method that doesn't run in a terminal is refused.
    assert!(
        client
            .request(Request::TerminalLogin {
                connection,
                method_id: acp::AuthMethodId::new("mock-login"),
            })
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn shuts_down_on_request() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let unknown = client
        .request(Request::Unknown(serde_json::json!({"FromTheFuture": 1})))
        .await;
    assert!(unknown.is_err());
    client.ok(Request::Ping).await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn projects_learn_their_repository() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    for args in [
        &["init", "--quiet"][..],
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/Owner/Repo.git",
        ],
    ] {
        crate::git::git(folder, args, &[]).await.expect("git");
    }
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects.projects.iter().any(|project| {
                    project.id == project_id
                        && project
                            .repository
                            .as_ref()
                            .map(|r| r.canonical_key.as_str())
                            == Some("github.com/owner/repo")
                })
            })
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn projects_show_their_branch() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    crate::git::git(
        folder,
        &["init", "--quiet", "--initial-branch", "first"],
        &[],
    )
    .await
    .expect("git");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let branch = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        let project = projects
            .projects
            .iter()
            .find(|project| project.id == project_id)?;
        projects
            .git_heads
            .iter()
            .find(|(folder, _)| *folder == project.path)
            .map(|(_, head)| head.branch.clone())
    };
    client
        .wait_until(|client| branch(client).as_deref() == Some("first"))
        .await;
    // A switch made outside agentZ shows at the next refresh.
    crate::git::git(folder, &["checkout", "--quiet", "-b", "second"], &[])
        .await
        .expect("git");
    client
        .wait_until(|client| branch(client).as_deref() == Some("second"))
        .await;
}

/// A project the app combines with copies on other machines is sent with how it stands in
/// git, read again with the branches.
#[tokio::test(flavor = "multi_thread")]
async fn combined_projects_show_how_their_copy_stands() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    for args in [
        &["init", "--quiet", "--initial-branch", "main"][..],
        &["add", "-A"],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "Start",
        ],
    ] {
        crate::git::git(folder, args, &[]).await.expect("git");
    }
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let status = move |client: &TestClient| {
        client
            .projects
            .as_ref()?
            .copy_statuses
            .iter()
            .find(|(project, _)| *project == project_id)
            .map(|(_, status)| status.clone())
    };
    assert_eq!(status(&client), None);
    client
        .ok(Request::SetPeers(Peers {
            this_machine: "mac".into(),
            machines: vec![PeerMachine {
                name: "devbox".into(),
                online: true,
            }],
            checkouts: vec![PeerCheckouts {
                project_id,
                checkouts: vec![PeerCheckout {
                    machine: "devbox".into(),
                    path: "/root/project".into(),
                }],
            }],
        }))
        .await;
    client
        .wait_until(|client| {
            status(client).is_some_and(|status| {
                status.branch.as_deref() == Some("main") && status.commit.is_some()
            })
        })
        .await;
    std::fs::write(folder.join("notes.md"), "one\n").expect("write");
    client
        .wait_until(|client| status(client).is_some_and(|status| status.changed_files == 1))
        .await;
}

/// Each machine's server finds its projects' favicons, and sends one to a client that can't
/// read it from its own disk.
#[tokio::test(flavor = "multi_thread")]
async fn projects_show_their_favicon() {
    use base64::Engine as _;
    let Some(server) = TestServer::start() else {
        return;
    };
    // As the server keeps it: macOS's temporary folders are under a link, `/var`.
    let folder = &std::fs::canonicalize(server.project_dir.path()).expect("canonical path");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let favicon = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        projects
            .favicons
            .iter()
            .find(|(id, _)| *id == project_id)
            .map(|(_, path)| path.clone())
    };
    // An icon added later shows at the next refresh.
    std::fs::create_dir_all(folder.join("public")).expect("a folder");
    std::fs::write(folder.join("public/favicon.svg"), "<svg/>").expect("written");
    let expected = folder.join("public/favicon.svg");
    client
        .wait_until(|client| favicon(client).as_ref() == Some(&expected))
        .await;
    let Response::ProjectFavicon(data) = client.ok(Request::ProjectFavicon(project_id)).await
    else {
        panic!("not a favicon");
    };
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .expect("base64"),
        b"<svg/>"
    );
}

/// An image file in the project, chosen for its icon, comes before the favicon found, as
/// long as it's there.
#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_icon_file_comes_before_the_favicon() {
    let Some(server) = TestServer::start() else {
        return;
    };
    // As the server keeps it: macOS's temporary folders are under a link, `/var`.
    let folder = &std::fs::canonicalize(server.project_dir.path()).expect("canonical path");
    std::fs::create_dir_all(folder.join("public")).expect("a folder");
    std::fs::write(folder.join("public/favicon.svg"), "<svg/>").expect("written");
    std::fs::create_dir_all(folder.join("assets")).expect("a folder");
    std::fs::write(folder.join("assets/Logo.PNG"), "png").expect("written");
    std::fs::write(folder.join("assets/notes.txt"), "text").expect("written");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let favicon = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        projects
            .favicons
            .iter()
            .find(|(id, _)| *id == project_id)
            .map(|(_, path)| path.clone())
    };
    client
        .wait_until(|client| favicon(client) == Some(folder.join("public/favicon.svg")))
        .await;

    let Response::Files(listing) = client.ok(Request::ProjectImageFiles(project_id)).await else {
        panic!("not a listing");
    };
    let mut images: Vec<&str> = listing
        .entries
        .iter()
        .map(|entry| entry.path.as_str())
        .collect();
    images.sort();
    assert_eq!(images, ["assets/Logo.PNG", "public/favicon.svg"]);

    let choose = |path: &str| Request::SetProjectIcon {
        project_id,
        icon: Some(projects::ProjectIcon::Image { path: path.into() }),
    };
    client.ok(choose("assets/Logo.PNG")).await;
    client
        .wait_until(|client| favicon(client) == Some(folder.join("assets/Logo.PNG")))
        .await;
    // A chosen file that's gone gives the favicon back.
    client.ok(choose("assets/missing.png")).await;
    client
        .wait_until(|client| favicon(client) == Some(folder.join("public/favicon.svg")))
        .await;
}

impl TestClient {
    async fn add_project(&mut self, path: &std::path::Path) -> ProjectId {
        match self
            .ok(Request::AddProject {
                path: path.to_path_buf(),
            })
            .await
        {
            Response::ProjectAdded(project_id) => project_id,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    async fn create_thread_in(&mut self, project_id: ProjectId) -> ThreadId {
        match self
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),
            })
            .await
        {
            Response::ThreadCreated(thread_id) => thread_id,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    async fn call_tool(&mut self, caller: ToolCaller, name: &str, arguments: Value) -> ToolResult {
        match self
            .ok(Request::CallTool {
                caller,
                name: name.into(),
                arguments,
            })
            .await
        {
            Response::ToolResult(result) => result,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    /// Calls a tool as the thread, expecting it to succeed.
    async fn tool(&mut self, thread_id: ThreadId, name: &str, arguments: Value) -> Value {
        let result = self
            .call_tool(ToolCaller::Thread(thread_id), name, arguments)
            .await;
        assert!(!result.is_error, "{name} failed: {}", result.value);
        result.value
    }

    /// Calls a tool expecting it to fail, and returns the failure's code.
    async fn tool_failure(&mut self, caller: ToolCaller, name: &str, arguments: Value) -> String {
        let result = self.call_tool(caller, name, arguments).await;
        assert!(result.is_error, "{name} succeeded: {}", result.value);
        result.value["code"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    fn project_thread(&self, thread_id: ThreadId) -> Option<&projects::Thread> {
        self.projects
            .as_ref()?
            .threads
            .iter()
            .find(|thread| thread.id == thread_id)
    }
}

fn thread_ids(list: &Value) -> Vec<u64> {
    list["threads"]
        .as_array()
        .map(|threads| {
            threads
                .iter()
                .filter_map(|thread| thread["threadId"].as_u64())
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_manage_the_threads_of_their_project() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let other_project_dir = tempfile::tempdir().expect("temp dir");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let orchestrator = client.create_thread_in(project_id).await;
    let other_project = client.add_project(other_project_dir.path()).await;
    let elsewhere = client.create_thread_in(other_project).await;
    let connection = ConnectionId::Thread(orchestrator);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| !client.thread(connection).config_options().is_empty())
        .await;

    let capabilities = client
        .tool(orchestrator, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["currentThreadId"], json!(orchestrator.0));
    assert_eq!(capabilities["agentId"], json!("mock"));
    assert_eq!(capabilities["agents"][0]["agentId"], json!("mock"));

    // A launched thread runs its prompt with the chosen model, and is marked as the agent's.
    let launched = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"prompt": "hello", "title": "Worker", "model": "Haiku"}),
        )
        .await;
    let worker = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    assert_eq!(launched["createdBy"], json!("agent"));
    assert_eq!(launched["createdByThreadId"], json!(orchestrator.0));
    assert_eq!(launched["model"], json!("haiku"));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["timedOut"], json!(false));
    assert_eq!(waited["status"], json!("idle"));
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hello"));
    client
        .wait_until(|client| {
            client.project_thread(worker).is_some_and(|thread| {
                thread.created_by == Some(ThreadCreator::Thread(orchestrator))
                    && thread.title == "Worker"
                    && thread.has_custom_title
            })
        })
        .await;
    let worker_connection = ConnectionId::Thread(worker);
    client.subscribe_thread(worker_connection).await;
    let worker_view = client.thread(worker_connection);
    assert_eq!(
        worker_view.state.prompts_from_agents,
        vec![(0, ThreadCreator::Thread(orchestrator))]
    );
    assert_eq!(worker_view.model_name().as_deref(), Some("Haiku"));

    let read = client
        .tool(
            orchestrator,
            "agentz_thread_read",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(read["thread"]["title"], json!("Worker"));
    assert_eq!(read["items"][0]["type"], json!("user_message"));
    assert_eq!(read["items"][0]["createdBy"], json!("agent"));
    assert_eq!(read["items"][1]["text"], json!("Echo: hello"));
    assert_eq!(read["hasMore"], json!(false));
    let rest = client
        .tool(
            orchestrator,
            "agentz_thread_read",
            json!({"threadId": worker.0, "afterPosition": 0, "view": "activity"}),
        )
        .await;
    assert_eq!(rest["items"][0]["position"], json!(1));
    assert_eq!(rest["items"][1]["type"], json!("tool_call"));

    let list = client
        .tool(orchestrator, "agentz_thread_list", json!({}))
        .await;
    assert_eq!(thread_ids(&list), vec![worker.0, orchestrator.0]);
    assert_eq!(list["total"], json!(2));

    // Retrying with the same request id doesn't launch another thread.
    let first = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"clientRequestId": "retry-1"}),
        )
        .await;
    let retried = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"clientRequestId": "retry-1"}),
        )
        .await;
    assert_eq!(first["threadId"], retried["threadId"]);
    let list = client
        .tool(orchestrator, "agentz_thread_list", json!({"limit": 2}))
        .await;
    assert_eq!(list["total"], json!(3));
    assert_eq!(list["nextCursor"], json!(2));

    client
        .tool(
            orchestrator,
            "agentz_thread_update",
            json!({"threadId": worker.0, "title": "Renamed"}),
        )
        .await;
    let pinned = client
        .tool(
            orchestrator,
            "agentz_thread_organize",
            json!({"threadId": worker.0, "action": "pin"}),
        )
        .await;
    assert_eq!(pinned["pinned"], json!(true));
    let organized = client
        .tool(
            orchestrator,
            "agentz_thread_organize",
            json!({"threadId": worker.0, "action": "archive"}),
        )
        .await;
    assert_eq!(
        (&organized["pinned"], &organized["archived"]),
        (&json!(false), &json!(true)),
        "archiving unpins"
    );
    let archived = client
        .tool(
            orchestrator,
            "agentz_thread_list",
            json!({"archived": true}),
        )
        .await;
    assert_eq!(thread_ids(&archived), vec![worker.0]);
    assert_eq!(archived["threads"][0]["title"], json!("Renamed"));

    // The CLI run in a project's folder manages that project, as nobody's thread.
    let subdirectory = server.project_dir.path().join("src");
    std::fs::create_dir_all(&subdirectory).expect("create a folder");
    let result = client
        .call_tool(
            ToolCaller::Directory(subdirectory),
            "agentz_thread_list",
            json!({}),
        )
        .await;
    assert!(!result.is_error, "{}", result.value);
    assert_eq!(result.value["currentThreadId"], Value::Null);
    assert_eq!(result.value["total"], json!(2));

    // The policy.
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_read",
            json!({"threadId": elsewhere.0}),
        )
        .await;
    assert_eq!(code, "thread_not_found");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_send",
            json!({"threadId": orchestrator.0, "message": "hi me"}),
        )
        .await;
    assert_eq!(code, "thread_not_sendable");
    let code = client
        .tool_failure(
            ToolCaller::Session("forged".into()),
            "agentz_thread_list",
            json!({}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    let code = client
        .tool_failure(
            ToolCaller::Directory(other_project_dir.path().parent().expect("a parent").into()),
            "agentz_thread_list",
            json!({}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_launch",
            json!({"model": "gpt-9"}),
        )
        .await;
    assert_eq!(code, "model_unavailable");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_delete",
            json!({}),
        )
        .await;
    assert_eq!(code, "invalid_request");
}

/// An agent with several accounts is listed with each one's models, and a launched thread or
/// delegated task runs on the account asked for, its model checked against that account's.
#[tokio::test(flavor = "multi_thread")]
async fn agents_launch_threads_on_an_account() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let orchestrator = client.create_thread_in(project_id).await;
    client.wait_until_ready(orchestrator).await;
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .account(AccountId(1))
                .is_some_and(|account| !account.settings.known_config_options.is_empty())
        })
        .await;

    // With one account, there's none to choose.
    let capabilities = client
        .tool(orchestrator, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["agents"][0]["accounts"], Value::Null);

    // The mock offers fewer models in a home whose settings name them, as a plan can.
    let Response::AccountAdded(side) = client.ok(Request::AddAccount(mock.clone())).await else {
        panic!("expected an account");
    };
    client
        .ok(Request::UpdateAccount {
            agent_id: mock.clone(),
            account: Some(side),
            change: AccountChange::Rename(Some("Side".into())),
        })
        .await;
    let home = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(side.to_string());
    std::fs::write(home.join(".mock/settings.json"), r#"{"models": ["haiku"]}"#).expect("write");
    let Response::ThreadCreated(first) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: mock.clone(),
            workspace: Default::default(),
            account: AccountChoice::Account(side),
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.wait_until_ready(first).await;
    client
        .wait_until(|client| {
            client.events.iter().any(|event| match event {
                Event::Accounts(accounts) => accounts
                    .get(&mock)
                    .and_then(|accounts| accounts.account(side))
                    .is_some_and(|account| !account.settings.known_config_options.is_empty()),
                _ => false,
            })
        })
        .await;

    let capabilities = client
        .tool(orchestrator, "orchestrator_capabilities", json!({}))
        .await;
    let accounts = capabilities["agents"][0]["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let listed: Vec<(Value, Value, Value, Vec<Value>)> = accounts
        .iter()
        .map(|account| {
            let models = account["models"]
                .as_array()
                .map(|models| models.iter().map(|model| model["id"].clone()).collect())
                .unwrap_or_default();
            (
                account["account"].clone(),
                account["name"].clone(),
                account["isDefault"].clone(),
                models,
            )
        })
        .collect();
    assert_eq!(
        listed,
        vec![
            (
                json!("1"),
                Value::Null,
                json!(true),
                vec![json!("opus"), json!("sonnet"), json!("haiku")]
            ),
            (
                json!(side.to_string()),
                json!("Side"),
                json!(false),
                vec![json!("haiku")]
            ),
        ]
    );

    // Shared's model choices, the app's, leave its hidden models out for each account that
    // follows them, and an account that keeps its own follows those
    // (`design/model-visibility`, topic 15 C).
    let hiding = |model: &str| ModelPreferences {
        hidden: [model.to_string()].into(),
        ..ModelPreferences::default()
    };
    client
        .ok(Request::SetModelPreferences(BTreeMap::from([(
            mock.clone(),
            hiding("opus"),
        )])))
        .await;
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(side),
            change: AgentSettingsChange::SetModels(Some(hiding("haiku"))),
        })
        .await;
    let capabilities = client
        .tool(orchestrator, "orchestrator_capabilities", json!({}))
        .await;
    let shown: Vec<Vec<Value>> = capabilities["agents"][0]["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|account| {
            account["models"]
                .as_array()
                .map(|models| models.iter().map(|model| model["id"].clone()).collect())
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(shown, vec![vec![json!("sonnet"), json!("haiku")], vec![]]);
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: mock.clone(),
            account: Some(side),
            change: AgentSettingsChange::SetModels(None),
        })
        .await;
    client
        .ok(Request::SetModelPreferences(BTreeMap::new()))
        .await;
    // The model is checked against the account's own.
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_launch",
            json!({"account": "side", "model": "opus"}),
        )
        .await;
    assert_eq!(code, "model_unavailable");
    let code = client
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_launch",
            json!({"account": "nobody"}),
        )
        .await;
    assert_eq!(code, "account_unavailable");

    let launched = client
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"account": side.to_string(), "model": "Haiku"}),
        )
        .await;
    let on_side = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    assert_eq!(launched["model"], json!("haiku"));
    let launched = client
        .tool(orchestrator, "agentz_thread_launch", json!({}))
        .await;
    let on_default = ThreadId(launched["threadId"].as_u64().expect("a thread id"));

    // A task on another account doesn't take its parent's model when the account lacks it.
    let delegated = client
        .tool(
            orchestrator,
            "delegate_task",
            json!({"task": "hello", "account": side.0}),
        )
        .await;
    let task = task_id(&delegated);
    client.wait_until_ready(task).await;
    assert_eq!(
        config_value(client.thread(ConnectionId::Thread(task)), "model").as_deref(),
        Some("haiku")
    );
    client
        .wait_until(|client| {
            [on_side, on_default, task].map(|thread_id| {
                client
                    .project_thread(thread_id)
                    .map(|thread| thread.account)
            }) == [Some(Some(side)), Some(Some(AccountId(1))), Some(Some(side))]
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_queue_restart_and_interrupt_turns() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let orchestrator = client.create_thread_in(project_id).await;
    let worker = client.create_thread_in(project_id).await;

    let sent = client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "slow"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("started"));
    let sent = client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "second"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("queued"));
    let timed_out = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0, "timeoutMs": 50}),
        )
        .await;
    assert_eq!(timed_out["timedOut"], json!(true));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: second"));

    let connection = ConnectionId::Thread(worker);
    client.subscribe_thread(connection).await;
    let entries = client.thread(connection).entries().to_vec();
    assert_eq!(entries[0], Entry::UserMessage("slow".into()));
    assert_eq!(
        entries[1],
        Entry::AgentMessage("One two three four five".into())
    );
    assert_eq!(entries[2], Entry::UserMessage("second".into()));
    assert_eq!(client.thread(connection).state.prompts_from_agents.len(), 2);
    assert!(client.thread(connection).state.task_notices.is_empty());

    client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "slow"}),
        )
        .await;
    let sent = client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "instead", "mode": "restart"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("restarted"));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: instead"));

    client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "slow"}),
        )
        .await;
    client
        .tool(
            orchestrator,
            "agentz_thread_send",
            json!({"threadId": worker.0, "message": "dropped"}),
        )
        .await;
    let interrupted = client
        .tool(
            orchestrator,
            "agentz_thread_interrupt",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(interrupted["status"], json!("interrupt_requested"));
    assert_eq!(interrupted["droppedQueuedMessages"], json!(1));
    let waited = client
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(waited["status"], json!("idle"));
    let interrupted = client
        .tool(
            orchestrator,
            "agentz_thread_interrupt",
            json!({"threadId": worker.0}),
        )
        .await;
    assert_eq!(interrupted["status"], json!("no_active_run"));
}

impl TestClient {
    /// Waits for the thread's agent to report its settings, so it's ready for prompts.
    async fn wait_until_ready(&mut self, thread_id: ThreadId) {
        let connection = ConnectionId::Thread(thread_id);
        if !self.threads.contains_key(&connection) {
            self.subscribe_thread(connection).await;
        }
        self.wait_until(|client| !client.thread(connection).config_options().is_empty())
            .await;
    }

    fn task(&self, thread_id: ThreadId) -> Option<&projects::Task> {
        self.project_thread(thread_id)?.task.as_ref()
    }

    fn user_messages(&self, thread_id: ThreadId) -> Vec<String> {
        self.thread(ConnectionId::Thread(thread_id))
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::UserMessage(text) => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }
}

fn task_id(result: &Value) -> ThreadId {
    ThreadId(result["taskId"].as_u64().expect("a task id"))
}

/// The message that told the parent of the task's end, once it has.
async fn task_notice(client: &mut TestClient, parent: ThreadId, task: ThreadId) -> String {
    let label = format!("Delegated task {} (", task.0);
    let find = |client: &TestClient| {
        client.user_messages(parent).into_iter().find(|message| {
            message.starts_with(&label) || message.contains(&format!("\n\n{label}"))
        })
    };
    client.wait_until(|client| find(client).is_some()).await;
    find(client).expect("the notice")
}

fn config_value(view: &ThreadView, config_id: &str) -> Option<String> {
    view.config_options().iter().find_map(|option| {
        let acp::SessionConfigKind::Select(select) = &option.kind else {
            return None;
        };
        (option.id.0.as_ref() == config_id).then(|| select.current_value.0.to_string())
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_work_on_other_machines_through_the_app() {
    let (Some(here), Some(there)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    let mut caller = here.connect().await;
    let Response::Session(session) = caller.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    caller.projects = Some(session.projects);
    let project_id = caller.add_project(here.project_dir.path()).await;
    let orchestrator = caller.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(orchestrator);
    caller.subscribe_thread(connection).await;
    caller
        .wait_until(|client| !client.thread(connection).config_options().is_empty())
        .await;

    // Without the app, other machines are out of reach.
    let code = caller
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert_eq!(code, "machine_unavailable");

    // The app: it tells each server about the other machine, and runs relayed calls there.
    let mut app_there = there.connect().await;
    let there_project_id = app_there.add_project(there.project_dir.path()).await;
    let here_peers = Peers {
        this_machine: "mac".into(),
        machines: vec![
            PeerMachine {
                name: "devbox".into(),
                online: true,
            },
            PeerMachine {
                name: "laptop".into(),
                online: false,
            },
        ],
        checkouts: vec![PeerCheckouts {
            project_id,
            checkouts: vec![PeerCheckout {
                machine: "devbox".into(),
                path: there.project_dir.path().to_path_buf(),
            }],
        }],
    };
    let mut app_here = here.connect().await;
    app_here.ok(Request::SetPeers(here_peers.clone())).await;
    app_there
        .ok(Request::SetPeers(Peers {
            this_machine: "devbox".into(),
            machines: vec![PeerMachine {
                name: "mac".into(),
                online: true,
            }],
            checkouts: vec![PeerCheckouts {
                project_id: there_project_id,
                checkouts: vec![PeerCheckout {
                    machine: "mac".into(),
                    path: here.project_dir.path().to_path_buf(),
                }],
            }],
        }))
        .await;
    let relays = [
        relay_as_the_app(app_here, there.connect().await, "devbox"),
        relay_as_the_app(app_there, here.connect().await, "mac"),
    ];

    let capabilities = caller
        .tool(orchestrator, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["machine"]["name"], json!("mac"));
    assert_eq!(capabilities["otherMachines"][0]["name"], json!("devbox"));
    assert_eq!(
        capabilities["otherMachines"][0]["hasThisProject"],
        json!(true)
    );
    assert_eq!(
        capabilities["otherMachines"][1]["status"],
        json!("disconnected")
    );
    let remote_capabilities = caller
        .tool(
            orchestrator,
            "orchestrator_capabilities",
            json!({"machine": "DevBox"}),
        )
        .await;
    assert_eq!(remote_capabilities["machine"]["status"], json!("connected"));
    assert_eq!(remote_capabilities["agents"][0]["agentId"], json!("mock"));

    // A thread launched there takes this thread's agent, and is followed by machine.
    let launched = caller
        .tool(
            orchestrator,
            "agentz_thread_launch",
            json!({"prompt": "hello", "machine": "devbox"}),
        )
        .await;
    assert_eq!(launched["machine"], json!("devbox"));
    assert_eq!(launched["agentId"], json!("mock"));
    let remote_thread = launched["threadId"].clone();
    let waited = caller
        .tool(
            orchestrator,
            "agentz_thread_wait",
            json!({"threadId": remote_thread, "machine": "devbox"}),
        )
        .await;
    assert_eq!(waited["lastAgentMessage"], json!("Echo: hello"));

    // The project's list covers both machines.
    let list = caller
        .tool(orchestrator, "agentz_thread_list", json!({}))
        .await;
    let listed: Vec<(Value, Value)> = list["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .map(|thread| (thread["machine"].clone(), thread["threadId"].clone()))
        .collect();
    assert!(listed.contains(&(json!("devbox"), remote_thread.clone())));
    assert!(listed.contains(&(json!("mac"), json!(orchestrator.0))));
    assert_eq!(list["total"], json!(2));
    assert_eq!(
        list["machines"],
        json!([
            {"machine": "mac", "nextCursor": null},
            {"machine": "devbox", "nextCursor": null},
        ])
    );
    // And so does the other machine's, though each lists the other: a relayed list isn't
    // relayed back.
    let mut caller_there = there.connect().await;
    let remote_thread_id = ThreadId(remote_thread.as_u64().expect("a thread id"));
    let list = caller_there
        .tool(remote_thread_id, "agentz_thread_list", json!({}))
        .await;
    let listed: Vec<(Value, Value)> = list["threads"]
        .as_array()
        .expect("threads")
        .iter()
        .map(|thread| (thread["machine"].clone(), thread["threadId"].clone()))
        .collect();
    assert!(listed.contains(&(json!("devbox"), remote_thread.clone())));
    assert!(listed.contains(&(json!("mac"), json!(orchestrator.0))));
    assert_eq!(list["total"], json!(2));

    // Another machine's design reads without paths, which would be there's; reading a file
    // copies it here.
    let picture = there.project_dir.path().join("cards.svg");
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'/>";
    std::fs::write(&picture, svg).expect("picture");
    let published = caller_there
        .tool(
            remote_thread_id,
            "agentz_design_publish",
            json!({
                "title": "Plans page",
                "deviationReason": "the test publishes what it needs",
                "topics": [{
                    "title": "The plans page",
                    "variants": [{"name": "Three cards", "picture": picture}],
                }],
            }),
        )
        .await;
    let design_id = published["artifactId"].clone();
    let read = caller
        .tool(
            orchestrator,
            "agentz_artifact_read",
            json!({"artifactId": design_id, "machine": "devbox"}),
        )
        .await;
    let text = read["text"].as_str().expect("the design as text");
    assert!(text.contains("- Files: 1-A.svg (picture)"), "{text}");
    assert_eq!(read["files"][0]["name"], json!("1-A.svg"));
    assert_eq!(read["files"][0].get("path"), None);
    let file = caller
        .tool(
            orchestrator,
            "agentz_artifact_read",
            json!({"artifactId": design_id, "machine": "devbox", "file": "1-A.svg"}),
        )
        .await;
    let copy = file["path"].as_str().expect("the copy's path");
    assert!(copy.contains("fetched"), "{copy}");
    assert_eq!(std::fs::read_to_string(copy).expect("the copy"), svg);

    // A task for another machine works there in a thread whose parent is this one, in its
    // mode, and a subthread here stands for it, followed as any task is.
    caller
        .ok(Request::SetConfigOption {
            connection,
            config_id: acp::SessionConfigId::new("mode"),
            value: acp::SessionConfigOptionValue::value_id("plan"),
        })
        .await;
    caller
        .wait_until(|client| {
            config_value(client.thread(connection), "mode").as_deref() == Some("plan")
        })
        .await;
    let delegated = caller
        .tool(
            orchestrator,
            "delegate_task",
            json!({"task": "hi", "machine": "devbox", "role": "researcher"}),
        )
        .await;
    assert_eq!(
        delegated["runsOn"]["machine"],
        json!("devbox"),
        "{delegated}"
    );
    let task = task_id(&delegated);
    caller
        .wait_until(|client| client.task(task).is_some_and(|task| task.outcome.is_some()))
        .await;
    let status = caller
        .tool(orchestrator, "task_status", json!({"taskId": task.0}))
        .await;
    assert_eq!(status["status"], json!("completed"), "{status}");
    assert_eq!(status["summary"], json!("Echo: hi"));
    let task_there = ThreadId(
        delegated["runsOn"]["threadId"]
            .as_u64()
            .expect("its thread there"),
    );
    caller
        .wait_until(|client| client.task(task).is_some_and(|task| task.delivered))
        .await;
    let subthread = caller.project_thread(task).expect("the subthread");
    assert_eq!(subthread.parent(), Some(orchestrator));
    assert_eq!(subthread.title, "hi");
    assert_eq!(
        subthread.runs_on(),
        Some(&RemoteThread {
            machine: "devbox".into(),
            thread: task_there,
        })
    );
    let Response::Session(session) = caller_there.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    caller_there.projects = Some(session.projects);
    let thread_there = caller_there
        .project_thread(task_there)
        .expect("the task's thread there");
    assert_eq!(thread_there.parent(), None);
    assert_eq!(
        thread_there.remote_parent(),
        Some(RemoteThread {
            machine: "mac".into(),
            thread: orchestrator,
        })
    );
    caller_there
        .subscribe_thread(ConnectionId::Thread(task_there))
        .await;
    assert_eq!(
        config_value(
            caller_there.thread(ConnectionId::Thread(task_there)),
            "mode"
        )
        .as_deref(),
        Some("plan")
    );

    // A task asking there for permission has its subthread here ask, and cancelling it here
    // cancels it there.
    let asking = task_id(
        &caller
            .tool(
                orchestrator,
                "delegate_task",
                json!({"task": "permission", "machine": "devbox"}),
            )
            .await,
    );
    caller
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.blocked_threads.contains(&asking))
        })
        .await;
    let status = caller
        .tool(orchestrator, "task_status", json!({"taskId": asking.0}))
        .await;
    assert_eq!(status["status"], json!("waiting"));
    assert_eq!(status["threadStatus"], json!("waiting_for_approval"));
    let asking_there = ThreadId(
        status["runsOn"]["threadId"]
            .as_u64()
            .expect("its thread there"),
    );
    let cancel = caller
        .tool(
            orchestrator,
            "task_cancel",
            json!({"taskId": asking.0, "reason": "Not needed"}),
        )
        .await;
    assert_eq!(cancel["status"], json!("cancel_requested"));
    caller_there
        .wait_until(|client| {
            client
                .task(asking_there)
                .and_then(|task| task.outcome.as_ref())
                .is_some_and(|outcome| outcome.end == TaskEnd::Cancelled)
        })
        .await;
    let status = caller
        .tool(orchestrator, "task_status", json!({"taskId": asking.0}))
        .await;
    assert_eq!(status["status"], json!("cancelled"));
    assert_eq!(status["summary"], json!("Not needed"));

    for (machine, expected) in [
        ("nowhere", "invalid_request"),
        ("laptop", "machine_unavailable"),
    ] {
        let code = caller
            .tool_failure(
                ToolCaller::Thread(orchestrator),
                "agentz_thread_list",
                json!({"machine": machine}),
            )
            .await;
        assert_eq!(code, expected);
    }

    // A machine that doesn't answer is left out of the list instead of holding it up.
    let mut stalled_app = here.connect().await;
    stalled_app.ok(Request::SetPeers(here_peers)).await;
    let list = caller
        .tool(orchestrator, "agentz_thread_list", json!({}))
        .await;
    assert_eq!(thread_ids(&list), [orchestrator.0]);
    assert_eq!(
        list["machines"][1],
        json!({"machine": "devbox", "error": "devbox didn't answer within 2 seconds."})
    );
    for relay in relays {
        relay.abort();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_set_up_a_project_on_another_machine() {
    let (Some(here), Some(there)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    const REMOTE: &str = "https://github.com/team/repo.git";
    let folder = here.project_dir.path();
    git(folder, &["init", "--quiet"]).await;
    git(folder, &["remote", "add", "origin", REMOTE]).await;
    let mut caller = here.connect().await;
    let Response::Session(session) = caller.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    caller.projects = Some(session.projects);
    let project_id = caller.add_project(folder).await;
    caller
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects
                    .projects
                    .iter()
                    .any(|project| project.id == project_id && project.repository.is_some())
            })
        })
        .await;
    let orchestrator = caller.create_thread_in(project_id).await;

    // The app knows both machines, and the project is only here.
    let here_peers = move |checkouts: Vec<PeerCheckout>| Peers {
        this_machine: "mac".into(),
        machines: vec![PeerMachine {
            name: "devbox".into(),
            online: true,
        }],
        checkouts: vec![PeerCheckouts {
            project_id,
            checkouts,
        }],
    };
    let mut app_here = here.connect().await;
    app_here.ok(Request::SetPeers(here_peers(Vec::new()))).await;
    let mut app_there = there.connect().await;
    app_there
        .ok(Request::SetPeers(Peers {
            this_machine: "devbox".into(),
            machines: vec![PeerMachine {
                name: "mac".into(),
                online: true,
            }],
            checkouts: Vec::new(),
        }))
        .await;
    // The app combines the clone at `repo` once it's added; the one at `fork` its grouping
    // keeps apart.
    let relay = relay_as_the_app_then(
        app_here,
        there.connect().await,
        "devbox",
        move |name, result| {
            let path = result.value["path"].as_str()?;
            (name == "agentz_project_add" && path.ends_with("/repo")).then(|| {
                here_peers(vec![PeerCheckout {
                    machine: "devbox".into(),
                    path: path.into(),
                }])
            })
        },
    );

    let capabilities = caller
        .tool(orchestrator, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(
        capabilities["otherMachines"][0]["hasThisProject"],
        json!(false)
    );
    let code = caller
        .tool_failure(
            ToolCaller::Thread(orchestrator),
            "agentz_thread_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    // The other machine's server holds a call without a project to what needs none.
    let mut client_there = there.connect().await;
    let result = client_there
        .call_tool(ToolCaller::Relayed(None), "agentz_thread_list", json!({}))
        .await;
    assert!(result.is_error);
    assert_eq!(result.value["code"], json!("capability_denied"));

    // A Workspaces terminal there needs no project: the agent makes the repository in it.
    let there_folder = there.project_dir.path();
    let pane = caller
        .tool(
            orchestrator,
            "agentz_terminal_start",
            json!({"machine": "devbox", "folder": there_folder}),
        )
        .await;
    assert_eq!(pane["kind"], json!("pane"));
    assert_eq!(pane["machine"], json!("devbox"));
    let pane_id = pane["paneId"].clone();
    caller
        .tool(
            orchestrator,
            "agentz_terminal_send",
            json!({
                "machine": "devbox",
                "paneId": pane_id,
                "text": format!(
                    "for d in repo fork; do git init -q $d && git -C $d remote add origin {REMOTE}; \
                     done; mkdir notes; echo made-$((40+2))"
                ),
                "submit": true,
            }),
        )
        .await;
    let waited = caller
        .tool(
            orchestrator,
            "agentz_terminal_wait",
            json!({"machine": "devbox", "paneId": pane_id, "match": "made-42"}),
        )
        .await;
    assert_eq!(waited["matched"], json!(true));
    // A one-off command there needs none either.
    let there_canonical = std::fs::canonicalize(there_folder).expect("the folder there");
    let ran = caller
        .tool(
            orchestrator,
            "agentz_command_run",
            json!({"machine": "devbox", "folder": there_folder, "command": "pwd -P; ls -d repo"}),
        )
        .await;
    assert_eq!(
        ran["output"],
        json!(format!("{}\nrepo\n", there_canonical.display()))
    );
    assert_eq!(ran["exitCode"], json!(0));
    assert_eq!(ran["machine"], json!("devbox"));
    let terminals = caller
        .tool(
            orchestrator,
            "agentz_terminal_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert!(
        terminals["terminals"]
            .as_array()
            .expect("terminals")
            .iter()
            .any(|terminal| terminal["paneId"] == pane_id)
    );

    // Added there, the clone is combined with this project, and the thread tools reach it.
    let added = caller
        .tool(
            orchestrator,
            "agentz_project_add",
            json!({"machine": "devbox", "path": there_folder.join("repo")}),
        )
        .await;
    assert_eq!(added["repository"], json!("github.com/team/repo"));
    assert_eq!(added["machine"], json!("devbox"));
    assert_eq!(added["alreadyAdded"], json!(false));
    assert_eq!(added["combinedWithThisProject"], json!(true));
    let list = caller
        .tool(
            orchestrator,
            "agentz_thread_list",
            json!({"machine": "devbox"}),
        )
        .await;
    assert_eq!(list["total"], json!(0));
    // Commands there now run in the project's checkout by default.
    let ran = caller
        .tool(
            orchestrator,
            "agentz_command_run",
            json!({"machine": "devbox", "command": "pwd -P"}),
        )
        .await;
    assert_eq!(
        ran["output"],
        json!(format!("{}\n", there_canonical.join("repo").display()))
    );

    // The same repository the app keeps apart is said to be, after a wait.
    let fork = caller
        .tool(
            orchestrator,
            "agentz_project_add",
            json!({"machine": "devbox", "path": there_folder.join("fork")}),
        )
        .await;
    assert_eq!(fork["repository"], json!("github.com/team/repo"));
    assert_eq!(fork["combinedWithThisProject"], json!(false));
    assert!(
        fork["note"]
            .as_str()
            .is_some_and(|note| note.contains("grouping"))
    );
    let notes = caller
        .tool(
            orchestrator,
            "agentz_project_add",
            json!({"machine": "devbox", "path": there_folder.join("notes")}),
        )
        .await;
    assert_eq!(notes["repository"], json!(null));
    assert_eq!(notes["combinedWithThisProject"], json!(false));

    // Here, adding the project again finds it, and only folders count.
    let again = caller
        .tool(orchestrator, "agentz_project_add", json!({"path": folder}))
        .await;
    assert_eq!(again["projectId"], json!(project_id.0));
    assert_eq!(again["alreadyAdded"], json!(true));
    for path in ["relative/path", "/no/such/folder"] {
        let code = caller
            .tool_failure(
                ToolCaller::Thread(orchestrator),
                "agentz_project_add",
                json!({"path": path}),
            )
            .await;
        assert_eq!(code, "invalid_request");
    }
    relay.abort();
}

/// Runs the calls the server behind `app` relays on `target`'s server, as the app does.
fn relay_as_the_app(
    app: TestClient,
    target: TestClient,
    machine: &'static str,
) -> tokio::task::JoinHandle<()> {
    relay_as_the_app_then(app, target, machine, |_, _| None)
}

/// [`relay_as_the_app`], telling the server the peers `after` gives once a call is answered,
/// as the app does when a call there changed its projects.
fn relay_as_the_app_then(
    mut app: TestClient,
    mut target: TestClient,
    machine: &'static str,
    mut after: impl FnMut(&str, &ToolResult) -> Option<Peers> + Send + 'static,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let ServerMessage::Event(Event::RelayToolCall(call)) = app.next_message().await else {
                continue;
            };
            assert_eq!(call.machine, machine);
            let result = target
                .call_tool(ToolCaller::Relayed(call.path), &call.name, call.arguments)
                .await;
            let peers = after(&call.name, &result);
            app.ok(Request::RelayToolResult {
                relay_id: call.relay_id,
                result,
            })
            .await;
            if let Some(peers) = peers {
                app.ok(Request::SetPeers(peers)).await;
            }
        }
    })
}

/// A task delegated by role runs on the user's picks for it, on the account of the pick's
/// agent with the most to spare: not one used up. A role whose picks can't run says why, and
/// the agents see the picks.
#[tokio::test(flavor = "multi_thread")]
async fn a_roles_task_runs_on_the_users_picks() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    let read = |used_percent: u32| {
        json!({
            "status": {"windows": [{
                "label": "5-hour",
                "used_percent": used_percent,
                "resets_at": {"secs_since_epoch": now + 3600, "nanos_since_epoch": 0},
                "length": {"secs": 5 * 3600, "nanos": 0},
            }]},
            "read_at": {"secs_since_epoch": now, "nanos_since_epoch": 0},
        })
    };
    let agents = data_dir.path().join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {
            "accounts": [
                {"id": 1, "logged_in": true, "status": read(100)},
                {"id": 2, "logged_in": true, "status": read(20)},
            ],
            "last_id": 2,
        }})
        .to_string(),
    )
    .expect("write accounts.json");
    account_home(data_dir.path(), AccountId(1));
    account_home(data_dir.path(), AccountId(2));
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    let pick = |agent: &str| agentz_protocol::subthread_roles::RolePick {
        agent: AgentId::new(agent),
        accounts: None,
        model: None,
        effort: None,
    };
    client
        .ok(Request::SetSubthreadRoles(
            agentz_protocol::subthread_roles::SubthreadRoles {
                implementation: vec![pick("mock")],
                review: vec![pick("missing")],
                ..Default::default()
            },
        ))
        .await;

    let capabilities = client
        .tool(parent, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(
        capabilities["roles"]["picks"]["implementation"][0]["agentId"],
        json!("mock"),
        "{capabilities}"
    );
    assert_eq!(capabilities["roles"]["picks"]["research"], json!([]));

    let delegated = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "role": "worker"}),
        )
        .await;
    let worker = task_id(&delegated);
    assert_eq!(
        client
            .project_thread(worker)
            .and_then(|thread| thread.account),
        Some(AccountId(2)),
        "the account with usage to spare, not the one used up"
    );
    assert_eq!(
        client
            .task(worker)
            .and_then(|task| task.role.clone())
            .as_deref(),
        // Asked for by the role's earlier name, which still works.
        Some("implementation")
    );

    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "delegate_task",
            json!({"task": "hello", "role": "reviewer"}),
        )
        .await;
    assert_eq!(code, "role_unavailable");
    // Named by the agent, the task runs as it says.
    let named = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "role": "reviewer", "agentId": "mock", "account": "1"}),
        )
        .await;
    assert_eq!(
        client
            .project_thread(task_id(&named))
            .and_then(|thread| thread.account),
        Some(AccountId(1))
    );
}

/// A role's pick may keep to some of its agent's accounts. With the switch for usage on, the
/// one with the most to spare runs the task; off, the first in order with usage left does.
#[tokio::test(flavor = "multi_thread")]
async fn a_roles_task_takes_the_most_usage_or_the_first_with_some() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    let read = |used_percent: u32| {
        json!({
            "status": {"windows": [{
                "label": "5-hour",
                "used_percent": used_percent,
                "resets_at": {"secs_since_epoch": now + 3600, "nanos_since_epoch": 0},
                "length": {"secs": 5 * 3600, "nanos": 0},
            }]},
            "read_at": {"secs_since_epoch": now, "nanos_since_epoch": 0},
        })
    };
    let agents = data_dir.path().join("agents");
    std::fs::create_dir_all(&agents).expect("create agents");
    std::fs::write(
        agents.join("accounts.json"),
        json!({"mock": {
            "accounts": [
                {"id": 1, "logged_in": true, "status": read(100)},
                {"id": 2, "logged_in": true, "status": read(60)},
                {"id": 3, "logged_in": true, "status": read(10)},
            ],
            "last_id": 3,
        }})
        .to_string(),
    )
    .expect("write accounts.json");
    for id in 1..=3 {
        account_home(data_dir.path(), AccountId(id));
    }
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    let chosen = vec![Some(AccountId(1)), Some(AccountId(2)), Some(AccountId(3))];
    for (by_usage, expected, why) in [
        (
            true,
            AccountId(3),
            "the most to spare, not the External account, which isn't chosen",
        ),
        (
            false,
            AccountId(2),
            "the first in order with usage left, past the used-up one",
        ),
    ] {
        client
            .ok(Request::SetSubthreadRoles(
                agentz_protocol::subthread_roles::SubthreadRoles {
                    implementation: vec![agentz_protocol::subthread_roles::RolePick {
                        agent: AgentId::new("mock"),
                        accounts: Some(chosen.clone()),
                        model: None,
                        effort: None,
                    }],
                    by_usage,
                    ..Default::default()
                },
            ))
            .await;
        let delegated = client
            .tool(
                parent,
                "delegate_task",
                json!({"task": "hello", "role": "worker"}),
            )
            .await;
        assert_eq!(
            client
                .project_thread(task_id(&delegated))
                .and_then(|thread| thread.account),
            Some(expected),
            "{why}"
        );
    }
}

/// A parent can hand a hundred tasks to subthreads in one call, which run a few at a time and
/// all come back to it. The app is sent only the threads that change as they do.
#[tokio::test(flavor = "multi_thread")]
async fn a_parent_runs_a_hundred_subthreads() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.ok(Request::SetSubthreadLimit(16)).await;

    let tasks: Vec<Value> = (0..100)
        .map(|index| json!({"task": "hello", "title": format!("Part {index}")}))
        .collect();
    let delegated = client
        .tool(parent, "delegate_tasks", json!({"tasks": tasks}))
        .await;
    let started: Vec<ThreadId> = delegated["tasks"]
        .as_array()
        .expect("the tasks")
        .iter()
        .map(task_id)
        .collect();
    assert_eq!(started.len(), 100, "{delegated}");
    for task in &started {
        client
            .wait_until(|client| client.task(*task).is_some_and(|task| task.delivered))
            .await;
    }
    let announced = |client: &TestClient| -> usize {
        client
            .thread(ConnectionId::Thread(parent))
            .state
            .announced_tasks
            .iter()
            .map(|(_, tasks)| tasks.len())
            .sum()
    };
    client.wait_until(|client| announced(client) == 100).await;
    assert!(started.iter().all(|task| {
        client
            .task(*task)
            .and_then(|task| task.outcome.as_ref())
            .is_some_and(|outcome| outcome.end == projects::TaskEnd::Completed)
    }));
}

/// A project with a ready thread to delegate from.
async fn delegating_parent(server: &TestServer) -> (TestClient, ThreadId) {
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    (client, parent)
}

#[tokio::test(flavor = "multi_thread")]
async fn delegate_task_waits_for_its_task_in_wait_mode() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, parent) = delegating_parent(&server).await;

    // It returns with the task's result, which then counts as delivered.
    let done = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "title": "Waited", "mode": "wait"}),
        )
        .await;
    let waited = task_id(&done);
    assert_eq!(done["status"], json!("completed"), "{done}");
    assert_eq!(done["summary"], json!("Echo: hello"));
    assert_eq!(done["waitTimedOut"], json!(false));
    assert_eq!(done["hasPendingQuestion"], json!(false));
    assert_eq!(done["pendingApproval"], json!(null));
    assert!(done.get("executedModel").is_some(), "{done}");
    assert!(client.task(waited).is_some_and(|task| task.delivered));

    // The time running out ends the wait, not the task.
    let running = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "slow", "mode": "wait", "timeoutMs": 100}),
        )
        .await;
    assert_eq!(running["waitTimedOut"], json!(true), "{running}");
    assert!(
        matches!(running["status"].as_str(), Some("queued" | "running")),
        "{running}"
    );
    assert!(running["note"].is_string());
    let slow = task_id(&running);
    task_notice(&mut client, parent, slow).await;

    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "delegate_task",
            json!({"task": "hello", "mode": "block"}),
        )
        .await;
    assert_eq!(code, "invalid_request");
}

#[tokio::test(flavor = "multi_thread")]
async fn delegate_task_questions_wake_the_parent_to_answer_them() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, parent) = delegating_parent(&server).await;

    // A task that asks while its parent is idle wakes it, saying how to answer.
    let delegated = client
        .tool(parent, "delegate_task", json!({"task": "question"}))
        .await;
    let asking = task_id(&delegated);
    let label = format!("Delegated task {} is blocked on a question", asking.0);
    client
        .wait_until(|client| {
            client
                .user_messages(parent)
                .iter()
                .any(|message| message.starts_with(&label))
        })
        .await;
    let listed = client
        .tool(
            parent,
            "agentz_pending_request",
            json!({"action": "list", "threadId": asking.0}),
        )
        .await;
    let request_id = listed["requestIds"][0].as_u64().expect("a question");
    assert!(
        client
            .user_messages(parent)
            .iter()
            .any(|message| message.contains(&format!("requestId {request_id}")))
    );
    let status = client
        .tool(parent, "task_status", json!({"taskId": asking.0}))
        .await;
    assert_eq!(status["hasPendingQuestion"], json!(true), "{status}");
    let read = client
        .tool(
            parent,
            "agentz_pending_request",
            json!({"action": "read", "threadId": asking.0, "requestId": request_id}),
        )
        .await;
    assert_eq!(read["message"], json!("How should I port the icon picker?"));
    assert_eq!(read["questions"][0]["field"], json!("question_0"), "{read}");
    assert_eq!(
        read["questions"][0]["otherField"],
        json!("question_0_custom")
    );
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_pending_request",
            json!({"action": "respond", "threadId": asking.0, "requestId": request_id,
                   "answers": {"nonsense": "x"}}),
        )
        .await;
    assert_eq!(code, "invalid_request");
    client
        .tool(
            parent,
            "agentz_pending_request",
            json!({"action": "respond", "threadId": asking.0, "requestId": request_id,
                   "answers": {"question_0": "Port it as is"}}),
        )
        .await;
    let notice = task_notice(&mut client, parent, asking).await;
    assert!(notice.contains("Port it as is"), "{notice}");
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_pending_request",
            json!({"action": "read", "threadId": asking.0, "requestId": request_id}),
        )
        .await;
    assert_eq!(code, "request_not_found");

    // A wait ends on the question and tells it itself.
    let waited = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "question", "mode": "wait"}),
        )
        .await;
    assert_eq!(waited["hasPendingQuestion"], json!(true), "{waited}");
    assert_eq!(waited["waitTimedOut"], json!(false));
    assert_eq!(waited["status"], json!("waiting"));
    let blocked = task_id(&waited);
    let listed = client
        .tool(
            parent,
            "agentz_pending_request",
            json!({"action": "list", "threadId": blocked.0}),
        )
        .await;
    let request_id = listed["requestIds"][0].as_u64().expect("a question");
    client
        .tool(
            parent,
            "agentz_pending_request",
            json!({"action": "respond", "threadId": blocked.0, "requestId": request_id,
                   "answers": {"question_0": "Design round first (Recommended)"}}),
        )
        .await;
    task_notice(&mut client, parent, blocked).await;
    let woken = format!("Delegated task {} is blocked on a question", blocked.0);
    assert!(
        !client
            .user_messages(parent)
            .iter()
            .any(|message| message.starts_with(&woken))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn handoff_positions_read_one_item_back() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let (mut client, reader) = delegating_parent(&server).await;
    let project_id = client
        .project_thread(reader)
        .map(|thread| thread.project_id)
        .expect("the reader's project");
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    prompt_and_wait(&mut client, thread_id, "hello").await;
    let read = client
        .tool(
            reader,
            "agentz_thread_read",
            json!({"threadId": thread_id.0, "position": 1}),
        )
        .await;
    let items = read["items"].as_array().expect("items");
    assert_eq!(items.len(), 1, "{read}");
    assert_eq!(items[0]["position"], json!(1));
    assert_eq!(items[0]["text"], json!("Echo: hello"));
    let code = client
        .tool_failure(
            ToolCaller::Thread(reader),
            "agentz_thread_read",
            json!({"threadId": thread_id.0, "position": 99}),
        )
        .await;
    assert_eq!(code, "invalid_request");
}

#[tokio::test(flavor = "multi_thread")]
async fn subchat_opens_beside_a_thread_with_its_conversation() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let source = ConnectionId::Thread(thread_id);
    client.subscribe_thread(source).await;
    prompt_and_wait(&mut client, thread_id, "build the page").await;
    let entries = client.thread(source).entries().to_vec();

    // With a draft, it waits for the user's first message.
    let Response::ThreadCreated(drafted) = client
        .ok(Request::ForkSubchat {
            thread_id,
            prompt: None,
            draft: Some("what's left?".into()),
        })
        .await
    else {
        panic!("expected a thread");
    };
    client.subscribe_thread(ConnectionId::Thread(drafted)).await;
    let record = client
        .project_thread(drafted)
        .cloned()
        .expect("the subchat");
    assert_eq!(
        record.subchat,
        Some(projects::Subchat {
            parent: thread_id,
            entries: entries.len(),
        })
    );
    assert_eq!(record.parent(), Some(thread_id));
    assert_eq!(record.title, "Subchat");
    assert!(!record.is_draft);
    assert_eq!(record.unsent_text.as_deref(), Some("what's left?"));
    assert!(
        client
            .thread(ConnectionId::Thread(drafted))
            .entries()
            .is_empty()
    );
    let sources: Vec<HandoffSource> = client
        .thread(ConnectionId::Thread(drafted))
        .pending_handoffs()
        .iter()
        .map(|handoff| handoff.source.clone())
        .collect();
    assert_eq!(
        sources,
        [
            HandoffSource::Fork { source: thread_id },
            HandoffSource::Subchat { parent: thread_id },
        ]
    );

    // With a prompt, it goes at once, with the conversation, and the thread is as it was.
    let Response::ThreadCreated(subchat) = client
        .ok(Request::ForkSubchat {
            thread_id,
            prompt: Some("what next?".into()),
            draft: None,
        })
        .await
    else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(subchat);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread).starts_with("Echo: what next? [with agentz://handoff")
        })
        .await;
    assert!(client.thread(connection).pending_handoffs().is_empty());
    assert_eq!(client.thread(source).entries(), entries.as_slice());
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_delegate_tasks_to_subthreads() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client
        .ok(Request::SetConfigOption {
            connection: ConnectionId::Thread(parent),
            config_id: acp::SessionConfigId::new("mode"),
            value: acp::SessionConfigOptionValue::value_id("plan"),
        })
        .await;
    client
        .wait_until(|client| {
            config_value(client.thread(ConnectionId::Thread(parent)), "mode").as_deref()
                == Some("plan")
        })
        .await;

    // It returns at once, and the parent is told of its end with its result, which ends the
    // parent's turn rather than waiting.
    let delegated = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "title": "Helper", "role": "researcher"}),
        )
        .await;
    let helper = task_id(&delegated);
    assert!(
        matches!(delegated["status"].as_str(), Some("queued" | "running")),
        "{delegated}"
    );
    assert_eq!(delegated["title"], json!("Helper"));
    assert_eq!(delegated["canDelegate"], json!(false));
    assert!(delegated["note"].is_string(), "{delegated}");
    let notice = task_notice(&mut client, parent, helper).await;
    assert!(
        notice.starts_with(&format!("Delegated task {} (Helper) [completed", helper.0)),
        "{notice}"
    );
    assert!(notice.ends_with("]:\nEcho: hello"), "{notice}");
    let parent_view = client.thread(ConnectionId::Thread(parent));
    let notice_index = parent_view
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if *text == notice))
        .expect("the notice's entry");
    assert!(parent_view.is_task_notice(notice_index));
    assert_eq!(parent_view.announced_tasks(notice_index), [helper]);
    client
        .wait_until(|client| client.task(helper).is_some_and(|task| task.delivered))
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": helper.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["workState"], json!("result_available"));
    assert_eq!(status["summary"], json!("Echo: hello"));
    let helper_thread = client.project_thread(helper).expect("the subthread");
    assert_eq!(
        helper_thread.created_by,
        Some(ThreadCreator::Thread(parent))
    );
    assert_eq!(
        helper_thread.task.as_ref().map(|task| task.prompt.as_str()),
        Some("hello")
    );
    // The child keeps the parent's mode.
    client.subscribe_thread(ConnectionId::Thread(helper)).await;
    assert_eq!(
        config_value(client.thread(ConnectionId::Thread(helper)), "mode").as_deref(),
        Some("plan")
    );
    // Subthreads aren't in the thread list. The user can message one, as t3code's
    // subagents: its agent answers, and the task keeps its result, its parent not told.
    let list = client.tool(parent, "agentz_thread_list", json!({})).await;
    assert_eq!(thread_ids(&list), vec![parent.0]);
    client
        .request(Request::Prompt {
            connection: ConnectionId::Thread(helper),
            prompt: PromptPart::text("more"),
        })
        .await
        .expect("the user messages the subthread");
    client
        .wait_until(|client| {
            client
                .thread(ConnectionId::Thread(helper))
                .entries()
                .iter()
                .any(|entry| matches!(entry, Entry::AgentMessage(text) if text.contains("Echo: more")))
                && !client.thread(ConnectionId::Thread(helper)).is_working()
        })
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": helper.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["summary"], json!("Echo: hello"));
    assert!(
        !client
            .user_messages(parent)
            .iter()
            .any(|message| message.contains("Echo: more"))
    );
    // Other agents still go through the task's tools.
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "agentz_thread_send",
            json!({"threadId": helper.0, "message": "more"}),
        )
        .await;
    assert_eq!(code, "thread_not_sendable");

    // More work for an ended task runs it again, and the parent is told of its new end.
    let sent = client
        .tool(
            parent,
            "task_send",
            json!({"taskId": helper.0, "message": "again"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("started"), "{sent}");
    assert_eq!(sent["status"], json!("running"));
    client
        .wait_until(|client| {
            client.user_messages(parent).iter().any(|message| {
                message.starts_with(&format!("Delegated task {} (Helper)", helper.0))
                    && message.ends_with("Echo: again")
            })
        })
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": helper.0}))
        .await;
    assert_eq!(status["summary"], json!("Echo: again"));

    // A task's end is announced to the parent, as sent by the task.
    let started = client
        .tool(parent, "delegate_task", json!({"task": "slow"}))
        .await;
    let slow = task_id(&started);
    assert!(
        matches!(started["status"].as_str(), Some("queued" | "running")),
        "{started}"
    );
    let retried = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "slow", "clientRequestId": "once"}),
        )
        .await;
    let again = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "slow", "clientRequestId": "once"}),
        )
        .await;
    assert_eq!(retried["taskId"], again["taskId"]);
    let once = task_id(&retried);
    let announced = task_notice(&mut client, parent, slow).await;
    // It isn't the user's, so the app doesn't show it.
    let parent_view = client.thread(ConnectionId::Thread(parent));
    let announcement_index = parent_view
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if *text == announced))
        .expect("the announcement's entry");
    assert!(parent_view.is_task_notice(announcement_index));
    let status = client
        .tool(parent, "task_status", json!({"taskId": slow.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["summary"], json!("One two three four five"));
    client
        .wait_until(|client| client.task(once).is_some_and(|task| task.delivered))
        .await;

    // Cancelling ends the task without telling the parent.
    let cancelled = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "slow"}))
            .await,
    );
    let cancel = client
        .tool(
            parent,
            "task_cancel",
            json!({"taskId": cancelled.0, "reason": "Not needed"}),
        )
        .await;
    assert_eq!(cancel["status"], json!("cancel_requested"));
    let status = client
        .tool(parent, "task_status", json!({"taskId": cancelled.0}))
        .await;
    assert_eq!(status["status"], json!("cancelled"));
    assert_eq!(status["summary"], json!("Not needed"));
    let cancel = client
        .tool(parent, "task_cancel", json!({"taskId": cancelled.0}))
        .await;
    assert_eq!(cancel["status"], json!("cancelled"));

    // Several start together, each with the shared instructions after its own task, and a
    // retry finds them.
    let batch = json!({
        "tasks": [{"task": "hello", "title": "First"}, {"task": "hello", "title": "Second"}],
        "instructions": "Be brief.",
        "clientRequestId": "batch",
    });
    let started = client.tool(parent, "delegate_tasks", batch.clone()).await;
    let batch_tasks: Vec<ThreadId> = started["tasks"]
        .as_array()
        .expect("the tasks")
        .iter()
        .map(task_id)
        .collect();
    assert_eq!(batch_tasks.len(), 2, "{started}");
    assert_eq!(started["tasks"][0]["title"], json!("First"));
    assert_eq!(started["tasks"][1]["title"], json!("Second"));
    assert_eq!(
        client.task(batch_tasks[0]).map(|task| task.prompt.as_str()),
        Some("hello\n\nBe brief.")
    );
    let retried = client.tool(parent, "delegate_tasks", batch).await;
    assert_eq!(retried["tasks"][0]["taskId"], started["tasks"][0]["taskId"]);
    assert_eq!(retried["tasks"][1]["taskId"], started["tasks"][1]["taskId"]);
    for task in &batch_tasks {
        task_notice(&mut client, parent, *task).await;
    }
    let status = client
        .tool(parent, "task_status", json!({"taskId": batch_tasks[1].0}))
        .await;
    assert_eq!(status["summary"], json!("Echo: hello\n\nBe brief."));

    // A task delegates only when its parent let it.
    let code = client
        .tool_failure(
            ToolCaller::Thread(slow),
            "delegate_task",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "parent_not_active");
    let denied = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "slow"}))
            .await,
    );
    let code = client
        .tool_failure(
            ToolCaller::Thread(denied),
            "delegate_task",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    client
        .tool(parent, "task_cancel", json!({"taskId": denied.0}))
        .await;

    // A task that delegates ends only once its own task has ended and it has heard.
    let outer = task_id(
        &client
            .tool(
                parent,
                "delegate_task",
                json!({"task": "slow", "canDelegate": true}),
            )
            .await,
    );
    client.wait_until_ready(outer).await;
    let inner = task_id(
        &client
            .tool(outer, "delegate_task", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(|client| {
            client
                .task(outer)
                .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": outer.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
    let summary = status["summary"].as_str().expect("the outer task's result");
    assert!(
        summary.starts_with(&format!("Echo: Delegated task {} (", inner.0))
            && summary.contains(") [completed, ")
            && summary.ends_with("]:\nEcho: hello"),
        "{summary}"
    );
    assert_eq!(client.task(inner).map(|task| task.delivered), Some(true));

    // The policy.
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "task_status",
            json!({"taskId": inner.0}),
        )
        .await;
    assert_eq!(code, "task_not_found");
    let code = client
        .tool_failure(
            ToolCaller::Directory(server.project_dir.path().into()),
            "delegate_task",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "capability_denied");
    let code = client
        .tool_failure(
            ToolCaller::Thread(parent),
            "delegate_task",
            json!({"task": "hello", "role": "boss"}),
        )
        .await;
    assert_eq!(code, "invalid_request");
    let code = client
        .tool_failure(
            ToolCaller::Thread(helper),
            "delegate_task",
            json!({"task": "hello"}),
        )
        .await;
    assert_eq!(code, "parent_not_active");

    // Deleting the parent deletes its subthreads.
    client.ok(Request::DeleteThread(parent)).await;
    client
        .wait_until(|client| client.project_thread(helper).is_none())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn subthread_permission_requests_block_the_parent() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let child = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "permission"}))
            .await,
    );
    let connection = ConnectionId::Thread(child);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
                && client.projects.as_ref().is_some_and(|projects| {
                    ProjectStoreSnapshot(projects).is_thread_or_subthread_blocked(parent)
                })
        })
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": child.0}))
        .await;
    assert_eq!(status["status"], json!("waiting"));
    let tool_call_id = client.thread(connection).state.permission_requests[0]
        .tool_call_id
        .clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await;
    client
        .wait_until(|client| {
            client
                .task(child)
                .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": child.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
}

/// A task's question shows in its status, and its end still reaches the parent. Waiting for
/// one's own task answers at once, as its end is announced.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_question_shows_in_its_status() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;

    let asked = client
        .tool(parent, "delegate_task", json!({"task": "question"}))
        .await;
    let child = task_id(&asked);
    let waited = client
        .tool(
            parent,
            "agentz_thread_wait",
            json!({"threadId": child.0, "timeoutMs": 60_000}),
        )
        .await;
    assert_eq!(waited["taskId"], json!(child.0), "{waited}");
    assert!(waited["note"].is_string(), "{waited}");

    let connection = ConnectionId::Thread(child);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| !client.thread(connection).elicitations().is_empty())
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": child.0}))
        .await;
    assert_eq!(status["status"], json!("waiting"));
    assert_eq!(status["threadStatus"], json!("waiting_for_input"));
    assert_eq!(status["hasPendingQuestion"], json!(true));
    assert_eq!(client.task(child).map(|task| task.delivered), Some(false));
    let elicitation = client
        .thread(connection)
        .elicitations()
        .first()
        .expect("the task asked")
        .clone();
    client
        .ok(Request::RespondToElicitation {
            connection,
            elicitation: elicitation.id,
            action: acp::ElicitationAction::Decline,
        })
        .await;
    client
        .wait_until(|client| {
            // Its end's notice, not the one that woke the parent to its question.
            let ended = format!("Delegated task {} (", child.0);
            client
                .user_messages(parent)
                .iter()
                .any(|message| message.starts_with(&ended))
        })
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": child.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["hasPendingQuestion"], json!(false));
}

/// A thread runs as many tasks at once as the limit allows; the rest wait their turn, in
/// order, and start as others end or the limit rises.
#[tokio::test(flavor = "multi_thread")]
async fn tasks_over_the_subthread_limit_wait_their_turn() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.ok(Request::SetSubthreadLimit(1)).await;

    let running = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "running"}))
            .await,
    );
    let queued = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": "hello", "title": "Later"}),
        )
        .await;
    let later = task_id(&queued);
    assert_eq!(queued["status"], json!("queued"), "{queued}");
    assert_eq!(queued["workState"], json!("waiting_to_start"));
    assert_eq!(queued["title"], json!("Later"));
    let cancelled = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(|client| {
            [later, cancelled]
                .iter()
                .all(|task| client.task(*task).is_some_and(|task| task.queued.is_some()))
        })
        .await;

    // Work sent to a queued task goes after its own prompt, once it starts.
    let sent = client
        .tool(
            parent,
            "task_send",
            json!({"taskId": later.0, "message": "next"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("queued"), "{sent}");

    // A queued task cancelled never starts.
    let cancel = client
        .tool(parent, "task_cancel", json!({"taskId": cancelled.0}))
        .await;
    assert_eq!(cancel["status"], json!("cancel_requested"));
    let status = client
        .tool(parent, "task_status", json!({"taskId": cancelled.0}))
        .await;
    assert_eq!(status["status"], json!("cancelled"));
    assert_eq!(
        client.task(cancelled).map(|task| task.queued.is_none()),
        Some(true)
    );

    // A higher limit starts the next.
    client.ok(Request::SetSubthreadLimit(2)).await;
    task_notice(&mut client, parent, later).await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": later.0}))
        .await;
    assert_eq!(status["status"], json!("completed"));
    assert_eq!(status["summary"], json!("Echo: next"));
    let connection = ConnectionId::Thread(later);
    client.subscribe_thread(connection).await;
    assert_eq!(
        client.user_messages(later),
        vec!["hello".to_string(), "next".to_string()]
    );
    assert_eq!(
        client.task(running).map(|task| task.outcome.is_none()),
        Some(true)
    );
    client
        .tool(parent, "task_cancel", json!({"taskId": running.0}))
        .await;
}

/// The agent's own subagents (Claude Agent's) work in subthreads, which show what the agent
/// sends in their sessions and end with their reports. The agent hears of their ends itself.
#[tokio::test(flavor = "multi_thread")]
async fn agents_own_subagents_work_in_subthreads() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(parent);
    client.wait_until_ready(parent).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagents"),
        })
        .await;
    let subagents_of = |client: &TestClient, parent: ThreadId| -> Vec<projects::Thread> {
        client
            .projects
            .as_ref()
            .map(|projects| {
                projects
                    .threads
                    .iter()
                    .filter(|thread| {
                        thread
                            .task
                            .as_ref()
                            .is_some_and(|task| task.parent == parent)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    };
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread) == "Both subagents are done."
                && subagents_of(client, parent).len() == 2
                && subagents_of(client, parent)
                    .iter()
                    .all(|thread| thread.task.as_ref().is_some_and(|task| task.delivered))
        })
        .await;
    let subagents = subagents_of(&client, parent);
    let expected = [
        (
            "Find where the login view is drawn",
            "Find the code that draws the login view in a thread.",
            vec![
                "Search for \"render_centered\"",
                "Read crates/app/src/agent_login.rs",
                "Read crates/app/src/agent_view.rs",
            ],
            "The thread's login is drawn by `AgentLogin::render_centered` in \
             `crates/app/src/agent_login.rs`.",
        ),
        (
            "Find how Add Account logs in",
            "Find how the Add Account dialog logs an account in.",
            vec![
                "Search for \"LoginLayout::Dialog\"",
                "Read crates/app/src/settings_page.rs",
            ],
            "Add Account shows the same login in `LoginLayout::Dialog`.",
        ),
    ];
    let mut subagent_entries = Vec::new();
    for (subagent, (name, prompt, steps, report)) in subagents.iter().zip(&expected) {
        assert_eq!(subagent.title.to_string(), *name);
        assert_eq!(subagent.created_by, Some(ThreadCreator::Thread(parent)));
        let task = subagent.task.as_ref().expect("a task");
        assert!(task.is_agents_own());
        assert_eq!(task.prompt, *prompt);
        let outcome = task.outcome.as_ref().expect("ended");
        assert_eq!(outcome.end, projects::TaskEnd::Completed);
        assert_eq!(outcome.summary.as_deref(), Some(*report));

        // Its subthread shows its prompt, its steps and its report.
        let subthread = ConnectionId::Thread(subagent.id);
        client.subscribe_thread(subthread).await;
        let view = client.thread(subthread);
        assert!(!view.is_working());
        assert_eq!(client.user_messages(subagent.id), [*prompt]);
        let done_steps: Vec<&str> = view
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::ToolCall(tool_call)
                    if tool_call.status == acp::ToolCallStatus::Completed =>
                {
                    Some(tool_call.title.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(done_steps, *steps);
        assert_eq!(agent_text(view), *report);
        subagent_entries.push((subthread, view.entries().to_vec()));

        // The agent runs it: it takes no messages.
        let refused = client
            .request(Request::Prompt {
                connection: subthread,
                prompt: PromptPart::text("more"),
            })
            .await;
        assert!(refused.is_err());
    }

    // The parent shows each as a card that opens its subthread, ended with its report.
    let cards: Vec<(
        Option<ThreadId>,
        String,
        acp::ToolCallStatus,
        Vec<String>,
        bool,
    )> = client
        .thread(connection)
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(tool_call) => Some((
                tool_call.subthread,
                tool_call.title.clone(),
                tool_call.status,
                tool_call.text.clone(),
                tool_call.duration.is_some(),
            )),
            _ => None,
        })
        .collect();
    let expected_cards: Vec<_> = subagents
        .iter()
        .zip(&expected)
        .map(|(subagent, (name, _, _, report))| {
            (
                Some(subagent.id),
                name.to_string(),
                acp::ToolCallStatus::Completed,
                vec![report.to_string()],
                true,
            )
        })
        .collect();
    assert_eq!(cards, expected_cards);
    // It isn't told of their ends, and they aren't threads of the project.
    assert_eq!(client.user_messages(parent), ["subagents"]);
    let list = client.tool(parent, "agentz_thread_list", json!({})).await;
    assert_eq!(thread_ids(&list), vec![parent.0]);

    // Subagents running as the server stops end with their agent.
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagents 5"),
        })
        .await;
    client
        .wait_until(|client| subagents_of(client, parent).len() == 4)
        .await;
    let stopped: Vec<ThreadId> = subagents_of(&client, parent)[2..]
        .iter()
        .map(|thread| thread.id)
        .collect();
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client
        .wait_until(|client| {
            stopped.iter().all(|subagent| {
                client
                    .task(*subagent)
                    .is_some_and(|task| task.outcome.is_some())
            })
        })
        .await;
    for subagent in &stopped {
        let task = client.task(*subagent).expect("a task");
        let outcome = task.outcome.as_ref().expect("ended");
        assert_eq!(outcome.end, projects::TaskEnd::Interrupted);
        assert!(task.delivered);
    }
    // Ended subagents' subthreads keep their conversations.
    for (subthread, entries) in subagent_entries {
        client.subscribe_thread(subthread).await;
        assert!(!client.thread(subthread).is_working());
        assert_eq!(client.thread(subthread).entries(), entries.as_slice());
    }
    for subagent in &stopped {
        client
            .subscribe_thread(ConnectionId::Thread(*subagent))
            .await;
        assert!(!client.thread(ConnectionId::Thread(*subagent)).is_working());
    }
    // The parent's cards of the stopped ones show they ended.
    client.subscribe_thread(connection).await;
    let running_cards = client
        .thread(connection)
        .entries()
        .iter()
        .filter(|entry| matches!(entry, Entry::ToolCall(tool_call) if tool_call.is_running()))
        .count();
    assert_eq!(running_cards, 0);
    assert!(
        !client
            .user_messages(parent)
            .iter()
            .any(|message| message.starts_with("Delegated task"))
    );
}

/// Subagents in ACP's subagent sessions work in subthreads too: one sent more work goes on in
/// its own, and one its agent lets agentZ stop stops when its subthread does.
#[tokio::test(flavor = "multi_thread")]
async fn acps_subagent_sessions_work_in_subthreads() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(parent);
    client.wait_until_ready(parent).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagents standard resume"),
        })
        .await;
    let subagents_of = |client: &TestClient| -> Vec<projects::Thread> {
        client
            .projects
            .as_ref()
            .map(|projects| {
                projects
                    .threads
                    .iter()
                    .filter(|thread| {
                        thread
                            .task
                            .as_ref()
                            .is_some_and(|task| task.parent == parent)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    };
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread) == "Both subagents are done."
                && subagents_of(client).len() == 2
                && subagents_of(client).iter().all(|thread| {
                    thread
                        .task
                        .as_ref()
                        .is_some_and(|task| task.delivered && task.outcome.is_some())
                })
        })
        .await;
    let subagents = subagents_of(&client);
    let expected = [
        (
            "Find where the login view is drawn",
            "Find the code that draws the login view in a thread.",
            vec![
                "Find the code that draws the login view in a thread.",
                "Find where it's styled too.",
            ],
            "It's styled in the same file.",
        ),
        (
            "Find how Add Account logs in",
            "Find how the Add Account dialog logs an account in.",
            vec!["Find how the Add Account dialog logs an account in."],
            "Add Account shows the same login in `LoginLayout::Dialog`.",
        ),
    ];
    for (subagent, (name, prompt, messages, report)) in subagents.iter().zip(&expected) {
        assert_eq!(subagent.title.to_string(), *name);
        let task = subagent.task.as_ref().expect("a task");
        assert!(task.is_agents_own());
        assert!(task.stoppable);
        // The second's prompt was streamed in parts.
        assert_eq!(task.prompt, *prompt);
        let outcome = task.outcome.as_ref().expect("ended");
        assert_eq!(outcome.end, projects::TaskEnd::Completed);
        assert_eq!(outcome.summary.as_deref(), Some(*report));
        client
            .subscribe_thread(ConnectionId::Thread(subagent.id))
            .await;
        assert_eq!(client.user_messages(subagent.id), *messages);
    }
    // The one sent more work has a card for each run, and none runs any more.
    let cards: Vec<Option<ThreadId>> = client
        .thread(connection)
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::ToolCall(tool_call) => {
                assert!(!tool_call.is_running());
                Some(tool_call.subthread)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        cards,
        [
            Some(subagents[0].id),
            Some(subagents[1].id),
            Some(subagents[0].id)
        ]
    );

    // Stopping its subthread asks the agent to stop it, and the agent's turn goes on.
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("subagent-stop"),
        })
        .await;
    client
        .wait_until(|client| subagents_of(client).len() == 3)
        .await;
    let stoppable = subagents_of(&client)[2].id;
    assert!(client.task(stoppable).is_some_and(projects::Task::can_stop));
    client
        .ok(Request::Cancel(ConnectionId::Thread(stoppable)))
        .await;
    client
        .wait_until(|client| {
            !client.thread(connection).is_working()
                && client
                    .task(stoppable)
                    .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    let outcome = client
        .task(stoppable)
        .and_then(|task| task.outcome.as_ref())
        .expect("ended");
    assert_eq!(outcome.end, projects::TaskEnd::Cancelled);
    assert!(agent_text(client.thread(connection)).ends_with("The subagent stopped."));
}
/// A parent that delegated tasks waits for them: hearing that one ended doesn't complete it
/// while another runs, and it completes once, after hearing of the last. It's busy from the
/// start until then, through the turns their results start.
#[tokio::test(flavor = "multi_thread")]
async fn a_parent_completes_after_its_last_task() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    let is_waiting = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.waiting_threads.contains(&parent))
    };
    let completed_at =
        move |client: &TestClient| client.project_thread(parent).and_then(|t| t.completed_at);
    let busy_since = move |client: &TestClient| {
        client.projects.as_ref().and_then(|projects| {
            projects
                .busy_since
                .iter()
                .find(|(thread, _)| *thread == parent)
                .map(|(_, since)| *since)
        })
    };

    let blocked = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "permission"}))
            .await,
    );
    let quick = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "hello"}))
            .await,
    );
    client
        .wait_until(move |client| busy_since(client).is_some())
        .await;
    let since = busy_since(&client);
    client
        .wait_until(move |client| {
            client.task(quick).is_some_and(|task| task.delivered)
                && !client.thread(ConnectionId::Thread(parent)).is_working()
                && client
                    .user_messages(parent)
                    .iter()
                    .any(|message| message.contains(&quick.0.to_string()))
        })
        .await;
    assert!(is_waiting(&client));
    assert_eq!(completed_at(&client), None);
    assert_eq!(busy_since(&client), since);
    assert_eq!(busy_since(&client), since);

    let connection = ConnectionId::Thread(blocked);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    let tool_call_id = client.thread(connection).state.permission_requests[0]
        .tool_call_id
        .clone();
    client
        .ok(Request::RespondToPermission {
            connection,
            tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await;
    client
        .wait_until(move |client| {
            client.task(blocked).is_some_and(|task| task.delivered)
                && !client.thread(ConnectionId::Thread(parent)).is_working()
                && !is_waiting(client)
                && completed_at(client).is_some()
                && busy_since(client).is_none()
        })
        .await;
}

/// The app's view of a snapshot, for the questions it asks of one.
struct ProjectStoreSnapshot<'a>(&'a ProjectsSnapshot);

impl ProjectStoreSnapshot<'_> {
    fn is_thread_or_subthread_blocked(&self, thread_id: ThreadId) -> bool {
        projects::ProjectStore::from_snapshot(self.0.clone())
            .is_thread_or_subthread_blocked(thread_id)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tasks_running_when_the_server_stops_end_as_interrupted() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    let child = task_id(
        &client
            .tool(parent, "delegate_task", json!({"task": "slow"}))
            .await,
    );
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let outcome = client
        .task(child)
        .and_then(|task| task.outcome.clone())
        .expect("the task ended");
    assert_eq!(outcome.end, projects::TaskEnd::Interrupted);
    // The parent is told once the server is back.
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    client
        .wait_until(|client| {
            client
                .user_messages(parent)
                .iter()
                .any(|message| message.starts_with("Delegated task"))
        })
        .await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": child.0}))
        .await;
    assert_eq!(status["status"], json!("interrupted"));
}

impl TestClient {
    /// Sends a prompt and waits for the turn, checkpoints included, to end.
    async fn prompt_and_wait(&mut self, thread_id: ThreadId, text: &str) {
        let connection = ConnectionId::Thread(thread_id);
        let before = self.user_messages(thread_id).len();
        self.ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(text),
        })
        .await;
        self.wait_until(|client| {
            client.user_messages(thread_id).len() > before
                && !client.thread(connection).is_working()
        })
        .await;
    }

    async fn thread_diff(&mut self, thread_id: ThreadId, scope: DiffScope) -> ThreadDiff {
        match self.ok(Request::ThreadDiff { thread_id, scope }).await {
            Response::ThreadDiff(diff) => diff,
            response => panic!("unexpected response: {response:?}"),
        }
    }
}

async fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let output = child_process::output(
        tokio::process::Command::new("git")
            .args(args)
            .current_dir(dir),
    )
    .await
    .expect("git runs");
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn diff_files(diff: &ThreadDiff) -> Vec<(&str, FileChange, u32, u32)> {
    diff.files
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                file.change,
                file.additions,
                file.deletions,
            )
        })
        .collect()
}

/// The thread inspector's git requests act on the thread's checkout, and a switch shows the
/// new branch before its answer.
#[tokio::test(flavor = "multi_thread")]
async fn thread_branches_commits_and_diff_against_the_base() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    git(repository, &["config", "commit.gpgsign", "false"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let thread = client.create_thread_in(project_id).await;

    let Response::Branches {
        current,
        base_ref,
        branches,
    } = client.ok(Request::ListBranches { thread_id: thread }).await
    else {
        panic!("expected branches");
    };
    assert_eq!(current.as_deref(), Some("main"));
    // No remote, so the base is the local default branch.
    assert_eq!(base_ref.as_deref(), Some("main"));
    assert_eq!(branches, ["main"]);

    client
        .ok(Request::SwitchBranch {
            thread_id: thread,
            branch: "feature".into(),
            create: true,
        })
        .await;
    let shown_branch = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        let project = projects
            .projects
            .iter()
            .find(|project| project.id == project_id)?;
        projects
            .git_heads
            .iter()
            .find(|(folder, _)| *folder == project.path)
            .map(|(_, head)| head.branch.clone())
    };
    assert_eq!(shown_branch(&client).as_deref(), Some("feature"));
    assert_eq!(
        git(repository, &["branch", "--show-current"]).await.trim(),
        "feature"
    );
    let error = client
        .request(Request::SwitchBranch {
            thread_id: thread,
            branch: "missing".into(),
            create: false,
        })
        .await
        .expect_err("no such branch");
    assert_eq!(error.message, "There's no branch \"missing\".");

    std::fs::write(repository.join("README.md"), "one\ntwo\n").expect("a change");
    std::fs::write(repository.join("new.txt"), "new\n").expect("a file");
    let diff = client.thread_diff(thread, DiffScope::AgainstBase).await;
    assert_eq!(diff.base_ref.as_deref(), Some("main"));
    assert_eq!((diff.added, diff.removed), (2, 0));
    assert_eq!(
        diff_files(&diff),
        [
            ("README.md", FileChange::Modified, 1, 0),
            ("new.txt", FileChange::Added, 1, 0),
        ]
    );

    let Response::GitCommitted { sha, pushed } = client
        .ok(Request::GitCommit {
            thread_id: thread,
            message: "Add a line".into(),
            push: false,
        })
        .await
    else {
        panic!("expected a commit");
    };
    assert!(!pushed);
    assert_eq!(git(repository, &["rev-parse", "HEAD"]).await.trim(), sha);
    // Committed, the changes still count against the base.
    let diff = client.thread_diff(thread, DiffScope::AgainstBase).await;
    assert_eq!((diff.added, diff.removed), (2, 0));
    let error = client
        .request(Request::GitCommit {
            thread_id: thread,
            message: "Again".into(),
            push: false,
        })
        .await
        .expect_err("nothing to commit");
    assert_eq!(
        error.message,
        "Worktree is clean. Make changes before committing."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn turns_are_checkpointed_for_diffs() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;

    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_THREAD_DIFF)
    );
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let diff = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!((diff.status, diff.turns), (DiffStatus::NoTurns, 0));

    client
        .prompt_and_wait(thread, "write src/a.txt hello")
        .await;
    let diff = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!((diff.status.clone(), diff.turns), (DiffStatus::Ready, 1));
    assert_eq!(
        diff_files(&diff),
        vec![("src/a.txt", FileChange::Added, 1, 0)]
    );

    client.prompt_and_wait(thread, "write README.md two").await;
    let latest = client.thread_diff(thread, DiffScope::LatestTurn).await;
    assert_eq!(latest.turns, 2);
    assert_eq!(
        diff_files(&latest),
        vec![("README.md", FileChange::Modified, 1, 1)]
    );
    let all = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!(
        diff_files(&all),
        vec![
            ("README.md", FileChange::Modified, 1, 1),
            ("src/a.txt", FileChange::Added, 1, 0),
        ]
    );
    // The user's branch has no new commits.
    assert_eq!(
        git(repository, &["rev-list", "--count", "HEAD"])
            .await
            .trim(),
        "1"
    );

    // One earlier turn, and the turns there are to pick from.
    let first = client.thread_diff(thread, DiffScope::Turn(1)).await;
    assert_eq!(
        diff_files(&first),
        vec![("src/a.txt", FileChange::Added, 1, 0)]
    );
    let numbers: Vec<u32> = first
        .finished_turns
        .iter()
        .map(|turn| turn.number)
        .collect();
    assert_eq!(numbers, [1, 2]);

    // t3code's working tree: everything uncommitted, untracked files too, as it is now.
    std::fs::write(repository.join("notes.txt"), "todo\n").expect("a file");
    let working_tree = client.thread_diff(thread, DiffScope::WorkingTree).await;
    assert_eq!(
        diff_files(&working_tree),
        vec![
            ("README.md", FileChange::Modified, 1, 1),
            ("notes.txt", FileChange::Added, 1, 0),
            ("src/a.txt", FileChange::Added, 1, 0),
        ]
    );
    assert!(matches!(
        working_tree.restore,
        RestoreAvailability::Unavailable(_)
    ));
    std::fs::remove_file(repository.join("notes.txt")).expect("removed");

    // t3code's branch changes: on main there's no base to compare with.
    let branch = client.thread_diff(thread, DiffScope::Branch).await;
    assert_eq!((branch.base_ref.clone(), branch.files.len()), (None, 0));

    // Agents read diffs too.
    let files = client
        .tool(
            thread,
            "agentz_thread_diff",
            json!({"scope": "latest_turn", "format": "files"}),
        )
        .await;
    assert_eq!(files["status"], json!("ready"));
    assert_eq!(files["files"][0]["path"], json!("README.md"));
    assert_eq!(files["files"][0]["change"], json!("modified"));
    assert!(files.get("patch").is_none());
    let patch = client
        .tool(thread, "agentz_thread_diff", json!({"threadId": thread.0}))
        .await;
    let text = patch["patch"].as_str().unwrap_or_default();
    assert!(text.contains("+two") && text.contains("+hello"), "{text}");

    // A folder outside git has no checkpoints.
    let plain = tempfile::tempdir().expect("temp dir");
    let plain_project = client.add_project(plain.path()).await;
    let plain_thread = client.create_thread_in(plain_project).await;
    client.wait_until_ready(plain_thread).await;
    client.prompt_and_wait(plain_thread, "write a.txt hi").await;
    let diff = client.thread_diff(plain_thread, DiffScope::All).await;
    assert_eq!(diff.status, DiffStatus::NotRepository);

    // Deleting the thread removes its checkpoints.
    assert!(
        !git(repository, &["for-each-ref", "refs/agentz/"])
            .await
            .is_empty()
    );
    client.ok(Request::DeleteThread(thread)).await;
    tokio::time::timeout(TIMEOUT, async {
        while !git(repository, &["for-each-ref", "refs/agentz/"])
            .await
            .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the checkpoints are removed");
}

async fn wait_for_file(path: &std::path::Path) {
    tokio::time::timeout(TIMEOUT, async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{} never appeared", path.display()));
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_work_in_worktrees_and_pastures() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;

    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_WORKSPACES)
    );
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(repository).await;
    let Response::ProjectGit(project_git) = client.ok(Request::ProjectGit(project_id)).await else {
        panic!("expected the project's git");
    };
    assert!(project_git.is_repository);
    assert_eq!(project_git.branch.as_deref(), Some("main"));
    let branch_names: Vec<&str> = project_git
        .branches
        .iter()
        .map(|branch| branch.name.as_str())
        .collect();
    assert_eq!(branch_names, vec!["main"]);
    assert_eq!(project_git.mark(&project_git.branches[0]), Some("current"));

    // A new thread in a new worktree works there once its first message makes it, and its
    // turns are checkpointed there.
    let Response::ThreadCreated(thread) = client
        .ok(Request::CreateThread {
            project_id,
            agent_id: AgentId::new("mock"),
            workspace: WorkspaceChoice::New {
                kind: WorkspaceKind::Worktree,
                base: None,
                branch: Some("feature".into()),
            },
            account: Default::default(),
        })
        .await
    else {
        panic!("expected a thread");
    };
    let draft = client.project_thread(thread).expect("the draft");
    assert_eq!(
        draft.workspace, None,
        "a draft works in the project's folder"
    );
    assert_eq!(
        draft.planned_workspace.as_ref().map(|plan| plan.kind),
        Some(WorkspaceKind::Worktree)
    );
    client.wait_until_ready(thread).await;
    client.prompt_and_wait(thread, "write a.txt hi").await;
    let worktree = client
        .project_thread(thread)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a workspace");
    assert!(worktree.ends_with("feature"), "{}", worktree.display());
    assert_eq!(client.user_messages(thread), vec!["write a.txt hi"]);
    assert!(
        client
            .thread(ConnectionId::Thread(thread))
            .workspace_setup()
            .is_none()
    );
    assert!(worktree.join("a.txt").exists());
    assert!(!repository.join("a.txt").exists());
    let diff = client.thread_diff(thread, DiffScope::All).await;
    assert_eq!(diff_files(&diff), vec![("a.txt", FileChange::Added, 1, 0)]);

    // Alone in its worktree, the thread can put its files back.
    assert_eq!(diff.restore, RestoreAvailability::Available);
    client.prompt_and_wait(thread, "write c.txt bye").await;
    let Response::ThreadDiff(restored) = client
        .ok(Request::RestoreCheckpoint {
            thread_id: thread,
            scope: DiffScope::LatestTurn,
        })
        .await
    else {
        panic!("expected the diff after restoring");
    };
    assert!(!worktree.join("c.txt").exists());
    assert!(worktree.join("a.txt").exists());
    assert_eq!(restored.turns, 1);
    assert_eq!(
        diff_files(&restored),
        vec![("a.txt", FileChange::Added, 1, 0)]
    );

    let status = client
        .tool(thread, "agentz_workspace_status", json!({}))
        .await;
    assert_eq!(status["kind"], json!("worktree"));
    assert_eq!(status["branch"], json!("feature"));
    assert_eq!(status["baseRef"], json!("main"));
    let list = client
        .tool(thread, "agentz_workspace_list", json!({}))
        .await;
    assert_eq!(list["workspaces"][0]["threadIds"], json!([thread.0]));
    let feature = list["branches"]
        .as_array()
        .and_then(|branches| branches.iter().find(|branch| branch["name"] == "feature"))
        .expect("the worktree's branch is listed");
    assert_eq!(feature["checkouts"][0]["kind"], json!("worktree"));

    // A delegated task works where its parent does unless told otherwise; this one gets a
    // worktree of its own, made before the call is answered.
    let delegated = client
        .tool(
            thread,
            "delegate_task",
            json!({"task": "write b.txt hi", "workspaceStrategy": {"type": "worktree", "branch": "task"}}),
        )
        .await;
    let task = ThreadId(delegated["taskId"].as_u64().expect("a task id"));
    let task_folder = client
        .project_thread(task)
        .and_then(|thread| thread.workspace.clone())
        .expect("the task works in a workspace");
    assert!(task_folder.ends_with("task"), "{}", task_folder.display());
    wait_for_file(&task_folder.join("b.txt")).await;
    // A launched thread can join an existing worktree.
    let launched = client
        .tool(
            thread,
            "agentz_thread_launch",
            json!({"workspaceStrategy": {"type": "existing", "path": worktree}}),
        )
        .await;
    let launched = ThreadId(launched["threadId"].as_u64().expect("a thread id"));
    assert_eq!(
        client
            .project_thread(launched)
            .and_then(|thread| thread.workspace.clone()),
        Some(worktree.clone())
    );
    // Sharing it, neither may restore.
    let shared = client.thread_diff(thread, DiffScope::All).await;
    assert!(matches!(
        shared.restore,
        RestoreAvailability::Unavailable(_)
    ));
    assert!(
        client
            .request(Request::RestoreCheckpoint {
                thread_id: thread,
                scope: DiffScope::All,
            })
            .await
            .is_err()
    );

    // The task's end is told to its parent in a turn of the parent's, in the worktree.
    let notice = format!("Delegated task {} (", task.0);
    client
        .wait_until(|client| {
            client
                .user_messages(thread)
                .iter()
                .any(|message| message.starts_with(&notice))
                && client
                    .projects
                    .as_ref()
                    .is_some_and(|projects| projects.working_threads.is_empty())
        })
        .await;

    // Removing asks first when work would be lost.
    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: worktree.clone(),
            force: false,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert!(matches!(removal, WorkspaceRemoval::NeedsConfirmation(_)));
    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: worktree.clone(),
            force: true,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!worktree.exists());
    assert!(
        client.projects.as_ref().expect("projects").projects[0]
            .workspaces
            .iter()
            .all(|workspace| workspace.path != worktree)
    );

    // Any linked worktree goes too, one the project never made (herdr's Delete worktree
    // checkout), keeping its branch.
    let outside = tempfile::tempdir().expect("tempdir");
    let linked = outside.path().join("linked");
    git(
        &repository,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            &linked.to_string_lossy(),
        ],
    )
    .await;
    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: linked.clone(),
            force: false,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!linked.exists());
    assert!(
        git(&repository, &["branch", "--list", "linked"])
            .await
            .contains("linked")
    );

    // A thread in the checkout hands itself off, and its continuation runs in the new folder.
    let root_thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(root_thread).await;
    let handoff = client
        .tool(
            root_thread,
            "agentz_workspace_handoff",
            json!({"type": "worktree", "branch": "moved", "continuationPrompt": "write c.txt hi"}),
        )
        .await;
    let moved = PathBuf::from(handoff["workspacePath"].as_str().expect("a path"));
    wait_for_file(&moved.join("c.txt")).await;
    assert!(!repository.join("c.txt").exists());
    let again = client
        .call_tool(
            ToolCaller::Thread(root_thread),
            "agentz_workspace_handoff",
            json!({"type": "worktree"}),
        )
        .await;
    assert_eq!(again.value["code"], json!("already_in_workspace"));

    // A worktree made with no thread, for a terminal, is one of the project's for later threads.
    let Response::WorkspaceCreated(empty) = client
        .ok(Request::CreateWorkspace {
            folder: repository.to_path_buf(),
            kind: WorkspaceKind::Worktree,
            base: None,
            branch: Some("shell".into()),
        })
        .await
    else {
        panic!("expected the workspace's folder");
    };
    assert!(empty.ends_with("shell"), "{}", empty.display());
    assert!(empty.join("README.md").exists());
    assert!(matches!(
        client
            .ok(Request::CreateTerminalThread {
                project_id,
                command: TerminalCommand::default(),
                workspace: WorkspaceChoice::Existing(empty.clone()),
            })
            .await,
        Response::ThreadCreated(_)
    ));
    assert!(
        client
            .request(Request::CreateWorkspace {
                folder: repository.to_path_buf(),
                kind: WorkspaceKind::Worktree,
                base: None,
                branch: Some("shell".into()),
            })
            .await
            .is_err()
    );
    // Asked from inside a worktree, the checkouts are the repository's, with that branch.
    let Response::RepositoryCheckouts(checkouts) =
        client.ok(Request::RepositoryCheckouts(empty.clone())).await
    else {
        panic!("expected the repository's checkouts");
    };
    assert_eq!(checkouts.git.branch.as_deref(), Some("shell"));
    assert_eq!(checkouts.checkouts[0].kind, None);
    assert!(
        checkouts.checkouts.iter().any(
            |checkout| checkout.path == empty && checkout.kind == Some(WorkspaceKind::Worktree)
        )
    );

    // A repository that's no project gets worktrees too, starting from its own branch.
    let other = tempfile::tempdir().expect("a folder");
    let other = std::fs::canonicalize(other.path()).expect("a resolved path");
    git(&other, &["init", "-q", "-b", "trunk"]).await;
    git(&other, &["config", "user.name", "Test"]).await;
    git(&other, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(other.join("README.md"), "other\n").expect("a file");
    git(&other, &["add", "."]).await;
    git(&other, &["commit", "-q", "-m", "first"]).await;
    let Response::WorkspaceCreated(loose) = client
        .ok(Request::CreateWorkspace {
            folder: other.clone(),
            kind: WorkspaceKind::Worktree,
            base: None,
            branch: Some("loose".into()),
        })
        .await
    else {
        panic!("expected the workspace's folder");
    };
    assert!(loose.join("README.md").exists());
    let Response::RepositoryCheckouts(checkouts) =
        client.ok(Request::RepositoryCheckouts(other.clone())).await
    else {
        panic!("expected the repository's checkouts");
    };
    let branches: Vec<_> = checkouts
        .checkouts
        .iter()
        .map(|checkout| checkout.branch.as_deref())
        .collect();
    assert_eq!(branches, vec![Some("trunk"), Some("loose")]);

    if cfg!(target_os = "macos") {
        let Response::ThreadCreated(pasture_thread) = client
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: WorkspaceChoice::New {
                    kind: WorkspaceKind::Pasture,
                    base: None,
                    branch: Some("grazing".into()),
                },
                account: Default::default(),
            })
            .await
        else {
            panic!("expected a thread");
        };
        // Made as its first message is sent, as the worktree was.
        client.wait_until_ready(pasture_thread).await;
        client.prompt_and_wait(pasture_thread, "hello").await;
        let pasture = client
            .project_thread(pasture_thread)
            .and_then(|thread| thread.workspace.clone())
            .expect("the thread works in a pasture");
        assert!(pasture.join("README.md").exists());
        let brought = client
            .tool(pasture_thread, "agentz_workspace_bring_back", json!({}))
            .await;
        assert!(
            brought["message"]
                .as_str()
                .is_some_and(|message| message.contains("grazing")),
            "{brought}"
        );
        assert!(
            git(repository, &["branch", "--list", "grazing"])
                .await
                .contains("grazing")
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_started_in_panes_work_in_any_folder() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = std::fs::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["init", "-q", "-b", "main"]).await;
    git(&repository, &["config", "user.name", "Test"]).await;
    git(&repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::create_dir_all(repository.join("src")).expect("a folder");
    std::fs::write(repository.join("src/main.rs"), "fn main() {}\n").expect("a file");
    git(&repository, &["add", "."]).await;
    git(&repository, &["commit", "-q", "-m", "first"]).await;

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(&repository).await;
    let create = |folder: PathBuf, workspace| Request::CreateWorkspacesThread {
        folder,
        agent_id: AgentId::new("mock"),
        workspace,
        account: Default::default(),
    };
    let new_worktree = || WorkspaceChoice::New {
        kind: WorkspaceKind::Worktree,
        base: None,
        branch: None,
    };

    // It works in the folder it was started in, inside a project but not one of its threads.
    let src = repository.join("src");
    let Response::ThreadCreated(in_src) = client
        .ok(create(src.clone(), WorkspaceChoice::Checkout))
        .await
    else {
        panic!("expected a thread");
    };
    let thread = client.project_thread(in_src).expect("the thread");
    assert_eq!(thread.project_id, ProjectId::WORKSPACES);
    assert_eq!(thread.workspace.as_ref(), Some(&src));
    client.wait_until_ready(in_src).await;
    client.prompt_and_wait(in_src, "write a.txt hi").await;
    assert!(src.join("a.txt").exists());
    let capabilities = client
        .tool(in_src, "orchestrator_capabilities", json!({}))
        .await;
    assert_eq!(capabilities["projectId"], Value::Null);
    assert_eq!(capabilities["projectPath"], json!(src));

    // Or in a new worktree of the folder's repository, which is the project's, made with its
    // first message.
    let Response::ThreadCreated(in_worktree) = client.ok(create(src.clone(), new_worktree())).await
    else {
        panic!("expected a thread");
    };
    let draft = client.project_thread(in_worktree).expect("the draft");
    assert_eq!(draft.workspace.as_ref(), Some(&src));
    assert!(draft.planned_workspace.is_some());
    client.wait_until_ready(in_worktree).await;
    client.prompt_and_wait(in_worktree, "hello").await;
    let thread = client.project_thread(in_worktree).expect("the thread");
    let worktree = thread.workspace.clone().expect("a worktree");
    assert_ne!(worktree, src);
    assert_eq!(thread.started_in.as_ref(), Some(&src));
    assert!(worktree.join("src/main.rs").exists());
    let project = |client: &TestClient| {
        client
            .projects
            .as_ref()
            .and_then(|projects| projects.projects.iter().find(|p| p.id == project_id))
            .cloned()
            .expect("the project")
    };
    assert!(
        project(&client)
            .workspaces
            .iter()
            .any(|workspace| workspace.path == worktree)
    );

    // Moved to the Agents list, it's a thread of the project its folder is in, still there.
    client.ok(Request::MoveToAgents(in_src)).await;
    let thread = client.project_thread(in_src).expect("the thread");
    assert_eq!(thread.project_id, project_id);
    assert_eq!(thread.workspace.as_ref(), Some(&src));
    assert!(client.request(Request::MoveToAgents(in_src)).await.is_err());

    // Outside every project, moving it adds its folder as a project.
    let docs = tempfile::tempdir().expect("a folder");
    let docs = std::fs::canonicalize(docs.path()).expect("a resolved path");
    let Response::ThreadCreated(in_docs) = client
        .ok(create(docs.clone(), WorkspaceChoice::Checkout))
        .await
    else {
        panic!("expected a thread");
    };
    assert!(
        client
            .request(create(docs.clone(), new_worktree()))
            .await
            .is_err(),
        "a folder outside git has no worktrees"
    );
    client.wait_until_ready(in_docs).await;
    client.prompt_and_wait(in_docs, "hello").await;
    client.ok(Request::MoveToAgents(in_docs)).await;
    let projects = client.projects.clone().expect("projects");
    let docs_project = projects
        .projects
        .iter()
        .find(|project| project.path == docs)
        .expect("the folder is a project");
    let thread = client.project_thread(in_docs).expect("the thread");
    assert_eq!(thread.project_id, docs_project.id);
    assert_eq!(thread.workspace, None);

    assert!(!projects.workspaces_expanded);
    client.ok(Request::ToggleWorkspacesExpanded).await;
    assert!(
        client
            .projects
            .as_ref()
            .is_some_and(|p| p.workspaces_expanded)
    );
}

impl TestClient {
    async fn subscribe_terminal(&mut self, key: TerminalKey) {
        match self.ok(Request::SubscribeTerminal(key.clone())).await {
            Response::TerminalFrame(frame) => {
                assert!(frame.full);
                self.terminals.insert(key, frame);
            }
            response => panic!("unexpected response: {response:?}"),
        }
    }

    async fn type_into(&mut self, key: &TerminalKey, text: &str) {
        self.ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::Bytes(text.as_bytes().to_vec()),
        })
        .await;
    }

    fn screen(&self, key: &TerminalKey) -> String {
        self.terminals
            .get(key)
            .map(TerminalFrame::text)
            .unwrap_or_default()
    }

    /// Reads frames until the terminal's screen contains `text`.
    async fn wait_for_screen(&mut self, key: &TerminalKey, text: &str) {
        let waited = tokio::time::timeout(TIMEOUT, async {
            while !self.screen(key).contains(text) {
                match self.next_message().await {
                    ServerMessage::Event(event) => self.apply(event),
                    message => panic!("unexpected message: {message:?}"),
                }
            }
        })
        .await;
        if waited.is_err() {
            panic!(
                "timed out waiting for {text:?}; the screen is:\n{}",
                self.screen(key)
            );
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_threads_show_where_they_are_and_what_runs() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand { command: None },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let snapshot = |client: &TestClient| client.projects.clone().expect("projects");
    let last_activity = move |client: &TestClient| {
        snapshot(client)
            .threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .and_then(|thread| thread.last_activity_at)
    };
    let command = move |client: &TestClient| {
        snapshot(client)
            .terminal_commands
            .iter()
            .find(|(id, _)| *id == thread_id)
            .map(|(_, command)| command.clone())
    };
    let created_activity = last_activity(&client);
    assert!(created_activity.is_some());

    // The shell's output counts as the thread's activity.
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    client
        .wait_until(move |client| last_activity(client) > created_activity)
        .await;
    assert_eq!(command(&client), None);

    // A shell is named after the folder it's in, and follows `cd`.
    let title = move |client: &TestClient| {
        snapshot(client)
            .threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .map(|thread| thread.title.clone())
    };
    let project_name = server
        .project_dir
        .path()
        .canonicalize()
        .expect("project folder")
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    client
        .wait_until(move |client| title(client).as_deref() == Some(project_name.as_str()))
        .await;
    // A repository of its own, so its branch shows the shell follows the folder.
    let inner = server.project_dir.path().join("inner");
    std::fs::create_dir(&inner).expect("folder");
    crate::git::git(
        &inner,
        &["init", "--quiet", "--initial-branch", "elsewhere"],
        &[],
    )
    .await
    .expect("git");
    client.type_into(&key, "cd inner\n").await;
    client
        .wait_until(move |client| title(client).as_deref() == Some("inner"))
        .await;
    let folder = move |client: &TestClient| {
        snapshot(client)
            .terminal_folders
            .iter()
            .find(|(id, _)| *id == thread_id)
            .map(|(_, folder)| folder.clone())
    };
    client
        .wait_until(move |client| {
            folder(client).is_some_and(|folder| {
                folder.path.ends_with("inner")
                    && folder.is_repository
                    && folder.branch.as_deref() == Some("elsewhere")
            })
        })
        .await;

    // A program in front of the shell is running there, until it ends.
    client.type_into(&key, "sleep 30\n").await;
    client
        .wait_until(move |client| command(client).as_deref() == Some("sleep"))
        .await;
    client.type_into(&key, "\x03").await;
    client
        .wait_until(move |client| command(client).is_none())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn terminal_threads_stream_their_screens_to_watchers() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_TERMINALS)
    );
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand {
                command: Some("printf 'ready in %s\\n' \"$PWD\"; PS1='$ ' exec /bin/sh".into()),
            },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let thread = client
        .projects
        .as_ref()
        .and_then(|projects| {
            projects
                .threads
                .iter()
                .find(|thread| thread.id == thread_id)
        })
        .expect("the thread")
        .clone();
    assert_eq!(thread.agent_id, None);
    assert!(thread.terminal.is_some());

    // The terminal started with the thread, so its first output is already on the screen.
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    let folder = std::fs::canonicalize(server.project_dir.path()).expect("canonical path");
    client
        .wait_for_screen(&key, &format!("ready in {}", folder.display()))
        .await;
    client.type_into(&key, "echo sum=$((40 + 2))\n").await;
    client.wait_for_screen(&key, "sum=42").await;

    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::Resize {
                columns: 50,
                screen_lines: 12,
                cell_width: 8,
                cell_height: 16,
            },
        })
        .await;
    client.type_into(&key, "stty size\n").await;
    client.wait_for_screen(&key, "12 50").await;
    assert_eq!(client.terminals[&key].columns, 50);

    // A second client starts from a full frame of the same screen.
    let mut watcher = server.connect().await;
    watcher.subscribe_terminal(key.clone()).await;
    assert!(watcher.screen(&key).contains("sum=42"));

    client.type_into(&key, "echo selected-word\n").await;
    client.wait_for_screen(&key, "\nselected-word").await;
    let row = client.terminals[&key]
        .lines
        .iter()
        .find(|(_, line)| line.text() == "selected-word")
        .map(|(row, _)| *row)
        .expect("the output row");
    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::Select(Some(TerminalSelectionUpdate {
                point: TerminalPoint {
                    line: row as i32,
                    column: 3,
                },
                right_half: false,
                start: Some(TerminalSelectionKind::Semantic),
            })),
        })
        .await;
    assert_eq!(
        client.ok(Request::TerminalSelectionText(key.clone())).await,
        Response::Message("selected-word".into())
    );

    // Finding sees the command and its output. A capital letter makes case count.
    let find = |query: &str| Request::FindInTerminal {
        terminal: key.clone(),
        query: query.to_string(),
    };
    let found = match client.ok(find("Selected-")).await {
        Response::TerminalMatches(found) => found,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(found.total, 0);
    let found = match client.ok(find("selected-")).await {
        Response::TerminalMatches(found) => found,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(found.total, 2);
    let output = found.matches[1];
    assert_eq!(
        (output.start, output.end),
        (
            TerminalPoint {
                line: row as i32,
                column: 0
            },
            TerminalPoint {
                line: row as i32,
                column: 8
            }
        )
    );
    // Showing a match selects it.
    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::ShowMatch(output),
        })
        .await;
    assert_eq!(
        client.ok(Request::TerminalSelectionText(key.clone())).await,
        Response::Message("selected-".into())
    );

    // Clearing keeps only the prompt's line.
    client
        .ok(Request::TerminalInput {
            terminal: key.clone(),
            input: TerminalInput::Clear,
        })
        .await;
    client
        .wait_until(|client| !client.screen(&key).contains("selected-word"))
        .await;
    assert_eq!(client.screen(&key).trim(), "$");

    // The drawer under a thread is a shell in the thread's folder.
    let drawer = TerminalKey::Drawer(thread_id);
    client.subscribe_terminal(drawer.clone()).await;
    client.type_into(&drawer, "echo in-$PWD\n").await;
    client
        .wait_for_screen(&drawer, &format!("in-{}", folder.display()))
        .await;
    client.ok(Request::CloseTerminal(drawer.clone())).await;
    client
        .wait_until(|client| !client.terminals.contains_key(&drawer))
        .await;

    // Exiting leaves the screen, marked; restarting runs the command again.
    client.type_into(&key, "exit 7\n").await;
    client
        .wait_until(|client| {
            client.terminals[&key]
                .exited
                .as_ref()
                .is_some_and(|exit| exit.code == Some(7))
        })
        .await;
    client.ok(Request::RestartTerminal(key.clone())).await;
    client
        .wait_until(|client| client.terminals[&key].exited.is_none())
        .await;
    client.wait_for_screen(&key, "ready in").await;

    // Deleting the thread closes its terminal for everyone watching.
    client.ok(Request::DeleteThread(thread_id)).await;
    client
        .wait_until(|client| !client.terminals.contains_key(&key))
        .await;
    watcher
        .wait_until(|watcher| !watcher.terminals.contains_key(&key))
        .await;
    assert!(
        client
            .request(Request::SubscribeTerminal(key.clone()))
            .await
            .is_err()
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_threads_show_their_agents_state() {
    let Some(server) = TestServer::start() else {
        return;
    };
    // Named like an agent CLI, so the thread's foreground process reads as Codex. It sets
    // the terminal's title to each line it reads, as Codex shows its state in the title.
    let bin = tempfile::tempdir().expect("temp dir");
    let codex = bin.path().join("codex");
    std::fs::write(
        &codex,
        "#!/bin/sh\necho codex ready\nwhile read line; do printf '\\033]0;%s\\007' \"$line\"; done\n",
    )
    .expect("script");
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand {
                command: Some(codex.display().to_string()),
            },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "codex ready").await;

    let snapshot = |client: &TestClient| client.projects.clone().expect("projects");
    let is_working =
        move |client: &TestClient| snapshot(client).working_threads.contains(&thread_id);
    let is_blocked =
        move |client: &TestClient| snapshot(client).blocked_threads.contains(&thread_id);
    let completed_at = move |client: &TestClient| {
        snapshot(client)
            .threads
            .iter()
            .find(|thread| thread.id == thread_id)
            .and_then(|thread| thread.completed_at)
    };

    // After the agent's startup grace, its title spinner says it's working.
    let terminal_agent = move |client: &TestClient| {
        snapshot(client)
            .terminal_agents
            .iter()
            .find(|(id, _)| *id == thread_id)
            .map(|(_, agent)| agent.clone())
    };
    client.type_into(&key, "⠋ project\n").await;
    client.wait_until(is_working).await;
    assert!(!is_blocked(&client));
    // Running an agent CLI makes it a thread rather than a shell.
    assert_eq!(terminal_agent(&client).as_deref(), Some("Codex"));

    client.type_into(&key, "Action Required\n").await;
    client.wait_until(is_blocked).await;
    assert!(is_working(&client));

    client.type_into(&key, "project\n").await;
    client.wait_until(move |client| !is_working(client)).await;
    assert!(!is_blocked(&client));
    let first_completion = completed_at(&client).expect("a completion");

    // Exiting while working completes the thread too.
    client.type_into(&key, "⠙ project\n").await;
    client.wait_until(is_working).await;
    client.type_into(&key, "\x04").await;
    client.wait_until(move |client| !is_working(client)).await;
    assert!(completed_at(&client).expect("a completion") > first_completion);
    // With the agent gone, it's a shell again.
    client
        .wait_until(move |client| terminal_agent(client).is_none())
        .await;
}

/// An agent CLI in a terminal thread gets checkpoints as an ACP agent's turns do, with its
/// turns read from the screen.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_agents_turns_are_checkpointed() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let repository = server.project_dir.path();
    git(repository, &["init", "-q", "-b", "main"]).await;
    git(repository, &["config", "user.name", "Test"]).await;
    git(repository, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(repository.join("README.md"), "one\n").expect("a file");
    git(repository, &["add", "."]).await;
    git(repository, &["commit", "-q", "-m", "first"]).await;
    // Codex shows its state in the terminal's title; "write <file>" edits as a turn would.
    let bin = tempfile::tempdir().expect("temp dir");
    let codex = bin.path().join("codex");
    std::fs::write(
        &codex,
        "#!/bin/sh\necho codex ready\nwhile read line; do case \"$line\" in \
         write\\ *) echo hello > \"${line#write }\" ;; \
         *) printf '\\033]0;%s\\007' \"$line\" ;; esac; done\n",
    )
    .expect("script");
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(repository).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand {
                command: Some(codex.display().to_string()),
            },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "codex ready").await;
    let is_working = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.working_threads.contains(&thread_id))
    };

    // The baseline is taken once the agent is seen.
    client
        .wait_until(move |client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects
                    .terminal_agents
                    .iter()
                    .any(|(id, _)| *id == thread_id)
            })
        })
        .await;
    client.type_into(&key, "⠋ project\n").await;
    client.wait_until(is_working).await;
    client.type_into(&key, "write a.txt\n").await;
    client.type_into(&key, "project\n").await;
    // Done only once the turn's checkpoint is there.
    client.wait_until(move |client| !is_working(client)).await;
    let diff = client.thread_diff(thread_id, DiffScope::All).await;
    assert_eq!((diff.status.clone(), diff.turns), (DiffStatus::Ready, 1));
    assert_eq!(diff_files(&diff), vec![("a.txt", FileChange::Added, 1, 0)]);

    client.type_into(&key, "⠙ project\n").await;
    client.wait_until(is_working).await;
    client.type_into(&key, "write README.md\n").await;
    client.type_into(&key, "project\n").await;
    client.wait_until(move |client| !is_working(client)).await;
    let latest = client.thread_diff(thread_id, DiffScope::LatestTurn).await;
    assert_eq!(latest.turns, 2);
    assert_eq!(
        diff_files(&latest),
        vec![("README.md", FileChange::Modified, 1, 1)]
    );
}

/// Zed's mentions: a file goes as its contents and another thread as its conversation, and the
/// user's message shows them as links.
#[tokio::test(flavor = "multi_thread")]
async fn mentions_go_to_the_agent() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let notes = server.project_dir.path().join("notes.md");
    std::fs::write(&notes, "remember the milk").expect("a file");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let earlier = client.create_thread_in(project_id).await;
    client.wait_until_ready(earlier).await;
    client.prompt_and_wait(earlier, "hello there").await;

    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let connection = ConnectionId::Thread(thread);
    client
        .ok(Request::Prompt {
            connection,
            prompt: vec![
                PromptPart::Text("look at ".into()),
                PromptPart::Path(notes.clone()),
                PromptPart::Text(" and ".into()),
                PromptPart::Thread(earlier),
            ],
        })
        .await;
    let file_uri = format!("file://{}", notes.display());
    let thread_uri = format!("agentz://thread/{}", earlier.0);
    let expected = format!("[with {file_uri}, {thread_uri}]");
    client
        .wait_until(|client| {
            let view = client.thread(connection);
            !view.is_working() && agent_text(view).contains(&expected)
        })
        .await;
    assert_eq!(
        client.user_messages(thread),
        [format!(
            "look at [@notes.md]({file_uri}) and [@hello there]({thread_uri})"
        )]
    );

    // The files @ can mention are the folder's.
    let Response::Files(listing) = client.ok(Request::ListFiles(thread)).await else {
        panic!("expected the thread's files");
    };
    assert!(listing.entries.iter().any(|entry| entry.path == "notes.md"));
}

/// A chat works in a folder of its own, made with its first message and removed with the
/// chat. Its agent reads every project's threads, and starts or changes none.
#[tokio::test(flavor = "multi_thread")]
async fn chats_work_in_their_own_folder_and_read_every_project() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    client.prompt_and_wait(thread, "hello there").await;

    let chat = client.create_thread_in(ProjectId::CHATS).await;
    client.wait_until_ready(chat).await;
    assert!(
        client
            .project_thread(chat)
            .is_some_and(|chat| chat.is_chat() && chat.workspace.is_none())
    );
    client.prompt_and_wait(chat, "What is a Pin?").await;
    let folder = client
        .project_thread(chat)
        .and_then(|chat| chat.workspace.clone())
        .expect("the chat's folder");
    assert_eq!(
        folder.parent(),
        Some(server.data_dir.path().join("chats").as_path())
    );
    let name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(
        name.ends_with(&format!("-what-is-a-pin-{}", chat.0)),
        "{name}"
    );
    assert!(folder.is_dir());
    client
        .wait_until(|client| {
            agent_text(client.thread(ConnectionId::Thread(chat))).contains("What is a Pin?")
        })
        .await;

    let list = client.tool(chat, "agentz_thread_list", json!({})).await;
    let listed: Vec<(u64, String)> = list["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|thread| {
            (
                thread["threadId"].as_u64().unwrap_or_default(),
                thread["projectName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    let project_name = server
        .project_dir
        .path()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert_eq!(listed, [(thread.0, project_name)], "projects' threads only");
    let read = client
        .tool(chat, "agentz_thread_read", json!({"threadId": thread.0}))
        .await;
    assert_eq!(read["items"][0]["text"], json!("hello there"));
    let denied = client
        .tool_failure(
            ToolCaller::Thread(chat),
            "agentz_thread_send",
            json!({"threadId": thread.0, "message": "hi"}),
        )
        .await;
    assert_eq!(denied, "capability_denied");
    let hidden = client
        .tool_failure(
            ToolCaller::Thread(thread),
            "agentz_thread_read",
            json!({"threadId": chat.0}),
        )
        .await;
    assert_eq!(
        hidden, "thread_not_found",
        "a project's thread can't read a chat"
    );

    // A message on another machine mentions a thread here with the conversation read here.
    let Response::Conversation { title, text } = client.ok(Request::MentionedThread(thread)).await
    else {
        panic!("expected the thread's conversation");
    };
    assert_eq!(title, "hello there");
    assert!(text.contains("hello there"), "{text}");

    client.ok(Request::ArchiveThread(chat)).await;
    client
        .wait_until(|client| {
            client
                .project_thread(chat)
                .is_some_and(|chat| chat.archived_at.is_some())
        })
        .await;
    assert!(folder.is_dir(), "an archived chat keeps its folder");
    client.ok(Request::DeleteThread(chat)).await;
    tokio::time::timeout(TIMEOUT, async {
        while folder.exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the chat's folder is removed with it");
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_run_commands_in_server_terminals() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("terminal printf 'built %s\\n' \"$PAGER-$GIT_PAGER\"; exit 4"),
        })
        .await;
    client
        .wait_until(|client| agent_text(client.thread(connection)).starts_with("Terminal"))
        .await;
    assert_eq!(
        agent_text(client.thread(connection)),
        "Terminal 4: built -cat"
    );

    // The tool call names its terminal, which the user can still open after the agent
    // released it.
    let terminal_id = client
        .thread(connection)
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) => tool_call.terminals.first().cloned(),
            _ => None,
        })
        .expect("a tool call with a terminal");
    let key = TerminalKey::Agent {
        thread_id,
        terminal_id,
    };
    client.subscribe_terminal(key.clone()).await;
    assert!(client.screen(&key).contains("built -cat"));
    assert_eq!(
        client.terminals[&key]
            .exited
            .as_ref()
            .and_then(|exit| exit.code),
        Some(4)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_drive_terminals_through_tools() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;

    // A terminal thread the agent starts, which the user sees in the project.
    let started = client
        .tool(thread_id, "agentz_terminal_start", json!({}))
        .await;
    assert_eq!(started["kind"], "terminal_thread");
    assert_eq!(started["status"], "running");
    let terminal = ThreadId(started["threadId"].as_u64().expect("a thread id"));
    client
        .wait_until(|client| {
            client
                .project_thread(terminal)
                .is_some_and(|thread| thread.terminal.is_some())
        })
        .await;

    client
        .tool(
            thread_id,
            "agentz_terminal_send",
            json!({"threadId": terminal.0, "text": "echo sum-$((40+2))", "submit": true}),
        )
        .await;
    let waited = client
        .tool(
            thread_id,
            "agentz_terminal_wait",
            json!({"threadId": terminal.0, "match": "sum-42", "timeoutMs": 10_000}),
        )
        .await;
    assert_eq!(waited["matched"], true, "{waited}");
    let read = client
        .tool(
            thread_id,
            "agentz_terminal_read",
            json!({"threadId": terminal.0, "source": "visible"}),
        )
        .await;
    assert!(
        read["text"]
            .as_str()
            .is_some_and(|text| text.contains("sum-42"))
    );

    assert_eq!(
        client
            .tool_failure(
                ToolCaller::Thread(thread_id),
                "agentz_terminal_send",
                json!({"threadId": terminal.0, "keys": ["hyper-x"]}),
            )
            .await,
        "invalid_request"
    );

    // Keys end the shell; a wait without a match returns once it has exited.
    client
        .tool(
            thread_id,
            "agentz_terminal_send",
            json!({"threadId": terminal.0, "text": "exit 3", "keys": ["enter"]}),
        )
        .await;
    let waited = client
        .tool(
            thread_id,
            "agentz_terminal_wait",
            json!({"threadId": terminal.0, "timeoutMs": 10_000}),
        )
        .await;
    assert_eq!(waited["status"], "exited", "{waited}");
    assert_eq!(waited["exitCode"], 3);
    assert_eq!(
        client
            .tool_failure(
                ToolCaller::Thread(thread_id),
                "agentz_terminal_send",
                json!({"threadId": terminal.0, "keys": ["enter"]}),
            )
            .await,
        "terminal_exited"
    );

    // Without a thread id, an agent thread's own drawer.
    client
        .tool(
            thread_id,
            "agentz_terminal_send",
            json!({"text": "echo drawer-ok", "submit": true}),
        )
        .await;
    let waited = client
        .tool(
            thread_id,
            "agentz_terminal_wait",
            json!({"match": "drawer-ok\n", "timeoutMs": 10_000}),
        )
        .await;
    assert_eq!(waited["kind"], "drawer");
    assert_eq!(waited["matched"], true, "{waited}");

    let listed = client
        .tool(thread_id, "agentz_terminal_list", json!({}))
        .await;
    let kinds: Vec<&str> = listed["terminals"]
        .as_array()
        .expect("terminals")
        .iter()
        .filter_map(|terminal| terminal["kind"].as_str())
        .collect();
    assert_eq!(kinds, ["drawer", "terminal_thread"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_run_one_off_commands() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let mut run = async |arguments: Value| {
        client
            .tool(thread_id, "agentz_command_run", arguments)
            .await
    };

    // In the thread's folder, with stdout and stderr in the order they were written.
    let ran = run(json!({"command": "pwd -P; echo oops >&2; echo done; exit 3"})).await;
    let folder = std::fs::canonicalize(server.project_dir.path()).expect("the project's folder");
    assert_eq!(
        ran["output"],
        json!(format!("{}\noops\ndone\n", folder.display()))
    );
    assert_eq!(ran["exitCode"], json!(3));
    assert_eq!(ran["signal"], json!(null));
    assert_eq!(ran["timedOut"], json!(false));
    assert_eq!(ran["outputTruncated"], json!(false));
    let elsewhere = tempfile::tempdir().expect("a folder");
    let ran = run(json!({"command": "pwd -P", "folder": elsewhere.path()})).await;
    let elsewhere_canonical = std::fs::canonicalize(elsewhere.path()).expect("the folder");
    assert_eq!(
        ran["output"],
        json!(format!("{}\n", elsewhere_canonical.display()))
    );

    // Once time is up, it's stopped along with what it started.
    let ran = run(json!({"command": "sleep 30 & echo $!; wait", "timeoutMs": 500})).await;
    assert_eq!(ran["timedOut"], json!(true), "{ran}");
    assert_eq!(ran["exitCode"], json!(null));
    assert_eq!(ran["signal"], json!("SIGKILL"));
    let sleeping: libc::pid_t = ran["output"]
        .as_str()
        .and_then(|output| output.trim().parse().ok())
        .expect("the background command's pid");
    // SAFETY: signal 0 only checks the process exists.
    let is_alive = move || unsafe { libc::kill(sleeping, 0) == 0 };
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_alive() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!is_alive());

    // What it leaves running doesn't hold the call up.
    let started = Instant::now();
    let ran = run(json!({"command": "(sleep 5; echo late) & echo left"})).await;
    assert_eq!(ran["output"], json!("left\n"));
    assert_eq!(ran["exitCode"], json!(0));
    assert!(started.elapsed() < Duration::from_secs(4));

    // A long output keeps its end.
    let ran = run(json!({"command": "yes 0123456789 | head -n 20000; echo end"})).await;
    assert_eq!(ran["outputTruncated"], json!(true));
    let output = ran["output"].as_str().expect("the output");
    assert!(output.ends_with("0123456789\nend\n"), "{output}");
    assert!(output.len() <= 50_000);

    for arguments in [
        json!({}),
        json!({"command": " "}),
        json!({"command": "true", "folder": "/no/such/folder"}),
        json!({"command": "true", "folder": "relative"}),
    ] {
        assert_eq!(
            client
                .tool_failure(
                    ToolCaller::Thread(thread_id),
                    "agentz_command_run",
                    arguments
                )
                .await,
            "invalid_request"
        );
    }
}

impl TestClient {
    async fn space_pane(&mut self, request: SpaceRequest) -> PaneLocation {
        match self.ok(Request::Spaces(request)).await {
            Response::SpacePane(location) => location,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    fn space_snapshot(&self) -> SpacesSnapshot {
        self.events
            .iter()
            .rev()
            .find_map(|event| match event {
                Event::Spaces(spaces) => Some(spaces.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }
}

fn shell_in(folder: &std::path::Path) -> PaneContent {
    PaneContent::Terminal(PaneTerminal {
        folder: folder.to_path_buf(),
        command: None,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn spaces_are_saved_restored_and_streamed() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = std::fs::canonicalize(server.project_dir.path()).expect("canonical path");
    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_SPACES)
    );
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&folder).await;
    let thread_id = client.create_thread_in(project_id).await;

    // A space opens with one terminal pane in its folder.
    let first = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: Some(project_id),
            content: shell_in(std::path::Path::new("")),
        })
        .await;
    let key = TerminalKey::Pane(first.pane);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "echo in-$PWD\n").await;
    client
        .wait_for_screen(&key, &format!("in-{}", folder.display()))
        .await;

    // Split right with a shell, and down with the thread.
    let second = client
        .space_pane(SpaceRequest::SplitPane {
            pane: first.pane,
            direction: Direction::Horizontal,
            content: shell_in(&folder),
        })
        .await;
    let third = client
        .space_pane(SpaceRequest::SplitPane {
            pane: second.pane,
            direction: Direction::Vertical,
            content: PaneContent::Thread(thread_id),
        })
        .await;
    assert_eq!((second.tab, third.tab), (first.tab, first.tab));
    client
        .ok(Request::Spaces(SpaceRequest::SetSplitRatio {
            tab: first.tab,
            path: vec![],
            ratio: 0.25,
        }))
        .await;
    client
        .ok(Request::Spaces(SpaceRequest::RenameSpace {
            space: first.space,
            name: Some("Work".into()),
        }))
        .await;
    let tab = client
        .space_pane(SpaceRequest::CreateTab {
            space: first.space,
            content: shell_in(&folder),
        })
        .await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .space(first.space)
                .is_some_and(|space| space.tabs.len() == 2 && space.name.is_some())
        })
        .await;
    let spaces = client.space_snapshot();
    let (space, tab_one) = spaces.tab(first.tab).expect("the tab");
    assert_eq!(space.label(), "Work");
    assert_eq!(tab_one.panes.len(), 3);
    assert!(matches!(
        tab_one.root,
        Node::Split { direction: Direction::Horizontal, ratio, .. } if (ratio - 0.25).abs() < 1e-6
    ));

    // A pane whose shell exits closes, as in herdr.
    let second_key = TerminalKey::Pane(second.pane);
    client.subscribe_terminal(second_key.clone()).await;
    client.type_into(&second_key, "exit\n").await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .tab(first.tab)
                .is_some_and(|(_, tab)| tab.pane(second.pane).is_none())
        })
        .await;
    assert!(!client.terminals.contains_key(&second_key));

    // Closing the tab's last pane closes the tab.
    client
        .ok(Request::Spaces(SpaceRequest::ClosePane(tab.pane)))
        .await;
    client
        .wait_until(|client| client.space_snapshot().tab(tab.tab).is_none())
        .await;

    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    // After a restart, the layout is back, terminal panes as new shells in their folders,
    // and thread panes on their threads.
    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let (space, tab) = session.spaces.tab(first.tab).expect("the tab is back");
    assert_eq!(space.name.as_deref(), Some("Work"));
    assert_eq!(space.tabs.len(), 1);
    assert_eq!(tab.panes.len(), 2);
    assert_eq!(
        tab.pane(third.pane).map(|pane| &pane.content),
        Some(&PaneContent::Thread(thread_id))
    );
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "echo back-in-$PWD\n").await;
    client
        .wait_for_screen(&key, &format!("back-in-{}", folder.display()))
        .await;

    // Deleting the thread closes its pane; closing the space ends its terminals.
    client.ok(Request::DeleteThread(thread_id)).await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .tab(first.tab)
                .is_some_and(|(_, tab)| tab.panes.len() == 1)
        })
        .await;
    client
        .ok(Request::Spaces(SpaceRequest::CloseSpace(first.space)))
        .await;
    client
        .wait_until(|client| !client.terminals.contains_key(&key))
        .await;
    assert!(client.space_snapshot().spaces.is_empty());
}

/// A saved layout opens as a tab of its splits in the workspace's folder, running its
/// commands; what runs in a pane is read back as a command line to save.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn a_layout_opens_as_a_tab_running_its_commands() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = std::fs::canonicalize(server.project_dir.path()).expect("canonical path");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let first = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: None,
            content: shell_in(&folder),
        })
        .await;
    let pane = |command: Option<&str>| {
        Box::new(LayoutNode::Pane {
            command: command.map(str::to_string),
        })
    };
    let layout = LayoutNode::Split {
        direction: Direction::Horizontal,
        ratio: 0.7,
        first: pane(Some("echo from-$PWD; sleep 30")),
        second: Box::new(LayoutNode::Split {
            direction: Direction::Vertical,
            ratio: 0.5,
            first: pane(None),
            second: pane(Some(" ")),
        }),
    };
    let location = client
        .space_pane(SpaceRequest::CreateTabFromLayout {
            space: first.space,
            layout,
        })
        .await;
    assert_eq!(location.space, first.space);
    client
        .wait_until(|client| client.space_snapshot().tab(location.tab).is_some())
        .await;
    let spaces = client.space_snapshot();
    let (_, tab) = spaces.tab(location.tab).expect("the tab");
    assert_eq!(tab.root.first_pane(), location.pane);
    assert!(matches!(
        tab.root,
        Node::Split { direction: Direction::Horizontal, ratio, .. } if (ratio - 0.7).abs() < 1e-6
    ));
    let commands: Vec<Option<String>> = tab
        .panes
        .iter()
        .map(|pane| match &pane.content {
            PaneContent::Terminal(terminal) => {
                assert_eq!(terminal.folder, folder);
                terminal.command.clone()
            }
            content => panic!("unexpected content: {content:?}"),
        })
        .collect();
    assert_eq!(
        commands,
        [Some("echo from-$PWD; sleep 30".to_string()), None, None]
    );
    let key = TerminalKey::Pane(location.pane);
    client.subscribe_terminal(key.clone()).await;
    client
        .wait_for_screen(&key, &format!("from-{}", folder.display()))
        .await;

    let shell = tab.panes[1].id;
    let shell_key = TerminalKey::Pane(shell);
    client.subscribe_terminal(shell_key.clone()).await;
    client.type_into(&shell_key, "cat - 'a b'\n").await;
    client
        .wait_until(|client| {
            client
                .space_snapshot()
                .pane(shell)
                .is_some_and(|(_, _, pane)| pane.command_line.as_deref() == Some("cat - 'a b'"))
        })
        .await;
}

/// A workspace is named after the folder most of its tabs are in, and describes that folder.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn a_space_follows_the_folder_most_tabs_are_in() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = std::fs::canonicalize(server.project_dir.path()).expect("canonical path");
    let inner = folder.join("inner");
    std::fs::create_dir(&inner).expect("an inner folder");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let first = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: folder.clone(),
            project_id: None,
            content: shell_in(&folder),
        })
        .await;
    let current = move |client: &TestClient| {
        client
            .space_snapshot()
            .space(first.space)
            .and_then(|space| space.current.clone())
    };
    client
        .wait_until(|client| current(client).is_some_and(|current| current.path == folder))
        .await;

    // The only tab moved, so the workspace did.
    let key = TerminalKey::Pane(first.pane);
    client.subscribe_terminal(key.clone()).await;
    client.type_into(&key, "cd inner\n").await;
    client
        .wait_until(|client| current(client).is_some_and(|current| current.path == inner))
        .await;
    assert_eq!(
        client
            .space_snapshot()
            .space(first.space)
            .expect("the space")
            .label(),
        "inner"
    );

    // Two more tabs in the original folder outvote it.
    for _ in 0..2 {
        client
            .space_pane(SpaceRequest::CreateTab {
                space: first.space,
                content: shell_in(&folder),
            })
            .await;
    }
    client
        .wait_until(|client| current(client).is_some_and(|current| current.path == folder))
        .await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn agents_started_from_a_panes_shell_are_found() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let bin = tempfile::tempdir().expect("temp dir");
    let codex = bin.path().join("codex");
    std::fs::write(
        &codex,
        "#!/bin/sh\necho codex ready\nwhile read line; do :; done\n",
    )
    .expect("script");
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");

    // A shell pane, as the user opens one, with the agent typed at its prompt. On macOS the
    // pane's own process is `login`, which can't be inspected.
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let location = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: server.project_dir.path().to_path_buf(),
            project_id: None,
            content: PaneContent::Terminal(PaneTerminal {
                folder: server.project_dir.path().to_path_buf(),
                command: None,
            }),
        })
        .await;
    let key = TerminalKey::Pane(location.pane);
    client.subscribe_terminal(key.clone()).await;
    let agent = move |client: &TestClient| {
        client
            .space_snapshot()
            .pane(location.pane)
            .and_then(|(_, _, pane)| pane.agent.clone())
    };
    client
        .type_into(&key, &format!("{}\n", codex.display()))
        .await;
    client.wait_for_screen(&key, "codex ready").await;
    client.wait_until(|client| agent(client).is_some()).await;
    assert_eq!(agent(&client).expect("an agent").name, "Codex");

    // Back at the shell, the agent is gone.
    client.type_into(&key, "\x04").await;
    client.wait_until(|client| agent(client).is_none()).await;
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test(flavor = "multi_thread")]
async fn terminal_panes_show_their_agents() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let bin = tempfile::tempdir().expect("temp dir");
    let codex = bin.path().join("codex");
    std::fs::write(
        &codex,
        "#!/bin/sh\necho codex ready\nwhile read line; do printf '\\033]0;%s\\007' \"$line\"; done\n",
    )
    .expect("script");
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755))
        .expect("permissions");

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let location = client
        .space_pane(SpaceRequest::CreateSpace {
            folder: server.project_dir.path().to_path_buf(),
            project_id: None,
            content: PaneContent::Terminal(PaneTerminal {
                folder: server.project_dir.path().to_path_buf(),
                command: Some(codex.display().to_string()),
            }),
        })
        .await;
    let key = TerminalKey::Pane(location.pane);
    client.subscribe_terminal(key.clone()).await;
    client.wait_for_screen(&key, "codex ready").await;
    let agent = move |client: &TestClient| {
        client
            .space_snapshot()
            .pane(location.pane)
            .and_then(|(_, _, pane)| pane.agent.clone())
    };
    client.type_into(&key, "⠋ project\n").await;
    client
        .wait_until(|client| {
            agent(client).is_some_and(|agent| agent.state == PaneAgentState::Working)
        })
        .await;
    assert_eq!(agent(&client).expect("an agent").name, "Codex");
    client.type_into(&key, "project\n").await;
    client
        .wait_until(|client| agent(client).is_some_and(|agent| agent.state == PaneAgentState::Idle))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_machine_icon_is_chosen_and_kept() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_MACHINE_ICON)
    );
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    assert_eq!(session.machine_icon.chosen, None);

    client
        .ok(Request::SetMachineIcon(Some(MachineKind::MacStudio)))
        .await;
    client
        .wait_until(|client| {
            client.events.iter().any(|event| {
                matches!(event, Event::MachineIcon(icon) if icon.kind() == MachineKind::MacStudio)
            })
        })
        .await;

    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);
    let Some(server) = TestServer::start_with(server.data_dir, server.project_dir) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected the session");
    };
    assert_eq!(session.machine_icon.chosen, Some(MachineKind::MacStudio));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_terminal_thread_ends_everything_it_started() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = match client
        .ok(Request::CreateTerminalThread {
            project_id,
            command: TerminalCommand { command: None },
            workspace: Default::default(),
        })
        .await
    {
        Response::ThreadCreated(thread_id) => thread_id,
        response => panic!("unexpected response: {response:?}"),
    };
    let key = TerminalKey::Thread(thread_id);
    client.subscribe_terminal(key.clone()).await;
    // Ignores the hangup the closing terminal sends.
    client
        .type_into(&key, "nohup sleep 300 >/dev/null 2>&1 & echo started=$!\n")
        .await;
    client.wait_for_screen(&key, "started=").await;
    let screen = client.screen(&key);
    let pid: libc::pid_t = screen
        .split("started=")
        .filter_map(|rest| {
            rest.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .ok()
        })
        .last()
        .expect("the pid");
    // SAFETY: signal 0 only checks the process exists.
    let is_alive = move || unsafe { libc::kill(pid, 0) == 0 };
    assert!(is_alive());

    client.ok(Request::DeleteThread(thread_id)).await;
    let ended = tokio::time::timeout(TIMEOUT, async {
        while is_alive() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(ended.is_ok(), "process {pid} outlived its terminal");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drawer_holds_several_terminals() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let drawer_terminals = |response: Response| match response {
        Response::DrawerTerminals(numbers) => numbers,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(
        drawer_terminals(client.ok(Request::DrawerTerminals(thread_id)).await),
        Vec::<u32>::new()
    );

    // Terminal 1 is the drawer's own; split and new terminals are numbered after it.
    for number in [1, 2, 3] {
        let key = TerminalKey::drawer(thread_id, number);
        client.subscribe_terminal(key.clone()).await;
        client
            .type_into(&key, &format!("echo terminal-{number}\n"))
            .await;
        client
            .wait_for_screen(&key, &format!("terminal-{number}"))
            .await;
    }
    assert_eq!(
        drawer_terminals(client.ok(Request::DrawerTerminals(thread_id)).await),
        vec![1, 2, 3]
    );

    // What runs in front of a drawer terminal's shell is reported, for the hidden drawer's
    // indicator.
    let running = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .map(|projects| projects.drawer_commands.clone())
            .unwrap_or_default()
    };
    let third = TerminalKey::drawer(thread_id, 3);
    client.type_into(&third, "sleep 30\n").await;
    client
        .wait_until(move |client| running(client) == vec![(thread_id, 3, "sleep".to_string())])
        .await;
    client.type_into(&third, "\x03").await;
    client
        .wait_until(move |client| running(client).is_empty())
        .await;

    client
        .ok(Request::CloseTerminal(TerminalKey::drawer(thread_id, 2)))
        .await;
    assert_eq!(
        drawer_terminals(client.ok(Request::DrawerTerminals(thread_id)).await),
        vec![1, 3]
    );
}

impl TestClient {
    /// Starts a "permission" turn, which waits for its answer.
    async fn start_waiting_turn(&mut self, thread_id: ThreadId) {
        let connection = ConnectionId::Thread(thread_id);
        self.ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("permission"),
        })
        .await;
        self.wait_until(|client| {
            !client
                .thread(connection)
                .state
                .permission_requests
                .is_empty()
        })
        .await;
    }

    async fn queue(&mut self, thread_id: ThreadId, text: &str) {
        self.ok(Request::QueueMessage {
            connection: ConnectionId::Thread(thread_id),
            prompt: PromptPart::text(text),
        })
        .await;
    }

    fn queued_texts(&self, thread_id: ThreadId) -> Vec<String> {
        self.thread(ConnectionId::Thread(thread_id))
            .state
            .queued_messages
            .iter()
            .map(|message| {
                message
                    .prompt
                    .iter()
                    .map(|part| match part {
                        PromptPart::Text(text) => text.as_str(),
                        _ => "",
                    })
                    .collect()
            })
            .collect()
    }

    async fn answer_permission(&mut self, thread_id: ThreadId) {
        let connection = ConnectionId::Thread(thread_id);
        let request = self
            .thread(connection)
            .state
            .permission_requests
            .first()
            .expect("a permission request")
            .clone();
        self.ok(Request::RespondToPermission {
            connection,
            tool_call_id: request.tool_call_id,
            option_id: acp::PermissionOptionId::new("allow"),
        })
        .await;
    }
}

/// Zed's queue, kept by the server: what's queued while the agent works waits there for the
/// app to come back, and for the server to come back, and goes once the turn ends.
#[tokio::test(flavor = "multi_thread")]
async fn queued_messages_outlive_the_app_and_the_server() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    // The new server's agent loads the session.
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "first").await;
    client.queue(thread_id, "second").await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["first", "second"])
        .await;
    drop(client);

    // The app comes back to the same queue.
    let mut client = server.connect().await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    assert_eq!(client.queued_texts(thread_id), ["first", "second"]);
    let first = client
        .thread(ConnectionId::Thread(thread_id))
        .state
        .queued_messages[0]
        .id;
    client
        .ok(Request::RemoveQueuedMessage {
            connection: ConnectionId::Thread(thread_id),
            id: first,
        })
        .await;
    client
        .wait_until(|client| client.queued_texts(thread_id) == ["second"])
        .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    // So does a new server, which sends it once the thread's agent is back.
    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    client
        .wait_until(|client| {
            client.queued_texts(thread_id).is_empty()
                && agent_text(client.thread(ConnectionId::Thread(thread_id)))
                    .contains("Echo: second")
        })
        .await;
}

/// A thread's conversation outlives the server in its transcript, though the agent replays
/// only its end, and goes with the thread.
#[tokio::test(flavor = "multi_thread")]
async fn conversations_outlive_the_server() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello there"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello there"
        })
        .await;
    let entries = client.thread(connection).entries.clone();
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);
    let transcript = server
        .data_dir
        .path()
        .join("transcripts")
        .join(format!("{}.json", thread_id.0));
    assert!(transcript.exists());
    let updates: Vec<Value> =
        serde_json::from_slice(&std::fs::read(&history).expect("the agent's history"))
            .expect("updates");
    let end = &updates[updates.len() - 1..];
    std::fs::write(&history, serde_json::to_vec(end).expect("encodes")).expect("written");

    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.subscribe_thread(connection).await;
    assert_eq!(client.thread(connection).entries, entries);
    client
        .wait_until(|client| client.thread(connection).status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(
        client.thread(connection).session_restore(),
        Some(agentz_protocol::thread::SessionRestore::Loaded)
    );
    assert_eq!(client.thread(connection).entries, entries);

    client.ok(Request::DeleteThread(thread_id)).await;
    assert!(!transcript.exists());
}

/// A thread whose session doesn't load on the account the agent is logged in to now (another
/// login made in a terminal) doesn't go on without its conversation: its messages, its queue
/// and other agents' messages wait for the user, who resends with the conversation.
#[tokio::test(flavor = "multi_thread")]
async fn threads_that_lost_their_conversation_wait_for_the_user() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    let history = history_dir.path().join("history.json");
    command.args.push(history.to_string_lossy().into_owned());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let home = data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(&home).expect("the account's home");
    let email = home.join("email");
    std::fs::write(&email, "a@example.com").expect("written");
    let login = |email: &str| projects::LoginIdentity {
        kind: "account".into(),
        key: Some(email.into()),
    };
    let Some(server) = TestServer::start_with_agent(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command.clone(),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .and_then(|thread| thread.session_login.clone())
                == Some(login("a@example.com"))
        })
        .await;
    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    std::fs::write(&email, "b@example.com").expect("written");
    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.status() == &ConnectionStatus::Ready
                && thread.lost_history() == Some(LostHistory::AccountChanged)
        })
        .await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("go on"),
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(connection).failed_message() == Some(FailedMessage::LostHistory)
        })
        .await;
    client.queue(thread_id, "later").await;

    let other = client.create_thread_in(project_id).await;
    let code = client
        .tool_failure(
            ToolCaller::Thread(other),
            "agentz_thread_send",
            json!({"threadId": thread_id.0, "message": "are you there?"}),
        )
        .await;
    assert_eq!(code, "thread_not_sendable");
    assert_eq!(client.queued_texts(thread_id), ["later"]);
    assert_eq!(agent_text(client.thread(connection)), "Echo: hello");

    // Resend with Context: the new session is told the conversation before the message.
    client.ok(Request::RetryMessage(connection)).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && agent_text(thread) == "Echo: helloEcho: go on [with agentz://handoff]Echo: later"
        })
        .await;
    let thread = client.thread(connection);
    assert_eq!(thread.lost_history(), None);
    assert_eq!(thread.failed_message(), None);
    assert!(thread.pending_handoffs().is_empty());
    client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .and_then(|thread| thread.session_login.clone())
                == Some(login("b@example.com"))
        })
        .await;
}

/// Steering, for an agent that can't take a message into its turn: the message goes first and
/// the turn ends at the next step, here at once, as its only step waits for an answer.
#[tokio::test(flavor = "multi_thread")]
async fn steering_a_queued_message_ends_the_turn_for_it() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "later").await;
    client.queue(thread_id, "now").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 2)
        .await;
    let now = client.thread(connection).state.queued_messages[1].id;
    client
        .ok(Request::SteerQueuedMessage {
            connection,
            id: now,
        })
        .await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["permission", "now", "later"]
                && !client.thread(connection).is_working()
        })
        .await;
    assert!(client.queued_texts(thread_id).is_empty());
    assert!(!client.thread(connection).state.steering_queued);
}

/// A server with a parent thread in a "permission" turn, which waits for its answer: its agent
/// (on ACP v1) takes messages only between turns.
async fn parent_in_a_waiting_turn(
    command: AgentCommand,
) -> Option<(TestServer, TestClient, ThreadId)> {
    let server = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    )?;
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;
    client.start_waiting_turn(parent).await;
    Some((server, client, parent))
}

/// Delegates `task` and waits for it to end, and for its notice to reach the parent's thread,
/// where it waits for the turn to end, as the agent refused it.
async fn delegate_and_end(client: &mut TestClient, parent: ThreadId, task: &str) -> ThreadId {
    let delegated = client
        .tool(
            parent,
            "delegate_task",
            json!({"task": task, "title": "Helper"}),
        )
        .await;
    let helper = task_id(&delegated);
    client
        .wait_until(|client| {
            client
                .task(helper)
                .is_some_and(|task| task.outcome.is_some())
        })
        .await;
    // Nothing shows it: the notice goes once the task's changes are read, then is refused.
    tokio::time::sleep(Duration::from_millis(500)).await;
    helper
}

/// A task's result that its parent's agent didn't take into its turn waits for the turn to
/// end, and isn't counted as told until the agent has it: a server that stops meanwhile tells
/// the parent once it's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_tasks_result_waiting_for_its_parents_turn_is_told_after_a_restart() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    let history_dir = tempfile::tempdir().expect("temp dir");
    command.args.push(
        history_dir
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned(),
    );
    let Some((server, mut client, parent)) = parent_in_a_waiting_turn(command.clone()).await else {
        return;
    };
    let helper = delegate_and_end(&mut client, parent, "hello").await;
    let told = tokio::time::timeout(
        Duration::from_millis(500),
        client.wait_until(|client| client.task(helper).is_some_and(|task| task.delivered)),
    )
    .await;
    assert!(told.is_err(), "the result waits for the turn to end");
    assert_eq!(client.user_messages(parent), ["permission"]);

    client.ok(Request::Shutdown).await;
    tokio::time::timeout(TIMEOUT, server.handle.stopped())
        .await
        .expect("the server stops");
    drop(client);

    let Some(server) = TestServer::start_with_agent(server.data_dir, server.project_dir, command)
    else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client.subscribe_thread(ConnectionId::Thread(parent)).await;
    let notice = task_notice(&mut client, parent, helper).await;
    assert!(notice.ends_with("Echo: hello"), "{notice}");
    client
        .wait_until(|client| client.task(helper).is_some_and(|task| task.delivered))
        .await;
}

/// A result the parent reads with task_status while it waits for the turn to end isn't told
/// again: that would cost the parent a turn for what it knows.
#[tokio::test(flavor = "multi_thread")]
async fn a_result_read_while_it_waits_for_the_turn_is_not_told_again() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some((_server, mut client, parent)) = parent_in_a_waiting_turn(command).await else {
        return;
    };
    let connection = ConnectionId::Thread(parent);
    let helper = delegate_and_end(&mut client, parent, "hello").await;
    let status = client
        .tool(parent, "task_status", json!({"taskId": helper.0}))
        .await;
    assert_eq!(status["summary"], json!("Echo: hello"));

    client.answer_permission(parent).await;
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!client.thread(connection).is_working());
    assert_eq!(client.user_messages(parent), ["permission"]);
    assert!(client.task(helper).is_some_and(|task| task.delivered));
}

/// More work for a task whose result waits for its parent's turn to end replaces that result:
/// the parent is told only of the new end.
#[tokio::test(flavor = "multi_thread")]
async fn more_work_for_a_task_replaces_its_result_waiting_for_the_turn() {
    let Some(command) = mock_agent() else {
        return;
    };
    let Some((_server, mut client, parent)) = parent_in_a_waiting_turn(command).await else {
        return;
    };
    let connection = ConnectionId::Thread(parent);
    let helper = delegate_and_end(&mut client, parent, "hello").await;
    client
        .tool(
            parent,
            "task_send",
            json!({"taskId": helper.0, "message": "again"}),
        )
        .await;
    client
        .wait_until(|client| {
            client.task(helper).is_some_and(|task| {
                task.outcome
                    .as_ref()
                    .is_some_and(|outcome| outcome.summary.as_deref() == Some("Echo: again"))
            })
        })
        .await;

    client.answer_permission(parent).await;
    let notice = task_notice(&mut client, parent, helper).await;
    assert!(notice.ends_with("Echo: again"), "{notice}");
    client
        .wait_until(|client| !client.thread(connection).is_working())
        .await;
    assert_eq!(
        client.user_messages(parent),
        ["permission", notice.as_str()]
    );
    assert!(client.task(helper).is_some_and(|task| task.delivered));
}

/// A command an agent on ACP v2 leaves running doesn't hold its thread, until the agent says
/// with `agentz_background_wait` that it waits for it: the thread is then waiting, not done,
/// until the command ends (here, stopped from the thread).
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_waits_for_the_background_command_its_agent_waits_for() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    let is_waiting = move |client: &TestClient| {
        client
            .projects
            .as_ref()
            .is_some_and(|projects| projects.waiting_threads.contains(&thread_id))
    };
    let completed_at = move |client: &TestClient| {
        client
            .project_thread(thread_id)
            .and_then(|t| t.completed_at)
    };

    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("background-task 60 server"),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working()
                && !thread.state.background_tasks.is_empty()
                && completed_at(client).is_some()
        })
        .await;
    assert!(!is_waiting(&client));

    let missing = client
        .call_tool(
            ToolCaller::Thread(thread_id),
            "agentz_background_wait",
            json!({"taskIds": ["task-9"]}),
        )
        .await;
    assert!(missing.is_error);
    assert_eq!(missing.value["code"], "task_not_found");
    let marked = client
        .tool(
            thread_id,
            "agentz_background_wait",
            json!({"taskIds": ["task-1"]}),
        )
        .await;
    assert_eq!(marked["matched"], json!(["npm run dev"]));
    client.wait_until(move |client| is_waiting(client)).await;
    assert!(client.thread(connection).state.background_tasks[0].awaited);

    let tool_call_id = client.thread(connection).state.background_tasks[0]
        .tool_call_id
        .clone()
        .expect("its tool call");
    client
        .ok(Request::CancelToolCall {
            connection,
            tool_call_id,
        })
        .await;
    client
        .wait_until(move |client| {
            client.thread(connection).state.background_tasks.is_empty()
                && !is_waiting(client)
                && completed_at(client).is_some()
        })
        .await;
}

/// A steered message the agent doesn't take in yet shows as steering, out of the queue, until
/// it shows in the thread: on ACP v2 it's a prompt the agent takes in once the turn ends, as
/// the mock does, as Claude Agent does.
#[tokio::test(flavor = "multi_thread")]
async fn a_steered_message_shows_as_steering_until_it_goes() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client.start_waiting_turn(thread_id).await;
    client.queue(thread_id, "later").await;
    client
        .wait_until(|client| client.queued_texts(thread_id).len() == 1)
        .await;
    let id = client.thread(connection).state.queued_messages[0].id;
    client
        .ok(Request::SteerQueuedMessage { connection, id })
        .await;
    // Out of the queue at once, and shown as steering in the same change.
    let state = &client.thread(connection).state;
    assert!(state.queued_messages.is_empty());
    assert_eq!(
        state.steering_messages,
        [QueuedMessage {
            id,
            prompt: PromptPart::text("later"),
        }]
    );
    let shown_until = tokio::time::timeout(
        Duration::from_millis(300),
        client.wait_until(|client| client.thread(connection).state.steering_messages.is_empty()),
    )
    .await;
    assert!(shown_until.is_err(), "it shows until the turn ends");
    assert_eq!(client.user_messages(thread_id), ["permission"]);

    client.answer_permission(thread_id).await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id) == ["permission", "later"]
                && !client.thread(connection).is_working()
        })
        .await;
    assert!(client.thread(connection).state.steering_messages.is_empty());
}

/// `task_send` steers a running subthread directly when its agent takes messages mid-turn,
/// keeping the parent thread as the message's sender.
#[tokio::test(flavor = "multi_thread")]
async fn task_send_steers_a_running_subthread_when_its_agent_supports_steering() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SetAcpV2(true)).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let parent = client.create_thread_in(project_id).await;
    client.wait_until_ready(parent).await;

    let delegated = client
        .tool(parent, "delegate_task", json!({"task": "permission"}))
        .await;
    let child = ThreadId(delegated["taskId"].as_u64().expect("taskId"));
    let connection = ConnectionId::Thread(child);
    client.subscribe_thread(connection).await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            thread.state.supports_steering && !thread.state.permission_requests.is_empty()
        })
        .await;

    let sent = client
        .tool(
            parent,
            "task_send",
            json!({"taskId": child.0, "message": "use queue"}),
        )
        .await;
    assert_eq!(sent["delivery"], json!("steered"), "{sent}");
    client
        .wait_until(|client| {
            client
                .thread(connection)
                .state
                .steering_messages
                .iter()
                .any(|message| message.prompt == PromptPart::text("use queue"))
        })
        .await;

    client.answer_permission(child).await;
    client
        .wait_until(|client| {
            client.user_messages(child) == ["permission", "use queue"]
                && !client.thread(connection).is_working()
        })
        .await;
    let thread = client.thread(connection);
    assert!(thread.state.steering_messages.is_empty());
    let steered_index = thread
        .entries
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text == "use queue"))
        .expect("steered message in child thread");
    assert!(
        thread
            .state
            .prompts_from_agents
            .contains(&(steered_index, ThreadCreator::Thread(parent))),
        "steered message keeps parent attribution: {:?}",
        thread.state.prompts_from_agents
    );
}

/// `agentz_thread_send` steers a running thread in `auto` mode when its agent supports steering
/// (here Antigravity's v1 prompt steering), while `queue` mode still waits for the turn to end.
#[tokio::test(flavor = "multi_thread")]
async fn thread_send_steers_in_auto_mode_and_queues_in_queue_mode() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command
        .env
        .insert("MOCK_ANTIGRAVITY".into(), "1.5.25".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let sender = client.create_thread_in(project_id).await;
    let target = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(target);
    client.wait_until_ready(sender).await;
    client.wait_until_ready(target).await;
    assert!(client.thread(connection).state.supports_steering);
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
        })
        .await;
    client
        .wait_until(|client| {
            client.thread(connection).entries.iter().any(
                |entry| matches!(entry, Entry::ToolCall(call) if call.id.0.as_ref() == "running-1"),
            )
        })
        .await;

    let steered = client
        .tool(
            sender,
            "agentz_thread_send",
            json!({"threadId": target.0, "message": "permission", "mode": "auto"}),
        )
        .await;
    assert_eq!(steered["delivery"], json!("steered"), "{steered}");
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.state.permission_requests.is_empty()
                && client.user_messages(target) == ["running", "permission"]
        })
        .await;

    let queued = client
        .tool(
            sender,
            "agentz_thread_send",
            json!({"threadId": target.0, "message": "wait after", "mode": "queue"}),
        )
        .await;
    assert_eq!(queued["delivery"], json!("queued"), "{queued}");

    client.answer_permission(target).await;
    client
        .wait_until(|client| {
            client.user_messages(target) == ["running", "permission", "wait after"]
                && !client.thread(connection).is_working()
        })
        .await;
    let thread = client.thread(connection);
    assert!(thread.state.steering_messages.is_empty());
    for text in ["permission", "wait after"] {
        let index = thread
            .entries
            .iter()
            .position(|entry| matches!(entry, Entry::UserMessage(body) if body == text))
            .expect("message in target thread");
        assert!(
            thread
                .state
                .prompts_from_agents
                .contains(&(index, ThreadCreator::Thread(sender))),
            "{text} keeps sender attribution: {:?}",
            thread.state.prompts_from_agents
        );
    }
}

/// ACP v2 is experimental: agents are asked for it only once it's on, and the server keeps the
/// setting.
#[tokio::test(flavor = "multi_thread")]
async fn agents_are_asked_for_acp_v2_only_once_it_is_on() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_ACP_V2".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let project_id = client.add_project(server.project_dir.path()).await;
    // The mock takes messages into its turn only on v2.
    let on_v1 = client.create_thread_in(project_id).await;
    client.wait_until_ready(on_v1).await;
    assert!(
        !client
            .thread(ConnectionId::Thread(on_v1))
            .state
            .supports_steering
    );

    client.ok(Request::SetAcpV2(true)).await;
    let on_v2 = client.create_thread_in(project_id).await;
    client.wait_until_ready(on_v2).await;
    assert!(
        client
            .thread(ConnectionId::Thread(on_v2))
            .state
            .supports_steering
    );
    let kept = std::fs::read_to_string(server.data_dir.path().join("acp-v2.json"))
        .expect("the setting is kept");
    assert_eq!(kept.trim(), "true");
}

/// Images are kept by the thread's server and named by their hash: the user's go to the agent
/// from there, the agent's are kept as it shows them, and clients fetch both, or thumbnails.
#[tokio::test(flavor = "multi_thread")]
async fn images_are_kept_for_the_thread() {
    use agentz_protocol::attachments::AttachmentId;
    use base64::Engine as _;

    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_IMAGES".into(), "1".into());
    let Some(server) = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;

    let mut png = Vec::new();
    image::RgbaImage::from_pixel(1200, 600, image::Rgba([10, 120, 200, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    let base64 = &base64::engine::general_purpose::STANDARD;
    let Response::Attachment(id) = client
        .ok(Request::AddAttachment {
            thread_id,
            mime_type: "image/png".into(),
            data: base64.encode(&png),
        })
        .await
    else {
        panic!("expected the image's id");
    };
    client
        .ok(Request::Prompt {
            connection,
            prompt: vec![
                PromptPart::Text("see ".into()),
                PromptPart::Image(id.clone()),
            ],
        })
        .await;
    client
        .wait_until(|client| {
            !client.thread(connection).is_working()
                && agent_text(client.thread(connection)).contains("[with image/png]")
        })
        .await;
    assert_eq!(
        client.user_messages(thread_id),
        [format!("see [@Image]({})", id.uri())]
    );
    let Response::AttachmentData(thumbnail) = client
        .ok(Request::Attachment {
            thread_id,
            id: id.clone(),
            thumbnail: true,
        })
        .await
    else {
        panic!("expected a thumbnail");
    };
    let thumbnail =
        image::load_from_memory(&base64.decode(thumbnail.data).expect("base64")).expect("an image");
    assert_eq!((thumbnail.width(), thumbnail.height()), (640, 320));

    // The agent's images, in its reply and its tool call.
    client.prompt_and_wait(thread_id, "image").await;
    let view = client.thread(connection);
    let tool_images = view
        .entries()
        .iter()
        .find_map(|entry| match entry {
            Entry::ToolCall(tool_call) if tool_call.title == "Take a screenshot" => {
                Some(tool_call.images.clone())
            }
            _ => None,
        })
        .expect("the tool call");
    let [shown] = tool_images.as_slice() else {
        panic!("expected one image, got {tool_images:?}");
    };
    assert!(agent_text(view).contains(&shown.markdown_link()));
    let Response::AttachmentData(original) = client
        .ok(Request::Attachment {
            thread_id,
            id: shown.clone(),
            thumbnail: false,
        })
        .await
    else {
        panic!("expected the image");
    };
    assert_eq!(original.mime_type, "image/png");

    // A reply's markdown names image files by their path in the thread's folder.
    let cart = server.project_dir.path().join("cart.png");
    std::fs::write(&cart, &png).expect("written");
    let Response::AttachmentData(file) = client
        .ok(Request::ImageFile {
            thread_id,
            path: "cart.png".into(),
        })
        .await
    else {
        panic!("expected the image file");
    };
    assert_eq!(file.mime_type, "image/png");
    assert_eq!(base64.decode(file.data).expect("base64"), png);

    // Only well-formed ids name an image, and deleting the thread forgets its images.
    let attachments = server
        .data_dir
        .path()
        .join("attachments")
        .join(thread_id.0.to_string());
    assert!(attachments.is_dir());
    assert!(serde_json::from_value::<AttachmentId>(json!("../state.json")).is_err());
    client.ok(Request::DeleteThread(thread_id)).await;
    let deadline = Instant::now() + TIMEOUT;
    while attachments.exists() {
        assert!(Instant::now() < deadline, "the images are still kept");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A fake `codex` and `claude` in a folder of their own, which answer with `title` as the real
/// CLIs do and write each call's arguments and stdin to `calls.jsonl` there, and the `PATH`
/// to find them on.
#[cfg(unix)]
fn fake_title_clis(title: &str) -> (tempfile::TempDir, std::ffi::OsString) {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = tempfile::tempdir().expect("temp dir");
    let calls = folder.path().join("calls.jsonl");
    let script = format!(
        r#"#!/usr/bin/env python3
import json, os, sys
args = sys.argv[1:]
if args[:2] == ["debug", "models"]:
    print(json.dumps({{"models": [
        {{"slug": "gpt-test", "display_name": "GPT-Test", "visibility": "list",
          "supported_reasoning_levels": [{{"effort": "low"}}, {{"effort": "high"}}]}}]}}))
    sys.exit(0)
if args[-3:] == ["mcp", "list", "--json"]:
    print(json.dumps([{{"name": "augmenter", "enabled": True}},
                      {{"name": "my.server", "enabled": True}},
                      {{"name": "already-off", "enabled": False}}]))
    sys.exit(0)
prompt = sys.stdin.read()
with open({calls:?}, "a") as calls:
    calls.write(json.dumps({{"program": os.path.basename(sys.argv[0]), "args": args,
                            "stdin": prompt, "cwd": os.getcwd()}}) + "\n")
answer = {{"title": {title:?}, "needsRefinement": False}}
if "--output-last-message" in args:
    with open(args[args.index("--output-last-message") + 1], "w") as output:
        output.write(json.dumps(answer))
else:
    print(json.dumps({{"type": "result", "structured_output": answer}}))
"#,
        calls = calls.to_string_lossy(),
        title = format!("\"{title}\""),
    );
    for name in ["codex", "claude"] {
        let path = folder.path().join(name);
        std::fs::write(&path, &script).expect("fake CLI");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let mut search_path = folder.path().as_os_str().to_owned();
    search_path.push(":/usr/bin:/bin");
    (folder, search_path)
}

#[cfg(unix)]
fn title_cli_calls(folder: &Path) -> Vec<Value> {
    std::fs::read_to_string(folder.join("calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("a call"))
        .collect()
}

#[cfg(unix)]
async fn prompt_and_wait(client: &mut TestClient, thread_id: ThreadId, prompt: &str) {
    let connection = ConnectionId::Thread(thread_id);
    if !client.threads.contains_key(&connection) {
        client.subscribe_thread(connection).await;
    }
    let replies = agent_text(client.thread(connection)).len();
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(prompt),
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).len() > replies
        })
        .await;
}

#[cfg(unix)]
fn thread_title(client: &TestClient, thread_id: ThreadId) -> Option<String> {
    client
        .projects
        .as_ref()?
        .threads
        .iter()
        .find(|thread| thread.id == thread_id)
        .map(|thread| thread.title.clone())
}

/// Asked to, the server titles a thread again from its conversation, as t3code's Regenerate
/// title does, even over the user's own title; while title generation is off, it says no.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn regenerates_a_title_on_request() {
    use agentz_protocol::title_generation::TitleGeneration;

    let Some(command) = mock_agent() else {
        return;
    };
    let (clis, search_path) = fake_title_clis("Login Redirect Fix");
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.title_generation_path = Some(search_path),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    client
        .ok(Request::RenameThread {
            thread_id,
            title: "Mine".into(),
        })
        .await;
    prompt_and_wait(&mut client, thread_id, "fix the login redirect").await;
    assert!(
        client
            .request(Request::RegenerateTitle(thread_id))
            .await
            .is_err()
    );

    client
        .ok(Request::SetTitleGeneration(TitleGeneration {
            enabled: true,
            ..TitleGeneration::default()
        }))
        .await;
    client.ok(Request::RegenerateTitle(thread_id)).await;
    client
        .wait_until(|client| {
            thread_title(client, thread_id).as_deref() == Some("Login Redirect Fix")
        })
        .await;
    let calls = title_cli_calls(clis.path());
    let [call] = calls.as_slice() else {
        panic!("expected one call, got {calls:#?}");
    };
    let prompt = call["stdin"].as_str().expect("prompt");
    assert!(prompt.starts_with("Regenerate the title for an existing agentZ thread"));
    assert!(prompt.contains("The previous title was \"Mine\"."));
    assert!(
        prompt.contains("\n\nThread contents:\nUSER:\nfix the login redirect\n\nASSISTANT:\n"),
        "{prompt}"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn titles_threads_once_their_first_turn_ends() {
    use agentz_protocol::title_generation::{TitleGeneration, TitleProvider};

    let Some(command) = mock_agent() else {
        return;
    };
    let (clis, search_path) = fake_title_clis("Login Redirect Fix");
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.title_generation_path = Some(search_path),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(!session.title_generation.settings.enabled);

    // Off, nothing is generated.
    let unnamed = client.create_thread(&server).await;
    prompt_and_wait(&mut client, unnamed, "hello").await;

    let settings = TitleGeneration {
        enabled: true,
        ..TitleGeneration::default()
    };
    client
        .ok(Request::SetTitleGeneration(settings.clone()))
        .await;
    // The providers are found again, Codex with the models it lists.
    client
        .wait_until(|client| {
            client.events.iter().any(|event| match event {
                Event::TitleGeneration(state) => {
                    state.settings == settings
                        && state.providers.iter().any(|info| {
                            info.provider == TitleProvider::Codex
                                && info.installed
                                && info.models.iter().any(|model| model.id == "gpt-test")
                        })
                        && state.providers.iter().any(|info| {
                            info.provider == TitleProvider::Antigravity && !info.installed
                        })
                }
                _ => false,
            })
        })
        .await;

    // The agent's own title is replaced, but not the user's.
    let agent_named = client.create_thread(&server).await;
    prompt_and_wait(&mut client, agent_named, "demo").await;
    client
        .wait_until(|client| {
            thread_title(client, agent_named).as_deref() == Some("Login Redirect Fix")
        })
        .await;
    let user_named = client.create_thread(&server).await;
    client
        .ok(Request::RenameThread {
            thread_id: user_named,
            title: "Mine".into(),
        })
        .await;
    prompt_and_wait(&mut client, user_named, "hello").await;

    let thread_id = client.create_thread(&server).await;
    prompt_and_wait(&mut client, thread_id, "fix the login redirect").await;
    client
        .wait_until(|client| {
            thread_title(client, thread_id).as_deref() == Some("Login Redirect Fix")
        })
        .await;
    let calls = title_cli_calls(clis.path());
    let [_, call] = calls.as_slice() else {
        panic!("expected two calls, got {calls:#?}");
    };
    let args: Vec<&str> = call["args"]
        .as_array()
        .expect("args")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(call["program"], "codex");
    assert_eq!(
        args[..7],
        [
            "exec",
            "--config",
            "features.plugins=false",
            "--config",
            "features.apps=false",
            "--config",
            r#"mcp_servers={"augmenter"={enabled=false},"my.server"={enabled=false}}"#,
        ]
    );
    assert_eq!(args[7], "--ephemeral");
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--model", "gpt-6-luna"])
    );
    assert!(args.contains(&"model_reasoning_effort=\"low\""));
    assert_eq!(args.last(), Some(&"-"));
    let prompt = call["stdin"].as_str().expect("prompt");
    assert!(prompt.starts_with("Generate a title that will help the user recognize this agentZ"));
    assert!(prompt.ends_with("\n\nUser message:\nfix the login redirect"));
    assert_ne!(
        call["cwd"].as_str().map(PathBuf::from),
        Some(server.project_dir.path().to_path_buf())
    );
    assert_eq!(thread_title(&client, user_named).as_deref(), Some("Mine"));
    assert_eq!(thread_title(&client, unnamed).as_deref(), Some("hello"));

    // Once a thread: its next turns keep the title.
    prompt_and_wait(&mut client, thread_id, "hello again").await;
    assert_eq!(title_cli_calls(clis.path()).len(), 2);

    // A message queued while the first turn works goes as it ends, and the title is still the
    // first message's.
    let queued = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(queued);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("slow"),
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).is_working())
        .await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("and then this"),
        })
        .await;
    client
        .wait_until(|client| thread_title(client, queued).as_deref() == Some("Login Redirect Fix"))
        .await;
    let calls = title_cli_calls(clis.path());
    assert!(
        calls[2]["stdin"]
            .as_str()
            .is_some_and(|prompt| prompt.ends_with("User message:\nslow")),
        "{calls:#?}"
    );

    // Claude, with the chosen model and effort, as t3code runs it.
    client
        .ok(Request::SetTitleGeneration(TitleGeneration {
            enabled: true,
            provider: TitleProvider::Claude,
            model: Some("claude-sonnet-5-5".into()),
            effort: Some("high".into()),
        }))
        .await;
    let claude_named = client.create_thread(&server).await;
    prompt_and_wait(&mut client, claude_named, "the checkout flow").await;
    client
        .wait_until(|client| {
            thread_title(client, claude_named).as_deref() == Some("Login Redirect Fix")
        })
        .await;
    let calls = title_cli_calls(clis.path());
    let call = calls.last().expect("a call");
    assert_eq!(call["program"], "claude");
    let args: Vec<&str> = call["args"]
        .as_array()
        .expect("args")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for pair in [
        ["--model", "claude-sonnet-5-5"],
        ["--effort", "high"],
        ["--tools", ""],
        ["--permission-mode", "dontAsk"],
        ["--output-format", "json"],
    ] {
        assert!(
            args.windows(2).any(|window| window == pair),
            "{pair:?} in {args:?}"
        );
    }
    assert!(
        call["stdin"]
            .as_str()
            .is_some_and(|prompt| prompt.ends_with("User message:\nthe checkout flow"))
    );
    // Kept for the machine.
    assert_eq!(
        crate::title_generation::load(server.data_dir.path())
            .expect("saved")
            .provider,
        TitleProvider::Claude
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn new_workspaces_are_made_as_the_first_message_is_sent() {
    use agentz_protocol::title_generation::{TitleGeneration, TitleProvider};
    use agentz_protocol::workspace::{SetupStepKind, SetupStepState};

    let Some(command) = mock_agent() else {
        return;
    };
    let (_clis, search_path) = fake_title_clis("Login Redirect Fix");
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.title_generation_path = Some(search_path),
    ) else {
        return;
    };
    // The project is a clone of origin, which a teammate pushes to.
    let remotes = tempfile::tempdir().expect("temp dir");
    let upstream = remotes.path().join("upstream");
    let origin = remotes.path().join("origin.git");
    std::fs::create_dir_all(&upstream).expect("a folder");
    git(&upstream, &["init", "-q", "-b", "main"]).await;
    git(&upstream, &["config", "user.name", "Test"]).await;
    git(&upstream, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(upstream.join("README.md"), "one\n").expect("a file");
    git(&upstream, &["add", "."]).await;
    git(&upstream, &["commit", "-q", "-m", "first"]).await;
    let origin_path = origin.to_string_lossy().into_owned();
    git(
        remotes.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &upstream.to_string_lossy(),
            &origin_path,
        ],
    )
    .await;
    let repository = std::fs::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["clone", "-q", &origin_path, "."]).await;

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let settings = TitleGeneration {
        enabled: true,
        ..TitleGeneration::default()
    };
    client
        .ok(Request::SetTitleGeneration(settings.clone()))
        .await;
    client
        .wait_until(|client| {
            client.events.iter().any(|event| match event {
                Event::TitleGeneration(state) => state
                    .providers
                    .iter()
                    .any(|info| info.provider == TitleProvider::Codex && info.installed),
                _ => false,
            })
        })
        .await;
    let project_id = client.add_project(&repository).await;

    // origin's branches follow the local ones, and Fetch brings a teammate's.
    let Response::ProjectGit(listed) = client.ok(Request::ProjectGit(project_id)).await else {
        panic!("expected the project's git");
    };
    let names = |listed: &agentz_protocol::workspace::ProjectGit| -> Vec<String> {
        listed
            .branches
            .iter()
            .map(|branch| branch.name.clone())
            .collect()
    };
    assert_eq!(names(&listed), vec!["main", "origin/main"]);
    assert!(listed.has_origin);
    git(&upstream, &["checkout", "-q", "-b", "teammate"]).await;
    git(
        &upstream,
        &["commit", "-q", "--allow-empty", "-m", "theirs"],
    )
    .await;
    git(&upstream, &["checkout", "-q", "main"]).await;
    git(&upstream, &["push", "-q", &origin_path, "teammate"]).await;
    let Response::ProjectGit(listed) = client.ok(Request::FetchOrigin(repository.clone())).await
    else {
        panic!("expected the project's git");
    };
    assert!(names(&listed).contains(&"origin/teammate".to_string()));
    assert_eq!(listed.branch.as_deref(), Some("main"));

    // main moves on at origin. A thread from origin/main fetches it first, then checks it
    // out, as its first message goes; its branch is named after its title.
    std::fs::write(upstream.join("NEWS.md"), "news\n").expect("a file");
    git(&upstream, &["add", "."]).await;
    git(&upstream, &["commit", "-q", "-m", "news"]).await;
    git(&upstream, &["push", "-q", &origin_path, "main"]).await;
    let new_thread = |base: &str| Request::CreateThread {
        project_id,
        agent_id: AgentId::new("mock"),
        workspace: WorkspaceChoice::New {
            kind: WorkspaceKind::Worktree,
            base: Some(base.into()),
            branch: None,
        },
        account: Default::default(),
    };
    let Response::ThreadCreated(thread_id) = client.ok(new_thread("origin/main")).await else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(thread_id);
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("fix the login redirect"),
        })
        .await;
    client
        .wait_until(|client| {
            client.user_messages(thread_id).len() == 1
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
    let worktree = client
        .project_thread(thread_id)
        .and_then(|thread| thread.workspace.clone())
        .expect("the thread works in a worktree");
    assert!(
        worktree.join("NEWS.md").exists(),
        "origin's main was fetched"
    );
    client
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .and_then(|projects| projects.projects.iter().find(|p| p.id == project_id))
                .and_then(|project| project.workspaces.iter().find(|w| w.path == worktree))
                .and_then(|workspace| workspace.branch.as_deref())
                == Some("agentz/login-redirect-fix")
        })
        .await;
    assert_eq!(
        git(&worktree, &["branch", "--show-current"]).await.trim(),
        "agentz/login-redirect-fix"
    );

    // A base origin doesn't have fails at its fetch, and waits for Retry or Use Local.
    let Response::ThreadCreated(failing) = client.ok(new_thread("origin/missing")).await else {
        panic!("expected a thread");
    };
    let connection = ConnectionId::Thread(failing);
    client.wait_until_ready(failing).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
    let is_failed = move |client: &TestClient| {
        client
            .thread(connection)
            .workspace_setup()
            .is_some_and(|setup| setup.is_failed())
    };
    client.wait_until(is_failed).await;
    let setup = client
        .thread(connection)
        .workspace_setup()
        .cloned()
        .expect("the setup");
    assert_eq!(setup.base, "origin/missing");
    assert_eq!(setup.message, "hello");
    assert_eq!(setup.steps[0].kind, SetupStepKind::Fetch);
    assert_eq!(setup.steps[0].state, SetupStepState::Failed);
    assert_eq!(setup.steps[1].state, SetupStepState::Waiting);
    assert!(
        client
            .request(Request::Prompt {
                connection,
                prompt: PromptPart::text("again"),
            })
            .await
            .is_err(),
        "the first message is still waiting"
    );
    client.ok(Request::RetryWorkspaceSetup(failing)).await;
    client.wait_until(move |client| !is_failed(client)).await;
    client.wait_until(is_failed).await;
    client.ok(Request::UseLocal(failing)).await;
    client
        .wait_until(|client| {
            client.user_messages(failing) == vec!["hello"]
                && !client.thread(connection).is_working()
        })
        .await;
    let thread = client.project_thread(failing).expect("the thread");
    assert_eq!(thread.workspace, None);
    assert_eq!(thread.planned_workspace, None);
    assert!(client.thread(connection).workspace_setup().is_none());
}

impl TestClient {
    /// What the server last said it keeps.
    fn storage(&self) -> Option<&agentz_protocol::storage::Storage> {
        self.events.iter().rev().find_map(|event| match event {
            Event::Storage(storage) => Some(storage),
            _ => None,
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn storage_is_measured_and_freed() {
    use agentz_protocol::storage::StorageCache;

    let Some(server) = TestServer::start() else {
        return;
    };
    let data_dir = server.data_dir.path();
    let log = data_dir.join("logs").join("server.log");
    std::fs::create_dir_all(log.parent().expect("a folder")).expect("folder");
    std::fs::write(&log, "started\n").expect("log");
    // A pasture its project no longer keeps, whose commits origin has.
    let origin = server.project_dir.path();
    git(origin, &["init", "-q", "-b", "main"]).await;
    std::fs::write(origin.join("README.md"), "hello\n").expect("write");
    git(origin, &["add", "-A"]).await;
    git(
        origin,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "Start",
        ],
    )
    .await;
    let pastures = data_dir.join("pastures").join("storefront");
    std::fs::create_dir_all(&pastures).expect("folder");
    git(
        &pastures,
        &["clone", "-q", &origin.to_string_lossy(), "old-search"],
    )
    .await;
    let pasture = std::fs::canonicalize(pastures.join("old-search")).expect("resolved");

    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    assert!(!session.storage.measured);
    client
        .wait_until(|client| client.storage().is_some_and(|storage| storage.measured))
        .await;
    let storage = client.storage().expect("measured").clone();
    assert_eq!(storage.server_log, 8);
    let left = storage
        .checkouts
        .iter()
        .find(|checkout| checkout.path == pasture)
        .expect("the pasture");
    assert_eq!(
        (left.kind, left.project_id, left.repository.as_str()),
        (WorkspaceKind::Pasture, None, "storefront")
    );
    assert!(!left.has_changes() && left.bytes > 0);

    // A thread's conversation counts once it has one.
    let thread_id = client.create_thread(&server).await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    client.prompt_and_wait(thread_id, "hello").await;
    client
        .wait_until(|client| {
            client
                .storage()
                .and_then(|storage| storage.thread(thread_id))
                .is_some_and(|thread| thread.bytes > 0)
        })
        .await;
    client.ok(Request::DeleteThread(thread_id)).await;
    assert!(
        client
            .storage()
            .is_some_and(|storage| storage.thread(thread_id).is_none())
    );

    client
        .ok(Request::ClearStorage(StorageCache::ServerLog))
        .await;
    assert_eq!(std::fs::metadata(&log).expect("the log").len(), 0);
    assert_eq!(client.storage().map(|storage| storage.server_log), Some(0));
    // Nothing was downloaded, so there's nothing to delete.
    client.ok(Request::ClearStorage(StorageCache::Node)).await;

    let Response::WorkspaceRemoval(removal) = client
        .ok(Request::RemoveWorkspace {
            path: pasture.clone(),
            force: false,
        })
        .await
    else {
        panic!("expected a removal");
    };
    assert_eq!(removal, WorkspaceRemoval::Removed);
    assert!(!pasture.exists());
    assert!(client.storage().is_some_and(|storage| {
        storage
            .checkouts
            .iter()
            .all(|checkout| checkout.path != pasture)
    }));
}

impl TestClient {
    /// A thread whose first message made it a worktree from origin/main, and the worktree.
    async fn thread_in_new_worktree(&mut self, project_id: ProjectId) -> (ThreadId, PathBuf) {
        let Response::ThreadCreated(thread_id) = self
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: WorkspaceChoice::New {
                    kind: WorkspaceKind::Worktree,
                    base: Some("origin/main".into()),
                    branch: None,
                },
                account: Default::default(),
            })
            .await
        else {
            panic!("expected a thread");
        };
        let connection = ConnectionId::Thread(thread_id);
        self.wait_until_ready(thread_id).await;
        self.ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
        })
        .await;
        self.wait_until(|client| {
            client.user_messages(thread_id).len() == 1
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
        let path = self
            .project_thread(thread_id)
            .and_then(|thread| thread.workspace.clone())
            .expect("the thread works in a worktree");
        (thread_id, path)
    }

    /// The project's workspace at `path`, if it still keeps one there.
    fn project_workspace(&self, path: &Path) -> Option<&projects::Workspace> {
        self.projects
            .as_ref()?
            .projects
            .iter()
            .flat_map(|project| &project.workspaces)
            .find(|workspace| workspace.path == path)
    }

    /// What the last cleanup run did with the folder.
    fn cleanup_entry(&self, path: &Path) -> Option<&agentz_protocol::storage::CleanupEntry> {
        self.storage()?
            .cleanup
            .last_run
            .as_ref()?
            .entries
            .iter()
            .find(|entry| entry.path == path)
    }
}

/// The cleanup rules remove an archived thread's worktree but keep one with changes, and the
/// thread's next message makes it again on its branch. A deleted thread's worktree goes with
/// it, and so does a merged one.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn workspaces_are_cleaned_up_by_their_rules() {
    use agentz_protocol::storage::{ArchivedCleanup, CleanupOutcome, CleanupRules};

    let Some(server) = TestServer::start() else {
        return;
    };
    // The project is a clone of origin, so its worktrees' commits are pushed.
    let remotes = tempfile::tempdir().expect("temp dir");
    let upstream = remotes.path().join("upstream");
    let origin = remotes.path().join("origin.git");
    std::fs::create_dir_all(&upstream).expect("a folder");
    git(&upstream, &["init", "-q", "-b", "main"]).await;
    git(&upstream, &["config", "user.name", "Test"]).await;
    git(&upstream, &["config", "user.email", "test@example.com"]).await;
    std::fs::write(upstream.join("README.md"), "one\n").expect("a file");
    git(&upstream, &["add", "."]).await;
    git(&upstream, &["commit", "-q", "-m", "first"]).await;
    let origin_path = origin.to_string_lossy().into_owned();
    git(
        remotes.path(),
        &[
            "clone",
            "-q",
            "--bare",
            &upstream.to_string_lossy(),
            &origin_path,
        ],
    )
    .await;
    let repository = std::fs::canonicalize(server.project_dir.path()).expect("a resolved path");
    git(&repository, &["clone", "-q", &origin_path, "."]).await;

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(&repository).await;
    let (archived, archived_path) = client.thread_in_new_worktree(project_id).await;
    let (changed, changed_path) = client.thread_in_new_worktree(project_id).await;
    std::fs::write(changed_path.join("NOTES.md"), "mine\n").expect("a file");
    let (deleted, deleted_path) = client.thread_in_new_worktree(project_id).await;
    let branch = client
        .project_workspace(&archived_path)
        .and_then(|workspace| workspace.branch.clone())
        .expect("the worktree's branch");
    // An open thread's workspace stays.
    for thread_id in [archived, changed, deleted] {
        client
            .ok(Request::UnsubscribeThread(ConnectionId::Thread(thread_id)))
            .await;
    }

    let refused = client
        .request(Request::CleanUpNow)
        .await
        .expect_err("every rule is off");
    assert_eq!(refused.message, "turn on a cleanup rule first");

    client.ok(Request::ArchiveThread(archived)).await;
    client.ok(Request::ArchiveThread(changed)).await;
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            archived: ArchivedCleanup::RightAway,
            ..CleanupRules::default()
        }))
        .await;
    // Turning a rule on runs it.
    client
        .wait_until(|client| {
            client.cleanup_entry(&archived_path).is_some()
                && client.cleanup_entry(&changed_path).is_some()
        })
        .await;
    let removed = client
        .cleanup_entry(&archived_path)
        .expect("listed")
        .clone();
    assert_eq!(
        (removed.outcome, removed.reason.as_str()),
        (CleanupOutcome::Removed, "Archived")
    );
    assert!(removed.bytes > 0);
    assert!(!archived_path.exists());
    let kept = client.cleanup_entry(&changed_path).expect("listed");
    assert_eq!(
        (kept.outcome, kept.reason.as_str()),
        (CleanupOutcome::Kept, "Has uncommitted changes (1 file)")
    );
    assert!(changed_path.exists());
    // Its thread stays in it, to make it again.
    assert!(client.project_workspace(&archived_path).is_some());
    let deleted_entry = client.cleanup_entry(&deleted_path).expect("listed");
    assert_eq!(
        (deleted_entry.outcome, deleted_entry.reason.as_str()),
        (CleanupOutcome::Kept, "Not archived")
    );

    // Unarchived, its next message makes the worktree again on its branch first.
    client.ok(Request::UnarchiveThread(archived)).await;
    let connection = ConnectionId::Thread(archived);
    client.subscribe_thread(connection).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("again"),
        })
        .await;
    client
        .wait_until(|client| {
            client
                .user_messages(archived)
                .contains(&"again".to_string())
                && !client.thread(connection).is_working()
                && client.thread(connection).workspace_setup().is_none()
        })
        .await;
    assert!(archived_path.exists());
    assert_eq!(
        git(&archived_path, &["branch", "--show-current"])
            .await
            .trim(),
        branch
    );
    client.ok(Request::UnsubscribeThread(connection)).await;

    // With the deleted rule, deleting a thread removes its worktree, which the project forgets.
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            deleted: true,
            ..CleanupRules::default()
        }))
        .await;
    client.ok(Request::DeleteThread(deleted)).await;
    client
        .wait_until(|client| {
            client.cleanup_entry(&deleted_path).is_some()
                && client.project_workspace(&deleted_path).is_none()
        })
        .await;
    let removed = client.cleanup_entry(&deleted_path).expect("listed");
    assert_eq!(
        (removed.outcome, removed.reason.as_str()),
        (CleanupOutcome::Removed, "Its thread was deleted")
    );
    assert!(!deleted_path.exists());

    // A worktree with nothing beyond origin's main is merged.
    client
        .ok(Request::SetCleanupRules(CleanupRules {
            merged: true,
            ..CleanupRules::default()
        }))
        .await;
    client
        .wait_until(|client| {
            client
                .cleanup_entry(&archived_path)
                .is_some_and(|entry| entry.reason == "Merged into main")
        })
        .await;
    assert!(!archived_path.exists());
    let kept = client.cleanup_entry(&changed_path).expect("listed");
    assert_eq!(kept.reason, "Has uncommitted changes (1 file)");

    // Clean Up Now answers once its run ends, which reports what's left.
    client.ok(Request::CleanUpNow).await;
    client
        .wait_until(|client| {
            client.cleanup_entry(&archived_path).is_none()
                && client.cleanup_entry(&changed_path).is_some()
        })
        .await;
}
impl TestClient {
    /// The artifacts the server last said it has.
    fn artifacts(&self) -> Option<&agentz_protocol::artifacts::Artifacts> {
        self.events.iter().rev().find_map(|event| match event {
            Event::Artifacts(artifacts) => Some(artifacts),
            _ => None,
        })
    }
}

/// One request to the pages server, as a browser sends it: the status and the body.
async fn page_request(address: &str, method: &str, target: &str, body: &str) -> (u16, String) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let mut stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("the pages server");
    let request = format!(
        "{method} {target} HTTP/1.1\r\nhost: {address}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.expect("write");
    let mut response = Vec::new();
    tokio::time::timeout(TIMEOUT, stream.read_to_end(&mut response))
        .await
        .expect("an answer in time")
        .expect("read");
    let response = String::from_utf8_lossy(&response).into_owned();
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("a status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

/// The picture behind the app's window is served to agentZ's own pages, and only the one the
/// theme names, with the token.
#[tokio::test(flavor = "multi_thread")]
async fn pages_show_the_picture_behind_the_window() {
    use agentz_protocol::artifacts::PageTheme;

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    let backgrounds = server.data_dir.path().join("backgrounds");
    std::fs::create_dir_all(&backgrounds).expect("backgrounds");
    std::fs::write(backgrounds.join("17-soft.jpg"), "picture").expect("picture");
    std::fs::write(backgrounds.join("16.jpg"), "an older picture").expect("picture");

    let (_, home) = page_request(address, "GET", &format!("/?t={token}"), "").await;
    assert!(!home.contains("--picture:url"), "no picture yet");

    client
        .ok(Request::SetPageTheme(PageTheme {
            dark: true,
            variables: vec![("--tint".into(), "#1e1f22e0".into())],
            picture: Some("17-soft.jpg".into()),
            chats: true,
        }))
        .await;
    let link = format!("/background/17-soft.jpg?t={token}");
    let (_, home) = page_request(address, "GET", &format!("/?t={token}"), "").await;
    assert!(
        home.contains(&format!("--picture:url(\"{link}\")")),
        "{home}"
    );
    assert_eq!(
        page_request(address, "GET", &link, "").await,
        (200, "picture".to_string())
    );
    let without_token = page_request(address, "GET", "/background/17-soft.jpg", "").await;
    assert_eq!(without_token.0, 403);
    let other = page_request(address, "GET", &format!("/background/16.jpg?t={token}"), "").await;
    assert_eq!(other.0, 404);
}

/// The artifacts page shows a project's icon as the app's sidebar does: its favicon, from its
/// machine, and its letters till then.
#[tokio::test(flavor = "multi_thread")]
async fn the_artifacts_page_shows_projects_icons() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    client.projects = Some(session.projects);
    std::fs::create_dir_all(folder.join("public")).expect("a folder");
    std::fs::write(folder.join("public/favicon.svg"), "<svg/>").expect("written");
    let project_id = client.add_project(folder).await;
    client
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.favicons.iter().any(|(id, _)| *id == project_id))
        })
        .await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let report = folder.join("report.md");
    std::fs::write(&report, "# Report").expect("report");
    client
        .tool(
            thread,
            "agentz_document_publish",
            json!({"title": "Report", "file": report}),
        )
        .await;

    let (status, everything) =
        page_request(address, "GET", &format!("/api/artifacts?t={token}"), "").await;
    assert_eq!(status, 200);
    let everything: serde_json::Value = serde_json::from_str(&everything).expect("json");
    let icon = &everything[0]["artifacts"][0]["project_icon"];
    assert_eq!(icon["file"], json!(true), "{everything}");
    assert_eq!(icon["emoji"], json!(null));
    assert_eq!(icon["text"].as_str().map(str::len), Some(2));

    let link = format!("/api/project-icon?project={}&t={token}", project_id.0);
    assert_eq!(
        page_request(address, "GET", &link, "").await,
        (200, "<svg/>".to_string())
    );
    let without_token = format!("/api/project-icon?project={}", project_id.0);
    assert_eq!(
        page_request(address, "GET", &without_token, "").await.0,
        403
    );
}

/// A design that isn't as the user's design defaults say is sent back, with the defaults as they
/// are now, unless it says why; the reason shows with the design.
#[tokio::test(flavor = "multi_thread")]
async fn designs_that_differ_from_the_defaults_need_a_reason() {
    use agentz_protocol::artifacts::{DesignDefaults, DesignSettings};

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;

    let pictures: Vec<_> = ["today", "a", "b", "c"]
        .into_iter()
        .map(|name| {
            let path = server.project_dir.path().join(format!("{name}.svg"));
            std::fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg'/>").expect("picture");
            path
        })
        .collect();
    let design = |variants: usize, reason: Option<&str>| {
        let mut arguments = json!({
            "title": "Plans page",
            "topics": [{
                "title": "The plans page",
                "today": {"picture": pictures[0]},
                "variants": pictures[1..=variants]
                    .iter()
                    .enumerate()
                    .map(|(place, picture)| json!({
                        "name": format!("Variant {}", place + 1),
                        "picture": picture,
                    }))
                    .collect::<Vec<_>>(),
            }],
        });
        if let Some(reason) = reason {
            arguments["deviationReason"] = json!(reason);
        }
        arguments
    };
    let caller = ToolCaller::Thread(thread);

    let sent_back = client
        .call_tool(caller.clone(), "agentz_design_publish", design(2, None))
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);
    let message = sent_back.value["message"].as_str().expect("a message");
    assert!(
        message.contains("3 variants, today's included, desktop, pictures"),
        "{message}"
    );
    assert!(
        message.contains("the topic has 2 variants, not 3"),
        "{message}"
    );
    assert!(message.contains("deviationReason"), "{message}");

    let reason = "the user asked for just two";
    let published = client
        .tool(thread, "agentz_design_publish", design(2, Some(reason)))
        .await;
    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": published["artifactId"]}),
        )
        .await;
    let text = read["text"].as_str().expect("the design as text");
    assert!(
        text.contains(&format!(
            "Not as your design defaults say (the topic has 2 variants, not 3): {reason}"
        )),
        "{text}"
    );

    client
        .tool(thread, "agentz_design_publish", design(3, None))
        .await;

    // What counts is what the user has chosen now, not what the agent's tool list said.
    client
        .ok(Request::SetDesignDefaults(DesignSettings {
            general: DesignDefaults {
                variants: 2,
                ..DesignDefaults::default()
            },
            projects: Vec::new(),
        }))
        .await;
    let sent_back = client
        .call_tool(caller, "agentz_design_publish", design(3, None))
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);
    let message = sent_back.value["message"].as_str().expect("a message");
    assert!(
        message.contains("the topic has 3 variants, not 2"),
        "{message}"
    );
    client
        .tool(thread, "agentz_design_publish", design(2, None))
        .await;
}

/// A pick-any topic is features in words: no pictures, no today's and none of the design
/// defaults' counts, picked variant by variant over the page's API, and said so in what the
/// agent reads and what Submit sends.
#[tokio::test(flavor = "multi_thread")]
async fn a_pick_any_topic_is_published_in_words_and_marked_over_the_pages() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;

    let design = |multi: bool| {
        json!({
            "title": "Roadmap",
            "topics": [{
                "title": "Features to build",
                "multi": multi,
                "variants": [
                    {"name": "Export", "description": "As CSV."},
                    {"name": "Search"},
                    {"name": "Sharing"},
                    {"name": "Comments"},
                ],
            }],
        })
    };
    // In a pick-one topic, a variant without a picture or a page is sent back.
    let sent_back = client
        .call_tool(
            ToolCaller::Thread(thread),
            "agentz_design_publish",
            design(false),
        )
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);
    let mut with_today = design(true);
    with_today["topics"][0]["today"] = json!({"name": "Today's", "description": "Nothing."});
    let sent_back = client
        .call_tool(
            ToolCaller::Thread(thread),
            "agentz_design_publish",
            with_today,
        )
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);

    let published = client
        .tool(thread, "agentz_design_publish", design(true))
        .await;
    let design_id = published["artifactId"].as_str().expect("an artifact id");
    let picks = |body: serde_json::Value| {
        json!({"id": design_id, "version": 1, "topic": 0, "picks": body}).to_string()
    };
    let picks_path = format!("/api/picks?t={token}");
    let (status, _) = page_request(
        address,
        "POST",
        &picks_path,
        &picks(json!({"wanted": ["Sharing", "Export"]})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, reply) = page_request(
        address,
        "POST",
        &picks_path,
        &picks(json!({"pick": "Export"})),
    )
    .await;
    assert!(status != 200, "a pick in a pick-any topic: {reply}");

    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": design_id}),
        )
        .await;
    let text = read["text"].as_str().expect("the picks as text");
    assert!(
        text.contains("## 1. Features to build (pick any): A. Export, C. Sharing\n"),
        "{text}"
    );
    assert!(text.contains("**A. Export (wanted):** As CSV.\n"), "{text}");
    assert!(text.contains("**B. Search**\n"), "{text}");

    let submit = json!({"id": design_id, "version": 1, "send": true, "note": ""});
    let (status, _) = page_request(
        address,
        "POST",
        &format!("/api/submit?t={token}"),
        &submit.to_string(),
    )
    .await;
    assert_eq!(status, 200);
    client
        .wait_until(|client| {
            client
                .user_messages(thread)
                .iter()
                .any(|message| message.contains("Submitted: wanted A, C."))
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn artifacts_are_published_served_and_sent_back() {
    use agentz_protocol::artifacts::ArtifactId;

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;

    let report = server.project_dir.path().join("report.md");
    std::fs::write(&report, "# Benchmarks\n\nFaster.").expect("report");
    let data = server.project_dir.path().join("runs.csv");
    std::fs::write(&data, "run,ms\n1,20\n").expect("data");
    let published = client
        .tool(
            thread,
            "agentz_document_publish",
            json!({"title": "Benchmarks", "file": report, "files": [data]}),
        )
        .await;
    let id = ArtifactId(
        published["artifactId"]
            .as_str()
            .expect("an artifact id")
            .to_string(),
    );
    assert_eq!(published["version"], json!(1));

    // Published again, it's the same document's second version.
    std::fs::write(&report, "# Benchmarks\n\nFaster, again.").expect("report");
    let again = client
        .tool(
            thread,
            "agentz_document_publish",
            json!({"title": "Benchmarks", "file": report, "artifactId": id.0}),
        )
        .await;
    assert_eq!(again["version"], json!(2));
    client
        .wait_until(|client| {
            client.artifacts().is_some_and(|artifacts| {
                artifacts.artifacts.len() == 1 && artifacts.artifacts[0].latest() == 2
            })
        })
        .await;
    let artifact = client.artifacts().expect("artifacts").artifacts[0].clone();
    assert_eq!(artifact.thread_id, Some(thread));
    assert_eq!(artifact.project_id, Some(project_id));
    let listed = client.tool(thread, "agentz_artifact_list", json!({})).await;
    assert_eq!(listed["artifacts"][0]["artifactId"], json!(id.0));
    assert_eq!(listed["artifacts"][0]["kind"], json!("document"));
    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": id.0, "version": 1}),
        )
        .await;
    assert_eq!(read["text"], json!("# Benchmarks\n\nFaster."));
    assert_eq!(read["totalLines"], json!(3));
    assert_eq!(read["hasMore"], Value::Null);
    let rest = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": id.0, "version": 1, "limit": 1}),
        )
        .await;
    assert_eq!(rest["text"], json!("# Benchmarks\n"));
    assert_eq!(rest["nextOffset"], json!(2));
    assert_eq!(read["files"][0]["name"], json!("runs.csv"));
    let path = read["files"][0]["path"].as_str().expect("the file's path");
    assert_eq!(
        std::fs::read_to_string(path).expect("the file"),
        "run,ms\n1,20\n"
    );
    let file = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": id.0, "version": 1, "file": "runs.csv"}),
        )
        .await;
    let path = file["path"].as_str().expect("the file's path");
    assert_eq!(
        std::fs::read_to_string(path).expect("the file"),
        "run,ms\n1,20\n"
    );

    // The page needs the token, and its content the frame's key, which isn't the token.
    let address = pages.address.as_str();
    let token = &pages.token;
    let shell = format!("/a/{}?t={token}", id.0);
    assert_eq!(page_request(address, "GET", &shell, "").await.0, 200);
    assert_eq!(
        page_request(address, "GET", &format!("/a/{}", id.0), "")
            .await
            .0,
        403
    );
    assert_eq!(page_request(address, "GET", "/", "").await.0, 403);
    assert_eq!(
        page_request(address, "GET", &format!("/?t={token}"), "")
            .await
            .0,
        200
    );
    let (status, body) =
        page_request(address, "GET", &format!("/api/artifacts?t={token}"), "").await;
    assert_eq!(status, 200);
    let everything: Value = serde_json::from_str(&body).expect("every machine's artifacts");
    assert_eq!(everything[0]["artifacts"][0]["artifact"]["id"], json!(id.0));
    let (status, body) = page_request(
        address,
        "GET",
        &format!("/api/search?t={token}&q=again"),
        "",
    )
    .await;
    assert_eq!(status, 200);
    let found: Value = serde_json::from_str(&body).expect("search results");
    assert_eq!(found[0]["id"], json!(id.0));
    // The page's bar reads the artifact as a listing.
    let (status, body) = page_request(
        address,
        "GET",
        &format!("/api/artifact/{}?t={token}", id.0),
        "",
    )
    .await;
    assert_eq!(status, 200);
    let listing: Value = serde_json::from_str(&body).expect("a listing");
    assert_eq!(listing["artifact"]["id"], json!(id.0));
    assert_eq!(listing["has_thread"], json!(true));
    let content = format!("/a/{}/content/1?key={}", id.0, artifact.frame_key);
    let (status, body) = page_request(address, "GET", &content, "").await;
    assert_eq!(status, 200);
    assert!(body.contains("Benchmarks</h1>"), "{body}");
    let with_token = format!("/a/{}/content/1?key={token}", id.0);
    assert_eq!(page_request(address, "GET", &with_token, "").await.0, 403);
    let raw = format!("/a/{}/raw/2?t={token}", id.0);
    let (status, body) = page_request(address, "GET", &raw, "").await;
    assert_eq!(
        (status, body.as_str()),
        (200, "# Benchmarks\n\nFaster, again.")
    );
    let download = format!("/a/{}/files/1/runs.csv?key={}", id.0, artifact.frame_key);
    let (status, body) = page_request(address, "GET", &download, "").await;
    assert_eq!((status, body.as_str()), (200, "run,ms\n1,20\n"));

    // A design: a topic with today's and two variants, by their pictures.
    let picture = |name: &str| {
        let path = server.project_dir.path().join(format!("{name}.svg"));
        std::fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg'/>").expect("picture");
        path
    };
    let (today, table, cards) = (picture("today"), picture("table"), picture("cards"));
    let design = client
        .tool(
            thread,
            "agentz_design_publish",
            json!({
                "title": "Plans page",
                "deviationReason": "the test publishes what it needs",
                "topics": [{
                    "title": "The plans page",
                    "today": {"picture": today},
                    "variants": [
                        {"name": "Compare table", "picture": table, "good": "Every limit"},
                        {"name": "Three cards", "picture": cards},
                    ],
                    "recommended": "B",
                }],
            }),
        )
        .await;
    let design_id = ArtifactId(design["artifactId"].as_str().expect("an id").to_string());
    let (status, body) = page_request(
        address,
        "GET",
        &format!("/api/design/{}?t={token}", design_id.0),
        "",
    )
    .await;
    assert_eq!(status, 200);
    let shown: Value = serde_json::from_str(&body).expect("a design");
    let topic = &shown["design"]["topics"][0];
    assert_eq!(topic["recommended"], json!("Three cards"));
    assert_eq!(topic["variants"][0]["picture"], json!("1-A.svg"));
    assert_eq!(topic["today"]["name"], json!("Today's"));

    // The page saves picks as they're made, and the agent reads them as text.
    let picks = json!({
        "id": design_id.0,
        "version": 1,
        "topic": 0,
        "picks": {"pick": "Three cards", "also": ["Compare table"], "comments": {"Three cards": "Shorter"}},
    });
    let picks_path = format!("/api/picks?t={token}");
    let (status, _) = page_request(address, "POST", &picks_path, &picks.to_string()).await;
    assert_eq!(status, 200);
    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": design_id.0}),
        )
        .await;
    let text = read["text"].as_str().expect("the picks as text");
    assert!(text.contains("1 of 1 decided, not submitted"), "{text}");
    assert!(
        text.contains(
            "**A. Compare table (also)**\n- Good: Every limit\n- Files: 1-A.svg (picture)\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("**B. Three cards (picked, recommended)**\n"),
        "{text}"
    );
    assert!(text.contains("- The user's comment: Shorter"), "{text}");
    // Each variant's files are named in the text, and their paths are in files.
    let files = read["files"].as_array().expect("the design's files");
    let table_path = files
        .iter()
        .find(|file| file["name"] == json!("1-A.svg"))
        .and_then(|file| file["path"].as_str())
        .expect("Compare table's picture by its path");
    assert_eq!(
        std::fs::read_to_string(table_path).expect("the picture"),
        "<svg xmlns='http://www.w3.org/2000/svg'/>"
    );

    // Submit marks it decided, and with Also send puts a short message in the thread.
    let submit = json!({"id": design_id.0, "version": 1, "send": true, "note": "Go with it"});
    let (status, _) = page_request(
        address,
        "POST",
        &format!("/api/submit?t={token}"),
        &submit.to_string(),
    )
    .await;
    assert_eq!(status, 200);
    client
        .wait_until(|client| {
            client.user_messages(thread).iter().any(|message| {
                message.contains(&format!("(agentz://artifact/{}/1)", design_id.0))
                    && message.contains("Submitted: picked B, also A")
                    && message.ends_with(" Go with it")
            })
        })
        .await;
    let decided = |client: &TestClient| {
        client.artifacts().and_then(|artifacts| {
            let design = artifacts
                .artifacts
                .iter()
                .find(|artifact| artifact.id == design_id)?;
            Some(design.design.as_ref()?.status())
        })
    };
    client
        .wait_until(|client| decided(client).as_deref() == Some("Decided"))
        .await;

    // Published again without Compare table, the picks carry over but its Also doesn't, and
    // the design waits for a Submit again.
    let v2 = client
        .tool(
            thread,
            "agentz_design_publish",
            json!({
                "title": "Plans page",
                "deviationReason": "the test publishes what it needs",
                "artifactId": design_id.0,
                "topics": [{
                    "title": "The plans page",
                    "variants": [{"name": "Three cards", "picture": cards}],
                }],
            }),
        )
        .await;
    assert_eq!(v2["version"], json!(2));
    assert_eq!(v2["picksCarriedOverFrom"], json!(1));
    assert_eq!(v2["variantsGone"], json!(["A. Compare table"]));
    client
        .wait_until(|client| decided(client).as_deref() == Some("1 of 1 decided"))
        .await;

    // Deleted, it's gone from the list and its page.
    client.ok(Request::DeleteArtifact(id.clone())).await;
    client
        .wait_until(|client| {
            client
                .artifacts()
                .is_some_and(|artifacts| artifacts.artifacts.len() == 1)
        })
        .await;
    assert_eq!(page_request(address, "GET", &content, "").await.0, 404);
}

/// A fake `proton` CLI in a folder of its own: signed in as `alex@example.com`, with one
/// computer whose state is kept in a file, so `start` and `stop` change what `list` says, and
/// `create scratch` with a key adds a second. A `balance` file there replaces what `balance`
/// prints.
#[cfg(unix)]
fn fake_proton_cli() -> (tempfile::TempDir, std::ffi::OsString) {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = tempfile::tempdir().expect("temp dir");
    let state = folder.path().join("state");
    std::fs::write(&state, "stopped").expect("writes the state");
    let script = format!(
        r#"#!/bin/sh
echo "$*" >> '{log}'
case "$*" in
  "--version") echo "proton 0.1.2" ;;
  "whoami") echo "alex@example.com" ;;
  "list --json") printf '[{{"id": "c-1", "name": "devbox-3", "state": "%s", "vcpus": 8, "error": "", "public_ssh": {{"hostname": "ssh.proton.computer", "port": 22021, "enabled": 1}}}}%s]' "$(cat '{state}')" "$(cat '{created}' 2>/dev/null)" ;;
  "create scratch --yes --key "*) printf ', {{"id": "c-2", "name": "scratch", "state": "running"}}' > '{created}' ;;
  "balance") cat '{balance}' 2>/dev/null || printf 'Shared Cube balance: $24.27\nProton runtime: 26.78 hours · deducted $0.7336\n' ;;
  "start c-1 --yes") echo running > '{state}'; echo "  start: succeeded" >&2 ;;
  "stop c-1") echo stopped > '{state}' ;;
  "ssh-config c-1") printf 'Host proton-devbox-3\n  HostName ssh.proton.computer\n  User ubuntu\n  Port 22021\n' ;;
  "show c-1 --json") printf '{{"machine": {{"id": "c-1", "name": "devbox-3", "state": "%s", "last_activity": 1792244584.5}}, "operations": [{{"action": "start", "status": "succeeded", "finished": 1792244584.5}}]}}' "$(cat '{state}')" ;;
  "keys c-1 --key "*) echo "  replaced 1 key" ;;
  *) echo "proton: unknown command: $*" >&2; exit 1 ;;
esac
"#,
        log = folder.path().join("log").display(),
        state = state.display(),
        created = folder.path().join("created").display(),
        balance = folder.path().join("balance").display(),
    );
    let program = folder.path().join("proton");
    std::fs::write(&program, script).expect("writes the CLI");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
        .expect("makes it runnable");
    // `sh`, `cat` and `printf` from the system.
    let path = std::ffi::OsString::from(format!("{}:/bin:/usr/bin", folder.path().display()));
    (folder, path)
}

#[cfg(unix)]
fn cloud_snapshot(client: &TestClient) -> Option<agentz_protocol::cloud::CloudSnapshot> {
    client.events.iter().rev().find_map(|event| match event {
        Event::Cloud(snapshot) => Some(snapshot.clone()),
        _ => None,
    })
}

/// Once an app asks, this Mac's server looks for the providers' CLIs and runs them: Proton
/// signed in, with its computer and balance. It starts a computer through the CLI, skipping the
/// CLI's own price question, lists it again after, and gives the computer's SSH options. It
/// makes a computer with agentZ's own key, made then, and answers with it. A computer's page
/// reads when it started, and replaces its SSH keys, keeping agentZ's. Once the key is made, it
/// reaches computers with it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn finds_cloud_providers_and_changes_their_machines() {
    use agentz_protocol::cloud::{
        CloudState, CloudUsage, CreateMachine, Lifecycle, MachineAction, Provider, ProviderStatus,
        SshOptions,
    };

    let Some(command) = mock_agent() else {
        return;
    };
    let (cli, path) = fake_proton_cli();
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.cloud_path = Some(path),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.ok(Request::CheckCloud).await;
    let cloud = cloud_snapshot(&client).expect("the providers were sent");
    assert!(!cloud.checking);
    let proton = cloud.provider(Provider::Proton).expect("Proton");
    assert_eq!(
        proton.status,
        ProviderStatus::SignedIn {
            version: "0.1.2".into(),
            account: "alex@example.com".into(),
        }
    );
    assert_eq!(proton.machines.len(), 1);
    assert_eq!(proton.machines[0].state, CloudState::Stopped);
    assert!(matches!(
        proton.usage,
        Some(CloudUsage::Balance {
            balance_micro_usd: Some(24_270_000),
            ..
        })
    ));

    client
        .ok(Request::ChangeCloudMachine {
            provider: Provider::Proton,
            machine: "c-1".into(),
            change: Lifecycle::Start,
        })
        .await;
    client
        .wait_until(|client| {
            cloud_snapshot(client)
                .and_then(|cloud| cloud.machine(Provider::Proton, "c-1").cloned())
                .is_some_and(|machine| machine.state == CloudState::Running)
        })
        .await;
    let options = client
        .ok(Request::CloudSshOptions {
            provider: Provider::Proton,
            machine: "c-1".into(),
        })
        .await;
    assert_eq!(
        options,
        Response::SshOptions(SshOptions {
            host_name: "ssh.proton.computer".into(),
            port: Some(22021),
            user: Some("ubuntu".into()),
            options: Vec::new(),
        })
    );
    let Response::CloudMachineDetails(details) = client
        .ok(Request::CloudMachineDetails {
            provider: Provider::Proton,
            machine: "c-1".into(),
        })
        .await
    else {
        panic!("not its details");
    };
    assert!(details.started_at.is_some());
    let key = cli.path().join("id_ed25519.pub");
    assert_eq!(
        client
            .ok(Request::CloudMachineAction {
                provider: Provider::Proton,
                machine: "c-1".into(),
                action: MachineAction::ReplaceSshKeys(vec![key.clone()]),
            })
            .await,
        Response::Ok
    );
    let Response::CloudMachineCreated(created) = client
        .ok(Request::CreateCloudMachine {
            provider: Provider::Proton,
            machine: CreateMachine {
                name: "scratch".into(),
            },
        })
        .await
    else {
        panic!("not a machine");
    };
    assert_eq!(created.id, "c-2");
    client
        .wait_until(|client| {
            cloud_snapshot(client).is_some_and(|cloud| {
                cloud.machine(Provider::Proton, "c-2").is_some()
                    && cloud
                        .provider(Provider::Proton)
                        .is_some_and(|proton| proton.changing.is_empty())
            })
        })
        .await;
    let own_key = server.data_dir.path().join("cloud").join("id_ed25519");
    let own_public = server.data_dir.path().join("cloud").join("id_ed25519.pub");
    assert!(own_public.is_file(), "agentZ's key was made");
    let Response::SshOptions(options) = client
        .ok(Request::CloudSshOptions {
            provider: Provider::Proton,
            machine: "c-1".into(),
        })
        .await
    else {
        panic!("not SSH options");
    };
    assert_eq!(
        options.options.first(),
        Some(&("IdentityFile".to_string(), own_key.display().to_string()))
    );
    let log = std::fs::read_to_string(cli.path().join("log")).expect("the CLI ran");
    assert!(log.lines().any(|line| line == "start c-1 --yes"), "{log}");
    let made = format!("create scratch --yes --key {}", own_public.display());
    assert!(log.lines().any(|line| line == made), "{log}");
    let replaced = format!(
        "keys c-1 --key {} --key {}",
        key.display(),
        own_public.display()
    );
    assert!(log.lines().any(|line| line == replaced), "{log}");
    // Kept for after a restart.
    let saved = std::fs::read_to_string(server.data_dir.path().join("cloud.json"))
        .expect("cloud.json was written");
    assert!(saved.contains("devbox-3"));
}

/// This Mac's server stops a Proton computer once nothing has worked on it or had it open for
/// as long as its Stop when idle says, and doesn't tell of that stop. It tells of a stop it
/// didn't ask for, naming what was working, and of a balance that runs out within a day, once,
/// until an app dismisses them.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn stops_idle_cloud_machines_and_tells_of_what_their_provider_did() {
    use agentz_protocol::cloud::{CloudActivity, CloudState, MachineAction, NoticeKind, Provider};

    let Some(command) = mock_agent() else {
        return;
    };
    let (cli, path) = fake_proton_cli();
    let state = cli.path().join("state");
    std::fs::write(&state, "running").expect("writes the state");
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.cloud_path = Some(path),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let working = |working: &[&str]| {
        Request::ReportCloudActivity(vec![CloudActivity {
            provider: Provider::Proton,
            machine: "c-1".into(),
            working: working.iter().map(|title| title.to_string()).collect(),
            open: false,
        }])
    };
    let stop_when_idle = |after: Option<Duration>| Request::CloudMachineAction {
        provider: Provider::Proton,
        machine: "c-1".into(),
        action: MachineAction::StopWhenIdle(after),
    };
    let machine_state = |client: &TestClient| {
        cloud_snapshot(client)
            .and_then(|cloud| cloud.machine(Provider::Proton, "c-1").cloned())
            .map(|machine| machine.state)
    };

    // A thread works on it, so it runs on.
    client.ok(working(&["Fix the login bug"])).await;
    client.ok(Request::CheckCloud).await;
    client.ok(stop_when_idle(Some(Duration::ZERO))).await;
    client.ok(Request::CheckCloud).await;
    assert_eq!(machine_state(&client), Some(CloudState::Running));
    let cloud = cloud_snapshot(&client).expect("the providers were sent");
    let proton = cloud.provider(Provider::Proton).expect("Proton");
    assert_eq!(proton.stop_when_idle.get("c-1"), Some(&Duration::ZERO));
    assert_eq!(cloud.notices, Vec::new());

    // Once nothing works on it, it's stopped, and that isn't told of.
    client.ok(working(&[])).await;
    client
        .wait_until(|client| machine_state(client) == Some(CloudState::Stopped))
        .await;
    let log = std::fs::read_to_string(cli.path().join("log")).expect("the CLI ran");
    assert!(log.lines().any(|line| line == "stop c-1"), "{log}");
    client.ok(Request::CheckCloud).await;
    assert_eq!(
        cloud_snapshot(&client).expect("the providers").notices,
        Vec::new()
    );

    // Proton suspends it while a thread works on it: that's told, naming the thread.
    client.ok(stop_when_idle(None)).await;
    std::fs::write(&state, "running").expect("writes the state");
    client.ok(working(&["Fix the login bug"])).await;
    client.ok(Request::CheckCloud).await;
    std::fs::write(&state, "suspended").expect("writes the state");
    client.ok(Request::CheckCloud).await;
    let cloud = cloud_snapshot(&client).expect("the providers");
    let kinds: Vec<_> = cloud.notices.iter().map(|notice| &notice.kind).collect();
    assert_eq!(
        kinds,
        [&NoticeKind::Stopped {
            machine: "c-1".into(),
            name: "devbox-3".into(),
            state: CloudState::Suspended,
            working: vec!["Fix the login bug".into()],
        }]
    );

    // With $0.30 left, the running computer lasts about 11 hours: that's told once.
    std::fs::write(
        cli.path().join("balance"),
        "Shared Cube balance: $0.30\nProton runtime: 26.78 hours · deducted $0.7336\n",
    )
    .expect("writes the balance");
    std::fs::write(&state, "running").expect("writes the state");
    client.ok(Request::CheckCloud).await;
    client.ok(Request::CheckCloud).await;
    let cloud = cloud_snapshot(&client).expect("the providers");
    let low: Vec<_> = cloud
        .notices
        .iter()
        .filter_map(|notice| match &notice.kind {
            NoticeKind::LowBalance {
                balance_micro_usd,
                hours_left,
                running,
            } => Some((*balance_micro_usd, *hours_left, running.clone())),
            NoticeKind::Stopped { .. } => None,
        })
        .collect();
    let [(balance, hours_left, running)] = &low[..] else {
        panic!("not one low-balance notice: {:?}", cloud.notices);
    };
    assert_eq!(*balance, 300_000);
    assert!((10.0..12.0).contains(hours_left), "{hours_left}");
    assert_eq!(running, &["devbox-3".to_string()]);
    assert_eq!(cloud.last_notice, 2);

    // Dismissed, they're gone.
    client
        .ok(Request::DismissCloudNotices(cloud.last_notice))
        .await;
    assert_eq!(
        cloud_snapshot(&client).expect("the providers").notices,
        Vec::new()
    );
}
