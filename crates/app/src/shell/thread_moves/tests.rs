//! Tests of moving a thread from the shell: where it's offered, the dialog's machines and
//! words, and the thread as it goes.

use agentz_protocol::thread_move::{
    AskedMove, MoveCheck, MoveRequest, MoveResponse, MoveState, StopsHere,
};
use agentz_protocol::{Request, Response};
use gpui::{Entity, Modifiers, MouseButton, Pixels, TestAppContext, VisualTestContext, px, size};
use projects::{ProjectsSnapshot, Thread, ThreadId, TurnFailure};

use super::*;
use crate::machines::Machines;
use crate::machines::thread_moves::test_support::{
    MOVED, answer_moves, asked, change, install, machine, moved_from, moving, snapshot, thread,
};
use crate::project_store::ThreadStatus;
use crate::server_client::{MachineStatus, ServerClient};

const DEVBOX: MachineId = MachineId::Remote(1);
const VPS: MachineId = MachineId::Remote(2);
const HERE: ThreadKey = ThreadKey {
    machine: MachineId::Local,
    thread: ThreadId(5),
};

/// The shell with three machines.
struct OpenShell<'a> {
    shell: Entity<Shell>,
    /// Has thread 5, and thread 6 beside it.
    mac: Entity<ServerClient>,
    /// Has the project.
    devbox: Entity<ServerClient>,
    /// Hasn't.
    vps: Entity<ServerClient>,
    cx: &'a mut VisualTestContext,
}

fn beside() -> Thread {
    let mut thread = thread(6);
    thread.title = "Another".into();
    thread
}

fn open<'a>(width: f32, cx: &'a mut TestAppContext) -> OpenShell<'a> {
    let [mac, devbox, vps] = cx.update(|cx| {
        crate::init_for_test(cx);
        let mac = machine(
            MachineId::Local,
            "mac",
            snapshot("/mac/shop", vec![thread(5), beside()]),
            cx,
        );
        let devbox = machine(DEVBOX, "devbox", snapshot("/srv/shop", vec![]), cx);
        let vps = machine(VPS, "vps", ProjectsSnapshot::default(), cx);
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone(), vps.clone()], cx);
        crate::sidebar::init(cx);
        crate::new_thread_modal::init(cx);
        crate::move_thread_dialog::init(cx);
        crate::form_fields::init(cx);
        [mac, devbox, vps]
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(width), px(844.)));
    let mut window = OpenShell {
        shell,
        mac,
        devbox,
        vps,
        cx,
    };
    for client in window.clients() {
        answer_moves(&client, MoveCheck::default(), |_| false, window.cx);
    }
    window.show(HERE);
    window
}

impl OpenShell<'_> {
    fn clients(&self) -> [Entity<ServerClient>; 3] {
        [self.mac.clone(), self.devbox.clone(), self.vps.clone()]
    }

    fn show(&mut self, key: ThreadKey) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.open_thread(key, window, cx)
        });
        self.cx.run_until_parked();
    }

    fn open_dialog(&mut self, to: Option<MachineId>) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.open_move_dialog(HERE, to, window, cx)
        });
        self.cx.run_until_parked();
    }

    fn shows(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn picked(&mut self) -> Pixels {
        self.cx
            .debug_bounds("move-machine-picked")
            .expect("a machine is picked")
            .center()
            .y
    }

    fn row(&mut self, selector: &'static str) -> Pixels {
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .center()
            .y
    }

    fn status(&mut self) -> Option<ThreadStatus> {
        self.mac.read_with(self.cx, |client, cx| {
            client.projects().read(cx).thread_status(HERE.thread)
        })
    }

    /// The button's words, whether it can be pressed, and what's said over it.
    fn dialog(&mut self) -> (String, bool, Option<String>) {
        let overlay = self
            .shell
            .read_with(self.cx, |shell, _| {
                shell.overlay.as_ref().map(|overlay| overlay.view.clone())
            })
            .expect("the dialog");
        let dialog = overlay
            .downcast::<MoveThreadDialog>()
            .expect("the move dialog");
        let form = dialog.read_with(self.cx, |dialog, _| dialog.form_for_test());
        form.read_with(self.cx, |form, cx| {
            (
                form.confirm_label(cx).to_string(),
                form.can_move(cx),
                form.reason(cx).map(|reason| reason.to_string()),
            )
        })
    }

    fn set_status(&mut self, client: &Entity<ServerClient>, status: MachineStatus) {
        client.update(self.cx, |client, cx| client.set_status_for_test(status, cx));
        self.cx.run_until_parked();
    }

    fn received(&self, client: &Entity<ServerClient>) -> Option<MoveRequest> {
        asked(client, self.cx)
            .into_iter()
            .find(|request| matches!(request, MoveRequest::Receive { .. }))
    }
}

