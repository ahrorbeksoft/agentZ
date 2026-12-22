//! The shell's tests of attention and of the views navigation keeps open: notification tags,
//! the sounds and notifications a thread makes as the settings say, and a dictating thread.

use agentz_protocol::layout::Node;
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::TestAppContext;
use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};

use super::attention::{notification_tag, thread_from_notification_tag};
use super::*;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::server_client::ServerClient;
use crate::sound;
use crate::spaces_view::{self, PaneKey};

#[test]
fn notification_tags_round_trip() {
    for machine in [MachineId::Local, MachineId::Remote(12)] {
        let thread = ThreadKey {
            machine,
            thread: ThreadId(7),
        };
        assert_eq!(
            thread_from_notification_tag(&notification_tag(thread)),
            Some(thread)
        );
        let pane = PaneKey {
            machine,
            pane: agentz_protocol::layout::PaneId(7),
        };
        assert_eq!(
            PaneKey::from_notification_tag(&pane.notification_tag()),
            Some(pane)
        );
        assert_eq!(thread_from_notification_tag(&pane.notification_tag()), None);
    }
    assert_eq!(thread_from_notification_tag("thread-7"), None);
}

#[gpui::test]
fn agents_sound_and_notify_as_the_settings_say(cx: &mut TestAppContext) {
    use agentz_protocol::layout::PaneId;
    use agentz_protocol::spaces::{
        Pane, PaneAgent, PaneAgentState, PaneContent, PaneTerminal, Space, SpaceId, Tab, TabId,
    };
    use gpui::{SystemNotificationResponse, VisualTestContext};
    use sound::Sound;
    use spaces_view::TabKey;

    // Codex alone in the workspace's first tab, Claude in its second.
    let spaces = |codex: PaneAgentState, claude: PaneAgentState| {
        let tab = |tab: u64, pane_id: u64, name: &str, state: PaneAgentState| {
            let mut pane = Pane::new(
                PaneId(pane_id),
                PaneContent::Terminal(PaneTerminal {
                    folder: "/tmp/demo".into(),
                    command: None,
                }),
            );
            pane.agent = Some(PaneAgent {
                registry_agent: None,
                name: name.to_string(),
                state,
            });
            Tab {
                id: TabId(tab),
                name: None,
                root: Node::Pane(PaneId(pane_id)),
                panes: vec![pane],
            }
        };
        SpacesSnapshot {
            spaces: vec![Space {
                id: SpaceId(1),
                name: None,
                folder: "/tmp/demo".into(),
                project_id: None,
                tabs: vec![tab(2, 3, "Codex", codex), tab(6, 7, "Claude", claude)],
                git: None,
                current: None,
            }],
        }
    };
    use PaneAgentState::{Blocked, Idle, Working};
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        cx.set_app_identity("dev.agentz.test", "agentZ");
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            spaces(Working, Working),
            cx,
        );
        let thread: projects::Thread = serde_json::from_value(serde_json::json!({
            "id": 5,
            "project_id": 1,
            "title": "Fix the login",
            "agent_id": "mock",
        }))
        .expect("a thread");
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
                    threads: vec![thread],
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
    shell.update_in(cx, |shell, window, cx| {
        window.activate_window();
        let tab = TabKey {
            machine: MachineId::Local,
            tab: TabId(2),
        };
        shell.go_to(Place::Tab(tab), window, cx);
    });
    cx.run_until_parked();
    let set = |codex, claude, cx: &mut VisualTestContext| {
        client.update(cx, |client, cx| {
            client.set_spaces_for_test(spaces(codex, claude), cx)
        });
        cx.run_until_parked();
        cx.update(|_, cx| sound::take_played_for_test(cx))
    };
    let shown = |cx: &mut VisualTestContext| {
        cx.shown_system_notifications()
            .into_iter()
            .map(|shown| (shown.tag.to_string(), shown.title.to_string(), shown.body))
            .map(|(tag, title, body)| (tag, title, body.to_string()))
            .collect::<Vec<_>>()
    };

    // With agentZ in front, the finished sound plays only for the agent out of sight, the
    // input sound for both, and nothing is notified.
    assert_eq!(set(Idle, Working, cx), []);
    assert_eq!(set(Idle, Idle, cx), [Sound::Finished]);
    assert_eq!(
        set(Blocked, Blocked, cx),
        [Sound::NeedsInput, Sound::NeedsInput]
    );
    assert!(shown(cx).is_empty());

    // When in another app, the finished sound stays quiet for both while agentZ is in
    // front.
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.play_sound_when_finished =
                        crate::app_settings::PlaySound::WhenInAnotherApp
                },
                cx,
            )
        })
    });
    assert_eq!(set(Working, Working, cx), []);
    assert_eq!(set(Idle, Idle, cx), []);

    // With another app in front, nothing is in sight, and each gets a notification.
    cx.deactivate_window();
    assert_eq!(set(Working, Working, cx), []);
    assert_eq!(set(Idle, Blocked, cx), [Sound::Finished, Sound::NeedsInput]);
    let thread = ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(5),
    };
    shell.update_in(cx, |shell, window, cx| {
        shell.notify_attention(thread, ThreadStatus::Completed, window, cx)
    });
    assert_eq!(
        cx.update(|_, cx| sound::take_played_for_test(cx)),
        [Sound::Finished]
    );
    let notification =
        |tag: &str, title: &str, body: &str| (tag.to_string(), title.to_string(), body.to_string());
    assert_eq!(
        shown(cx),
        [
            notification("pane-local-3", "Codex", "demo › Codex · Finished"),
            notification("pane-local-7", "Claude", "demo › Claude · Needs attention"),
            notification("thread-local-5", "Fix the login", "demo · Finished"),
        ]
    );

    // Turned off, notifications stop, and sounds don't.
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.notify_when_unfocused = false, cx)
        })
    });
    assert_eq!(set(Working, Working, cx), []);
    assert_eq!(set(Idle, Idle, cx), [Sound::Finished, Sound::Finished]);
    assert_eq!(shown(cx).len(), 3);

    // Only when a thread needs you: finished turns make no sound and no notification, and
    // approvals, questions and failed turns still do both.
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.notify_when_unfocused = true;
                    settings.notify_only_when_needed = true;
                },
                cx,
            )
        })
    });
    assert_eq!(set(Working, Working, cx), []);
    assert_eq!(set(Idle, Blocked, cx), [Sound::NeedsInput]);
    for status in [
        ThreadStatus::Completed,
        ThreadStatus::Waiting,
        ThreadStatus::Failed(projects::TurnFailure::ConnectionLost),
        ThreadStatus::PendingApproval,
    ] {
        shell.update_in(cx, |shell, window, cx| {
            shell.notify_attention(thread, status, window, cx)
        });
    }
    assert_eq!(
        cx.update(|_, cx| sound::take_played_for_test(cx)),
        [Sound::NeedsInput, Sound::NeedsInput]
    );
    let shown_now = shown(cx);
    assert_eq!(
        shown_now[3..],
        [
            notification("pane-local-7", "Claude", "demo › Claude · Needs attention"),
            notification("thread-local-5", "Fix the login", "demo · Connection lost"),
            notification(
                "thread-local-5",
                "Fix the login",
                "demo · Waiting for tool confirmation"
            ),
        ]
    );

    // Clicking a pane's notification shows the pane.
    shell.update_in(cx, |shell, window, cx| {
        shell.set_view(MainView::Agents, window, cx)
    });
    cx.simulate_system_notification_response(SystemNotificationResponse {
        tag: "pane-local-7".into(),
        action_id: None,
    });
    cx.run_until_parked();
    shell.read_with(cx, |shell, cx| {
        assert!(shell.view(cx) == MainView::Workspaces);
        assert_eq!(
            shell.spaces_view.read(cx).focused_pane(cx),
            Some(PaneKey {
                machine: MachineId::Local,
                pane: PaneId(7),
            })
        );
    });
}

