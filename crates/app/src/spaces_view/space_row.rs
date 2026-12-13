//! A workspace's row in the sidebar: its state, name, branch and agents, its menu, the
//! worktree group it's in and folding it, and removing the checkout it's in.

use std::path::PathBuf;

use agentz_protocol::spaces::{Space, SpaceRequest};
use agentz_protocol::workspace::WorkspaceRemoval;
use gpui::{AnyElement, App, ClickEvent, ClipboardItem, Context, ElementId, PromptLevel, Window};
use ui::{ContextMenu, ContextMenuEntry, Tooltip, prelude::*, right_click_menu};

use super::agents::rolled_up;
use super::sidebar::{GroupKey, GroupRole, SpaceEntry, checkout_root, row_label, worktree_source};
use super::space_details::contents_label;
use super::space_drag::DraggedSpace;
use super::{NewTab, RenameTarget, SpaceKey, SpacesView, SpacesViewEvent};
use crate::machines::{MachineId, ProjectKey, project_at};
use crate::project_info::{render_project_icon, workspace_icon};
use crate::project_switcher::compact_path;
use crate::settings_page::remove_workspace;
use crate::sidebar::{
    ThreadDetails, render_card_popover, render_details_popover, render_folder_icon,
    render_status_pill, repository_branch,
};
use crate::worktree_modal::WorktreeModalMode;

/// How far a worktree's row sits in from its parent's.
const CHILD_ROW_INDENT: Pixels = px(20.);
/// Where the tree line from a parent to its worktrees runs.
const CONNECTOR_LEFT: Pixels = px(14.);
/// How many agents a workspace row shows by icon before counting the rest.
const MAX_ROW_AGENT_ICONS: usize = 3;

