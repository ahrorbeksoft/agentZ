//! Threads that move between two servers, passed between them as the app does
//! ([`agentz_client::thread_move::drive`]).

use agentz_client::Connection;
use agentz_client::thread_move::{Machine, MoveOutcome, MovePlan, boxed, check, drive};

use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::workspace::WorkspaceChoice;
use base64::Engine as _;
use projects::{MovedFrom, WorkspaceKind};

use super::*;

/// A machine with a server, a client that watches it and the app's connection for the move.
pub(super) struct Side {
    pub server: TestServer,
    pub client: TestClient,
    pub project_id: ProjectId,
    pub name: &'static str,
}

impl Side {
    async fn with(name: &'static str, server: TestServer) -> Self {
        let mut client = server.connect().await;
        client.watch_session().await;
        let project_id = client.add_project(server.project_dir.path()).await;
        Self {
            server,
            client,
            project_id,
            name,
        }
    }

    /// A connection of its own, so ending it is the app going away in the middle.
    pub async fn connection(&self) -> Connection {
        let (stream, server_side) = tokio::io::duplex(1 << 20);
        self.server.handle.serve(server_side);
        connect(stream).await
    }

    pub fn thread(&self, thread_id: ThreadId) -> &projects::Thread {
        self.client.project_thread(thread_id).expect("listed")
    }

    pub fn folder(&self, thread_id: ThreadId) -> PathBuf {
        self.thread(thread_id)
            .workspace
            .clone()
            .unwrap_or_else(|| self.server.project_dir.path().to_path_buf())
    }

    pub async fn worktree_thread(&mut self, branch: &str) -> ThreadId {
        let Response::ThreadCreated(thread_id) = self
            .client
            .ok(Request::CreateThread {
                project_id: self.project_id,
                agent_id: AgentId::new("mock"),
                workspace: WorkspaceChoice::New {
                    kind: WorkspaceKind::Worktree,
                    base: None,
                    branch: Some(branch.into()),
                },
                account: Default::default(),
                config_options: Vec::new(),
            })
            .await
        else {
            panic!("expected a thread");
        };
        thread_id
    }

    /// Queues messages that its agent doesn't take here.
    pub async fn queue(&self, thread_id: ThreadId, prompts: Vec<Vec<PromptPart>>) {
        self.server
            .handle
            .on_server(move |server| {
                for prompt in prompts {
                    server.queue_for_test(thread_id, prompt);
                }
            })
            .await;
    }

    /// Waits until the app hears of the thread that came.
    pub async fn wait_for_thread(&mut self, thread_id: ThreadId) {
        self.client
            .wait_until(|client| {
                client
                    .project_thread(thread_id)
                    .is_some_and(|thread| !thread.has_moved())
            })
            .await;
    }
}

pub(super) async fn connect(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + 'static,
) -> Connection {
    let (connection, mut events) = Connection::new(
        &tokio::runtime::Handle::current(),
        stream,
        ClientKind::App,
        "0.0.0-test".into(),
        TIMEOUT,
    )
    .await
    .expect("connects");
    // The answers come with the events.
    tokio::spawn(async move { while events.next().await.is_some() {} });
    connection
}

pub(super) fn over(connection: &Connection) -> impl Machine + use<> {
    let connection = connection.clone();
    move |request| {
        let answer = connection.request(Request::MoveThread(request));
        boxed(async move {
            match answer.await? {
                Response::MoveThread(answer) => Ok(answer),
                answer => anyhow::bail!("unexpected answer: {answer:?}"),
            }
        })
    }
}

/// Two machines with the same project, cloned from the first one.
pub(super) async fn two_machines() -> Option<(Side, Side)> {
    Some(two_machines_with(TestServer::start()?, TestServer::start()?).await)
}

pub(super) async fn two_machines_with(here: TestServer, there: TestServer) -> (Side, Side) {
    make_repository(here.project_dir.path()).await;
    let folder = there.project_dir.path();
    git(
        folder,
        &[
            "clone",
            "--quiet",
            &here.project_dir.path().to_string_lossy(),
            ".",
        ],
    )
    .await;
    git(folder, &["config", "user.name", "Test"]).await;
    git(folder, &["config", "user.email", "test@example.com"]).await;
    (
        Side::with("mac", here).await,
        Side::with("devbox1", there).await,
    )
}

pub(super) fn plan(number: u8, from: &Side, to: &Side, thread_id: ThreadId) -> MovePlan {
    MovePlan {
        id: move_id(number),
        thread_id,
        from: machine(from.name),
        to: machine(to.name),
        project_id: Some(to.project_id),
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(AccountId(1)),
        same_login: false,
        commits: Vec::new(),
    }
}

