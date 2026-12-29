//! Settings › Machines' routes and Found, and the route mark beside a machine's name.

use std::time::Duration;

use agentz_client::bonjour::FoundServer;
use agentz_client::routes::{Route, RouteKind};
use agentz_protocol::network::ServerIdentity;
use gpui::{Entity, Render, TestAppContext, VisualTestContext};

use super::super::Section;
use super::*;
use crate::app_settings::{AppSettingsStore, MachineProfile, SavedRoute};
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
    let local = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
    let devbox = ServerClient::new_for_test(MachineId::Remote(1), "devbox1".into(), cx);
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
                    ..MachineProfile::default()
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
fn a_machine_row_names_its_route_and_opens_its_routes(cx: &mut TestAppContext) {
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

    let mut probes = devbox.update(cx, |client, _| client.probe_requests_for_test());
    let (_, cx) = open_machines(cx);
    assert!(cx.debug_bounds("machine-route-remote-1").is_some());
    // This Mac has only its socket, so no routes to open.
    assert!(cx.debug_bounds("machine-routes-button-local").is_none());
    assert!(cx.debug_bounds("machine-routes-list-1").is_none());
    let button = cx
        .debug_bounds("machine-routes-button-remote-1")
        .expect("devbox1's line ends with its routes");
    assert!(probes.try_recv().is_err());
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    // A Cloud Relay's is timed only as it's asked for: the list shows how it stands now.
    assert!(probes.try_recv().is_ok(), "each route is timed");
    assert!(cx.debug_bounds("machine-routes-list-1").is_some());
    assert!(cx.debug_bounds("machine-1-route-0").is_some());
    assert!(cx.debug_bounds("machine-1-route-1").is_some());
    assert!(cx.debug_bounds("machine-routes-foot-1").is_some());
    // It stays open until closed.
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(probes.try_recv().is_err(), "closing it asks nothing");
    assert!(cx.debug_bounds("machine-routes-list-1").is_none());
}

/// A long address truncates where the row is too narrow for it: In use and the route's state stay whole,
/// side by side, rather than drawn over each other.
#[gpui::test]
fn a_long_address_leaves_its_tags_and_state_whole(cx: &mut TestAppContext) {
    let (_, devbox) = cx.update(|cx| machines(None, cx));
    let tailscale = Route::new(
        RouteKind::Tailscale,
        "ahrorbeks-macbook-pro-with-a-very-long-name-that-fills-the-whole-row.tail7f203f.ts.net:7400",
        "ahrorbeks-macbook-pro-with-a-very-long-name-that-fills-the-whole-row.tail7f203f.ts.net",
    );
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(
            vec![FoundRoute {
                route: tailscale.clone(),
                fingerprint: "ab".repeat(32),
            }],
            Some(tailscale.clone()),
            vec![(tailscale.clone(), true, Some(Duration::from_millis(3)))],
            cx,
        )
    });
    let (_, cx) = open_machines(cx);
    let button = cx
        .debug_bounds("machine-routes-button-remote-1")
        .expect("devbox1's line ends with its routes");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let in_use = cx
        .debug_bounds("machine-1-route-0-in-use")
        .expect("the route in use says so");
    let state = cx
        .debug_bounds("machine-1-route-0-state")
        .expect("the route says how it answers");
    assert!(
        in_use.right() <= state.left(),
        "In use {in_use:?} runs into the state {state:?}"
    );
}

#[gpui::test]
fn a_route_is_held_or_switched_off_from_its_line(cx: &mut TestAppContext) {
    let (_, devbox) = cx.update(|cx| machines(None, cx));
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(
            vec![FoundRoute {
                route: this_network(),
                fingerprint: "ab".repeat(32),
            }],
            Some(this_network()),
            vec![(this_network(), true, Some(Duration::from_millis(3)))],
            cx,
        )
    });
    let (_, cx) = open_machines(cx);
    let button = cx
        .debug_bounds("machine-routes-button-remote-1")
        .expect("routes button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let profile = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| AppSettingsStore::global(cx).read(cx).settings().machines[0].clone())
    };

    // Use Only This on SSH holds the machine on it.
    let pin = cx.debug_bounds("machine-1-route-1-pin").expect("SSH's pin");
    cx.simulate_click(pin.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        profile(cx).pinned_route.map(|route| route.kind),
        Some(RouteKind::Ssh)
    );
    let pinned = devbox.read_with(cx, |client, _| {
        client
            .routes()
            .into_iter()
            .map(|status| status.is_pinned)
            .collect::<Vec<_>>()
    });
    assert_eq!(pinned, [false, true]);
    // A pin is the machine's own: its list says so, and Reset follows every machine again.
    assert!(devbox.read_with(cx, |client, _| client.has_own_route_order()));

    // Switching this network off keeps it listed, off.
    let switch = cx
        .debug_bounds("machine-1-route-0-switch")
        .expect("this network's switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        profile(cx)
            .routes_off
            .iter()
            .map(|route| route.kind)
            .collect::<Vec<_>>(),
        [RouteKind::ThisNetwork]
    );
    let off = devbox.read_with(cx, |client, _| {
        client
            .routes()
            .into_iter()
            .map(|status| status.is_off)
            .collect::<Vec<_>>()
    });
    assert_eq!(off, [true, false]);
}

fn tailscale() -> Route {
    Route::new(
        RouteKind::Tailscale,
        "mac.tail7f203f.ts.net",
        "mac.tail7f203f.ts.net",
    )
}

fn relay() -> Route {
    Route::new(
        RouteKind::Relay,
        "t-0123456789ab.1lc.uz",
        "t-0123456789ab.1lc.uz",
    )
}

