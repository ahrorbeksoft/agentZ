//! The title bar's Update, its list on hover, the dialog and an Update's run, headless, with
//! test clients that stand for machines (no server is reached).

use agentz_protocol::{CAPABILITY_HAND_OFF, Request, Response};
use gpui::{Entity, TestAppContext, VisualTestContext, px};
use projects::ThreadId;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use super::plan::{AppPlan, How, Skipped, UpdatePlan};
use super::run::RowState;
use super::*;
use crate::app_settings::MachineProfile;
use crate::machines::MachineId;
use crate::server_client::{MachineStatus, ServerClient};
use crate::shell::Shell;

/// The hand-offs a client was asked for, and what it answers them.
type HandOffs = Rc<RefCell<Vec<Option<PathBuf>>>>;

fn machine(
    machine: MachineId,
    label: &str,
    version: &str,
    answer: Response,
    cx: &mut App,
) -> (Entity<ServerClient>, HandOffs) {
    let client = ServerClient::new_for_test(machine, label.into(), cx);
    let hand_offs = HandOffs::default();
    client.update(cx, |client, cx| {
        client.set_online_for_test(cx);
        client.set_server_version_for_test(version);
        client.add_capability_for_test(CAPABILITY_HAND_OFF);
        let hand_offs = hand_offs.clone();
        client.answer_for_test(move |request| match request {
            Request::HandOff { executable, .. } => {
                hand_offs.borrow_mut().push(executable.clone());
                Some(answer.clone())
            }
            _ => None,
        });
    });
    (client, hand_offs)
}

/// This Mac's server and devbox1's, both older than the binary installed beside them, and
/// studio switched off; the shell's window over them.
struct TestMachines {
    local: Entity<ServerClient>,
    local_hand_offs: HandOffs,
    devbox: Entity<ServerClient>,
    devbox_hand_offs: HandOffs,
}

fn open_shell(
    cx: &mut TestAppContext,
    devbox_answer: Response,
) -> (TestMachines, &mut VisualTestContext) {
    let machines = cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        let (local, local_hand_offs) =
            machine(MachineId::Local, "This Mac", "0.5.0", Response::Ok, cx);
        let (devbox, devbox_hand_offs) =
            machine(MachineId::Remote(1), "devbox1", "0.4.9", devbox_answer, cx);
        for client in [&local, &devbox] {
            client.update(cx, |client, cx| client.set_outdated_for_test(cx));
        }
        crate::machines::init_for_test(vec![local.clone(), devbox.clone()], cx);
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    settings.machines = vec![
                        MachineProfile {
                            id: 1,
                            label: "devbox1".into(),
                            target: "root@devbox1".into(),
                            enabled: true,
                            machine_id: None,
                            addresses: Vec::new(),
                            ..MachineProfile::default()
                        },
                        MachineProfile {
                            id: 2,
                            label: "studio".into(),
                            target: "studio.local".into(),
                            enabled: false,
                            machine_id: None,
                            addresses: Vec::new(),
                            ..MachineProfile::default()
                        },
                    ]
                },
                cx,
            )
        });
        TestMachines {
            local,
            local_hand_offs,
            devbox,
            devbox_hand_offs,
        }
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();
    (machines, cx)
}