/// Dictation outlives leaving its thread: the shell keeps the thread's one view open until the
/// microphone is off, so coming back shows the same composer the words went into.
#[gpui::test]
fn a_dictation_keeps_its_thread_open(cx: &mut TestAppContext) {
    let _microphone = crate::dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    use std::time::Duration;

    cx.executor().allow_parking();
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let thread = |id: u64, title: &str| {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "project_id": 1,
                "title": title,
                "agent_id": "mock",
                "session_id": format!("session-{id}"),
            }))
            .expect("a thread")
        };
        client.read(cx).projects().clone().update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                    }],
                    threads: vec![thread(1, "First"), thread(2, "Second")],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client.clone()], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    let first = ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(1),
    };
    let second = ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(2),
    };
    shell.update_in(cx, |shell, window, cx| shell.open_thread(first, window, cx));
    cx.run_until_parked();
    let view = shell.read_with(cx, |shell, _| {
        match &shell
            .open_threads
            .get(&first)
            .expect("the first thread is open")
            .view
        {
            ThreadView::Agent(view) => view.clone(),
            ThreadView::Terminal(_) => panic!("the first thread is an agent"),
        }
    });

    let directory = tempfile::tempdir().expect("temporary directory");
    let helper = directory.path().join("hearing");
    std::fs::write(
        &helper,
        r#"#!/bin/sh
echo '{"event":"languages","languages":["en-US"]}'
echo '{"event":"recording"}'
echo '{"event":"audio","samples":"AAAAPwAAgL8="}'
read command
[ "$command" = "stop" ] || exit 0
echo '{"event":"stopped"}'
"#,
    )
    .expect("writing the fake helper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
            .expect("making it executable");
    }
    cx.update(|_, cx| {
        crate::dictation::set_support_for_test(
            crate::dictation::Support::Available,
            Some(helper),
            cx,
        );
        crate::dictation::models::set_recognizer_for_test(
            std::sync::Arc::new(crate::dictation::models::FakeRecognizer),
            cx,
        );
    });
    view.update(cx, |view, cx| view.start_dictation(cx));
    let until =
        |cx: &mut gpui::VisualTestContext, what: &str, done: &dyn Fn(&gpui::App) -> bool| {
            for _ in 0..500 {
                cx.run_until_parked();
                if cx.update(|_, cx| done(cx)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("never {what}");
        };
    until(cx, "listened", &|cx| {
        crate::dictation::session::DictationSession::global(cx)
            .read(cx)
            .is_target(first)
    });

    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(second, window, cx)
    });
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert!(shell.open_threads.contains_key(&first));
        assert!(shell.open_threads.contains_key(&second));
        assert_eq!(shell.active_thread, Some(second));
    });
    assert!(cx.debug_bounds("dictation-pill").is_some());
    let thread = cx
        .debug_bounds("dictation-pill-thread")
        .expect("the away pill names its thread");
    cx.simulate_click(thread.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.active_thread, Some(first));
    });
    assert!(cx.debug_bounds("dictation-pill").is_none());
    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(second, window, cx)
    });
    cx.run_until_parked();

    let finish = cx
        .debug_bounds("dictation-away-finish")
        .expect("the away pill can finish in place");
    cx.simulate_click(finish.center(), gpui::Modifiers::default());
    until(cx, "finished", &|cx| {
        crate::dictation::session::DictationSession::global(cx)
            .read(cx)
            .phase()
            == &crate::dictation::session::DictationPhase::Idle
    });
    // Finished, it's kept as any thread left is.
    shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.is_kept(first, cx), Some(true));
    });
}
