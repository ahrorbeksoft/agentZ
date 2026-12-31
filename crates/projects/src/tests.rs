use std::io::Write as _;
use std::ops::Range;
use std::time::Duration;

use super::*;
use crate::monogram::monogram_color_index;
use crate::saving::{RETRY_AFTER, SAVE_DEBOUNCE};

#[test]
fn durable_writes_replace_the_file_or_leave_it() {
    let folder = tempfile::tempdir().expect("temp dir");
    let path = folder.path().join("state.json");
    let temporary = path.with_extension("json.tmp");
    write_durably(&path, &temporary, |file| file.write_all(b"one")).expect("writes");
    write_durably(&path, &temporary, |file| file.write_all(b"two")).expect("replaces");
    assert_eq!(std::fs::read(&path).expect("reads"), b"two");
    assert!(!temporary.exists());

    let failed = write_durably(&path, &temporary, |file| {
        file.write_all(b"thr")?;
        Err(std::io::Error::other("the disk is full"))
    });
    assert!(format!("{:#}", failed.expect_err("fails")).contains("the disk is full"));
    assert_eq!(std::fs::read(&path).expect("reads"), b"two");
    assert!(!temporary.exists());
}

#[test]
fn an_unreadable_state_is_an_error_and_stays() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state_path = dir.path().join("state.json");
    std::fs::write(&state_path, b"{\"projects\": 7}").expect("writes");
    assert!(ProjectStore::load(Some(state_path.clone())).is_err());
    assert_eq!(
        std::fs::read(&state_path).expect("reads"),
        b"{\"projects\": 7}"
    );
    // One that isn't there yet is a new, empty store.
    let store = ProjectStore::load(Some(dir.path().join("new.json"))).expect("loads");
    assert!(store.projects().is_empty());
}

#[cfg(unix)]
#[test]
fn durable_writes_are_for_their_owner_only() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempfile::tempdir().expect("temp dir");
    let path = folder.path().join("mcp-servers.json");
    let temporary = path.with_extension("json.tmp");
    // Left by a crash, as anyone could read it.
    std::fs::write(&temporary, b"").expect("writes");
    std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o644))
        .expect("opens it up");
    write_durably(&path, &temporary, |file| {
        file.write_all(b"{\"API_KEY\": \"x\"}")
    })
    .expect("writes");
    let mode = std::fs::metadata(&path)
        .expect("there")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// An older write that runs after a newer one, as background tasks can, is skipped.
#[test]
fn ordered_writes_never_put_an_older_over_a_newer() {
    let mut writes = OrderedWrites::default();
    let older = writes.next();
    let newer = writes.next();
    let written = std::cell::RefCell::new(Vec::new());
    let record = |name: &'static str| {
        written.borrow_mut().push(name);
        Ok(())
    };
    newer.write(|| record("newer")).expect("writes");
    older.write(|| record("older")).expect("skips");
    writes.next().write(|| record("newest")).expect("writes");
    assert_eq!(*written.borrow(), ["newer", "newest"]);
}

#[test]
fn monograms() {
    assert_eq!(monogram("dramabot"), "DT");
    assert_eq!(monogram("shop-landing"), "SL");
    assert_eq!(monogram("web3app"), "W3");
    assert_eq!(monogram("x"), "XX");
    assert_eq!(monogram("--"), "PR");
}

#[test]
fn monogram_colors_are_stable() {
    assert_eq!(
        monogram_color_index("agentZ"),
        monogram_color_index("AGENTZ")
    );
    // As t3code's hash colors it.
    assert_eq!(monogram_color("agentZ").0, "red");
}

fn archived(store: &ProjectStore) -> Vec<ThreadId> {
    store
        .threads()
        .iter()
        .filter(|thread| thread.archived_at.is_some())
        .map(|thread| thread.id)
        .collect()
}

/// The project's own threads, not archived nor tasks.
fn listed(store: &ProjectStore, project: ProjectId) -> Vec<ThreadId> {
    store
        .threads()
        .iter()
        .filter(|thread| {
            thread.project_id == project && thread.archived_at.is_none() && thread.task.is_none()
        })
        .map(|thread| thread.id)
        .collect()
}

