//! The app catching up with its own server updated from elsewhere, which installed this
//! machine's app with it: a server that refuses this app has it relaunch at once, one that
//! still speaks its protocol has Update offer the restart, and an installed app of another
//! version does nothing. What composers hold goes with the restart and comes back to their
//! machines.

use agentz_protocol::Request;
use gpui::{Entity, TestAppContext};
use projects::ThreadId;

use super::super::carried_drafts::{self, CarriedDraft};
use super::super::catch_up::{CatchUp, LocalServer, decide};
use super::super::*;
use crate::machines::MachineId;
use crate::server_client::ServerClient;

#[test]
fn decides_by_the_server_and_the_installed_app() {
    let refusing = LocalServer {
        version: "9.9.9".into(),
        refuses: true,
    };
    let speaking = LocalServer {
        refuses: false,
        ..refusing.clone()
    };
    assert_eq!(
        decide("0.5.0", &refusing, Some("9.9.9")),
        CatchUp::Relaunch("9.9.9".into())
    );
    assert_eq!(
        decide("0.5.0", &speaking, Some("9.9.9")),
        CatchUp::OfferRestart("9.9.9".into())
    );
    // The installed app wasn't updated with it (it doesn't update itself, or the server
    // couldn't install it): its own update check catches up.
    assert_eq!(decide("0.5.0", &refusing, Some("0.5.0")), CatchUp::Nothing);
    assert_eq!(decide("0.5.0", &refusing, None), CatchUp::Nothing);
    // A server no newer than this app is left to Update Server.
    assert_eq!(decide("9.9.9", &refusing, Some("9.9.9")), CatchUp::Nothing);
    assert_eq!(decide("10.0.0", &speaking, Some("9.9.9")), CatchUp::Nothing);
}

fn local_and_updates(
    installed: &str,
    cx: &mut TestAppContext,
) -> (Entity<ServerClient>, Entity<Updates>) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![local.clone()], cx);
        let updates = Updates::global(cx);
        updates.update(cx, |updates, cx| {
            updates.set_installed_for_test("/Applications/agentZ.app".into(), installed);
            let subscription = updates.watch_local_server(&local, cx);
            updates._subscriptions.push(subscription);
        });
        (local, updates)
    })
}

/// Refused by its own server, newer and installed with this machine's app, the app relaunches
/// into it at once, carrying what was typed.
#[gpui::test]
async fn relaunches_when_its_server_refuses_it(cx: &mut TestAppContext) {
    let (local, updates) = local_and_updates("9.9.9", cx);
    local.update(cx, |client, cx| {
        client.set_newer_server_for_test("9.9.9", cx)
    });
    cx.run_until_parked();
    updates.read_with(cx, |updates, _| {
        assert!(updates.restarted_for_test());
        assert_eq!(updates.ready_version(), Some("9.9.9"));
        assert!(updates.carried_for_test().is_empty(), "no composer is open");
    });
}

/// Still able to talk to its server, the app offers Update's restart rather than leaving.
#[gpui::test]
async fn offers_the_restart_while_the_protocols_match(cx: &mut TestAppContext) {
    let (local, updates) = local_and_updates("9.9.9", cx);
    local.update(cx, |client, cx| {
        client.set_server_version_for_test("9.9.9");
        client.set_online_for_test(cx);
    });
    cx.run_until_parked();
    updates.read_with(cx, |updates, _| {
        assert!(!updates.restarted_for_test());
        assert_eq!(
            updates.app(),
            &AppUpdate::Ready {
                version: "9.9.9".into()
            }
        );
    });
}

/// An installed app of another version than the server's isn't relaunched into.
#[gpui::test]
async fn stays_when_the_installed_app_is_another_version(cx: &mut TestAppContext) {
    let (local, updates) = local_and_updates("0.5.0", cx);
    local.update(cx, |client, cx| {
        client.set_newer_server_for_test("9.9.9", cx)
    });
    cx.run_until_parked();
    updates.read_with(cx, |updates, _| {
        assert!(!updates.restarted_for_test());
        assert_eq!(updates.app(), &AppUpdate::None);
    });
}

/// Carried drafts are written for the next launch, read once, and each machine is given its
/// own as it connects.
#[gpui::test]
async fn carried_drafts_come_back_to_their_machines(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("temp dir");
    let draft = CarriedDraft {
        machine: MachineId::Local.slug(),
        thread: 7,
        text: "half a thought".into(),
        mentions: Vec::new(),
        machine_had: Some("half".into()),
        carried_at: carried_drafts::now(),
    };
    // Typed or sent on another device since.
    let older = CarriedDraft {
        thread: 8,
        ..draft.clone()
    };
    carried_drafts::write(folder.path(), &[draft.clone(), older.clone()]).expect("writes");
    let drafts = carried_drafts::take(folder.path());
    assert_eq!(drafts, vec![draft, older]);

    let (local, _) = local_and_updates("0.5.0", cx);
    cx.update(|cx| {
        carried_drafts::restore(drafts, folder.path().to_path_buf(), cx);
        // Its machine isn't back: a restart now carries it on.
        assert_eq!(carried_drafts::collect(cx).len(), 2);
        assert_eq!(carried_drafts::take(folder.path()).len(), 2);
        assert_eq!(
            carried_for(MachineId::Local, ThreadId(7), cx),
            Some(("half a thought".into(), Vec::new()))
        );
    });
    let threads: Vec<projects::Thread> = serde_json::from_value(serde_json::json!([
        {"id": 7, "project_id": 1, "title": "Pay", "unsent_text": "half"},
        {"id": 8, "project_id": 1, "title": "Cart", "unsent_text": "newer"},
    ]))
    .expect("threads");
    let project = serde_json::from_value(serde_json::json!({"id": 1, "path": "/tmp/demo"}))
        .expect("a project");
    local.update(cx, |client, cx| {
        client.projects().clone().update(cx, |store, cx| {
            store.set_snapshot(
                projects::ProjectsSnapshot {
                    projects: vec![project],
                    threads,
                    ..Default::default()
                },
                cx,
            )
        });
        client.set_session_loaded_for_test(cx)
    });
    cx.run_until_parked();
    let sent = local.read_with(cx, |client, _| client.sent_for_test());
    assert!(
        sent.iter().any(|request| matches!(
            request,
            Request::SetUnsentText { thread_id: ThreadId(7), text: Some(text), .. }
                if text == "half a thought"
        )),
        "{sent:?}"
    );
    assert!(
        !sent.iter().any(|request| matches!(
            request,
            Request::SetUnsentText {
                thread_id: ThreadId(8),
                ..
            }
        )),
        "the newer text stays"
    );
    cx.update(|cx| assert_eq!(carried_drafts::has_carried_for_test(cx), 0));
    assert!(
        carried_drafts::take(folder.path()).is_empty(),
        "handed over"
    );
}
