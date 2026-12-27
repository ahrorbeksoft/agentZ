//! What holds of a panel's tabs whatever is done to them, in any order, beside the thread and
//! full screen: none is lost or doubled, the thread's own never closes, the split tree has the
//! groups there are, and what each group shows is there to show.

use std::collections::HashSet;

use super::*;

/// Numbers that differ from step to step and are the same each run (splitmix64).
struct Rolls(u64);

impl Rolls {
    /// One below `end`, which isn't 0.
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut roll = self.0;
        roll = (roll ^ (roll >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        roll = (roll ^ (roll >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((roll ^ (roll >> 31)) % end as u64) as usize
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> Option<T> {
        (!of.is_empty()).then(|| of[self.below(of.len())])
    }
}

/// A panel as the shell has it (`Shell::update_tabs_of`), and what should be in it.
struct Checked {
    panel: PanelTabs,
    is_full: bool,
    /// The tabs opened and not closed since.
    open: HashSet<PanelTab>,
    /// The thread's own has joined the others, and where it is was the user's to say since.
    has_own: bool,
    is_own_placed: bool,
}

impl Checked {
    /// A tab that's drawn, by its group and its place there. With nothing opened there's no
    /// panel, and the thread shows as itself.
    fn drawn(&self, rolls: &mut Rolls) -> Option<(u64, usize)> {
        if self.panel.is_empty() {
            return None;
        }
        let group = rolls.one(&self.panel.visible_groups())?;
        Some((group, rolls.one(&self.panel.drawn_tabs(group))?))
    }

    fn tab(&self, group: u64, index: usize) -> PanelTab {
        self.panel.group(group).expect("the group").tabs[index].clone()
    }

    /// Does something, said for the output of a test that fails.
    fn step(&mut self, rolls: &mut Rolls) {
        let host = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(1),
        };
        let tabs = [
            PanelTab::Changes,
            thread(2),
            thread(3),
            thread(4),
            PanelTab::terminal(host, 1),
            PanelTab::file(MachineId::Local, std::path::Path::new("/demo/pay.ts")),
        ];
        let tab = tabs[rolls.below(tabs.len())].clone();
        let step = rolls.below(14);
        match (step, self.drawn(rolls)) {
            (0..=2, _) => {
                println!("open {tab:?}");
                self.panel.open(tab.clone());
                assert!(self.panel.shows(&tab), "opened, it shows");
                self.open.insert(tab);
            }
            (3, _) => {
                println!("toggle {tab:?}");
                let shown = self.panel.shows(&tab);
                self.panel.toggle(tab.clone());
                assert_ne!(self.panel.shows(&tab), shown);
                if shown {
                    self.open.remove(&tab);
                } else {
                    self.open.insert(tab);
                }
            }
            (4, _) => {
                println!("fill");
                if self.panel.is_empty() {
                    self.open.insert(PanelTab::Changes);
                    self.has_own = true;
                }
                self.panel.fill(PanelTab::Changes);
            }
            (5, _) => {
                println!("{tab:?} is gone");
                self.panel.retain(|kept| *kept != tab);
                self.open.remove(&tab);
            }
            (6, _) => {
                self.is_full = !self.is_full;
                println!("full screen: {}", self.is_full);
                let shown: Vec<PanelTab> = self.panel.shown_tabs().into_iter().cloned().collect();
                if self.is_full {
                    self.panel.keep_selected();
                }
                self.panel.set_shows_own(self.is_full);
                if self.is_full {
                    self.has_own = true;
                    let now = self.panel.shown_tabs();
                    assert!(shown.iter().all(|tab| now.contains(&tab)), "still in front");
                }
            }
            (7, Some((group, index))) => {
                println!("select {index} of {group}");
                self.panel.select(group, index);
                assert!(
                    self.panel.shows(&self.tab(group, index)),
                    "picked, it shows"
                );
                assert_eq!(self.panel.focused(), group);
            }
            (8, Some((group, index))) => {
                println!("close {index} of {group}");
                self.open.remove(&self.tab(group, index));
                self.panel.close_tab(group, index);
            }
            (9, Some((group, _))) => {
                println!("close group {group}");
                for tab in &self.panel.group(group).expect("the group").tabs {
                    self.open.remove(tab);
                }
                self.panel.close_group(group);
            }
            (10, Some((group, _))) => {
                println!("zoom {group}");
                self.panel.toggle_zoom(group);
                assert_eq!(self.panel.focused(), group);
            }
            (_, Some((from, index))) => {
                let Some((to, at)) = self.drawn(rolls) else {
                    return;
                };
                let edges = [
                    NavDirection::Left,
                    NavDirection::Right,
                    NavDirection::Up,
                    NavDirection::Down,
                ];
                let drop = match rolls.below(6) {
                    edge @ 0..=3 => TabDrop::Edge(edges[edge]),
                    after => TabDrop::Bar(at + after - 4),
                };
                println!("move {index} of {from} to {drop:?} of {to}");
                let tab = self.tab(from, index);
                let is_alone = from == to && self.panel.drawn_tabs(to).len() < 2;
                let has_moved = self.panel.move_tab(from, index, to, drop);
                assert_eq!(has_moved, !is_alone || matches!(drop, TabDrop::Bar(_)));
                assert!(!has_moved || self.panel.shows(&tab), "moved, it shows");
                self.is_own_placed |= has_moved && self.is_full;
            }
            (_, None) => {}
        }
    }

    fn check(&self) {
        let panel = &self.panel;
        let tabs: Vec<PanelTab> = panel.tabs().map(|(_, tab)| tab.clone()).collect();
        let distinct: HashSet<PanelTab> = tabs.iter().cloned().collect();
        assert_eq!(tabs.len(), distinct.len(), "none twice");
        let mut expected = self.open.clone();
        if self.has_own {
            expected.insert(PanelTab::Own);
        }
        assert_eq!(distinct, expected, "none lost");

        let mut panes: Vec<u64> = panel.layout().pane_ids().iter().map(|id| id.0).collect();
        let first = panes[0];
        panes.sort_unstable();
        let mut groups: Vec<u64> = panel.groups.iter().map(|(id, _)| *id).collect();
        groups.sort_unstable();
        assert_eq!(panes, groups, "the tree has the groups");
        assert!(panes.windows(2).all(|pair| pair[0] != pair[1]));
        assert!(panes.contains(&panel.focus.0));
        for (id, group) in &panel.groups {
            assert!(!group.tabs.is_empty() || groups.len() == 1, "{id} is empty");
        }

        let is_drawn = |tab: &PanelTab| self.is_full || *tab != PanelTab::Own;
        let visible = panel.visible_groups();
        for id in &visible {
            let selected = panel.selected(*id).expect("it shows one");
            assert!(panel.drawn_tabs(*id).contains(&selected));
            assert!(panel.selected_tab(*id).is_some_and(is_drawn));
        }
        assert_eq!(visible.is_empty(), !tabs.iter().any(is_drawn));
        assert_eq!(panel.is_empty(), self.open.is_empty());
        assert_eq!(panel.shown_tabs().is_empty(), self.open.is_empty());
        if !visible.is_empty() {
            assert!(!panel.drawn_tabs(panel.focused()).is_empty());
        }
        if self.has_own && !self.is_own_placed {
            assert_eq!(panel.find(&PanelTab::Own), Some((first, 0)), "still first");
        }
    }
}

#[test]
fn nothing_is_lost_whatever_is_done() {
    for seed in 0..400 {
        println!("seed {seed}");
        let mut rolls = Rolls(seed);
        let mut checked = Checked {
            panel: PanelTabs::default(),
            is_full: false,
            open: HashSet::new(),
            has_own: false,
            is_own_placed: false,
        };
        for _ in 0..80 {
            // As the shell does around each change, which it keeps as it is beside the thread.
            checked.panel.set_shows_own(checked.is_full);
            checked.step(&mut rolls);
            checked.check();
            checked.panel.set_shows_own(false);
            if rolls.below(8) == 0 {
                let saved = serde_json::to_string(&checked.panel).expect("serializes");
                checked.panel = serde_json::from_str(&saved).expect("deserializes");
            }
        }
    }
}
