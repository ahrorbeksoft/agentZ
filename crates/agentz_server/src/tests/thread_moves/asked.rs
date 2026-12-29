//! An agent that asks to move its thread (`agentz_thread_move`): the card, the user's yes and
//! no, and a yes given while the agent still works.

use agentz_client::thread_move::{MoveOutcome, drive, settle};
use agentz_protocol::thread::{SetupAnswer, SetupCard, SetupKind};
use agentz_protocol::{PeerMachine, Peers};
use projects::ThreadCreator;

use super::between::{Side, over, plan, two_machines_with};
use super::*;

const TOOL: &str = "agentz_thread_move";

/// A server whose agents get agentZ's tools on their ACP connection.
fn server_with_tools() -> Option<TestServer> {
    let mut command = mock_agent()?;
    command.env.insert("MOCK_MCP_ACP".into(), "1".into());
    let data_dir = tempfile::tempdir().expect("temp dir");
    let control = crate::AgentControl {
        executable: PathBuf::from("/bin/false"),
        socket: data_dir.path().join("server.sock"),
    };
    TestServer::start_with_control(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        Some(control),
    )
}

/// A thread on one machine, whose agent asks to move it to the other, and the credential it
/// has.
struct Asking {
    here: Side,
    there: Side,
    thread_id: ThreadId,
    caller: ToolCaller,
}

impl Asking {
    async fn start() -> Option<Self> {
        let (here, there) = (server_with_tools()?, TestServer::start()?);
        let (mut here, there) = two_machines_with(here, there).await;
        let thread_id = here.worktree_thread("feature").await;
        here.client.wait_until_ready(thread_id).await;
        here.client.prompt_and_wait(thread_id, "hello").await;
        here.client.ok(Request::SetPeers(peers())).await;
        let token = here
            .server
            .handle
            .on_server(move |server| server.tool_token(thread_id))
            .await
            .expect("the agent's credential");
        Some(Self {
            here,
            there,
            thread_id,
            caller: ToolCaller::Session(token),
        })
    }

    fn connection(&self) -> ConnectionId {
        ConnectionId::Thread(self.thread_id)
    }

    /// Starts a turn that runs until it's stopped.
    async fn work(&mut self) {
        let connection = self.connection();
        self.here
            .client
            .ok(Request::Prompt {
                connection,
                prompt: PromptPart::text("running"),
                message_id: None,
            })
            .await;
        self.here
            .client
            .wait_until(|client| client.thread(connection).is_working())
            .await;
    }

    async fn stop(&mut self) {
        let connection = self.connection();
        self.here.client.ok(Request::Cancel(connection)).await;
        self.here
            .client
            .wait_until(|client| !client.thread(connection).is_working())
            .await;
    }

    async fn ask(&mut self, arguments: Value) -> ToolResult {
        let caller = self.caller.clone();
        self.here.client.call_tool(caller, TOOL, arguments).await
    }

    /// Asks, and returns the card that's open for it.
    async fn ask_for_card(&mut self, arguments: Value) -> u64 {
        let answer = self.ask(arguments).await;
        assert!(!answer.is_error, "{}", answer.value);
        assert_eq!(answer.value["status"], "waiting_for_user");
        let card = answer.value["cardId"].as_u64().expect("the card's id");
        let connection = self.connection();
        self.here
            .client
            .wait_until(|client| {
                let mut cards = client.thread(connection).state.setup_cards.iter();
                cards.any(|shown| shown.id == card && shown.outcome.is_none())
            })
            .await;
        card
    }

    fn cards(&self) -> &[SetupCard] {
        &self.here.client.thread(self.connection()).state.setup_cards
    }

    fn card(&self, id: u64) -> &SetupCard {
        self.cards()
            .iter()
            .find(|card| card.id == id)
            .expect("the card")
    }

    async fn accept(&mut self, number: u8, card: u64) -> Result<MoveResponse, String> {
        let request = accept(number, self.thread_id, card);
        self.here.client.move_request(request).await
    }

    fn state(&self) -> Option<MoveState> {
        self.here.client.move_state(self.thread_id)
    }

    fn messages(&self) -> Vec<String> {
        self.here.client.user_messages(self.thread_id)
    }
}

fn accept(number: u8, thread_id: ThreadId, card: u64) -> MoveRequest {
    MoveRequest::Accept {
        id: move_id(number),
        thread_id,
        card,
        to: machine("devbox1"),
    }
}

