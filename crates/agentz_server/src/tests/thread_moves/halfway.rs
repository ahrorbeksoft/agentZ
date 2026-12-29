//! Moves that fail halfway: whatever breaks, one of the two machines has the thread afterwards,
//! with its work, and the other keeps nothing of it.

use agentz_client::Connection;
use agentz_client::thread_move::{Machine, MoveOutcome, MoveStep, boxed, drive, settle};

use super::between::{Side, move_thread, over, plan, two_machines};
use super::*;

/// What happens to a request on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    /// It's answered with an error, unseen by the server.
    Error,
    /// The server does it, and its answer is lost.
    AnswerLost,
    /// The connection ends before it.
    Gone,
    /// The connection ends once the server has done it.
    GoneAfter,
}

/// The steps in their order, by the request each sends.
const STEPS: [&str; 8] = [
    "Prepare",
    "Pack",
    "Receive",
    "ReadPart",
    "WritePart",
    "Confirm",
    "Import",
    "Finish",
];

/// The machine, failing the first request of that name.
fn failing(connection: &Connection, step: &'static str, fault: Fault) -> impl Machine {
    let connection = connection.clone();
    let machine = over(&connection);
    let has_failed = std::sync::atomic::AtomicBool::new(false);
    move |request| {
        let is_it = format!("{request:?}").starts_with(step)
            && !has_failed.swap(true, std::sync::atomic::Ordering::Relaxed);
        if !is_it {
            return machine(request);
        }
        let connection = connection.clone();
        match fault {
            Fault::Error => boxed(async { anyhow::bail!("it broke") }),
            Fault::Gone => {
                connection.close();
                machine(request)
            }
            Fault::AnswerLost | Fault::GoneAfter => {
                let answer = machine(request);
                boxed(async move {
                    answer.await.ok();
                    if fault == Fault::GoneAfter {
                        connection.close();
                    }
                    anyhow::bail!("its answer was lost")
                })
            }
        }
    }
}

/// The thread there that a move brought.
fn brought(side: &Side, id: &MoveId) -> Option<ThreadId> {
    let projects = side.client.projects.as_ref()?;
    let mut threads = projects
        .threads
        .iter()
        .filter(|thread| thread.moves.iter().any(|moved| moved.id == *id));
    let thread_id = threads.next()?.id;
    assert!(threads.next().is_none(), "two threads of one move");
    Some(thread_id)
}

/// Everything of a machine that a failed move could leave something in.
async fn everything_of(side: &Side) -> Vec<String> {
    let project = side.server.project_dir.path();
    let data = side.server.data_dir.path();
    let mut found = vec![
        git(
            project,
            &["for-each-ref", "--format=%(refname) %(objectname)"],
        )
        .await,
        git(project, &["worktree", "list"]).await,
    ];
    for folder in [
        "worktrees",
        "transcripts",
        "attachments",
        "chats",
        "artifacts",
    ] {
        let mut names: Vec<String> = std::fs::read_dir(data.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| format!("{folder}/{}", entry.file_name().to_string_lossy()))
            .collect();
        names.sort();
        found.push(names.join("\n"));
    }
    found
}

