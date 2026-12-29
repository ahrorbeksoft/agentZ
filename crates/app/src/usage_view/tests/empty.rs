//! The Limits page with no limits to show: which message, and what its button asks for.

use std::rc::Rc;

use gpui::{KeyUpEvent, Keystroke};

use super::*;

/// A machine's agents and accounts, and whether it's connected.
struct Machine {
    id: MachineId,
    agents: Vec<AgentListing>,
    accounts: Vec<Account>,
    is_online: bool,
}

impl Machine {
    fn new(id: MachineId, agents: Vec<AgentListing>) -> Self {
        Self {
            id,
            agents,
            accounts: Vec::new(),
            is_online: true,
        }
    }
}

/// What the sheet asked the shell for.
type Asked = Rc<RefCell<Vec<(&'static str, MachineId, Option<AgentId>)>>>;

fn sheet(
    machines: Vec<Machine>,
    cx: &mut TestAppContext,
) -> (Entity<UsageView>, Asked, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let clients = machines
            .into_iter()
            .map(|machine| {
                let client = ServerClient::new_for_test(machine.id, "Machine".into(), cx);
                let registry = client.read(cx).registry().clone();
                registry.update(cx, |registry, cx| {
                    registry.set_snapshot(
                        RegistrySnapshot {
                            agents: machine.agents,
                            is_fetching: false,
                            fetch_error: None,
                        },
                        cx,
                    )
                });
                client.update(cx, |client, cx| {
                    let accounts = AgentAccounts {
                        last_id: machine.accounts.len() as u64,
                        accounts: machine.accounts,
                        ..AgentAccounts::default()
                    };
                    client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx);
                    if machine.is_online {
                        client.set_session_loaded_for_test(cx);
                    }
                });
                client
            })
            .collect();
        crate::machines::init_for_test(clients, cx);
    });
    let (view, cx) = cx.add_window_view(|_, cx| UsageView::new(cx));
    cx.simulate_resize(gpui::size(px(980.), px(700.)));
    let asked = Asked::default();
    cx.update(|window, cx| {
        let asked = asked.clone();
        cx.subscribe(&view, move |_, event, _| match event {
            UsageViewEvent::InstallAgent { machine } => {
                asked.borrow_mut().push(("install", *machine, None))
            }
            UsageViewEvent::AddAccount { machine, agent_id } => {
                asked
                    .borrow_mut()
                    .push(("add account", *machine, agent_id.clone()))
            }
            _ => {}
        })
        .detach();
        window.focus(&view.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    (view, asked, cx)
}

fn agent(id: &str, reads_usage: bool) -> AgentListing {
    let mut listing = mock_listing();
    listing.metadata.id = AgentId::new(id);
    if let Some(support) = &mut listing.accounts {
        support.reads_usage = reads_usage;
    }
    listing
}

const NO_LIMITS: &str = "empty-page-title-No limits to show yet";

/// With no agent installed, the page's middle offers the registry.
#[gpui::test]
fn no_agents_offers_to_install_one(cx: &mut TestAppContext) {
    let mut not_installed = mock_listing();
    not_installed.install_state = InstallState::NotInstalled;
    let machine = Machine::new(MachineId::Local, vec![not_installed]);
    let (_, asked, cx) = sheet(vec![machine], cx);
    assert!(cx.debug_bounds("empty-page-title-No agents yet").is_some());
    let page = bounds(cx, "empty-page");
    let message = bounds(cx, "empty-page-message");
    assert!((message.center().x - page.center().x).abs() < px(1.));
    assert!((message.center().y - page.center().y).abs() < px(1.));
    assert_eq!(message.size.width, px(440.));

    let button = bounds(cx, "usage-install-agent");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    // Once, though the button sits in what takes the keys for it.
    assert_eq!(*asked.borrow(), [("install", MachineId::Local, None)]);
}

/// With one agent that can report limits, Add Account… is for it, on the machine that has it;
/// with several it's for Settings to pick. Tab goes to the button and Enter presses it.
#[gpui::test]
fn no_limits_offers_an_account(cx: &mut TestAppContext) {
    let machines = vec![
        Machine::new(MachineId::Local, vec![agent("plain", false)]),
        Machine::new(MachineId::Remote(1), vec![agent("mock", true)]),
    ];
    let (_, asked, cx) = sheet(machines, cx);
    assert!(cx.debug_bounds(NO_LIMITS).is_some());
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("enter");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").expect("a key"),
    });
    cx.run_until_parked();
    let mock = AgentId::new("mock");
    assert_eq!(
        *asked.borrow(),
        [("add account", MachineId::Remote(1), Some(mock))]
    );

    let registry = cx.update(|_, cx| {
        let client = Machines::global(cx).read(cx).client(MachineId::Local, cx);
        client.expect("This Mac").read(cx).registry().clone()
    });
    registry.update(cx, |registry, cx| {
        registry.set_snapshot(
            RegistrySnapshot {
                agents: vec![agent("other", true)],
                is_fetching: false,
                fetch_error: None,
            },
            cx,
        )
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let button = bounds(cx, "usage-add-account");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        asked.borrow().last(),
        Some(&("add account", MachineId::Local, None))
    );
}

/// While a machine connects there may be limits yet, so only the line under the header shows.
#[gpui::test]
fn a_machine_still_connecting_shows_only_its_line(cx: &mut TestAppContext) {
    let mut connecting = Machine::new(MachineId::Remote(1), Vec::new());
    connecting.is_online = false;
    let machines = vec![Machine::new(MachineId::Local, Vec::new()), connecting];
    let (_, _, cx) = sheet(machines, cx);
    assert!(cx.debug_bounds("usage-status").is_some());
    assert!(cx.debug_bounds("empty-page").is_none());
}

/// The machines with limits left out in the menu: it says so, with no button, and ticking one
/// again brings its limits back.
#[gpui::test]
fn machines_left_out_with_limits_are_told(cx: &mut TestAppContext) {
    let mut devbox = Machine::new(MachineId::Remote(1), vec![mock_listing()]);
    devbox.accounts = vec![account(
        1,
        None,
        "kim@example.com",
        30.,
        Duration::from_secs(60),
    )];
    let machines = vec![Machine::new(MachineId::Local, vec![mock_listing()]), devbox];
    let (_, _, cx) = sheet(machines, cx);
    assert!(cx.debug_bounds("empty-page").is_none());
    let tick = |shown: bool, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let mut machines = machine_filter(cx);
            machines.set_shown(&MachineId::Remote(1), shown);
            sheet_header::set_machine_filter(machines, cx);
        });
        cx.run_until_parked();
    };
    tick(false, cx);
    assert!(
        cx.debug_bounds("empty-page-words-The machines you picked have none.")
            .is_some()
    );
    assert!(cx.debug_bounds("usage-add-account").is_none());
    tick(true, cx);
    assert!(cx.debug_bounds("empty-page").is_none());
    assert!(cx.debug_bounds("usage-mock-remote-1-1").is_some());
}

/// The message goes while its button has the keys: the sheet takes them, so Escape still
/// closes it.
#[gpui::test]
fn the_keys_come_back_as_the_button_goes(cx: &mut TestAppContext) {
    let machines = vec![Machine::new(MachineId::Local, vec![mock_listing()])];
    let (view, _, cx) = sheet(machines, cx);
    cx.simulate_keystrokes("tab");
    view.update_in(cx, |view, window, _| {
        assert!(view.button_focus.is_focused(window));
    });
    cx.update(|_, cx| {
        let mut machines = machine_filter(cx);
        machines.set_shown(&MachineId::Local, false);
        sheet_header::set_machine_filter(machines, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-add-account").is_none());
    view.update_in(cx, |view, window, _| {
        assert!(view.focus_handle.is_focused(window));
    });
}