#[test]
fn adding_and_removing_projects() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state_path = dir.path().join("state.json");
    let first_folder = dir.path().join("first");
    let second_folder = dir.path().join("second");
    std::fs::create_dir_all(&first_folder).expect("create first");
    std::fs::create_dir_all(&second_folder).expect("create second");

    let mut store = ProjectStore::load(Some(state_path.clone())).expect("loads");
    let revision = store.revision();
    let first = store.add_project(first_folder.clone());
    let second = store.add_project(second_folder);
    assert!(store.revision() > revision);
    let revision = store.revision();
    assert_eq!(store.add_project(first_folder), first);
    assert_eq!(store.revision(), revision, "re-adding changes nothing");
    store.add_thread(first, "Fix login bug", None);
    assert_eq!(store.projects().len(), 2);

    // Dropping the store writes what's pending.
    drop(store);
    let mut store = ProjectStore::load(Some(state_path)).expect("loads");
    assert_eq!(store.projects().len(), 2);
    assert_eq!(store.threads().len(), 1);
    assert_eq!(store.project(first).map(|p| p.name()), Some("first".into()));

    let thread = store.add_thread(first, "Newer", None).expect("thread");
    store.set_thread_session(thread, "session-7".into());
    assert_eq!(
        store
            .thread(thread)
            .and_then(|thread| thread.session_id.clone()),
        Some("session-7".into())
    );

    let thread = store.add_thread(first, "To archive", None).expect("thread");
    store.archive_thread(thread);
    assert_eq!(archived(&store), [thread]);
    store.unarchive_thread(thread);
    assert!(archived(&store).is_empty());
    store.set_custom_title(thread, "Mine".into());
    store.rename_thread(thread, "Automatic".into());
    assert_eq!(store.thread(thread).map(|t| t.title.as_str()), Some("Mine"));
    // Automatic titles keep coming in underneath, and clearing the user's shows the latest.
    store.rename_thread(thread, "Later".into());
    store.set_custom_title(thread, " ".into());
    let renamed = store.thread(thread).expect("thread");
    assert_eq!(
        (renamed.title.as_str(), renamed.has_custom_title),
        ("Later", false)
    );
    store.rename_thread(thread, "Latest".into());
    assert_eq!(
        store.thread(thread).map(|t| t.title.as_str()),
        Some("Latest")
    );
    store.delete_thread(thread);
    assert!(store.thread(thread).is_none());

    store.set_project_name(first, "  Renamed ");
    assert_eq!(
        store.project(first).map(|p| p.name()),
        Some("Renamed".into())
    );
    store.set_project_name(first, "first");
    assert_eq!(
        store.project(first).and_then(|p| p.custom_name.clone()),
        None
    );
    let icon = ProjectIcon::Monogram {
        text: "FI".into(),
        color: "teal".into(),
    };
    store.set_project_icon(first, Some(icon.clone()));
    assert_eq!(
        store.project(first).and_then(|p| p.icon.clone()),
        Some(icon)
    );

    let gone = store.add_thread(second, "Gone", None).expect("thread");
    store.set_thread_working(gone, true);
    store.set_drawer_command(gone, 1, None);
    store.remove_project(second);
    assert_eq!(store.projects().len(), 1);
    assert!(store.thread(gone).is_none());
    let reports = store.snapshot();
    assert!(reports.working_threads.is_empty() && reports.drawer_terminals.is_empty());
}

#[test]
fn pinning_and_arranging_threads() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let first = store.add_thread(project, "First", None).expect("thread");
    let second = store.add_thread(project, "Second", None).expect("thread");
    let pinned = |store: &ProjectStore, id| {
        store
            .thread(id)
            .map(|thread| (thread.is_pinned(), thread.pin_order_key.clone()))
    };

    store.pin_thread(first, None).expect("pin");
    assert_eq!(pinned(&store, first), Some((true, None)));
    let pinned_at = store.thread(first).and_then(|thread| thread.pinned_at);
    store.pin_thread(first, Some("m".into())).expect("move");
    assert_eq!(pinned(&store, first), Some((true, Some("m".into()))));
    assert_eq!(
        store.thread(first).and_then(|thread| thread.pinned_at),
        pinned_at,
        "moving keeps when it was pinned"
    );
    assert!(store.pin_thread(second, Some("ma".into())).is_err());

    // All the keys or none.
    let revision = store.revision();
    assert!(
        store
            .set_order_keys(
                ThreadSection::Pinned,
                vec![(first, "g".into()), (second, "t".into())],
            )
            .is_err()
    );
    assert_eq!(store.revision(), revision);
    assert_eq!(pinned(&store, first), Some((true, Some("m".into()))));
    store
        .set_order_keys(ThreadSection::Active, vec![(second, "t".into())])
        .expect("arrange");
    assert_eq!(
        store
            .thread(second)
            .and_then(|thread| thread.active_order_key.clone()),
        Some("t".into())
    );

    // Unpinning keeps its place among the rest; archiving forgets both.
    store
        .set_order_keys(ThreadSection::Active, vec![(first, "f".into())])
        .expect_err("pinned");
    store.unpin_thread(first);
    assert_eq!(pinned(&store, first), Some((false, None)));
    store.pin_thread(second, Some("m".into())).expect("pin");
    store.archive_thread(second);
    let archived = store.thread(second).expect("thread");
    assert_eq!(
        (archived.is_pinned(), archived.active_order_key.clone()),
        (false, None)
    );
    store.pin_thread(second, None).expect("pin from archived");
    let thread = store.thread(second).expect("thread");
    assert!(thread.is_pinned() && thread.archived_at.is_none());
    assert!(thread.woke_at.is_some(), "auto-archive counts from now");

    let shell = store
        .add_terminal_thread(project, TerminalCommand::default())
        .expect("shell");
    assert!(store.pin_thread(shell, None).is_err());
    store
        .set_order_keys(ThreadSection::Active, vec![(shell, "f".into())])
        .expect("an agent CLI arranges among the rest");
    let draft = store.add_thread(project, "Draft", None).expect("thread");
    store.set_draft(draft, true);
    assert!(store.pin_thread(draft, None).is_err());
}