fn updates(cx: &mut VisualTestContext) -> Entity<Updates> {
    cx.update(|_, cx| Updates::global(cx))
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// One Update covers every outdated server (topic 2 C): hovering it lists them with their
/// versions, and leaving it closes the list; clicking it lists them in the dialog first, with
/// the switched-off machine skipped (topic 3 A).
#[gpui::test]
fn one_update_lists_what_it_reaches(cx: &mut TestAppContext) {
    let (_, cx) = open_shell(cx, Response::Ok);
    let button = cx.debug_bounds("update-button").expect("Update shows");
    assert!(cx.debug_bounds("update-list").is_none());

    cx.simulate_mouse_move(button.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let list = cx.debug_bounds("update-list").expect("hovering lists it");
    assert!(list.top() >= button.bottom(), "under the button");
    // Into the list, across the gap, it stays.
    cx.simulate_mouse_move(list.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-list").is_some());
    cx.simulate_mouse_move(gpui::point(px(5.), px(400.)), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("update-list").is_none(),
        "leaving closes it"
    );

    let plan = cx.update(|_, cx| UpdatePlan::new(Updates::global(cx).read(cx), cx));
    assert_eq!(plan.app, None);
    let servers: Vec<(&str, Option<&str>, &str, &How)> = plan
        .servers
        .iter()
        .map(|server| {
            (
                server.label.as_ref(),
                server.from.as_deref(),
                server.to.as_str(),
                &server.how,
            )
        })
        .collect();
    let hand_off = How::HandOff { executable: None };
    assert_eq!(
        servers,
        [
            ("This Mac", Some("0.5.0"), VERSION, &hand_off),
            ("devbox1", Some("0.4.9"), VERSION, &hand_off),
        ]
    );
    assert_eq!(
        plan.skipped,
        [Skipped {
            label: "studio".into(),
            reason: "switched off".into(),
        }]
    );

    click(cx, "update-button");
    assert!(cx.debug_bounds("update-dialog").is_some());
    assert!(cx.debug_bounds("update-dialog-skipped").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-dialog").is_none());
}

/// With an update installed in the app's place, Update moves this Mac's server to it, by
/// handing off to the update's own server, waits for it to come back, then restarts the
/// app. A machine offline is skipped, with why.
#[gpui::test]
fn update_moves_this_macs_server_then_restarts(cx: &mut TestAppContext) {
    let (machines, cx) = open_shell(cx, Response::Ok);
    cx.update(|_, cx| {
        machines.devbox.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Reconnecting("timed out".into()), cx)
        });
        Updates::global(cx).update(cx, |updates, cx| {
            updates.set_app_for_test(
                AppUpdate::Ready {
                    version: "9.9.9".into(),
                },
                cx,
            )
        });
    });
    cx.run_until_parked();
    let plan = cx.update(|_, cx| UpdatePlan::new(Updates::global(cx).read(cx), cx));
    assert_eq!(plan.app, Some(AppPlan::Restarts { to: "9.9.9".into() }));
    assert_eq!(plan.row_count(), 2);
    assert!(plan.servers[0].with_app);
    assert_eq!(
        plan.skipped,
        [
            Skipped {
                label: "devbox1".into(),
                reason: "offline".into(),
            },
            Skipped {
                label: "studio".into(),
                reason: "switched off".into(),
            },
        ]
    );

    click(cx, "update-button");
    click(cx, "update-dialog-update");
    assert!(cx.debug_bounds("update-dialog").is_none());
    let updates = updates(cx);
    assert!(cx.update(|_, cx| updates.read(cx).is_updating()));
    assert_eq!(
        *machines.local_hand_offs.borrow(),
        [Some(install::server_in(&PathBuf::from(
            "/Applications/agentZ.app"
        )))],
        "hands off to the update's server"
    );
    assert!(machines.devbox_hand_offs.borrow().is_empty());

    // The new server is back.
    cx.update(|_, cx| {
        machines
            .local
            .update(cx, |client, _| client.set_server_version_for_test("9.9.9"))
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let updates = updates.read(cx);
        assert!(updates.restarted_for_test(), "the app restarts last");
        assert_eq!(
            updates.run().map(|run| run.rows[0].state.clone()),
            Some(RowState::Done)
        );
    });
}

/// The new server may speak a newer protocol than this app, which is updated after it: it's
/// back all the same, though the app can't connect to it.
#[gpui::test]
fn a_server_too_new_for_the_app_was_updated(cx: &mut TestAppContext) {
    let (machines, cx) = open_shell(cx, Response::Ok);
    click(cx, "update-button");
    click(cx, "update-dialog-update");
    assert_eq!(machines.devbox_hand_offs.borrow().len(), 1);
    cx.update(|_, cx| {
        machines.devbox.update(cx, |client, cx| {
            client.set_newer_server_for_test("9.9.9", cx)
        })
    });
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let updates = updates(cx);
    cx.update(|_, cx| assert!(updates.read(cx).failures().is_empty()));
    assert_eq!(
        machines.local_hand_offs.borrow().len(),
        1,
        "the next one's turn"
    );
}

/// A server that isn't back 2 minutes after handing off fails on the button, named, with
/// its reason in the list and Retry, which asks it again (topic 10 D).
#[gpui::test]
fn a_server_not_back_fails_with_retry(cx: &mut TestAppContext) {
    let (machines, cx) = open_shell(cx, Response::Ok);
    cx.update(|_, cx| {
        machines.local.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Reconnecting("timed out".into()), cx)
        })
    });
    click(cx, "update-button");
    click(cx, "update-dialog-update");
    assert_eq!(machines.devbox_hand_offs.borrow().len(), 1);
    cx.executor()
        .advance_clock(crate::settings_page::BACK_TIMEOUT + Duration::from_secs(1));
    cx.run_until_parked();

    let updates = updates(cx);
    cx.update(|_, cx| {
        let updates = updates.read(cx);
        assert!(!updates.is_updating());
        assert_eq!(
            updates.failures(),
            [("devbox1".into(), "Not back after 2 minutes.".into())]
        );
        let plan = UpdatePlan::new(updates, cx);
        assert_eq!(
            button::button_state(updates, &plan),
            Some(button::ButtonState::Failed {
                label: "devbox1 failed".into()
            })
        );
    });
    let button = cx.debug_bounds("update-button").expect("drawn");
    cx.simulate_mouse_move(button.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-list").is_some());
    click(cx, "update-retry");
    assert_eq!(machines.devbox_hand_offs.borrow().len(), 2, "asked again");
    assert!(cx.update(|_, cx| updates.read(cx).is_updating()));
}

