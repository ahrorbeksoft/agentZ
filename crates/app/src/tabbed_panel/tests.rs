//! Tests of what a panel's tabs do: opening, closing, dragging, splitting and zooming them, the
//! thread's own tab among them, loading what was saved, and what holds whatever is done
//! (`random.rs`).

mod random;

use super::*;

fn thread(id: u64) -> PanelTab {
    PanelTab::thread(ThreadKey {
        machine: MachineId::Local,
        thread: ThreadId(id),
    })
}

fn tabs_of(panel: &PanelTabs, group: u64) -> Vec<PanelTab> {
    panel
        .group(group)
        .map(|group| group.tabs.clone())
        .unwrap_or_default()
}

#[test]
fn opening_adds_after_the_selected_tab_or_selects_it() {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    panel.select(1, 0);
    panel.open(thread(3));
    assert_eq!(
        tabs_of(&panel, 1),
        [PanelTab::Changes, thread(3), thread(2)]
    );
    panel.open(thread(2));
    assert_eq!(panel.selected(1), Some(2));
    assert!(panel.shows(&thread(2)));
}

#[test]
fn a_thread_made_again_takes_its_tabs_place() {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    panel.open(thread(3));
    panel.select(1, 1);
    panel.replace(&thread(2), thread(4));
    assert_eq!(
        tabs_of(&panel, 1),
        [PanelTab::Changes, thread(4), thread(3)]
    );
    assert!(panel.shows(&thread(4)));
}

#[test]
fn toggling_opens_selects_then_closes() {
    let mut panel = PanelTabs::default();
    panel.toggle(PanelTab::Changes);
    assert!(panel.shows(&PanelTab::Changes));
    panel.open(thread(2));
    panel.toggle(PanelTab::Changes);
    assert!(panel.shows(&PanelTab::Changes));
    panel.toggle(PanelTab::Changes);
    assert_eq!(tabs_of(&panel, 1), [thread(2)]);
    panel.toggle(thread(2));
    assert!(panel.is_empty());
}

/// A tab closed gives way to the one that was in front before it, wherever that is in the
/// line, the thread's own too, and to its neighbor only where none was.
#[test]
fn a_closed_tab_brings_back_what_showed_before_it() {
    let mut panel = PanelTabs::default();
    for id in 2..=4 {
        panel.open(thread(id));
    }
    panel.select(1, 0);
    panel.toggle(PanelTab::Changes);
    assert_eq!(
        tabs_of(&panel, 1),
        [thread(2), PanelTab::Changes, thread(3), thread(4)]
    );
    panel.toggle(PanelTab::Changes);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);
    // One closed behind it is no longer there to come back to.
    panel.remove(&thread(4));
    panel.remove(&thread(2));
    assert_eq!(panel.shown_tabs(), [&thread(3)]);

    let mut panel = full_screen();
    panel.open(PanelTab::Own);
    panel.toggle(thread(3));
    panel.toggle(thread(3));
    assert_eq!(panel.shown_tabs(), [&PanelTab::Own]);

    // Loaded, nothing says what was in front.
    let saved = serde_json::to_string(&full_screen()).expect("serializes");
    let mut panel: PanelTabs = serde_json::from_str(&saved).expect("deserializes");
    panel.remove(&thread(2));
    assert_eq!(panel.shown_tabs(), [&PanelTab::Changes]);
}

#[test]
fn what_a_thread_starts_with_is_only_for_nothing_opened() {
    let mut panel = PanelTabs::default();
    panel.fill(PanelTab::Changes);
    assert!(panel.shows(&PanelTab::Changes));
    // Nobody asked for them: where the thread is a tab too it's the one in front.
    panel.set_shows_own(true);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Own, PanelTab::Changes]);
    assert!(panel.shows(&PanelTab::Own));
    panel.set_shows_own(false);
    panel.open(thread(2));
    panel.remove(&PanelTab::Changes);
    panel.fill(PanelTab::Changes);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Own, thread(2)]);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);
}

#[test]
fn splitting_moves_a_tab_to_a_new_group() {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    assert!(
        !panel.split(1, 0, Direction::Horizontal),
        "one tab doesn't split"
    );
    panel.open(thread(2));
    assert!(panel.split(1, 1, Direction::Horizontal));
    assert_eq!(panel.group_count(), 2);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes]);
    assert_eq!(tabs_of(&panel, 2), [thread(2)]);
    assert_eq!(panel.focused(), 2);
    // Dragged back into the first group's bar, its emptied group goes.
    assert!(panel.move_tab(2, 0, 1, TabDrop::Bar(0)));
    assert_eq!(panel.group_count(), 1);
    assert_eq!(tabs_of(&panel, 1), [thread(2), PanelTab::Changes]);
}

