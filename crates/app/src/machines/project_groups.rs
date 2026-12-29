//! Every machine's projects as the projects list shows them: combined into groups as the
//! grouping settings say (t3code's `buildProjectGroups`).

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::{PeerCheckout, PeerCheckouts};
use collections::HashMap;
use gpui::App;
use projects::{Project, ProjectId, ThreadOrder};
use ui::SharedString;

use crate::app_settings::AppSettingsStore;

use super::{GroupKey, MachineId, Machines, ProjectGroup, ProjectGroupingMode, ProjectKey, Scope};

#[derive(PartialEq, Eq)]
struct ProjectGroupsCacheKey {
    revisions: Vec<(MachineId, u64)>,
    grouping: ProjectGroupingMode,
    overrides: BTreeMap<GroupKey, ProjectGroupingMode>,
    show_repository_owner: bool,
    thread_order: Option<ThreadOrder>,
}

impl ProjectGroupsCacheKey {
    fn capture(machines: &Machines, cx: &App) -> Self {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let revisions = machines
            .clients
            .iter()
            .map(|client| {
                let client = client.read(cx);
                (client.machine(), client.projects().read(cx).revision())
            })
            .collect();
        Self {
            revisions,
            grouping: settings.project_grouping,
            overrides: settings.project_grouping_overrides.clone(),
            show_repository_owner: settings.show_repository_owner,
            thread_order: machines.optional_thread_order(cx),
        }
    }

    fn matches(&self, machines: &Machines, cx: &App) -> bool {
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        if self.grouping != settings.project_grouping
            || self.show_repository_owner != settings.show_repository_owner
            || self.thread_order != machines.optional_thread_order(cx)
            || self.revisions.len() != machines.clients.len()
            || self.overrides != settings.project_grouping_overrides
        {
            return false;
        }
        self.revisions
            .iter()
            .zip(&machines.clients)
            .all(|((machine, revision), client)| {
                let client = client.read(cx);
                client.machine() == *machine && client.projects().read(cx).revision() == *revision
            })
    }
}

pub(super) struct CachedProjectGroups {
    key: ProjectGroupsCacheKey,
    pub(super) groups: Vec<ProjectGroup>,
    pub(super) by_key: HashMap<GroupKey, usize>,
    pub(super) by_project: HashMap<ProjectKey, usize>,
}

impl CachedProjectGroups {
    pub(super) fn group(&self, key: &GroupKey) -> Option<&ProjectGroup> {
        let &index = self.by_key.get(key)?;
        self.groups.get(index)
    }

    pub(super) fn group_of(&self, machine: MachineId, project: ProjectId) -> Option<&ProjectGroup> {
        let &index = self.by_project.get(&ProjectKey { machine, project })?;
        self.groups.get(index)
    }
}

impl Machines {
    fn optional_thread_order(&self, cx: &App) -> Option<ThreadOrder> {
        self.clients
            .first()
            .map(|client| client.read(cx).projects().read(cx).thread_order())
    }

    pub(super) fn cached_project_groups(&self, cx: &App) -> Rc<CachedProjectGroups> {
        if let Some(cached) = self.project_groups_cache.borrow().as_ref()
            && cached.key.matches(self, cx)
        {
            return cached.clone();
        }
        let key = ProjectGroupsCacheKey::capture(self, cx);
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let mut projects = Vec::new();
        let mut activity: HashMap<ProjectKey, SystemTime> = HashMap::default();
        let sort_by_activity = key.thread_order == Some(ThreadOrder::LastActivity);
        for client in &self.clients {
            let client = client.read(cx);
            let machine = client.machine();
            let store = client.projects().read(cx);
            if sort_by_activity {
                for thread in store.threads() {
                    if let Some(at) = thread.last_activity_at {
                        let project_key = ProjectKey {
                            machine,
                            project: thread.project_id,
                        };
                        activity
                            .entry(project_key)
                            .and_modify(|latest| {
                                if at > *latest {
                                    *latest = at;
                                }
                            })
                            .or_insert(at);
                    }
                }
            }
            for project in store.projects() {
                projects.push((machine, project.clone()));
            }
        }
        let mut groups = build_project_groups(
            projects,
            settings.project_grouping,
            &settings.project_grouping_overrides,
            settings.show_repository_owner,
        );
        if sort_by_activity {
            let group_activity = |group: &ProjectGroup| {
                group
                    .members
                    .iter()
                    .filter_map(|(machine, project)| {
                        activity
                            .get(&ProjectKey {
                                machine: *machine,
                                project: project.id,
                            })
                            .copied()
                    })
                    .max()
            };
            // Stable, so projects without threads keep their added order at the end.
            groups.sort_by_cached_key(|group| std::cmp::Reverse(group_activity(group)));
        }
        let mut by_key = HashMap::default();
        let mut by_project = HashMap::default();
        for (index, group) in groups.iter().enumerate() {
            by_key.insert(group.key.clone(), index);
            for (machine, project) in &group.members {
                by_project.insert(
                    ProjectKey {
                        machine: *machine,
                        project: project.id,
                    },
                    index,
                );
            }
        }
        let cached = Rc::new(CachedProjectGroups {
            key,
            groups,
            by_key,
            by_project,
        });
        *self.project_groups_cache.borrow_mut() = Some(cached.clone());
        cached
    }

