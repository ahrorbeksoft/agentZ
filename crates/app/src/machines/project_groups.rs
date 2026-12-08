//! Every machine's projects as the projects list shows them: combined into groups as the
//! grouping settings say (t3code's `buildProjectGroups`).

use std::time::SystemTime;

use agentz_protocol::{PeerCheckout, PeerCheckouts};
use collections::HashMap;
use gpui::App;
use projects::{Project, ProjectId, ThreadOrder};
use ui::SharedString;

use crate::app_settings::AppSettingsStore;
use crate::project_store::ProjectStore;

use super::{GroupKey, MachineId, Machines, ProjectGroup, ProjectGroupingMode, ProjectKey, Scope};

impl Machines {
    /// Every machine's projects, combined as the grouping settings say, in the machines'
    /// order or by latest activity.
    pub fn project_groups(&self, cx: &App) -> Vec<ProjectGroup> {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let mut projects = Vec::new();
        let mut activity = HashMap::default();
        for client in &self.clients {
            let client = client.read(cx);
            let machine = client.machine();
            let store = client.projects().read(cx);
            for project in store.projects() {
                activity.insert(
                    ProjectKey {
                        machine,
                        project: project.id,
                    },
                    latest_activity(store, project.id),
                );
                projects.push((machine, project.clone()));
            }
        }
        let mut groups = build_project_groups(
            projects,
            settings.project_grouping,
            &settings.project_grouping_overrides,
            settings.show_repository_owner,
        );
        if self.thread_order(cx) == ThreadOrder::LastActivity {
            let group_activity = |group: &ProjectGroup| {
                group
                    .members
                    .iter()
                    .filter_map(|(machine, project)| {
                        *activity.get(&ProjectKey {
                            machine: *machine,
                            project: project.id,
                        })?
                    })
                    .max()
            };
            // Stable, so projects without threads keep their added order at the end.
            groups.sort_by_cached_key(|group| std::cmp::Reverse(group_activity(group)));
        }
        groups
    }

