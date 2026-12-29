//! The shell's tests of drafts and the open thread: the draft New Thread opens and reuses,
//! where one lands after archiving or deleting the open thread, and the Welcome page.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::agents::{AgentId, InstallState};
use gpui::TestAppContext;
use projects::{ProjectId, ProjectsSnapshot, ThreadId};

use super::modal_tests::demo_project;
use super::*;
use crate::server_client::ServerClient;

pub(super) fn demo_thread(
    id: u64,
    project: u64,
    active_at: u64,
    is_draft: bool,
) -> projects::Thread {
    let time = serde_json::json!({ "secs_since_epoch": active_at, "nanos_since_epoch": 0 });
    serde_json::from_value(serde_json::json!({
        "id": id,
        "project_id": project,
        "title": format!("Thread {id}"),
        "agent_id": "mock",
        "created_at": time,
        "last_activity_at": time,
        "is_draft": is_draft,
    }))
    .expect("a thread")
}

/// demo (1) and api (2), with api's thread 6 the latest; demo has 5, then 7. The drafts
/// a new thread is answered with: 8 in demo, 9 in api.
pub(crate) fn demo_snapshot(without: &[u64], archived: &[u64]) -> ProjectsSnapshot {
    let threads = [(5, 1, 100), (6, 2, 200), (7, 1, 50)]
        .into_iter()
        .filter(|(id, _, _)| !without.contains(id))
        .map(|(id, project, active_at)| {
            let mut thread = demo_thread(id, project, active_at, false);
            if archived.contains(&id) {
                thread.archived_at = thread.last_activity_at;
            }
            thread
        })
        .chain([demo_thread(8, 1, 0, true), demo_thread(9, 2, 0, true)])
        .collect();
    ProjectsSnapshot {
        projects: vec![demo_project(1, "/tmp/demo"), demo_project(2, "/tmp/api")],
        threads,
        ..Default::default()
    }
}

pub(super) fn install_mock_agent(cx: &mut App) {
    use agentz_protocol::agents::{AgentListing, RegistryAgentMetadata, RegistrySnapshot};

    let registry = Machines::local(cx).read(cx).registry().clone();
    registry.update(cx, |registry, cx| {
        registry.set_snapshot(
            RegistrySnapshot {
                agents: vec![AgentListing {
                    metadata: RegistryAgentMetadata {
                        id: AgentId::new("mock".to_string()),
                        name: "Mock".into(),
                        description: "Mock, for tests".into(),
                        version: "1.0.0".into(),
                        repository: None,
                        website: None,
                        license_url: None,
                        icon: None,
                    },
                    supports_current_platform: true,
                    install_state: InstallState::Installed {
                        version: "1.0.0".into(),
                        update_available: false,
                    },
                    custom_command: None,
                    accounts: None,
                }],
                is_fetching: false,
                fetch_error: None,
            },
            cx,
        )
    });
}

/// This Mac, online, whose session hasn't arrived yet. A new thread in project `n` is
/// answered with draft `7 + n`; the projects asked for are returned.
pub(super) fn init_for_drafts(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::project_store::ProjectStore>,
    Rc<RefCell<Vec<ProjectId>>>,
) {
    let created = Rc::new(RefCell::new(Vec::new()));
    let store = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let created = created.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(move |request| match request {
                agentz_protocol::Request::CreateThread { project_id, .. } => {
                    created.borrow_mut().push(*project_id);
                    Some(agentz_protocol::Response::ThreadCreated(ThreadId(
                        7 + project_id.0,
                    )))
                }
                _ => None,
            });
        });
        let store = client.read(cx).projects().clone();
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        store
    });
    (store, created)
}

pub(super) fn active_thread(
    shell: &Entity<Shell>,
    cx: &mut gpui::VisualTestContext,
) -> Option<u64> {
    shell.read_with(cx, |shell, _| {
        shell.active_thread.map(|thread| thread.thread.0)
    })
}

fn local_thread(id: u64) -> ThreadKey {
    ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(id),
    }
}

#[gpui::test]
fn launch_opens_a_draft_in_the_latest_threads_project(cx: &mut TestAppContext) {
    let (store, created) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    // Nothing until the session says what there is.
    assert!(created.borrow().is_empty());
    assert!(cx.debug_bounds("welcome-Add Project…").is_none());

    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    assert_eq!(*created.borrow(), [ProjectId(2)]);
    assert_eq!(active_thread(&shell, cx), Some(9));
}

#[gpui::test]
fn archiving_the_open_thread_here_opens_a_draft_in_its_project(cx: &mut TestAppContext) {
    let (store, created) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });

    store.update(cx, |store, cx| store.archive_thread(ThreadId(5), cx));
    cx.run_until_parked();
    assert_eq!(*created.borrow(), [ProjectId(2), ProjectId(1)]);
    assert_eq!(active_thread(&shell, cx), Some(8));

    // Archived by an agent or another app, it stays on screen, read-only.
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(6), window, cx)
    });
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[5, 6]), cx)
    });
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(6));
    assert_eq!(created.borrow().len(), 2);
}