    /// Every machine's projects, combined as the grouping settings say, in the machines'
    /// order or by latest activity.
    pub fn project_groups(&self, cx: &App) -> Vec<ProjectGroup> {
        self.cached_project_groups(cx).groups.clone()
    }

    /// The name the project shows under everywhere: its combined project's when it has copies
    /// on other machines, as the project picker names it, else its own.
    pub fn project_label(&self, machine: MachineId, project: &Project, cx: &App) -> SharedString {
        if project.repository.is_none() {
            return project.name();
        }
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let physical = GroupKey::of_project(ProjectKey {
            machine,
            project: project.id,
        });
        let mode = settings
            .project_grouping_overrides
            .get(&physical)
            .copied()
            .unwrap_or(settings.project_grouping);
        let key = logical_key(project, mode).unwrap_or(physical);
        let cached = self.cached_project_groups(cx);
        cached
            .group(&key)
            .filter(|group| group.contains(machine, project.id))
            .map_or_else(|| project.name(), ProjectGroup::name)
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
        project.repository.as_ref()?;
        let settings = AppSettingsStore::global(cx).read(cx).settings();
        let physical = GroupKey::of_project(ProjectKey {
            machine,
            project: project.id,
        });
        let mode = settings
            .project_grouping_overrides
            .get(&physical)
            .copied()
            .unwrap_or(settings.project_grouping);
        let key = logical_key(project, mode)?;
        let cached = self.cached_project_groups(cx);
        let group = cached.group(&key)?;
        let (other_machine, other) = group.members.first()?;
        if *other_machine == machine && other.id == project.id {
            return None;
        }
        Some((*other_machine, other.clone()))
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
            .all(|machine| self.shows_offline(machine, cx))
    }

    pub fn group(&self, key: &GroupKey, cx: &App) -> Option<ProjectGroup> {
        self.cached_project_groups(cx).group(key).cloned()
    }

    /// The group a project belongs to.
    pub fn group_of(
        &self,
        machine: MachineId,
        project: ProjectId,
        cx: &App,
    ) -> Option<ProjectGroup> {
        self.cached_project_groups(cx)
            .group_of(machine, project)
            .cloned()
    }

    /// The groups the scope shows.
    pub fn visible_groups(&self, cx: &App) -> Vec<ProjectGroup> {
        let cached = self.cached_project_groups(cx);
        match self.scope(cx) {
            Scope::All => cached.groups.clone(),
            Scope::Chats => Vec::new(),
            Scope::Group(key) => cached.group(&key).cloned().into_iter().collect(),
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
    let mut by_key: HashMap<GroupKey, usize> = HashMap::default();
    for (machine, project) in projects {
        let physical = GroupKey::of_project(ProjectKey {
            machine,
            project: project.id,
        });
        let mode = overrides.get(&physical).copied().unwrap_or(mode);
        let key = logical_key(&project, mode).unwrap_or(physical);
        match by_key.get(&key).copied() {
            Some(index) => groups[index].members.push((machine, project)),
            None => {
                by_key.insert(key.clone(), groups.len());
                groups.push(ProjectGroup {
                    key,
                    label: project.name(),
                    members: vec![(machine, project)],
                });
            }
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
pub(super) fn path_in_repository(path: &std::path::Path, root: &std::path::Path) -> Option<String> {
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