#[test]
fn subthreads_belong_to_their_parent() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let parent = store.add_thread(project, "Parent", None).expect("thread");
    let task = |parent| Task {
        parent,
        prompt: "Look into it".into(),
        client_request_id: None,
        outcome: None,
        delivered: false,
        agent_session: None,
        runs_on: None,
        workflow: None,
        parent_machine: None,
        stoppable: false,
        can_delegate: false,
        changes: None,
    };
    let child = store.add_subthread(task(parent), None).expect("subthread");
    let grandchild = store.add_subthread(task(child), None).expect("subthread");

    assert_eq!(listed(&store, project), vec![parent]);
    assert_eq!(store.thread(child).and_then(Thread::parent), Some(parent));
    assert_eq!(store.root_thread(grandchild), parent);
    assert_eq!(
        store.thread_and_subthreads(parent),
        vec![parent, child, grandchild]
    );
    store.set_thread_blocked(grandchild, true);
    assert!(store.is_thread_or_subthread_blocked(parent));
    assert!(!store.is_thread_blocked(parent));
    // A subthread's question shows in its parent, as its permission requests do.
    assert!(!store.is_thread_or_subthread_awaiting_input(parent));
    store.set_thread_awaiting_input(grandchild, true);
    store.set_thread_asking_for_secret(grandchild, true);
    let copy = ProjectStore::from_snapshot(store.snapshot());
    assert!(copy.is_thread_or_subthread_awaiting_input(parent));
    assert!(!copy.is_thread_awaiting_input(parent));

    store.delete_thread(parent);
    assert!(store.threads().is_empty());
    assert!(!store.is_thread_blocked(grandchild));
    assert!(store.snapshot().secret_threads.is_empty());
}

/// A task saved before its newer fields were added still loads.
#[test]
fn a_task_saved_with_fewer_fields_still_loads() {
    let task: Task = serde_json::from_value(serde_json::json!({
        "parent": 1,
        "prompt": "Look into it",
    }))
    .expect("an old task loads");
    assert_eq!(task.parent, ThreadId(1));
}

/// An update carries only the threads that changed, and brings an older snapshot to the
/// newer one: threads changed, added and gone, in the newer one's order.
#[test]
fn updates_carry_only_the_threads_that_changed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let first = store.add_thread(project, "First", None).expect("thread");
    let second = store.add_thread(project, "Second", None).expect("thread");
    let third = store.add_thread(project, "Third", None).expect("thread");
    let before = store.snapshot();

    store.rename_thread(second, "Second, renamed".into());
    store.delete_thread(third);
    let fourth = store.add_thread(project, "Fourth", None).expect("thread");
    store.set_thread_blocked(first, true);
    let after = store.snapshot();

    let update = before.update_to(&after);
    let changed: Vec<ThreadId> = update
        .changed
        .threads
        .iter()
        .map(|thread| thread.id)
        .collect();
    assert_eq!(changed, [second, fourth]);
    assert_eq!(update.changed.blocked_threads, [first]);
    let mut copy = ProjectStore::from_snapshot(before.clone());
    let revision = copy.revision();
    let mut applied = before;
    applied.apply(update.clone());
    assert_eq!(applied, after);

    // A client's copy makes the change in place, its index of threads and subthreads too.
    assert!(copy.thread(third).is_some());
    copy.apply_update(update);
    assert_eq!(copy.snapshot(), after);
    assert!(copy.revision() > revision);
    assert!(copy.thread(third).is_none());
    assert_eq!(
        copy.thread(fourth).map(|thread| thread.title.as_str()),
        Some("Fourth")
    );
    let task: Task = serde_json::from_value(serde_json::json!({
        "parent": first.0,
        "prompt": "Look into it",
    }))
    .expect("a task");
    let subthread = store.add_subthread(task, None).expect("subthread");
    copy.apply_update(after.update_to(&store.snapshot()));
    assert_eq!(copy.thread_and_subthreads(first), [first, subthread]);
    assert_eq!(copy.thread_and_subthreads(second), [second]);
    assert_eq!(copy.root_thread(subthread), first);
}

#[test]
fn threads_await_input_until_answered_or_deleted() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let thread = store.add_thread(project, "Thread", None).expect("thread");

    store.set_thread_awaiting_input(thread, true);
    let copy = ProjectStore::from_snapshot(store.snapshot());
    assert!(copy.is_thread_awaiting_input(thread));
    store.set_thread_awaiting_input(thread, false);
    assert!(!store.is_thread_awaiting_input(thread));

    store.set_thread_awaiting_input(thread, true);
    store.delete_thread(thread);
    assert!(!store.is_thread_awaiting_input(thread));
    assert!(store.snapshot().awaiting_input_threads.is_empty());
}

#[test]
fn a_waiting_thread_completes_once_its_work_is_over() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let thread = store.add_thread(project, "Thread", None).expect("thread");
    let completed_at = |store: &ProjectStore| store.thread(thread)?.completed_at;

    store.set_thread_working(thread, true);
    let since = store.busy_since(thread);
    assert!(since.is_some());
    assert!(store.working_since(thread).is_some());
    store.set_thread_waiting(thread, true);
    store.set_thread_working(thread, false);
    assert_eq!(completed_at(&store), None);
    let copy = ProjectStore::from_snapshot(store.snapshot());
    assert!(copy.is_thread_waiting(thread));
    assert_eq!(copy.busy_since(thread), since);
    assert_eq!(copy.working_since(thread), None);

    // Work it goes on with doesn't complete it either, until it ends, and it's been busy
    // since the first turn.
    std::thread::sleep(Duration::from_millis(2));
    store.set_thread_working(thread, true);
    store.set_thread_waiting(thread, false);
    assert_eq!(completed_at(&store), None);
    assert_eq!(store.busy_since(thread), since);
    // It has worked only since its own turn began.
    let working_since = store.working_since(thread);
    assert!(working_since > since);
    let copy = ProjectStore::from_snapshot(store.snapshot());
    assert_eq!(copy.working_since(thread), working_since);
    store.set_thread_working(thread, false);
    assert!(completed_at(&store).is_some());
    assert_eq!(store.busy_since(thread), None);

    // Without a turn after it, the end of the wait completes it.
    let first = completed_at(&store);
    store.set_thread_waiting(thread, true);
    std::thread::sleep(Duration::from_millis(2));
    store.set_thread_waiting(thread, false);
    assert!(completed_at(&store) > first);
}

