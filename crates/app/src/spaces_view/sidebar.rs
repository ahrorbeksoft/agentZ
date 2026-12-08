//! The Workspaces sidebar: its header, its search, and its list of workspaces by machine,
//! with worktrees grouped under their main checkout as herdr groups them.

use std::path::{Path, PathBuf};
use std::time::Instant;

use agentz_protocol::spaces::{Space, SpaceId};
use collections::{HashMap, HashSet};
use gpui::{AnyElement, App, Context, DragMoveEvent, Window, anchored, deferred};
use ui::{PopoverMenu, Tooltip, WithScrollbar as _, prelude::*};

use super::space_drag::DraggedSpace;
use super::{NewWorkspace, SEARCH_KEY_CONTEXT, SpaceKey, SpacesView};
use crate::OpenSettings;
use crate::agent_view::TOOLBAR_HEIGHT;
use crate::machines::MachineId;
use crate::new_space_picker::NewSpacePicker;
use crate::sidebar::{SIDEBAR_WIDTH, render_footer_item};
use crate::slide_drag::render_raised_rows;

impl SpacesView {
    /// Every workspace in the order the list shows them: while a row is dragged, or after it's
    /// dropped until the server has moved it, its machine's in that order.
    pub(super) fn shown_spaces(&self, cx: &App) -> Vec<(MachineId, Space)> {
        let mut spaces = self.all_spaces(cx);
        let (machine, order) = match (&self.space_drag, &self.dropped_space_order) {
            (Some(drag), _) => (drag.machine, drag.shown()),
            (_, Some(dropped)) => (dropped.machine, dropped.spaces.clone()),
            _ => return spaces,
        };
        // The machine's workspaces take each other's places in the list.
        let places: Vec<usize> = (0..spaces.len())
            .filter(|index| spaces[*index].0 == machine)
            .collect();
        let mut theirs: Vec<Space> = places
            .iter()
            .map(|index| spaces[*index].1.clone())
            .collect();
        theirs.sort_by_key(|space| {
            order
                .iter()
                .position(|id| *id == space.id)
                .unwrap_or(usize::MAX)
        });
        for (index, space) in places.into_iter().zip(theirs) {
            spaces[index].1 = space;
        }
        spaces
    }

    /// The sidebar's rows: the workspaces in their groups, or those the search matches.
    pub(super) fn sidebar_entries(&self, cx: &App) -> Vec<SpaceEntry> {
        let query = self.search.read(cx).text().trim().to_lowercase();
        let spaces = self.shown_spaces(cx);
        if query.is_empty() {
            space_entries(
                spaces,
                |machine, space| self.group_membership(machine, space, cx),
                &self.collapsed_groups,
                self.active_space,
            )
        } else {
            // Search matches rows wherever they are; groups would hide them.
            space_entries(spaces, |_, _| None, &HashSet::default(), None)
                .into_iter()
                .filter(|entry| matches_space(&entry.space, &query))
                .collect()
        }
    }

    pub(super) fn render_sidebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let has_remotes = self.machines.read(cx).has_remotes();
        let has_spaces = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .any(|client| !client.read(cx).spaces().spaces.is_empty());
        let entries = self.sidebar_entries(cx);
        let drag = self.space_drag.as_ref();
        // Which dragged rows each workspace's row moves with.
        let leads: HashMap<SpaceId, SpaceId> = drag
            .map(|drag| {
                drag.blocks
                    .iter()
                    .flat_map(|(lead, block)| block.iter().map(|space| (*space, *lead)))
                    .collect()
            })
            .unwrap_or_default();
        let now = Instant::now();
        let mut is_sliding = false;
        let mut raised_rows = Vec::new();
        let rows: Vec<AnyElement> = entries
            .iter()
            .map(|entry| {
                let row = self.render_space_row(entry, false, cx);
                let Some((drag, lead)) = drag
                    .filter(|drag| drag.machine == entry.machine)
                    .zip(leads.get(&entry.space.id))
                else {
                    return row;
                };
                if *lead == drag.slide.item {
                    raised_rows.push(self.render_space_row(entry, true, cx));
                    // Its place in the list, kept while it's held above.
                    return div()
                        .debug_selector(|| "dragged-row-place".into())
                        .invisible()
                        .child(row)
                        .into_any_element();
                }
                let offset = drag.slide.offset(*lead, now, cx);
                is_sliding |= offset != px(0.);
                div().relative().top(offset).child(row).into_any_element()
            })
            .collect();
        if is_sliding {
            window.request_animation_frame();
        }
        // Raised above the list, in it however far left or right the pointer goes.
        let raised_rows = drag.filter(|_| !raised_rows.is_empty()).map(|drag| {
            let top = drag.held_top(self.sidebar_scroll.bounds(), self.sidebar_scroll.offset().y);
            deferred(
                anchored()
                    .position(gpui::point(drag.left, top))
                    .child(render_raised_rows(raised_rows, drag.width, cx)),
            )
            .with_priority(1)
        });