fn peers() -> Peers {
    let peer = |name: &str, online: bool| PeerMachine {
        name: name.into(),
        id: online.then(|| format!("{name}-id")),
        host: online.then(|| format!("{name}.local")),
        online,
    };
    Peers {
        this_machine: "mac".into(),
        is_remote: false,
        machines: vec![peer("devbox1", true), peer("vps", false)],
        checkouts: Vec::new(),
    }
}

/// The agent asks while it works, and hears at once that the user has a card. Accepted, it
/// works on; once its turn is over the thread goes, and its agent there goes on with the words
/// the card showed, as its own, then with what the user queued.
#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_thread_moves_once_its_turn_is_over() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    let connection = asking.connection();
    asking.work().await;
    let card = asking
        .ask_for_card(json!({
            "machine": "DEVBOX1",
            "prompt": "recall\u{200B}\n",
        }))
        .await;
    assert_eq!(
        asking.card(card).kind,
        SetupKind::Move {
            machine: Some(machine("devbox1")),
            prompt: Some("recall".into())
        }
    );
    asking
        .here
        .client
        .ok(Request::QueueMessage {
            connection,
            prompt: PromptPart::text("later"),
            message_id: Some(1),
        })
        .await;

    // Another app says yes, and goes on from there.
    let source = asking.here.connection().await;
    let source = over(&source);
    assert_eq!(
        source(accept(1, thread_id, card)).await.expect("accepts"),
        MoveResponse::Done
    );
    asking.here.client.ok(Request::Ping).await;
    assert_eq!(asking.state(), Some(MoveState::Accepted));
    assert_eq!(
        asking.card(card).outcome.as_deref(),
        Some("You accepted the move")
    );
    assert!(asking.here.client.thread(connection).is_working());
    // A second yes, in this app: there's one move.
    assert!(asking.accept(2, card).await.is_err());
    // Nor does it ask again, or go anywhere else.
    let again = asking.ask(json!({})).await;
    assert_eq!(
        again.value["message"],
        "This thread moves to devbox1 already."
    );
    let check = asking.here.client.check_move(thread_id).await;
    assert_eq!(check.refusal, None);
    assert!(check.working.is_some());
    let elsewhere = |number: u8, to: &str| MoveRequest::Pack {
        id: move_id(number),
        thread_id,
        from: machine("mac"),
        to: machine(to),
        have: Vec::new(),
    };
    for request in [
        elsewhere(1, "devbox1"),
        elsewhere(1, "vps"),
        elsewhere(3, "devbox1"),
    ] {
        assert!(source(request).await.is_err());
        assert_eq!(asking.state(), Some(MoveState::Accepted));
    }

    asking.stop().await;
    // The queue waits for the move, and doesn't hold it up.
    asking.here.client.ok(Request::Ping).await;
    assert_eq!(asking.here.client.queued_texts(thread_id), ["later"]);
    assert_eq!(asking.here.client.check_move(thread_id).await.working, None);
    let target = asking.there.connection().await;
    let target = over(&target);
    let plan = plan(1, &asking.here, &asking.there, thread_id);
    let MoveOutcome::Moved(moved) = drive(&source, &target, plan, |_| {}).await else {
        panic!("it didn't move");
    };
    let there = &mut asking.there;
    there.wait_for_thread(moved).await;
    let connection = ConnectionId::Thread(moved);
    there.client.wait_until_ready(moved).await;
    there
        .client
        .wait_until(|client| {
            client.user_messages(moved).len() == 4 && !client.thread(connection).is_working()
        })
        .await;
    assert_eq!(
        there.client.user_messages(moved),
        ["hello", "running", "recall", "later"]
    );
    let shown = there.client.thread(connection);
    let recall = shown
        .entries()
        .iter()
        .position(|entry| matches!(entry, Entry::UserMessage(text) if text.ends_with("recall")))
        .expect("the message");
    assert_eq!(
        shown.prompt_sender(recall),
        Some(ThreadCreator::Thread(moved))
    );
    // Each is a turn of its own, though sent as the conversation was still read.
    assert_eq!(shown.steered_messages(), Vec::<usize>::new());
    assert!(
        shown.entries()[recall..]
            .iter()
            .any(|entry| matches!(entry, Entry::AgentMessage(text) if text.contains("hello"))),
        "its agent there knows the conversation"
    );

    // The answer given again sends nothing again.
    let again = settle(&source, &target, move_id(1), Vec::new()).await;
    assert_eq!(again, MoveOutcome::Moved(moved));
    there.client.ok(Request::Ping).await;
    assert_eq!(there.client.user_messages(moved).len(), 4);

    let activity = match asking
        .here
        .client
        .ok(Request::Activity { since: None })
        .await
    {
        Response::Activity(entries) => entries,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(activity.len(), 1);
    assert!(
        activity[0].summary.starts_with("Moved ") && activity[0].summary.ends_with(" to devbox1"),
        "{}",
        activity[0].summary
    );
}

