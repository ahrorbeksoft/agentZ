//! The shell's view tests: its modals and overlays and the focus they give back, the command
//! palette, Go To, Settings, the sidebar toggle and each thread's Changes panel. Drafts have
//! their own, in `draft_tests`.

use agentz_protocol::artifacts::Artifact;
use gpui::{Modifiers, MouseButton, TestAppContext, point};
use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};

#[cfg(target_os = "macos")]
use super::title_bar::TRAFFIC_LIGHTS_WIDTH;
use super::*;
use crate::ToggleDiff;
use crate::artifacts_list::ShowInList;
use crate::server_client::ServerClient;

#[gpui::test]
fn clicking_outside_new_thread_closes_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::new_thread_modal::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_new_thread_modal(window, cx)
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.new_thread_modal.is_some()));

    // Inside the modal, it stays.
    let width = cx.update(|window, _| window.viewport_size().width);
    cx.simulate_click(point(width / 2., px(130.)), Modifiers::none());
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.new_thread_modal.is_some()));

    // Over the title bar, which drags the window.
    cx.simulate_click(point(px(300.), px(15.)), Modifiers::none());
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.new_thread_modal.is_none()));
    shell.update_in(cx, |shell, window, cx| {
        shell.open_new_thread_modal(window, cx)
    });
    // Well away from the modal, which sits at the top middle.
    cx.simulate_click(point(px(20.), px(500.)), Modifiers::none());
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.new_thread_modal.is_none()));
}

/// Once something is published, the Artifacts button follows the project picker, counting
/// the picked project's; a card's Show in List opens its list at the artifact, under All
/// projects for a chat's.
#[gpui::test]
fn the_artifacts_button_lists_the_picked_projects_artifacts(cx: &mut TestAppContext) {
    use agentz_protocol::artifacts::{ArtifactKind, ArtifactPages, ArtifactVersion, Artifacts};

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        client.read(cx).projects().clone().update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        crate::sidebar::init(cx);
        client
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("artifacts-button").is_none());

    let artifact = |id: &str, project_id: ProjectId| Artifact {
        id: ArtifactId(id.to_string()),
        title: id.to_string(),
        kind: ArtifactKind::Document,
        versions: vec![ArtifactVersion {
            published_at: 1,
            bytes: 1,
            files: Vec::new(),
        }],
        thread_id: None,
        project_id: Some(project_id),
        agent_id: None,
        preview: String::new(),
        design: None,
        frame_key: "key".into(),
    };
    cx.update(|_, cx| {
        client.update(cx, |client, cx| {
            client.set_artifacts_for_test(
                Artifacts {
                    artifacts: vec![
                        artifact("notes", ProjectId(1)),
                        artifact("in-chat", ProjectId::CHATS),
                    ],
                    pages: Some(ArtifactPages {
                        address: "127.0.0.1:4000".into(),
                        token: "token".into(),
                    }),
                },
                cx,
            )
        });
        let key = Machines::global(cx).read(cx).project_groups(cx)[0]
            .key
            .clone();
        Machines::set_scope(Scope::Group(key), cx);
    });
    cx.run_until_parked();
    let button = cx
        .debug_bounds("artifacts-button")
        .expect("the Artifacts button is shown");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("artifacts-list-local-notes").is_some());
    assert!(cx.debug_bounds("artifacts-list-local-in-chat").is_none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("artifacts-list").is_none());

    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.dispatch_action(ShowInList {
        machine: MachineId::Local,
        id: ArtifactId("in-chat".into()),
    });
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
        window.simulate_next_frame(cx);
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|_, cx| Machines::global(cx).read(cx).scope(cx)),
        Scope::All
    );
    assert!(cx.debug_bounds("artifacts-list-local-notes").is_some());
    cx.simulate_keystrokes("enter");
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("http://127.0.0.1:4000/a/in-chat?t=token")
    );
}

// Linux has no traffic lights to leave room for.
#[cfg(target_os = "macos")]
#[gpui::test]
fn full_screen_moves_the_title_bar_left(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    let toggle_left = |cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds("toggle-sidebar")
            .expect("the sidebar toggle is shown")
            .left()
    };
    // Past the traffic lights.
    assert_eq!(toggle_left(cx), TRAFFIC_LIGHTS_WIDTH);
    cx.update(|window, _| window.toggle_fullscreen());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(toggle_left(cx) < px(20.));
}

