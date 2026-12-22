//! The spaces kept by themselves, with no server: tabs, panes and their places, saving and
//! loading.

use agentz_protocol::layout::{Direction, NavDirection};
use agentz_protocol::spaces::{PanePlace, PaneTerminal};

use super::*;

#[test]
fn numstat_sums_lines_and_skips_binary_files() {
    assert_eq!(
        super::sum_numstat("3\t1\ta.rs\n-\t-\tlogo.png\n10\t0\tb.rs\n"),
        (13, 1)
    );
}

fn shell(folder: &str) -> PaneContent {
    PaneContent::Terminal(PaneTerminal {
        folder: folder.into(),
        command: None,
    })
}

fn pane_ids(store: &SpaceStore, tab: TabId) -> Vec<PaneId> {
    let (space, tab) = store.tab_index(tab).expect("tab");
    store.spaces[space].tabs[tab].root.pane_ids()
}

fn beside(target: PaneLocation, edge: NavDirection) -> PanePlace {
    PanePlace::Beside {
        target: target.pane,
        edge,
    }
}

fn own_tab(space: SpaceId) -> PanePlace {
    PanePlace::Tab { space, index: None }
}

fn open(store: &mut SpaceStore, content: PaneContent, at: PanePlace) -> PaneLocation {
    store.open_pane(content, at).expect("open").0
}

/// The panes sharing `place`, in their tabs' order.
fn sharing(store: &SpaceStore, place: PaneId) -> Vec<PaneId> {
    let snapshot = store.snapshot();
    let (_, tab, _) = snapshot.pane(place).expect("the pane");
    tab.sharing(place).map(|pane| pane.id).collect()
}

#[test]
fn splitting_and_closing_panes() {
    use NavDirection::{Down, Right, Up};
    let mut store = SpaceStore::load(None);
    let first = store.create_space("/w".into(), None, shell("/w"));
    let second = open(&mut store, shell("/w"), beside(first, Right));
    let third = open(
        &mut store,
        PaneContent::Thread(ThreadId(9)),
        beside(second, Down),
    );
    assert_eq!(second.tab, first.tab);
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![first.pane, second.pane, third.pane]
    );

    store.swap_panes(first.pane, third.pane).expect("swap");
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![third.pane, second.pane, first.pane]
    );

    store
        .move_pane(third.pane, beside(first, Down))
        .expect("move");
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![second.pane, first.pane, third.pane]
    );
    store
        .move_pane(second.pane, beside(third, Up))
        .expect("move");
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![first.pane, second.pane, third.pane]
    );
    assert!(
        store.move_pane(first.pane, beside(first, Right)).is_err(),
        "a pane alone in its place isn't beside itself"
    );
    store.swap_panes(first.pane, third.pane).expect("swap back");

    store.set_split_ratio(first.tab, &[], 0.3).expect("ratio");
    let snapshot = store.snapshot();
    let (_, tab) = snapshot.tab(first.tab).expect("tab");
    assert!(matches!(tab.root, Node::Split { ratio, .. } if (ratio - 0.3).abs() < 1e-6));
    assert!(store.set_split_ratio(first.tab, &[false], 0.3).is_err());

    let closed = store.close_pane(second.pane).expect("close");
    assert_eq!(closed.id, second.pane);
    assert_eq!(pane_ids(&store, first.tab), vec![third.pane, first.pane]);

    // Gone threads take their panes with them.
    let closed = store.close_thread_panes(|_| false);
    assert_eq!(closed.len(), 1);
    assert_eq!(pane_ids(&store, first.tab), vec![first.pane]);

    // The last pane takes its tab, and leaves an empty one in the space, which takes the space.
    store.close_pane(first.pane).expect("close");
    let [space] = store.spaces() else {
        panic!("the space stays");
    };
    let [pane] = space.tabs[0].panes.as_slice() else {
        panic!("one empty pane");
    };
    assert_eq!(pane.content, PaneContent::Empty);
    let empty = pane.id;
    store.close_pane(empty).expect("close");
    assert!(store.spaces().is_empty());
}

