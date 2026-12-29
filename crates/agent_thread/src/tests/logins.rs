//! Tests of logging in and out, and of messages that wait for a login.

use super::*;

/// A login method that runs the agent's terminal login in its place, as Antigravity's Google
/// login runs `agy acp --login`: under its own name, with the terminal login no longer offered
/// apart from it.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_method_runs_the_terminal_login_in_its_place() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut login = TestThread::new(AgentThread::start_for_login_session(
        tokio::runtime::Handle::current(),
        "Mock".into(),
        ready(command),
        true,
    ));
    login.update(|login| {
        login.set_terminal_login(
            acp::AuthMethodId::new("mock-login"),
            acp::AuthMethodId::new("mock-terminal-login"),
        )
    });
    login
        .wait_until(|login| login.status() == &ConnectionStatus::Ready)
        .await;
    let methods = login.thread.auth_methods();
    let ids: Vec<&str> = methods.iter().map(|method| &*method.id().0).collect();
    assert_eq!(
        ids,
        [
            "mock-login",
            "mock-browser-login",
            "mock-api-key",
            "mock-gateway"
        ]
    );
    let method = &methods[0];
    assert!(agentz_protocol::thread::logs_in_through_terminal(method));
    assert_eq!(method.name(), "Log In");
    assert_eq!(method.description(), Some("Log in to the mock agent"));
    let terminal = login
        .thread
        .terminal_auth_command(&acp::AuthMethodId::new("mock-login"))
        .expect("a terminal login");
    assert_eq!(terminal.args.last().map(String::as_str), Some("--login"));
}

/// Logging in and out from settings, against `test_support/mock_agent.py`.
#[tokio::test(flavor = "multi_thread")]
async fn logs_in_and_out_of_a_login_session() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut login = TestThread::new(AgentThread::start_for_login_session(
        tokio::runtime::Handle::current(),
        "Mock".into(),
        ready(command),
        true,
    ));

    login
        .wait_until(|login| login.status() == &ConnectionStatus::Ready)
        .await;
    assert!(login.thread.supports_logout());
    // The terminal, browser and gateway logins are offered because the client says it
    // takes them.
    let methods: Vec<&str> = login
        .thread
        .auth_methods()
        .iter()
        .map(|method| &*method.id().0)
        .collect();
    assert_eq!(
        methods,
        [
            "mock-login",
            "mock-terminal-login",
            "mock-browser-login",
            "mock-api-key",
            "mock-gateway"
        ]
    );
    assert_eq!(
        login.thread.logged_in(),
        Some(true),
        "the mock opens sessions freely"
    );
    assert_eq!(login.thread.config_options().len(), 4);
    login
        .wait_until(|login| login.auth_status().is_some())
        .await;
    let status = login.thread.auth_status().expect("a status");
    assert!(status.is_logged_in());
    assert_eq!(
        status
            .account
            .as_ref()
            .and_then(|account| account.email.as_deref()),
        Some("mock@example.com")
    );

    login.update(|login| login.authenticate(acp::AuthMethodId::new("mock-login"), None));
    login
        .wait_until(|login| {
            login.login_notice().is_some() && login.status() == &ConnectionStatus::Ready
        })
        .await;
    assert_eq!(
        login.thread.login_notice().map(|n| n.as_ref()),
        Some("Logged in.")
    );
    assert_eq!(login.thread.logged_in(), Some(true));
    assert!(
        login
            .events
            .iter()
            .any(|event| matches!(event, AgentThreadEvent::LoggedIn(_)))
    );

    login.update(|login| login.logout());
    login
        .wait_until(|login| {
            login.login_notice().map(|n| n.as_ref()) == Some("Logged out.")
                && login
                    .auth_status()
                    .is_some_and(|status| !status.is_logged_in())
        })
        .await;
    assert_eq!(login.thread.logged_in(), Some(false));

    login.update(|login| login.check_login());
    login
        .wait_until(|login| login.status() == &ConnectionStatus::AuthRequired)
        .await;
    assert_eq!(login.thread.logged_in(), Some(false));
    login.update(|login| login.authenticate(acp::AuthMethodId::new("mock-login"), None));
    login
        .wait_until(|login| login.logged_in() == Some(true))
        .await;
}

/// An agent whose sessions open while it's logged out (like Claude Agent) reports
/// `unauthenticated` via `auth/status`; opening the empty session must not overwrite that to
/// logged in.
#[tokio::test(flavor = "multi_thread")]
async fn opens_logged_out_session_without_claiming_logged_in() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let dir = tempfile::tempdir().expect("temp dir");
    let login_file = dir.path().join("login");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        login_file.to_string_lossy().into_owned(),
    );
    command
        .env
        .insert("MOCK_OPENS_LOGGED_OUT".into(), "1".into());
    let mut login = TestThread::new(AgentThread::start_for_login_session(
        tokio::runtime::Handle::current(),
        "Mock".into(),
        ready(command),
        true,
    ));
    login
        .wait_until(|login| login.status() == &ConnectionStatus::Ready)
        .await;
    assert_eq!(login.thread.logged_in(), Some(false));
    assert!(
        login
            .thread
            .auth_status()
            .is_some_and(|status| !status.is_logged_in())
    );

    login.update(|login| login.authenticate(acp::AuthMethodId::new("mock-login"), None));
    login
        .wait_until(|login| login.logged_in() == Some(true))
        .await;
}