#[test]
fn unsent_text_keeps_only_mentions_in_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let thread = store.add_thread(project, "Thread", None).expect("thread");
    let mention = |range: Range<usize>| UnsentMention {
        range,
        target: Mentioned::Image("image.png".into()),
    };

    // "see @Image and é", where é takes two bytes.
    store.set_unsent_text(
        thread,
        Some("see @Image and é".into()),
        vec![
            mention(4..10),
            mention(2..6),
            mention(16..17),
            mention(15..15),
        ],
    );
    let unsent = store.thread(thread).expect("thread");
    assert_eq!(unsent.unsent_mentions, vec![mention(4..10)]);

    store.set_unsent_text(thread, Some("  ".into()), vec![mention(0..1)]);
    let unsent = store.thread(thread).expect("thread");
    assert_eq!(unsent.unsent_text, None);
    assert!(unsent.unsent_mentions.is_empty());
}

/// Each time an app is connected again it has another id: the names of those that started
/// nothing go first, so a thread still says who started it.
#[test]
fn an_app_that_started_a_thread_keeps_its_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let app = |number: u128| ConnectedAppId(uuid::Uuid::from_u128(number));
    let thread = store.add_thread(project, "Fix it", None).expect("a thread");
    store.set_thread_creator(thread, ThreadCreator::App(app(1)));
    for number in 1..=250 {
        store.note_connected_app(app(number), "Claude Code");
    }
    assert_eq!(store.connected_app(app(1)), Some("Claude Code"));
    assert_eq!(store.connected_app(app(2)), None);
    assert_eq!(store.connected_app(app(250)), Some("Claude Code"));
}

#[test]
fn saves_after_changes_pause() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state_path = dir.path().join("state.json");
    let mut store = ProjectStore::load(Some(state_path.clone())).expect("loads");
    store.add_project(dir.path().to_path_buf());
    store.save_changes();
    assert!(!state_path.exists(), "saving waits for changes to pause");
    // As long as a slow disk needs: Windows' file syncs can take longer than the pause.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let saved = loop {
        if let Some(saved) = read_state::<PersistedState>(&state_path).expect("readable") {
            break saved;
        }
        assert!(std::time::Instant::now() < deadline, "never saved");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(saved.projects.len(), 1);
}

#[test]
fn save_now_writes_without_waiting_for_debounce() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("urgent.json");
    // Waiting for the debounce, it would be written in an hour.
    let saver = Saver::with_debounce(
        path.clone(),
        "urgent-saver-test",
        Duration::from_secs(60 * 60),
    );
    saver.save_now(42u32);
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        if read_state::<u32>(&path).expect("readable") == Some(42) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("save_now didn't write");
}

#[test]
fn threads_work_in_workspaces() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let project_path = store.project(project).expect("project").path.clone();
    let pasture = dir.path().join("pastures/demo/agentz-1");
    store.add_workspace(
        project,
        Workspace {
            kind: WorkspaceKind::Pasture,
            path: pasture.clone(),
            branch: Some("agentz/1".into()),
            base: Some("main".into()),
            created_at: SystemTime::now(),
            removed: false,
        },
    );
    let lead = store.add_thread(project, "Lead", None).expect("thread");
    assert_eq!(store.thread_folder(lead), Some(project_path.clone()));
    store.set_thread_workspace(lead, Some(pasture.clone()));
    assert_eq!(store.thread_folder(lead), Some(pasture.clone()));
    assert_eq!(
        store.thread_workspace(lead).map(|workspace| workspace.kind),
        Some(WorkspaceKind::Pasture)
    );

    let child = store
        .add_subthread(
            Task {
                parent: lead,
                prompt: "Help".into(),
                client_request_id: None,
                outcome: None,
                delivered: false,
                agent_session: None,
                runs_on: None,
                workflow: None,
                parent_machine: None,
                stoppable: false,
                can_delegate: false,
                changes: None,
            },
            None,
        )
        .expect("subthread");
    assert_eq!(store.thread_folder(child), Some(pasture.clone()));
    assert_eq!(store.threads_in_folder(&pasture), vec![lead, child]);
    assert!(store.threads_in_folder(&project_path).is_empty());

    store.remove_workspace(project, &pasture);
    assert!(store.thread_workspace(lead).is_none());
    assert_eq!(store.thread_folder(lead), Some(pasture), "keeps its folder");
}

