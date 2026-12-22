//! What an empty pane offers, with and without a project picked, and a window with no
//! workspace.

use gpui::Modifiers;

use super::*;
use crate::machines::{Machines, Scope};

fn empty_beside_shells() -> SpacesSnapshot {
    spaces_of([PaneContent::Empty, new_shell(), new_shell()])
}

fn pick_first_project(cx: &mut gpui::VisualTestContext) {
    cx.update(|_, cx| {
        let machines = Machines::global(cx);
        let key = machines
            .read(cx)
            .project_groups(cx)
            .into_iter()
            .find(|group| group.name() == "demo")
            .expect("demo is a project")
            .key;
        Machines::set_scope(Scope::Group(key), cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn without_a_project_an_empty_pane_lists_them(cx: &mut TestAppContext) {
    let (_, client, cx) = workspace_with(empty_beside_shells(), cx);
    add_threads(&client, cx);
    assert!(cx.debug_bounds("empty-pane-3").is_some());
    assert!(cx.debug_bounds("empty-pane-3-New Terminal").is_some());
    assert!(cx.debug_bounds("empty-pane-3-New Thread").is_none());
    let demo = bounds(cx, "empty-pane-3-project-demo");
    cx.simulate_click(demo.center(), Modifiers::none());
    cx.run_until_parked();
    // Picked, as in the title bar, it has what a project's pane can show.
    for link in ["New Thread", "Browse Files", "New Terminal", "Changes"] {
        let id: &'static str = Box::leak(format!("empty-pane-3-{link}").into_boxed_str());
        assert!(cx.debug_bounds(id).is_some(), "{link}");
    }
    assert!(cx.debug_bounds("empty-pane-3-project-demo").is_none());
}

/// A recent thread opens in the pane itself, and so does a terminal, in the project's folder.
#[gpui::test]
fn what_is_picked_in_an_empty_pane_opens_in_it(cx: &mut TestAppContext) {
    let (_, client, cx) = workspace_with(empty_beside_shells(), cx);
    add_threads(&client, cx);
    pick_first_project(cx);
    assert!(
        cx.debug_bounds("empty-pane-3-thread-6").is_none(),
        "api's thread isn't demo's"
    );
    let thread = bounds(cx, "empty-pane-3-thread-5");
    cx.simulate_click(thread.center(), Modifiers::none());
    cx.run_until_parked();
    let terminal = bounds(cx, "empty-pane-3-New Terminal");
    cx.simulate_click(terminal.center(), Modifiers::none());
    cx.run_until_parked();
    let set = |content| {
        Request::Spaces(SpaceRequest::SetPaneContent {
            pane: PaneId(3),
            content,
        })
    };
    assert_eq!(
        sent_space_requests(&client, cx),
        [
            set(PaneContent::Thread(projects::ThreadId(5))),
            set(PaneContent::Terminal(PaneTerminal {
                folder: PathBuf::from("/tmp/demo"),
                command: None,
            })),
        ]
    );
}

#[gpui::test]
fn with_no_workspace_a_thread_makes_one_in_its_project(cx: &mut TestAppContext) {
    let (_, client, cx) = workspace_with(SpacesSnapshot::default(), cx);
    add_threads(&client, cx);
    assert!(cx.debug_bounds("no-workspace").is_some());
    pick_first_project(cx);
    let thread = bounds(cx, "no-workspace-thread-5");
    cx.simulate_click(thread.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        sent_space_requests(&client, cx),
        [Request::Spaces(SpaceRequest::CreateSpace {
            folder: PathBuf::from("/tmp/demo"),
            project_id: Some(projects::ProjectId(1)),
            content: PaneContent::Thread(projects::ThreadId(5)),
        })]
    );
}