/// The agent's own call ends its turn, with the card up as any approval, also through
/// `agentz_tool_call`. Without words of its own nothing runs on the other machine.
#[tokio::test(flavor = "multi_thread")]
async fn the_card_outlives_the_turn_that_asked() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    let calls = [
        format!("mcp {TOOL} {{\"machine\": \"devbox1\", \"prompt\": \"hello\"}}"),
        format!("mcp agentz_tool_call {{\"name\": \"{TOOL}\", \"arguments\": {{}}}}"),
    ];
    for call in &calls {
        asking.here.client.prompt_and_wait(thread_id, call).await;
    }
    let text = agent_text(asking.here.client.thread(asking.connection()));
    assert_eq!(text.matches("waiting_for_user").count(), 2, "{text}");
    asking
        .here
        .client
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.blocked_threads.contains(&thread_id))
        })
        .await;
    let [first, second] = asking.cards() else {
        panic!("{:?}", asking.cards());
    };
    // Asking again folds the first: what it said can't be accepted any more.
    assert_eq!(first.outcome.as_deref(), Some("Not answered"));
    assert_eq!(second.outcome, None);
    assert_eq!(
        second.kind,
        SetupKind::Move {
            machine: None,
            prompt: None
        }
    );
    let (first, second) = (first.id, second.id);
    assert!(asking.accept(1, first).await.is_err());
    asking.accept(2, second).await.expect("accepts");
    let (source, target) = (
        asking.here.connection().await,
        asking.there.connection().await,
    );
    let plan = plan(2, &asking.here, &asking.there, thread_id);
    let outcome = drive(&over(&source), &over(&target), plan, |_| {}).await;
    let MoveOutcome::Moved(moved) = outcome else {
        panic!("it didn't move: {outcome:?}");
    };
    asking.there.wait_for_thread(moved).await;
    asking.there.client.wait_until_ready(moved).await;
    assert_eq!(asking.there.client.user_messages(moved).len(), 3);
}