#[gpui::test]
fn cmd_slash_shows_the_shortcuts_and_gives_focus_back(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::shortcut_sheet::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();
    let is_open = |cx: &mut gpui::VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            shell.overlay_kind() == Some(OverlayKind::ShortcutSheet)
        })
    };

    cx.simulate_keystrokes("secondary-/");
    assert!(is_open(cx));
    assert!(cx.debug_bounds("shortcut-group-General").is_some());
    // The sheet has the keys while it's open.
    shell.update_in(cx, |shell, window, _| {
        assert!(!shell.focus_handle.is_focused(window));
    });
    cx.simulate_keystrokes("escape");
    assert!(!is_open(cx));
    shell.update_in(cx, |shell, window, _| {
        assert!(shell.focus_handle.is_focused(window));
    });

    // Cmd-/ closes it too.
    cx.simulate_keystrokes("secondary-/");
    assert!(is_open(cx));
    cx.simulate_keystrokes("secondary-/");
    assert!(!is_open(cx));
}

/// A project with a thread.
pub(super) fn init_places(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let projects = client.read(cx).projects().clone();
        let thread: projects::Thread = serde_json::from_value(serde_json::json!({
            "id": 5,
            "project_id": 1,
            "title": "Fix the login",
            "agent_id": "mock",
        }))
        .expect("a thread");
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    threads: vec![thread],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::command_palette::init(cx);
        crate::go_to_picker::init(cx);
    });
}

#[gpui::test]
fn cmd_shift_p_runs_what_applies_where_it_was_opened(cx: &mut TestAppContext) {
    init_places(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(5),
        };
        shell.open_thread(key, window, cx);
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();
    let is_open = |cx: &mut gpui::VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            shell.overlay_kind() == Some(OverlayKind::CommandPalette)
        })
    };

    cx.simulate_keystrokes("secondary-shift-p");
    assert!(is_open(cx));
    assert!(cx.debug_bounds("command-agentz: toggle diff").is_some());
    // A list's own keys aren't commands.
    assert!(cx.debug_bounds("command-menu: confirm").is_none());

    // Filtered as typed, it runs the chosen one where it was opened.
    cx.simulate_input("toggle diff");
    assert!(cx.debug_bounds("command-agentz: toggle sidebar").is_none());
    cx.simulate_keystrokes("enter");
    assert!(!is_open(cx));
    assert!(shell.read_with(cx, |shell, cx| shell.shows_changes_for_test(cx)));
    shell.update_in(cx, |shell, window, _| {
        assert!(shell.focus_handle.is_focused(window));
    });

    // Its key closes it, and Go To's opens Go To in its place.
    cx.simulate_keystrokes("secondary-shift-p");
    cx.simulate_keystrokes("secondary-shift-p");
    assert!(!is_open(cx));
    cx.simulate_keystrokes("secondary-shift-p secondary-p");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.overlay_kind()),
        Some(OverlayKind::GoTo)
    );
}

/// Custom… in a snooze menu opens its dialog over the app: Enter snoozes the thread for
/// the 2 hours it starts at, and Escape closes it.
#[gpui::test]
fn custom_snooze_asks_for_how_long(cx: &mut TestAppContext) {
    init_places(cx);
    cx.update(crate::snooze::init);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    let sidebar = shell.read_with(cx, |shell, _| shell.sidebar.clone());
    let thread = ThreadKey {
        machine: MachineId::Local,
        thread: projects::ThreadId(5),
    };
    let open_dialog = |cx: &mut gpui::VisualTestContext| {
        sidebar.update(cx, |_, cx| {
            cx.emit(crate::sidebar::SidebarEvent::CustomSnooze(vec![thread]))
        });
        cx.run_until_parked();
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.overlay_kind()),
            Some(OverlayKind::CustomSnooze)
        );
        assert!(cx.debug_bounds("custom-snooze-amount").is_some());
    };

    open_dialog(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.overlay.is_none()));
    let sent = cx.update(|_, cx| {
        Machines::global(cx)
            .read(cx)
            .client(MachineId::Local, cx)
            .map(|client| client.read(cx).sent_for_test())
            .unwrap_or_default()
    });
    assert!(sent.iter().any(|request| matches!(
        request,
        agentz_protocol::Request::SnoozeThread { thread_id, .. }
            if *thread_id == thread.thread
    )));

    open_dialog(cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.overlay.is_none()));
}