/// A browser login that asks the client to open a URL, as Codex's device code login does,
/// after the agent's own message asked for a login.
#[tokio::test(flavor = "multi_thread")]
async fn logs_in_through_a_url_the_agent_asks_to_open() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let login_dir = tempfile::tempdir().expect("temp dir");
    let login_file = login_dir.path().join("logged-in");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        login_file.to_string_lossy().into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
        .await;
    assert_eq!(
        thread.thread.auth_description().map(|text| text.as_ref()),
        Some("Your code: MOCK-1234\n\nClick Log In.")
    );

    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-browser-login"), None));
    assert!(thread.thread.is_authenticating());
    thread
        .wait_until(|thread| !thread.elicitations().is_empty())
        .await;
    let elicitation = thread.thread.elicitations()[0].clone();
    assert_eq!(
        elicitation.url(),
        Some("https://example.com/device?code=MOCK-1234")
    );
    assert!(matches!(
        elicitation.request.scope(),
        acp::ElicitationScope::Request(_)
    ));

    thread.update(|thread| {
        thread.respond_to_elicitation(
            elicitation.id,
            acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new()),
        )
    });
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    assert!(!thread.thread.is_authenticating());
    assert!(thread.thread.elicitations().is_empty());
    assert_eq!(thread.thread.logged_in(), Some(true));
    assert_eq!(thread.thread.auth_description(), None);
    assert!(thread.events.iter().any(
        |event| matches!(event, AgentThreadEvent::LoggedIn(name) if name == "Log in with a browser")
    ));
}

/// Cancelling a login that waits on the user restarts the agent, which asks again.
#[tokio::test(flavor = "multi_thread")]
async fn cancels_a_login_in_progress() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let login_dir = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        login_dir
            .path()
            .join("logged-in")
            .to_string_lossy()
            .into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
        .await;
    thread.update(|thread| thread.send("hello".into()));
    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-browser-login"), None));
    thread
        .wait_until(|thread| !thread.elicitations().is_empty())
        .await;

    thread.update(AgentThread::cancel_authentication);
    assert!(!thread.thread.is_authenticating());
    assert!(thread.thread.elicitations().is_empty());
    assert_eq!(thread.thread.status(), &ConnectionStatus::Connecting);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
        .await;
    // The message that failed for want of the login is kept, with when it was sent.
    assert_eq!(
        thread.thread.entries(),
        [Entry::UserMessage("hello".into())]
    );
    assert!(thread.thread.sent_time(0).is_some());
    assert_eq!(
        thread.thread.failed_message(),
        Some(FailedMessage::NeedsLogin)
    );
    // Logging in sends it.
    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
        .await;
}

/// A message the agent asks for a login at, as Claude Agent asks in a session it opened
/// logged out, fails. Once logged in, it goes by itself, and the thread shows it once.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_needed_a_login_is_sent_after_one() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let login_dir = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        login_dir
            .path()
            .join("logged-in")
            .to_string_lossy()
            .into_owned(),
    );
    command
        .env
        .insert("MOCK_OPENS_LOGGED_OUT".into(), "1".into());
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.send("hello".into()));
    thread
        .wait_until(|thread| {
            !thread.is_working() && thread.failed_message() == Some(FailedMessage::NeedsLogin)
        })
        .await;
    assert_eq!(thread.thread.status(), &ConnectionStatus::AuthRequired);
    // Not until the agent is ready for it.
    thread.update(AgentThread::retry_message);
    assert!(!thread.thread.is_working());

    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
        .await;
    assert_eq!(thread.thread.failed_message(), None);
    assert_eq!(user_messages(&thread.thread), ["hello"]);
}

/// A message sent while the session opens fails when the agent asks for a login to open
/// it, as one it asks at does, and goes once the user has logged in.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_waiting_for_a_session_fails_when_it_needs_a_login() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let login_dir = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        login_dir
            .path()
            .join("logged-in")
            .to_string_lossy()
            .into_owned(),
    );
    let mut thread = start(command, None);
    thread.update(|thread| thread.send("hello".into()));
    assert!(thread.thread.is_working());
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
        .await;
    assert!(!thread.thread.is_working());
    assert_eq!(
        thread.thread.failed_message(),
        Some(FailedMessage::NeedsLogin)
    );

    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread) == "Echo: hello")
        .await;
    assert_eq!(user_messages(&thread.thread), ["hello"]);
}

