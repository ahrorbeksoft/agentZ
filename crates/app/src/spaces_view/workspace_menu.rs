//! The menu at the left of the tab bar: the workspaces, each worktree under its main
//! checkout's, what can be done with the one on screen, and the saved layouts. It takes the
//! place of a sidebar of their own.

use agentz_protocol::spaces::{Space, SpaceRequest};
use gpui::{AnyElement, App, ClipboardItem, Context, Entity, WeakEntity, Window};
use ui::{ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};

use super::agents::rolled_up;
use super::groups::{SpaceEntry, checkout_root, row_label, worktree_source};
use super::{
    CloseWorkspace, NewSpacePicker, NewWorkspace, NewWorktree, OpenWorktree, RenameTarget,
    RenameWorkspace, SpaceKey, SpacesView, SpacesViewEvent,
};
use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, ProjectKey, project_at};
use crate::project_store::ThreadStatus;
use crate::project_switcher::compact_path;
use crate::sidebar::render_status_dot;
use crate::worktree_modal::WorktreeModalMode;

/// The widest the workspace's name gets in the bar.
const NAME_WIDTH: Pixels = px(140.);
const MENU_NAME_WIDTH: Pixels = px(200.);
const MENU_DETAIL_WIDTH: Pixels = px(160.);
/// How far a worktree's row sits in from its parent's.
const CHILD_INDENT: Pixels = px(16.);

/// A workspace as the menu lists it.
#[derive(Clone)]
struct MenuSpace {
    key: SpaceKey,
    name: SharedString,
    detail: SharedString,
    status: Option<ThreadStatus>,
    is_child: bool,
    is_active: bool,
}

impl SpacesView {
    /// The workspaces' menu in a tab bar: its icon alone while there's one workspace, and with
    /// more, the name of the one on screen. A workspace is renamed in its place.
    pub(super) fn render_workspace_menu(
        &self,
        key: SpaceKey,
        space: &Space,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.renaming == Some(RenameTarget::Space(key)) {
            return h_flex()
                .debug_selector(|| "workspace-rename".into())
                .flex_none()
                .w(NAME_WIDTH)
                .h_full()
                .px_2()
                .child(self.render_rename_input(cx))
                .into_any_element();
        }
        let count: usize = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .map(|client| client.read(cx).spaces().spaces.len())
            .sum();
        // Named as the menu lists it, a worktree by its branch.
        let name = (count > 1).then(|| self.space_name(key, space, cx));
        // Another workspace's agent that waits for the user shows here, as nothing else in
        // the bar says so.
        let waiting = rolled_up(
            self.all_spaces(cx)
                .iter()
                .filter(|(machine, other)| *machine != key.machine || other.id != key.space)
                .filter_map(|(machine, other)| self.space_status(*machine, other, cx))
                .filter(|status| status.needs_user()),
        );
        let this = cx.entity().downgrade();
        let trigger = ButtonLike::new("workspace-menu-button").child(
            h_flex()
                .gap_1p5()
                .child(
                    Icon::new(IconName::LayoutWorkspace)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .children(name.map(|name| {
                    div()
                        .max_w(NAME_WIDTH)
                        .child(Label::new(name).size(LabelSize::Small).truncate())
                }))
                .children(waiting.map(|status| render_status_dot(status, cx)))
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
        );
        h_flex()
            .debug_selector(|| "workspace-menu".into())
            .relative()
            .flex_none()
            .h_full()
            .px_1()
            .child(
                PopoverMenu::new("workspace-menu")
                    .with_handle(self.workspace_menu_handle.clone())
                    .trigger_with_tooltip(trigger, Tooltip::text("Workspaces"))
                    .anchor(gpui::Anchor::TopLeft)
                    .menu(move |window, cx| {
                        let this = this.clone();
                        // Rebuilt after a workspace closes or a layout is deleted, so it
                        // leaves the menu at once.
                        Some(ContextMenu::build_persistent(
                            window,
                            cx,
                            move |menu, _, cx| Self::build_workspace_menu(menu, &this, cx),
                        ))
                    }),
            )
            .child(self.render_new_workspace_anchor(cx))
            .into_any_element()
    }

    /// Where New Workspace…'s picker opens: from the menu, its key, or the page shown with no
    /// workspace.
    pub(super) fn render_new_workspace_anchor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div().absolute().left_1().bottom_0().size_0().child(
            PopoverMenu::new("new-workspace")
                .with_handle(self.new_space_handle.clone())
                .menu(self.new_workspace_picker(cx))
                .anchor(gpui::Anchor::TopLeft)
                .offset(gpui::point(px(0.), px(4.))),
        )
    }

