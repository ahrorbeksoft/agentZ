//! Settings › Machines' routes and Found, and the route mark beside a machine's name.

use std::time::Duration;

use agentz_client::bonjour::FoundServer;
use agentz_client::routes::{Route, RouteKind};
use agentz_protocol::network::ServerIdentity;
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{Entity, Render, TestAppContext, VisualTestContext};

use super::super::Section;
use super::*;
use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::discovery::Discovery;
use crate::machines::Machines;
use crate::project_copies::{CopyRow, render_copy_row};
use crate::server_client::{FoundRoute, Transport};

fn this_network() -> Route {
    Route::new(RouteKind::ThisNetwork, "192.168.1.40:7400", "192.168.1.40")
}

fn ssh() -> Route {
    Route::new(RouteKind::Ssh, "root@devbox1", "root@devbox1")
}

fn server(machine_id: &str, name: &str, host: &str) -> FoundServer {
    FoundServer {
        identity: ServerIdentity {
            machine_id: machine_id.into(),
            name: name.into(),
            version: "0.6.0".into(),
        },
        fingerprint: "ab".repeat(32),
        host: host.into(),
        port: 7400,
    }
}

/// This Mac and devbox1, added over SSH with the given id, connected.
fn machines(devbox_id: Option<&str>, cx: &mut App) -> (Entity<ServerClient>, Entity<ServerClient>) {
    crate::init_for_test(cx);
    let local = ServerClient::new_for_test(
        MachineId::Local,
        "This Mac".into(),
        SpacesSnapshot::default(),
        cx,
    );
    let devbox = ServerClient::new_for_test(
        MachineId::Remote(1),
        "devbox1".into(),
        SpacesSnapshot::default(),
        cx,
    );
    for client in [&local, &devbox] {
        client.update(cx, |client, cx| client.set_online_for_test(cx));
    }
    devbox.update(cx, |client, _| {
        client.set_transport_for_test(Transport::Ssh("root@devbox1".into()));
        // As its server's welcome would tell it.
        client.set_machine_id(devbox_id.map(Into::into));
    });
    crate::machines::init_for_test(vec![local.clone(), devbox.clone()], cx);
    AppSettingsStore::global(cx).update(cx, |store, cx| {
        store.update(
            |settings| {
                settings.machines = vec![MachineProfile {
                    id: 1,
                    label: "devbox1".into(),
                    target: "root@devbox1".into(),
                    enabled: true,
                    machine_id: devbox_id.map(Into::into),
                    addresses: Vec::new(),
                }]
            },
            cx,
        )
    });
    (local, devbox)
}

fn open_machines(cx: &mut TestAppContext) -> (Entity<SettingsPage>, &mut VisualTestContext) {
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(1200.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Machines, window, cx)
    });
    cx.run_until_parked();
    (page, cx)
}

#[gpui::test]
fn a_machine_row_names_its_route_and_lists_every_route_on_hover(cx: &mut TestAppContext) {
    let (_, devbox) = cx.update(|cx| machines(None, cx));
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(
            vec![FoundRoute {
                route: this_network(),
                fingerprint: "ab".repeat(32),
            }],
            Some(this_network()),
            vec![
                (this_network(), true, Some(Duration::from_millis(3))),
                (ssh(), false, None),
            ],
            cx,
        )
    });
    let routes = devbox.read_with(cx, |client, _| client.routes());
    // Tried in order: this network before SSH.
    assert_eq!(
        routes
            .iter()
            .map(|status| (status.route.kind, status.in_use, status.answers))
            .collect::<Vec<_>>(),
        [
            (RouteKind::ThisNetwork, true, Some(true)),
            (RouteKind::Ssh, false, Some(false)),
        ]
    );
    assert_eq!(
        shown_route(&routes).map(|status| status.route.kind),
        Some(RouteKind::ThisNetwork)
    );
    assert_eq!(round_trip_text(Duration::from_millis(3)), "3 ms");
    assert_eq!(round_trip_text(Duration::from_micros(300)), "<1 ms");

    let (_, cx) = open_machines(cx);
    let line = cx
        .debug_bounds("machine-route-remote-1")
        .expect("devbox1's line names its route");
    // This Mac has only its socket, so nothing to hover.
    assert!(cx.debug_bounds("machine-route-local").is_none());
    assert!(cx.debug_bounds("machine-routes").is_none());
    cx.simulate_mouse_move(line.center(), None, gpui::Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("machine-routes").is_some(),
        "hovering lists every route"
    );
}

