//! Threads that come back to a machine they left.

use agentz_client::thread_move::{MoveOutcome, MoveStep, drive};

use super::between::{Side, move_thread, over, plan, two_machines_with};
use super::halfway::Blocked;
use super::*;

/// The mock with sessions it takes up again, as Claude Agent does.
fn server_that_resumes() -> Option<(TestServer, tempfile::TempDir)> {
    let history = tempfile::tempdir().expect("temp dir");
    let mut command = mock_agent()?;
    command.args.push(
        history
            .path()
            .join("history.json")
            .to_string_lossy()
            .into_owned(),
    );
    command.env.insert("MOCK_RESUME".into(), "1".into());
    let server = TestServer::start_with_agent(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
    )?;
    Some((server, history))
}

async fn worktrees(side: &Side) -> usize {
    git(side.server.project_dir.path(), &["worktree", "list"])
        .await
        .lines()
        .count()
}

fn threads_of_the_app(side: &Side) -> usize {
    side.client
        .projects
        .as_ref()
        .map_or(0, |projects| projects.threads.len())
}

/// There and back, twice: each machine keeps one thread and one folder for it, on its branch.
/// Back, it's in the folder it left, with what git ignores there, and its agent goes on in its
/// own session, told what happened on the other machine.
#[tokio::test(flavor = "multi_thread")]
async fn there_and_back_twice_is_one_thread_a_machine() {
    let (Some((here, _here_history)), Some((there, _there_history))) =
        (server_that_resumes(), server_that_resumes())
    else {
        return;
    };
    let (mut here, mut there) = two_machines_with(here, there).await;
    let thread_id = here.worktree_thread("feature").await;
    here.client.wait_until_ready(thread_id).await;
    here.client
        .prompt_and_wait(thread_id, "write start.txt one")
        .await;
    let folder = here.folder(thread_id);
    std::fs::write(folder.join(".env"), "TOKEN=here\n").expect("write");
    let session = here.thread(thread_id).session_id.clone();
    assert!(session.is_some());
    let connection = ConnectionId::Thread(thread_id);
    let mut there_id = None;
    for round in 0..2u8 {
        let away = plan(round * 2 + 1, &here, &there, thread_id);
        let moved = move_thread(&mut here, &mut there, away).await;
        assert_eq!(*there_id.get_or_insert(moved), moved);
        there.client.wait_until_ready(moved).await;
        there
            .client
            .prompt_and_wait(moved, &format!("write away-{round}.txt two"))
            .await;
        let home = plan(round * 2 + 2, &there, &here, moved);
        assert_eq!(move_thread(&mut there, &mut here, home).await, thread_id);

        assert_eq!(here.folder(thread_id), folder);
        let files = [
            ("start.txt", "one\n"),
            (&*format!("away-{round}.txt"), "two\n"),
            (".env", "TOKEN=here\n"),
        ];
        for (file, text) in files {
            assert_eq!(
                std::fs::read_to_string(folder.join(file)).expect(file),
                text
            );
        }
        assert_eq!(
            git(&folder, &["branch", "--show-current"]).await.trim(),
            "feature"
        );
        for side in [&here, &there] {
            assert_eq!(worktrees(side).await, 2, "{}", side.name);
            assert_eq!(threads_of_the_app(side), 1, "{}", side.name);
        }
        assert!(there.thread(moved).has_moved());
        assert_eq!(here.thread(thread_id).session_id, session);
        // The one it had open shows the conversation as it is now, and takes messages.
        let away = format!("write away-{round}.txt two");
        here.client.subscribe_thread(connection).await;
        assert!(here.client.user_messages(thread_id).contains(&away));
        here.client.wait_until_ready(thread_id).await;
        here.client.prompt_and_wait(thread_id, "recall").await;
        let said = agent_text(here.client.thread(connection));
        let remembered = said.rsplit_once("Remembered: ").expect("recalls").1;
        assert!(remembered.contains(&away), "{remembered}");
        let told = here
            .client
            .thread(connection)
            .state
            .handoffs
            .last()
            .expect("told")
            .source
            .clone();
        assert!(
            matches!(
                told,
                agentz_protocol::thread::HandoffSource::Moved { since: 1.., .. }
            ),
            "{told:?}"
        );
    }
    let diff = here.client.thread_diff(thread_id, DiffScope::Turn(1)).await;
    assert_eq!(
        diff_files(&diff),
        vec![("start.txt", FileChange::Added, 1, 0)]
    );
}

/// Its queue goes on also where the copy that stayed is open, which shows without an agent until
/// the thread is on disk.
#[tokio::test(flavor = "multi_thread")]
async fn its_queue_comes_back_to_an_open_copy() {
    let (Some((here, _here_history)), Some((there, _there_history))) =
        (server_that_resumes(), server_that_resumes())
    else {
        return;
    };
    let (mut here, mut there) = two_machines_with(here, there).await;
    let thread_id = here.worktree_thread("feature").await;
    here.client.wait_until_ready(thread_id).await;
    here.client.prompt_and_wait(thread_id, "hello").await;
    let away = plan(1, &here, &there, thread_id);
    let moved = move_thread(&mut here, &mut there, away).await;
    let connection = ConnectionId::Thread(thread_id);
    here.client.subscribe_thread(connection).await;
    there.client.wait_until_ready(moved).await;
    there
        .queue(
            moved,
            vec![PromptPart::text("first"), PromptPart::text("second")],
        )
        .await;
    let home = plan(2, &there, &here, moved);
    assert_eq!(move_thread(&mut there, &mut here, home).await, thread_id);
    here.client.subscribe_thread(connection).await;
    here.client
        .wait_until(|client| {
            client.user_messages(thread_id).len() == 3 && !client.thread(connection).is_working()
        })
        .await;
    assert_eq!(
        here.client.user_messages(thread_id),
        ["hello", "first", "second"]
    );
    assert!(here.client.queued_texts(thread_id).is_empty());
}