/// The card's menu, the header's and the details' row offer it for a thread that can go, dimmed
/// while its agent works, and not at all without another machine.
#[gpui::test]
fn its_offered_where_a_thread_can_go(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    let offers = |window: &mut OpenShell| {
        window
            .cx
            .update(|_, cx| Machines::global(cx).read(cx).offers_move(HERE, cx))
    };
    assert_eq!(offers(&mut window), Some(true));
    let card = window.cx.debug_bounds("thread-card-5").expect("its card");
    let (at, right) = (card.center(), MouseButton::Right);
    window.cx.simulate_mouse_down(at, right, Modifiers::none());
    window.cx.simulate_mouse_up(at, right, Modifiers::none());
    window.cx.run_until_parked();
    window.click("MENU_ITEM-Move to Another Machine…");
    assert!(window.shows("move-thread-dialog"));
    window.keys("escape");
    assert!(!window.shows("move-thread-dialog"));

    // While it works, and while a subthread of it does.
    let mac = window.mac.clone();
    let projects = mac.read_with(window.cx, |client, _| client.projects().clone());
    projects.update(window.cx, |store, cx| {
        let working = ProjectsSnapshot {
            working_threads: vec![HERE.thread],
            ..store.snapshot()
        };
        store.set_snapshot(working, cx)
    });
    window.cx.run_until_parked();
    assert_eq!(offers(&mut window), Some(false));
    projects.update(window.cx, |store, cx| {
        let idle = ProjectsSnapshot {
            working_threads: Vec::new(),
            ..store.snapshot()
        };
        store.set_snapshot(idle, cx)
    });
    window.cx.run_until_parked();

    // Threads that don't go: archived, a draft, a terminal's, one in no project.
    type Change = fn(&mut Thread);
    let changes: [Change; 4] = [
        |changed| changed.archived_at = Some(std::time::SystemTime::UNIX_EPOCH),
        |changed| changed.is_draft = true,
        |changed| changed.project_id = projects::ProjectId::WORKSPACES,
        |changed| {
            changed.moving_to = moving(
                thread(5),
                1,
                "devbox",
                MoveState::Moved { thread_id: MOVED },
            )
            .moving_to
        },
    ];
    for unfit in changes {
        let mut changed = thread(5);
        unfit(&mut changed);
        change(&mac, vec![changed, beside()], window.cx);
        assert_eq!(offers(&mut window), None);
    }
    change(&mac, vec![thread(5), beside()], window.cx);
    assert_eq!(offers(&mut window), Some(true));

    // A second entry for the same machine isn't another one.
    let again = window.cx.update(|_, cx| {
        let again = machine(DEVBOX, "mac", ProjectsSnapshot::default(), cx);
        Machines::global(cx).update(cx, |machines, cx| {
            machines.set_clients_for_test(vec![mac.clone(), again.clone()], cx)
        });
        again
    });
    assert_eq!(offers(&mut window), None);
    drop(again);
}