/// What raises no card: nowhere to go, no turn that asks, no right to, or a folder that can't
/// go.
#[tokio::test(flavor = "multi_thread")]
async fn asking_in_vain_raises_no_card() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    let message = |result: &ToolResult| {
        assert!(result.is_error, "{}", result.value);
        result.value["message"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let idle = asking.ask(json!({"machine": "devbox1"})).await;
    assert_eq!(message(&idle), "Only a running turn asks.");

    asking.work().await;
    for (machine, why) in [
        ("vps", "vps isn't connected."),
        ("mac", "This thread is on mac already."),
        (
            "nowhere",
            "There's no machine named nowhere. Machines: mac, devbox1, vps.",
        ),
    ] {
        let answer = asking.ask(json!({"machine": machine})).await;
        assert_eq!(message(&answer), why);
    }
    let long = asking.ask(json!({"prompt": "a".repeat(501)})).await;
    assert!(long.is_error);

    // Without the session's credential, as a script outside of it, or from another machine.
    let bare = asking
        .here
        .client
        .tool_failure(ToolCaller::Thread(thread_id), TOOL, json!({}))
        .await;
    assert_eq!(bare, "capability_denied");
    let relayed = asking
        .here
        .client
        .request(Request::RunApprovedTool {
            name: TOOL.into(),
            arguments: json!({}),
        })
        .await;
    assert!(
        !matches!(&relayed, Ok(Response::ToolResult(result)) if !result.is_error),
        "{relayed:?}"
    );

    let folder = asking.here.folder(thread_id);
    let merge = git(&folder, &["rev-parse", "--absolute-git-dir"]).await;
    let merge = Path::new(merge.trim()).join("MERGE_HEAD");
    std::fs::write(&merge, "0000000000000000000000000000000000000000\n").expect("write");
    let answer = asking.ask(json!({})).await;
    assert_eq!(answer.value["code"], "operation_failed");
    assert!(message(&answer).contains("merge"), "{}", answer.value);
    std::fs::remove_file(&merge).expect("remove");

    asking
        .here
        .client
        .ok(Request::SetPeers(Peers {
            machines: vec![],
            ..peers()
        }))
        .await;
    let answer = asking.ask(json!({})).await;
    assert_eq!(message(&answer), "No other machine is connected.");
    assert!(asking.cards().is_empty());

    // The turn that asked was stopped while the folder was looked at.
    asking.here.client.ok(Request::SetPeers(peers())).await;
    let late = asking
        .here
        .server
        .handle
        .on_server(move |server| {
            server.raise_move_card_for_test(thread_id, Default::default());
            server.setup_cards_open(thread_id)
        })
        .await;
    assert_eq!(late, 1, "a running turn's ask raises it");
    asking.stop().await;
    let late = asking
        .here
        .server
        .handle
        .on_server(move |server| {
            server.close_move_card(thread_id, "Not answered");
            server.raise_move_card_for_test(thread_id, Default::default());
            server.setup_cards_open(thread_id)
        })
        .await;
    assert_eq!(late, 0);
}

/// Only the app says yes, naming the machine, and Not Now is the only other answer: it starts
/// no turn, and the agent asks for no machine again until the user writes. So does Cancel after
/// a yes, whose queue then goes to the agent here.
#[tokio::test(flavor = "multi_thread")]
async fn a_no_is_kept_until_the_user_writes() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    let connection = asking.connection();
    asking.work().await;
    let card = asking.ask_for_card(json!({"machine": "devbox1"})).await;
    let mut cli = asking.here.server.connect_as(ClientKind::Cli).await;
    assert!(
        cli.request(Request::MoveThread(accept(1, thread_id, card)))
            .await
            .is_err()
    );
    let answer = |answer| Request::AnswerSetupCard {
        thread_id,
        id: card,
        answer,
    };
    for refused in [
        SetupAnswer::Allow,
        SetupAnswer::AlwaysAllow,
        SetupAnswer::Deny,
    ] {
        asking.here.client.refused(answer(refused)).await;
        assert_eq!(asking.card(card).outcome, None);
    }
    asking.here.client.ok(answer(SetupAnswer::NotNow)).await;
    assert_eq!(
        asking.card(card).outcome.as_deref(),
        Some("You chose Not Now")
    );
    for arguments in [json!({"machine": "devbox1"}), json!({})] {
        let declined = asking.ask(arguments).await;
        assert_eq!(declined.value["code"], "user_declined");
    }
    asking.stop().await;
    asking.here.client.ok(Request::Ping).await;
    assert!(!asking.here.client.thread(connection).is_working());
    assert_eq!(asking.messages(), ["hello", "running"]);

    asking.work().await;
    let card = asking.ask_for_card(json!({"prompt": "go on"})).await;
    asking.accept(2, card).await.expect("accepts");
    asking
        .here
        .client
        .ok(Request::QueueMessage {
            connection,
            prompt: PromptPart::text("later"),
            message_id: None,
        })
        .await;
    asking
        .here
        .client
        .release(&move_id(2), Release::Cancelled)
        .await
        .expect("cancels");
    assert_eq!(asking.state(), None);
    assert_eq!(
        asking.card(card).outcome.as_deref(),
        Some("You cancelled it")
    );
    asking.stop().await;
    asking
        .here
        .client
        .wait_until(|client| {
            client.user_messages(thread_id).last().map(String::as_str) == Some("later")
                && !client.thread(connection).is_working()
        })
        .await;
    assert!(!asking.messages().contains(&"go on".to_string()));
}

/// Nobody answers for a day, or the user moves it from the menu: the card folds, and no turn
/// starts. What the agent wanted to go on with isn't sent then, as the dialog didn't show it.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_left_alone_folds() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    asking.work().await;
    let card = asking.ask_for_card(json!({"prompt": "go on"})).await;
    asking.stop().await;
    let id = move_id(1);
    asking
        .here
        .client
        .pack(&id, thread_id)
        .await
        .expect("packs");
    asking.here.client.ok(Request::Ping).await;
    assert_eq!(asking.card(card).outcome.as_deref(), Some("You moved it"));
    asking
        .here
        .client
        .release(&id, Release::Cancelled)
        .await
        .expect("cancels");
    let target = asking.there.connection().await;
    let plan = plan(2, &asking.here, &asking.there, thread_id);
    let source = asking.here.connection().await;
    let outcome = drive(&over(&source), &over(&target), plan, |_| {}).await;
    let MoveOutcome::Moved(moved) = outcome else {
        panic!("it didn't move: {outcome:?}");
    };
    asking.there.wait_for_thread(moved).await;
    asking.there.client.wait_until_ready(moved).await;
    assert_eq!(
        asking.there.client.user_messages(moved),
        ["hello", "running"]
    );

    let Some(mut asking) = Asking::start().await else {
        return;
    };
    asking
        .here
        .server
        .handle
        .on_server(|server| {
            server.set_setup_times(Duration::from_millis(1), Duration::from_millis(300))
        })
        .await;
    asking.work().await;
    let card = asking.ask_for_card(json!({})).await;
    asking.stop().await;
    let connection = asking.connection();
    asking
        .here
        .client
        .wait_until(|client| {
            client
                .thread(connection)
                .state
                .setup_cards
                .iter()
                .any(|shown| shown.id == card && shown.outcome.is_some())
        })
        .await;
    assert_eq!(asking.card(card).outcome.as_deref(), Some("Not answered"));
    asking.here.client.ok(Request::Ping).await;
    assert_eq!(asking.messages(), ["hello", "running"]);
}