#[test]
fn workspaces_threads_work_in_any_folder_until_moved_to_a_project() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state_path = dir.path().join("state.json");
    let project_folder = dir.path().join("storefront");
    let outside = dir.path().join("docs");
    std::fs::create_dir_all(project_folder.join("src")).expect("create project");
    let mut store = ProjectStore::load(Some(state_path.clone())).expect("loads");
    let project = store.add_project(project_folder);
    let project_path = store.project(project).expect("project").path.clone();
    let worktree = dir.path().join("worktrees/storefront/agentz-1");
    store.add_workspace(
        project,
        Workspace {
            kind: WorkspaceKind::Worktree,
            path: worktree.clone(),
            branch: Some("agentz/1".into()),
            base: None,
            created_at: SystemTime::now(),
            removed: false,
        },
    );

    let in_src = store
        .add_thread(ProjectId::WORKSPACES, NEW_THREAD_TITLE, None)
        .expect("thread");
    store.set_thread_workspace(in_src, Some(project_path.join("src")));
    let in_worktree = store
        .add_thread(ProjectId::WORKSPACES, NEW_THREAD_TITLE, None)
        .expect("thread");
    store.set_thread_workspace(in_worktree, Some(worktree));
    let in_docs = store
        .add_thread(ProjectId::WORKSPACES, NEW_THREAD_TITLE, None)
        .expect("thread");
    store.set_thread_workspace(in_docs, Some(outside.clone()));

    assert!(listed(&store, project).is_empty(), "not the project's");
    assert_eq!(store.thread_folder(in_src), Some(project_path.join("src")));
    assert_eq!(store.thread_project(in_src), Some(project));
    assert_eq!(store.thread_project(in_worktree), Some(project));
    assert_eq!(
        store.thread_workspace(in_worktree).map(|w| w.kind),
        Some(WorkspaceKind::Worktree)
    );
    assert_eq!(store.thread_project(in_docs), None);

    // They outlive a restart, and so does whether the section is open.
    assert!(!store.workspaces_expanded());
    store.toggle_workspaces_expanded();
    drop(store);
    let mut store = ProjectStore::load(Some(state_path)).expect("loads");
    assert_eq!(store.threads().len(), 3);
    assert!(store.workspaces_expanded());

    let child = store
        .add_subthread(
            Task {
                parent: in_src,
                prompt: "Help".into(),
                client_request_id: None,
                outcome: None,
                delivered: false,
                agent_session: None,
                runs_on: None,
                workflow: None,
                parent_machine: None,
                stoppable: false,
                can_delegate: false,
                changes: None,
            },
            None,
        )
        .expect("subthread");
    assert!(store.thread(child).is_some_and(Thread::in_workspaces));
    store.move_thread_to_project(in_src, project);
    for id in [in_src, child] {
        let thread = store.thread(id).expect("thread");
        assert_eq!(thread.project_id, project);
        assert_eq!(store.thread_folder(id), Some(project_path.join("src")));
    }
    assert_eq!(listed(&store, project), vec![in_src]);

    let docs = store.add_project(outside.clone());
    store.move_thread_to_project(in_docs, docs);
    let thread = store.thread(in_docs).expect("thread");
    assert_eq!(thread.workspace, None, "works in the project's own folder");
    assert_eq!(store.thread_folder(in_docs), Some(outside));
}

#[test]
fn chats_are_kept_apart_from_projects_and_archived_like_threads() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state_path = dir.path().join("state.json");
    let chats_folder = dir.path().join("chats");
    let mut store = ProjectStore::load(Some(state_path.clone())).expect("loads");
    store.set_chats_folder(chats_folder.clone());
    let chat = store
        .add_thread(ProjectId::CHATS, "Async Rust", None)
        .expect("chat");
    let draft = store
        .add_thread(ProjectId::CHATS, NEW_THREAD_TITLE, None)
        .expect("chat");
    store.set_draft(draft, true);

    assert!(store.thread(chat).is_some_and(Thread::is_chat));
    assert!(store.thread(chat).is_some_and(Thread::can_arrange));
    assert!(
        !store.thread(draft).is_some_and(Thread::can_arrange),
        "drafts aren't listed"
    );

    // Until its first message, a chat works where its folder will be made.
    assert_eq!(store.thread_folder(chat), Some(chats_folder.clone()));
    let own = chats_folder.join("2026-01-01-async-rust-1");
    store.set_thread_workspace(chat, Some(own.clone()));
    assert_eq!(store.thread_folder(chat), Some(own));

    let in_an_hour = SystemTime::now() + Duration::from_secs(3600);
    store.snooze_thread(chat, in_an_hour).expect("snooze");
    store.pin_thread(chat, None).expect("pin");
    store.archive_thread(chat);
    assert_eq!(archived(&store), vec![chat]);
    assert!(
        store
            .thread(chat)
            .is_some_and(|t| !t.is_pinned() && t.snoozed_until.is_none())
    );

    // It outlives a restart, archived, and comes back as a thread does.
    drop(store);
    let mut store = ProjectStore::load(Some(state_path)).expect("loads");
    assert_eq!(archived(&store), vec![chat]);
    store.unarchive_thread(chat);
    assert!(archived(&store).is_empty());
}