#[gpui::test]
fn found_lists_servers_not_added_and_joins_known_ones_to_their_machine(cx: &mut TestAppContext) {
    let (_, devbox) = cx.update(|cx| {
        Discovery::init_for_test(
            vec![
                server("m-devbox", "devbox1", "192.168.1.40"),
                server("m-studio", "studio", "192.168.1.52"),
            ],
            Vec::new(),
            cx,
        );
        machines(Some("m-devbox"), cx)
    });
    cx.run_until_parked();
    // devbox1 is added: its server found on this network becomes a route of it.
    let kinds = devbox.read_with(cx, |client, _| {
        client
            .routes()
            .into_iter()
            .map(|status| (status.route.kind, status.route.address))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        kinds,
        [
            (RouteKind::ThisNetwork, "192.168.1.40:7400".to_string()),
            (RouteKind::Ssh, "root@devbox1".to_string()),
        ]
    );
    let found = cx.update(|cx| Machines::global(cx).read(cx).found().to_vec());
    assert_eq!(
        found
            .iter()
            .map(|machine| machine.name())
            .collect::<Vec<_>>(),
        ["studio"]
    );

    let (page, cx) = open_machines(cx);
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&page, move |_, event: &SettingsPageEvent, _| {
            if let SettingsPageEvent::PairMachine(found) = event {
                events.borrow_mut().push(found.identity.machine_id.clone());
            }
        })
        .detach();
    });
    assert!(cx.debug_bounds("machines-found").is_some());
    assert!(cx.debug_bounds("machines-found-0").is_some());
    assert!(cx.debug_bounds("machines-found-1").is_none());
    let add = cx
        .debug_bounds("machines-found-add-0")
        .expect("Found has Add");
    cx.simulate_click(add.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(events.borrow().as_slice(), ["m-studio".to_string()]);
}

/// One row of New Thread's machine picker.
struct CopyRowView(CopyRow);

impl Render for CopyRowView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().w(px(300.)).child(render_copy_row(&self.0, None, cx))
    }
}

#[gpui::test]
fn the_route_mark_follows_the_route_in_use(cx: &mut TestAppContext) {
    let (_, devbox) = cx.update(|cx| machines(None, cx));
    let mark = |machine, cx: &mut TestAppContext| {
        cx.update(|cx| Machines::global(cx).read(cx).route_mark(machine, cx))
    };
    // This Mac has none; a machine has its route's.
    assert_eq!(mark(MachineId::Local, cx), None);
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(Vec::new(), Some(ssh()), Vec::new(), cx)
    });
    assert_eq!(mark(MachineId::Remote(1), cx), Some(IconName::Terminal));
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(
            vec![FoundRoute {
                route: this_network(),
                fingerprint: "ab".repeat(32),
            }],
            Some(this_network()),
            Vec::new(),
            cx,
        )
    });
    assert_eq!(mark(MachineId::Remote(1), cx), Some(IconName::Wifi));
    let tailnet = Route::new(RouteKind::Tailscale, "100.101.7.12:7400", "100.101.7.12");
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(Vec::new(), Some(tailnet), Vec::new(), cx)
    });
    assert_eq!(mark(MachineId::Remote(1), cx), Some(IconName::Network));

    let row = |machine: &str, route_mark| CopyRow {
        machine_icon: IconName::Server,
        machine: machine.to_string().into(),
        route_mark,
        folder: SharedString::default(),
        status: None,
        unusable: None,
        uses_agent: None,
        is_current: false,
    };
    let (_, cx) = cx.add_window_view(|_, _| CopyRowView(row("devbox1", Some(IconName::Network))));
    cx.run_until_parked();
    assert!(cx.debug_bounds("route-mark-devbox1").is_some());
    let (_, cx) = cx.add_window_view(|_, _| CopyRowView(row("This Mac", None)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("route-mark-This Mac").is_none());
}