    /// Read now: the picker can open while this view is being updated (its shortcut). The
    /// workspace on screen counts as the most recent.
    fn new_workspace_picker(
        &self,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Option<Entity<NewSpacePicker>> + 'static {
        let mut recent = self.recent_spaces.clone();
        if let Some(active) = self.active_space
            && recent.first() != Some(&active)
        {
            recent.retain(|space| *space != active);
            recent.insert(0, active);
        }
        let this = cx.entity().downgrade();
        move |window, cx| {
            let this = this.clone();
            let recent = recent.clone();
            Some(cx.new(|cx| {
                NewSpacePicker::new(
                    recent,
                    move |choice, window, cx| {
                        this.update(cx, |this, cx| this.create_space(choice, window, cx))
                            .ok();
                    },
                    window,
                    cx,
                )
            }))
        }
    }

    pub(super) fn space_name(&self, key: SpaceKey, space: &Space, cx: &App) -> SharedString {
        self.listed_spaces(cx)
            .iter()
            .find(|entry| entry.machine == key.machine && entry.space.id == key.space)
            .map_or_else(|| space.label(), row_label)
            .into()
    }

    /// The most urgent state of the workspace's agents.
    fn space_status(&self, machine: MachineId, space: &Space, cx: &App) -> Option<ThreadStatus> {
        rolled_up(
            space
                .tabs
                .iter()
                .flat_map(|tab| &tab.panes)
                .filter_map(|pane| self.pane_status(machine, pane, cx)),
        )
    }

    /// Where a workspace is: its branch, or its folder, and its machine once there's more than
    /// one.
    pub(super) fn space_detail(&self, entry: &SpaceEntry, cx: &App) -> String {
        let space = &entry.space;
        let detail = space
            .git
            .as_ref()
            .and_then(|git| git.branch.clone())
            // A worktree's name is its branch already.
            .filter(|_| entry.child.is_none())
            .or_else(|| {
                space
                    .current
                    .as_ref()
                    .map(|current| current.display_path.clone())
            })
            .unwrap_or_else(|| compact_path(&space.folder));
        let machines = self.machines.read(cx);
        if machines.has_remotes() {
            format!("{} · {detail}", machines.label(entry.machine, cx))
        } else {
            detail
        }
    }

    fn menu_spaces(&self, cx: &App) -> Vec<MenuSpace> {
        self.listed_spaces(cx)
            .iter()
            .map(|entry| {
                let key = SpaceKey {
                    machine: entry.machine,
                    space: entry.space.id,
                };
                MenuSpace {
                    key,
                    name: row_label(entry).into(),
                    detail: self.space_detail(entry, cx).into(),
                    status: self.space_status(entry.machine, &entry.space, cx),
                    is_child: entry.child.is_some(),
                    is_active: self.active_space == Some(key),
                }
            })
            .collect()
    }

    fn build_workspace_menu(
        menu: ContextMenu,
        this: &WeakEntity<Self>,
        cx: &mut Context<ContextMenu>,
    ) -> ContextMenu {
        let Some(view) = this.upgrade() else {
            return menu;
        };
        let spaces = view.read(cx).menu_spaces(cx);
        let mut menu = menu
            .keep_open_on_confirm(false)
            .end_slot_action(Box::new(menu::SecondaryConfirm))
            .header("Workspaces");
        for space in spaces {
            let key = space.key;
            let row_this = this.clone();
            let open_this = this.clone();
            menu = menu.custom_entry(
                move |_, cx| render_menu_space(&space, row_this.clone(), cx),
                move |window, cx| {
                    open_this
                        .update(cx, |this, cx| this.activate_space(key, window, cx))
                        .ok();
                },
            );
        }
        let new_workspace = this.clone();
        menu = menu.item(
            ContextMenuEntry::new("New Workspace…")
                .icon(IconName::Plus)
                .icon_color(Color::Muted)
                .action(Box::new(NewWorkspace))
                .handler(move |window, cx| {
                    let this = new_workspace.clone();
                    // Once this menu has closed, which takes the focus back.
                    window.defer(cx, move |window, cx| {
                        this.update(cx, |this, cx| this.new_space_handle.show(window, cx))
                            .ok();
                    });
                }),
        );
        menu = Self::add_space_actions(menu, &view, cx);
        let layouts = AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .saved_layouts
            .clone();
        let active = view.read(cx).active_space;
        if let Some(active) = active.filter(|_| !layouts.is_empty()) {
            menu = menu.separator().header("Saved Layouts");
            for saved in layouts {
                let this = this.clone();
                let layout = saved.layout.clone();
                let name = saved.name.clone();
                menu = menu.entry_with_end_slot_on_hover(
                    saved.name,
                    None,
                    move |window, cx| {
                        let layout = layout.clone();
                        this.update(cx, |this, cx| this.open_layout(active, layout, window, cx))
                            .ok();
                    },
                    IconName::Trash,
                    "Delete Layout".into(),
                    move |_, cx| Self::delete_layout(&name, cx),
                );
            }
        }
        menu
    }