pub(super) async fn move_thread(from: &mut Side, to: &mut Side, mut plan: MovePlan) -> ThreadId {
    let (source, target) = (from.connection().await, to.connection().await);
    let (source, target) = (over(&source), over(&target));
    let checked = check(&source, plan.thread_id).await.expect("checks");
    assert_eq!(checked.refusal, None);
    plan.commits = checked.commits;
    let left = plan.thread_id;
    let MoveOutcome::Moved(thread_id) = drive(&source, &target, plan, |_| {}).await else {
        panic!("it didn't move");
    };
    to.wait_for_thread(thread_id).await;
    from.client
        .wait_until(|client| client.move_state(left) == Some(MoveState::Moved { thread_id }))
        .await;
    thread_id
}

async fn attachment(client: &mut TestClient, thread_id: ThreadId) -> AttachmentId {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 120, 200, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    let data = base64::engine::general_purpose::STANDARD.encode(&png);
    match client
        .ok(Request::AddAttachment {
            thread_id,
            mime_type: "image/png".into(),
            data,
        })
        .await
    {
        Response::Attachment(id) => id,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// A thread with a bit of everything goes on on the other machine as it was: its conversation,
/// its files as git tells them, each turn's changes with Revert, and nothing that names the
/// machine it left. Its agent there is new, and is told the conversation.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_goes_on_on_another_machine() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let thread_id = here.worktree_thread("feature").await;
    // So the ids differ: a thread there would answer to one that wasn't changed.
    for _ in 0..3 {
        there.client.create_thread_in(there.project_id).await;
    }
    let asking = here.client.create_thread_in(here.project_id).await;
    here.client.wait_until_ready(thread_id).await;
    here.client
        .ok(Request::SetConfigOption {
            connection: ConnectionId::Thread(thread_id),
            config_id: acp::SessionConfigId::new("effort"),
            value: acp::SessionConfigOptionValue::value_id("high"),
        })
        .await;
    here.client
        .prompt_and_wait(thread_id, "write src/a.rs one")
        .await;
    let old_folder = here.folder(thread_id);
    let old_file = old_folder.join("src/a.rs");
    here.client
        .prompt_and_wait(thread_id, "write src/b.rs two")
        .await;
    let image = attachment(&mut here.client, thread_id).await;
    let Response::UploadedFile(uploaded) = here
        .client
        .ok(Request::UploadFile {
            thread_id,
            name: "notes.txt".into(),
            data: base64::engine::general_purpose::STANDARD.encode("remember this"),
        })
        .await
    else {
        panic!("expected the file");
    };
    let connection = ConnectionId::Thread(thread_id);
    here.client
        .ok(Request::Prompt {
            connection,
            prompt: vec![
                PromptPart::Text("see ".into()),
                PromptPart::Image(image.clone()),
                PromptPart::Text(" and ".into()),
                PromptPart::Path(uploaded.clone()),
                PromptPart::Text(" and ".into()),
                PromptPart::Thread(asking),
            ],
            message_id: None,
        })
        .await;
    here.client
        .wait_until(|client| {
            client.user_messages(thread_id).len() == 3 && !client.thread(connection).is_working()
        })
        .await;
    let call = json!([{"toolCallId": "read", "title": format!("Read {}", old_file.display()),
        "kind": "read", "status": "completed", "locations": [{"path": old_file}]}]);
    here.client
        .prompt_and_wait(thread_id, &format!("tool-call {call}"))
        .await;
    here.client
        .tool(
            asking,
            "agentz_thread_send",
            json!({"threadId": thread_id.0, "message": "from the other thread"}),
        )
        .await;
    here.client
        .wait_until(|client| {
            client.user_messages(thread_id).len() == 5 && !client.thread(connection).is_working()
        })
        .await;
    here.client
        .ok(Request::PinThread {
            thread_id,
            order_key: None,
        })
        .await;
    here.client
        .ok(Request::SetUnsentText {
            thread_id,
            text: Some("not sent yet".into()),
            mentions: Vec::new(),
        })
        .await;
    // On another account since, with what waits for its first message.
    let Response::AccountAdded(work) = here
        .client
        .ok(Request::AddAccount(AgentId::new("mock")))
        .await
    else {
        panic!("expected an account");
    };
    here.client
        .ok(Request::SwitchAgent {
            thread_id,
            agent_id: AgentId::new("mock"),
            account: AccountChoice::Account(work),
            config_options: Vec::new(),
        })
        .await;
    here.client
        .wait_until(|client| {
            client
                .project_thread(thread_id)
                .is_some_and(|thread| thread.account == Some(work))
                && !client.thread(connection).pending_handoffs().is_empty()
        })
        .await;
    // What isn't committed, in each way git tells it.
    std::fs::write(old_folder.join("README.md"), "Staged.\n").expect("write");
    git(&old_folder, &["add", "README.md"]).await;
    std::fs::write(old_folder.join("README.md"), "Staged, then changed.\n").expect("write");
    let status = git(&old_folder, &["status", "--porcelain"]).await;
    let before = here.client.thread(connection).clone();

    let plan = plan(1, &here, &there, thread_id);
    let moved = move_thread(&mut here, &mut there, plan).await;
    assert_ne!(moved, thread_id);
    let there_connection = ConnectionId::Thread(moved);
    there.client.wait_until_ready(moved).await;
    let folder = there.folder(moved);
    assert_ne!(folder, there.server.project_dir.path());
    let data_there = there.server.data_dir.path().canonicalize().expect("a path");
    assert!(folder.starts_with(data_there));
    assert_eq!(git(&folder, &["status", "--porcelain"]).await, status);
    assert_eq!(
        std::fs::read_to_string(folder.join("README.md")).expect("read"),
        "Staged, then changed.\n"
    );
    assert_eq!(
        git(&folder, &["branch", "--show-current"]).await.trim(),
        "feature"
    );

    let thread = there.thread(moved);
    assert_eq!(thread.title, here.thread(thread_id).title);
    assert!(thread.pinned_at.is_some());
    assert_eq!(thread.unsent_text.as_deref(), Some("not sent yet"));
    assert_eq!(thread.account, Some(AccountId(1)));
    assert_eq!(thread.session_login, None);
    let [
        MovedFrom {
            from,
            thread_id: left,
            entries,
            notes,
            ..
        },
    ] = thread.moves.as_slice()
    else {
        panic!("one move: {:?}", thread.moves);
    };
    assert_eq!((from.id.as_str(), *left), ("mac-id", thread_id));
    assert_eq!(*entries, before.entries().len());
    assert!(notes.is_empty(), "{notes:?}");

    // The same conversation, entry by entry, with nothing of the old machine in it.
    let after = there.client.thread(there_connection).clone();
    assert_eq!(after.entries().len(), before.entries().len());
    assert_eq!(
        after.state.finished_turns.len(),
        before.state.finished_turns.len()
    );
    let conversation = format!("{:?}", after.entries());
    for name in [
        old_folder.to_string_lossy().into_owned(),
        here.server.data_dir.path().to_string_lossy().into_owned(),
        "](agentz://thread/".into(),
    ] {
        assert!(!conversation.contains(&name), "{name} in {conversation}");
    }
    let new_file = folder.join("src/a.rs");
    assert!(after.entries().iter().any(|entry| matches!(
        entry,
        Entry::ToolCall(call) if call.locations == [new_file.clone()]
    )));
    let Response::AttachmentData(_) = there
        .client
        .ok(Request::Attachment {
            thread_id: moved,
            id: image.clone(),
            thumbnail: false,
        })
        .await
    else {
        panic!("expected the image");
    };
    let uploads = there
        .server
        .data_dir
        .path()
        .join("attachments")
        .join(moved.0.to_string());
    let name = uploaded.file_name().expect("a name");
    let kept = walk(&uploads)
        .into_iter()
        .find(|path| path.file_name() == Some(name))
        .expect("the uploaded file");
    assert!(conversation.contains(&*kept.to_string_lossy()));
    assert_eq!(
        std::fs::read_to_string(kept).expect("read"),
        "remember this"
    );

    // Its agent is a new one, in the new folder, told the conversation with the next message.
    there.client.prompt_and_wait(moved, "hello there").await;
    let said = agent_text(there.client.thread(there_connection));
    assert!(
        said.ends_with("Echo: hello there [with agentz://handoff]"),
        "{said}"
    );
    there.client.prompt_and_wait(moved, "recall").await;
    let said = agent_text(there.client.thread(there_connection));
    let remembered = said.rsplit_once("Remembered: ").expect("recalls").1;
    for message in ["write src/a.rs one", "from the other thread"] {
        assert!(remembered.contains(message), "{remembered}");
    }
    assert!(!remembered.contains("agentz://thread"), "{remembered}");
    there.client.prompt_and_wait(moved, "settings").await;
    let said = agent_text(there.client.thread(there_connection));
    assert!(said.ends_with("high"), "{said}");
    assert!(!folder.join("src/c.rs").exists());
    there
        .client
        .prompt_and_wait(moved, "write src/c.rs three")
        .await;
    assert!(folder.join("src/c.rs").exists());
    assert!(!old_folder.join("src/c.rs").exists());

    // The turns it had keep their changes, and the last one is put back and taken back.
    let diff = there.client.thread_diff(moved, DiffScope::Turn(2)).await;
    assert_eq!(
        diff_files(&diff),
        vec![("src/b.rs", FileChange::Added, 1, 0)]
    );
    there
        .client
        .ok(Request::RestoreCheckpoint {
            thread_id: moved,
            scope: DiffScope::LatestTurn,
        })
        .await;
    assert!(!folder.join("src/c.rs").exists());
    assert!(folder.join("src/b.rs").exists());
    there
        .client
        .ok(Request::UndoRevert {
            thread_id: moved,
            scope: DiffScope::All,
            discard_changes: false,
        })
        .await;
    assert!(folder.join("src/c.rs").exists());

    // The one that stayed says where it goes on.
    assert_eq!(
        here.client
            .tool_failure(
                ToolCaller::Thread(asking),
                "agentz_thread_send",
                json!({"threadId": thread_id.0, "message": "hello"}),
            )
            .await,
        "thread_moved"
    );
    assert!(old_folder.join("src/a.rs").exists());
}

fn walk(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.path().is_dir() {
            true => files.extend(walk(&entry.path())),
            false => files.push(entry.path()),
        }
    }
    files
}

