//! A new thread's pickers for where it works: branch, base, checkout, folder and machine.

use std::path::PathBuf;
use std::rc::Rc;

use agentz_protocol::workspace::{PastureSupport, WorkspaceChoice};
use gpui::{AnyElement, App, Context, Window};
use projects::{PlannedWorkspace, ProjectId, WorkspaceKind};
use ui::{
    ContextMenu, ContextMenuEntry, ContextMenuItem, DocumentationAside, DocumentationSide,
    IconPosition, PopoverMenu, Tooltip, prelude::*,
};
use util::ResultExt as _;

use crate::branch_picker::{BranchPicker, FetchOrigin};
use crate::machines::{MachineId, Machines, ProjectKey};
use crate::project_copies::{CopyRow, render_copy_aside, render_copy_row};
use crate::project_info::workspace_icon;
use crate::project_switcher::compact_path;

use super::AgentView;
use super::agent_picker::agent_on_machine;
use super::composer::{ChipStyle, picker_chip, static_chip};
use super::workspace_setup::new_workspace_label;

impl AgentView {
    /// The branch the thread's folder has checked out, marked as a worktree's or pasture's,
    /// with its folder in the tooltip.
    pub(super) fn render_strip_branch(
        &self,
        id: &'static str,
        style: ChipStyle,
        cx: &App,
    ) -> Option<AnyElement> {
        self.thread_branch(cx).map(|(branch, icon, folder)| {
            let tooltip = Tooltip::text(folder.display().to_string());
            if style == ChipStyle::PanelRow {
                return static_chip(id, Icon::new(icon), branch, style)
                    .debug_selector(move || id.into())
                    .tooltip(tooltip)
                    .into_any_element();
            }
            h_flex()
                .id(id)
                .debug_selector(move || id.into())
                .min_w_0()
                .max_w(px(240.))
                .h(px(22.))
                .px_1p5()
                .gap_1()
                .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
                .child(
                    div().min_w_0().child(
                        Label::new(branch)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .tooltip(tooltip)
                .into_any_element()
        })
    }

    /// What a planned worktree or pasture starts from, "From main", opening the branch list
    /// (t3code's branch toolbar).
    pub(super) fn render_base_picker(
        &self,
        plan: PlannedWorkspace,
        style: ChipStyle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let git = self.draft_git.clone().unwrap_or_default();
        let base = match &plan.base {
            Some(base) => base.clone(),
            None if self.draft_git.is_some() => git.default_base(),
            None => self
                .thread_branch(cx)
                .map(|(branch, _, _)| branch.to_string())
                .unwrap_or_else(|| "HEAD".into()),
        };
        let fetch = self.fetch_origin(cx);
        let chip = picker_chip(
            "new-thread-base-trigger",
            Icon::new(IconName::GitBranch),
            format!("From {base}").into(),
            style,
            true,
            cx,
        );
        let view = cx.weak_entity();
        let menu = PopoverMenu::new("new-thread-base")
            .menu(move |window, cx| {
                let view = view.clone();
                let git = git.clone();
                let base = base.clone();
                let fetch = fetch.clone();
                Some(cx.new(|cx| {
                    BranchPicker::new(
                        git,
                        base,
                        fetch,
                        move |branch, _, cx| {
                            view.update(cx, |view, cx| view.change_new_thread_base(branch, cx))
                                .log_err();
                        },
                        window,
                        cx,
                    )
                }))
            })
            .trigger_with_tooltip(chip, Tooltip::text("What the Branch Starts From"))
            .full_width(style == ChipStyle::PanelRow)
            .anchor(gpui::Anchor::TopRight)
            .offset(gpui::point(px(0.), px(4.)));
        div()
            .debug_selector(|| "new-thread-base".into())
            .when(style == ChipStyle::PanelRow, |this| this.w_full())
            .min_w_0()
            .child(menu)
            .into_any_element()
    }

    /// Fetch in the branch list: `git fetch origin` in the draft's folder, whose branches the
    /// list and the strip then show.
    fn fetch_origin(&self, cx: &Context<Self>) -> Option<FetchOrigin> {
        let folder = {
            let store = self.store.read(cx);
            let thread = store.thread(self.thread_id)?;
            match thread.starting_folder() {
                Some(folder) if thread.in_workspaces() => folder.clone(),
                _ => store.project(thread.project_id)?.path.clone(),
            }
        };
        let store = self.store.clone();
        let view = cx.weak_entity();
        Some(Rc::new(move |cx: &mut App| {
            let fetched = store.read(cx).fetch_origin(folder.clone(), cx);
            let view = view.clone();
            let store = store.clone();
            let folder = folder.clone();
            cx.spawn(async move |cx| {
                let git = fetched.await?;
                store.update(cx, |store, _| store.keep_git(folder, git.clone()));
                view.update(cx, |view, cx| {
                    view.draft_git = Some(git.clone());
                    cx.notify();
                })?;
                Ok(git)
            })
        }))
    }

    /// Where the new thread works: the project's own folder, a new worktree or pasture, or
    /// one of its worktrees and pastures.
    pub(super) fn render_checkout_picker(
        &self,
        style: ChipStyle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = self.store.read(cx);
        let current = store
            .thread(self.thread_id)
            .and_then(|thread| thread.workspace.clone());
        let planned = store
            .thread(self.thread_id)
            .and_then(|thread| thread.planned_workspace.as_ref())
            .map(|plan| plan.kind);
        let (icon, label) = match (planned, store.thread_workspace(self.thread_id)) {
            (Some(kind), _) => (workspace_icon(kind), new_workspace_label(kind)),
            (None, Some(workspace)) => (workspace_icon(workspace.kind), workspace.kind.label()),
            (None, None) => (IconName::Folder, "Local"),
        };
        let existing: Vec<(PathBuf, WorkspaceKind, SharedString)> = {
            store
                .thread(self.thread_id)
                .and_then(|thread| store.project(thread.project_id))
                .map(|project| project.workspaces.clone())
                .unwrap_or_default()
                .into_iter()
                .filter(|workspace| !workspace.removed)
                .map(|workspace| {
                    let branch = store
                        .git_head(&workspace.path)
                        .map(|head| head.branch.clone())
                        .or_else(|| workspace.branch.clone())
                        .unwrap_or_else(|| workspace.kind.label().to_string());
                    (workspace.path, workspace.kind, branch.into())
                })
                .collect()
        };
        // Until the repository is read, a new worktree or pasture is offered and the server
        // says if it can't be made.
        let is_repository = self.draft_git.as_ref().is_none_or(|git| git.is_repository);
        let pasture_unsupported = matches!(
            self.draft_git.as_ref().map(|git| &git.pastures),
            Some(PastureSupport::Unsupported(_))
        );
        if !is_repository && existing.is_empty() {
            return static_chip("new-thread-checkout", Icon::new(icon), label.into(), style)
                .debug_selector(|| "new-thread-checkout".into())
                .tooltip(Tooltip::text(
                    "Not a git repository: threads work in its folder",
                ))
                .into_any_element();
        }
        let chip = picker_chip(
            "new-thread-checkout-trigger",
            Icon::new(icon),
            label.into(),
            style,
            true,
            cx,
        );
        let view = cx.weak_entity();
        let menu = PopoverMenu::new("new-thread-checkout")
            .menu(move |window, cx| {
                let view = view.clone();
                let current = current.clone();
                let existing = existing.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    let choose = |choice: WorkspaceChoice| {
                        let view = view.clone();
                        move |_: &mut Window, cx: &mut App| {
                            view.update(cx, |view, cx| {
                                view.change_new_thread_checkout(choice.clone(), cx)
                            })
                            .log_err();
                        }
                    };
                    menu = menu
                        .header("Where It Works")
                        .item(
                            ContextMenuEntry::new("Local checkout")
                                .icon(IconName::Folder)
                                .icon_color(Color::Muted)
                                .toggleable(
                                    IconPosition::End,
                                    current.is_none() && planned.is_none(),
                                )
                                .handler(choose(WorkspaceChoice::Checkout)),
                        )
                        .item(
                            ContextMenuEntry::new("New worktree")
                                .icon(workspace_icon(WorkspaceKind::Worktree))
                                .icon_color(Color::Muted)
                                .toggleable(
                                    IconPosition::End,
                                    planned == Some(WorkspaceKind::Worktree),
                                )
                                .disabled(!is_repository)
                                .handler(choose(WorkspaceChoice::New {
                                    kind: WorkspaceKind::Worktree,
                                    base: None,
                                    branch: None,
                                })),
                        )
                        .item(
                            ContextMenuEntry::new("New pasture")
                                .icon(workspace_icon(WorkspaceKind::Pasture))
                                .icon_color(Color::Muted)
                                .toggleable(
                                    IconPosition::End,
                                    planned == Some(WorkspaceKind::Pasture),
                                )
                                .disabled(!is_repository || pasture_unsupported)
                                .handler(choose(WorkspaceChoice::New {
                                    kind: WorkspaceKind::Pasture,
                                    base: None,
                                    branch: None,
                                })),
                        );
                    if !existing.is_empty() {
                        menu = menu.separator().header("Existing");
                        for (path, kind, branch) in &existing {
                            menu = menu.item(
                                ContextMenuEntry::new(branch.clone())
                                    .icon(workspace_icon(*kind))
                                    .icon_color(Color::Muted)
                                    .toggleable(IconPosition::End, current.as_ref() == Some(path))
                                    .handler(choose(WorkspaceChoice::Existing(path.clone()))),
                            );
                        }
                    }
                    menu
                }))
            })
            .trigger_with_tooltip(chip, Tooltip::text("Where the Thread Works"))
            .full_width(style == ChipStyle::PanelRow)
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));
        div()
            .debug_selector(|| "new-thread-checkout-menu".into())
            .when(style == ChipStyle::PanelRow, |this| this.w_full())
            .child(menu)
            .into_any_element()
    }

    /// Where a Workspaces thread works: the folder it was started in, shown as its path, or a
    /// new worktree or pasture of that folder's repository.
    pub(super) fn render_folder_picker(
        &self,
        style: ChipStyle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = self.store.read(cx);
        let (Some(thread), Some(folder)) = (
            store.thread(self.thread_id),
            store.thread_folder(self.thread_id),
        ) else {
            return div().into_any_element();
        };
        let in_starting_folder = thread.started_in.is_none();
        let planned = thread.planned_workspace.as_ref().map(|plan| plan.kind);
        let icon = match planned {
            Some(kind) => workspace_icon(kind),
            None => store
                .thread_workspace(self.thread_id)
                .filter(|_| !in_starting_folder)
                .map_or(IconName::Folder, |workspace| workspace_icon(workspace.kind)),
        };
        let label: SharedString = match planned {
            Some(kind) => new_workspace_label(kind).into(),
            None => compact_path(&folder).into(),
        };
        let tooltip = folder.display().to_string();
        // Offered only once the folder is known to be in git.
        let is_repository = self.draft_git.as_ref().is_some_and(|git| git.is_repository);
        if !is_repository {
            return static_chip("new-thread-folder", Icon::new(icon), label, style)
                .debug_selector(|| "new-thread-folder".into())
                .tooltip(Tooltip::text(tooltip))
                .into_any_element();
        }
        let pasture_unsupported = matches!(
            self.draft_git.as_ref().map(|git| &git.pastures),
            Some(PastureSupport::Unsupported(_))
        );
        let chip = picker_chip(
            "new-thread-folder-trigger",
            Icon::new(icon),
            label,
            style,
            true,
            cx,
        );
        let view = cx.weak_entity();
        let menu = PopoverMenu::new("new-thread-folder")
            .menu(move |window, cx| {
                let view = view.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let choose = |choice: WorkspaceChoice| {
                        let view = view.clone();
                        move |_: &mut Window, cx: &mut App| {
                            view.update(cx, |view, cx| {
                                view.change_new_thread_checkout(choice.clone(), cx)
                            })
                            .log_err();
                        }
                    };
                    menu.header("Where It Works")
                        .item(
                            ContextMenuEntry::new("Current checkout")
                                .icon(IconName::Folder)
                                .icon_color(Color::Muted)
                                .toggleable(
                                    IconPosition::End,
                                    in_starting_folder && planned.is_none(),
                                )
                                .handler(choose(WorkspaceChoice::Checkout)),
                        )
                        .item(
                            ContextMenuEntry::new("New worktree")
                                .icon(workspace_icon(WorkspaceKind::Worktree))
                                .icon_color(Color::Muted)
                                .toggleable(
                                    IconPosition::End,
                                    planned == Some(WorkspaceKind::Worktree),
                                )
                                .handler(choose(WorkspaceChoice::New {
                                    kind: WorkspaceKind::Worktree,
                                    base: None,
                                    branch: None,
                                })),
                        )
                        .item(
                            ContextMenuEntry::new("New pasture")
                                .icon(workspace_icon(WorkspaceKind::Pasture))
                                .icon_color(Color::Muted)
                                .toggleable(
                                    IconPosition::End,
                                    planned == Some(WorkspaceKind::Pasture),
                                )
                                .disabled(pasture_unsupported)
                                .handler(choose(WorkspaceChoice::New {
                                    kind: WorkspaceKind::Pasture,
                                    base: None,
                                    branch: None,
                                })),
                        )
                }))
            })
            .trigger_with_tooltip(chip, Tooltip::text(tooltip))
            .full_width(style == ChipStyle::PanelRow)
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));
        div()
            .debug_selector(|| "new-thread-folder-menu".into())
            .when(style == ChipStyle::PanelRow, |this| this.w_full())
            .child(menu)
            .into_any_element()
    }

    /// The machine the new thread runs on, with the project's checkouts on other machines to
    /// move it to. Shown only when there are other machines, and not in a workspace pane,
    /// which belongs to its machine.
    pub(super) fn render_machine_picker(
        &self,
        style: ChipStyle,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let machines = Machines::global(cx).read(cx);
        if !machines.has_remotes() || self.is_in_pane {
            return None;
        }
        let store = self.store.read(cx);
        let machine = store.machine();
        let project_id = store.thread(self.thread_id)?.project_id;
        let agent_id = self.agent_id.clone()?;
        let members = machines
            .group_of(machine, project_id, cx)
            .map(|group| group.members)
            .unwrap_or_default();
        let icon = Icon::new(machines.machine_icon(machine, cx));
        let label = machines.label(machine, cx);
        if members.len() < 2 {
            return Some(static_chip("new-thread-machine", icon, label, style).into_any_element());
        }
        let current = ProjectKey {
            machine,
            project: project_id,
        };
        // Each copy of the project, how it stands in git, and whether the thread can move there.
        let rows: Vec<(ProjectKey, CopyRow)> = members
            .iter()
            .map(|(member_machine, project)| {
                let client = machines.client(*member_machine, cx);
                let (unusable, uses_agent) = agent_on_machine(client.as_ref(), &agent_id, cx);
                let key = ProjectKey {
                    machine: *member_machine,
                    project: project.id,
                };
                let folder = match member_machine {
                    MachineId::Local => compact_path(&project.path),
                    _ => project.path.display().to_string(),
                };
                let status = client.and_then(|client| {
                    client
                        .read(cx)
                        .projects()
                        .read(cx)
                        .copy_status(project.id)
                        .cloned()
                });
                let row = CopyRow {
                    machine_icon: machines.machine_icon(*member_machine, cx),
                    machine: machines.label(*member_machine, cx),
                    route_mark: machines.route_mark(*member_machine, cx),
                    folder: folder.into(),
                    status,
                    unusable,
                    uses_agent,
                    is_current: key == current,
                };
                (key, row)
            })
            .collect();
        let chip = picker_chip("new-thread-machine-trigger", icon, label, style, true, cx);
        let view = cx.weak_entity();
        Some(
            PopoverMenu::new("new-thread-machine")
                .menu(move |window, cx| {
                    let view = view.clone();
                    let rows = rows.clone();
                    Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                        let first = rows.first().and_then(|(_, row)| row.status.clone());
                        for (project, row) in &rows {
                            let view = view.clone();
                            let project = *project;
                            let is_usable = row.unusable.is_none();
                            let aside = row.status.clone().map(|status| {
                                let row = row.clone();
                                DocumentationAside::new(
                                    DocumentationSide::Right,
                                    Rc::new(move |_| {
                                        render_copy_aside(&row, &status, crate::clock::now())
                                    }),
                                )
                            });
                            let row = row.clone();
                            let first = first.clone();
                            menu = menu
                                .item(ContextMenuItem::custom_entry(
                                    move |_, cx| render_copy_row(&row, first.as_ref(), cx),
                                    move |_, cx| {
                                        view.update(cx, |view, cx| {
                                            view.change_new_thread_machine(project, cx)
                                        })
                                        .log_err();
                                    },
                                    aside,
                                ))
                                .selectable(is_usable);
                        }
                        menu
                    }))
                })
                .trigger_with_tooltip(chip, Tooltip::text("Machine"))
                .full_width(style == ChipStyle::PanelRow)
                .anchor(gpui::Anchor::TopLeft)
                .offset(gpui::point(px(0.), px(4.)))
                .into_any_element(),
        )
        .map(|menu| {
            div()
                .debug_selector(|| "new-thread-machine-picker".into())
                .when(style == ChipStyle::PanelRow, |this| this.w_full())
                .child(menu)
                .into_any_element()
        })
    }

    /// A chat's machine: any machine, as a chat starts on this one and can move before its
    /// first message.
    pub(super) fn render_chat_machine_picker(
        &self,
        style: ChipStyle,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let machines = Machines::global(cx).read(cx);
        if !machines.has_remotes() || self.is_in_pane {
            return None;
        }
        let machine = self.store.read(cx).machine();
        let agent_id = self.agent_id.clone()?;
        let rows: Vec<(MachineId, CopyRow)> = machines
            .clients()
            .iter()
            .map(|client| {
                let member_machine = client.read(cx).machine();
                let (unusable, uses_agent) = agent_on_machine(Some(client), &agent_id, cx);
                let row = CopyRow {
                    machine_icon: machines.machine_icon(member_machine, cx),
                    machine: machines.label(member_machine, cx),
                    route_mark: machines.route_mark(member_machine, cx),
                    folder: SharedString::default(),
                    status: None,
                    unusable,
                    uses_agent,
                    is_current: member_machine == machine,
                };
                (member_machine, row)
            })
            .collect();
        let chip = picker_chip(
            "new-thread-machine-trigger",
            Icon::new(machines.machine_icon(machine, cx)),
            machines.label(machine, cx),
            style,
            true,
            cx,
        );
        let view = cx.weak_entity();
        let menu = PopoverMenu::new("new-thread-machine")
            .menu(move |window, cx| {
                let view = view.clone();
                let rows = rows.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for (machine, row) in &rows {
                        let view = view.clone();
                        let chats = ProjectKey {
                            machine: *machine,
                            project: ProjectId::CHATS,
                        };
                        let is_usable = row.unusable.is_none();
                        let row = row.clone();
                        menu = menu
                            .custom_entry(
                                move |_, cx| render_copy_row(&row, None, cx),
                                move |_, cx| {
                                    view.update(cx, |view, cx| {
                                        view.change_new_thread_machine(chats, cx)
                                    })
                                    .log_err();
                                },
                            )
                            .selectable(is_usable);
                    }
                    menu
                }))
            })
            .trigger_with_tooltip(chip, Tooltip::text("Machine"))
            .full_width(style == ChipStyle::PanelRow)
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));
        Some(
            div()
                .debug_selector(|| "new-thread-machine-picker".into())
                .when(style == ChipStyle::PanelRow, |this| this.w_full())
                .child(menu)
                .into_any_element(),
        )
    }
}

/// A Workspaces thread's folder where a project thread's title bar has its project. It isn't a
/// link: there's no project to start a thread in.
pub(super) fn render_folder_crumb(folder: PathBuf) -> AnyElement {
    let name = folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    h_flex()
        .flex_none()
        .gap_1()
        .child(
            h_flex()
                .id("thread-header-folder")
                .debug_selector(|| "thread-header-folder".into())
                .gap_1p5()
                .px_1()
                .py_0p5()
                .child(
                    Icon::new(IconName::Folder)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    div().max_w(px(160.)).child(
                        Label::new(name)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
                )
                .tooltip(Tooltip::text(folder.display().to_string())),
        )
        .child(Label::new("/").size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}