#[gpui::test]
fn cmd_p_goes_to_a_thread(cx: &mut TestAppContext) {
    init_places(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-p");
    assert!(cx.debug_bounds("go-to-Fix the login").is_some());
    cx.simulate_input("login");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert!(shell.overlay.is_none());
        assert_eq!(
            shell.active_thread,
            Some(ThreadKey {
                machine: MachineId::Local,
                thread: ThreadId(5),
            })
        );
    });
}

#[gpui::test]
fn new_thread_reuses_the_open_draft_until_something_is_typed(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let projects = client.read(cx).projects().clone();
        let draft: projects::Thread = serde_json::from_value(serde_json::json!({
            "id": 5,
            "project_id": 1,
            "title": "New thread",
            "agent_id": "mock",
            "is_draft": true,
        }))
        .expect("a thread");
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    threads: vec![draft],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let draft = ThreadKey {
        machine: MachineId::Local,
        thread: projects::ThreadId(5),
    };
    shell.update_in(cx, |shell, window, cx| shell.open_thread(draft, window, cx));
    cx.run_until_parked();

    // No agent is installed, so a new draft would send the user to Settings › Agents.
    shell.update_in(cx, |shell, window, cx| {
        shell.new_thread(&NewThread, window, cx)
    });
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.active_thread, Some(draft));
        assert!(shell.settings_page.is_none());
    });

    shell.update_in(cx, |shell, _, cx| {
        let Some(OpenThread {
            view: ThreadView::Agent(view),
            ..
        }) = shell.open_threads.get(&draft)
        else {
            panic!("the draft is open");
        };
        view.update(cx, |view, cx| {
            view.set_composer_draft(crate::agent_view::ComposerDraft::text("Fix it"), cx)
        });
    });
    shell.update_in(cx, |shell, window, cx| {
        shell.new_thread(&NewThread, window, cx)
    });
    cx.run_until_parked();
    assert!(shell.read_with(cx, |shell, _| shell.settings_page.is_some()));
}

/// Cmd-, (Ctrl-, on Linux) opens Settings from anywhere, a focused terminal included.
#[gpui::test]
fn cmd_comma_opens_settings_while_a_terminal_has_focus(cx: &mut TestAppContext) {
    init_places(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let terminal: projects::Thread = serde_json::from_value(serde_json::json!({
        "id": 6,
        "project_id": 1,
        "title": "demo shell",
        "terminal": {},
    }))
    .expect("a terminal thread");
    cx.update(|_, cx| {
        let client = Machines::local(cx);
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            let mut snapshot = store.snapshot();
            snapshot.threads.push(terminal);
            store.set_snapshot(snapshot, cx)
        });
    });
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(
            ThreadKey {
                machine: MachineId::Local,
                thread: ThreadId(6),
            },
            window,
            cx,
        )
    });
    shell.update_in(cx, |shell, window, cx| {
        let Some(OpenThread {
            view: ThreadView::Terminal(view),
            ..
        }) = shell
            .open_threads
            .get(&shell.active_thread.expect("an open thread"))
        else {
            panic!("the terminal thread is open");
        };
        assert!(view.focus_handle(cx).is_focused(window));
    });
    assert!(shell.read_with(cx, |shell, _| shell.settings_page.is_none()));

    cx.simulate_keystrokes("secondary-,");
    assert!(shell.read_with(cx, |shell, _| shell.settings_page.is_some()));
}

#[gpui::test]
fn cmd_b_hides_and_shows_the_sidebar(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| {
        window.focus(&shell.focus_handle, cx)
    });
    let hidden = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| is_sidebar_hidden(cx));
    assert!(!hidden(cx));
    cx.simulate_keystrokes("secondary-b");
    assert!(hidden(cx));
    cx.simulate_keystrokes("secondary-b");
    assert!(!hidden(cx));
}