fn moves_folders(side: &Side) -> Vec<PathBuf> {
    let moves = side.server.data_dir.path().join("moves");
    ["in", "out"]
        .into_iter()
        .flat_map(|folder| std::fs::read_dir(moves.join(folder)))
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

/// The app is connected to both machines again: it asks what became of a move that's still
/// open, as it does with each it sees.
async fn settled(here: &mut Side, there: &mut Side, id: &MoveId, thread_id: ThreadId) {
    // Its state so far, then what the source hears of the connection's end.
    here.client.ok(Request::Ping).await;
    here.client
        .wait_until(|client| client.move_state(thread_id) != Some(MoveState::Sending))
        .await;
    if let Some(MoveState::Confirming { changed }) = here.client.move_state(thread_id) {
        let (source, target) = (here.connection().await, there.connection().await);
        let outcome = settle(&over(&source), &over(&target), id.clone(), changed).await;
        assert!(!matches!(outcome, MoveOutcome::Unknown), "still open");
    }
    here.client
        .wait_until(|client| {
            !matches!(
                client.move_state(thread_id),
                Some(MoveState::Sending | MoveState::Confirming { .. })
            )
        })
        .await;
    if let Some(MoveState::Moved { thread_id }) = here.client.move_state(thread_id) {
        there.wait_for_thread(thread_id).await;
    }
}

/// Exactly one of the two takes messages, with the thread's work. Whether it's the one there.
async fn one_goes_on(here: &mut Side, there: &mut Side, id: &MoveId, thread_id: ThreadId) -> bool {
    let has_moved = here.thread(thread_id).has_moved();
    let there_id = brought(there, id);
    assert_eq!(there_id.is_some(), has_moved, "two copies, or none");
    let (side, thread_id) = match there_id {
        Some(there_id) => (there, there_id),
        None => (here, thread_id),
    };
    let folder = side.folder(thread_id);
    assert_eq!(
        std::fs::read_to_string(folder.join("work.txt")).expect("the work"),
        "unsaved\n"
    );
    assert_eq!(
        git(&folder, &["status", "--porcelain"]).await,
        "?? work.txt\n"
    );
    side.client.wait_until_ready(thread_id).await;
    assert_eq!(
        side.client.user_messages(thread_id)[..1],
        ["write work.txt unsaved"]
    );
    side.client.prompt_and_wait(thread_id, "still here").await;
    has_moved
}

/// At each step, whichever machine it's asked of answers with an error, or its answer or its
/// connection is lost before or after it did it.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_breaks_at_any_step_leaves_one_thread() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let mut number = 0;
    for step in STEPS {
        for fault in [
            Fault::Error,
            Fault::AnswerLost,
            Fault::Gone,
            Fault::GoneAfter,
        ] {
            number += 1;
            eprintln!("{step}: {fault:?}");
            let thread_id = here.worktree_thread(&format!("feature-{number}")).await;
            here.client.wait_until_ready(thread_id).await;
            here.client
                .prompt_and_wait(thread_id, "write work.txt unsaved")
                .await;
            let before = everything_of(&there).await;
            let plan = plan(number, &here, &there, thread_id);
            let id = plan.id.clone();
            let (source, target) = (here.connection().await, there.connection().await);
            let outcome = drive(
                &failing(&source, step, fault),
                &failing(&target, step, fault),
                plan,
                |_| {},
            )
            .await;
            drop((source, target));
            settled(&mut here, &mut there, &id, thread_id).await;
            let has_moved = one_goes_on(&mut here, &mut there, &id, thread_id).await;
            match outcome {
                MoveOutcome::Moved(_) => assert!(has_moved, "it said it moved"),
                MoveOutcome::Stayed(_) => assert!(!has_moved, "it said it stayed"),
                MoveOutcome::Unknown => {}
            }
            if !has_moved {
                assert_eq!(everything_of(&there).await, before);
            }
            let refs = git(
                here.server.project_dir.path(),
                &["for-each-ref", "refs/agentz/moves"],
            )
            .await;
            assert_eq!(refs, "", "left in the project it came from");
            // The one there keeps what arrived whole for a day, in case it's asked to take it.
            let is_kept = step == "Confirm" && matches!(fault, Fault::Gone);
            eventually("the packed files are gone", || {
                let left = moves_folders(&here).len() + moves_folders(&there).len();
                left == usize::from(is_kept)
            })
            .await;
            for folder in moves_folders(&there) {
                std::fs::remove_dir_all(folder).expect("clean up");
            }
        }
    }
}

/// Something that stands in the way of a file or folder being written, as a full disk would.
pub(super) struct Blocked {
    path: PathBuf,
    aside: PathBuf,
}

