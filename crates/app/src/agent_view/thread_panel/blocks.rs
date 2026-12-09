//! The panel's blocks, as t3code's thread details has them (`threadDetailsItems.ts`,
//! `THREAD_DETAILS_BLOCKS`): each section is a block the user can drag to another place and
//! hide or show from "Choose what to show". The order and the choices are kept in the app's
//! settings (`AppSettings::thread_panel_order` and `thread_panel_items`).
//!
//! A new block is one line in [`PANEL_BLOCKS`], naming the method that draws it.

use std::collections::BTreeMap;

use gpui::{AnyElement, Context, Entity, Window};

use super::AgentView;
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
    pub inspector: Entity<ThreadInspector>,
}

/// Draws a block's content, or nothing when it has none for this thread.
pub(crate) type RenderBlock =
    fn(&AgentView, &BlockInputs, &mut Window, &mut Context<AgentView>) -> Option<AnyElement>;

pub(crate) struct PanelBlock {
    /// Kept in the settings, so never renamed.
    pub id: &'static str,
    /// Its name in "Choose what to show" and while it's dragged.
    pub label: &'static str,
    pub group: Option<BlockGroup>,
    /// Takes the room the panel has left, and scrolls (the agents and chats, which grow).
    pub fills: bool,
    /// Sits at the panel's foot while it's among the last blocks, as the meters do.
    pub at_foot: bool,
    /// Its first row leads with an icon, which drags the block as its grip does.
    pub leads_with_icon: bool,
    /// Shown until the user hides it.
    pub shown_by_default: bool,
    pub render: RenderBlock,
}

/// The panel's blocks in their default order.
pub(crate) const PANEL_BLOCKS: &[PanelBlock] = &[
    PanelBlock {
        id: "machine",
        label: "Machine and folder",
        group: Some(BlockGroup::Workspace),
        fills: false,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_machine_block,
    },
    PanelBlock {
        id: "open_in",
        label: "Open in editor",
        group: Some(BlockGroup::Workspace),
        fills: false,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_open_in_block,
    },
    PanelBlock {
        id: "branch",
        label: "Branch",
        group: Some(BlockGroup::VersionControl),
        fills: false,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_branch_block,
    },
    PanelBlock {
        id: "commit",
        label: "Commit",
        group: Some(BlockGroup::VersionControl),
        fills: false,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_commit_block,
    },
    PanelBlock {
        id: "changes",
        label: "Changes",
        group: Some(BlockGroup::VersionControl),
        fills: false,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_changes_block,
    },
    PanelBlock {
        id: "servers",
        label: "Servers",
        group: None,
        fills: false,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_servers_block,
    },
    PanelBlock {
        id: "lineage",
        label: "Lineage",
        group: None,
        fills: true,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_lineage_block,
    },
    PanelBlock {
        id: "chats",
        label: "Chats",
        group: None,
        fills: true,
        at_foot: false,
        leads_with_icon: true,
        shown_by_default: true,
        render: AgentView::render_chats_block,
    },
    PanelBlock {
        id: "context",
        label: "Context window",
        group: Some(BlockGroup::Meters),
        fills: false,
        at_foot: true,
        leads_with_icon: false,
        shown_by_default: true,
        render: AgentView::render_context_block,
    },
    PanelBlock {
        id: "usage",
        label: "Usage limits",
        group: Some(BlockGroup::Meters),
        fills: false,
        at_foot: true,
        leads_with_icon: false,
        shown_by_default: true,
        render: AgentView::render_usage_block,
    },
    PanelBlock {
        id: "machine_load",
        label: "Machine load",
        group: None,
        fills: false,
        at_foot: true,
        leads_with_icon: false,
        shown_by_default: true,
        render: AgentView::render_machine_load_block,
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

/// The order with `id` moved to where `target` is: below it when it moves down, above it when
/// it moves up (t3code's `moveThreadDetailsBlock`, dnd-kit's `arrayMove`). The default order
/// saves as nothing.
pub(crate) fn move_block(order: &[&'static PanelBlock], id: &str, target: &str) -> Vec<String> {
    let mut ids: Vec<&'static str> = order.iter().map(|block| block.id).collect();
    if let (Some(from), Some(to)) = (
        ids.iter().position(|known| *known == id),
        ids.iter().position(|known| *known == target),
    ) {
        let moved = ids.remove(from);
        ids.insert(to, moved);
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
        .unwrap_or(block.shown_by_default)
}

/// Keeps only choices that differ from the default, so a later default reaches everyone else
/// (t3code's `setThreadDetailsItem`).
pub(crate) fn set_shown(choices: &mut BTreeMap<String, bool>, block: &PanelBlock, shown: bool) {
    if shown == block.shown_by_default {
        choices.remove(block.id);
    } else {
        choices.insert(block.id.to_string(), shown);
    }
}

/// Whether "Reset to default" has nothing to reset.
pub(crate) fn is_default(order: &[String], choices: &BTreeMap<String, bool>) -> bool {
    is_default_order(
        &resolve_order(order)
            .iter()
            .map(|block| block.id)
            .collect::<Vec<_>>(),
    ) && PANEL_BLOCKS
        .iter()
        .all(|block| is_shown(block, choices) == block.shown_by_default)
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
                "machine_load",
                "lineage",
                "chats",
                "machine",
                "open_in",
                "branch",
                "commit",
                "changes",
                "servers",
                "context"
            ]
        );
    }

    #[test]
    fn a_block_moves_to_its_targets_place() {
        let order = resolve_order(&[]);
        // Down: below the target.
        let moved = move_block(&order, "machine", "branch");
        assert_eq!(
            &moved[..4],
            &["open_in", "branch", "machine", "commit"].map(str::to_string)
        );
        // Up: above it.
        let moved = move_block(&order, "usage", "servers");
        assert_eq!(
            &moved[4..8],
            &["changes", "usage", "servers", "lineage"].map(str::to_string)
        );
        // Back where it was saves as the default.
        let order = resolve_order(&moved);
        assert!(move_block(&order, "usage", "context").is_empty());
    }

    #[test]
    fn only_choices_unlike_the_default_are_kept() {
        let mut choices = BTreeMap::new();
        let servers = block("servers").expect("servers");
        set_shown(&mut choices, servers, false);
        assert_eq!(choices.get("servers"), Some(&false));
        assert!(!is_shown(servers, &choices));
        assert!(!is_default(&[], &choices));
        set_shown(&mut choices, servers, true);
        assert!(choices.is_empty());
        assert!(is_default(&[], &choices));
        // A saved order that resolves to the default is the default.
        assert!(is_default(&["usage".to_string()], &choices));
        assert!(!is_default(
            &["usage".to_string(), "machine".to_string()],
            &choices
        ));
    }
}