#[test]
fn tabs_and_spaces() {
    let mut store = SpaceStore::load(None);
    let one = store.create_space("/one".into(), Some(ProjectId(4)), shell("/one"));
    let two = store.create_space("/two".into(), None, shell("/two"));
    let tab = open(&mut store, shell("/one"), own_tab(one.space));
    assert_eq!(tab.space, one.space);
    assert_eq!(store.spaces()[0].tabs.len(), 2);
    let between = open(
        &mut store,
        shell("/one"),
        PanePlace::Tab {
            space: one.space,
            index: Some(1),
        },
    );
    assert_eq!(store.spaces()[0].tabs[1].id, between.tab);
    store.close_tab(between.tab).expect("close");

    store.move_tab(tab.tab, 0).expect("move");
    assert_eq!(store.spaces()[0].tabs[0].id, tab.tab);
    store
        .rename_tab(tab.tab, Some("  build ".into()))
        .expect("rename");
    assert_eq!(store.spaces()[0].tabs[0].name.as_deref(), Some("build"));
    store.rename_tab(tab.tab, Some(" ".into())).expect("rename");
    assert_eq!(store.spaces()[0].tabs[0].name, None);

    store.move_space(two.space, 0).expect("move");
    assert_eq!(store.spaces()[0].id, two.space);
    store
        .rename_space(one.space, Some("Mine".into()))
        .expect("rename");
    assert_eq!(
        store.snapshot().space(one.space).expect("space").label(),
        "Mine"
    );
    assert_eq!(
        store.snapshot().space(two.space).expect("space").label(),
        "two"
    );

    let closed = store.close_tab(tab.tab).expect("close");
    assert_eq!(closed.len(), 1);
    let closed = store.close_space(one.space).expect("close");
    assert_eq!(closed.len(), 1);
    assert_eq!(store.spaces().len(), 1);
    assert!(store.close_space(one.space).is_err());
}

/// A pane goes to another tab, another workspace and a tab of its own, always itself.
#[test]
fn a_pane_moves_anywhere() {
    use NavDirection::{Left, Right};
    let mut store = SpaceStore::load(None);
    let first = store.create_space("/w".into(), None, shell("/w"));
    let second = open(&mut store, shell("/w"), own_tab(first.space));
    let other = store.create_space("/o".into(), None, shell("/o"));
    store
        .rename_tab(second.tab, Some("Server".into()))
        .expect("rename");

    // Its tab had only it, so the tab goes and its name comes along.
    let (at, closed) = store
        .move_pane(second.pane, beside(first, Left))
        .expect("move");
    assert_eq!((at.tab, at.pane, closed), (first.tab, second.pane, None));
    assert_eq!(pane_ids(&store, first.tab), vec![second.pane, first.pane]);
    assert_eq!(store.spaces()[0].tabs.len(), 1);

    // And back out to a tab of its own, first.
    let (at, _) = store
        .move_pane(
            second.pane,
            PanePlace::Tab {
                space: first.space,
                index: Some(0),
            },
        )
        .expect("move");
    assert_eq!(store.spaces()[0].tabs[0].id, at.tab);
    assert_eq!(store.spaces()[0].tabs[0].name.as_deref(), Some("Server"));

    // In place of another workspace's, which closes.
    let (at, closed) = store
        .move_pane(second.pane, PanePlace::InPlaceOf(other.pane))
        .expect("move");
    assert_eq!(at.tab, other.tab);
    assert_eq!(closed.map(|pane| pane.id), Some(other.pane));
    assert_eq!(pane_ids(&store, other.tab), vec![second.pane]);

    // The last one leaves an empty tab, and the workspace.
    store
        .move_pane(
            first.pane,
            PanePlace::Beside {
                target: second.pane,
                edge: Right,
            },
        )
        .expect("move");
    let space = &store.spaces()[0];
    assert_eq!(space.id, first.space);
    assert_eq!(space.tabs[0].panes[0].content, PaneContent::Empty);
    // What came with a pane that isn't there changes nothing.
    assert!(
        store
            .move_pane(first.pane, PanePlace::InPlaceOf(PaneId(999)))
            .is_err()
    );
    assert_eq!(pane_ids(&store, other.tab), vec![second.pane, first.pane]);
}

