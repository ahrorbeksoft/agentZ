//! Tests of the card an agent asks to move its thread with, and of the thread between the
//! user's yes and its agent's turn's end.

use agentz_protocol::thread::{SetupAnswer, SetupCard, SetupKind};
use agentz_protocol::thread_move::{
    AskedMove, MoveCheck, MoveRequest, MoveState, MovedMachine, Release,
};
use projects::ThreadCreator;

use super::moves::{machines, open_with_events, set_offline};
use super::*;
use crate::machines::thread_moves::test_support::{
    answer_moves, asked, machine, move_id, moved_machine, moving, thread,
};

const VPS: MachineId = MachineId::Remote(2);

fn card(machine: Option<MovedMachine>, prompt: Option<&str>) -> SetupCard {
    SetupCard {
        id: 7,
        after_entry: 3,
        machine: "mac.local".into(),
        because: "move this to my server".into(),
        raised_at: std::time::SystemTime::UNIX_EPOCH,
        kind: SetupKind::Move {
            machine,
            prompt: prompt.map(str::to_string),
        },
        outcome: None,
    }
}

/// The thread on the Mac with the card up, devbox, which has the project, and vps, which
/// doesn't.
struct AskedThread<'a> {
    view: Entity<AgentView>,
    mac: Entity<ServerClient>,
    devbox: Entity<ServerClient>,
    cx: &'a mut VisualTestContext,
}

fn raise(card: SetupCard, cx: &mut TestAppContext) -> AskedThread<'_> {
    let (mac, devbox) = machines(thread(5), None, cx);
    let vps = cx.update(|cx| {
        crate::move_thread_dialog::init(cx);
        let vps = machine(VPS, "vps", ProjectsSnapshot::default(), cx);
        let clients = vec![mac.clone(), devbox.clone(), vps.clone()];
        Machines::global(cx).update(cx, |machines, cx| {
            machines.set_clients_for_test(clients, cx)
        });
        vps
    });
    let (view, _, cx) = open_with_events(&mac, 5, cx);
    for client in [&mac, &devbox, &vps] {
        // The agent works while the card is up.
        let check = MoveCheck {
            working: Some("The agent is working. Stop it or wait, then move it.".into()),
            ..MoveCheck::default()
        };
        answer_moves(client, check, |_| false, cx);
    }
    let conversation = view.read_with(cx, |view, _| view.thread.clone());
    conversation.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.setup_cards = vec![card], cx)
    });
    cx.run_until_parked();
    AskedThread {
        view,
        mac,
        devbox,
        cx,
    }
}

impl AskedThread<'_> {
    fn shows(&mut self, selector: &'static str) -> bool {
        self.cx.debug_bounds(selector).is_some()
    }

    fn row(&mut self, selector: &'static str) -> Pixels {
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"))
            .center()
            .y
    }

    /// The thread as its server has it, at work or not.
    fn set_thread(&mut self, thread: projects::Thread, works: bool) {
        let store = self
            .mac
            .read_with(self.cx, |client, _| client.projects().clone());
        store.update(self.cx, |store, cx| {
            let snapshot = ProjectsSnapshot {
                working_threads: works.then_some(thread.id).into_iter().collect(),
                threads: vec![thread],
                ..store.snapshot()
            };
            store.set_snapshot(snapshot, cx)
        });
        self.cx.run_until_parked();
    }

    fn accepted(&self) -> Vec<(u64, String)> {
        asked(&self.mac, self.cx)
            .into_iter()
            .filter_map(|request| match request {
                MoveRequest::Accept { card, to, .. } => Some((card, to.id)),
                _ => None,
            })
            .collect()
    }
}