    /// What can be done with the workspace on screen.
    fn add_space_actions(menu: ContextMenu, view: &Entity<Self>, cx: &mut App) -> ContextMenu {
        let this = view.read(cx);
        let Some(key) = this.active_space else {
            return menu;
        };
        let Some(space) = this.space(key, cx) else {
            return menu;
        };
        let machine = key.machine;
        let name = this.space_name(key, &space, cx);
        let folder = space.current_folder().to_path_buf();
        let is_in_git = worktree_source(&space).is_some();
        // A worktree or pasture under its main checkout can be deleted (herdr).
        let entries = this.listed_spaces(cx);
        let is_child = entries.iter().any(|entry| {
            entry.machine == machine && entry.space.id == space.id && entry.child.is_some()
        });
        let deletable = is_child
            .then(|| this.checkout_to_delete(machine, &space, cx))
            .flatten();
        // New Thread Here starts in the checkout the workspace is in.
        let thread_target = this
            .machines
            .read(cx)
            .projects(machine, cx)
            .and_then(|store| {
                let store = store.read(cx);
                let project = project_at(store.projects(), &folder)?;
                Some((
                    ProjectKey {
                        machine,
                        project: project.id,
                    },
                    checkout_root(project, &folder)?,
                ))
            });
        let index = this
            .machines
            .read(cx)
            .client(machine, cx)
            .and_then(|client| {
                let spaces = &client.read(cx).spaces().spaces;
                let index = spaces.iter().position(|other| other.id == space.id)?;
                Some((index, spaces.len()))
            });
        let can_reveal = crate::machine_files::can_reveal(machine, cx);

        let view = view.downgrade();
        let entry = |label: &'static str, icon: IconName| {
            ContextMenuEntry::new(label)
                .icon(icon)
                .icon_color(Color::Muted)
        };
        let on = |act: fn(&mut Self, SpaceKey, &mut Window, &mut Context<Self>)| {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| act(this, key, window, cx)).ok();
            }
        };
        let rename = {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                let view = view.clone();
                let name = name.clone();
                // Once this menu has closed, which takes the focus back.
                window.defer(cx, move |window, cx| {
                    view.update(cx, |this, cx| {
                        this.start_renaming(RenameTarget::Space(key), name, window, cx)
                    })
                    .ok();
                });
            }
        };
        let copied = folder.clone();
        menu.separator()
            .item(
                entry("Rename", IconName::Pencil)
                    .action(Box::new(RenameWorkspace))
                    .handler(rename),
            )
            .when_some(thread_target, |menu, (project, checkout)| {
                let view = view.clone();
                menu.item(
                    entry("New Thread Here", IconName::Chat).handler(move |_, cx| {
                        view.update(cx, |_, cx| {
                            cx.emit(SpacesViewEvent::NewThread {
                                project,
                                folder: Some(checkout.clone()),
                            })
                        })
                        .ok();
                    }),
                )
            })
            .item(entry("Copy Path", IconName::Copy).handler(move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    copied.to_string_lossy().into_owned(),
                ));
            }))
            // The file manager can only show the folders of the machine the user is at.
            .when(can_reveal, |menu| {
                menu.item(
                    entry(
                        ui::utils::reveal_in_file_manager_label(false),
                        IconName::FolderOpen,
                    )
                    .handler(move |_, cx| crate::machine_files::reveal(machine, &folder, cx)),
                )
            })
            .when_some(index, |menu, (index, count)| {
                menu.when(index > 0, |menu| {
                    menu.item(
                        entry("Move Up", IconName::ArrowUp)
                            .handler(on(|this, key, _, cx| this.move_space(key, false, cx))),
                    )
                })
                .when(index + 1 < count, |menu| {
                    menu.item(
                        entry("Move Down", IconName::ArrowDown)
                            .handler(on(|this, key, _, cx| this.move_space(key, true, cx))),
                    )
                })
            })
            .when(is_in_git, |menu| {
                menu.separator()
                    .item(
                        entry("New Worktree…", IconName::GitWorktree)
                            .action(Box::new(NewWorktree))
                            .handler(on(|this, _, _, cx| {
                                this.worktree_of_active_space(WorktreeModalMode::New, cx)
                            })),
                    )
                    .item(
                        entry("Open Worktree…", IconName::FolderOpen)
                            .action(Box::new(OpenWorktree))
                            .handler(on(|this, _, _, cx| {
                                this.worktree_of_active_space(WorktreeModalMode::Open, cx)
                            })),
                    )
            })
            .when_some(deletable, |menu, checkout| {
                let view = view.clone();
                menu.item(entry("Delete Worktree Checkout…", IconName::Trash).handler(
                    move |window, cx| {
                        view.update(cx, |this, cx| {
                            this.delete_checkout(key, checkout.clone(), window, cx)
                        })
                        .ok();
                    },
                ))
            })
            .separator()
            .item(
                entry("Close Workspace", IconName::Close)
                    .action(Box::new(CloseWorkspace))
                    .handler(on(|this, key, window, cx| {
                        this.close_space(key, window, cx)
                    })),
            )
    }

    /// Moves a workspace past the one before or after it in the menu. A worktree stays under
    /// its parent, so a group moves past a whole other.
    fn move_space(&mut self, key: SpaceKey, down: bool, cx: &mut Context<Self>) {
        let order = moved_space(&self.listed_spaces(cx), key, down);
        let Some(client) = self.machines.read(cx).client(key.machine, cx) else {
            return;
        };
        let mut current: Vec<_> = client
            .read(cx)
            .spaces()
            .spaces
            .iter()
            .map(|space| space.id)
            .collect();
        for (index, space) in order.into_iter().enumerate() {
            if current.get(index) == Some(&space) {
                continue;
            }
            current.retain(|other| *other != space);
            current.insert(index.min(current.len()), space);
            self.send(key.machine, SpaceRequest::MoveSpace { space, index }, cx);
        }
    }
}

