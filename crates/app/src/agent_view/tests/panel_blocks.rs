//! Tests of the panel's blocks (t3code's thread details blocks): their rows, a thread that has
//! done nothing yet, "Choose what to show", and dragging a block to another place.

use super::*;
use crate::app_settings::AppSettingsStore;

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

/// t3code's rows are 32 px tall.
#[gpui::test]
fn the_panels_rows_are_t3codes(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    for row in [
        "inspector-machine",
        "panel-open",
        "inspector-branch",
        "inspector-commit",
        "inspector-changes",
    ] {
        assert_eq!(bounds(row, cx).size.height, px(32.), "{row}");
    }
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

/// A right-click in the panel opens "Choose what to show" (t3code's
/// `ThreadDetailsItemsMenuItems`): its checks hide and show blocks, kept in the settings with
/// only what differs from the default, and with every block hidden the panel's one row opens
/// it again, where Reset to default brings them back.
#[gpui::test]
fn blocks_hide_and_show_from_choose_what_to_show(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
    let branch = bounds("inspector-branch", cx);
    cx.simulate_mouse_down(
        branch.center(),
        gpui::MouseButton::Right,
        Default::default(),
    );
    cx.simulate_mouse_up(
        branch.center(),
        gpui::MouseButton::Right,
        Default::default(),
    );
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.panel_blocks.is_menu_open()));
    click("MENU_ITEM-Branch", cx);
    assert!(cx.debug_bounds("inspector-branch").is_none());
    assert!(cx.debug_bounds("inspector-commit").is_some());
    let (order, choices) = panel_settings(cx);
    assert!(order.is_empty());
    assert_eq!(choices, [("branch".to_string(), false)].into());

    // Every block hidden: one row to bring them back.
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
    assert!(view.read_with(cx, |view, _| view.panel_blocks.is_menu_open()));
    click("MENU_ITEM-Reset to default", cx);
    assert!(cx.debug_bounds("panel-choose-what-to-show").is_none());
    assert!(cx.debug_bounds("inspector-branch").is_some());
    assert_eq!(panel_settings(cx), (Vec::new(), Default::default()));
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

/// The icon a block's first row leads with drags it as its grip does.
#[gpui::test]
fn a_block_drags_by_its_icon(cx: &mut TestAppContext) {
    let (view, cx) = open_on_main(cx);
    has_worked(&view, cx);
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