#[test]
fn only_idle_unpinned_threads_left_alone_are_stale() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(Some(dir.path().join("state.json"))).expect("loads");
    let project = store.add_project(dir.path().join("storefront"));
    let long_ago = SystemTime::now() - std::time::Duration::from_secs(5 * 86_400);
    let cutoff = SystemTime::now() - std::time::Duration::from_secs(3 * 86_400);
    let old_thread = |store: &mut ProjectStore, title: &str| {
        let id = store.add_thread(project, title, None).expect("thread");
        let thread = store
            .threads
            .iter_mut()
            .find(|thread| thread.id == id)
            .expect("the thread");
        thread.last_activity_at = Some(long_ago);
        id
    };
    let stale = old_thread(&mut store, "Fix the cart");
    let pinned = old_thread(&mut store, "Pinned");
    store.pin_thread(pinned, None).expect("pin");
    let working = old_thread(&mut store, "Working");
    store.set_thread_working(working, true);
    let archived = old_thread(&mut store, "Archived");
    store.archive_thread(archived);
    let snoozed = old_thread(&mut store, "Snoozed");
    let in_an_hour = SystemTime::now() + Duration::from_secs(3600);
    store.snooze_thread(snoozed, in_an_hour).expect("snooze");
    let chat = store
        .add_thread(ProjectId::CHATS, "Trip ideas", None)
        .expect("chat");
    store
        .threads
        .iter_mut()
        .find(|thread| thread.id == chat)
        .expect("the chat")
        .last_activity_at = Some(long_ago);
    let recent = store.add_thread(project, "Just now", None).expect("thread");

    assert_eq!(store.stale_threads(cutoff), vec![stale, chat]);
    assert!(store.thread(recent).is_some());
    store.set_thread_working(working, false);
    assert_eq!(
        store.stale_threads(cutoff),
        vec![stale, chat],
        "just worked"
    );
    store.wake_thread(snoozed);
    assert_eq!(store.stale_threads(cutoff), vec![stale, chat], "just woken");
    // One the user took out of the archive isn't put back there, though it's as old as it was.
    store.unarchive_thread(archived);
    assert_eq!(store.stale_threads(cutoff), vec![stale, chat], "just back");
    // An archived thread wouldn't go on once its limit resets.
    let in_a_week = SystemTime::now() + Duration::from_secs(7 * 86_400);
    store.set_continues_at(stale, Some(in_a_week));
    assert_eq!(store.stale_threads(cutoff), vec![chat]);
}

#[test]
fn snoozed_threads_wake_on_time_or_once_they_need_the_user() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state_path = dir.path().join("state.json");
    let mut store = ProjectStore::load(Some(state_path.clone())).expect("loads");
    let project = store.add_project(dir.path().join("storefront"));
    let thread = store
        .add_thread(project, "Fix the cart", None)
        .expect("thread");
    let now = SystemTime::now();
    let hour = Duration::from_secs(3600);
    assert!(
        store.snooze_thread(thread, now - hour).is_err(),
        "in the past"
    );
    store.snooze_thread(thread, now + hour).expect("snooze");
    assert!(store.is_thread_snoozed(thread, now));
    assert!(!store.has_thread_woken(thread, now));
    assert!(!store.is_thread_snoozed(thread, now + 2 * hour), "on time");
    assert!(store.has_thread_woken(thread, now + 2 * hour));

    store.set_thread_blocked(thread, true);
    assert!(!store.is_thread_snoozed(thread, now), "asks for permission");
    assert!(store.snooze_thread(thread, now + 2 * hour).is_err());
    store.set_thread_blocked(thread, false);
    store.set_thread_awaiting_input(thread, true);
    assert!(!store.is_thread_snoozed(thread, now), "asks for input");
    store.set_thread_awaiting_input(thread, false);
    let subchat = store.add_thread(project, "Why?", None).expect("subchat");
    store.set_subchat(
        subchat,
        Subchat {
            parent: thread,
            entries: 1,
        },
    );
    store.set_thread_awaiting_input(subchat, true);
    assert!(
        !store.is_thread_snoozed(thread, now),
        "asks for a subchat's or subthread's"
    );
    assert!(store.snooze_thread(thread, now + 2 * hour).is_err());
    store.set_thread_awaiting_input(subchat, false);
    store.set_thread_working(thread, true);
    assert!(
        store.is_thread_snoozed(thread, now),
        "works on while snoozed"
    );
    store.set_thread_working(thread, false);
    assert!(!store.is_thread_snoozed(thread, now), "finished its turn");
    assert!(store.has_thread_woken(thread, now));
    store.wake_thread(thread);
    assert!(!store.has_thread_woken(thread, now));
    assert!(store.thread(thread).expect("thread").woke_at.is_some());

    store
        .snooze_thread(thread, now + hour)
        .expect("snooze again");
    assert!(
        store.is_thread_snoozed(thread, now),
        "an earlier turn doesn't wake it"
    );
    drop(store);
    let mut store = ProjectStore::load(Some(state_path)).expect("loads");
    assert!(store.is_thread_snoozed(thread, now), "kept");
    store.pin_thread(thread, None).expect("pin");
    assert!(!store.has_thread_woken(thread, now), "pinning wakes it");

    store
        .snooze_thread(thread, now + hour)
        .expect("snooze once more");
    store.archive_thread(thread);
    assert_eq!(store.thread(thread).expect("thread").snoozed_until, None);
    assert!(
        store.snooze_thread(thread, now + hour).is_err(),
        "archived threads aren't snoozed"
    );
}