/// Each thread keeps its Changes panel as it was left there: shown or hidden, and as wide
/// as it was dragged.
#[gpui::test]
fn each_thread_keeps_its_own_changes_panel(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let projects = client.read(cx).projects().clone();
        let thread = |id: u64, title: &str| -> projects::Thread {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "project_id": 1,
                "title": title,
                "agent_id": "mock",
            }))
            .expect("a thread")
        };
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![demo_project(1, "/tmp/demo")],
                    threads: vec![thread(5, "Fix the login"), thread(6, "Add a test")],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    // Wide enough that Changes, dragged wider, needn't shrink beside the thread panel. Until
    // then it's half of what the sidebar and the thread panel leave.
    cx.simulate_resize(gpui::size(px(2000.), px(800.)));
    let default_width = px(715.);
    let open = |thread: u64, cx: &mut gpui::VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            let key = ThreadKey {
                machine: MachineId::Local,
                thread: ThreadId(thread),
            };
            shell.open_thread(key, window, cx);
            // The thread's composer isn't drawn without its agent, so its focus would
            // leave the keys nowhere.
            window.focus(&shell.focus_handle, cx);
        });
        cx.run_until_parked();
    };
    let panel_width = |cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds("tabbed-panel")
            .map(|bounds| bounds.size.width)
    };

    // Shown in one thread and dragged wider there.
    open(5, cx);
    assert_eq!(panel_width(cx), None);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert_eq!(panel_width(cx), Some(default_width));
    let edge = cx
        .debug_bounds("tabbed-panel-resize-edge")
        .expect("the edge drags");
    let none = gpui::Modifiers::none();
    cx.simulate_mouse_down(edge.center(), MouseButton::Left, none);
    // The first move picks the edge up; the next ones move it.
    let picked_up = edge.center() - point(px(2.), px(0.));
    cx.simulate_mouse_move(picked_up, MouseButton::Left, none);
    let dragged = edge.center() - point(px(100.), px(0.));
    cx.simulate_mouse_move(dragged, MouseButton::Left, none);
    cx.simulate_mouse_move(dragged, MouseButton::Left, none);
    cx.simulate_mouse_up(dragged, MouseButton::Left, none);
    cx.run_until_parked();
    let wider = panel_width(cx).expect("the panel is shown");
    assert!(wider > default_width + px(90.), "{wider:?}");

    // The other thread's stays hidden, and opens at its own width.
    open(6, cx);
    assert_eq!(panel_width(cx), None);
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();
    assert_eq!(panel_width(cx), Some(default_width));
    cx.dispatch_action(ToggleDiff);
    cx.run_until_parked();

    // Back in the first, it's as it was left.
    open(5, cx);
    assert_eq!(panel_width(cx), Some(wider));
    open(6, cx);
    assert_eq!(panel_width(cx), None);
}

/// A narrow thread's panel floats from its header's button, and its changes row shows and
/// hides the Changes panel.
#[gpui::test]
fn a_narrow_threads_panel_shows_its_changes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let projects = client.read(cx).projects().clone();
        let thread: projects::Thread = serde_json::from_value(serde_json::json!({
            "id": 5,
            "project_id": 1,
            "title": "Fix the login",
            "agent_id": "mock",
        }))
        .expect("a thread");
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![demo_project(1, "/tmp/demo")],
                    threads: vec![thread],
                    git_heads: vec![(
                        "/tmp/demo".into(),
                        projects::GitHead {
                            branch: "main".into(),
                            worktree: None,
                        },
                    )],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_resize(gpui::size(px(700.), px(800.)));
    shell.update_in(cx, |shell, window, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(5),
        };
        shell.open_thread(key, window, cx);
        window.focus(&shell.focus_handle, cx);
    });
    cx.run_until_parked();
    let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        cx.simulate_click(bounds.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };

    assert!(cx.debug_bounds("thread-inspector").is_none());
    click("thread-header-details", cx);
    click("inspector-changes", cx);
    assert!(cx.debug_bounds("tabbed-panel").is_some());
    click("inspector-changes", cx);
    assert!(cx.debug_bounds("tabbed-panel").is_none());
}

pub(super) fn demo_project(id: u64, path: &str) -> Project {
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

/// The sidebar giving the keys back, as a rename ends, puts them on the main area, where
/// the shell's shortcuts work again.
#[gpui::test]
fn the_sidebar_gives_the_keys_back_to_the_main_area(cx: &mut TestAppContext) {
    init_places(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    cx.update(|window, cx| window.blur(cx));
    let sidebar = shell.read_with(cx, |shell, _| shell.sidebar.clone());
    sidebar.update(cx, |_, cx| cx.emit(crate::sidebar::SidebarEvent::FocusMain));
    cx.run_until_parked();
    let focus = shell.read_with(cx, |shell, _| shell.focus_handle.clone());
    assert!(cx.update(|window, cx| focus.contains_focused(window, cx)));
}