/// A link's spelling of a file's path doesn't open the file twice.
#[test]
fn one_file_is_one_tab() {
    let file = |path: &str| PanelTab::file(MachineId::Local, std::path::Path::new(path));
    let mut panel = PanelTabs::default();
    panel.open(file("/tmp/demo/src/pay.ts"));
    panel.open(file("/tmp/demo/./src//pay.ts"));
    assert_eq!(panel.tabs().count(), 1);
    panel.open(file("/tmp/demo/src/../pay.ts"));
    assert_eq!(panel.tabs().count(), 2);
}

/// A tab taken out from before the selected one leaves the selected one showing.
#[test]
fn a_tab_leaving_a_group_keeps_the_selected_one() {
    for drop in [TabDrop::Edge(NavDirection::Right), TabDrop::Bar(0)] {
        let mut panel = PanelTabs::default();
        panel.open(PanelTab::Changes);
        for id in 2..=4 {
            panel.open(thread(id));
        }
        assert!(panel.split(1, 3, Direction::Horizontal));
        panel.select(1, 1);
        let to = match drop {
            TabDrop::Edge(_) => 1,
            TabDrop::Bar(_) => 2,
        };
        assert!(panel.move_tab(1, 0, to, drop));
        assert_eq!(tabs_of(&panel, 1), [thread(2), thread(3)]);
        assert_eq!(panel.selected_tab(1), Some(&thread(2)), "{drop:?}");
    }
}

/// A tab opened in a group behind the zoomed one shows, rather than being selected out of
/// sight.
#[test]
fn opening_a_tab_behind_a_zoomed_group_zooms_out() {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    assert!(panel.split(1, 1, Direction::Horizontal));
    panel.toggle_zoom(2);
    assert!(!panel.shows(&PanelTab::Changes));
    // ⌘D shows Changes instead of taking it for shown and closing it.
    panel.toggle(PanelTab::Changes);
    assert_eq!(panel.visible_groups(), [1, 2]);
    assert!(panel.shows(&PanelTab::Changes));
    // A tab of the zoomed group itself keeps the zoom.
    panel.toggle_zoom(2);
    panel.open(thread(2));
    assert_eq!(panel.visible_groups(), [2]);
}

#[test]
fn a_tab_dragged_to_an_edge_makes_a_group_there() {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    panel.open(thread(3));
    assert!(panel.move_tab(1, 0, 1, TabDrop::Edge(NavDirection::Down)));
    assert_eq!(tabs_of(&panel, 2), [PanelTab::Changes]);
    assert!(matches!(
        panel.root(),
        Node::Split {
            direction: Direction::Vertical,
            ..
        }
    ));
    // Reordered within its bar.
    assert!(panel.move_tab(1, 1, 1, TabDrop::Bar(0)));
    assert_eq!(tabs_of(&panel, 1), [thread(3), thread(2)]);
}

#[test]
fn closing_a_group_zoomed_unzooms_and_the_last_group_stays() {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    panel.split(1, 1, Direction::Vertical);
    panel.toggle_zoom(2);
    assert_eq!(panel.zoomed(), Some(2));
    panel.close_group(2);
    assert_eq!(panel.zoomed(), None);
    assert_eq!(panel.group_count(), 1);
    panel.close_group(1);
    assert!(panel.is_empty());
    panel.open(thread(3));
    assert!(panel.shows(&thread(3)));
}

#[test]
fn gone_threads_leave_and_it_round_trips() {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    panel.open(thread(3));
    panel.split(1, 2, Direction::Horizontal);
    panel.retain(|tab| *tab != thread(3));
    assert_eq!(panel.group_count(), 1);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes, thread(2)]);
    let json = serde_json::to_string(&panel).expect("serializes");
    let back: PanelTabs = serde_json::from_str(&json).expect("deserializes");
    assert_eq!(back, panel);
}

/// A panel full screen with the thread's own tab first, then Changes and thread 2, whose tab
/// is in front.
fn full_screen() -> PanelTabs {
    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    panel.set_shows_own(true);
    panel
}