    /// The name the project shows under everywhere: its combined project's when it has copies
    /// on other machines, as the project picker names it, else its own.
    pub fn project_label(&self, machine: MachineId, project: &Project, cx: &App) -> SharedString {
        if project.repository.is_none() {
            return project.name();
        }
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let projects = self
            .clients
            .iter()
            .flat_map(|client| {
                let client = client.read(cx);
                let machine = client.machine();
                client
                    .projects()
                    .read(cx)
                    .projects()
                    .iter()
                    .filter(|project| project.repository.is_some())
                    .map(move |project| (machine, project.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        build_project_groups(
            projects,
            settings.project_grouping,
            &settings.project_grouping_overrides,
            settings.show_repository_owner,
        )
        .into_iter()
        .find(|group| group.contains(machine, project.id))
        .map_or_else(|| project.name(), |group| group.name())
    }

    /// The copy whose icon stands for the project, when that isn't the project itself: the
    /// first copy of its combined project (This Mac's), as the projects list and Settings show
    /// it. An image picked on this Mac isn't in the other machines' copies, so a thread there
    /// would show a letter tile. `None` for a project that's alone or is that first copy.
    pub fn shared_icon_project(
        &self,
        machine: MachineId,
        project: &Project,
        cx: &App,
    ) -> Option<(MachineId, Project)> {
        let repository = project.repository.as_ref()?;
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let logical = |machine: MachineId, project: &Project| {
            let physical = GroupKey::of_project(ProjectKey {
                machine,
                project: project.id,
            });
            let mode = settings
                .project_grouping_overrides
                .get(&physical)
                .copied()
                .unwrap_or(settings.project_grouping);
            logical_key(project, mode)
        };
        let key = logical(machine, project)?;
        for client in &self.clients {
            let client = client.read(cx);
            let other_machine = client.machine();
            for other in client.projects().read(cx).projects() {
                let is_copy = other
                    .repository
                    .as_ref()
                    .is_some_and(|other| other.canonical_key == repository.canonical_key)
                    && logical(other_machine, other).as_ref() == Some(&key);
                if !is_copy {
                    continue;
                }
                if other_machine == machine && other.id == project.id {
                    return None;
                }
                return Some((other_machine, other.clone()));
            }
        }
        None
    }

    /// The machines a group is on, for its badge (t3code's `ProjectEnvironmentBadge`):
    /// nothing when it's only on this Mac.
    pub fn group_machines_label(&self, group: &ProjectGroup, cx: &App) -> Option<SharedString> {
        let machines = group.machines();
        if machines == [MachineId::Local] {
            return None;
        }
        let labels: Vec<SharedString> = machines
            .into_iter()
            .map(|machine| self.label(machine, cx))
            .collect();
        Some(labels.join(", ").into())
    }

    /// The checkout of the group whose newest thread is newest, which New Thread offers first.
    pub fn last_used_member(&self, group: &ProjectGroup, cx: &App) -> Option<ProjectKey> {
        self.threads_where(cx, |machine, thread| {
            group.contains(machine, thread.project_id)
        })
        .into_iter()
        .max_by_key(|(_, thread)| thread.created_at.or(thread.last_activity_at))
        .map(|(machine, thread)| ProjectKey {
            machine,
            project: thread.project_id,
        })
    }

    /// The checkout New Thread starts in: the one used last while its machine is online, or
    /// else the first online one. The draft's machine picker moves it to another.
    pub fn new_thread_member(&self, group: &ProjectGroup, cx: &App) -> Option<ProjectKey> {
        self.last_used_member(group, cx)
            .filter(|member| self.is_online(member.machine, cx))
            .or_else(|| {
                group
                    .members
                    .iter()
                    .find(|(machine, _)| self.is_online(*machine, cx))
                    .map(|(machine, project)| ProjectKey {
                        machine: *machine,
                        project: project.id,
                    })
            })
    }

    /// Whether every machine the group is on is unreachable.
    pub fn is_group_offline(&self, group: &ProjectGroup, cx: &App) -> bool {
        group
            .machines()
            .into_iter()
            .all(|machine| !self.is_online(machine, cx))
    }

    pub fn group(&self, key: &GroupKey, cx: &App) -> Option<ProjectGroup> {
        self.project_groups(cx)
            .into_iter()
            .find(|group| &group.key == key)
    }

    /// The group a project belongs to.
    pub fn group_of(
        &self,
        machine: MachineId,
        project: ProjectId,
        cx: &App,
    ) -> Option<ProjectGroup> {
        self.project_groups(cx)
            .into_iter()
            .find(|group| group.contains(machine, project))
    }

    /// The groups the scope shows.
    pub fn visible_groups(&self, cx: &App) -> Vec<ProjectGroup> {
        self.groups_in(&self.scope(cx), cx)
    }

    pub(super) fn groups_in(&self, scope: &Scope, cx: &App) -> Vec<ProjectGroup> {
        let groups = self.project_groups(cx);
        match scope {
            Scope::All => groups,
            Scope::Chats => Vec::new(),
            Scope::Group(key) => groups
                .into_iter()
                .filter(|group| &group.key == key)
                .collect(),
        }
    }
}

/// t3code's `buildProjectGroups`: a group per logical key, members in the order given, and
/// t3code's label rule for groups of several.
pub(super) fn build_project_groups(
    projects: Vec<(MachineId, Project)>,
    mode: ProjectGroupingMode,
    overrides: &std::collections::BTreeMap<GroupKey, ProjectGroupingMode>,
    show_repository_owner: bool,
) -> Vec<ProjectGroup> {
    let mut groups: Vec<ProjectGroup> = Vec::new();
    for (machine, project) in projects {
        let physical = GroupKey::of_project(ProjectKey {
            machine,
            project: project.id,
        });
        let mode = overrides.get(&physical).copied().unwrap_or(mode);
        let key = logical_key(&project, mode).unwrap_or(physical);
        match groups.iter_mut().find(|group| group.key == key) {
            Some(group) => group.members.push((machine, project)),
            None => groups.push(ProjectGroup {
                key,
                label: project.name(),
                members: vec![(machine, project)],
            }),
        }
    }
    for group in &mut groups {
        if group.members.len() > 1 {
            group.label = group_label(&group.members, show_repository_owner);
        }
    }
    groups
}

/// The key projects combine by, or `None` to stand alone.
fn logical_key(project: &Project, mode: ProjectGroupingMode) -> Option<GroupKey> {
    let repository = project.repository.as_ref()?;
    let key = match mode {
        ProjectGroupingMode::Separate => return None,
        ProjectGroupingMode::Repository => repository.canonical_key.clone(),
        ProjectGroupingMode::RepositoryPath => {
            match path_in_repository(&project.path, &repository.root_path) {
                Some(relative) if !relative.is_empty() => {
                    format!("{}::{relative}", repository.canonical_key)
                }
                _ => repository.canonical_key.clone(),
            }
        }
    };
    Some(GroupKey(format!("repository:{key}")))
}

/// The project's folder inside its repository, with `/` separators; empty at the top.
fn path_in_repository(path: &std::path::Path, root: &std::path::Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    Some(
        relative
            .components()
            .map(|component| component.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// t3code's `deriveProjectGroupLabel`: the members' shared name unless it's just the
/// repository's, else `owner/repo` (unless the owner is hidden), else the repository's name,
/// else the first member's. Names are compared ignoring case, so an `agentZ` folder of the
/// `agentz` repository is still just the repository's name.
fn group_label(members: &[(MachineId, Project)], show_repository_owner: bool) -> SharedString {
    fn same(a: &str, b: &str) -> bool {
        a.to_lowercase() == b.to_lowercase()
    }
    fn unique(values: impl Iterator<Item = Option<String>>) -> Vec<String> {
        let mut unique: Vec<String> = Vec::new();
        for value in values.flatten() {
            let value = value.trim().to_string();
            if !value.is_empty() && !unique.iter().any(|other| same(other, &value)) {
                unique.push(value);
            }
        }
        unique
    }
    let names = unique(
        members
            .iter()
            .map(|(_, project)| Some(project.name().to_string())),
    );
    let display_names = unique(members.iter().map(|(_, project)| {
        project
            .repository
            .as_ref()
            .and_then(|repository| repository.display_name.clone())
    }));
    let repository_names = unique(members.iter().map(|(_, project)| {
        project
            .repository
            .as_ref()
            .and_then(|repository| repository.name.clone())
    }));
    let is_repository_name = |name: &str| {
        display_names
            .iter()
            .chain(&repository_names)
            .any(|other| same(other, name))
    };
    match (
        names.as_slice(),
        display_names.as_slice(),
        repository_names.as_slice(),
    ) {
        ([name], _, _) if !is_repository_name(name) => name.clone().into(),
        (_, [display_name], _) if show_repository_owner => display_name.clone().into(),
        (_, _, [repository_name]) => repository_name.clone().into(),
        _ => members
            .first()
            .map(|(_, project)| project.name())
            .unwrap_or_default(),
    }
}

/// For each of the machine's projects combined with others, those on other machines.
pub(super) fn peer_checkouts(
    groups: &[ProjectGroup],
    machine: MachineId,
    label: impl Fn(MachineId) -> String,
) -> Vec<PeerCheckouts> {
    let mut checkouts = Vec::new();
    for group in groups {
        let elsewhere: Vec<PeerCheckout> = group
            .members
            .iter()
            .filter(|(member_machine, _)| *member_machine != machine)
            .map(|(member_machine, project)| PeerCheckout {
                machine: label(*member_machine),
                path: project.path.clone(),
            })
            .collect();
        if elsewhere.is_empty() {
            continue;
        }
        for (member_machine, project) in &group.members {
            if *member_machine == machine {
                checkouts.push(PeerCheckouts {
                    project_id: project.id,
                    checkouts: elsewhere.clone(),
                });
            }
        }
    }
    checkouts
}

fn latest_activity(store: &ProjectStore, project: ProjectId) -> Option<SystemTime> {
    store
        .threads()
        .iter()
        .filter(|thread| thread.project_id == project)
        .filter_map(|thread| thread.last_activity_at)
        .max()
}