/// The machine that has the project is picked as the dialog opens; the arrows pick among those
/// that can take it, and each says what's in the way.
#[gpui::test]
fn the_dialog_lists_the_machines(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    window.open_dialog(None);
    assert_eq!(window.dialog(), ("Move to devbox".into(), true, None));
    assert_eq!(window.picked(), window.row("move-machine-devbox"));
    assert!(!window.shows("move-machine-mac"));
    assert!(!window.shows("move-clone-folder"));
    assert!(window.shows("move-stays"));
    assert!(!window.shows("move-stops"));

    window.keys("down");
    assert_eq!(window.picked(), window.row("move-machine-vps"));
    assert_eq!(window.dialog(), ("Clone and Move".into(), true, None));
    assert!(window.shows("move-clone-folder"));
    window.keys("down");
    assert_eq!(window.picked(), window.row("move-machine-devbox"));

    // One that goes stays picked, its button gray until it's back, and is passed over.
    let devbox = window.devbox.clone();
    window.set_status(&devbox, MachineStatus::Reconnecting("no route".into()));
    assert_eq!(
        window.dialog(),
        (
            "Move to devbox".into(),
            false,
            Some("devbox is offline. Wait for it, or pick another.".into())
        )
    );
    window.keys("enter");
    assert!(window.shows("move-thread-dialog"));
    window.set_status(
        &devbox,
        MachineStatus::NeedsUpdate {
            server_version: "0.7.0".into(),
        },
    );
    assert!(!window.dialog().1);
    window.keys("up");
    assert_eq!(window.picked(), window.row("move-machine-vps"));
    window.keys("up");
    assert_eq!(window.picked(), window.row("move-machine-vps"));

    // Its own agent, where the thread's isn't.
    devbox.update(window.cx, |client, cx| {
        client.set_session_loaded_for_test(cx)
    });
    window
        .cx
        .update(|_, cx| install(&devbox, "other", "Other", cx));
    window.click("move-machine-devbox");
    window.keys("enter");
    assert!(!window.shows("move-thread-dialog"));
    assert!(matches!(
        window.received(&devbox),
        Some(MoveRequest::Receive { agent_id, .. }) if &*agent_id.0 == "other"
    ));
}

/// What stays and what stops comes from the thread's machine, as does why it can't go. Escape
/// and Cancel leave it alone.
#[gpui::test]
fn the_dialog_says_what_stays_and_stops(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    let mac = window.mac.clone();
    let check = MoveCheck {
        stays: vec!["1 stash".into()],
        stops: vec![StopsHere {
            name: "pnpm dev".into(),
            in_terminal: true,
        }],
        ..MoveCheck::default()
    };
    answer_moves(&mac, check, |_| false, window.cx);
    window.open_dialog(None);
    assert!(window.shows("move-stops"));
    // From the machines to Cancel, past nothing else.
    window.keys("tab");
    crate::form_fields::press_focused(window.cx);
    assert!(!window.shows("move-thread-dialog"));

    let refused = MoveCheck {
        refusal: Some("A merge is in progress in its folder.".into()),
        ..MoveCheck::default()
    };
    answer_moves(&mac, refused, |_| false, window.cx);
    window.open_dialog(Some(DEVBOX));
    assert_eq!(
        window.dialog(),
        (
            "Move to devbox".into(),
            false,
            Some("A merge is in progress in its folder.".into())
        )
    );
    window.keys("enter escape");
    assert!(!window.shows("move-thread-dialog"));
    assert!(window.received(&window.devbox.clone()).is_none());
}

/// Tab goes to the folder it's cloned to, where what's typed is kept while another machine is
/// looked at.
#[gpui::test]
fn the_folder_to_clone_to_is_the_users(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    let vps = window.vps.clone();
    window.open_dialog(Some(VPS));
    window.keys("tab");
    window.cx.simulate_input("-2");
    window.keys("shift-tab down");
    assert_eq!(window.picked(), window.row("move-machine-devbox"));
    window.keys("down tab enter");
    let cloned = vps.read_with(window.cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .find_map(|request| match request {
                Request::CloneProject { path, .. } => Some(path),
                _ => None,
            })
    });
    assert_eq!(cloned, Some("~/projects/storefront-2".into()));
}