        v_flex()
            .w(SIDEBAR_WIDTH)
            .h_full()
            .flex_none()
            .border_r_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .child(self.render_sidebar_header(cx))
            .child(
                div()
                    .id("workspaces-scroll")
                    .flex_1()
                    .min_h_0()
                    .on_drag_move(cx.listener(
                        |this, event: &DragMoveEvent<DraggedSpace>, _, cx| {
                            this.drag_space(event.event.position.y, cx)
                        },
                    ))
                    .child(
                        v_flex()
                            .id("workspaces-list")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.sidebar_scroll)
                            .py_1()
                            .gap_0p5()
                            .children(rows)
                            // As the Agents view's "No projects yet", with the button Zed's
                            // threads sidebar has.
                            .when(!has_spaces, |list| {
                                list.child(
                                    v_flex()
                                        .debug_selector(|| "no-workspaces".into())
                                        .flex_1()
                                        .items_center()
                                        .justify_center()
                                        .gap_2()
                                        .p_4()
                                        .child(Label::new("No workspaces yet").color(Color::Muted))
                                        .child(
                                            Button::new("empty-new-workspace", "New Workspace…")
                                                .style(ButtonStyle::Outlined)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.new_space_handle.show(window, cx)
                                                })),
                                        ),
                                )
                            }),
                    )
                    .vertical_scrollbar_for(&self.sidebar_scroll, window, cx),
            )
            .children(raised_rows)
            // Agents run in workspaces' panes, so with none it would only say there are none.
            .when(has_spaces, |sidebar| {
                sidebar.child(self.render_agents(has_remotes, window, cx))
            })
            .child(render_footer_item(
                "workspaces-open-settings",
                IconName::Settings,
                "Settings",
                |_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx),
                cx,
            ))
    }

    fn render_sidebar_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Read now: the picker can open while this view is being updated (its shortcut). The
        // workspace on screen counts as the most recent.
        let mut recent = self.recent_spaces.clone();
        if let Some(active) = self.active_space
            && recent.first() != Some(&active)
        {
            recent.retain(|space| *space != active);
            recent.insert(0, active);
        }
        let has_query = !self.search.read(cx).text().trim().is_empty();
        let this = cx.entity().downgrade();
        h_flex()
            .key_context(SEARCH_KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &menu::Cancel, window, cx| {
                if this.search.read(cx).text().is_empty() {
                    this.focus_active(window, cx);
                } else {
                    this.search.update(cx, |search, cx| search.set_text("", cx));
                }
            }))
            // Level with the tab bar beside it, and with the Agents view's search.
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .pl_3()
            .pr_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(div().flex_1().min_w_0().child(self.search.clone()))
            .when(has_query, |header| {
                header.child(
                    IconButton::new("clear-workspace-search", IconName::Close)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text("Clear Search"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.search.update(cx, |search, cx| search.set_text("", cx));
                        })),
                )
            })
            .child(
                PopoverMenu::new("new-workspace")
                    .with_handle(self.new_space_handle.clone())
                    .menu(move |window, cx| {
                        let this = this.clone();
                        let recent = recent.clone();
                        Some(cx.new(|cx| {
                            NewSpacePicker::new(
                                recent,
                                move |choice, window, cx| {
                                    this.update(cx, |this, cx| {
                                        this.create_space(choice, window, cx)
                                    })
                                    .ok();
                                },
                                window,
                                cx,
                            )
                        }))
                    })
                    .trigger_with_tooltip(
                        IconButton::new("new-workspace-button", IconName::Plus)
                            .icon_size(IconSize::Small),
                        |_, cx| Tooltip::for_action("New Workspace", &NewWorkspace, cx),
                    )
                    .anchor(gpui::Anchor::TopLeft)
                    .offset(gpui::point(px(0.), px(4.))),
            )
    }
}

/// A worktree group: the machine, and its repository's main checkout.
pub(super) type GroupKey = (MachineId, PathBuf);

/// Where a workspace sits in herdr's worktree groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupRole {
    /// On the repository's main checkout.
    Parent,
    /// In a linked worktree, or a project's pasture.
    Child,
}