/// What wakes a snoozed thread after a message, with the message leaving it snoozed and not:
/// its time, a permission, a question and a failed turn always, a finished one only when it
/// doesn't.
#[test]
fn a_message_that_keeps_the_snooze_leaves_only_what_needs_the_user_to_wake_it() {
    let hour = Duration::from_secs(3600);
    type Happens = fn(&mut ProjectStore, ThreadId);
    let finishes: Happens = |store, thread| {
        store.set_thread_working(thread, true);
        store.set_thread_working(thread, false);
    };
    let fails: Happens = |store, thread| {
        store.set_thread_working(thread, true);
        store.set_thread_working(thread, false);
        store.set_thread_failure(thread, Some(TurnFailure::LimitReached));
    };
    let stops_at_a_block: Happens = |store, thread| {
        store.set_thread_working(thread, true);
        store.set_thread_working(thread, false);
        store.set_thread_stopped_at_block(thread, true);
    };
    let asks_permission: Happens = |store, thread| store.set_thread_blocked(thread, true);
    let asks_a_question: Happens = |store, thread| store.set_thread_awaiting_input(thread, true);
    let works: Happens = |store, thread| store.set_thread_working(thread, true);
    for (what, happens, wakes, wakes_when_kept) in [
        ("a finished turn", finishes, true, false),
        ("a failed turn", fails, true, true),
        ("a blocked action", stops_at_a_block, true, true),
        ("a permission", asks_permission, true, true),
        ("a question", asks_a_question, true, true),
        ("work", works, false, false),
    ] {
        for (kept, wakes) in [(false, wakes), (true, wakes_when_kept)] {
            let mut store = ProjectStore::load(None).expect("loads");
            let project = store.add_project("/tmp/storefront".into());
            let thread = store
                .add_thread(project, "Fix the cart", None)
                .expect("thread");
            // From before it was snoozed, and gone on from with the message.
            store.set_thread_failure(thread, Some(TurnFailure::LimitReached));
            store.set_thread_stopped_at_block(thread, true);
            let now = SystemTime::now();
            store.snooze_thread(thread, now + hour).expect("snooze");
            if kept {
                store.keep_snoozed(thread);
            }
            assert!(store.is_thread_snoozed(thread, now), "{what}, kept: {kept}");
            happens(&mut store, thread);
            assert_eq!(
                store.has_thread_woken(thread, now),
                wakes,
                "{what}, kept: {kept}"
            );
            assert!(
                !store.is_thread_snoozed(thread, now + 2 * hour),
                "{what}, at its time, kept: {kept}"
            );
        }
    }

    // It holds for the one snooze: not for a thread that isn't snoozed, nor for the next.
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project("/tmp/storefront".into());
    let thread = store
        .add_thread(project, "Fix the cart", None)
        .expect("thread");
    store.keep_snoozed(thread);
    assert!(!store.thread(thread).expect("thread").snooze_kept);
    store.snooze_thread(thread, indefinitely()).expect("snooze");
    store.keep_snoozed(thread);
    assert!(store.is_snooze_kept(thread, SystemTime::now()));
    store.wake_thread(thread);
    store.snooze_thread(thread, indefinitely()).expect("snooze");
    assert!(!store.is_snooze_kept(thread, SystemTime::now()));

    // One that woke is snoozed again, though indefinitely is the same time as before.
    store.set_thread_working(thread, true);
    store.set_thread_working(thread, false);
    assert!(store.has_thread_woken(thread, SystemTime::now()));
    store.snooze_thread(thread, indefinitely()).expect("snooze");
    assert!(store.is_thread_snoozed(thread, SystemTime::now()));
}

#[test]
fn imported_sessions_become_threads_in_their_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = ProjectStore::load(None).expect("loads");
    let project = store.add_project(dir.path().to_path_buf());
    let project_path = store.project(project).expect("project").path.clone();
    let worktree = dir.path().join("worktrees/demo/agentz-1");
    store.add_workspace(
        project,
        Workspace {
            kind: WorkspaceKind::Worktree,
            path: worktree.clone(),
            branch: Some("agentz/1".into()),
            base: None,
            created_at: SystemTime::now(),
            removed: false,
        },
    );
    assert_eq!(store.folder_owner(&project_path), Some((project, None)));
    assert_eq!(
        store.folder_owner(&worktree),
        Some((project, Some(worktree.clone())))
    );
    assert_eq!(store.folder_owner(&dir.path().join("elsewhere")), None);

    let earlier = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let recent = store.add_thread(project, "Recent", None).expect("thread");
    let imported = store
        .add_imported_thread(ImportedSession {
            project_id: project,
            workspace: Some(worktree.clone()),
            agent_id: "codex".into(),
            account: None,
            session_id: "session-a".into(),
            title: "Fix the login".into(),
            updated_at: Some(earlier),
            archived: false,
        })
        .expect("imported");
    let thread = store.thread(imported).expect("thread");
    assert_eq!(thread.session_id.as_deref(), Some("session-a"));
    assert_eq!(thread.title, "Fix the login");
    assert_eq!(thread.last_activity_at, Some(earlier));
    assert_eq!(store.thread_folder(imported), Some(worktree));
    assert_eq!(listed(&store, project), vec![recent, imported]);

    assert_eq!(
        store.thread_for_session("codex", None, "session-a"),
        Some(imported)
    );
    assert_eq!(store.thread_for_session("claude", None, "session-a"), None);
    assert_eq!(
        store.thread_for_session("codex", Some(AccountId(1)), "session-a"),
        None
    );

    let old = store
        .add_imported_thread(ImportedSession {
            project_id: project,
            workspace: None,
            agent_id: "codex".into(),
            account: Some(AccountId(1)),
            session_id: "session-b".into(),
            title: "Old work".into(),
            updated_at: None,
            archived: true,
        })
        .expect("imported");
    assert_eq!(archived(&store), vec![old]);
    assert_eq!(
        store.thread(old).and_then(|thread| thread.account),
        Some(AccountId(1))
    );
}

