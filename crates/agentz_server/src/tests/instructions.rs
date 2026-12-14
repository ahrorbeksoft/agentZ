//! The machine's instructions (design/skills-sharing topics 5 C and 6 B): the text Settings
//! › Instructions keeps, carried into each account's instructions file — a file that isn't
//! agentZ's marked never written — and the project directives a thread's prompt itself
//! says: the instructions file its agent doesn't read, and the skills kept off there.

use super::*;
use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::instructions::Instructions;

/// The account's instructions file agentZ writes, `.mock/AGENTS.md` in its home.
fn account_file(data_dir: &Path, account: AccountId) -> PathBuf {
    crate::accounts::home(data_dir, &AgentId::new("mock"), account)
        .expect("the account's home")
        .join(".mock/AGENTS.md")
}

fn instructions(client: &TestClient) -> Option<Instructions> {
    client.events.iter().rev().find_map(|event| match event {
        Event::Instructions { settings, .. } => Some(settings.clone()),
        _ => None,
    })
}

fn instructions_warnings(client: &TestClient) -> Vec<AgentAccount> {
    client
        .events
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::Instructions { warnings, .. } => Some(warnings.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Settings › Instructions keeps its text on the machine and carries it into the account's
/// instructions file — marked, joined with the agent's own file's text when that switch is
/// on, and never written over a file that isn't agentZ's.
#[tokio::test(flavor = "multi_thread")]
async fn instructions_reach_each_accounts_instructions_file() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let account = AccountId(1);
    let file = account_file(server.data_dir.path(), account);
    let data_dir = server.data_dir.path();

    client.ok(Request::SubscribeSession).await;
    client
        .ok(Request::SetInstructions(Instructions {
            text: "Be kind.\n\nUse Rust.".into(),
            also_agents_own: false,
        }))
        .await;
    client
        .wait_until(|client| {
            instructions(client).is_some_and(|settings| settings.text == "Be kind.\n\nUse Rust.")
        })
        .await;
    // The machine's copy, and the account's marked file carrying it.
    assert_eq!(
        std::fs::read_to_string(data_dir.join("instructions.md")).expect("instructions.md"),
        "Be kind.\n\nUse Rust."
    );
    assert_eq!(
        std::fs::read_to_string(&file).expect("the account's file"),
        "<!-- agentZ: managed instructions -->\nBe kind.\n\nUse Rust.\n"
    );

    // With the switch on, the agent's own file's text follows agentZ's — the user's own
    // file in the machine's home being where it was written.
    let own = data_dir.join(".mock");
    std::fs::create_dir_all(&own).expect("the agent's folder");
    std::fs::write(own.join("AGENTS.md"), "Prefer typos.\n").expect("its own file");
    client
        .ok(Request::SetInstructions(Instructions {
            text: "Be kind.".into(),
            also_agents_own: true,
        }))
        .await;
    client
        .wait_until(|_client| {
            std::fs::read_to_string(&file).is_ok_and(|text| text.contains("Prefer typos."))
        })
        .await;
    assert_eq!(
        std::fs::read_to_string(&file).expect("the account's file"),
        "<!-- agentZ: managed instructions -->\nBe kind.\n\nPrefer typos.\n"
    );

    // A file of the user's own there — no mark — is left alone and warned of.
    std::fs::write(&file, "Mine, not agentZ's.\n").expect("the user's file");
    client
        .ok(Request::SetInstructions(Instructions {
            text: "Be brave.".into(),
            also_agents_own: true,
        }))
        .await;
    client
        .wait_until(|client| !instructions_warnings(client).is_empty())
        .await;
    assert_eq!(
        instructions_warnings(&client),
        [AgentAccount {
            agent_id: AgentId::new("mock"),
            account: Some(account),
        }]
    );
    assert_eq!(
        std::fs::read_to_string(&file).expect("the user's file"),
        "Mine, not agentZ's.\n"
    );

    // agentZ managing it again clears the warning; clearing the settings removes a file
    // that is agentZ's.
    std::fs::remove_file(&file).expect("the user's file goes first");
    client
        .ok(Request::SetInstructions(Instructions {
            text: "Again.".into(),
            also_agents_own: false,
        }))
        .await;
    client
        .wait_until(|client| {
            instructions_warnings(client).is_empty()
                && std::fs::read_to_string(&file).is_ok_and(|text| text.contains("Again."))
        })
        .await;
    client
        .ok(Request::SetInstructions(Instructions::default()))
        .await;
    client
        .wait_until(|client| {
            instructions(client).is_some_and(|settings| settings == Instructions::default())
        })
        .await;
    assert!(!file.exists());
}

/// A thread's prompt says what the project needs told: the instructions file its agent
/// doesn't read by itself — never one it does — and the skills kept off in the project,
/// sent again after the switches change.
#[tokio::test(flavor = "multi_thread")]
async fn instructions_tell_the_thread_what_the_project_keeps() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let checkout = server.project_dir.path();
    std::fs::write(checkout.join("CLAUDE.md"), "Deploy with care.\n").expect("CLAUDE.md");
    // The mock reads AGENTS.md itself: it's never told of it.
    std::fs::write(checkout.join("AGENTS.md"), "Its own.\n").expect("AGENTS.md");
    let project_id = client.add_project(checkout).await;
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;

    // The first prompt brings the directives: CLAUDE.md, which the mock doesn't read.
    assert_eq!(
        answer(&mut client, thread_id).await,
        "Instructions: project:CLAUDE.md"
    );
    // A later prompt doesn't until something they say changes.
    assert_eq!(
        answer(&mut client, thread_id).await,
        "Instructions: project:CLAUDE.md none"
    );

    // Keeping a skill off is told too, refreshed on the running thread.
    client
        .ok(Request::SetProjectSkillKeptOff {
            project_id,
            name: "deploy".into(),
            off: true,
        })
        .await;
    assert_eq!(
        answer(&mut client, thread_id).await,
        "Instructions: project:CLAUDE.md none project:CLAUDE.md+off:deploy"
    );
    client
        .ok(Request::SetProjectSkillKeptOff {
            project_id,
            name: "db-migrate".into(),
            off: true,
        })
        .await;
    assert_eq!(
        answer(&mut client, thread_id).await,
        "Instructions: project:CLAUDE.md none project:CLAUDE.md+off:deploy \
         project:CLAUDE.md+off:deploy+off:db-migrate"
    );

    // A project of only files the agent reads itself leaves the prompts bare.
    std::fs::remove_file(checkout.join("CLAUDE.md")).expect("CLAUDE.md goes");
    let other = client.create_thread_in(project_id).await;
    client.wait_until_ready(other).await;
    assert_eq!(
        answer(&mut client, other).await,
        "Instructions: off:deploy+off:db-migrate"
    );
}