/// The machine's workspaces with `key`'s moved past the one before or after it, as the menu
/// lists them: one with worktrees takes them along, and one of those moves among them.
pub(super) fn moved_space(
    entries: &[SpaceEntry],
    key: SpaceKey,
    down: bool,
) -> Vec<agentz_protocol::spaces::SpaceId> {
    let entries: Vec<&SpaceEntry> = entries
        .iter()
        .filter(|entry| entry.machine == key.machine)
        .collect();
    // Each workspace not under another, with those under it.
    let mut blocks: Vec<Vec<&SpaceEntry>> = Vec::new();
    for entry in entries {
        match blocks.last_mut() {
            Some(block) if entry.child.is_some() => block.push(entry),
            _ => blocks.push(vec![entry]),
        }
    }
    let step = |index: usize, count: usize| {
        if down {
            Some(index + 1).filter(|next| *next < count)
        } else {
            index.checked_sub(1)
        }
    };
    if let Some(block) = blocks
        .iter()
        .position(|block| block.iter().any(|entry| entry.space.id == key.space))
    {
        let place = blocks[block]
            .iter()
            .position(|entry| entry.space.id == key.space)
            .unwrap_or_default();
        if place == 0 {
            if let Some(next) = step(block, blocks.len()) {
                blocks.swap(block, next);
            }
        } else if let Some(next) = step(place, blocks[block].len()).filter(|next| *next > 0) {
            blocks[block].swap(place, next);
        }
    }
    blocks
        .into_iter()
        .flatten()
        .map(|entry| entry.space.id)
        .collect()
}

fn render_menu_space(space: &MenuSpace, this: WeakEntity<SpacesView>, cx: &App) -> AnyElement {
    let key = space.key;
    let id = format!("workspace-{}-{}", key.machine.slug(), key.space.0);
    let group: SharedString = format!("{id}-group").into();
    h_flex()
        .debug_selector({
            let id = id.clone();
            move || id
        })
        .group(group.clone())
        .w_full()
        .gap_2()
        .when(space.is_child, |row| row.pl(CHILD_INDENT))
        .child(
            h_flex()
                .flex_none()
                .size_1p5()
                .children(space.status.map(|status| render_status_dot(status, cx))),
        )
        .child(
            div().max_w(MENU_NAME_WIDTH).child(
                Label::new(space.name.clone())
                    .color(if space.is_active {
                        Color::Accent
                    } else {
                        Color::Default
                    })
                    .truncate(),
            ),
        )
        .child(
            div().max_w(MENU_DETAIL_WIDTH).child(
                Label::new(space.detail.clone())
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate(),
            ),
        )
        .child(div().flex_1())
        .child(
            div()
                .debug_selector({
                    let id = format!("{id}-close");
                    move || id
                })
                .visible_on_hover(group)
                .child(
                    IconButton::new(SharedString::from(format!("{id}-close")), IconName::Close)
                        .icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::text("Close Workspace"))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            this.update(cx, |this, cx| this.close_space(key, window, cx))
                                .ok();
                        }),
                ),
        )
        .into_any_element()
}
