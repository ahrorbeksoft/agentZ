//! The server driven over in-memory streams, with `agent_thread`'s mock agent.
//!
//! The helpers every test uses (`TestServer`, `TestClient`, the mock agent, …) are here;
//! the tests are grouped by topic in the modules below.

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
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::terminal::{
    TerminalCommand, TerminalFrame, TerminalInput, TerminalKey, TerminalPoint,
    TerminalSelectionKind, TerminalSelectionUpdate,
};
use agentz_protocol::thread::{
    ConnectionStatus, Entry, FailedMessage, HandoffSource, HeldBodies, LoginInput, LostHistory,
    ModeSwitch, QueueRefusal, QueuedMessage, SessionRestore, ThreadView, api_key_meta, hold_bodies,
    hold_calls, hold_page, hold_window, login_input,
};
use agentz_protocol::withheld::{Values, ValuesOf};
use agentz_protocol::workspace::{WorkspaceChoice, WorkspaceRemoval};
use agentz_protocol::{
    AgentSettingsChange, ClientHello, ClientKind, ClientMessage, ConnectionId, ErrorResponse,
    Event, FilesOf, MachineKind, PROTOCOL_VERSION, PeerCheckout, PeerCheckouts, PeerMachine, Peers,
    PromptPart, Request, Response, ServerMessage, ServerWelcome, ToolCaller, ToolResult,
    read_message, write_message,
};
use futures::FutureExt as _;
use projects::{
    ProjectId, ProjectsSnapshot, RemoteThread, TaskEnd, ThreadCreator, ThreadId, TurnFailure,
    WorkspaceKind,
};
use registry::AgentCommand;
use serde_json::{Value, json};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

use crate::{CustomAgent, ServerConfig, ServerHandle};

mod account_homes;
mod account_sync;
mod accounts;
mod agent_resume;
mod agent_updates;
mod agents;
mod approvals;
mod artifacts;
mod branch_names;
mod browser_files;
mod catalog;
mod compacted_switch;
#[cfg(unix)]
mod connected_apps;
#[cfg(unix)]
mod dead_connections;
mod diffs;
#[cfg(unix)]
mod drawer_terminals;
mod failed_turns;
mod fusion;
mod github_skills;
mod https_exit;
mod instructions;
#[cfg(target_os = "linux")]
mod left_running;
mod logins;
mod machine_load;
mod machines;
mod mcp_auth;
mod mcp_cards;
mod mcp_proxy;
mod message_edits;
mod message_search;
mod message_secrets;
mod mid_turn;
mod network;
mod orchestration_instructions;
mod paused_accounts;
// Its tests make symbolic links.
#[cfg(unix)]
mod pasture_cleanup;
mod project_details;
mod project_skills;
mod project_tools;
mod queued_messages;
mod restarts;
mod secret_requests;
mod server;
mod sessions;
// Its commands are shell commands.
#[cfg(unix)]
mod setup_commands;
mod skills_found;
mod snoozed_and_archived;
mod storage;
mod subagents;
mod synced_exits;
mod task_results;
mod task_scheduling;
mod task_switch;
mod task_waiting;
mod tasks;
mod terminal_threads;
#[cfg(unix)]
mod terminals;
mod thread_moves;
mod thread_resume;
mod thread_streaming;
mod thread_tools;
mod thread_watching;
mod thread_windows;
mod threads;
// Their title CLIs are shell scripts.
#[cfg(unix)]
mod titles;
mod turns;
mod unreadable_files;
#[cfg(unix)]
mod updates;
// The apps' stand-in servers are shell scripts.
#[cfg(unix)]
mod updates_with_app;
mod usage;
mod usage_stats;
mod withheld_values;
mod workspace_setups;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod workspace_shells;
mod workspaces;

