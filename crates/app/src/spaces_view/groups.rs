//! herdr's worktree groups: a workspace in a worktree or a pasture goes with the one on its
//! repository's main checkout, listed under it, and what a workspace is called there. Removing
//! the checkout a workspace is in.

use std::path::{Path, PathBuf};

use agentz_protocol::spaces::{Space, SpaceRequest};
use agentz_protocol::workspace::WorkspaceRemoval;
use collections::HashSet;
use gpui::{App, Context, PromptLevel, Window};
use ui::prelude::*;

use super::{SpaceKey, SpacesView};
use crate::machines::MachineId;
use crate::project_switcher::compact_path;
use crate::settings_page::remove_workspace;

impl SpacesView {
    /// Every workspace, with its worktrees under their group's parent, as the menu lists them.
    pub(super) fn listed_spaces(&self, cx: &App) -> Vec<SpaceEntry> {
        space_entries(self.all_spaces(cx), |machine, space| {
            self.group_membership(machine, space, cx)
        })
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
    pub(super) fn checkout_to_delete(
        &self,
        machine: MachineId,
        space: &Space,
        cx: &App,
    ) -> Option<PathBuf> {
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
    pub(super) fn delete_checkout(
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
}

/// herdr's `workspace_entries`: a workspace in a linked worktree of a repository sits under
/// the workspace on that repository's main checkout, however it was opened. A group shows
/// once it has both; otherwise rows keep their order.
pub(super) fn space_entries(
    spaces: Vec<(MachineId, Space)>,
    membership: impl Fn(MachineId, &Space) -> Option<(PathBuf, GroupRole)>,
) -> Vec<SpaceEntry> {
    let members: Vec<(SpaceEntry, Option<(GroupKey, GroupRole)>)> = spaces
        .into_iter()
        .map(|(machine, space)| {
            let entry = SpaceEntry {
                machine,
                child: None,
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
        entries.extend(in_group(GroupRole::Parent).cloned());
        let children: Vec<&SpaceEntry> = in_group(GroupRole::Child).collect();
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
