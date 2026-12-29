#![cfg(unix)]

//! Agents' login pages, which the mock agent opens with `xdg-open`: agentZ's own (the real
//! `agentz-server open-url`). On a machine reached over SSH, the page reaches the clients instead
//! of a browser there, and the browser's redirect to the agent's callback then logs it in. So
//! does a login started from another computer on any machine, and the address the browser
//! ended on, pasted back, completes it. On every machine, a session opens no login page nobody
//! asked for.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{ConnectionStatus, ThreadView};
use agentz_protocol::{ClientKind, ConnectionId, Event, Request, Response};
use agentz_server::{AgentControl, AgentDescription, CustomAgent, ServerConfig, ServerHandle};
use futures::channel::mpsc;
use futures::{FutureExt as _, StreamExt as _};
use registry::AgentCommand;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const TIMEOUT: Duration = Duration::from_secs(20);
const SERVER: &str = env!("CARGO_BIN_EXE_agentz-server");

/// The mock agent, which needs a login: `login` in its account's home.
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
        env: [
            ("MOCK_LOGIN_FILE".to_string(), "login".to_string()),
            ("MOCK_BROWSER_OPEN".to_string(), "1".to_string()),
        ]
        .into_iter()
        .collect(),
        env_remove: Vec::new(),
    })
}

/// The account agentZ runs the mock agent on.
const ACCOUNT: AccountId = AccountId(1);

/// A server with the mock agent on an account, and an app connected to it.
struct TestServer {
    server: ServerHandle,
    socket: PathBuf,
    client: agentz_client::Connection,
    events: mpsc::UnboundedReceiver<Event>,
}