#[gpui::test]
fn deleting_the_open_thread_opens_the_next_in_its_project(cx: &mut TestAppContext) {
    let (store, created) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });

    // api's thread is newer, but 7 is demo's.
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[5], &[]), cx)
    });
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(7));
    assert_eq!(created.borrow().len(), 1);

    // With none left there, a draft in it.
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[5, 7], &[]), cx)
    });
    cx.run_until_parked();
    assert_eq!(*created.borrow(), [ProjectId(2), ProjectId(1)]);
    assert_eq!(active_thread(&shell, cx), Some(8));
}

/// Leaving a thread keeps its view, hidden, and tells the server it's no longer open there,
/// so it can stop its agent once it's idle. Its queued messages wait on the server.
#[gpui::test]
fn leaving_a_thread_keeps_its_view_hidden(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(7), window, cx)
    });
    shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.is_kept(local_thread(5), cx), Some(true));
        assert_eq!(shell.is_kept(local_thread(7), cx), Some(false));
    });
}

#[gpui::test]
fn the_welcome_page_shows_until_the_first_project(cx: &mut TestAppContext) {
    let (store, created) = init_for_drafts(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(ProjectsSnapshot::default(), cx)
    });
    cx.run_until_parked();
    let open_folder = cx
        .debug_bounds("welcome-Add Project…")
        .expect("Add Project is listed");
    let install = cx
        .debug_bounds("welcome-Install an Agent…")
        .expect("installing an agent is listed");
    let add_machine = cx
        .debug_bounds("welcome-Add Machine…")
        .expect("Add Machine is listed");
    let settings = cx
        .debug_bounds("welcome-Settings")
        .expect("Settings is listed");
    assert!(open_folder.top() < install.top());
    assert!(install.top() < add_machine.top());
    assert!(add_machine.top() < settings.top());

    cx.simulate_click(install.center(), gpui::Modifiers::none());
    assert!(shell.read_with(cx, |shell, _| shell.settings_page.is_some()));
    shell.update_in(cx, |shell, window, cx| shell.close_settings(window, cx));
    cx.update(|_, cx| install_mock_agent(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("welcome-Install an Agent…").is_none());
    assert!(cx.debug_bounds("welcome-Add Project…").is_some());

    // The first project opens a draft in it.
    store.update(cx, |store, cx| {
        store.set_snapshot(
            ProjectsSnapshot {
                projects: vec![demo_project(1, "/tmp/demo")],
                threads: vec![demo_thread(8, 1, 0, true)],
                ..Default::default()
            },
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("welcome-Add Project…").is_none());
    assert_eq!(*created.borrow(), [ProjectId(1)]);
    assert_eq!(active_thread(&shell, cx), Some(8));
}

/// t3code's thread undo on Cmd-Z: archiving the open thread opens a draft with the cursor in
/// its composer, where Cmd-Z still undoes the archive and opens the thread again, until
/// another key is pressed, after which it's the composer's own.
#[gpui::test]
fn cmd_z_undoes_archiving_the_open_thread(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });
    let unarchived = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| Machines::local(cx).read(cx).sent_for_test())
            .into_iter()
            .filter(|request| {
                matches!(
                    request,
                    agentz_protocol::Request::UnarchiveThread(ThreadId(5))
                )
            })
            .count()
    };
    let in_text_field = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, _| {
            window
                .context_stack()
                .iter()
                .any(|context| context.contains("TextInput"))
        })
    };

    store.update(cx, |store, cx| store.archive_thread(ThreadId(5), cx));
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(8));
    assert!(in_text_field(cx));
    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    assert_eq!(unarchived(cx), 1);
    assert_eq!(active_thread(&shell, cx), Some(5));

    store.update(cx, |store, cx| store.archive_thread(ThreadId(5), cx));
    cx.run_until_parked();
    assert!(in_text_field(cx));
    cx.simulate_input("x");
    cx.simulate_keystrokes("secondary-z");
    cx.run_until_parked();
    assert_eq!(unarchived(cx), 1, "the composer's undo");
}

/// Opening an existing thread while a startup or New Thread draft RPC is still in flight cancels
/// the pending draft so it cannot hijack the thread the user (or browser URL) opened.
#[gpui::test]
fn opening_an_existing_thread_cancels_an_in_flight_draft(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    // `set_snapshot` kicked off `open_pending_draft`, whose `create_thread` task hasn't resolved
    // yet until `run_until_parked`. Opening thread 5 now must win over that in-flight draft.
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(local_thread(5), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(5));
}

/// With a project but no agent on any machine, Welcome shows how to install one: a draft has
/// nothing to start in.
#[gpui::test]
fn the_welcome_page_stays_until_an_agent_is_installed(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("welcome-Install an Agent…").is_some());
    cx.update(|_, cx| install_mock_agent(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("welcome-Install an Agent…").is_none());
    assert_eq!(active_thread(&shell, cx), Some(9));
}

/// Asked for a thread that's gone, as from an old notification, what's shown stays.
#[gpui::test]
fn opening_a_deleted_thread_leaves_settings_open(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[7], &[]), cx)
    });
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx);
        shell.open_thread(local_thread(7), window, cx);
        assert!(shell.settings_page.is_some());
        assert_eq!(shell.active_thread, Some(local_thread(9)));
    });
}