/// How long a test waits for what should happen: what a failing test takes to say so, not
/// what a passing one waits. CI's macOS runners have three cores, and on a Mac running the
/// suite several times at once a turn's checkpoints (a few dozen `git` runs, flushed to disk)
/// took 9 seconds.
const TIMEOUT: Duration = Duration::from_secs(30);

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
            releases_url: "http://127.0.0.1:9".into(),
            machine_app: crate::self_update::MachineApp::none(),
            shell_environment_ready: futures::future::ready(()).boxed().shared(),
            custom_agents,
            agent_control,
            hands_pages_to_clients: false,
            terminal_shell: Some("/bin/sh".into()),
            // Never the user's own agents' files.
            agent_cli_home: Some(data_dir.path().to_path_buf()),
            title_generation_path: None,
            keep_awake: Vec::new(),
            restarts_to_update: false,
            #[cfg(unix)]
            listener: None,
            #[cfg(unix)]
            handed_over: None,
        };
        configure(&mut config);
        give_the_mock_an_account(data_dir.path());
        // A server stopped in this process still holds its pages port, which the next one on
        // its folder would try to bind for 5 seconds before taking another.
        let mut pages = crate::artifacts::PagesConfig::load(data_dir.path()).expect("loads");
        pages.port = 0;
        pages.save(data_dir.path()).expect("saves");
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

    /// A client that isn't the app — cards, app calls and undos aren't its.
    async fn connect_as(&self, kind: ClientKind) -> TestClient {
        TestClient::connect_as(&self.handle, kind).await
    }
}

struct TestClient {
    reader: ReadHalf<DuplexStream>,
    writer: WriteHalf<DuplexStream>,
    welcome: ServerWelcome,
    next_id: u64,
    projects: Option<ProjectsSnapshot>,
    threads: BTreeMap<ConnectionId, ThreadView>,
    /// What's left out of the calls it holds cut short, as the app keeps it.
    held_bodies: BTreeMap<ConnectionId, HeldBodies>,
    /// Whether it asks for the bodies of the calls that come cut short as it waits, so its
    /// copy is the whole conversation (the default); off to watch a call held cut short.
    whole_bodies: bool,
    /// Each thread's copy's id on the server and its revision, to resume from.
    copies: BTreeMap<ConnectionId, (u64, u64)>,
    terminals: BTreeMap<TerminalKey, TerminalFrame>,
    events: Vec<Event>,
    /// The accounts, from the session's snapshot and the updates since.
    accounts: BTreeMap<AgentId, AgentAccounts>,
}

impl TestClient {
    async fn connect(server: &ServerHandle) -> Self {
        Self::connect_with_version(server, PROTOCOL_VERSION).await
    }

    async fn connect_as(server: &ServerHandle, kind: ClientKind) -> Self {
        Self::connect_with_hello(server, PROTOCOL_VERSION, kind).await
    }

    async fn connect_with_version(server: &ServerHandle, protocol_version: u32) -> Self {
        Self::connect_with_hello(server, protocol_version, ClientKind::App).await
    }

    async fn connect_with_hello(
        server: &ServerHandle,
        protocol_version: u32,
        client_kind: ClientKind,
    ) -> Self {
        Self::connect_on(server, protocol_version, client_kind, 1 << 20).await
    }

    /// Connects on a pipe that holds `buffer` bytes, as a slow link does.
    async fn connect_through(server: &ServerHandle, buffer: usize) -> Self {
        Self::connect_on(server, PROTOCOL_VERSION, ClientKind::App, buffer).await
    }