/// The thread's answer to an "instructions" prompt: what its prompts have been told so far.
async fn answer(client: &mut TestClient, thread_id: ThreadId) -> String {
    client.prompt_and_wait(thread_id, "instructions").await;
    client
        .thread(ConnectionId::Thread(thread_id))
        .entries()
        .iter()
        .filter_map(|entry| match entry {
            Entry::AgentMessage(text) => Some(text.to_string()),
            _ => None,
        })
        .next_back()
        .unwrap_or_default()
}

/// The files edited by hand — the machine's `instructions.md`, or an agent's own file —
/// reach the next session without a `SetInstructions`: the accounts' sync tick reads them
/// again and regenerates what each account's file carries.
#[tokio::test(flavor = "multi_thread")]
async fn hand_edited_instructions_reach_the_next_session() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let data_dir = server.data_dir.path();
    let file = account_file(data_dir, AccountId(1));
    let project_id = client.add_project(server.project_dir.path()).await;
    client
        .ok(Request::SetInstructions(Instructions {
            text: "Be kind.".into(),
            also_agents_own: true,
        }))
        .await;
    client
        .wait_until(|client| instructions(client).is_some_and(|settings| settings.also_agents_own))
        .await;

    // The agent's own file there, the joined file carrying both.
    let own = data_dir.join(".mock");
    std::fs::create_dir_all(&own).expect("the agent's folder");
    std::fs::write(own.join("AGENTS.md"), "Prefer typos.\n").expect("its own file");
    server
        .handle
        .on_server(|server| server.refresh_instruction_files())
        .await;
    assert_eq!(
        std::fs::read_to_string(&file).expect("the account's file"),
        "<!-- agentZ: managed instructions -->\nBe kind.\n\nPrefer typos.\n"
    );

    // `instructions.md` rewritten by hand: the tick's read is what the next session sees.
    std::fs::write(data_dir.join("instructions.md"), "Edited by hand.\n")
        .expect("edit instructions.md");
    server
        .handle
        .on_server(|server| server.account_sync_tick())
        .await;
    assert_eq!(
        std::fs::read_to_string(&file).expect("the account's file"),
        "<!-- agentZ: managed instructions -->\nEdited by hand.\n\nPrefer typos.\n"
    );
    let thread_id = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread_id).await;
    client.prompt_and_wait(thread_id, "instructions-file").await;
    assert_eq!(
        client
            .thread(ConnectionId::Thread(thread_id))
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                Entry::AgentMessage(text) => Some(text.to_string()),
                _ => None,
            })
            .next_back()
            .unwrap_or_default(),
        "Instructions file: <!-- agentZ: managed instructions -->\nEdited by hand.\n\nPrefer typos."
    );
}