/// The thread joins as the first tab, in the first group, and takes nothing's place.
#[test]
fn the_threads_tab_is_first_and_leaves_what_shows_in_front() {
    let panel = full_screen();
    assert_eq!(
        tabs_of(&panel, 1),
        [PanelTab::Own, PanelTab::Changes, thread(2)]
    );
    assert_eq!(panel.shown_tabs(), [&thread(2)]);

    let mut panel = PanelTabs::default();
    panel.open(PanelTab::Changes);
    panel.open(thread(2));
    // Changes' group is above the first one.
    assert!(panel.move_tab(1, 0, 1, TabDrop::Edge(NavDirection::Up)));
    panel.set_shows_own(true);
    assert_eq!(tabs_of(&panel, 2), [PanelTab::Own, PanelTab::Changes]);
    assert_eq!(panel.shown_tabs(), [&thread(2), &PanelTab::Changes]);
}

/// Dragged, it stays where it was put, for the next time the panel is full screen.
#[test]
fn the_threads_tab_keeps_its_place_beside_the_thread() {
    let mut panel = full_screen();
    assert!(panel.move_tab(1, 0, 1, TabDrop::Bar(2)));
    let order = [PanelTab::Changes, PanelTab::Own, thread(2)];
    assert_eq!(tabs_of(&panel, 1), order);
    assert!(panel.shows(&PanelTab::Own));

    // Beside the thread the tab next to it shows, and the bar has the others.
    panel.set_shows_own(false);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);
    assert_eq!(panel.drawn_tabs(1), [0, 2]);
    // One opened there goes after the one that shows.
    panel.open(thread(3));
    panel.keep_selected();
    panel.set_shows_own(true);
    assert_eq!(
        tabs_of(&panel, 1),
        [PanelTab::Changes, PanelTab::Own, thread(2), thread(3)]
    );
    assert!(panel.shows(&thread(3)));
}

/// What was in front beside the thread stays there as the thread joins, and shows beside it
/// again though the thread was in front meanwhile.
#[test]
fn full_screen_again_keeps_what_shows_in_front() {
    let mut panel = full_screen();
    panel.open(PanelTab::Own);
    panel.set_shows_own(false);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);
    panel.keep_selected();
    panel.set_shows_own(true);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);

    // Dragged in front along its line, and with the other closed there's the next one.
    assert!(panel.move_tab(1, 0, 1, TabDrop::Bar(3)));
    assert!(panel.shows(&PanelTab::Own));
    panel.set_shows_own(false);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);
    panel.remove(&thread(2));
    assert_eq!(panel.shown_tabs(), [&PanelTab::Changes]);
}

/// A group with only the thread's tab goes with it and comes back where it was, and what's
/// opened meanwhile goes to a group that shows.
#[test]
fn a_group_of_only_the_threads_tab_goes_and_comes_back() {
    let mut panel = full_screen();
    assert!(panel.split(1, 0, Direction::Vertical));
    assert_eq!(panel.group_count(), 2);
    let full_screen_root = panel.root().clone();
    panel.toggle_zoom(2);
    assert_eq!(panel.shown_tabs(), [&PanelTab::Own]);

    panel.set_shows_own(false);
    assert_eq!(panel.group_count(), 1);
    assert_eq!(panel.visible_groups(), [1]);
    assert_eq!(panel.focused(), 1);
    let Node::Split { first, second, .. } = panel.root() else {
        panic!("still split");
    };
    assert!(panel.draws_node(first) && !panel.draws_node(second));
    panel.open(thread(3));
    assert_eq!(
        tabs_of(&panel, 1),
        [PanelTab::Changes, thread(2), thread(3)]
    );

    panel.keep_selected();
    panel.set_shows_own(true);
    assert_eq!(panel.root(), &full_screen_root);
    assert_eq!(panel.shown_tabs(), [&thread(3), &PanelTab::Own]);
}

