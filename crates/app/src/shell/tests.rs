//! The shell's tests of attention and of the views navigation keeps open: notification tags,
//! the sounds and notifications a thread makes as the settings say, and a dictating thread.

use gpui::TestAppContext;
use projects::{Project, ProjectId, ProjectsSnapshot, ThreadId};

use super::attention::{notification_tag, thread_from_notification_tag};
use super::*;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::server_client::ServerClient;
use crate::sound;
use crate::tabbed_panel::{PanelState, PanelTab};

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
    }
    assert_eq!(thread_from_notification_tag("thread-7"), None);
}

#[gpui::test]
fn agents_sound_and_notify_as_the_settings_say(cx: &mut TestAppContext) {
    use gpui::{SystemNotificationResponse, VisualTestContext};
    use sound::Sound;

    cx.update(|cx| {
        crate::init_for_test(cx);
        cx.set_app_identity("dev.agentz.test", "agentZ");
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let thread = |id: u64, title: &str| {
            serde_json::from_value(serde_json::json!({
                "id": id,
                "project_id": 1,
                "title": title,
                "agent_id": "mock",
            }))
            .expect("a thread")
        };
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
                    threads: vec![thread(5, "Fix the login"), thread(6, "Write the docs")],
                    ..Default::default()
                },
                cx,
            )
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    // The first is in sight and the second isn't.
    let [in_sight, out_of_sight] = [5, 6].map(|id| ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(id),
    });
    shell.update_in(cx, |shell, window, cx| {
        window.activate_window();
        shell.open_thread(in_sight, window, cx);
    });
    cx.run_until_parked();
    let sounds = |news: &[(ThreadKey, ThreadStatus)], cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            for (thread, status) in news {
                shell.notify_attention(*thread, *status, window, cx);
            }
        });
        cx.update(|_, cx| sound::take_played_for_test(cx))
    };
    let set = |change: fn(&mut crate::app_settings::AppSettings), cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            AppSettingsStore::global(cx).update(cx, |store, cx| store.update(change, cx))
        })
    };
    let shown = |cx: &mut VisualTestContext| {
        cx.shown_system_notifications()
            .into_iter()
            .map(|shown| (shown.tag.to_string(), shown.title.to_string(), shown.body))
            .map(|(tag, title, body)| (tag, title, body.to_string()))
            .collect::<Vec<_>>()
    };
    let notification =
        |tag: &str, title: &str, body: &str| (tag.to_string(), title.to_string(), body.to_string());
    use ThreadStatus::{AwaitingInput, Completed, PendingApproval, Waiting};
    let both_finish = [(in_sight, Completed), (out_of_sight, Completed)];

    // With agentZ in front, the finished sound plays only for the thread out of sight, the
    // input sound for both, and nothing is notified.
    assert_eq!(sounds(&both_finish, cx), [Sound::Finished]);
    assert_eq!(
        sounds(
            &[(in_sight, AwaitingInput), (out_of_sight, PendingApproval)],
            cx
        ),
        [Sound::NeedsInput, Sound::NeedsInput]
    );
    assert!(shown(cx).is_empty());

    // When in another app, the finished sound stays quiet for both while agentZ is in
    // front.
    set(
        |settings| {
            settings.play_sound_when_finished = crate::app_settings::PlaySound::WhenInAnotherApp
        },
        cx,
    );
    assert_eq!(sounds(&both_finish, cx), []);

    // With another app in front, nothing is in sight, and each gets a notification.
    cx.deactivate_window();
    assert_eq!(
        sounds(&[(in_sight, Completed), (out_of_sight, AwaitingInput)], cx),
        [Sound::Finished, Sound::NeedsInput]
    );
    assert_eq!(
        shown(cx),
        [
            notification("thread-local-5", "Fix the login", "demo · Finished"),
            notification(
                "thread-local-6",
                "Write the docs",
                "demo · Waiting for your input"
            ),
        ]
    );

    // Turned off, notifications stop, and sounds don't.
    set(|settings| settings.notify_when_unfocused = false, cx);
    assert_eq!(sounds(&both_finish, cx), [Sound::Finished, Sound::Finished]);
    assert_eq!(shown(cx).len(), 2);

    // Only when a thread needs you: finished turns make no sound and no notification, and
    // approvals, questions and failed turns still do both.
    set(
        |settings| {
            settings.notify_when_unfocused = true;
            settings.notify_only_when_needed = true;
        },
        cx,
    );
    assert_eq!(
        sounds(
            &[
                (in_sight, Completed),
                (in_sight, Waiting),
                (
                    in_sight,
                    ThreadStatus::Failed(projects::TurnFailure::ConnectionLost)
                ),
                (in_sight, PendingApproval),
                (out_of_sight, AwaitingInput),
            ],
            cx
        ),
        [Sound::NeedsInput, Sound::NeedsInput, Sound::NeedsInput]
    );
    assert_eq!(
        shown(cx)[2..],
        [
            notification("thread-local-5", "Fix the login", "demo · Connection lost"),
            notification(
                "thread-local-5",
                "Fix the login",
                "demo · Waiting for tool confirmation"
            ),
            notification(
                "thread-local-6",
                "Write the docs",
                "demo · Waiting for your input"
            ),
        ]
    );

    // Clicking a thread's notification opens it.
    cx.simulate_system_notification_response(SystemNotificationResponse {
        tag: "thread-local-6".into(),
        action_id: None,
    });
    cx.run_until_parked();
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.active_thread),
        Some(out_of_sight)
    );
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
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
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

    // The microphone is on out of sight under what covers the thread too, but not in a tab.
    let changes = |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
        shell.toggle_diff(&crate::ToggleDiff, window, cx)
    };
    shell.update_in(cx, changes);
    cx.run_until_parked();
    let thread = cx
        .debug_bounds("dictation-pill-thread")
        .expect("the changes have its place");
    cx.simulate_click(thread.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-pill").is_none());
    shell.update_in(cx, |shell, window, cx| {
        shell.set_panel_state(PanelState::Open, cx);
        shell.open_thread(second, window, cx);
        shell.open_in_panel(PanelTab::thread(first), window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-pill").is_none());
    shell.update_in(cx, changes);
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-pill").is_some());
    shell.update(cx, |shell, cx| {
        shell.set_panel_state(PanelState::Closed, cx)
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
