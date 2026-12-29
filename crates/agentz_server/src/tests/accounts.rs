//! Which account a thread runs on: agentZ's accounts only, switching between turns, new
//! threads' accounts, and the defaults accounts share.

use super::*;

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
            message_id: None,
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
            ) && agent_text(client.thread(connection)) == "Echo: hello"
        })
        .await;
    assert!(
        client
            .request(Request::Prompt {
                connection,
                prompt: PromptPart::text("again"),
                message_id: None,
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
                message_id: None,
            })
            .await
            .is_err()
    );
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
            message_id: None,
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

            config_options: Vec::new(),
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
    // It saw the whole conversation, which the thread reads again before it opens.
    let seen = thread.other_sessions[0].seen;
    client
        .wait_until(|client| client.thread(connection).entries().len() == seen)
        .await;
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
            message_id: None,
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

    let entries_before_return = client.thread(connection).entries().len();

    // Back on the first account, its session is the thread's again.
    client
        .ok(Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(AccountId(1)),

            config_options: Vec::new(),
        })
        .await;
    client
        .wait_until(|client| record(client).account == Some(AccountId(1)))
        .await;
    assert_eq!(record(&client).session_id, first_session);
    client
        .wait_until(|client| {
            client.thread(connection).entries().len() == entries_before_return
                && !client.thread(connection).pending_handoffs().is_empty()
        })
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

            config_options: Vec::new(),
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

        config_options: Vec::new(),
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
    // folder, and its drafts go to the account for new threads.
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
    client
        .wait_until(|client| account_of(client, on_side) == Some(work))
        .await;
    let Response::ThreadCreated(after) = client.ok(create(AccountChoice::Default)).await else {
        panic!("expected a thread");
    };
    assert_eq!(account_of(&client, after), Some(work));

    // Accounts save on their own thread now, so the file catches up in a moment.
    let deadline = std::time::Instant::now() + TIMEOUT;
    let saved = loop {
        let saved = std::fs::read_to_string(server.data_dir.path().join("agents/accounts.json"))
            .ok()
            .and_then(|saved| serde_json::from_str::<serde_json::Value>(&saved).ok());
        if let Some(saved) = saved
            && saved["mock"]["accounts"][0]["label"] == "Work"
        {
            break saved;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "accounts.json didn't save"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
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

            config_options: Vec::new(),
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
    let last_picks = |client: &TestClient| {
        let accounts = client.accounts("mock");
        let own = accounts
            .account(work)
            .map(|account| account.settings.last_config_options.clone())
            .unwrap_or_default();
        let shared = accounts
            .shared
            .map(|shared| shared.last_config_options)
            .unwrap_or_default();
        (own, shared)
    };
    client
        .wait_until(|client| {
            let (own, shared) = last_picks(client);
            own.get("effort") == Some(&value("high")) && shared.get("effort") == Some(&value("low"))
        })
        .await;
    let accounts = client.accounts("mock");
    let own_model = accounts.account(work).and_then(|account| {
        account
            .settings
            .default_config_options
            .get("model")
            .cloned()
    });
    assert_eq!(own_model, Some(value("opus")));
    assert!(accounts.sets_own(Some(work), SharedAccountSection::Defaults));
    assert!(!accounts.sets_own(Some(AccountId(1)), SharedAccountSection::Defaults));

    // A pick in a thread doesn't change a default set in Settings: the next thread opens on
    // Settings' model, with the last pick of what Settings leaves to it.
    client
        .ok(Request::SetConfigOption {
            connection: ConnectionId::Thread(first),
            config_id: acp::SessionConfigId::new("model"),
            value: value("haiku"),
        })
        .await;
    client
        .wait_until(|client| last_picks(client).1.get("model") == Some(&value("haiku")))
        .await;
    let shared_model = client
        .accounts("mock")
        .shared
        .and_then(|shared| shared.default_config_options.get("model").cloned());
    assert_eq!(shared_model, Some(value("opus")));
    let next = create(&mut client, AccountChoice::Account(AccountId(1))).await;
    client.wait_until_ready(next).await;
    client
        .wait_until(|client| {
            config_value(client.thread(ConnectionId::Thread(next)), "effort").as_deref()
                == Some("low")
        })
        .await;
    assert_eq!(model(&client, next).as_deref(), Some("opus"));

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
                && last_picks(client).0.is_empty()
        })
        .await;
}