/// A row of the workspace list.
#[derive(Clone)]
pub(super) struct SpaceEntry {
    pub(super) machine: MachineId,
    pub(super) space: Space,
    /// Under its group's parent, and whether it's the group's last child.
    pub(super) child: Option<bool>,
    /// The group a parent's toggle folds.
    pub(super) group: Option<GroupKey>,
}

/// herdr's `workspace_entries`: a workspace in a linked worktree of a repository sits under
/// the workspace on that repository's main checkout, however it was opened. A group shows
/// once it has both; otherwise rows keep their order. A folded group shows only its active
/// child.
pub(super) fn space_entries(
    spaces: Vec<(MachineId, Space)>,
    membership: impl Fn(MachineId, &Space) -> Option<(PathBuf, GroupRole)>,
    collapsed: &HashSet<GroupKey>,
    active: Option<SpaceKey>,
) -> Vec<SpaceEntry> {
    let members: Vec<(SpaceEntry, Option<(GroupKey, GroupRole)>)> = spaces
        .into_iter()
        .map(|(machine, space)| {
            let entry = SpaceEntry {
                machine,
                child: None,
                group: None,
                space,
            };
            let member =
                membership(machine, &entry.space).map(|(main, role)| ((machine, main), role));
            (entry, member)
        })
        .collect();
    let has = |key: &GroupKey, role: GroupRole| {
        members
            .iter()
            .any(|(_, member)| member.as_ref() == Some(&(key.clone(), role)))
    };
    let mut emitted = HashSet::default();
    let mut entries = Vec::new();
    for (entry, member) in &members {
        let Some((key, _)) = member
            .as_ref()
            .filter(|(key, _)| has(key, GroupRole::Parent) && has(key, GroupRole::Child))
        else {
            entries.push(entry.clone());
            continue;
        };
        if !emitted.insert(key.clone()) {
            continue;
        }
        let in_group = |role: GroupRole| {
            members
                .iter()
                .filter(move |(_, member)| member.as_ref() == Some(&(key.clone(), role)))
                .map(|(entry, _)| entry)
        };
        for parent in in_group(GroupRole::Parent) {
            entries.push(SpaceEntry {
                group: Some(key.clone()),
                ..parent.clone()
            });
        }
        let children: Vec<&SpaceEntry> = in_group(GroupRole::Child)
            .filter(|child| {
                !collapsed.contains(key)
                    || active
                        == Some(SpaceKey {
                            machine: child.machine,
                            space: child.space.id,
                        })
            })
            .collect();
        let count = children.len();
        for (position, child) in children.into_iter().enumerate() {
            entries.push(SpaceEntry {
                child: Some(position + 1 == count),
                ..child.clone()
            });
        }
    }
    entries
}

/// What a workspace's row is called: a worktree under its group's parent by its branch.
pub(super) fn row_label(entry: &SpaceEntry) -> String {
    entry
        .child
        .and_then(|_| child_label(&entry.space))
        .unwrap_or_else(|| entry.space.label())
}

/// The folder and name of the repository a workspace is in, which herdr offers worktrees of
/// in any workspace inside a git repository.
pub(super) fn worktree_source(space: &Space) -> Option<(PathBuf, SharedString)> {
    let git = space.git.as_ref()?;
    let folder = space.current_folder().to_path_buf();
    let name: SharedString = git
        .repository
        .clone()
        .or_else(|| {
            folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .unwrap_or_default()
        .into();
    Some((folder, name))
}

/// A worktree's row is named after its branch, without agentZ's `agentz/` prefix (herdr
/// drops its `worktree/`), unless the user named it.
pub(super) fn child_label(space: &Space) -> Option<String> {
    if space.name.is_some() {
        return None;
    }
    let branch = space.git.as_ref()?.branch.as_deref()?;
    Some(branch.strip_prefix("agentz/").unwrap_or(branch).to_string())
}

/// The project's checkout a folder is in: its own folder, or one of its worktrees or pastures.
pub(super) fn checkout_root(project: &projects::Project, folder: &Path) -> Option<PathBuf> {
    std::iter::once(&project.path)
        .chain(project.workspaces.iter().map(|workspace| &workspace.path))
        .filter(|root| folder.starts_with(root))
        .max_by_key(|root| root.components().count())
        .cloned()
}

fn matches_space(space: &Space, query: &str) -> bool {
    query.is_empty()
        || space.label().to_lowercase().contains(query)
        || space
            .folder
            .to_string_lossy()
            .to_lowercase()
            .contains(query)
        || space
            .git
            .as_ref()
            .and_then(|git| git.branch.as_ref())
            .is_some_and(|branch| branch.to_lowercase().contains(query))
}