impl TestServer {
    /// `hands_pages_to_clients` as on a machine reached over SSH.
    async fn start(data_dir: &Path, command: AgentCommand, hands_pages_to_clients: bool) -> Self {
        let agents = data_dir.join("agents");
        std::fs::create_dir_all(&agents).expect("create agents");
        std::fs::write(
            agents.join("accounts.json"),
            serde_json::json!({"mock": {"accounts": [{"id": ACCOUNT.0}], "last_id": ACCOUNT.0}})
                .to_string(),
        )
        .expect("write accounts.json");
        let accounts = AgentDescription {
            home_variables: BTreeMap::from([("MOCK_HOME".into(), String::new())]),
            ..AgentDescription::default()
        };
        let socket = data_dir.join("server.sock");
        let runtime = tokio::runtime::Handle::current();
        let server = agentz_server::start(
            runtime.clone(),
            ServerConfig {
                data_dir: data_dir.to_path_buf(),
                version: "0.0.0-test".into(),
                http_client: Arc::new(http_client::BlockedHttpClient),
                releases_url: "http://127.0.0.1:9".into(),
                machine_app: agentz_server::self_update::MachineApp::none(),
                shell_environment_ready: futures::future::ready(()).boxed().shared(),
                custom_agents: BTreeMap::from_iter([(
                    AgentId::new("mock"),
                    CustomAgent {
                        name: "Mock".into(),
                        command,
                        info: None,
                        accounts: Some(accounts),
                    },
                )]),
                agent_control: Some(AgentControl {
                    executable: PathBuf::from(SERVER),
                    socket: socket.clone(),
                }),
                hands_pages_to_clients,
                terminal_shell: Some("/bin/sh".into()),
                agent_cli_home: None,
                title_generation_path: None,
                keep_awake: Vec::new(),
                restarts_to_update: false,
                listener: None,
                handed_over: None,
            },
        )
        .expect("server starts");
        let listener = tokio::net::UnixListener::bind(&socket).expect("listen");
        let accepting = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                accepting.serve(stream);
            }
        });

        let (client, mut client_events) =
            agentz_client::connect_local(&runtime, &socket, ClientKind::App, "0.0.0-test".into())
                .await
                .expect("connect");
        let (event_sender, events) = mpsc::unbounded();
        tokio::spawn(async move {
            while let Some(event) = client_events.next().await {
                event_sender.unbounded_send(event).ok();
            }
        });
        Self {
            server,
            socket,
            client,
            events,
        }
    }

    /// Starts a thread in a project at `project_dir`, as a new thread's draft does.
    async fn start_thread(&self, project_dir: &Path) -> (ConnectionId, ThreadView) {
        let Response::ProjectAdded(project_id) = self
            .client
            .request(Request::AddProject {
                path: project_dir.to_path_buf(),
            })
            .await
            .expect("add a project")
        else {
            panic!("expected a project");
        };
        let Response::ThreadCreated(thread_id) = self
            .client
            .request(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: Default::default(),

                config_options: Vec::new(),
            })
            .await
            .expect("create a thread")
        else {
            panic!("expected a thread");
        };
        let connection = ConnectionId::Thread(thread_id);
        (connection, self.subscribe(connection).await)
    }

    /// Opens the agent on its account as its settings do.
    async fn open_login_session(&self) -> (ConnectionId, ThreadView) {
        let Response::LoginSessionOpened(login_session_id) = self
            .client
            .request(Request::OpenLoginSession {
                agent_id: AgentId::new("mock"),
                account: Some(ACCOUNT),
            })
            .await
            .expect("open the agent")
        else {
            panic!("expected a login session");
        };
        let connection = ConnectionId::LoginSession(login_session_id);
        (connection, self.subscribe(connection).await)
    }

    async fn subscribe(&self, connection: ConnectionId) -> ThreadView {
        let Response::Thread(window) = self
            .client
            .request(Request::SubscribeThread(connection))
            .await
            .expect("subscribe")
        else {
            panic!("expected the connection");
        };
        let view = window.into_view();
        view
    }

    async fn wait_until(
        &mut self,
        connection: ConnectionId,
        view: &mut ThreadView,
        done: impl Fn(&ThreadView) -> bool,
    ) {
        tokio::time::timeout(TIMEOUT, async {
            while !done(view) {
                match self.events.next().await {
                    Some(Event::Thread {
                        connection: updated,
                        update,
                    }) if updated == connection => view.apply(update),
                    Some(_) => {}
                    None => panic!("the server closed the connection"),
                }
            }
        })
        .await
        .expect("timed out waiting for the agent");
    }

    /// Waits until the server has found the account logged in or out.
    async fn wait_for_login(&mut self, logged_in: bool) {
        let Response::Session(session) = self
            .client
            .request(Request::SubscribeSession)
            .await
            .expect("subscribe to the session")
        else {
            panic!("expected a session snapshot");
        };
        let mut found = session
            .accounts
            .get(&AgentId::new("mock"))
            .and_then(|accounts| accounts.logged_in(Some(ACCOUNT)));
        tokio::time::timeout(TIMEOUT, async {
            while found != Some(logged_in) {
                match self.events.next().await {
                    Some(Event::Accounts(update)) => {
                        if let Some(logged_in) = update
                            .changed
                            .get(&AgentId::new("mock"))
                            .and_then(|accounts| accounts.logged_in(Some(ACCOUNT)))
                        {
                            found = Some(logged_in);
                        }
                    }
                    Some(_) => {}
                    None => panic!("the server closed the connection"),
                }
            }
        })
        .await
        .expect("timed out waiting for the login check");
    }

    /// Makes the server's client one on another computer that reaches it over SSH, as the
    /// app does through `agentz-server proxy`: the server can't tell it from a local one but
    /// by its hello. Returns the local one, to keep it connected.
    async fn connect_from_another_computer(
        &mut self,
    ) -> (agentz_client::Connection, mpsc::UnboundedReceiver<Event>) {
        let stream = agentz_client::connect_local_stream(&self.socket)
            .await
            .expect("connect");
        let agentz_client::Started {
            connection,
            events: mut client_events,
            ..
        } = agentz_client::Connection::start(
            &tokio::runtime::Handle::current(),
            stream,
            agentz_client::Handshake {
                over_ssh: true,
                ..agentz_client::Handshake::new(ClientKind::App, "0.0.0-test".into(), TIMEOUT)
            },
        )
        .await
        .expect("the server welcomes it");
        let (event_sender, events) = mpsc::unbounded();
        tokio::spawn(async move {
            while let Some(event) = client_events.next().await {
                event_sender.unbounded_send(event).ok();
            }
        });
        (
            std::mem::replace(&mut self.client, connection),
            std::mem::replace(&mut self.events, events),
        )
    }

    async fn stop(self) {
        self.server.shut_down();
        tokio::time::timeout(TIMEOUT, self.server.stopped())
            .await
            .expect("the server stops");
    }
}