/// Several panes share a place, and the tree always names one that's there.
#[test]
fn panes_share_a_place_as_tabs() {
    let mut store = SpaceStore::load(None);
    let first = store.create_space("/w".into(), None, shell("/w"));
    let beside_it = open(&mut store, shell("/w"), beside(first, NavDirection::Right));
    let with_first = |index| PanePlace::With {
        target: first.pane,
        index,
    };
    let second = open(&mut store, shell("/a"), with_first(None));
    let third = open(&mut store, shell("/b"), with_first(Some(0)));
    assert_eq!(
        sharing(&store, first.pane),
        [third.pane, first.pane, second.pane]
    );
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![first.pane, beside_it.pane]
    );

    // The one the tree names closes: the next has the place.
    store.close_pane(first.pane).expect("close");
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![third.pane, beside_it.pane]
    );
    assert_eq!(sharing(&store, third.pane), [third.pane, second.pane]);

    // Swapped across places, each has the other's tabs beside it.
    store.swap_panes(third.pane, beside_it.pane).expect("swap");
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![beside_it.pane, third.pane]
    );
    assert_eq!(
        sharing(&store, beside_it.pane),
        [beside_it.pane, second.pane]
    );

    // One of several splits its own place.
    store
        .move_pane(
            beside_it.pane,
            PanePlace::Beside {
                target: beside_it.pane,
                edge: NavDirection::Down,
            },
        )
        .expect("move");
    assert_eq!(
        pane_ids(&store, first.tab),
        vec![second.pane, beside_it.pane, third.pane]
    );

    // An empty pane gives its place to what opens in it.
    let empty = open(&mut store, PaneContent::Empty, own_tab(first.space));
    let (opened, closed) = store
        .open_pane(
            shell("/c"),
            PanePlace::With {
                target: empty.pane,
                index: None,
            },
        )
        .expect("open");
    assert_eq!(closed.map(|pane| pane.id), Some(empty.pane));
    assert_eq!(pane_ids(&store, empty.tab), vec![opened.pane]);
}

/// The tabs move into a pane and back to the top, keeping every pane, its terminal's id and
/// the names the user gave.
#[test]
fn tabs_gather_in_a_pane_and_spread_again() {
    let mut store = SpaceStore::load(None);
    let first = store.create_space("/w".into(), None, shell("/w"));
    let split = open(&mut store, shell("/w"), beside(first, NavDirection::Right));
    let named = open(&mut store, shell("/a"), own_tab(first.space));
    let double = open(&mut store, shell("/b"), own_tab(first.space));
    let right = open(&mut store, shell("/b"), beside(double, NavDirection::Left));
    let empty = open(&mut store, PaneContent::Empty, own_tab(first.space));
    store
        .rename_tab(named.tab, Some("Server".into()))
        .expect("rename");

    let closed = store.gather_tabs(first.space, split.pane).expect("gather");
    assert_eq!(
        closed.iter().map(|pane| pane.id).collect::<Vec<_>>(),
        [empty.pane]
    );
    let tab = &store.spaces()[0].tabs[0];
    assert_eq!(store.spaces()[0].tabs.len(), 1);
    assert_eq!(tab.id, first.tab);
    assert_eq!(pane_ids(&store, first.tab), vec![first.pane, split.pane]);
    assert_eq!(
        sharing(&store, split.pane),
        [split.pane, named.pane, right.pane, double.pane]
    );
    let name = |store: &SpaceStore, pane| store.pane(pane).and_then(|pane| pane.name.clone());
    assert_eq!(name(&store, named.pane).as_deref(), Some("Server"));

    // Back at the top: what showed stays in its pane.
    store
        .spread_tabs(first.space, &[first.pane, right.pane])
        .expect("spread");
    let space = &store.spaces()[0];
    assert_eq!(pane_ids(&store, first.tab), vec![first.pane, right.pane]);
    let tabs: Vec<_> = space.tabs[1..]
        .iter()
        .map(|tab| (tab.root.pane_ids(), tab.name.as_deref()))
        .collect();
    assert_eq!(
        tabs,
        [
            (vec![split.pane], None),
            (vec![named.pane], Some("Server")),
            (vec![double.pane], None)
        ]
    );
    assert!(
        space
            .tabs
            .iter()
            .all(|tab| { tab.panes.iter().all(|pane| pane.shares.is_none()) })
    );
}