/// A folder that isn't as it was left stays as it is, and so does the project's own: the
/// thread gets a new worktree, under its own id.
#[tokio::test(flavor = "multi_thread")]
async fn it_gets_a_new_folder_when_the_old_one_changed() {
    let (Some(here), Some(there)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    let (mut here, mut there) = two_machines_with(here, there).await;
    for (number, is_checkout) in [(1, false), (3, true)] {
        let thread_id = if is_checkout {
            here.client.create_thread_in(here.project_id).await
        } else {
            here.worktree_thread("feature").await
        };
        here.client.wait_until_ready(thread_id).await;
        here.client
            .prompt_and_wait(thread_id, "write start.txt one")
            .await;
        let folder = here.folder(thread_id);
        let away = plan(number, &here, &there, thread_id);
        let moved = move_thread(&mut here, &mut there, away).await;
        if !is_checkout {
            std::fs::write(folder.join("mine.txt"), "mine\n").expect("write");
        }
        let status = git(&folder, &["status", "--porcelain"]).await;
        there.client.wait_until_ready(moved).await;
        there
            .client
            .prompt_and_wait(moved, "write away.txt two")
            .await;
        let home = plan(number + 1, &there, &here, moved);
        assert_eq!(move_thread(&mut there, &mut here, home).await, thread_id);
        let new_folder = here.folder(thread_id);
        assert_ne!(new_folder, folder);
        assert!(new_folder.join("away.txt").exists());
        assert_eq!(git(&folder, &["status", "--porcelain"]).await, status);
        assert!(!folder.join("away.txt").exists());
        // Its session was the old folder's.
        assert_eq!(here.thread(thread_id).session_id, None);
        here.client
            .subscribe_thread(ConnectionId::Thread(thread_id))
            .await;
        here.client.wait_until_ready(thread_id).await;
        here.client.prompt_and_wait(thread_id, "go on").await;
    }
}

/// When it can't come back after all, the copy here and its folder are as they were, and the
/// next try brings it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_return_leaves_the_copy_as_it_was() {
    let (Some(here), Some(there)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    let (mut here, mut there) = two_machines_with(here, there).await;
    let thread_id = here.worktree_thread("feature").await;
    here.client.wait_until_ready(thread_id).await;
    here.client
        .prompt_and_wait(thread_id, "write start.txt one")
        .await;
    let folder = here.folder(thread_id);
    let away = plan(1, &here, &there, thread_id);
    let moved = move_thread(&mut here, &mut there, away).await;
    there.client.wait_until_ready(moved).await;
    there
        .client
        .prompt_and_wait(moved, "write away.txt two")
        .await;
    here.queue(thread_id, vec![PromptPart::text("was queued")])
        .await;
    let refs = ["for-each-ref"];
    let before = (
        here.thread(thread_id).clone(),
        git(&folder, &["status", "--porcelain"]).await,
        git(&folder, &refs).await,
    );
    for (number, name) in [(2, "state.json"), (3, "queues.json"), (4, "transcripts")] {
        let (source, target) = (there.connection().await, here.connection().await);
        let path = here.server.data_dir.path().join(name);
        let mut in_the_way = None;
        let home = plan(number, &there, &here, moved);
        let outcome = drive(&over(&source), &over(&target), home, |step| {
            if step == MoveStep::SettingUp {
                in_the_way = Some(Blocked::new(path.clone()));
            }
        })
        .await;
        drop(in_the_way);
        assert!(
            matches!(outcome, MoveOutcome::Stayed(_)),
            "{name}: {outcome:?}"
        );
        here.client.ok(Request::Ping).await;
        let after = (
            here.thread(thread_id).clone(),
            git(&folder, &["status", "--porcelain"]).await,
            git(&folder, &refs).await,
        );
        assert_eq!(after, before, "{name}");
        assert!(!folder.join("away.txt").exists());
        let connection = ConnectionId::Thread(thread_id);
        let mut other = here.server.connect().await;
        other.subscribe_thread(connection).await;
        assert_eq!(other.user_messages(thread_id), ["write start.txt one"]);
        assert_eq!(other.queued_texts(thread_id), ["was queued"], "{name}");
        there.client.ok(Request::Ping).await;
        there.client.prompt_and_wait(moved, "still here").await;
    }
    let home = plan(5, &there, &here, moved);
    assert_eq!(move_thread(&mut there, &mut here, home).await, thread_id);
    assert_eq!(here.folder(thread_id), folder);
    assert!(folder.join("away.txt").exists());
}