async fn wait_for_login_method(data_dir: &Path, expected: serde_json::Value) {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let login_method = std::fs::read(data_dir.join("agents/accounts.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .map(|accounts| {
                    accounts["mock"]["accounts"][0]["settings"]["login_method"].clone()
                });
            if login_method.as_ref() == Some(&expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("timed out waiting for the account settings");
}

/// A folder with an `xdg-open` that notes the page it's given in `opened` there: the real one,
/// next on the agent's `PATH` after agentZ's.
fn real_xdg_open() -> (tempfile::TempDir, PathBuf) {
    let real = tempfile::tempdir().expect("temp dir");
    let opened = real.path().join("opened");
    std::fs::write(
        real.path().join("xdg-open"),
        // Written aside and renamed into place, so a test polling for it never reads it
        // half-written.
        format!(
            "#!/bin/sh\necho \"$1\" > '{0}.part' && /bin/mv '{0}.part' '{0}'\n",
            opened.display()
        ),
    )
    .expect("write");
    std::fs::set_permissions(
        real.path().join("xdg-open"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .expect("make it executable");
    (real, opened)
}

/// What a browser does once the user logs in: it follows the redirect to the callback.
async fn follow_redirect(page: &str) -> String {
    let encoded = page
        .split_once("redirect_uri=")
        .map(|(_, rest)| rest.split('&').next().unwrap_or(rest))
        .expect("the page names its callback");
    let callback = encoded.replace("%3A", ":").replace("%2F", "/");
    let address = callback
        .strip_prefix("http://")
        .and_then(|rest| rest.split('/').next())
        .expect("an http callback");
    let mut stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("the agent waits on its callback");
    stream
        .write_all(b"GET /callback?code=from-the-browser HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .await
        .expect("request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("response");
    response
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_agents_hand_their_login_pages_to_the_clients() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let project_dir = tempfile::tempdir().expect("temp dir");
    let Some(command) = mock_agent() else {
        return;
    };
    let mut server = TestServer::start(data_dir.path(), command, true).await;
    let (connection, mut view) = server.open_login_session().await;
    server
        .wait_until(connection, &mut view, |view| {
            view.logged_in() == Some(false)
        })
        .await;

    // Outside a login, a thread's `xdg-open` is the real one, the next on the agent's `PATH`.
    let (thread, mut thread_view) = server.start_thread(project_dir.path()).await;
    server
        .wait_until(thread, &mut thread_view, |view| {
            view.status() != &ConnectionStatus::Connecting
        })
        .await;
    let (real, opened) = real_xdg_open();
    let browser_programs = data_dir.path().join("browser");
    let path = std::env::join_paths([browser_programs.as_path(), real.path()]).expect("PATH");
    let status = tokio::process::Command::new(browser_programs.join("xdg-open"))
        .arg("https://example.com/docs")
        .env("PATH", &path)
        .env("AGENTZ_SOCKET", &server.socket)
        .env(
            "AGENTZ_CONNECTION",
            agentz_server::browser::connection_to_string(thread),
        )
        .status()
        .await
        .expect("run xdg-open");
    assert!(status.success());
    assert_eq!(
        std::fs::read_to_string(&opened).expect("the real xdg-open ran"),
        "https://example.com/docs\n"
    );

    // While it logs in, the page goes to the clients, and nothing opens on its machine.
    std::fs::remove_file(&opened).expect("remove");
    server
        .client
        .request(Request::Authenticate {
            connection,
            method_id: acp::AuthMethodId::new("mock-browser-open-login"),
            meta: None,
        })
        .await
        .expect("authenticate");
    server
        .wait_until(connection, &mut view, |view| view.login_page().is_some())
        .await;
    let page = view.login_page().expect("the page").to_string();
    assert!(page.starts_with("https://example.com/login?redirect_uri=http%3A%2F%2F127.0.0.1%3A"));
    assert!(!opened.exists());

    let response = follow_redirect(&page).await;
    assert!(response.starts_with("HTTP/1.0 200"), "{response}");
    server
        .wait_until(connection, &mut view, |view| {
            !view.is_authenticating() && view.logged_in() == Some(true)
        })
        .await;
    assert_eq!(view.login_page(), None);

    // agentZ made this login, until it's logged out.
    wait_for_login_method(
        data_dir.path(),
        serde_json::json!("Log in with your browser"),
    )
    .await;

    // A login command in the login terminal (`claude /login`) opens its page the same way.
    server
        .client
        .request(Request::Logout(connection))
        .await
        .expect("log out");
    server
        .wait_until(connection, &mut view, |view| {
            view.logged_in() == Some(false)
        })
        .await;
    wait_for_login_method(data_dir.path(), serde_json::Value::Null).await;
    server
        .client
        .request(Request::TerminalLogin {
            connection,
            method_id: acp::AuthMethodId::new("mock-terminal-login"),
        })
        .await
        .expect("start the terminal login");
    server
        .wait_until(connection, &mut view, |view| view.login_page().is_some())
        .await;
    assert_eq!(
        view.login_page().map(|page| page.as_ref()),
        Some("https://example.com/terminal-login")
    );
    assert!(!opened.exists());

    server.stop().await;
}

/// The address a browser ends on once the user logs in on `page`: its `redirect_uri` with the
/// vendor's code.
fn landing_address(page: &str) -> String {
    let page = url::Url::parse(page).expect("the page is an address");
    let (_, redirect) = page
        .query_pairs()
        .find(|(key, _)| key == "redirect_uri")
        .expect("the page names its callback");
    format!("{redirect}?code=from-the-browser")
}

/// On a machine whose pages open in its own browser (a Mac the user's laptop reaches over the
/// network, the relay or SSH), a login started from another computer hands its page to the
/// clients instead: the browser that would open is where the user isn't. The address the
/// user's browser ends on, which nothing listens on there, is pasted back and completes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_from_another_computer_hands_its_page_to_the_clients() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    let (real, opened) = real_xdg_open();
    let path = std::env::join_paths(std::iter::once(real.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("PATH");
    command
        .env
        .insert("PATH".to_string(), path.to_string_lossy().into_owned());
    let mut server = TestServer::start(data_dir.path(), command, false).await;
    let (local, _local_events) = server.connect_from_another_computer().await;
    let (connection, mut view) = server.open_login_session().await;
    server
        .wait_until(connection, &mut view, |view| {
            view.logged_in() == Some(false)
        })
        .await;

    server
        .client
        .request(Request::Authenticate {
            connection,
            method_id: acp::AuthMethodId::new("mock-browser-open-login"),
            meta: None,
        })
        .await
        .expect("authenticate");
    server
        .wait_until(connection, &mut view, |view| view.login_page().is_some())
        .await;
    let page = view.login_page().expect("the page").to_string();
    assert!(page.starts_with("https://example.com/login?redirect_uri=http%3A%2F%2F127.0.0.1%3A"));
    assert!(!opened.exists(), "the page opened on the agent's machine");

    // Only the address the login comes back to is replayed.
    let error = server
        .client
        .request(Request::CompleteLoginPage {
            connection,
            address: "http://127.0.0.1:9/elsewhere?code=from-the-browser".into(),
        })
        .await
        .expect_err("another address");
    assert!(
        format!("{error:#}").contains("isn't the address this login comes back to"),
        "{error:#}"
    );
    let response = server
        .client
        .request(Request::CompleteLoginPage {
            connection,
            address: landing_address(&page),
        })
        .await
        .expect("the pasted address completes the login");
    assert_eq!(response, Response::Ok);
    server
        .wait_until(connection, &mut view, |view| {
            !view.is_authenticating() && view.logged_in() == Some(true)
        })
        .await;
    assert_eq!(view.login_page(), None);
    let error = server
        .client
        .request(Request::CompleteLoginPage {
            connection,
            address: landing_address(&page),
        })
        .await
        .expect_err("no login waits");
    assert!(
        format!("{error:#}").contains("isn't logging in"),
        "{error:#}"
    );

    // A login command in the login terminal (Claude Agent's `claude auth login`) gets agentZ's
    // `xdg-open` too, where it otherwise gets the machine's.
    server
        .client
        .request(Request::Logout(connection))
        .await
        .expect("log out");
    server
        .wait_until(connection, &mut view, |view| {
            view.logged_in() == Some(false)
        })
        .await;
    server
        .client
        .request(Request::TerminalLogin {
            connection,
            method_id: acp::AuthMethodId::new("mock-terminal-login"),
        })
        .await
        .expect("start the terminal login");
    server
        .wait_until(connection, &mut view, |view| view.login_page().is_some())
        .await;
    assert_eq!(
        view.login_page().map(|page| page.as_ref()),
        Some("https://example.com/terminal-login")
    );
    assert!(!opened.exists(), "the page opened on the agent's machine");

    drop(local);
    server.stop().await;
}

/// Where pages open on the agent's own machine, as on a Mac, a session that logs in on its own
/// (Antigravity's, with a login method in its settings and none stored) opens no page from a new
/// thread or the agent's settings. The account is found logged out instead, and its page opens
/// once the user logs in.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_open_no_page_nobody_asked_for() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    let (real, opened) = real_xdg_open();
    let path = std::env::join_paths(std::iter::once(real.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("PATH");
    command.env.extend([
        ("MOCK_ANTIGRAVITY".to_string(), "1.5.2".to_string()),
        ("MOCK_SESSION_LOGS_IN".to_string(), "1".to_string()),
        ("PATH".to_string(), path.to_string_lossy().into_owned()),
    ]);
    let mut server = TestServer::start(data_dir.path(), command, false).await;

    // A new thread waits, logged out, for the user to log in.
    let project_dir = tempfile::tempdir().expect("temp dir");
    let (thread, mut thread_view) = server.start_thread(project_dir.path()).await;
    server
        .wait_until(thread, &mut thread_view, |view| {
            view.status() == &ConnectionStatus::AuthRequired && view.logged_in() == Some(false)
        })
        .await;
    assert!(!opened.exists());

    // The agent starts again without a session, to log in from its settings.
    let (connection, mut view) = server.open_login_session().await;
    server
        .wait_until(connection, &mut view, |view| {
            view.status() == &ConnectionStatus::AuthRequired && view.logged_in() == Some(false)
        })
        .await;
    assert!(!opened.exists());

    server
        .client
        .request(Request::Authenticate {
            connection,
            method_id: acp::AuthMethodId::new("mock-browser-open-login"),
            meta: None,
        })
        .await
        .expect("authenticate");
    let page = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Ok(page) = std::fs::read_to_string(&opened) {
                break page;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the real xdg-open opens the page");
    assert_eq!(view.login_page(), None);
    let response = follow_redirect(page.trim()).await;
    assert!(response.starts_with("HTTP/1.0 200"), "{response}");
    server
        .wait_until(connection, &mut view, |view| {
            !view.is_authenticating() && view.logged_in() == Some(true)
        })
        .await;
    server.wait_for_login(true).await;

    server.stop().await;
}

/// An agent whose login runs out while it works opens a login page on its own (Antigravity's,
/// where it doesn't believe it runs over SSH). That page opens nothing: the thread is found
/// logged out and shows its login, and the message whose turn it cut waits for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_page_while_working_opens_nothing_and_asks_for_the_login() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    let (real, opened) = real_xdg_open();
    let path = std::env::join_paths(std::iter::once(real.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("PATH");
    command.env.extend([
        ("MOCK_ANTIGRAVITY".to_string(), "1.5.2".to_string()),
        ("PATH".to_string(), path.to_string_lossy().into_owned()),
    ]);
    let home = data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(&home).expect("create the home");
    std::fs::write(home.join("login"), "").expect("log in");
    let mut server = TestServer::start(data_dir.path(), command, false).await;

    let project_dir = tempfile::tempdir().expect("temp dir");
    let (thread, mut view) = server.start_thread(project_dir.path()).await;
    server
        .wait_until(thread, &mut view, |view| {
            view.status() == &ConnectionStatus::Ready && view.logged_in() == Some(true)
        })
        .await;
    let response = server
        .client
        .request(Request::Prompt {
            connection: thread,
            prompt: agentz_protocol::PromptPart::text("relogin"),
            message_id: None,
        })
        .await
        .expect("prompt");
    assert_eq!(response, Response::Ok);
    server
        .wait_until(thread, &mut view, |view| {
            view.status() == &ConnectionStatus::AuthRequired
                && view.logged_in() == Some(false)
                && !view.is_working()
        })
        .await;
    assert_eq!(
        view.failed_message(),
        Some(agentz_protocol::thread::FailedMessage::NeedsLogin)
    );
    assert_eq!(view.login_page(), None);
    assert!(!opened.exists());
    server.wait_for_login(false).await;

    server.stop().await;
}

/// Any other login's page that opens while an agent works is of what it runs (`gcloud auth
/// login`, `wrangler login`, an MCP server's sign-in): it opens in the real browser, and the
/// turn goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_a_command_of_the_agents_opens_leaves_the_turn_alone() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let Some(mut command) = mock_agent() else {
        return;
    };
    let (real, opened) = real_xdg_open();
    let path = std::env::join_paths(std::iter::once(real.path().to_path_buf()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .expect("PATH");
    command
        .env
        .insert("PATH".to_string(), path.to_string_lossy().into_owned());
    let home = data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(&home).expect("create the home");
    std::fs::write(home.join("login"), "").expect("log in");
    let mut server = TestServer::start(data_dir.path(), command, false).await;

    let project_dir = tempfile::tempdir().expect("temp dir");
    let (thread, mut view) = server.start_thread(project_dir.path()).await;
    server
        .wait_until(thread, &mut view, |view| {
            view.status() == &ConnectionStatus::Ready
        })
        .await;
    server
        .client
        .request(Request::Prompt {
            connection: thread,
            prompt: agentz_protocol::PromptPart::text("relogin"),
            message_id: None,
        })
        .await
        .expect("prompt");
    let page = tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Ok(page) = std::fs::read_to_string(&opened) {
                break page;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the real xdg-open opens the page");
    follow_redirect(page.trim()).await;
    server
        .wait_until(thread, &mut view, |view| {
            !view.is_working() && view.state.finished_turns.len() == 1
        })
        .await;
    assert_eq!(view.status(), &ConnectionStatus::Ready);
    assert_eq!(view.failed_message(), None);
    assert_eq!(view.state.finished_turns[0].failure, None);

    server.stop().await;
}