impl SpacesView {
    /// herdr's space row: the rolled-up state and name, then the branch and ahead/behind.
    /// `raised` is the copy held above the list while the row is dragged, which only shows.
    pub(super) fn render_space_row(
        &self,
        entry: &SpaceEntry,
        raised: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (machine, space) = (entry.machine, &entry.space);
        let key = SpaceKey {
            machine,
            space: space.id,
        };
        let colors = cx.theme().colors().clone();
        let is_active = self.active_space == Some(key);
        let is_dragging = self.space_drag.is_some();
        let label: SharedString = row_label(entry).into();
        // A folded group's parent stands for the whole group (herdr).
        let collapsed_group = entry
            .group
            .clone()
            .filter(|group| self.collapsed_groups.contains(group));
        let status = match &collapsed_group {
            Some(group) => rolled_up(
                self.all_spaces(cx)
                    .into_iter()
                    .filter(|(machine, space)| {
                        self.group_membership(*machine, space, cx)
                            .is_some_and(|(main, _)| (*machine, main) == *group)
                    })
                    .flat_map(|(machine, space)| {
                        space
                            .tabs
                            .iter()
                            .flat_map(|tab| &tab.panes)
                            .filter_map(|pane| self.pane_status(machine, pane, cx))
                            .collect::<Vec<_>>()
                    }),
            ),
            None => rolled_up(
                space
                    .tabs
                    .iter()
                    .flat_map(|tab| &tab.panes)
                    .filter_map(|pane| self.pane_status(machine, pane, cx)),
            ),
        };
        let is_renaming = !raised && self.renaming == Some(RenameTarget::Space(key));
        let machine_icon = self.machines.read(cx).machine_icon(machine, cx);
        let machine_label = self.machines.read(cx).label(machine, cx);
        let git = space.git.clone();
        let path: SharedString = space
            .current
            .as_ref()
            .map(|current| current.display_path.clone())
            .unwrap_or_else(|| space.folder.to_string_lossy().into_owned())
            .into();
        let (terminals, agents) = self.space_contents(machine, space, cx);
        let contents = contents_label(terminals, agents);
        let faint_icon = Color::Custom(cx.theme().colors().text_muted.opacity(0.4));
        let agent_icons = self.space_agent_icons(machine, space, faint_icon, cx);
        let has_remotes = self.machines.read(cx).has_remotes();
        // The project the workspace is in now, if any: its icon stands for the workspace.
        let project = self
            .machines
            .read(cx)
            .projects(machine, cx)
            .and_then(|store| {
                project_at(store.read(cx).projects(), space.current_folder()).cloned()
            });
        let icon = match &project {
            // A worktree or pasture under its parent shows what kind of checkout it is.
            _ if entry.child.is_some() => {
                let is_worktree = git.as_ref().is_some_and(|git| git.is_linked_worktree());
                Icon::new(workspace_icon(if is_worktree {
                    projects::WorkspaceKind::Worktree
                } else {
                    projects::WorkspaceKind::Pasture
                }))
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element()
            }
            Some(project) => render_project_icon(machine, project, px(16.), cx),
            None => render_folder_icon(),
        };
        let project_key = project.as_ref().map(|project| ProjectKey {
            machine,
            project: project.id,
        });
        let checkout_root = project
            .as_ref()
            .and_then(|project| checkout_root(project, space.current_folder()));
        let worktree_source = worktree_source(space);
        let details = ThreadDetails {
            title: label.clone(),
            project: project.map(|project| (machine, project)),
            machine: (machine_icon, machine_label),
            branch: git.as_ref().map(|git| {
                git.branch
                    .clone()
                    .unwrap_or_else(|| "detached".to_string())
                    .into()
            }),
            path: Some(path.clone()),
            workspace: None,
            agent: None,
            account: None,
            subthreads: None,
            contents: contents.clone().map(Into::into),
        };
        // In git, the checkout at a glance; elsewhere, the general details.
        let details_popover =
            (self.details_space == Some(key) && !is_dragging).then(|| match &git {
                Some(git) => {
                    render_card_popover(self.render_git_glance(entry, git, &label, &path, cx))
                }
                None => render_details_popover(details, cx),
            });
        let id = format!("workspace-{}-{}", machine.slug(), space.id.0);

        let faint_text = colors.text_muted.opacity(0.4);
        let group_name = SharedString::from(format!("{id}-group"));
        // The sidebar's shell row: the icon and name, then the branch with what's inside and
        // the machine below.
        let main_line = h_flex()
            .relative()
            .h_6()
            .gap_2p5()
            .child(div().flex_none().child(icon))
            .child(if is_renaming {
                self.render_rename_input(cx)
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(label.clone()).color(Color::Muted).truncate())
                    .into_any_element()
            })
            .when_some(status.filter(|_| !is_renaming), |line, status| {
                line.child(div().flex_none().child(render_status_pill(status, cx)))
            })
            // A group's parent folds its worktrees away (herdr's ▾/▸).
            .when_some(entry.group.clone(), |line, group| {
                let is_collapsed = self.collapsed_groups.contains(&group);
                line.child(
                    IconButton::new(
                        ElementId::Name(format!("{id}-group-toggle").into()),
                        if is_collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronDown
                        },
                    )
                    .icon_size(IconSize::XSmall)
                    .icon_color(Color::Muted)
                    .when(!raised, |button| {
                        button
                            .tooltip(Tooltip::text(if is_collapsed {
                                "Show Worktrees"
                            } else {
                                "Hide Worktrees"
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_group(group.clone(), cx)
                            }))
                    }),
                )
            });
        let faint_label = |text: String| {
            Label::new(text)
                .size(LabelSize::Small)
                .color(Color::Custom(faint_text))
        };
        let count_badge = |icon: IconName, count: usize| {
            h_flex()
                .flex_none()
                .gap_0p5()
                .child(
                    Icon::new(icon)
                        .size(IconSize::XSmall)
                        .color(Color::Custom(faint_text)),
                )
                .child(
                    Label::new(count.to_string())
                        .size(LabelSize::XSmall)
                        .color(Color::Custom(faint_text)),
                )
        };
        // The branch inside a repository, and where it is outside one.
        let detail_line = h_flex()
            // Under the title, past the icon and the gap.
            .pl(px(26.))
            .min_w_0()
            .gap_1()
            .child(match &git {
                // A worktree's title is its branch already; say where it is.
                Some(_) if entry.child.is_some() => faint_label(path.to_string()).truncate_middle(),
                Some(git) => faint_label(repository_branch(
                    Some(&label),
                    git.repository.as_deref(),
                    git.branch.as_deref().unwrap_or("detached"),
                ))
                .truncate_middle(),
                None => faint_label(path.to_string()).truncate_middle(),
            })
            // Unpushed commits in the theme's added color, unpulled ones in its deleted color.
            .when_some(git.as_ref().filter(|git| git.ahead > 0), |line, git| {
                line.child(
                    Label::new(format!("↑{}", git.ahead))
                        .size(LabelSize::Small)
                        .color(Color::Created),
                )
            })
            .when_some(git.as_ref().filter(|git| git.behind > 0), |line, git| {
                line.child(
                    Label::new(format!("↓{}", git.behind))
                        .size(LabelSize::Small)
                        .color(Color::Deleted),
                )
            })
            .child(div().flex_1())
            .when_some(contents, |line, contents| {
                line.child(
                    h_flex()
                        .id(ElementId::Name(format!("{id}-contents").into()))
                        .flex_none()
                        .gap_1p5()
                        // The tooltip says it already, so the details give way to it.
                        .when(!raised, |this| {
                            this.tooltip(Tooltip::text(contents))
                                .debug_selector({
                                    let id = format!("{id}-contents");
                                    move || id
                                })
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    this.hovered_contents = hovered.then_some(key);
                                    if *hovered {
                                        this.hide_details(cx);
                                    } else if this.hovered_space == Some(key) {
                                        // Back on the row rather than off it.
                                        this.space_hovered(key, true, cx);
                                    }
                                }))
                        })
                        // The agents by their own icons, a few at most; shells by count.
                        .children(
                            agent_icons
                                .iter()
                                .take(MAX_ROW_AGENT_ICONS)
                                .cloned()
                                .map(|icon| icon.size(IconSize::XSmall)),
                        )
                        .when(agent_icons.len() > MAX_ROW_AGENT_ICONS, |this| {
                            this.child(
                                Label::new(format!("+{}", agent_icons.len() - MAX_ROW_AGENT_ICONS))
                                    .size(LabelSize::XSmall)
                                    .color(Color::Custom(faint_text)),
                            )
                        })
                        .when(terminals > 0, |this| {
                            this.child(count_badge(IconName::Terminal, terminals))
                        }),
                )
            })
            // Which machine, once there's more than one.
            .when(has_remotes, |line| {
                line.child(
                    div().flex_none().opacity(0.6).child(
                        Icon::new(machine_icon)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
                )
            });

        // herdr's tree lines from the parent to each worktree: ├ for one with more below,
        // └ for the last.
        let connector = entry.child.map(|is_last| {
            // The border's color is the raised rows' own.
            let line = if raised { faint_text } else { colors.border };
            div()
                .absolute()
                .top_0()
                .left(CONNECTOR_LEFT)
                .w(px(8.))
                .map(|this| if is_last { this.h_1_2() } else { this.h_full() })
                .border_l_1()
                .border_color(line)
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top_1_2()
                        .w_full()
                        .border_t_1()
                        .border_color(line),
                )
                .into_any_element()
        });
        if raised {
            // Laid out as the row is; the raised rows' background is drawn around it.
            return div()
                .relative()
                .when_some(connector, |this, connector| this.child(connector))
                .child(
                    v_flex()
                        .mx_1()
                        .when(entry.child.is_some(), |row| row.ml(CHILD_ROW_INDENT))
                        .px_2p5()
                        .py_1p5()
                        .child(main_line)
                        .child(detail_line),
                )
                .into_any_element();
        }
        let row = v_flex()
            .id(ElementId::Name(id.clone().into()))
            .debug_selector({
                let id = id.clone();
                move || id
            })
            .group(group_name)
            .mx_1()
            // A worktree sits under its parent.
            .when(entry.child.is_some(), |row| row.ml(CHILD_ROW_INDENT))
            .px_2p5()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .when(is_active, |row| row.bg(colors.ghost_element_selected))
            // Rows pass under the pointer while one is dragged.
            .when(!is_dragging, |row| {
                row.hover(|row| row.bg(colors.ghost_element_hover))
            })
            .child(main_line)
            .child(detail_line)
            .on_hover(
                cx.listener(move |this, hovered: &bool, _, cx| {
                    this.space_hovered(key, *hovered, cx)
                }),
            )
            .on_any_mouse_down(cx.listener(|this, _, _, cx| this.hide_details(cx)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    let label = this
                        .space(key, cx)
                        .map(|space| space.label())
                        .unwrap_or_default();
                    this.start_renaming(RenameTarget::Space(key), label.into(), window, cx);
                } else {
                    this.activate_space(key, window, cx);
                }
            }))
            // A worktree stays under its parent, which takes it along (herdr).
            .when(entry.child.is_none(), |row| {
                row.on_drag(DraggedSpace(key), {
                    let this = cx.entity().downgrade();
                    move |dragged, _, window, cx| {
                        let pointer = window.mouse_position().y;
                        this.update(cx, |this, cx| this.start_space_drag(dragged.0, pointer, cx))
                            .ok();
                        cx.new(|_| *dragged)
                    }
                })
            });

        // A worktree or pasture in a group can be deleted from its row (herdr).
        let deletable = entry
            .child
            .and_then(|_| self.checkout_to_delete(machine, space, cx));
        let this = cx.entity().downgrade();
        let folder = space.current_folder().to_path_buf();
        // New Thread Here starts in the checkout the workspace is in.
        let thread_target = project_key.zip(checkout_root);
        right_click_menu(ElementId::Name(format!("{id}-menu").into()))
            .trigger(move |is_menu_open, _, _| {
                div()
                    .relative()
                    .when_some(connector, |this, connector| this.child(connector))
                    .child(row)
                    .when(!is_menu_open, |this| this.children(details_popover))
            })
            .menu(move |window, cx| {
                let this = this.clone();
                let label = label.clone();
                let worktree_source = worktree_source.clone();
                let folder = folder.clone();
                let thread_target = thread_target.clone();
                let deletable = deletable.clone();
                let can_reveal = crate::machine_files::can_reveal(machine, cx);
                ContextMenu::build(window, cx, move |menu, _, _| {
                    let new_tab = {
                        let this = this.clone();
                        move |window: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| this.new_tab_in(key, window, cx))
                                .ok();
                        }
                    };
                    let copy_path = {
                        let folder = folder.clone();
                        move |_: &mut Window, cx: &mut App| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                folder.to_string_lossy().into_owned(),
                            ));
                        }
                    };
                    let reveal = {
                        let folder = folder.clone();
                        move |_: &mut Window, cx: &mut App| {
                            crate::machine_files::reveal(machine, &folder, cx)
                        }
                    };
                    let rename = {
                        let this = this.clone();
                        let label = label.clone();
                        move |window: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| {
                                this.start_renaming(
                                    RenameTarget::Space(key),
                                    label.clone(),
                                    window,
                                    cx,
                                )
                            })
                            .ok();
                        }
                    };
                    let close = {
                        let this = this.clone();
                        move |window: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| this.close_space(key, window, cx))
                                .ok();
                        }
                    };
                    let worktree =
                        |mode: WorktreeModalMode, (folder, name): (PathBuf, SharedString)| {
                            let this = this.clone();
                            move |_: &mut Window, cx: &mut App| {
                                this.update(cx, |_, cx| {
                                    cx.emit(SpacesViewEvent::Worktree {
                                        machine,
                                        folder: folder.clone(),
                                        name: name.clone(),
                                        mode,
                                    })
                                })
                                .ok();
                            }
                        };
                    menu.item(
                        ContextMenuEntry::new("New Tab")
                            .icon(IconName::Plus)
                            .icon_color(Color::Muted)
                            .action(Box::new(NewTab))
                            .handler(new_tab),
                    )
                    .item(
                        ContextMenuEntry::new("Rename")
                            .icon(IconName::Pencil)
                            .icon_color(Color::Muted)
                            .handler(rename),
                    )
                    .item(
                        ContextMenuEntry::new("Copy Path")
                            .icon(IconName::Copy)
                            .icon_color(Color::Muted)
                            .handler(copy_path),
                    )
                    // The file manager can only show the folders of the machine the user is at.
                    .when(can_reveal, |menu| {
                        menu.item(
                            ContextMenuEntry::new(ui::utils::reveal_in_file_manager_label(false))
                                .icon(IconName::FolderOpen)
                                .icon_color(Color::Muted)
                                .handler(reveal),
                        )
                    })
                    .when_some(thread_target.clone(), |menu, (project, checkout)| {
                        let this = this.clone();
                        menu.item(
                            ContextMenuEntry::new("New Thread Here")
                                .icon(IconName::Chat)
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| {
                                    this.update(cx, |_, cx| {
                                        cx.emit(SpacesViewEvent::NewThread {
                                            project,
                                            folder: checkout.clone(),
                                        })
                                    })
                                    .ok();
                                }),
                        )
                    })
                    .when_some(worktree_source, |menu, source| {
                        menu.separator()
                            .item(
                                ContextMenuEntry::new("New Worktree…")
                                    .icon(IconName::GitWorktree)
                                    .icon_color(Color::Muted)
                                    .handler(worktree(WorktreeModalMode::New, source.clone())),
                            )
                            .item(
                                ContextMenuEntry::new("Open Worktree…")
                                    .icon(IconName::FolderOpen)
                                    .icon_color(Color::Muted)
                                    .handler(worktree(WorktreeModalMode::Open, source)),
                            )
                    })
                    .when_some(deletable.clone(), |menu, checkout| {
                        let this = this.clone();
                        menu.item(
                            ContextMenuEntry::new("Delete Worktree Checkout…")
                                .icon(IconName::Trash)
                                .icon_color(Color::Muted)
                                .handler(move |window, cx| {
                                    this.update(cx, |this, cx| {
                                        this.delete_checkout(key, checkout.clone(), window, cx)
                                    })
                                    .ok();
                                }),
                        )
                    })
                    .separator()
                    .item(
                        ContextMenuEntry::new("Close Workspace")
                            .icon(IconName::Close)
                            .icon_color(Color::Muted)
                            .handler(close),
                    )
                })
            })
            .into_any_element()
    }

    /// Which worktree group a workspace belongs to: a project's pasture under the project, or
    /// any checkout under its repository's main checkout.
    pub(super) fn group_membership(
        &self,
        machine: MachineId,
        space: &Space,
        cx: &App,
    ) -> Option<(PathBuf, GroupRole)> {
        let folder = space.current_folder();
        let pasture_of = self
            .machines
            .read(cx)
            .projects(machine, cx)
            .and_then(|store| {
                store.read(cx).projects().iter().find_map(|project| {
                    project
                        .workspaces
                        .iter()
                        .any(|workspace| {
                            workspace.kind == projects::WorkspaceKind::Pasture
                                && folder.starts_with(&workspace.path)
                        })
                        .then(|| project.path.clone())
                })
            });
        if let Some(main) = pasture_of {
            return Some((main, GroupRole::Child));
        }
        let git = space.git.as_ref()?;
        let role = if git.is_linked_worktree() {
            GroupRole::Child
        } else {
            GroupRole::Parent
        };
        Some((git.main_checkout.clone()?, role))
    }

    /// The worktree or pasture a workspace is in, which Delete Worktree Checkout removes.
    fn checkout_to_delete(&self, machine: MachineId, space: &Space, cx: &App) -> Option<PathBuf> {
        let folder = space.current_folder();
        let pasture = self
            .machines
            .read(cx)
            .projects(machine, cx)
            .and_then(|store| {
                store.read(cx).projects().iter().find_map(|project| {
                    project
                        .workspaces
                        .iter()
                        .find(|workspace| {
                            workspace.kind == projects::WorkspaceKind::Pasture
                                && folder.starts_with(&workspace.path)
                        })
                        .map(|workspace| workspace.path.clone())
                })
            });
        pasture.or_else(|| {
            let git = space.git.as_ref().filter(|git| git.is_linked_worktree())?;
            git.checkout.clone()
        })
    }

    /// herdr's Delete worktree checkout: asks, removes it safely, asks again before forcing
    /// when it has changes, and closes its workspace. The branch stays.
    fn delete_checkout(
        &mut self,
        key: SpaceKey,
        checkout: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.machines.read(cx).projects(key.machine, cx) else {
            return;
        };
        let Some(space) = self.space(key, cx) else {
            return;
        };
        let branch = space.git.as_ref().and_then(|git| git.branch.clone());
        let name = checkout
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let detail = match &branch {
            Some(branch) => format!(
                "Its folder {} is deleted from disk, and its workspace closes. The branch {branch} stays.",
                compact_path(&checkout)
            ),
            None => format!(
                "Its folder {} is deleted from disk, and its workspace closes.",
                compact_path(&checkout)
            ),
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Delete the {name} checkout?"),
            Some(&detail),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let removal = remove_workspace(&store, checkout.clone(), false, cx).await;
            let result = match removal {
                Ok(WorkspaceRemoval::NeedsConfirmation(reason)) => {
                    let Ok(answer) = cx.update(|window, cx| {
                        window.prompt(
                            PromptLevel::Warning,
                            &format!("Delete the {name} checkout anyway?"),
                            Some(&reason),
                            &["Delete Anyway", "Cancel"],
                            cx,
                        )
                    }) else {
                        return;
                    };
                    if answer.await != Ok(0) {
                        return;
                    }
                    remove_workspace(&store, checkout, true, cx).await
                }
                removal => removal,
            };
            match result {
                Ok(WorkspaceRemoval::Removed) => {
                    this.update(cx, |this, cx| {
                        this.send(key.machine, SpaceRequest::CloseSpace(key.space), cx)
                    })
                    .ok();
                }
                Ok(_) => {}
                Err(error) => {
                    if let Ok(answer) = cx.update(|window, cx| {
                        window.prompt(
                            PromptLevel::Critical,
                            &format!("Couldn't delete the {name} checkout"),
                            Some(&format!("{error:#}")),
                            &["OK"],
                            cx,
                        )
                    }) {
                        answer.await.ok();
                    }
                }
            }
        })
        .detach();
    }

    fn toggle_group(&mut self, group: GroupKey, cx: &mut Context<Self>) {
        if !self.collapsed_groups.remove(&group) {
            self.collapsed_groups.insert(group);
        }
        cx.notify();
    }
}
