//! The panel's blocks, as t3code's thread details has them (`threadDetailsItems.ts`,
//! `THREAD_DETAILS_BLOCKS`): each section is a block the user can move to another place and
//! hide or show in the panel's menu, in one of its three parts (`design/thread-panel-3`,
//! topics 3 A and 4 B): Top, the blocks that fill the rest, and Bottom, pinned to the foot.
//! The order, the choices and the parts are kept in the app's settings
//! (`AppSettings::thread_panel_order`, `thread_panel_items` and `thread_panel_parts`).
//!
//! A new block is one line in [`PANEL_BLOCKS`], naming the method that draws it.

use std::collections::BTreeMap;

use gpui::{AnyElement, Context, Entity, Window};
use ui::IconName;

use super::AgentView;
use crate::app_settings::{AppSettings, ThreadPanelPart};
use crate::thread_inspector::ThreadInspector;

/// Neighbors of one group share a section, as t3code's `group`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockGroup {
    /// Where the thread works: its machine and folder, and Open in.
    Workspace,
    /// Its branch, Commit and its changes.
    VersionControl,
    /// The thread's bars at the panel's foot: its context and its account's usage. The
    /// machine's load is a section of its own under them.
    Meters,
}

/// What a block is drawn from.
pub(crate) struct BlockInputs {
    pub is_new_thread: bool,
    /// The panel is a column as high as the thread, rather than a card as high as its blocks.
    pub is_docked: bool,
    pub inspector: Entity<ThreadInspector>,
}

/// Draws a block's content, or nothing when it has none for this thread.
pub(crate) type RenderBlock =
    fn(&AgentView, &BlockInputs, &mut Window, &mut Context<AgentView>) -> Option<AnyElement>;

pub(crate) struct PanelBlock {
    /// Kept in the settings, so never renamed.
    pub id: &'static str,
    /// Its name in the panel's menu.
    pub label: &'static str,
    /// Its icon in the panel's menu.
    pub icon: IconName,
    pub group: Option<BlockGroup>,
    /// Takes the room the panel has left, and scrolls (the agents and chats, which grow): the
    /// middle part, where only these go.
    pub fills: bool,
    /// It starts in Bottom, pinned to the panel's foot, rather than in Top.
    pub starts_in_bottom: bool,
    /// Hidden until the user shows it.
    pub starts_hidden: bool,
    pub render: RenderBlock,
}

/// The panel's blocks in their default order (the user's own layout, their word of December 31,
/// 2026).
pub(crate) const PANEL_BLOCKS: &[PanelBlock] = &[
    PanelBlock {
        id: "machine",
        label: "Machine and folder",
        icon: IconName::Laptop,
        group: Some(BlockGroup::Workspace),
        fills: false,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_machine_block,
    },
    PanelBlock {
        id: "machine_load",
        label: "Machine load",
        icon: IconName::Server,
        group: None,
        fills: false,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_machine_load_block,
    },
    PanelBlock {
        id: "open_in",
        label: "Open in editor",
        icon: IconName::ArrowUpRight,
        group: Some(BlockGroup::Workspace),
        fills: false,
        starts_in_bottom: false,
        starts_hidden: true,
        render: AgentView::render_open_in_block,
    },
    PanelBlock {
        id: "branch",
        label: "Branch",
        icon: IconName::GitBranch,
        group: Some(BlockGroup::VersionControl),
        fills: false,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_branch_block,
    },
    PanelBlock {
        id: "commit",
        label: "Commit",
        icon: IconName::GitCommit,
        group: Some(BlockGroup::VersionControl),
        fills: false,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_commit_block,
    },
    PanelBlock {
        id: "changes",
        label: "Changes",
        icon: IconName::Diff,
        group: Some(BlockGroup::VersionControl),
        fills: false,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_changes_block,
    },
    PanelBlock {
        id: "servers",
        label: "Servers",
        icon: IconName::ToolWeb,
        group: None,
        fills: false,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_servers_block,
    },
    PanelBlock {
        id: "terminals",
        label: "Terminals",
        icon: IconName::Terminal,
        group: None,
        fills: false,
        starts_in_bottom: false,
        starts_hidden: true,
        render: AgentView::render_terminals_block,
    },
    PanelBlock {
        id: "files",
        label: "Files",
        icon: IconName::Folder,
        group: None,
        fills: false,
        starts_in_bottom: false,
        starts_hidden: true,
        render: AgentView::render_files_block,
    },
    PanelBlock {
        id: "lineage",
        label: "Lineage",
        icon: IconName::Bot,
        group: None,
        fills: true,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_lineage_block,
    },
    PanelBlock {
        id: "chats",
        label: "Chats",
        icon: IconName::Chat,
        group: None,
        fills: true,
        starts_in_bottom: false,
        starts_hidden: false,
        render: AgentView::render_chats_block,
    },
    PanelBlock {
        id: "usage",
        label: "Usage limits",
        icon: IconName::Gauge,
        group: Some(BlockGroup::Meters),
        fills: false,
        starts_in_bottom: true,
        starts_hidden: false,
        render: AgentView::render_usage_block,
    },
    PanelBlock {
        id: "context",
        label: "Context window",
        icon: IconName::Compact,
        group: Some(BlockGroup::Meters),
        fills: false,
        starts_in_bottom: true,
        starts_hidden: false,
        render: AgentView::render_context_block,
    },
];

