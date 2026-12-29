//! Each account's home folder: settings copied from another account, the agent run in
//! it, an API key kept there, and agentZ's skills linked into it.

use super::*;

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
        json!({"mock": {"last_id": 1, "accounts": [{"id": 1, "settings": {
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
    let proxy = [("HTTPS_PROXY".to_string(), "http://proxy:3128".to_string())];
    let of = |account| ValuesOf::Account(AgentId::new("mock"), Some(account));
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
    assert_eq!(client.setting_values(of(work)).await, proxy);
    assert!(settings.default_config_options.is_empty());
    let shared = client
        .accounts("mock")
        .shared
        .expect("the accounts share settings");
    let shared_values = ValuesOf::SharedAccounts(mock.clone());
    assert_eq!(client.setting_values(shared_values).await, proxy);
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

            config_options: Vec::new(),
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
    assert_eq!(client.setting_values(of(side)).await, proxy);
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

            config_options: Vec::new(),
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

    // Its thread is at work: the turn ends with the account.
    client.ok(Request::Reload(on_side)).await;
    client
        .wait_until(|client| *client.thread(on_side).status() == ConnectionStatus::Ready)
        .await;
    start_command(&mut client, on_side).await;
    client
        .ok(Request::RemoveAccount {
            agent_id: mock.clone(),
            account: side,
        })
        .await;
    assert!(!home(side).exists());
    assert_ended(&mut client, on_side, "The account was removed.").await;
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

/// Sends a prompt whose command runs until it's stopped, and waits until it does.
async fn start_command(client: &mut TestClient, connection: ConnectionId) {
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("running"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let entries = client.thread(connection).entries();
            matches!(entries.last(), Some(Entry::ToolCall(_)))
        })
        .await;
}

/// The thread's turn failed for `reason`, and neither the thread nor its card is at work.
async fn assert_ended(client: &mut TestClient, connection: ConnectionId, reason: &str) {
    let ConnectionId::Thread(thread_id) = connection else {
        panic!("not a thread");
    };
    client
        .wait_until(|client| {
            let projects = client.projects.as_ref().expect("the projects");
            let thread = client.thread(connection);
            !projects.working_threads.contains(&thread_id) && !thread.is_working()
        })
        .await;
    let turns = &client.thread(connection).state.finished_turns;
    let failure = turns.last().and_then(|turn| turn.failure.clone());
    assert_eq!(
        failure.map(|failure| failure.message).as_deref(),
        Some(reason)
    );
}

/// Log Out ends the turns on the account, as its dialog says, and its open threads ask to log
/// in again; a thread on another account goes on.
#[tokio::test(flavor = "multi_thread")]
async fn logging_out_ends_the_accounts_turns() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_LOGIN_FILE".into(), "login".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(data_dir.path().join("agents")).expect("agents folder");
    std::fs::write(
        data_dir.path().join("agents/accounts.json"),
        r#"{"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}"#,
    )
    .expect("two accounts");
    for account in ["1", "2"] {
        let home = data_dir.path().join("accounts/mock").join(account);
        std::fs::create_dir_all(&home).expect("the account's home");
        std::fs::write(home.join("login"), "").expect("its login");
    }
    let Some(server) =
        TestServer::start_with_agent(data_dir, tempfile::tempdir().expect("temp dir"), command)
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(server.project_dir.path()).await;
    let mut threads = Vec::new();
    for account in [1, 1, 2] {
        let Response::ThreadCreated(thread_id) = client
            .ok(Request::CreateThread {
                project_id,
                agent_id: AgentId::new("mock"),
                workspace: Default::default(),
                account: AccountChoice::Account(AccountId(account)),
                config_options: Vec::new(),
            })
            .await
        else {
            panic!("expected a thread");
        };
        client.wait_until_ready(thread_id).await;
        threads.push(ConnectionId::Thread(thread_id));
    }
    let [working, idle, elsewhere] = threads[..] else {
        panic!("three threads");
    };
    start_command(&mut client, working).await;
    start_command(&mut client, elsewhere).await;

    let Response::LoginSessionOpened(login) = client
        .ok(Request::OpenLoginSession {
            agent_id: AgentId::new("mock"),
            account: Some(AccountId(1)),
        })
        .await
    else {
        panic!("expected a login session");
    };
    let login = ConnectionId::LoginSession(login);
    client.subscribe_thread(login).await;
    client
        .wait_until(|client| client.thread(login).logged_in() == Some(true))
        .await;
    client.ok(Request::Logout(login)).await;
    assert_ended(&mut client, working, "The account was logged out.").await;
    client
        .wait_until(|client| {
            [working, idle]
                .iter()
                .all(|thread| *client.thread(*thread).status() == ConnectionStatus::AuthRequired)
        })
        .await;
    assert!(client.thread(elsewhere).is_working());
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

            config_options: Vec::new(),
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
    // The key stays on the machine: apps and browsers write what they're sent to their disks.
    for connection in [login, thread] {
        let sent = serde_json::to_string(client.thread(connection)).expect("serializes");
        assert!(!sent.contains("mk-good"), "{connection:?}");
    }

    client.ok(Request::Logout(login)).await;
    client
        .wait_until(|client| {
            client.account_logged_in(Some(account)) == Some(false)
                && !client.accounts("mock").logs_in_with_key(Some(account))
        })
        .await;
    assert!(!key_file.exists());
}

/// agentZ's skills are linked into every account's skills folder, except where the agent has a
/// skill of its own by that name, and the links follow as skills and accounts come and go.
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
    // Move to Shared reads a skill's files back as they were added.
    let Response::SkillFiles(files) = client.ok(Request::ReadSkill("release-notes".into())).await
    else {
        panic!("expected the skill's files");
    };
    let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["SKILL.md", "template.md"]);
    assert_eq!(files[1].data, encode("# Notes\n"));
    let error = client
        .request(Request::ReadSkill("../release-notes".into()))
        .await
        .expect_err("not a skill's name");
    assert!(!error.message.is_empty());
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