/// What the server reports about running threads and folders (branches, statuses, terminals'
/// programs) changes the store's revision for clients, but isn't saved, so it never writes
/// the state file again.
#[test]
fn runtime_changes_do_not_write_the_state() {
    use crate::GitHead;

    #[cfg(unix)]
    fn file_identity(path: &std::path::Path) -> u64 {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::metadata(path).expect("the state is written").ino()
    }

    // A durable write replaces the file, so its last write stands for its identity here. Not
    // its creation time: NTFS gives a file that replaces another of its name within 15 seconds
    // the old one's creation time ("file tunneling").
    #[cfg(windows)]
    fn file_identity(path: &std::path::Path) -> u64 {
        use std::os::windows::fs::MetadataExt as _;
        std::fs::metadata(path)
            .expect("the state is written")
            .last_write_time()
    }

    let dir = tempfile::tempdir().expect("temp dir");
    let state_path = dir.path().join("state.json");
    let folder = dir.path().join("project");
    std::fs::create_dir_all(&folder).expect("create the project");
    let mut store = ProjectStore::load(Some(state_path.clone())).expect("loads");
    let project = store.add_project(folder.clone());
    let thread = store
        .add_thread(project, "Fix login bug", None)
        .expect("a thread");
    store.flush_saves();
    let mut file = file_identity(&state_path);
    let saved_revision = store.saved_revision();

    let mut writes = 0;
    for tick in 0..20 {
        let revision = store.revision();
        store.set_git_head(
            folder.clone(),
            GitHead {
                branch: format!("branch-{tick}"),
                worktree: None,
            },
        );
        store.set_thread_blocked(thread, tick % 2 == 0);
        store.set_thread_awaiting_input(thread, tick % 2 == 0);
        store.set_terminal_command(thread, Some(format!("cargo test {tick}")));
        store.set_terminal_agent(thread, (tick % 2 == 0).then(|| "claude".to_string()));
        assert!(store.revision() > revision, "clients hear of it");
        store.flush_saves();
        if file_identity(&state_path) != file {
            writes += 1;
            file = file_identity(&state_path);
        }
    }
    assert_eq!(
        writes, 0,
        "state.json was written {writes} times for 20 runtime ticks"
    );
    assert_eq!(store.saved_revision(), saved_revision);

    // A terminal's log goes on all day: what it did last is saved with the next change that
    // is, or as the state is flushed.
    let revision = store.revision();
    store.record_terminal_activity(thread);
    assert!(store.revision() > revision, "clients hear of it");
    store.save_changes();
    std::thread::sleep(SAVE_DEBOUNCE * 2);
    assert_eq!(file_identity(&state_path), file);
    let active_at = |store: &ProjectStore| {
        let active_at = store.thread(thread)?.last_activity_at?;
        let since_epoch = active_at.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(since_epoch.as_millis())
    };
    store.flush_saves();
    let saved = ProjectStore::load(Some(state_path.clone())).expect("loads");
    assert_eq!(active_at(&saved), active_at(&store));

    file = file_identity(&state_path);
    store.rename_thread(thread, "Fix the login bug".into());
    assert!(store.saved_revision() > saved_revision);
    store.flush_saves();
    assert_ne!(
        file_identity(&state_path),
        file,
        "a saved change is written"
    );
}

/// What drops a file its state replaces asks first whether the state is on disk.
#[test]
fn a_flush_says_whether_the_state_was_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let saver = Saver::new(dir.path().join("state.json"), "test-saver");
    assert!(saver.flush(), "nothing to write");
    saver.save(1);
    assert!(saver.flush());

    let file = dir.path().join("a-file");
    std::fs::write(&file, "").expect("write");
    let saver = Saver::new(file.join("state.json"), "test-saver");
    saver.save(1);
    assert!(!saver.flush());
    assert!(!saver.flush(), "it still isn't there");
}

/// What was picked for a thread's next session reads back as it was, and as the pairs of
/// strings a thread's file held before switches and modes were picked with it.
#[test]
fn picks_for_the_next_session_are_kept() {
    let picks: ConfigValueChoices = vec![
        ("model".into(), "opus".into()),
        ("fast".into(), ConfigValue::Switch(true)),
        (
            SESSION_MODE.into(),
            ConfigValue::SessionMode {
                mode: "plan".into(),
            },
        ),
    ];
    let kept = serde_json::to_value(&picks).expect("serializes");
    assert_eq!(
        serde_json::from_value::<ConfigValueChoices>(kept).expect("reads back"),
        picks
    );
    let before = serde_json::json!([["model", "opus"]]);
    assert_eq!(
        serde_json::from_value::<ConfigValueChoices>(before).expect("reads"),
        picks[..1]
    );
}

/// A state that couldn't be written, as on a full disk, is written once it can be: by itself,
/// when it's flushed, and as the saver ends. A newer one takes its place.
#[test]
fn a_state_that_could_not_be_written_is_tried_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = dir.path().join("folder");
    let path = folder.join("state.json");
    let block = || {
        std::fs::remove_dir_all(&folder).ok();
        std::fs::write(&folder, "").expect("a file where the folder goes");
    };
    let saved = || read_state::<u32>(&path).expect("readable");

    block();
    let saver = Saver::new(path.clone(), "test-saver");
    saver.save(1);
    assert!(!saver.flush());
    saver.save(2);
    assert!(!saver.flush());
    std::fs::remove_file(&folder).expect("room again");
    assert!(saver.flush());
    assert_eq!(saved(), Some(2));

    block();
    saver.save(3);
    assert!(!saver.flush());
    std::fs::remove_file(&folder).expect("room again");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while saved() != Some(3) {
        assert!(
            std::time::Instant::now() < deadline,
            "tried again by itself"
        );
        std::thread::sleep(RETRY_AFTER);
    }

    block();
    saver.save(4);
    assert!(!saver.flush());
    std::fs::remove_file(&folder).expect("room again");
    drop(saver);
    assert_eq!(saved(), Some(4));
}