pub(crate) fn block(id: &str) -> Option<&'static PanelBlock> {
    PANEL_BLOCKS.iter().find(|block| block.id == id)
}

/// The saved order first; a block it never mentions, as one added later, keeps its default
/// neighbor (t3code's `resolveThreadDetailsOrder`).
pub(crate) fn resolve_order(saved: &[String]) -> Vec<&'static PanelBlock> {
    let mut order: Vec<&'static PanelBlock> = Vec::new();
    for id in saved {
        if let Some(block) = block(id)
            && !order.iter().any(|known| known.id == block.id)
        {
            order.push(block);
        }
    }
    for (index, block) in PANEL_BLOCKS.iter().enumerate() {
        if order.iter().any(|known| known.id == block.id) {
            continue;
        }
        let at = match index.checked_sub(1) {
            None => 0,
            Some(previous) => order
                .iter()
                .position(|known| known.id == PANEL_BLOCKS[previous].id)
                .map_or(order.len(), |position| position + 1),
        };
        order.insert(at, block);
    }
    order
}

/// The panel's parts, top to bottom, as its menu lists them (`design/thread-panel-3`, topic 4
/// B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Top,
    /// Lineage and Chats, which take the room left between Top and Bottom.
    Fills,
    /// Pinned to the panel's foot.
    Bottom,
}

impl Part {
    pub(crate) const ALL: [Self; 3] = [Self::Top, Self::Fills, Self::Bottom];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Fills => "Fills the rest",
            Self::Bottom => "Bottom",
        }
    }
}

fn default_part(block: &PanelBlock) -> ThreadPanelPart {
    if block.starts_in_bottom {
        ThreadPanelPart::Bottom
    } else {
        ThreadPanelPart::Top
    }
}

/// The part a block sits in: the user's choice, or its default. Lineage and Chats always fill
/// the rest.
pub(crate) fn part_of(block: &PanelBlock, parts: &BTreeMap<String, ThreadPanelPart>) -> Part {
    if block.fills {
        return Part::Fills;
    }
    match parts.get(block.id).copied().unwrap_or(default_part(block)) {
        ThreadPanelPart::Top => Part::Top,
        ThreadPanelPart::Bottom => Part::Bottom,
    }
}

/// Puts the block in Top or Bottom, keeping only a choice unlike its default, as the choices
/// of what's shown are kept. The middle part is only Lineage and Chats', so neither moves out
/// of it, and nothing else moves in.
fn set_part(parts: &mut BTreeMap<String, ThreadPanelPart>, block: &PanelBlock, part: Part) {
    let part = match part {
        Part::Fills => return,
        Part::Top => ThreadPanelPart::Top,
        Part::Bottom => ThreadPanelPart::Bottom,
    };
    if block.fills {
        return;
    }
    if part == default_part(block) {
        parts.remove(block.id);
    } else {
        parts.insert(block.id.to_string(), part);
    }
}

/// Where a dropped block lands beside its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Above,
    Below,
}

/// Where the dragged block would land on `target`, or nothing when it can't go there: on
/// itself, or between the middle part and the others. Within a part it lands below a block
/// when it moves down and above when it moves up (dnd-kit's `arrayMove`, as the panel has
/// always had it); from another part, on the half of the target the pointer is over, so it
/// can reach either end of the part it joins.
pub(crate) fn drop_place(
    settings: &AppSettings,
    dragged: &str,
    target: &str,
    over_lower_half: bool,
) -> Option<Place> {
    let (dragged_block, target_block) = (block(dragged)?, block(target)?);
    if dragged == target || dragged_block.fills != target_block.fills {
        return None;
    }
    let parts = &settings.thread_panel_parts;
    if part_of(dragged_block, parts) != part_of(target_block, parts) {
        return Some(if over_lower_half {
            Place::Below
        } else {
            Place::Above
        });
    }
    let order = resolve_order(&settings.thread_panel_order);
    let position = |id: &str| order.iter().position(|block| block.id == id);
    Some(if position(dragged) < position(target) {
        Place::Below
    } else {
        Place::Above
    })
}

