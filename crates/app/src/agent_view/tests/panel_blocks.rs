//! Tests of the panel's blocks (t3code's thread details blocks): their rows, a thread that has
//! done nothing yet, the menu that arranges them (`design/thread-panel-3`), and dragging a
//! block to another place or part.

use super::*;
use crate::app_settings::{AppSettingsStore, ThreadPanelPart};

/// Thread 2 on the `main` branch, in a window wide enough for the docked panel.
fn open_on_main(cx: &mut TestAppContext) -> (Entity<AgentView>, &mut VisualTestContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.git_heads = vec![(
        "/tmp/demo".into(),
        projects::GitHead {
            branch: "main".into(),
            worktree: None,
        },
    )];
    let (view, cx) = open_in(snapshot, 2, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    cx.run_until_parked();
    (view, cx)
}

fn has_worked(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx)
    });
    cx.run_until_parked();
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

fn panel_settings(
    cx: &mut VisualTestContext,
) -> (Vec<String>, std::collections::BTreeMap<String, bool>) {
    cx.update(|_, cx| {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        (
            settings.thread_panel_order.clone(),
            settings.thread_panel_items.clone(),
        )
    })
}

fn panel_parts(cx: &mut VisualTestContext) -> std::collections::BTreeMap<String, ThreadPanelPart> {
    cx.update(|_, cx| {
        AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .thread_panel_parts
            .clone()
    })
}

fn set_parts(parts: &[(&str, ThreadPanelPart)], cx: &mut VisualTestContext) {
    let parts: std::collections::BTreeMap<String, ThreadPanelPart> = parts
        .iter()
        .map(|(id, part)| (id.to_string(), *part))
        .collect();
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.thread_panel_parts = parts, cx)
        })
    });
    cx.run_until_parked();
}

fn right_click(selector: &'static str, cx: &mut VisualTestContext) {
    let center = bounds(selector, cx).center();
    cx.simulate_mouse_down(center, gpui::MouseButton::Right, Default::default());
    cx.simulate_mouse_up(center, gpui::MouseButton::Right, Default::default());
    cx.run_until_parked();
}

fn is_menu_open(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.panel_blocks.is_menu_open())
}

/// Presses at `from` and lets go at `to`, through a few moves on the way.
fn drag(from: gpui::Point<Pixels>, to: gpui::Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, Default::default());
    for step in 1..=4 {
        let y = from.y + (to.y - from.y) * (step as f32 / 4.);
        let x = from.x + (to.x - from.x) * (step as f32 / 4.);
        cx.simulate_mouse_move(
            gpui::point(x, y),
            gpui::MouseButton::Left,
            Default::default(),
        );
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, Default::default());
    cx.run_until_parked();
}

/// Whether the element is drawn in the panel's foot, which Bottom's blocks are pinned to.
fn is_in_foot(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("thread-panel-foot")
        .is_some_and(|foot| foot.contains(&bounds(selector, cx).center()))
}

/// A fresh fork, on `main`, which has its source's conversation but no turn of its own.
fn open_fresh_fork(cx: &mut TestAppContext) -> (Entity<AgentView>, &mut VisualTestContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    snapshot.git_heads = vec![(
        "/tmp/demo".into(),
        projects::GitHead {
            branch: "main".into(),
            worktree: None,
        },
    )];
    let mut fork = thread(6, None);
    fork.forked_from = Some(projects::ForkPoint {
        thread: ThreadId(2),
        entries: 1,
        messages: 1,
    });
    snapshot.threads.push(fork);
    let (view, cx) = open_in(snapshot, 6, false, cx);
    cx.simulate_resize(gpui::size(px(1000.), px(700.)));
    has_worked(&view, cx);
    (view, cx)
}

