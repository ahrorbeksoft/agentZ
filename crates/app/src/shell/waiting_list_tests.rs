//! The Waiting button's headless tests: its count and hiding, the list's oldest-first order
//! across machines, and opening rows by keyboard without the list closing.

use std::time::Duration;

use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{App, Entity, Modifiers, TestAppContext, VisualTestContext};
use projects::{Project, ProjectId, ProjectsSnapshot, Thread, ThreadId};
use serde_json::json;

use super::*;
use crate::server_client::ServerClient;

const REMOTE_MACHINE: u64 = 77;
const REMOTE_APPROVAL: u64 = 910001;
const LOCAL_QUESTION: u64 = 910002;
const LOCAL_APPROVAL: u64 = 910004;
const LOCAL_FINISHED: u64 = 910003;

fn project(id: u64, path: &str) -> Project {
    Project {
        share_project_skills: false,
        kept_off_skills: Vec::new(),
        id: ProjectId(id),
        path: path.into(),
        custom_name: None,
        icon: None,
        workspaces: Vec::new(),
        repository: None,
    }
}

fn thread(id: u64, title: &str) -> Thread {
    serde_json::from_value(json!({
        "id": id,
        "project_id": 1,
        "title": title,
        "agent_id": "mock",
    }))
    .expect("a thread")
}

fn client(
    machine: MachineId,
    label: &str,
    snapshot: ProjectsSnapshot,
    cx: &mut App,
) -> Entity<ServerClient> {
    let client = ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx);
    client
        .read(cx)
        .projects()
        .clone()
        .update(cx, |store, cx| store.set_snapshot(snapshot, cx));
    client
}

fn install(
    local: ProjectsSnapshot,
    remote: Option<ProjectsSnapshot>,
    cx: &mut App,
) -> Entity<ServerClient> {
    crate::init_for_test(cx);
    let local_client = client(MachineId::Local, "This Mac", local, cx);
    let mut clients = vec![local_client.clone()];
    if let Some(remote) = remote {
        clients.push(client(
            MachineId::Remote(REMOTE_MACHINE),
            "Server",
            remote,
            cx,
        ));
    }
    crate::machines::init_for_test(clients, cx);
    crate::sidebar::init(cx);
    local_client
}

fn empty_snapshot() -> ProjectsSnapshot {
    ProjectsSnapshot {
        projects: vec![project(1, "/tmp/demo")],
        ..Default::default()
    }
}

fn waiting_snapshot() -> ProjectsSnapshot {
    let now = crate::clock::now();
    ProjectsSnapshot {
        projects: vec![project(1, "/tmp/demo")],
        threads: vec![
            thread(LOCAL_QUESTION, "Answer the question"),
            thread(LOCAL_APPROVAL, "Approve the command"),
        ],
        working_threads: vec![ThreadId(LOCAL_QUESTION), ThreadId(LOCAL_APPROVAL)],
        blocked_threads: vec![ThreadId(LOCAL_APPROVAL)],
        awaiting_input_threads: vec![ThreadId(LOCAL_QUESTION)],
        busy_since: vec![
            (ThreadId(LOCAL_APPROVAL), now - Duration::from_secs(12 * 60)),
            (ThreadId(LOCAL_QUESTION), now - Duration::from_secs(4 * 60)),
        ],
        ..Default::default()
    }
}