/// Turns taken back before the move can be put back after it.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_reverted_can_be_put_back_after_a_move() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let thread_id = here.worktree_thread("feature").await;
    here.client.wait_until_ready(thread_id).await;
    for text in ["write a.txt one", "write b.txt two"] {
        here.client.prompt_and_wait(thread_id, text).await;
    }
    here.client
        .ok(Request::RestoreCheckpoint {
            thread_id,
            scope: DiffScope::LatestTurn,
        })
        .await;
    let plan = plan(1, &here, &there, thread_id);
    let moved = move_thread(&mut here, &mut there, plan).await;
    let folder = there.folder(moved);
    assert!(folder.join("a.txt").exists() && !folder.join("b.txt").exists());
    let diff = there.client.thread_diff(moved, DiffScope::All).await;
    assert!(diff.undo_revert);
    assert_eq!(diff_files(&diff), vec![("a.txt", FileChange::Added, 1, 0)]);
    there
        .client
        .ok(Request::UndoRevert {
            thread_id: moved,
            scope: DiffScope::All,
            discard_changes: false,
        })
        .await;
    assert!(folder.join("b.txt").exists());
}

/// A thread in the project's own folder gets a worktree there, with a branch of its own as
/// `main` is the project's. The project's folder isn't touched. A thread nobody used for a long
/// while isn't put away as it arrives.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_on_the_default_branch_gets_its_own_there() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let thread_id = here.client.create_thread_in(here.project_id).await;
    here.client.wait_until_ready(thread_id).await;
    here.client
        .prompt_and_wait(thread_id, "write a.txt one")
        .await;
    let left_at = std::time::SystemTime::now();
    let plan = plan(1, &here, &there, thread_id);
    let moved = move_thread(&mut here, &mut there, plan).await;
    let folder = there.folder(moved);
    assert_ne!(folder, there.server.project_dir.path());
    let branch = git(&folder, &["branch", "--show-current"]).await;
    assert_ne!(branch.trim(), "main");
    let notes = &there.thread(moved).moves[0].notes;
    assert!(
        matches!(
            notes.as_slice(),
            [projects::MoveNote::OwnBranch { branch: own, had, .. }]
                if own == branch.trim() && had.as_deref() == Some("main")
        ),
        "{notes:?}"
    );
    let project = there.server.project_dir.path();
    assert_eq!(git(project, &["status", "--porcelain"]).await, "");
    assert_eq!(
        git(project, &["branch", "--show-current"]).await.trim(),
        "main"
    );
    // Auto-archive counts from its arrival, however long ago it was last active.
    let (there, here) = (there.thread(moved), here.thread(thread_id));
    assert_eq!(there.last_activity_at, here.last_activity_at);
    assert!(there.woke_at.is_some_and(|woke_at| woke_at >= left_at));
}

/// A chat goes with its folder's files, and works in a folder of its own there.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_goes_on_on_another_machine() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let chat = here.client.create_thread_in(ProjectId::CHATS).await;
    here.client.wait_until_ready(chat).await;
    here.client
        .prompt_and_wait(chat, "write plan/notes.md one")
        .await;
    let mut plan = plan(1, &here, &there, chat);
    plan.project_id = None;
    let moved = move_thread(&mut here, &mut there, plan).await;
    let folder = there.folder(moved);
    assert!(there.thread(moved).is_chat());
    assert_eq!(
        folder.parent(),
        Some(there.server.data_dir.path().join("chats").as_path())
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("plan/notes.md")).expect("read"),
        "one\n"
    );
    there.client.wait_until_ready(moved).await;
    there
        .client
        .prompt_and_wait(moved, "write two.md two")
        .await;
    assert!(folder.join("two.md").exists());
}