/// The bar says how far it is, and Cancel gives the thread back until the other machine was
/// asked to take it.
#[gpui::test]
fn the_bar_says_how_far_it_is(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    let devbox = window.devbox.clone();
    type Held = fn(&MoveRequest) -> bool;
    let steps: [(Held, &'static str); 2] = [
        (
            |request| matches!(request, MoveRequest::Receive { .. }),
            "Moving to devbox · Packing",
        ),
        (
            |request| matches!(request, MoveRequest::WritePart { .. }),
            "Moving to devbox · Sending 0 of 3 MB",
        ),
    ];
    for (held, words) in steps {
        answer_moves(&devbox, MoveCheck::default(), held, window.cx);
        window.open_dialog(None);
        window.keys("enter");
        assert!(window.shows(words), "{words}");
        assert_eq!(window.status(), Some(ThreadStatus::Moving));
        window.click("move-cancel");
        assert!(!window.shows("move-bar"));
        assert!(!window.shows("move-failed"));
        assert_eq!(window.status(), None);
        assert!(matches!(
            asked(&window.mac, window.cx).last(),
            Some(MoveRequest::Release {
                why: agentz_protocol::thread_move::Release::Cancelled,
                ..
            })
        ));
        assert!(matches!(
            asked(&devbox, window.cx).last(),
            Some(MoveRequest::Drop { .. })
        ));
    }

    answer_moves(
        &devbox,
        MoveCheck::default(),
        |request| matches!(request, MoveRequest::Import { .. }),
        window.cx,
    );
    window.open_dialog(None);
    window.keys("enter");
    assert!(window.shows("Moving to devbox · Setting it up there"));
    assert!(!window.shows("move-cancel"));
}

/// Once it's there, the thread is shown there if it still was on screen, and what the user
/// opened meanwhile stays otherwise. What's typed goes along.
#[gpui::test]
fn it_opens_there_when_it_was_on_screen(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    let (mac, devbox) = (window.mac.clone(), window.devbox.clone());
    let active = |window: &mut OpenShell| {
        window
            .shell
            .read_with(window.cx, |shell, _| shell.active_thread)
    };
    window
        .shell
        .update_in(window.cx, |shell, window, cx| shell.focus_main(window, cx));
    window.cx.simulate_input("Then deploy");
    window.open_dialog(None);
    window.keys("enter");
    let there = ThreadKey {
        machine: DEVBOX,
        thread: MOVED,
    };
    // It isn't there to open before that machine's list has it.
    assert_eq!(active(&mut window), Some(HERE));
    let came = moved_from(thread(MOVED.0), 1, "mac", 5);
    change(&devbox, vec![came], window.cx);
    assert_eq!(active(&mut window), Some(there));
    let sent = mac.read_with(window.cx, |client, _| client.sent_for_test());
    let saved = sent
        .iter()
        .position(|request| {
            matches!(request, Request::SetUnsentText { text: Some(text), .. } if text == "Then deploy")
        })
        .expect("the words are saved");
    let packed = sent
        .iter()
        .position(|request| matches!(request, Request::MoveThread(MoveRequest::Pack { .. })))
        .expect("it's packed");
    assert!(saved < packed);

    // Another is opened while the next one goes.
    change(&devbox, vec![], window.cx);
    window.show(HERE);
    window.open_dialog(None);
    window.keys("enter");
    let beside = ThreadKey {
        thread: ThreadId(6),
        ..HERE
    };
    window.show(beside);
    let came = moved_from(thread(MOVED.0), 1, "mac", 5);
    change(&devbox, vec![came], window.cx);
    assert_eq!(active(&mut window), Some(beside));
}

/// A move that fails before the thread's machine heard of it says why in the thread and in the
/// list, Try Again asks once more, and the next message ends it. A cloned project stays.
#[gpui::test]
fn a_move_that_cant_start_says_why(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    let vps = window.vps.clone();
    answer_moves(
        &window.mac.clone(),
        MoveCheck::default(),
        |_| false,
        window.cx,
    );
    window.open_dialog(Some(VPS));
    // Its disk filled up, or its connection dropped, right after the clone.
    vps.update(window.cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::CloneProject { .. } => Some(Response::ProjectAdded(projects::ProjectId(9))),
            Request::MoveThread(MoveRequest::Prepare { .. }) => Some(Response::Ok),
            Request::MoveThread(MoveRequest::Drop { .. }) => {
                Some(Response::MoveThread(MoveResponse::Done))
            }
            _ => None,
        })
    });
    window.keys("enter");
    let cloned = vps.read_with(window.cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .find_map(|request| match request {
                Request::CloneProject { url, path } => Some((url, path)),
                _ => None,
            })
    });
    assert_eq!(
        cloned,
        Some((
            "git@github.com:sam/storefront.git".into(),
            "~/projects/storefront".into()
        ))
    );
    assert!(window.shows("move-failed"));
    let failed = Some(ThreadStatus::Failed(TurnFailure::CouldNotMove));
    assert_eq!(window.status(), failed);
    let machines = window.cx.update(|_, cx| Machines::global(cx));
    let has_cloned = machines.read_with(window.cx, |machines, _| {
        machines.failed_move(HERE).map(|failed| failed.has_cloned)
    });
    assert_eq!(has_cloned, Some(true));

    window.click("move-try-again");
    assert_eq!(window.dialog().0, "Clone and Move");
    window.keys("escape");
    assert_eq!(window.status(), failed);
    window.click("move-failed-dismiss");
    assert!(!window.shows("move-failed"));
    assert_eq!(window.status(), None);
}