    async fn connect_on(
        server: &ServerHandle,
        protocol_version: u32,
        client_kind: ClientKind,
        buffer: usize,
    ) -> Self {
        let (client, server_side) = tokio::io::duplex(buffer);
        server.serve(server_side);
        let (mut reader, mut writer) = tokio::io::split(client);
        let hello = ClientHello {
            protocol_version,
            client_version: "0.0.0-test".into(),
            client_kind,
            bare: false,
            machine: None,
            compress: false,
            over_ssh: false,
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
            held_bodies: BTreeMap::new(),
            whole_bodies: true,
            copies: BTreeMap::new(),
            terminals: BTreeMap::new(),
            events: Vec::new(),
            accounts: BTreeMap::new(),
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
                    } if response_id == id => {
                        if let Ok(Response::Session(session)) = &result {
                            self.accounts = session.accounts.clone();
                        }
                        return result;
                    }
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

    /// What the form of Settings that shows them is sent.
    async fn setting_values(&mut self, of: ValuesOf) -> Vec<(String, String)> {
        match self.ok(Request::SettingValues(of)).await {
            Response::SettingValues(Values(values)) => values,
            response => panic!("unexpected response: {response:?}"),
        }
    }

    async fn subscribe_thread(&mut self, connection: ConnectionId) {
        let window = match self.ok(Request::SubscribeThread(connection)).await {
            Response::Thread(window) => window,
            response => panic!("unexpected response: {response:?}"),
        };
        // The tests read the whole conversation, as the server has it: older pages and the
        // bodies the window left out are asked for, as the app does when it shows them.
        let mut start = window.page.start;
        // In now: updates that come meanwhile apply to it.
        let (held, bodies) = hold_window(&window);
        self.threads.insert(connection, held);
        self.held_bodies.insert(connection, bodies);
        self.copies.insert(connection, (window.copy, 0));
        while start > 0 {
            let page = match self
                .ok(Request::ThreadEntries {
                    connection,
                    before: start,
                    from: None,
                })
                .await
            {
                Response::ThreadEntries(page) => page,
                response => panic!("unexpected response: {response:?}"),
            };
            let held = self.threads.get_mut(&connection).expect("subscribed");
            let bodies = self.held_bodies.entry(connection).or_default();
            hold_page(held, bodies, &page);
            self.note_revision(connection, page.revision);
            start = page.start;
        }
        let elided: Vec<usize> = self.held_bodies[&connection].keys().copied().collect();
        if !elided.is_empty() {
            match self
                .ok(Request::ToolCallBodies {
                    connection,
                    entries: elided,
                })
                .await
            {
                Response::ToolCallBodies { calls, revision } => {
                    let held = self.threads.get_mut(&connection).expect("subscribed");
                    let bodies = self.held_bodies.entry(connection).or_default();
                    hold_calls(held, bodies, &calls);
                    self.note_revision(connection, revision);
                }
                response => panic!("unexpected response: {response:?}"),
            }
        }
    }

    /// Asks for the bodies of the calls it holds cut short (calls added after it subscribed
    /// come so), as the app does when it shows them.
    async fn take_whole_bodies(&mut self) {
        if !self.whole_bodies {
            return;
        }
        // Calls that come while it asks are asked for too.
        for _ in 0..10 {
            let cut: Vec<(ConnectionId, Vec<usize>)> = self
                .held_bodies
                .iter()
                .filter(|(_, bodies)| !bodies.is_empty())
                .map(|(connection, bodies)| (*connection, bodies.keys().copied().collect()))
                .collect();
            if cut.is_empty() {
                return;
            }
            self.take_bodies(cut).await;
        }
    }

    async fn take_bodies(&mut self, cut: Vec<(ConnectionId, Vec<usize>)>) {
        for (connection, entries) in cut {
            // A thread still reading its conversation answers with an error: its bodies are
            // asked for again on the next wait.
            if let Ok(Response::ToolCallBodies { calls, revision }) = self
                .request(Request::ToolCallBodies {
                    connection,
                    entries,
                })
                .await
                && let Some(held) = self.threads.get_mut(&connection)
            {
                let bodies = self.held_bodies.entry(connection).or_default();
                hold_calls(held, bodies, &calls);
                self.note_revision(connection, revision);
            }
        }
    }

    /// The copy of `connection` is at `revision` now, if the server keeps one.
    fn note_revision(&mut self, connection: ConnectionId, revision: u64) {
        if let Some((_, kept)) = self.copies.get_mut(&connection) {
            *kept = (*kept).max(revision);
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
                    hold_bodies(self.held_bodies.entry(*connection).or_default(), update);
                    self.note_revision(*connection, update.revision);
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
            Event::Accounts(update) => update.clone().apply(&mut self.accounts),
            _ => {}
        }
        self.events.push(event);
    }

    /// Reads events until `done` holds.
    async fn wait_until(&mut self, done: impl Fn(&Self) -> bool) {
        let waited = tokio::time::timeout(TIMEOUT, async {
            loop {
                self.take_whole_bodies().await;
                if done(self) {
                    break;
                }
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
                Event::Accounts(update) => Some(update),
                _ => None,
            })
            .is_some()
            .then(|| self.accounts.get(&AgentId::new(agent_id)).cloned())
            .flatten()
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

                config_options: Vec::new(),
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
        r#"{"mock": {"accounts": [{"id": 1}], "last_id": 1}}"#,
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
        commands_folders: Vec::new(),
        project_skills_folders: vec![".mock/skills".into()],
        project_instructions: vec!["AGENTS.md".into()],
        instructions_file: Some(".mock/AGENTS.md".into()),
        login_check: crate::LoginCheck::Session,
        reader: None,
        key_login: Some(crate::KeyLogin {
            method: "mock-env-key".into(),
            variable: "MOCK_API_KEY".into(),
            reader: None,
        }),
        usage_page: None,
        no_usage_polling: false,
        history: None,
        login_sync: crate::accounts::LoginSync::KeyAccounts,
        model_grammar: agentz_protocol::models::ModelGrammar::Plain,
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

/// The mock agent's home for an agentZ account, with a login of its own.
fn account_home(data_dir: &Path, account: AccountId) -> PathBuf {
    let home = data_dir.join("accounts/mock").join(account.to_string());
    std::fs::create_dir_all(&home).expect("create the account's home");
    std::fs::write(home.join("email"), "work@example.com").expect("give it its own login");
    home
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

                config_options: Vec::new(),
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

fn task_id(result: &Value) -> ThreadId {
    ThreadId(result["threadId"].as_u64().expect("a task id"))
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
        if option.id.0.as_ref() != config_id {
            return None;
        }
        match &option.kind {
            acp::SessionConfigKind::Select(select) => Some(select.current_value.0.to_string()),
            acp::SessionConfigKind::Boolean(boolean) => Some(boolean.current_value.to_string()),
            _ => None,
        }
    })
}

impl TestClient {
    /// Sends a prompt and waits for the turn, checkpoints included, to end.
    async fn prompt_and_wait(&mut self, thread_id: ThreadId, text: &str) {
        let connection = ConnectionId::Thread(thread_id);
        let before = self.user_messages(thread_id).len();
        self.ok(Request::Prompt {
            connection,
            prompt: PromptPart::text(text),
            message_id: None,
        })
        .await;
        self.wait_until(|client| {
            client.user_messages(thread_id).len() > before
                && !client.thread(connection).is_working()
        })
        .await;
    }

    async fn thread_diff(&mut self, thread_id: ThreadId, scope: DiffScope) -> ThreadDiff {
        match self
            .ok(Request::ThreadDiff {
                thread_id,
                scope,
                known: None,
            })
            .await
        {
            Response::ThreadDiff(diff) => diff,
            response => panic!("unexpected response: {response:?}"),
        }
    }
}

/// Runs git without the machine's own settings and `GIT_DIR`, as the server's own runs in tests
/// do: a signing key there would be asked for, and a hook's variables name another repository.
async fn git(dir: &std::path::Path, args: &[&str]) -> String {
    crate::git::git(dir, args, &[])
        .await
        .unwrap_or_else(|error| panic!("{error:#}"))
}

/// Makes `dir` a repository on `main`, its first commit what's in it and `files`.
async fn make_repository(dir: &std::path::Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        std::fs::write(file, text).expect("a file");
    }
    git(dir, &["init", "-q", "-b", "main"]).await;
    git(dir, &["config", "user.name", "Test"]).await;
    git(dir, &["config", "user.email", "test@example.com"]).await;
    git(dir, &["add", "."]).await;
    git(dir, &["commit", "-q", "--allow-empty", "-m", "first"]).await;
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

impl TestClient {
    /// Starts a "permission" turn, which waits for its answer.
    async fn start_waiting_turn(&mut self, thread_id: ThreadId) {
        let connection = ConnectionId::Thread(thread_id);
        self.ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("permission"),
            message_id: None,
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
            message_id: None,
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
answer = {{"title": {title:?}, "text": {text:?}, "needsRefinement": False}}
if "--output-last-message" in args:
    with open(args[args.index("--output-last-message") + 1], "w") as output:
        output.write(json.dumps(answer))
else:
    print(json.dumps({{"type": "result", "structured_output": answer}}))
"#,
        calls = calls.to_string_lossy(),
        title = format!("\"{title}\""),
        text = title,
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
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).len() > replies
        })
        .await;
}