/// `spaces.json` as 0.7's server wrote it, before panes could share a place or show files:
/// everything comes back with its id, which its running terminal is known by.
#[test]
fn the_workspaces_view_s_spaces_load_unchanged() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("spaces.json");
    std::fs::write(&path, include_str!("tests/spaces-0.7.json")).expect("write");
    let mut store = SpaceStore::load(Some(path.clone()));
    let snapshot = store.snapshot();
    let [work, home] = snapshot.spaces.as_slice() else {
        panic!("both workspaces: {snapshot:?}");
    };
    assert_eq!((work.label(), home.label()), ("Work".into(), "me".into()));
    assert_eq!(work.project_id, Some(ProjectId(3)));
    let names: Vec<_> = work.tabs.iter().map(|tab| tab.name.as_deref()).collect();
    assert_eq!(names, [Some("Servers"), None]);
    assert_eq!(
        work.tabs[0].root.pane_ids(),
        [PaneId(3), PaneId(4), PaneId(5)]
    );
    assert!(matches!(
        work.tabs[0].root,
        Node::Split { direction: Direction::Horizontal, ratio, .. } if (ratio - 0.62).abs() < 1e-6
    ));
    let content = |pane| &snapshot.pane(PaneId(pane)).expect("the pane").2.content;
    assert_eq!(
        content(3),
        &PaneContent::Terminal(PaneTerminal {
            folder: "/Users/me/work".into(),
            command: Some("npm run dev".into()),
        })
    );
    assert_eq!(content(4), &shell("/Users/me/work/api"));
    assert_eq!(content(5), &PaneContent::Thread(ThreadId(12)));
    assert_eq!(content(7), &PaneContent::Thread(ThreadId(15)));
    assert_eq!(content(10), &shell("/Users/me"));

    // Ids go on from the saved ones, and what's written is read again.
    let opened = open(&mut store, shell("/new"), own_tab(home.id));
    assert_eq!((opened.pane, opened.tab), (PaneId(12), TabId(13)));
    drop(store);
    let again = SpaceStore::load(Some(path)).snapshot();
    assert_eq!(again.spaces[0], snapshot.spaces[0]);
    assert_eq!(again.spaces[1].tabs.len(), 2);
}

#[test]
fn runtime_state_counts_as_a_change_but_isnt_saved() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("spaces.json");
    {
        let mut store = SpaceStore::load(Some(path.clone()));
        let location = store.create_space("/w".into(), None, shell("/w"));
        let revision = store.revision();
        store.set_git(
            location.space,
            Some(SpaceGit {
                branch: Some("main".into()),
                ahead: 1,
                behind: 0,
                repository: Some("w".into()),
                checkout: Some("/w".into()),
                main_checkout: Some("/w".into()),
                ..SpaceGit::default()
            }),
        );
        store.set_pane_agent(
            location.pane,
            Some(PaneAgent {
                registry_agent: None,
                name: "Claude Code".into(),
                state: agentz_protocol::spaces::PaneAgentState::Working,
            }),
        );
        assert_eq!(store.revision(), revision + 2);
        store
            .open_pane(shell("/w"), beside(location, NavDirection::Down))
            .expect("split");
    }

    let mut store = SpaceStore::load(Some(path));
    let space = &store.spaces()[0];
    assert_eq!(space.git, None);
    assert!(space.tabs[0].panes.iter().all(|pane| pane.agent.is_none()));
    assert_eq!(space.tabs[0].panes.len(), 2);
    // Ids keep counting up from the saved ones.
    let highest = store
        .panes()
        .map(|(space, pane)| space.id.0.max(pane.id.0))
        .max()
        .expect("panes");
    let next = store.create_space("/x".into(), None, shell("/x"));
    assert!(next.space.0 > highest && next.pane.0 > highest);
}

