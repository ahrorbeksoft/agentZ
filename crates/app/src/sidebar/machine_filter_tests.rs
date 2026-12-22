//! The machine filter as the sidebar shows it (`design/upstream-features` topic 3 A): only the
//! shown machines' threads, everywhere the list and search look, and when it hides every
//! thread, a line saying so with Show All Machines.

use std::time::Duration;

use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

use super::Sidebar;
use super::view_tests::{settle, show, thread};
use crate::machines::{MachineId, Machines};
use crate::project_store::ProjectStore;
use crate::server_client::{ServerClient, Transport};

/// This Mac with thread 1 and Devbox with thread 2, each in a project of its own.
fn two_machines(
    cx: &mut TestAppContext,
) -> (
    Entity<Sidebar>,
    [Entity<ProjectStore>; 2],
    &mut VisualTestContext,
) {
    let stores = cx.update(|cx| {
        crate::init_for_test(cx);
        let clients = [
            (MachineId::Local, "This Mac"),
            (MachineId::Remote(1), "Devbox"),
        ]
        .map(|(machine, label)| {
            let client =
                ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            client
        });
        let stores = clients
            .clone()
            .map(|client| client.read(cx).projects().clone());
        crate::machines::init_for_test(clients.to_vec(), cx);
        crate::sidebar::init(cx);
        stores
    });
    let (sidebar, cx) = cx.add_window_view(|_, cx| Sidebar::new(cx));
    show(&stores[0], vec![thread(1, false, None)], cx);
    show(&stores[1], vec![thread(2, false, None)], cx);
    (sidebar, stores, cx)
}

fn set_shown(machine: MachineId, shown: bool, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let mut filter = Machines::thread_machine_filter(cx);
        filter.set_shown(&machine, shown);
        Machines::set_thread_machine_filter(filter, cx);
    });
    cx.run_until_parked();
    // A card the filter hides slides out, as any leaving card does.
    settle(cx);
}

fn label(cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        let machines = Machines::global(cx).read(cx);
        machines
            .hides_machines(cx)
            .then(|| machines.machine_filter_label(cx).to_string())
            .unwrap_or_default()
    })
}

#[gpui::test]
fn the_filter_lists_only_the_shown_machines_threads(cx: &mut TestAppContext) {
    let (sidebar, _, cx) = two_machines(cx);
    assert!(cx.debug_bounds("thread-card-1").is_some());
    assert!(cx.debug_bounds("thread-card-2").is_some());
    assert_eq!(label(cx), "");

    set_shown(MachineId::Remote(1), false, cx);
    assert!(cx.debug_bounds("thread-card-1").is_some());
    assert!(cx.debug_bounds("thread-card-2").is_none());
    assert_eq!(label(cx), "This Mac");
    // Search looks only there too.
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("Thread", cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("search-result-1").is_some());
    assert!(cx.debug_bounds("search-result-2").is_none());
    sidebar.update(cx, |sidebar, cx| {
        sidebar
            .search
            .update(cx, |search, cx| search.set_text("", cx))
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("machines-hidden").is_none());

    // Every thread hidden: the list says so, and Show All Machines shows them again.
    set_shown(MachineId::Local, false, cx);
    assert_eq!(label(cx), "No machines");
    assert!(cx.debug_bounds("thread-card-1").is_none());
    assert!(cx.debug_bounds("machines-hidden").is_some());
    let button = cx
        .debug_bounds("show-all-machines")
        .expect("Show All Machines is drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    settle(cx);
    assert_eq!(label(cx), "");
    assert!(cx.debug_bounds("machines-hidden").is_none());
    assert!(cx.debug_bounds("thread-card-2").is_some());
}

/// With every machine shown, an empty list says "No threads yet" as before; with the filter
/// on, the line, as t3code's, which doesn't ask whether the hidden machines have threads.
#[gpui::test]
fn the_line_is_for_an_empty_list_with_the_filter_on(cx: &mut TestAppContext) {
    let (_, stores, cx) = two_machines(cx);
    show(&stores[0], Vec::new(), cx);
    show(&stores[1], Vec::new(), cx);
    assert!(cx.debug_bounds("machines-hidden").is_none());
    set_shown(MachineId::Remote(1), false, cx);
    assert!(cx.debug_bounds("machines-hidden").is_some());
}

/// A machine that drops and is back within five seconds (`design/connections` 6 A) leaves its
/// cards as they are: they dimmed for that long, and the title bar's artifacts left it out.
#[gpui::test]
fn a_quick_drop_leaves_the_machines_cards_as_they_are(cx: &mut TestAppContext) {
    let (_, _, cx) = two_machines(cx);
    let client = cx
        .update(|_, cx| {
            Machines::global(cx)
                .read(cx)
                .client(MachineId::Remote(1), cx)
        })
        .expect("Devbox");
    client.update(cx, |client, cx| {
        let artifacts = serde_json::from_value(serde_json::json!({
            "artifacts": [{
                "id": "report",
                "title": "Report",
                "kind": "document",
                "versions": [{"published_at": 1, "bytes": 1, "files": []}],
                "thread_id": null,
                "frame_key": "key",
            }],
            "pages": null,
        }));
        client.set_artifacts_for_test(artifacts.expect("artifacts"), cx)
    });
    let artifacts =
        |cx: &mut VisualTestContext| cx.update(|_, cx| Machines::global(cx).read(cx).artifacts(cx));
    assert_eq!(artifacts(cx).len(), 1);

    client.update(cx, |client, cx| {
        client.set_transport_for_test(Transport::Network);
        client.drop_for_test(cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-card-2").is_some());
    assert!(cx.debug_bounds("thread-card-offline-2").is_none());
    assert_eq!(artifacts(cx).len(), 1);

    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-card-offline-2").is_some());
    assert!(artifacts(cx).is_empty());
}