/// The machine the agent named is picked, whatever this app calls it, with the agent's words
/// under it. The composer keeps the keys: Enter sends a message, and Zed's Allow key leaves the
/// card alone. A machine that goes stays picked, and the user can pick another.
#[gpui::test]
fn the_card_has_the_dialogs_form(cx: &mut TestAppContext) {
    let mut thread = raise(
        card(Some(moved_machine("devbox")), Some("Run all the tests.")),
        cx,
    );
    assert!(thread.shows("setup-card-7"));
    assert_eq!(
        thread.row("move-machine-picked"),
        thread.row("move-machine-devbox")
    );
    assert!(thread.shows("move-goes-on"));
    assert!(thread.shows("setup-card-because-7"));
    assert!(!thread.shows("setup-card-error-7"), "the agent may work on");

    let view = thread.view.clone();
    let focus = view.read_with(thread.cx, |view, cx| view.composer.focus_handle(cx));
    thread.cx.update(|window, cx| {
        assert!(
            window.focused(cx).is_none_or(|focused| focused == focus),
            "the card doesn't take the keys"
        );
        window.focus(&focus, cx)
    });
    thread.cx.simulate_input("wait");
    thread.cx.simulate_keystrokes("enter");
    thread.cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-y"
    } else {
        "shift-alt-a"
    });
    thread.cx.run_until_parked();
    let requests = sent(&thread.mac.clone(), thread.cx);
    assert!(
        requests
            .iter()
            .any(|request| matches!(request, Request::Prompt { prompt, .. } if *prompt == PromptPart::text("wait")))
    );
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request, Request::AnswerSetupCard { .. }))
    );
    assert!(thread.accepted().is_empty());

    let devbox = thread.devbox.clone();
    set_offline(&devbox, thread.cx);
    assert!(thread.shows("setup-card-error-7"));
    assert_eq!(
        thread.row("move-machine-picked"),
        thread.row("move-machine-devbox")
    );
    click("setup-card-move-7", thread.cx);
    assert!(thread.accepted().is_empty());

    click("move-machine-vps", thread.cx);
    assert!(!thread.shows("setup-card-error-7"));
    assert!(thread.shows("move-clone-folder"));
    click("setup-card-move-7", thread.cx);
    assert_eq!(thread.accepted(), [(7, "vps-id".to_string())]);
}

/// A machine this app doesn't have isn't replaced by another, and an app with no other machine
/// has only a no to give.
#[gpui::test]
fn a_machine_this_app_lacks_isnt_replaced(cx: &mut TestAppContext) {
    let mut thread = raise(card(Some(moved_machine("studio")), None), cx);
    assert!(!thread.shows("move-machine-picked"));
    assert!(!thread.shows("move-goes-on"));
    assert!(thread.shows("setup-card-error-7"));
    click("setup-card-move-7", thread.cx);
    assert!(thread.accepted().is_empty());

    let mac = thread.mac.clone();
    thread.cx.update(|_, cx| {
        Machines::global(cx).update(cx, |machines, cx| {
            machines.set_clients_for_test(vec![mac.clone()], cx)
        })
    });
    thread.cx.run_until_parked();
    assert!(!thread.shows("move-machines"));
    assert!(!thread.shows("setup-card-move-7"));
    click("setup-card-not-now-7", thread.cx);
    assert!(sent(&mac, thread.cx).iter().any(|request| matches!(
        request,
        Request::AnswerSetupCard {
            id: 7,
            answer: SetupAnswer::NotNow,
            ..
        }
    )));
}

fn unmoved() -> projects::Thread {
    thread(5)
}

fn accepted_thread() -> projects::Thread {
    let mut accepted = moving(thread(5), 1, "devbox", MoveState::Accepted);
    if let Some(moving) = &mut accepted.moving_to {
        moving.asked = Some(AskedMove {
            card: 7,
            prompt: Some("Run all the tests.".into()),
        });
    }
    accepted
}