/// Try Again after a move an agent asked for says what goes on there, as the card did. Once the
/// error is gone, a move from the menu doesn't.
#[gpui::test]
fn try_again_says_what_goes_on_there(cx: &mut TestAppContext) {
    let mut window = open(1200., cx);
    let mac = window.mac.clone();
    let failed = MoveState::Failed {
        reason: "The connection was lost.".into(),
    };
    let mut failed = moving(thread(5), 1, "devbox", failed);
    if let Some(moving) = &mut failed.moving_to {
        moving.asked = Some(AskedMove {
            card: 7,
            prompt: Some("Run all the tests.".into()),
        });
    }
    change(&mac, vec![failed, beside()], window.cx);
    window.click("move-try-again");
    assert!(window.shows("move-goes-on"));
    window.keys("escape");

    change(&mac, vec![thread(5), beside()], window.cx);
    window.open_dialog(None);
    assert!(!window.shows("move-goes-on"));
}

/// The dialog and the bar fit a phone, with rows and buttons to tap, and the thread's sheet
/// offers it.
#[gpui::test]
fn it_fits_a_phone(cx: &mut TestAppContext) {
    let mut window = open(390., cx);
    window.click("mobile-thread-menu");
    window.click("thread-menu-move");
    let row = window
        .cx
        .debug_bounds("move-machine-devbox")
        .expect("a row");
    assert!(row.size.height >= px(44.));
    window.click("move-machine-vps");
    // The sheet rises into place, by the wall clock.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let sheet_bottom = |window: &mut OpenShell| {
        window.cx.update(|window, _| window.refresh());
        window.cx.run_until_parked();
        let sheet = window.cx.debug_bounds("modal-sheet").expect("the sheet");
        sheet.bottom()
    };
    while sheet_bottom(&mut window) > px(844.) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for selector in [
        "move-machines",
        "move-clone-folder",
        "move-stays",
        "move-thread-cancel",
        "move-thread-confirm",
    ] {
        let bounds = window
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(390.) && bounds.bottom() <= px(844.),
            "{selector}: {bounds:?}"
        );
    }
    answer_moves(
        &window.devbox.clone(),
        MoveCheck::default(),
        |request| matches!(request, MoveRequest::WritePart { .. }),
        window.cx,
    );
    window.click("move-machine-devbox");
    window.click("move-thread-confirm");
    let bar = window.cx.debug_bounds("move-bar").expect("the bar");
    let cancel = window.cx.debug_bounds("move-cancel").expect("Cancel");
    assert!(cancel.right() <= bar.right() && bar.right() <= px(390.));
}