/// A thread with no turns of its own and no changes has no Commit (with its Push) and no
/// "+0 −0" until it works (t3code PR #25251); changes it has show.
#[gpui::test]
fn a_thread_that_has_done_nothing_has_no_commit_or_changes(cx: &mut TestAppContext) {
    let (view, cx) = open_fresh_fork(cx);
    assert!(cx.debug_bounds("inspector-branch").is_some());
    let inspector = view
        .read_with(cx, |view, _| view.inspector.clone())
        .expect("the panel");
    inspector.update(cx, |inspector, cx| {
        inspector.set_base_changes_for_test(Some("origin/main"), 0, 0, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-commit").is_none());
    assert!(cx.debug_bounds("inspector-changes").is_none());

    inspector.update(cx, |inspector, cx| {
        inspector.set_base_changes_for_test(Some("origin/main"), 4, 1, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-commit").is_some());
    assert!(cx.debug_bounds("inspector-changes").is_some());
}

/// A right-click in the panel opens its menu: a click on a row hides or shows the block, the
/// panel beside it redrawing while it stays open, kept in the settings with only what differs
/// from the default; with every block hidden the panel's one row opens it again, where Reset
/// to default brings them back.
#[gpui::test]
fn blocks_hide_and_show_from_the_menu(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    right_click("inspector-branch", cx);
    assert!(is_menu_open(&view, cx));
    click("panel-menu-row-branch", cx);
    assert!(is_menu_open(&view, cx), "it stays open");
    assert!(cx.debug_bounds("inspector-branch").is_none());
    assert!(cx.debug_bounds("inspector-commit").is_some());
    let (order, choices) = panel_settings(cx);
    assert!(order.is_empty());
    assert_eq!(choices, [("branch".to_string(), false)].into());
    // Hidden, its row stays in place.
    assert!(cx.debug_bounds("panel-menu-row-branch").is_some());
    click("panel-menu-row-branch", cx);
    assert!(cx.debug_bounds("inspector-branch").is_some());
    assert_eq!(panel_settings(cx), (Vec::new(), Default::default()));

    // Every block hidden: one row to bring them back.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_menu_open(&view, cx));
    cx.update(|_, cx| {
        AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    for block in super::super::thread_panel::blocks::PANEL_BLOCKS {
                        settings
                            .thread_panel_items
                            .insert(block.id.to_string(), false);
                    }
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-machine").is_none());
    click("panel-choose-what-to-show", cx);
    assert!(is_menu_open(&view, cx));
    click("panel-menu-reset", cx);
    assert!(cx.debug_bounds("panel-choose-what-to-show").is_none());
    assert!(cx.debug_bounds("inspector-branch").is_some());
    assert_eq!(panel_settings(cx), (Vec::new(), Default::default()));
}

/// The menu opens beside the panel's left edge, so the panel stays in view, lists the blocks
/// as the panel has them (Top, then Lineage and Chats, then Bottom's meters), and closes on a
/// click outside it.
#[gpui::test]
fn the_menu_is_laid_out_as_the_panel_beside_it(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    right_click("inspector-commit", cx);
    let menu = bounds("panel-menu", cx);
    let panel = bounds("thread-inspector", cx);
    assert!(menu.right() <= panel.left(), "{menu:?} {panel:?}");
    let commit = bounds("inspector-commit", cx);
    assert!(
        (menu.top() - commit.center().y).abs() < px(1.),
        "at the pointer's height: {menu:?} {commit:?}"
    );
    let tops: Vec<Pixels> = [
        "panel-menu-row-machine",
        "panel-menu-row-servers",
        "panel-menu-row-lineage",
        "panel-menu-row-chats",
        "panel-menu-row-usage",
        "panel-menu-row-machine_load",
    ]
    .into_iter()
    .map(|row| bounds(row, cx).top())
    .collect();
    assert!(tops.is_sorted(), "{tops:?}");
    assert!(cx.debug_bounds("panel-menu-slot-Bottom").is_none());
    assert!(cx.debug_bounds("panel-menu-slot-Top").is_none());

    cx.simulate_click(gpui::point(px(40.), px(300.)), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!is_menu_open(&view, cx));
}

/// A row dragged among Bottom's pins its block to the panel's foot, and Lineage and Chats
/// move only among themselves.
#[gpui::test]
fn a_row_dragged_into_bottom_pins_its_block_to_the_foot(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    assert!(!is_in_foot("inspector-branch", cx));
    right_click("inspector-branch", cx);
    let branch = bounds("panel-menu-row-branch", cx).center();
    let usage = bounds("panel-menu-row-usage", cx);
    // Over its upper half: above it, first in Bottom.
    drag(
        branch,
        gpui::point(usage.center().x, usage.top() + px(4.)),
        cx,
    );
    assert!(is_menu_open(&view, cx), "it stays open");
    assert_eq!(
        panel_parts(cx),
        [("branch".to_string(), ThreadPanelPart::Bottom)].into()
    );
    assert!(bounds("panel-menu-row-branch", cx).top() > bounds("panel-menu-row-chats", cx).top());
    assert!(bounds("panel-menu-row-branch", cx).top() < usage.top() + px(1.));
    assert!(is_in_foot("inspector-branch", cx));

    // Chats can't leave the middle part.
    let chats = bounds("panel-menu-row-chats", cx).center();
    let servers = bounds("panel-menu-row-servers", cx).center();
    drag(chats, servers, cx);
    assert_eq!(panel_parts(cx).len(), 1);
    assert!(bounds("panel-menu-row-chats", cx).top() > bounds("panel-menu-row-servers", cx).top());
}

/// An empty part keeps its header and a "Drag a block here" slot, which takes a dragged row;
/// Reset to Default then brings the default parts back.
#[gpui::test]
fn an_empty_part_takes_a_row_in_its_slot(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    set_parts(
        &[
            ("context", ThreadPanelPart::Top),
            ("usage", ThreadPanelPart::Top),
            ("machine_load", ThreadPanelPart::Top),
        ],
        cx,
    );
    right_click("inspector-branch", cx);
    let slot = bounds("panel-menu-slot-Bottom", cx);
    let commit = bounds("panel-menu-row-commit", cx).center();
    drag(commit, slot.center(), cx);
    assert!(cx.debug_bounds("panel-menu-slot-Bottom").is_none());
    assert_eq!(
        panel_parts(cx).get("commit"),
        Some(&ThreadPanelPart::Bottom)
    );
    assert!(is_in_foot("inspector-commit", cx));

    click("panel-menu-reset", cx);
    assert!(panel_parts(cx).is_empty());
    assert!(!is_in_foot("inspector-commit", cx));
    assert!(is_menu_open(&view, cx));
}

/// In the panel, a block dropped among Bottom's joins Bottom, and one dropped above them joins
/// Top again: the same setting the menu changes.
#[gpui::test]
fn a_block_dragged_in_the_panel_changes_its_part(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    set_parts(&[("commit", ThreadPanelPart::Bottom)], cx);
    assert!(is_in_foot("inspector-commit", cx));
    let hovered = bounds("panel-block-branch", cx).center();
    cx.simulate_mouse_move(hovered, None, Default::default());
    cx.run_until_parked();
    let grip = bounds("panel-block-grip-branch", cx).center();
    let commit = bounds("panel-block-commit", cx);
    drag(
        grip,
        gpui::point(commit.center().x, commit.bottom() - px(4.)),
        cx,
    );
    assert_eq!(
        panel_parts(cx),
        [
            ("branch".to_string(), ThreadPanelPart::Bottom),
            ("commit".to_string(), ThreadPanelPart::Bottom),
        ]
        .into()
    );
    assert!(is_in_foot("inspector-branch", cx));
    assert!(bounds("inspector-branch", cx).top() > bounds("inspector-commit", cx).top());

    let hovered = bounds("panel-block-commit", cx).center();
    cx.simulate_mouse_move(hovered, None, Default::default());
    cx.run_until_parked();
    let grip = bounds("panel-block-grip-commit", cx).center();
    let changes = bounds("panel-block-changes", cx);
    drag(
        grip,
        gpui::point(changes.center().x, changes.top() + px(4.)),
        cx,
    );
    assert_eq!(
        panel_parts(cx),
        [("branch".to_string(), ThreadPanelPart::Bottom)].into()
    );
    assert!(!is_in_foot("inspector-commit", cx));
    assert!(bounds("inspector-commit", cx).bottom() <= bounds("inspector-changes", cx).top());
}

/// Drags `block` by its `handle` onto the Machine and folder block, which it lands above:
/// an accent line marks where while it moves, and the order is kept in the settings.
fn drag_onto_machine(
    block: &'static str,
    handle: &'static str,
    cx: &mut VisualTestContext,
) -> gpui::Bounds<Pixels> {
    let frame = bounds(block, cx);
    cx.simulate_mouse_move(frame.center(), None, Default::default());
    cx.run_until_parked();
    let handle = bounds(handle, cx);
    let start = handle.center();
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, Default::default());
    let machine = bounds("panel-block-machine", cx);
    for step in 1..=4 {
        let y = start.y + (machine.center().y - start.y) * (step as f32 / 4.);
        cx.simulate_mouse_move(
            gpui::point(machine.center().x, y),
            gpui::MouseButton::Left,
            Default::default(),
        );
        cx.run_until_parked();
    }
    let line = bounds("panel-block-drop-line", cx);
    assert!(
        (line.top() - machine.top()).abs() < px(2.),
        "{line:?} {machine:?}"
    );
    cx.simulate_mouse_up(
        machine.center(),
        gpui::MouseButton::Left,
        Default::default(),
    );
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-block-drop-line").is_none());
    handle
}

/// A block's grip, shown on hover in its section's gutter, clear of its rows, drags it to
/// another place.
#[gpui::test]
fn a_block_drags_to_another_place(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    let row = bounds("inspector-changes", cx);
    let grip = drag_onto_machine("panel-block-changes", "panel-block-grip-changes", cx);
    assert!(grip.right() <= row.left(), "{grip:?} {row:?}");
    let (order, _) = panel_settings(cx);
    assert_eq!(order.first().map(String::as_str), Some("changes"));
    assert!(bounds("inspector-changes", cx).bottom() <= bounds("inspector-machine", cx).top());
}

/// The icon a block's first row leads with drags it as its grip does, and clicks the row as the
/// rest of it does, but not where a drag is let go.
#[gpui::test]
fn a_block_drags_by_its_icon(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    let icon = bounds("panel-block-icon-handle-branch", cx).center();
    let left = gpui::MouseButton::Left;
    cx.simulate_mouse_down(icon, left, Default::default());
    for by in [12., 6., 0.] {
        cx.simulate_mouse_move(
            gpui::point(icon.x + px(by), icon.y),
            left,
            Default::default(),
        );
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(icon, left, Default::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-branch-menu").is_none());
    assert_eq!(panel_settings(cx).0, Vec::<String>::new());
    click_on("panel-block-icon-handle-branch", cx);
    assert!(cx.debug_bounds("inspector-branch-menu").is_some());
    click_on("panel-block-icon-handle-branch", cx);
    assert!(cx.debug_bounds("inspector-branch-menu").is_none());
    let row = bounds("inspector-branch", cx);
    let handle = drag_onto_machine("panel-block-branch", "panel-block-icon-handle-branch", cx);
    assert!(row.contains(&handle.center()), "{handle:?} {row:?}");
    let (order, _) = panel_settings(cx);
    assert_eq!(order.first().map(String::as_str), Some("branch"));
    assert!(bounds("inspector-branch", cx).bottom() <= bounds("inspector-machine", cx).top());
}

/// Escape while the panel floats over a narrow thread closes the panel, and only that: the
/// turn goes on. Once it's closed, Escape stops the turn as before.
#[gpui::test]
fn escape_closes_the_floating_panel_before_it_stops_the_turn(cx: &mut TestAppContext) {
    // Its small window stands for a narrow pane of a desktop window.
    crate::responsive::stand_in_for_a_desktop_pane();

    let (view, cx) = open(2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let client = view.read_with(cx, |view, _| view.client.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Run the tests".into())], cx);
        thread.set_working_for_test(true, cx);
    });
    cx.simulate_resize(gpui::size(px(440.), px(700.)));
    cx.run_until_parked();
    click_on("thread-header-details", cx);
    assert!(cx.debug_bounds("thread-inspector").is_some());
    // The keys are in the composer, as after a click on the header's button.
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    let stops = |cx: &mut VisualTestContext| {
        sent(&client, cx)
            .iter()
            .filter(|request| matches!(request, Request::Cancel(_)))
            .count()
    };

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-inspector").is_none());
    assert_eq!(stops(cx), 0, "the turn goes on");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(stops(cx), 1, "then Escape stops it");
}

/// Commit & Push commits, then pushes on its own: while it pushes, the buttons give way to
/// "Pushing… 6s" and Stop (`design/upstream-features/`, topic 8 A).
#[gpui::test]
fn a_push_can_be_stopped(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let requests: Rc<std::cell::RefCell<Vec<Request>>> = Rc::default();
    let push_answer: Rc<std::cell::RefCell<Option<Response>>> = Rc::default();
    client.update(cx, |client, _| {
        client.hold_unanswered_for_test();
        let requests = requests.clone();
        let push_answer = push_answer.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            match request {
                Request::GitCommit { .. } => Some(Response::GitCommitted {
                    sha: "abcdef1234".into(),
                    pushed: false,
                }),
                Request::GitPush { .. } => push_answer.borrow().clone(),
                Request::StopGitPush { .. } => Some(Response::Ok),
                _ => None,
            }
        });
    });

    click_on("inspector-commit", cx);
    cx.simulate_input("Fix the login");
    click_on("inspector-commit-push", cx);
    // The commit goes alone, then the push.
    assert!(requests.borrow().iter().any(|request| matches!(
        request,
        Request::GitCommit { message, push: false, .. } if message == "Fix the login"
    )));
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::GitPush { .. }))
    );
    assert!(cx.debug_bounds("inspector-pushing").is_some());
    assert!(cx.debug_bounds("inspector-commit-confirm").is_none());
    click_on("inspector-push-stop", cx);
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::StopGitPush { .. }))
    );

    // The push's answer says it stopped; the commit stays.
    let inspector = view
        .read_with(cx, |view, _| view.inspector.clone())
        .expect("the panel");
    push_answer.replace(Some(Response::GitPushed { stopped: true }));
    inspector.update(cx, |inspector, cx| {
        inspector.push_for_test("abcdef1234".into(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("inspector-pushing").is_none());
    assert_eq!(
        inspector.read_with(cx, |inspector, _| inspector.commit_outcome_for_test()),
        Some("Committed abcdef1; push stopped".to_string())
    );
}

/// In half a window's height, as a thread split off in the side panel has, the blocks that don't
/// fit scroll over the foot rather than being drawn through it, the ones that take the room
/// left after them.
#[gpui::test]
fn a_short_panel_scrolls_its_blocks(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    let files = "panel-block-files";
    let foot = |cx: &mut VisualTestContext| bounds("thread-panel-foot", cx).top();
    assert!(bounds(files, cx).bottom() <= foot(cx));

    cx.simulate_resize(gpui::size(px(1000.), px(260.)));
    cx.run_until_parked();
    let top = bounds("thread-panel-top", cx);
    assert!(top.bottom() <= foot(cx));
    assert!(bounds(files, cx).bottom() > foot(cx), "more than fits");
    cx.simulate_event(gpui::ScrollEvent {
        position: top.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-1000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let files = bounds(files, cx);
    assert!(top.top() <= files.top() && files.bottom() <= foot(cx));
}