/// Until it's dragged the thread's tab is the first, also where another was dragged before it
/// while it wasn't drawn. Where it was put, it stays.
#[test]
fn dragging_beside_the_thread_leaves_its_tab_the_first() {
    for was_in_front in [false, true] {
        let mut panel = full_screen();
        if was_in_front {
            panel.open(PanelTab::Own);
        }
        panel.set_shows_own(false);
        assert!(panel.move_tab(1, 2, 1, TabDrop::Edge(NavDirection::Left)));
        assert_eq!(
            panel.shown_tabs(),
            [&PanelTab::Changes, &thread(2)],
            "each its half"
        );
        panel.keep_selected();
        panel.set_shows_own(true);
        assert_eq!(tabs_of(&panel, 2), [PanelTab::Own, thread(2)]);
        assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes]);
        assert_eq!(panel.shown_tabs(), [&PanelTab::Changes, &thread(2)]);
    }

    let mut panel = full_screen();
    assert!(panel.move_tab(1, 0, 1, TabDrop::Bar(3)));
    panel.set_shows_own(false);
    assert!(panel.move_tab(1, 1, 1, TabDrop::Edge(NavDirection::Up)));
    panel.set_shows_own(true);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes, PanelTab::Own]);
}

/// Neither its own ×, closing its group, nor closing every other tab takes the thread's.
#[test]
fn the_threads_tab_never_closes() {
    let mut panel = full_screen();
    panel.close_tab(1, 0);
    panel.remove(&PanelTab::Own);
    panel.retain(|_| true);
    assert!(panel.find(&PanelTab::Own).is_some());

    assert!(panel.split(1, 2, Direction::Horizontal));
    panel.close_group(1);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Own]);
    assert_eq!(panel.shown_tabs(), [&PanelTab::Own, &thread(2)]);

    panel.close_group(2);
    assert!(panel.is_empty(), "the thread doesn't count");
    assert!(panel.shown_tabs().is_empty());
    panel.open(thread(3));
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Own, thread(3)]);
    assert_eq!(panel.shown_tabs(), [&thread(3)]);
}

/// The thread's tab dragged into another group leaves its own, and beside the thread the group
/// it's in now is as it was.
#[test]
fn the_threads_tab_dragged_into_a_group_goes_in_with_its_tabs() {
    let mut panel = full_screen();
    assert!(panel.split(1, 2, Direction::Horizontal));
    panel.close_tab(1, 1);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Own]);
    assert!(panel.move_tab(1, 0, 2, TabDrop::Bar(1)));
    assert_eq!(panel.group_count(), 1);
    assert_eq!(tabs_of(&panel, 2), [thread(2), PanelTab::Own]);
    panel.set_shows_own(false);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);
    assert!(
        !panel.split(2, 0, Direction::Horizontal),
        "the only one that's drawn doesn't split"
    );
}

/// What was saved loads without the kinds of tabs and the fields that are gone, the selected
/// tab still selected and no group left empty.
#[test]
fn a_saved_panel_loads_without_what_is_gone() {
    let saved = serde_json::json!({
        "root": {"Split": {"direction": "Horizontal", "ratio": 0.5,
            "first": {"Pane": 1}, "second": {"Pane": 2}}},
        "focus": 2,
        "groups": [
            [1, {"tabs": [
                {"kind": "terminal"},
                {"kind": "changes"},
                {"kind": "thread", "machine": "local", "thread": 2},
            ], "selected": 2}],
            [2, {"tabs": [{"kind": "browser", "page": 4}], "selected": 0}],
        ],
        "is_open": true,
        "is_full_screen": true,
        "zoomed": null,
    });
    let mut panel: PanelTabs = serde_json::from_value(saved).expect("loads");
    panel.retain(|_| true);
    assert_eq!(panel.group_count(), 1);
    assert_eq!(tabs_of(&panel, 1), [PanelTab::Changes, thread(2)]);
    assert_eq!(panel.shown_tabs(), [&thread(2)]);
}

/// A group whose tabs are all of a kind that's gone doesn't stay for the thread's own tab, though
/// it's the first and the panel is full screen as the thread is first gone to.
#[test]
fn a_group_left_empty_isnt_the_threads() {
    let saved = serde_json::json!({
        "root": {"Split": {"direction": "Vertical", "ratio": 0.5,
            "first": {"Pane": 1}, "second": {"Pane": 2}}},
        "focus": 1,
        "groups": [
            [1, {"tabs": [{"kind": "terminal"}], "selected": 0}],
            [2, {"tabs": [{"kind": "changes"}], "selected": 0}],
        ],
        "zoomed": 1,
    });
    let mut panel: PanelTabs = serde_json::from_value(saved).expect("loads");
    panel.set_shows_own(true);
    panel.retain(|_| true);
    assert_eq!(panel.group_count(), 1);
    assert_eq!(tabs_of(&panel, 2), [PanelTab::Own, PanelTab::Changes]);
    assert_eq!(panel.shown_tabs(), [&PanelTab::Changes]);
}