/// After the yes the thread works on, saying where it goes, and goes once its turn is over.
#[gpui::test]
fn the_thread_goes_once_the_agent_is_done(cx: &mut TestAppContext) {
    let mut thread = raise(card(Some(moved_machine("devbox")), None), cx);
    let mac = thread.mac.clone();
    thread.set_thread(unmoved(), true);
    // The card folds before the answer to its yes comes.
    let line = std::time::Duration::from_millis(100);
    mac.update(thread.cx, |client, cx| {
        client.answer_after_for_test(line, cx)
    });
    click("setup-card-move-7", thread.cx);
    let conversation = thread
        .view
        .read_with(thread.cx, |view, _| view.thread.clone());
    conversation.update(thread.cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.setup_cards[0].outcome = Some("You accepted the move".into()),
            cx,
        )
    });
    thread.cx.run_until_parked();
    assert!(!thread.shows("setup-card-7"));
    thread.cx.executor().advance_clock(line);
    thread.cx.run_until_parked();
    let id = asked(&mac, thread.cx)
        .into_iter()
        .find_map(|request| match request {
            MoveRequest::Accept { id, .. } => Some(id),
            _ => None,
        })
        .expect("a yes");
    // Something else changes before its machine's list says so.
    mac.update(thread.cx, |_, cx| cx.notify());
    thread.set_thread(unmoved(), true);
    let mut accepted = accepted_thread();
    if let Some(moving) = &mut accepted.moving_to {
        moving.id = id.clone();
    }
    thread.set_thread(accepted.clone(), true);
    assert!(thread.shows("move-accepted"));
    assert!(!thread.shows("move-bar"));
    let packs = |thread: &AskedThread| {
        asked(&thread.mac, thread.cx)
            .iter()
            .any(|request| matches!(request, MoveRequest::Pack { .. }))
    };
    assert!(!packs(&thread));
    answer_moves(&mac, MoveCheck::default(), |_| false, thread.cx);
    thread.set_thread(accepted, true);
    assert!(!packs(&thread), "its turn still runs");

    let mut accepted = accepted_thread();
    if let Some(moving) = &mut accepted.moving_to {
        moving.id = id;
    }
    thread.set_thread(accepted, false);
    // Check, Prepare and the rest, each over the line.
    for _ in 0..5 {
        thread.cx.executor().advance_clock(line);
        thread.cx.run_until_parked();
    }
    assert!(packs(&thread));
}

/// Any app can take the yes back, and one that failed keeps what the agent goes on with for
/// Try Again's dialog.
#[gpui::test]
fn a_yes_can_be_taken_back(cx: &mut TestAppContext) {
    let (mac, _devbox) = machines(accepted_thread(), None, cx);
    let (_view, _, cx) = open_with_events(&mac, 5, cx);
    assert!(cx.debug_bounds("move-accepted").is_some());
    cx.update(|_, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(5),
        };
        let machines = Machines::global(cx).read(cx);
        assert_eq!(machines.offers_move(key, cx), Some(false));
    });
    click("move-accepted-cancel", cx);
    assert_eq!(
        asked(&mac, cx),
        [MoveRequest::Release {
            id: move_id(1),
            why: Release::Cancelled
        }]
    );
}

/// The words the agent goes on with are never cut, on a phone either.
#[gpui::test]
fn the_agents_words_show_whole(cx: &mut TestAppContext) {
    let words = "Run all the tests and fix what fails. ".repeat(12);
    let thread = raise(card(Some(moved_machine("devbox")), Some(words.trim())), cx);
    let cx = thread.cx;
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(1600.)));
    cx.run_until_parked();
    let line = cx.debug_bounds("move-goes-on").expect("the line");
    let card = cx.debug_bounds("setup-card-7").expect("the card");
    assert!(line.right() <= card.right() && card.right() <= px(390.));
    // 456 characters of 12 px, some 50 a line.
    assert!(line.size.height > px(8. * 16.), "{line:?}");
    let row = cx.debug_bounds("move-machine-devbox").expect("a row");
    assert!(row.size.height >= px(44.));
}

/// The first message after the move is the agent's own, as another folder's is.
#[gpui::test]
fn what_the_agent_told_itself_is_the_agents(cx: &mut TestAppContext) {
    let (mac, _devbox) = machines(thread(5), None, cx);
    let (view, _, cx) = open_with_events(&mac, 5, cx);
    let conversation = view.read_with(cx, |view, _| view.thread.clone());
    conversation.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.prompts_from_agents = vec![(2, ThreadCreator::Thread(ThreadId(5)))];
            },
            cx,
        )
    });
    let sender = view.read_with(cx, |view, cx| view.message_sender(2, cx));
    assert_eq!(sender.as_deref(), Some("Agent"));
}