/// A failed hand-off asks at once, in today's dialog (topic 10 D), and stays on the list.
#[gpui::test]
fn a_failed_hand_off_asks_at_once(cx: &mut TestAppContext) {
    let (machines, cx) = open_shell(cx, Response::ThreadCreated(ThreadId(1)));
    cx.update(|_, cx| {
        machines.local.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Reconnecting("timed out".into()), cx)
        })
    });
    click(cx, "update-button");
    click(cx, "update-dialog-update");
    assert!(
        cx.debug_bounds("confirm-dialog-detail").is_some(),
        "Couldn't hand over to the new server"
    );
    cx.update(|_, cx| {
        assert_eq!(
            Updates::global(cx).read(cx).failures(),
            [(
                "devbox1".into(),
                "Couldn't hand over to the new server.".into()
            )]
        );
    });
}

/// A check asked for from the menu answers in the title bar: "Up to Date" for a moment (Zed's).
/// A development build that finds a newer release shows it, and lists the app as skipped.
#[gpui::test]
fn a_development_build_only_shows_its_update(cx: &mut TestAppContext) {
    let (_, cx) = open_shell(cx, Response::Ok);
    let updates = updates(cx);
    cx.update(|_, cx| {
        updates.update(cx, |updates, cx| {
            updates.manual = true;
            updates.show_up_to_date(cx);
        })
    });
    cx.update(|_, cx| {
        let updates = updates.read(cx);
        let plan = UpdatePlan::new(updates, cx);
        assert_eq!(
            button::button_state(updates, &plan),
            Some(button::ButtonState::UpToDate)
        );
    });
    cx.executor().advance_clock(UP_TO_DATE_DURATION);
    cx.run_until_parked();

    let release = releases::Release {
        tag: "v9.9.9".into(),
        assets: Vec::new(),
        checksums: None,
    };
    cx.update(|_, cx| {
        updates.update(cx, |updates, cx| {
            let found = updates.found(Ok(release), VERSION, false, cx);
            assert!(found.is_none(), "nothing downloads");
        })
    });
    cx.update(|_, cx| {
        let updates = updates.read(cx);
        assert_eq!(
            updates.app(),
            &AppUpdate::Available {
                version: "9.9.9".into(),
                reason: "Runs from target/debug, so it doesn't update itself.".into(),
            }
        );
        let plan = UpdatePlan::new(updates, cx);
        assert!(!plan.restarts_app());
        assert_eq!(plan.skipped[0].label.as_ref(), "This app");
        assert_eq!(
            button::button_state(updates, &plan),
            Some(button::ButtonState::Update)
        );
    });
}