/// Logins that take something from the user pass it in `authenticate`'s `_meta`.
#[tokio::test(flavor = "multi_thread")]
async fn api_key_and_gateway_logins_pass_what_the_user_entered() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let login_dir = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        login_dir
            .path()
            .join("logged-in")
            .to_string_lossy()
            .into_owned(),
    );
    let mut thread = start(command, None);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
        .await;

    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-api-key"), None));
    thread
        .wait_until(|thread| thread.auth_error().is_some())
        .await;
    assert!(
        thread
            .thread
            .auth_error()
            .is_some_and(|error| error.contains("No API key given"))
    );
    assert_eq!(thread.thread.status(), &ConnectionStatus::AuthRequired);

    let meta = |key: &str, value: Value| acp::Meta::from_iter([(key.to_string(), value)]);
    thread.update(|thread| {
        thread.authenticate(
            acp::AuthMethodId::new("mock-gateway"),
            Some(meta("gateway", serde_json::json!({}))),
        )
    });
    thread
        .wait_until(|thread| {
            thread
                .auth_error()
                .is_some_and(|error| error.contains("No gateway given"))
        })
        .await;
    thread.update(|thread| {
        thread.authenticate(
            acp::AuthMethodId::new("mock-api-key"),
            Some(meta("api-key", serde_json::json!({"apiKey": "sk-mock"}))),
        )
    });
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
}

/// Zed's Log Out and Reload Agent on a thread, against `test_support/mock_agent.py`. Logged out
/// while it starts, the agent never gets a message sent meanwhile: that waits for the login.
#[tokio::test(flavor = "multi_thread")]
async fn logs_out_and_reloads_a_thread() {
    let Some(command) = mock_agent(&[]) else {
        return;
    };
    let mut thread = start(command, None);

    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;
    thread.update(|thread| thread.logout());
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::AuthRequired)
        .await;
    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;

    thread.update(|thread| thread.reload());
    assert_eq!(thread.thread.status(), &ConnectionStatus::Connecting);
    thread
        .wait_until(|thread| thread.status() == &ConnectionStatus::Ready)
        .await;

    thread.update(|thread| {
        thread.reload();
        thread.send("hello".into());
        thread.logout();
    });
    thread
        .wait_until(|thread| {
            thread.logged_in() == Some(false)
                && !thread.is_working()
                && thread.failed_message() == Some(FailedMessage::NeedsLogin)
        })
        .await;
    thread.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-login"), None));
    thread
        .wait_until(|thread| !thread.is_working() && agent_text(thread).contains("Echo: hello"))
        .await;
    assert_eq!(user_messages(&thread.thread), ["hello"]);
}

/// An `auth/status_update` (or `auth/status` probe answer) that arrives while `connect` is still
/// awaiting the initial `auth/status` request is held until `Connected` sets `connection` and
/// `auth_methods`, so callers reacting to `logged_in == Some(false)` don't have `authenticate`
/// dropped on a `None` connection.
#[tokio::test(flavor = "multi_thread")]
async fn auth_status_update_waits_until_connected() {
    let Some(mut command) = mock_agent(&[]) else {
        return;
    };
    let login_dir = tempfile::tempdir().expect("temp dir");
    command.env.insert(
        "MOCK_LOGIN_FILE".into(),
        login_dir
            .path()
            .join("logged-in")
            .to_string_lossy()
            .into_owned(),
    );
    let (release, gate) = futures::channel::oneshot::channel();
    let gated = async move {
        gate.await.expect("gate released");
        Ok(command)
    }
    .boxed();
    let mut login = TestThread::new(AgentThread::start_for_login_session(
        tokio::runtime::Handle::current(),
        "Mock".into(),
        gated,
        true,
    ));
    let unauthenticated = AuthStatus {
        kind: "none".into(),
        label: None,
        account: None,
        detail: None,
    };
    let generation = login.thread.generation;
    login.update(|thread| {
        thread.handle(ThreadMessage {
            generation,
            kind: MessageKind::AuthStatusQuery(unauthenticated.clone()),
        });
        thread.handle(ThreadMessage {
            generation,
            kind: MessageKind::AuthStatus(unauthenticated),
        });
    });
    assert_eq!(login.thread.logged_in(), None);
    assert_eq!(login.thread.auth_status(), None);
    assert!(login.events.is_empty());

    release.send(()).ok();
    login
        .wait_until(|thread| thread.logged_in() == Some(false))
        .await;
    assert!(!login.thread.auth_methods().is_empty());
    login.update(|thread| thread.authenticate(acp::AuthMethodId::new("mock-browser-login"), None));
    assert!(
        login.thread.is_authenticating(),
        "authenticate must not be dropped once logged_in is reported"
    );
}