fn open_list(cx: &mut VisualTestContext) {
    let button = cx
        .debug_bounds("waiting-button")
        .expect("the Waiting button is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("waiting-list").is_some());
}

fn top(selector: &'static str, cx: &mut VisualTestContext) -> Option<gpui::Pixels> {
    cx.debug_bounds(selector).map(|bounds| bounds.origin.y)
}

/// No button with nothing waiting. Once two rows wait, the button counts them in its list;
/// once they stop, list and button go.
#[gpui::test]
fn the_waiting_button_counts_what_waits_and_hides_when_empty(cx: &mut TestAppContext) {
    let client = cx.update(|cx| install(empty_snapshot(), None, cx));
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("waiting-button").is_none());

    client.update(cx, |client, cx| {
        client
            .projects()
            .clone()
            .update(cx, |store, cx| store.set_snapshot(waiting_snapshot(), cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("waiting-button").is_some());
    assert!(cx.debug_bounds("waiting-count-2").is_some());
    open_list(cx);
    assert!(top("waiting-row-local-910004", cx).is_some());
    assert!(top("waiting-row-local-910002", cx).is_some());

    client.update(cx, |client, cx| {
        client
            .projects()
            .clone()
            .update(cx, |store, cx| store.set_snapshot(empty_snapshot(), cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("waiting-list").is_none());
    assert!(cx.debug_bounds("waiting-button").is_none());
}

/// Approvals, questions and unseen finishes from every machine, sorted by how long each has
/// waited rather than by machine or kind.
#[gpui::test]
fn the_waiting_list_is_oldest_first_across_machines(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let now = crate::clock::now();
        let mut finished = thread(LOCAL_FINISHED, "Finish the migration");
        finished.completed_at = Some(now - Duration::from_secs(4 * 60));
        let local = ProjectsSnapshot {
            projects: vec![project(1, "/tmp/demo")],
            threads: vec![thread(LOCAL_QUESTION, "Answer the question"), finished],
            working_threads: vec![ThreadId(LOCAL_QUESTION)],
            awaiting_input_threads: vec![ThreadId(LOCAL_QUESTION)],
            busy_since: vec![(ThreadId(LOCAL_QUESTION), now - Duration::from_secs(12 * 60))],
            ..Default::default()
        };
        let remote = ProjectsSnapshot {
            projects: vec![project(1, "/tmp/server")],
            threads: vec![thread(REMOTE_APPROVAL, "Approve the deploy")],
            working_threads: vec![ThreadId(REMOTE_APPROVAL)],
            blocked_threads: vec![ThreadId(REMOTE_APPROVAL)],
            busy_since: vec![(
                ThreadId(REMOTE_APPROVAL),
                now - Duration::from_secs(60 * 60),
            )],
            ..Default::default()
        };
        install(local, Some(remote), cx);
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    open_list(cx);

    let order = [
        "waiting-row-remote-77-910001",
        "waiting-row-local-910002",
        "waiting-row-local-910003",
    ];
    let mut previous = None;
    for selector in order {
        let y = top(selector, cx).expect("every waiting row is drawn");
        if let Some(previous) = previous {
            assert!(previous < y, "{selector} follows the older row");
        }
        previous = Some(y);
    }
}

/// Down and Enter open the next waiting thread, and the list keeps focus and stays open so
/// another Down and Enter open the one after it. Escape closes it in the thread opened.
#[gpui::test]
fn arrows_open_waiting_threads_without_closing_the_list(cx: &mut TestAppContext) {
    let _client = cx.update(|cx| install(waiting_snapshot(), None, cx));
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    open_list(cx);
    let active = |shell: &Entity<Shell>, cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.active_thread.map(|key| key.thread.0))
    };

    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(active(&shell, cx), Some(LOCAL_QUESTION));
    assert!(cx.debug_bounds("waiting-list").is_some());

    // From the second row Down wraps to the first. If focus had moved to the opened thread,
    // this Enter wouldn't open anything from the list.
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(active(&shell, cx), Some(LOCAL_APPROVAL));
    assert!(cx.debug_bounds("waiting-list").is_some());

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("waiting-list").is_none());
    shell.update_in(cx, |shell, window, cx| {
        let active = shell.active_thread.expect("the opened thread is active");
        let focus = shell
            .open_threads
            .get(&active)
            .expect("the active thread's view is open")
            .view
            .focus_handle(cx);
        assert!(focus.is_focused(window));
    });

    // The button's own close takes the same focus handoff: reopen, open the question,
    // close with the button, and land in that thread.
    open_list(cx);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(active(&shell, cx), Some(LOCAL_QUESTION));
    let button = cx
        .debug_bounds("waiting-button")
        .expect("the Waiting button is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("waiting-list").is_none());
    shell.update_in(cx, |shell, window, cx| {
        let active = shell.active_thread.expect("the opened thread is active");
        let focus = shell
            .open_threads
            .get(&active)
            .expect("the active thread's view is open")
            .view
            .focus_handle(cx);
        assert!(focus.is_focused(window));
    });
}