/// The app that said yes goes, or the server restarts, before the thread could: it stays, saying
/// so, with the queue held. Try Again takes the agent's words along; a new message here drops
/// them.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_whose_app_goes_stays_here() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    let connection = asking.connection();
    asking.work().await;
    let card = asking.ask_for_card(json!({"prompt": "hello there"})).await;
    asking
        .here
        .client
        .ok(Request::QueueMessage {
            connection,
            prompt: PromptPart::text("later"),
            message_id: None,
        })
        .await;
    let mut app = asking.here.server.connect().await;
    app.move_request(accept(1, thread_id, card))
        .await
        .expect("accepts");
    drop(app);
    asking
        .here
        .client
        .wait_until(|client| {
            matches!(client.move_state(thread_id), Some(MoveState::Failed { reason })
                if reason == "The connection was lost.")
        })
        .await;
    assert!(asking.here.client.thread(connection).is_working());
    asking.stop().await;
    asking.here.client.ok(Request::Ping).await;
    assert_eq!(asking.here.client.queued_texts(thread_id), ["later"]);

    let (source, target) = (
        asking.here.connection().await,
        asking.there.connection().await,
    );
    let plan = plan(2, &asking.here, &asking.there, thread_id);
    let outcome = drive(&over(&source), &over(&target), plan, |_| {}).await;
    let MoveOutcome::Moved(moved) = outcome else {
        panic!("it didn't move: {outcome:?}");
    };
    asking.there.wait_for_thread(moved).await;
    asking.there.client.wait_until_ready(moved).await;
    asking
        .there
        .client
        .wait_until(|client| {
            client.user_messages(moved) == ["hello", "running", "hello there", "later"]
        })
        .await;
}

/// The server restarts with a yes that waits: the thread stays here, and its next message goes
/// without what the agent had wanted.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_ends_a_yes_that_waits() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    asking.work().await;
    let card = asking.ask_for_card(json!({"prompt": "go on"})).await;
    asking.accept(1, card).await.expect("accepts");
    asking.stop().await;
    let command = mock_agent().expect("python3 was there");
    let Side { server, client, .. } = asking.here;
    let server = super::super::restarts::restart(server, client, command).await;
    let mut client = server.connect().await;
    client.watch_session().await;
    assert_eq!(
        client.move_state(thread_id),
        Some(MoveState::Failed {
            reason: "The server restarted.".into()
        })
    );
    client
        .release(&move_id(1), Release::Dismissed)
        .await
        .expect("closes");
    let thread = client.project_thread(thread_id).expect("listed");
    assert_eq!(thread.moving_to, None);
    assert_eq!(thread.failure, None);
}

/// Archiving the thread, or editing a message from before the ask, calls the move off, as the
/// ask it answered is gone. Editing one from after it doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn a_yes_ends_with_what_was_asked() {
    let Some(mut asking) = Asking::start().await else {
        return;
    };
    let thread_id = asking.thread_id;
    asking.work().await;
    let card = asking.ask_for_card(json!({})).await;
    asking.accept(1, card).await.expect("accepts");
    asking
        .here
        .client
        .ok(Request::ArchiveThread(thread_id))
        .await;
    asking.here.client.ok(Request::Ping).await;
    assert_eq!(asking.state(), None);
    asking
        .here
        .client
        .ok(Request::UnarchiveThread(thread_id))
        .await;
    asking.stop().await;

    asking.here.client.prompt_and_wait(thread_id, "hello").await;
    asking.work().await;
    let card = asking.ask_for_card(json!({})).await;
    asking.accept(2, card).await.expect("accepts");
    asking.stop().await;
    let entry = asking
        .here
        .client
        .thread(asking.connection())
        .entries()
        .iter()
        .rposition(|entry| matches!(entry, Entry::UserMessage(text) if &**text == "hello"))
        .expect("the message before");
    asking
        .here
        .client
        .ok(Request::EditMessage {
            thread_id,
            entry,
            prompt: PromptPart::text("Stay"),
            put_files_back: false,
        })
        .await;
    asking.here.client.ok(Request::Ping).await;
    assert_eq!(asking.state(), None);
}