#[test]
fn inconsistent_saved_tabs_are_dropped() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("spaces.json");
    let saved = SavedSpaces {
        next_id: 3,
        spaces: vec![Space {
            id: SpaceId(1),
            name: None,
            folder: "/w".into(),
            project_id: None,
            tabs: vec![Tab {
                id: TabId(2),
                name: None,
                root: Node::Pane(PaneId(7)),
                panes: Vec::new(),
            }],
            git: None,
            current: None,
        }],
    };
    std::fs::write(&path, serde_json::to_vec(&saved).expect("json")).expect("write");
    let store = SpaceStore::load(Some(path));
    assert!(store.spaces().is_empty());
}

#[test]
fn a_saved_name_equal_to_the_folders_is_automatic() {
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("spaces.json");
    {
        let mut store = SpaceStore::load(Some(path.clone()));
        let first = store.create_space("/work/app".into(), None, shell("/work/app"));
        let second = store.create_space("/work/lib".into(), None, shell("/work/lib"));
        store
            .rename_space(first.space, Some("app".into()))
            .expect("rename");
        store
            .rename_space(second.space, Some("Library".into()))
            .expect("rename");
    }
    let store = SpaceStore::load(Some(path));
    let names: Vec<Option<&str>> = store
        .spaces()
        .iter()
        .map(|space| space.name.as_deref())
        .collect();
    assert_eq!(names, [None, Some("Library")]);
}

#[test]
fn the_majority_of_tabs_picks_the_folder() {
    let folders = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(majority_folder(&[]), None);
    assert_eq!(
        majority_folder(&folders(&["/a", "/b", "/b"])),
        Some(&PathBuf::from("/b"))
    );
    // A tie goes to the earliest tab.
    assert_eq!(
        majority_folder(&folders(&["/a", "/b", "/b", "/a"])),
        Some(&PathBuf::from("/a"))
    );
    assert_eq!(
        majority_folder(&folders(&["/a", "/b"])),
        Some(&PathBuf::from("/a"))
    );
}

#[test]
fn ahead_behind_parses() {
    assert_eq!(parse_ahead_behind("2\t1\n"), Some((2, 1)));
    assert_eq!(parse_ahead_behind(""), None);
}

#[tokio::test]
async fn git_status_of_a_folder() {
    let directory = tempfile::tempdir().expect("tempdir");
    assert_eq!(space_git(directory.path()).await, None);
    crate::git::git(directory.path(), &["init", "-q", "-b", "trunk"], &[])
        .await
        .expect("init");
    let root = dunce::canonicalize(directory.path()).expect("canonical path");
    let name = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    assert_eq!(
        space_git(directory.path()).await,
        Some(SpaceGit {
            branch: Some("trunk".into()),
            ahead: 0,
            behind: 0,
            repository: name.clone(),
            checkout: Some(root.clone()),
            main_checkout: Some(root.clone()),
            ..SpaceGit::default()
        })
    );
    // Inside it, and in a worktree of it, the repository keeps its name.
    let inner = directory.path().join("inner");
    std::fs::create_dir(&inner).expect("inner folder");
    assert_eq!(space_git(&inner).await.and_then(|git| git.repository), name);
    let run = |args: &'static [&'static str]| {
        let folder = directory.path().to_path_buf();
        async move { crate::git::git(&folder, args, &[]).await.expect("git") }
    };
    run(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "first",
    ])
    .await;
    let worktrees = tempfile::tempdir().expect("tempdir");
    let worktree = worktrees.path().join("feature");
    crate::git::git(
        directory.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            &worktree.to_string_lossy(),
        ],
        &[],
    )
    .await
    .expect("worktree");
    // What isn't committed, and the last commit.
    std::fs::write(directory.path().join("new.txt"), "a\nb\n").expect("write");
    let git = space_git(directory.path()).await.expect("a repository");
    assert_eq!(git.changes.files, 1);
    assert_eq!(
        git.last_commit.map(|commit| commit.subject),
        Some("first".to_string())
    );
    let git = space_git(&worktree).await.expect("a repository");
    // A linked worktree, grouped under the main checkout.
    assert!(git.is_linked_worktree());
    assert_eq!(git.main_checkout.as_ref(), Some(&root));
    assert_eq!(
        (git.branch.as_deref(), git.repository),
        (Some("feature"), name)
    );
}