/// A choice made for an account before its session exists becomes one of the session's last
/// picks, so the model picker can set another target's Speed or switches without starting it.
#[tokio::test(flavor = "multi_thread")]
async fn a_last_config_choice_opens_the_accounts_next_session() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
        .ok(Request::UpdateAgentSettings {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
            change: AgentSettingsChange::SetLastConfigOption {
                config_id: "fast".into(),
                value: Some(acp::SessionConfigOptionValue::boolean(true)),
            },
        })
        .await;
    client
        .wait_until(|client| {
            client
                .accounts("mock")
                .shared
                .and_then(|shared| shared.last_config_options.get("fast").cloned())
                == Some(acp::SessionConfigOptionValue::boolean(true))
        })
        .await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    client
        .wait_until(|client| {
            config_value(client.thread(ConnectionId::Thread(thread_id)), "fast").as_deref()
                == Some("true")
        })
        .await;
}

/// The models the account's model setting offers, as the account keeps them.
fn known_models(accounts: &AgentAccounts) -> Vec<String> {
    accounts
        .account(AccountId(1))
        .and_then(|account| {
            account
                .settings
                .known_config_options
                .iter()
                .find(|option| option.category == Some(acp::SessionConfigOptionCategory::Model))
                .and_then(|option| match &option.kind {
                    acp::SessionConfigKind::Select(select) => match &select.options {
                        acp::SessionConfigSelectOptions::Ungrouped(choices) => Some(
                            choices
                                .iter()
                                .map(|choice| choice.value.0.to_string())
                                .collect(),
                        ),
                        _ => None,
                    },
                    _ => None,
                })
        })
        .unwrap_or_default()
}

/// An account's sessions can each offer other models (a Devin session started before its
/// catalog changed lists the older one), and the account keeps what a session offers anew:
/// a thread that streams on with the offers it had doesn't teach them again, or the
/// account's models (Settings' Models tab) swapped with every message its threads sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_doesnt_teach_its_account_the_same_offers_again() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let prompt = |connection, text: &str| Request::Prompt {
        connection,
        prompt: PromptPart::text(text),
        message_id: None,
    };
    let older = client.create_thread(&server).await;
    let older_connection = ConnectionId::Thread(older);
    client.wait_until_ready(older).await;
    client
        .wait_until(|client| known_models(&client.accounts("mock")) == ["opus", "sonnet", "haiku"])
        .await;

    // The account's plan now offers one model, which a new session lists.
    let home = server.data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(home.join(".mock")).expect("create");
    std::fs::write(home.join(".mock/settings.json"), r#"{"models": ["haiku"]}"#).expect("write");
    let newer = client.create_thread(&server).await;
    let newer_connection = ConnectionId::Thread(newer);
    client.wait_until_ready(newer).await;
    client
        .wait_until(|client| known_models(&client.accounts("mock")) == ["haiku"])
        .await;
    let learned = client.events.len();

    // The older session still lists the three as it streams a turn.
    client.ok(prompt(older_connection, "hello")).await;
    client
        .wait_until(|client| {
            let thread = client.thread(older_connection);
            !thread.is_working() && agent_text(thread) == "Echo: hello"
        })
        .await;
    // A turn of the newer one after it, so whatever the older one taught has arrived.
    client.ok(prompt(newer_connection, "again")).await;
    client
        .wait_until(|client| {
            let thread = client.thread(newer_connection);
            !thread.is_working() && agent_text(thread) == "Echo: again"
        })
        .await;
    let taught: Vec<Vec<String>> = client.events[learned..]
        .iter()
        .filter_map(|event| match event {
            Event::Accounts(update) => update
                .changed
                .get(&AgentId::new("mock"))
                .filter(|accounts| accounts.account(AccountId(1)).is_some())
                .map(known_models),
            _ => None,
        })
        .collect();
    assert!(
        taught.iter().all(|models| models == &["haiku"]),
        "the account's models changed: {taught:?}"
    );
}