/// The first launch of an update says so in the corner, and the notice goes by itself
/// (topic 6 C).
#[gpui::test]
fn the_notice_after_restarting_goes_by_itself(cx: &mut TestAppContext) {
    let (_, cx) = open_shell(cx, Response::Ok);
    let updates = updates(cx);
    cx.update(|_, cx| {
        updates.update(cx, |updates, cx| {
            updates.updated_notice = Some("9.9.9".into());
            updates.notice_timer = Some(updates.dismiss_notice_after(NOTICE_DURATION, cx));
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("updated-notice").is_some());
    cx.executor().advance_clock(NOTICE_DURATION);
    cx.run_until_parked();
    assert!(cx.debug_bounds("updated-notice").is_none());
}

/// A server that can't hand off restarts to update (round topic 8 A in `design/windows/`):
/// the dialog marks it, saying what restarting stops, and since that was the question, the
/// run has it restart without asking again.
#[gpui::test]
fn a_server_that_cant_hand_off_restarts_as_the_dialog_said(cx: &mut TestAppContext) {
    let asked: Rc<RefCell<Vec<bool>>> = Rc::default();
    cx.update(|cx| {
        crate::init_for_test(cx);
        crate::sidebar::init(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.set_server_version_for_test("0.5.0");
            let asked = asked.clone();
            client.answer_for_test(move |request| match request {
                Request::HandOff {
                    stop_running_turns, ..
                } => {
                    asked.borrow_mut().push(*stop_running_turns);
                    Some(Response::Ok)
                }
                _ => None,
            });
            client.set_outdated_for_test(cx);
        });
        crate::machines::init_for_test(vec![client], cx);
    });
    let (_shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.run_until_parked();

    let plan = cx.update(|_, cx| UpdatePlan::new(Updates::global(cx).read(cx), cx));
    assert_eq!(plan.servers.len(), 1);
    assert!(plan.servers[0].restarts);
    assert_eq!(plan.servers[0].note.as_deref(), Some("restarts"));
    assert!(plan.skipped.is_empty());

    click(cx, "update-button");
    click(cx, "update-dialog-update");
    assert!(!cx.has_pending_prompt());
    assert_eq!(*asked.borrow(), [true]);
}

mod catch_up;
mod unified;

/// With nothing to update, the red button after the app's own update failed opens no dialog
/// ("Update 0 machines?"): a press keeps its list open, with the reason and Retry, until the
/// next press elsewhere.
#[gpui::test]
fn a_failed_app_update_keeps_its_reason_open(cx: &mut TestAppContext) {
    let (machines, cx) = open_shell(cx, Response::Ok);
    cx.update(|_, cx| {
        for client in [&machines.local, &machines.devbox] {
            client.update(cx, |client, cx| client.set_current_for_test(cx));
        }
        Updates::global(cx).update(cx, |updates, cx| {
            updates.app = AppUpdate::Failed {
                error: "No connection".into(),
            };
            cx.notify();
        });
    });
    cx.run_until_parked();
    click(cx, "update-button");
    assert!(cx.debug_bounds("update-dialog").is_none());
    assert!(cx.debug_bounds("update-list").is_some());
    // The mouse leaving doesn't close it.
    cx.simulate_mouse_move(
        gpui::point(px(300.), px(500.)),
        None,
        gpui::Modifiers::none(),
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-retry").is_some());
    cx.simulate_click(gpui::point(px(300.), px(500.)), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-list").is_none());
}