impl Blocked {
    pub fn new(path: PathBuf) -> Self {
        let aside = path.with_extension("aside");
        std::fs::rename(&path, &aside).ok();
        if path.extension().is_some() {
            // A folder with something in it, which no file takes the place of.
            std::fs::create_dir_all(path.join("in the way")).expect("block");
        } else {
            std::fs::write(&path, "in the way").expect("block");
        }
        Self { path, aside }
    }
}

impl Drop for Blocked {
    fn drop(&mut self) {
        let removed = match self.path.is_dir() {
            true => std::fs::remove_dir_all(&self.path),
            false => std::fs::remove_file(&self.path),
        };
        removed.expect("unblock");
        std::fs::rename(&self.aside, &self.path).ok();
    }
}

/// The machine it goes to can't write its folder, conversation or state: it says so and keeps
/// nothing, and the thread goes on where it was. The same when its own machine can't note that
/// it asked the other.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_that_cant_write_keeps_nothing() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    for (number, blocked) in [
        "worktrees",
        "transcripts",
        "queues.json",
        "state.json",
        "here",
    ]
    .into_iter()
    .enumerate()
    {
        eprintln!("{blocked}");
        let number = number as u8 + 1;
        let thread_id = here.worktree_thread(&format!("feature-{number}")).await;
        here.client.wait_until_ready(thread_id).await;
        here.client
            .prompt_and_wait(thread_id, "write work.txt unsaved")
            .await;
        let before = everything_of(&there).await;
        let plan = plan(number, &here, &there, thread_id);
        let id = plan.id.clone();
        let (source, target) = (here.connection().await, there.connection().await);
        if blocked == "queues.json" {
            here.queue(thread_id, vec![PromptPart::text("queued")])
                .await;
        }
        let path = match blocked {
            "here" => here.server.data_dir.path().join("state.json"),
            name => there.server.data_dir.path().join(name),
        };
        let mut in_the_way = None;
        let outcome = drive(&over(&source), &over(&target), plan, |step| {
            if step == MoveStep::SettingUp {
                in_the_way = Some(Blocked::new(path.clone()));
            }
        })
        .await;
        assert!(
            matches!(outcome, MoveOutcome::Stayed(_)),
            "{blocked}: {outcome:?}"
        );
        drop(in_the_way);
        here.server
            .handle
            .on_server(move |server| server.let_queue_go_for_test(thread_id))
            .await;
        settled(&mut here, &mut there, &id, thread_id).await;
        assert!(matches!(
            here.client.move_state(thread_id),
            Some(MoveState::Failed { .. })
        ));
        assert!(!one_goes_on(&mut here, &mut there, &id, thread_id).await);
        assert_eq!(everything_of(&there).await, before);
    }
}

/// Sizes that add up to more than there can be are too much, not a crash.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_too_big_to_add_up_is_refused() {
    let Some((_here, mut there)) = two_machines().await else {
        return;
    };
    let file = |bytes| agentz_protocol::thread_move::PackedFile {
        bytes,
        sha256: "0".repeat(64),
    };
    let request = MoveRequest::Receive {
        id: move_id(1),
        project_id: Some(there.project_id),
        agent_id: AgentId::new("mock"),
        account: AccountChoice::Account(AccountId(1)),
        same_login: false,
        files: vec![file(u64::MAX), file(5)],
    };
    let refused = there.client.move_request(request).await;
    assert_eq!(refused, Err("a move takes 500 MB at most".into()));
}