/// devbox1 on the relay, with Tailscale switched off, as the browser had it.
fn on_the_relay_with_tailscale_off(cx: &mut TestAppContext) -> Entity<ServerClient> {
    let (_, devbox) = cx.update(|cx| machines(Some("devbox-id"), cx));
    cx.update(|cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    let profile = &mut settings.machines[0];
                    profile.addresses = vec![tailscale().address, relay().address];
                    profile.routes_off = vec![SavedRoute::of(&tailscale())];
                },
                cx,
            )
        })
    });
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(
            Vec::new(),
            Some(relay()),
            vec![(relay(), true, Some(Duration::from_millis(80)))],
            cx,
        );
        client.set_last_route_for_test(&relay());
    });
    devbox
}

/// One click on a route's switch takes effect: the route is on, the connection is asked to
/// try the routes above the relay now (where it moves up to Tailscale), and the next attempt
/// follows the order rather than the relay last used.
#[gpui::test]
fn a_route_switched_on_takes_effect_at_the_first_click(cx: &mut TestAppContext) {
    let devbox = on_the_relay_with_tailscale_off(cx);
    let mut probe_requests = devbox.update(cx, |client, _| client.probe_requests_for_test());
    let (_, cx) = open_machines(cx);
    let button = cx
        .debug_bounds("machine-routes-button-remote-1")
        .expect("routes button");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let off = |cx: &mut VisualTestContext| {
        devbox.read_with(cx, |client, _| {
            client
                .routes()
                .into_iter()
                .map(|status| (status.route.kind, status.is_off))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        off(cx),
        [
            (RouteKind::Tailscale, true),
            (RouteKind::Relay, false),
            (RouteKind::Ssh, false),
        ]
    );

    let switch = cx
        .debug_bounds("machine-1-route-0-switch")
        .expect("Tailscale's switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(off(cx).iter().all(|(_, off)| !off));
    assert_eq!(
        probe_requests.try_recv().ok(),
        Some(false),
        "the routes above the one in use are tried at once"
    );
    let next = devbox.update(cx, |client, _| client.next_attempt_for_test());
    assert_eq!(
        next,
        (
            vec![RouteKind::Tailscale, RouteKind::Relay, RouteKind::Ssh],
            None
        )
    );
    // What the move-up finds shows in Tailscale's line.
    devbox.update(cx, |client, cx| {
        client.set_routes_for_test(
            Vec::new(),
            Some(relay()),
            vec![(tailscale(), true, Some(Duration::from_millis(12)))],
            cx,
        )
    });
    let tailscale_line = devbox.read_with(cx, |client, _| client.routes().remove(0));
    assert_eq!(tailscale_line.round_trip, Some(Duration::from_millis(12)));

    // Switched off again with one click, the relay in use stays; Tailscale isn't tried.
    let switch = cx
        .debug_bounds("machine-1-route-0-switch")
        .expect("Tailscale's switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(off(cx)[0], (RouteKind::Tailscale, true));
    assert_eq!(probe_requests.try_recv().ok(), Some(false));
}

/// Offline, a route switched on is tried at once, not after the backoff.
#[gpui::test]
fn a_route_switched_on_while_offline_is_tried_at_once(cx: &mut TestAppContext) {
    let devbox = on_the_relay_with_tailscale_off(cx);
    let mut retried = devbox.update(cx, |client, cx| {
        client.set_status_for_test(crate::server_client::MachineStatus::Connecting, cx);
        client.retry_requests_for_test()
    });
    cx.update(|cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.machines[0].routes_off.clear(), cx)
        })
    });
    cx.run_until_parked();
    assert!(retried.try_recv().ok().flatten().is_some());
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

/// On a phone the buttons leave a machine's route no room beside them, so it has the row's
/// width under them, and a longer one wraps.
#[gpui::test]
fn a_route_is_whole_on_a_phone(cx: &mut TestAppContext) {
    let (_, devbox) = cx.update(|cx| machines(None, cx));
    let use_route = |host: &str, cx: &mut VisualTestContext| {
        let route = Route::new(RouteKind::Tailscale, &format!("{host}:7400"), host);
        devbox.update(cx, |client, cx| {
            client.set_routes_for_test(
                vec![FoundRoute {
                    route: route.clone(),
                    fingerprint: "ab".repeat(32),
                }],
                Some(route.clone()),
                vec![(route, true, Some(Duration::from_millis(3)))],
                cx,
            )
        });
        cx.run_until_parked();
        cx.debug_bounds("machine-route-remote-1")
            .expect("the route")
    };
    let (page, cx) = open_machines(cx);
    cx.simulate_resize(gpui::size(px(390.), px(1200.)));
    page.update(cx, |page, cx| {
        page.mobile_detail_open = true;
        cx.notify();
    });
    let one_line = use_route("devbox1.tail7f203f.ts.net", cx);
    let row = cx
        .debug_bounds("machine-row-remote-1")
        .expect("the machine's row");
    assert!(one_line.top() >= row.bottom(), "{one_line:?} under {row:?}");
    let long = use_route(
        "a-computer-with-a-name-longer-than-any-phone-is-wide.tail7f203f.ts.net",
        cx,
    );
    assert!(long.size.height > one_line.size.height * 1.5, "{long:?}");
    assert!(long.right() <= row.right(), "{long:?} in {row:?}");

    // Why it can't connect wraps too.
    devbox.update(cx, |client, cx| {
        client.set_offline_for_test(
            "running ssh: a reason that takes a good many more words than a phone's line has",
            cx,
        )
    });
    cx.run_until_parked();
    let status = cx
        .debug_bounds("machine-status-remote-1")
        .expect("the status");
    assert!(status.right() <= row.right(), "{status:?} in {row:?}");
    assert!(status.size.height > px(30.), "more than a line: {status:?}");
}