/// Moves the dragged block beside `target`, into the target's part, and keeps the order and
/// the parts.
pub(crate) fn drop_block(settings: &mut AppSettings, dragged: &str, target: &str, place: Place) {
    let (Some(dragged_block), Some(target_block)) = (block(dragged), block(target)) else {
        return;
    };
    let order = resolve_order(&settings.thread_panel_order);
    settings.thread_panel_order = move_block(&order, dragged, target, place);
    let part = part_of(target_block, &settings.thread_panel_parts);
    set_part(&mut settings.thread_panel_parts, dragged_block, part);
}

/// Moves the dragged block into a part with nothing in it, from its empty slot.
pub(crate) fn drop_in_part(settings: &mut AppSettings, dragged: &str, part: Part) {
    if let Some(block) = block(dragged) {
        set_part(&mut settings.thread_panel_parts, block, part);
    }
}

/// The order with `id` moved above or below `target` (t3code's `moveThreadDetailsBlock`). The
/// default order saves as nothing.
pub(crate) fn move_block(
    order: &[&'static PanelBlock],
    id: &str,
    target: &str,
    place: Place,
) -> Vec<String> {
    let mut ids: Vec<&'static str> = order.iter().map(|block| block.id).collect();
    if id != target
        && let Some(from) = ids.iter().position(|known| *known == id)
    {
        let moved = ids.remove(from);
        if let Some(to) = ids.iter().position(|known| *known == target) {
            let at = match place {
                Place::Above => to,
                Place::Below => to + 1,
            };
            ids.insert(at, moved);
        } else {
            ids.insert(from, moved);
        }
    }
    if is_default_order(&ids) {
        return Vec::new();
    }
    ids.into_iter().map(str::to_string).collect()
}

fn is_default_order(ids: &[&str]) -> bool {
    ids.iter()
        .copied()
        .eq(PANEL_BLOCKS.iter().map(|block| block.id))
}

/// Whether the block shows: the user's choice, or its default.
pub(crate) fn is_shown(block: &PanelBlock, choices: &BTreeMap<String, bool>) -> bool {
    choices
        .get(block.id)
        .copied()
        .unwrap_or(!block.starts_hidden)
}

/// Keeps only the choices unlike the block's default (t3code's `setThreadDetailsItem`).
pub(crate) fn set_shown(choices: &mut BTreeMap<String, bool>, block: &PanelBlock, shown: bool) {
    if shown == !block.starts_hidden {
        choices.remove(block.id);
    } else {
        choices.insert(block.id.to_string(), shown);
    }
}

/// Whether "Reset to Default" has nothing to reset: the order, the parts and the blocks shown
/// are the default ones.
pub(crate) fn is_default(settings: &AppSettings) -> bool {
    is_default_order(
        &resolve_order(&settings.thread_panel_order)
            .iter()
            .map(|block| block.id)
            .collect::<Vec<_>>(),
    ) && PANEL_BLOCKS.iter().all(|block| {
        is_shown(block, &settings.thread_panel_items) != block.starts_hidden
            && part_of(block, &settings.thread_panel_parts) == part_of(block, &BTreeMap::new())
    })
}

/// Brings back the default order, parts and blocks.
pub(crate) fn reset(settings: &mut AppSettings) {
    settings.thread_panel_order.clear();
    settings.thread_panel_items.clear();
    settings.thread_panel_parts.clear();
}

/// Shows the blocks that start hidden too, for tests of what they do.
#[cfg(test)]
pub(crate) fn show_every_block(cx: &mut gpui::VisualTestContext) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| {
                    for block in PANEL_BLOCKS {
                        set_shown(&mut settings.thread_panel_items, block, true);
                    }
                },
                cx,
            )
        })
    });
    cx.run_until_parked();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(order: &[&'static PanelBlock]) -> Vec<&'static str> {
        order.iter().map(|block| block.id).collect()
    }

    fn default_ids() -> Vec<&'static str> {
        PANEL_BLOCKS.iter().map(|block| block.id).collect()
    }

    #[test]
    fn ids_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for block in PANEL_BLOCKS {
            assert!(seen.insert(block.id), "{} twice", block.id);
        }
    }

    #[test]
    fn the_saved_order_comes_first_and_new_blocks_keep_their_neighbor() {
        assert_eq!(ids(&resolve_order(&[])), default_ids());
        // A saved order from before "chats" existed, with an unknown id and a repeat.
        let saved: Vec<String> = [
            "usage", "lineage", "gone", "machine", "open_in", "branch", "commit", "changes",
            "servers", "context", "usage",
        ]
        .map(str::to_string)
        .to_vec();
        assert_eq!(
            ids(&resolve_order(&saved)),
            vec![
                "usage",
                "lineage",
                "chats",
                "machine",
                "machine_load",
                "open_in",
                "branch",
                "commit",
                "changes",
                "servers",
                "terminals",
                "files",
                "context"
            ]
        );
    }

    #[test]
    fn a_block_moves_above_or_below_its_target() {
        let order = resolve_order(&[]);
        let moved = move_block(&order, "machine", "branch", Place::Below);
        assert_eq!(
            &moved[..5],
            &["machine_load", "open_in", "branch", "machine", "commit"].map(str::to_string)
        );
        let moved = move_block(&order, "usage", "servers", Place::Above);
        assert_eq!(
            &moved[5..9],
            &["changes", "usage", "servers", "terminals"].map(str::to_string)
        );
        // Back where it was saves as the default.
        let order = resolve_order(&moved);
        assert!(move_block(&order, "usage", "context", Place::Above).is_empty());
    }

    /// Within a part a block lands as dnd-kit's `arrayMove` puts it; from another part, on
    /// the pointer's half of the target; Lineage and Chats stay among themselves.
    #[test]
    fn where_a_dragged_block_lands() {
        let settings = AppSettings::default();
        let place = |dragged, target, lower| drop_place(&settings, dragged, target, lower);
        assert_eq!(place("machine", "branch", false), Some(Place::Below));
        assert_eq!(place("branch", "machine", true), Some(Place::Above));
        assert_eq!(place("branch", "usage", false), Some(Place::Above));
        assert_eq!(place("branch", "usage", true), Some(Place::Below));
        assert_eq!(place("chats", "lineage", true), Some(Place::Above));
        assert_eq!(place("branch", "branch", true), None);
        assert_eq!(place("lineage", "usage", true), None);
        assert_eq!(place("branch", "chats", true), None);
    }

    /// A block dropped among Bottom's joins Bottom, at its place there; one dropped among
    /// Top's joins Top, and a meter there is the default no longer.
    #[test]
    fn a_dropped_block_joins_its_targets_part() {
        let mut settings = AppSettings::default();
        let branch = block("branch").expect("branch");
        drop_block(&mut settings, "branch", "context", Place::Below);
        assert_eq!(part_of(branch, &settings.thread_panel_parts), Part::Bottom);
        assert_eq!(
            settings.thread_panel_order.last().map(String::as_str),
            Some("branch")
        );
        assert!(!is_default(&settings));

        drop_block(&mut settings, "branch", "commit", Place::Above);
        assert!(settings.thread_panel_parts.is_empty());
        assert!(is_default(&settings));

        let usage = block("usage").expect("usage");
        drop_block(&mut settings, "usage", "servers", Place::Below);
        assert_eq!(part_of(usage, &settings.thread_panel_parts), Part::Top);
        assert_eq!(
            settings.thread_panel_parts.get("usage"),
            Some(&ThreadPanelPart::Top)
        );
        reset(&mut settings);
        assert!(is_default(&settings));

        // Into an empty part from its slot; never into the middle.
        drop_in_part(&mut settings, "machine", Part::Bottom);
        assert_eq!(
            part_of(
                block("machine").expect("machine"),
                &settings.thread_panel_parts
            ),
            Part::Bottom
        );
        drop_in_part(&mut settings, "servers", Part::Fills);
        drop_in_part(&mut settings, "lineage", Part::Bottom);
        assert_eq!(settings.thread_panel_parts.len(), 1);
    }

    #[test]
    fn only_choices_unlike_the_default_are_kept() {
        let mut settings = AppSettings::default();
        let servers = block("servers").expect("servers");
        set_shown(&mut settings.thread_panel_items, servers, false);
        assert_eq!(settings.thread_panel_items.get("servers"), Some(&false));
        assert!(!is_shown(servers, &settings.thread_panel_items));
        assert!(!is_default(&settings));
        set_shown(&mut settings.thread_panel_items, servers, true);
        assert!(settings.thread_panel_items.is_empty());
        assert!(is_default(&settings));
        // One that starts hidden is kept once it's shown.
        let terminals = block("terminals").expect("terminals");
        assert!(!is_shown(terminals, &settings.thread_panel_items));
        set_shown(&mut settings.thread_panel_items, terminals, true);
        assert_eq!(settings.thread_panel_items.get("terminals"), Some(&true));
        assert!(!is_default(&settings));
        set_shown(&mut settings.thread_panel_items, terminals, false);
        assert!(settings.thread_panel_items.is_empty());
        // The layout this default was made from, as it was saved before, is the default.
        settings.thread_panel_order = default_ids().into_iter().map(str::to_string).collect();
        settings.thread_panel_items = ["files", "open_in", "terminals"]
            .map(|id| (id.to_string(), false))
            .into();
        settings.thread_panel_parts = [("machine_load".to_string(), ThreadPanelPart::Top)].into();
        assert!(is_default(&settings));
        settings.thread_panel_order = vec!["usage".to_string(), "machine".to_string()];
        assert!(!is_default(&settings));
    }
}