/// Asked twice, and by two apps at once, the machine makes one thread and gives one answer,
/// also once that thread was deleted. What was dropped, or never came, it refuses.
#[tokio::test(flavor = "multi_thread")]
async fn an_import_is_decided_once() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let thread_id = here.worktree_thread("feature").await;
    here.client.wait_until_ready(thread_id).await;
    here.client
        .prompt_and_wait(thread_id, "write work.txt unsaved")
        .await;
    let first = plan(1, &here, &there, thread_id);
    let id = first.id.clone();
    let (source, target) = (here.connection().await, there.connection().await);
    // The app goes as it asks.
    let outcome = drive(
        &over(&source),
        &failing(&target, "Import", Fault::Error),
        first,
        |_| {},
    )
    .await;
    assert_eq!(outcome, MoveOutcome::Unknown);
    let import = MoveRequest::Import {
        id: id.clone(),
        changed: Vec::new(),
    };
    let (one, other) = (there.connection().await, there.connection().await);
    let (one, other) = (over(&one), over(&other));
    let answers = tokio::join!(one(import.clone()), other(import.clone()));
    let (Ok(answer), Ok(other_answer)) = answers else {
        panic!("both hear: {answers:?}");
    };
    assert_eq!(answer, other_answer);
    let MoveResponse::Imported {
        thread_id: there_id,
    } = answer
    else {
        panic!("it was refused: {answer:?}");
    };
    settled(&mut here, &mut there, &id, thread_id).await;
    assert!(one_goes_on(&mut here, &mut there, &id, thread_id).await);
    // Too late: it's there.
    assert!(one(MoveRequest::Drop { id: id.clone() }).await.is_err());
    there.client.ok(Request::DeleteThread(there_id)).await;
    assert_eq!(one(import).await.expect("answers"), answer);

    let never = MoveRequest::Import {
        id: move_id(7),
        changed: Vec::new(),
    };
    for _ in 0..2 {
        assert!(matches!(
            one(never.clone()).await,
            Ok(MoveResponse::Refused(_))
        ));
    }
    // One given back before it was asked for isn't taken later.
    let thread_id = here.worktree_thread("feature-2").await;
    here.client.wait_until_ready(thread_id).await;
    here.client
        .prompt_and_wait(thread_id, "write work.txt unsaved")
        .await;
    let second = plan(2, &here, &there, thread_id);
    let id = second.id.clone();
    let source = here.connection().await;
    let outcome = drive(
        &failing(&source, "Confirm", Fault::Error),
        &one,
        second,
        |_| {},
    )
    .await;
    assert!(matches!(outcome, MoveOutcome::Stayed(_)), "{outcome:?}");
    let late = one(MoveRequest::Import {
        id: id.clone(),
        changed: Vec::new(),
    })
    .await;
    assert!(matches!(late, Ok(MoveResponse::Refused(_))), "{late:?}");
    settled(&mut here, &mut there, &id, thread_id).await;
    assert!(!one_goes_on(&mut here, &mut there, &id, thread_id).await);
}

/// Cancelled while it's sent, it goes on here and nothing of it stays there. Moved after that,
/// it goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_move_can_be_made_again() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let thread_id = here.worktree_thread("feature").await;
    here.client.wait_until_ready(thread_id).await;
    here.client
        .prompt_and_wait(thread_id, "write work.txt unsaved")
        .await;
    let before = everything_of(&there).await;
    let first = plan(1, &here, &there, thread_id);
    let id = first.id.clone();
    let (source, target) = (here.connection().await, there.connection().await);
    let (source, target) = (over(&source), over(&target));
    let mut cancelled = None;
    let outcome = drive(&source, &target, first, |step| {
        if matches!(step, MoveStep::Sending { sent: 1.., .. }) && cancelled.is_none() {
            cancelled = Some(source(MoveRequest::Release {
                id: id.clone(),
                why: Release::Cancelled,
            }));
        }
    })
    .await;
    assert!(cancelled.expect("cancelled").await.is_ok());
    assert!(matches!(outcome, MoveOutcome::Stayed(_)), "{outcome:?}");
    settled(&mut here, &mut there, &id, thread_id).await;
    assert!(!one_goes_on(&mut here, &mut there, &id, thread_id).await);
    assert_eq!(everything_of(&there).await, before);
    let again = plan(2, &here, &there, thread_id);
    let id = again.id.clone();
    move_thread(&mut here, &mut there, again).await;
    assert!(one_goes_on(&mut here, &mut there, &id, thread_id).await);
}
