//! The threads and artifacts the views list across machines, in the sidebar's scope and of
//! the machines its filter shows (`thread_filter.rs`).

use std::cmp::Ordering;

use agentz_protocol::artifacts::{Artifact, ArtifactId, PageTheme};
use collections::HashMap;
use gpui::{App, Context, Entity};
use projects::{ProjectId, Thread, ThreadOrder, ThreadSection, order_key, project_at};

use crate::app_settings::AppSettingsStore;
use crate::project_store::ThreadStatus;
use crate::sheet_header::MachineFilter;

use super::project_groups::CachedProjectGroups;
use super::thread_moves::CopyPlace;
use super::{MachineId, Machines, ProjectGroup, ProjectKey, Scope, ThreadKey};

/// How many threads stand each way ([`Machines::thread_counts`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadCounts {
    /// On the user, for an answer or a yes.
    pub waiting: usize,
    pub working: usize,
    /// And not seen yet.
    pub finished: usize,
}

impl Machines {
    /// The scope, or all projects when its project is gone, or chats are while they're off. A
    /// project combined or split off since keeps its scope, by the group it's in now.
    pub fn scope(&self, cx: &App) -> Scope {
        let key = match &AppSettingsStore::global(cx).read(cx).settings().scope {
            Scope::All => return Scope::All,
            Scope::Chats if Self::chats_enabled(cx) => return Scope::Chats,
            Scope::Chats => return Scope::All,
            Scope::Group(key) => key,
        };
        let cached = self.cached_project_groups(cx);
        cached
            .group(key)
            .or_else(|| {
                let project = key.project()?;
                cached.group_of(project.machine, project.project)
            })
            .map_or(Scope::All, |group| Scope::Group(group.key.clone()))
    }

    pub fn set_scope(scope: Scope, cx: &mut App) {
        AppSettingsStore::global(cx).update(cx, |settings, cx| {
            settings.update(|settings| settings.scope = scope, cx)
        });
    }

    /// The sidebar's order, kept by this Mac's server.
    pub fn thread_order(&self, cx: &App) -> ThreadOrder {
        self.local_client()
            .read(cx)
            .projects()
            .read(cx)
            .thread_order()
    }

    pub fn archived_expanded(&self, cx: &App) -> bool {
        self.local_client()
            .read(cx)
            .projects()
            .read(cx)
            .archived_expanded()
    }

    pub fn workspaces_expanded(&self, cx: &App) -> bool {
        self.local_client()
            .read(cx)
            .projects()
            .read(cx)
            .workspaces_expanded()
    }

    /// The app's theme for every machine's pages server, now and as each connects.
    pub fn set_page_theme(&mut self, theme: PageTheme, cx: &mut Context<Self>) {
        self.page_theme = Some(theme);
        self.sync_page_theme(cx);
    }

    /// Gives each server the app's theme, when it's changed or the server has connected since.
    pub(super) fn sync_page_theme(&mut self, cx: &mut Context<Self>) {
        let Some(theme) = &self.page_theme else {
            return;
        };
        for client in &self.clients {
            client.update(cx, |client, cx| client.set_page_theme(theme, cx));
        }
    }

    /// Every machine's artifacts, newest publish first. Machines that aren't connected
    /// contribute nothing.
    pub fn artifacts(&self, cx: &App) -> Vec<(MachineId, Artifact)> {
        let mut artifacts: Vec<(MachineId, Artifact)> = self
            .clients
            .iter()
            .filter(|client| !client.read(cx).shows_offline())
            .flat_map(|client| {
                let machine = client.read(cx).machine();
                client
                    .read(cx)
                    .artifacts()
                    .artifacts
                    .iter()
                    .map(move |artifact| (machine, artifact.clone()))
                    .collect::<Vec<_>>()
            })
            .collect();
        artifacts.sort_by_key(|(_, artifact)| std::cmp::Reverse(artifact.published_at()));
        artifacts
    }

    /// How many artifacts the Artifacts button shows for the picked scope, or `None` while no
    /// online machine has published anything. Avoids cloning and sorting artifacts just to count.
    pub fn scoped_artifact_count(&self, cx: &App) -> Option<usize> {
        let mut total = 0;
        for client in &self.clients {
            let client = client.read(cx);
            if !client.shows_offline() {
                total += client.artifacts().artifacts.len();
            }
        }
        if total == 0 {
            return None;
        }
        let scope = self.scope(cx);
        if scope == Scope::All {
            return Some(total);
        }
        let cached = self.cached_project_groups(cx);
        let group = match &scope {
            Scope::Group(key) => Some(cached.group(key)?),
            Scope::Chats | Scope::All => None,
        };
        let mut count = 0;
        for client in &self.clients {
            let client = client.read(cx);
            if client.shows_offline() {
                continue;
            }
            let machine = client.machine();
            for artifact in &client.artifacts().artifacts {
                let included = match (&scope, group) {
                    (Scope::Chats, _) => artifact.is_from_chat(),
                    (Scope::Group(_), Some(group)) => artifact
                        .project_id
                        .is_some_and(|project| group.contains(machine, project)),
                    _ => false,
                };
                if included {
                    count += 1;
                }
            }
        }
        Some(count)
    }

    /// The artifacts the Artifacts button counts and lists for the picked scope: the picked
    /// project's threads', chats' under Chats, or every one, chats' too, under All projects
    /// (`design/artifacts-2`, topic 1).
    pub fn scoped_artifacts(&self, cx: &App) -> Vec<(MachineId, Artifact)> {
        let artifacts = self.artifacts(cx);
        let key = match self.scope(cx) {
            Scope::All => return artifacts,
            Scope::Chats => {
                return artifacts
                    .into_iter()
                    .filter(|(_, artifact)| artifact.is_from_chat())
                    .collect();
            }
            Scope::Group(key) => key,
        };
        let Some(group) = self.group(&key, cx) else {
            return Vec::new();
        };
        artifacts
            .into_iter()
            .filter(|(machine, artifact)| {
                artifact
                    .project_id
                    .is_some_and(|project| group.contains(*machine, project))
            })
            .collect()
    }

    /// What one thread published, for its header's pill.
    pub fn artifacts_for_thread(&self, key: &ThreadKey, cx: &App) -> Vec<Artifact> {
        self.client(key.machine, cx)
            .map(|client| {
                client
                    .read(cx)
                    .artifacts()
                    .artifacts
                    .iter()
                    .filter(|artifact| artifact.thread_id == Some(key.thread))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The artifact's page URL, served by this machine's pages server: remote machines'
    /// artifacts are relayed through it (`design/artifacts`).
    pub fn artifact_link(
        &self,
        machine: MachineId,
        artifact: &ArtifactId,
        // An earlier version, or the latest with `None`, whose page follows new publishes.
        version: Option<u32>,
        cx: &App,
    ) -> Option<String> {
        // A browser opens each machine's page from that machine, where it reached it.
        #[cfg(target_family = "wasm")]
        let (pages, machine_name) = (
            browser_pages(self.client(machine, cx)?.read(cx))?,
            None::<gpui::SharedString>,
        );
        #[cfg(not(target_family = "wasm"))]
        let (pages, machine_name) = {
            let local = self.clients.first()?.read(cx);
            if !local.is_online() {
                return None;
            }
            let machine_name = match machine {
                MachineId::Local => None,
                _ => Some(self.label(machine, cx)),
            };
            (local.artifacts().pages.clone()?, machine_name)
        };
        Some(pages.link(machine_name.as_deref(), artifact, version))
    }

    /// The artifacts page, served by this machine's pages server, open at a project's place
    /// when given one.
    pub fn artifacts_home_link(&self, project: Option<&str>, cx: &App) -> Option<String> {
        let local = self.clients.first()?.read(cx);
        if !local.is_online() {
            return None;
        }
        #[cfg(target_family = "wasm")]
        let pages = browser_pages(local)?;
        #[cfg(not(target_family = "wasm"))]
        let pages = local.artifacts().pages.clone()?;
        Some(pages.home_link(project))
    }

    /// Settings › Threads' Chats: while it's off, chats are hidden and kept.
    pub fn chats_enabled(cx: &App) -> bool {
        AppSettingsStore::global(cx).read(cx).settings().chats
    }

    /// Every machine's chats the Chats entry counts: those among the threads.
    pub fn chat_count(&self, cx: &App) -> usize {
        self.listed_threads(cx)
            .filter(|(_, thread)| {
                thread.is_chat()
                    && thread.archived_at.is_none()
                    && thread.task.is_none()
                    && !thread.is_draft
            })
            .count()
    }

    /// The most pressing status among every machine's chats.
    pub fn chats_status(&self, cx: &App) -> Option<ThreadStatus> {
        self.clients
            .iter()
            .filter_map(|client| {
                client
                    .read(cx)
                    .projects()
                    .read(cx)
                    .project_status(ProjectId::CHATS)
            })
            .max()
    }

    /// Unarchived top-level threads of the visible projects: the pinned ones in the order the
    /// user gave them, then the rest, as the user arranged them below the new ones or latest
    /// active first. Shells aren't threads until an agent CLI runs in them, nor drafts until
    /// their first message.
    pub fn active_threads(&self, cx: &App) -> Vec<(MachineId, Thread)> {
        let scope = self.scope(cx);
        let cached = self.cached_project_groups(cx);
        let filter = Self::thread_machine_filter(cx);
        let mut threads = self.threads_where(cx, |machine, thread| {
            thread.archived_at.is_none()
                && thread.task.is_none()
                && !thread.is_draft
                && !thread.in_workspaces_section()
                && !self.is_shell(machine, thread, cx)
                && self.is_thread_visible(&scope, &cached, &filter, machine, thread, cx)
        });
        let order = self.thread_order(cx);
        threads.sort_by(|(a_machine, a), (b_machine, b)| {
            in_list_order(order, (*a_machine, a), (*b_machine, b))
        });
        threads
    }

    /// The threads on every machine that wait on the user, in any project and whichever the
    /// sidebar shows, as each says so when it starts to wait. Nearly always none, so it's asked
    /// for on every frame: no thread is copied, and the few there are come in no order.
    pub fn waiting_threads<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = (MachineId, ThreadStatus, &'a Thread)> {
        self.threads_with_status(cx).filter(|(_, status, _)| {
            matches!(
                status,
                ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput
            )
        })
    }

    /// How many threads wait on the user, work or finished unseen, on every machine and in any
    /// project, for the web app's tab.
    #[cfg_attr(not(any(test, target_family = "wasm")), allow(dead_code))]
    pub fn thread_counts(&self, cx: &App) -> ThreadCounts {
        let mut counts = ThreadCounts::default();
        for (machine, status, thread) in self.threads_with_status(cx) {
            match status {
                ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput => counts.waiting += 1,
                // As the sidebar's Working has them.
                ThreadStatus::Working | ThreadStatus::Moving | ThreadStatus::Waiting => {
                    counts.working += 1
                }
                // One left snoozed over the user's message asks for nothing as it ends.
                ThreadStatus::Completed => {
                    let is_kept = self
                        .projects(machine, cx)
                        .is_some_and(|store| store.read(cx).is_snooze_kept(thread.id));
                    counts.finished += usize::from(!is_kept);
                }
                ThreadStatus::Failed(_) => {}
            }
        }
        counts
    }

    /// The top-level threads that show a status, wherever they are, in no order.
    fn threads_with_status<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = (MachineId, ThreadStatus, &'a Thread)> {
        let chats_enabled = Self::chats_enabled(cx);
        self.listed_threads(cx)
            .filter_map(move |(machine, thread)| {
                let is_listed = thread.archived_at.is_none()
                    && thread.task.is_none()
                    && !thread.is_draft
                    && (chats_enabled || !thread.is_chat())
                    && !self.is_shell(machine, thread, cx);
                if !is_listed {
                    return None;
                }
                let store = self.projects(machine, cx)?;
                let status = store.read(cx).thread_status(thread.id)?;
                Some((machine, status, thread))
            })
    }

    /// Where a thread stands among [`Self::active_threads`].
    pub fn compare_in_list(
        &self,
        a: (MachineId, &Thread),
        b: (MachineId, &Thread),
        cx: &App,
    ) -> Ordering {
        in_list_order(self.thread_order(cx), a, b)
    }

    /// The order keys of every machine's threads in `section`, shown or not: those a reorder
    /// leaves free.
    pub fn order_keys(&self, section: ThreadSection, cx: &App) -> HashMap<ThreadKey, String> {
        let mut keys = HashMap::default();
        for (machine, thread) in self.all_threads(cx) {
            if thread.archived_at.is_some() {
                continue;
            }
            let key = match section {
                ThreadSection::Pinned if thread.is_pinned() => &thread.pin_order_key,
                ThreadSection::Active if !thread.is_pinned() => &thread.active_order_key,
                _ => &None,
            };
            if let Some(key) = key.clone() {
                keys.insert(
                    ThreadKey {
                        machine,
                        thread: thread.id,
                    },
                    key,
                );
            }
        }
        keys
    }

    /// Pins the thread above every pinned thread on any machine, as a menu does (t3code's
    /// `topOfPinnedRunOrderKey`).
    pub fn pin_thread(machines: &Entity<Self>, key: ThreadKey, cx: &mut App) {
        let machines = machines.read(cx);
        let keys = machines.order_keys(ThreadSection::Pinned, cx);
        let order_key = order_key::before_all(keys.values().map(String::as_str));
        let Some(store) = machines.projects(key.machine, cx) else {
            return;
        };
        store.update(cx, |store, cx| store.pin_thread(key.thread, order_key, cx));
    }

    /// Drafts of the visible projects with something typed in them, newest first: the
    /// sidebar lists them above the threads, as t3code does, those in no project too.
    pub fn typed_drafts(&self, cx: &App) -> Vec<(MachineId, Thread)> {
        let scope = self.scope(cx);
        let cached = self.cached_project_groups(cx);
        let filter = Self::thread_machine_filter(cx);
        let mut threads = self.threads_where(cx, |machine, thread| {
            thread.is_draft
                && thread.unsent_text.is_some()
                && thread.archived_at.is_none()
                && thread.task.is_none()
                && self.is_thread_visible(&scope, &cached, &filter, machine, thread, cx)
        });
        threads.sort_by_key(|(_, thread)| std::cmp::Reverse((thread.created_at, thread.id)));
        threads
    }

    /// Agents' threads in no project, latest active first, for the sidebar's Workspaces
    /// section: under a project, those whose folder is in it.
    pub fn workspaces_threads(&self, cx: &App) -> Vec<(MachineId, Thread)> {
        let scope = self.scope(cx);
        let cached = self.cached_project_groups(cx);
        let filter = Self::thread_machine_filter(cx);
        let mut threads = self.threads_where(cx, |machine, thread| {
            thread.in_workspaces_section()
                && thread.archived_at.is_none()
                && thread.task.is_none()
                && !thread.is_draft
                && self.is_thread_visible(&scope, &cached, &filter, machine, thread, cx)
        });
        threads.sort_by_key(|(_, thread)| {
            std::cmp::Reverse(thread.last_activity_at.or(thread.created_at))
        });
        threads
    }

    /// Unarchived terminal threads of the visible projects running no agent CLI, latest active
    /// first, for the sidebar's Terminals shelf.
    pub fn shell_threads(&self, cx: &App) -> Vec<(MachineId, Thread)> {
        let scope = self.scope(cx);
        let cached = self.cached_project_groups(cx);
        let filter = Self::thread_machine_filter(cx);
        let mut threads = self.threads_where(cx, |machine, thread| {
            thread.archived_at.is_none()
                && thread.task.is_none()
                && self.is_shell(machine, thread, cx)
                && self.is_thread_visible(&scope, &cached, &filter, machine, thread, cx)
        });
        threads.sort_by_key(|(_, thread)| {
            std::cmp::Reverse(thread.last_activity_at.or(thread.created_at))
        });
        threads
    }

    /// The project a thread is listed under. A terminal thread belongs to where it is now,
    /// and a Workspaces thread to where it works: the project its folder is in, or none
    /// outside every project.
    pub fn thread_project(
        &self,
        machine: MachineId,
        thread: &Thread,
        cx: &App,
    ) -> Option<ProjectId> {
        let Some(store) = self.projects(machine, cx) else {
            return Some(thread.project_id);
        };
        let store = store.read(cx);
        match store.terminal_folder(thread.id) {
            Some(folder) => project_at(store.projects(), &folder.path).map(|project| project.id),
            None => store.thread_project(thread.id),
        }
    }

    /// Whether there's a thread or terminal to list, which can be in no project.
    pub fn has_threads(&self, cx: &App) -> bool {
        self.clients.iter().any(|client| {
            let store = client.read(cx).projects().read(cx);
            store
                .threads()
                .iter()
                .any(|thread| !thread.is_draft && thread.archived_at.is_none())
        })
    }

    /// Whether the scope's groups show the thread, on a machine the filter shows. One in no
    /// project shows with all projects, and a chat with all projects or under Chats.
    fn is_thread_visible(
        &self,
        scope: &Scope,
        cached: &CachedProjectGroups,
        filter: &MachineFilter,
        machine: MachineId,
        thread: &Thread,
        cx: &App,
    ) -> bool {
        if !filter.shows(&machine) {
            return false;
        }
        if thread.is_chat() {
            return Self::shows_chats(scope, cx);
        }
        match self.thread_project(machine, thread, cx) {
            Some(project_id) => match scope {
                Scope::All => cached.by_project.contains_key(&ProjectKey {
                    machine,
                    project: project_id,
                }),
                Scope::Chats => false,
                Scope::Group(key) => cached
                    .group(key)
                    .is_some_and(|group| group.contains(machine, project_id)),
            },
            None => *scope == Scope::All,
        }
    }

    fn shows_chats(scope: &Scope, cx: &App) -> bool {
        Self::chats_enabled(cx) && matches!(scope, Scope::All | Scope::Chats)
    }

    /// A terminal thread with no agent CLI running in it.
    pub fn is_shell(&self, machine: MachineId, thread: &Thread, cx: &App) -> bool {
        thread.terminal.is_some()
            && self
                .projects(machine, cx)
                .is_none_or(|store| store.read(cx).terminal_agent(thread.id).is_none())
    }

    /// Archived top-level threads of the visible projects, and chats while the scope shows them,
    /// most recently archived first, with the subchats archived among them, which search finds
    /// though the Archived shelf doesn't list them.
    pub fn archived_threads(&self, cx: &App) -> Vec<(MachineId, Thread)> {
        self.archived(usize::MAX, true, cx).1
    }

    /// How many threads the Archived shelf has, and the `limit` most recently archived of them.
    /// The list draws a page of them, and only while it's open, so the rest aren't cloned on
    /// every frame. Subthreads and subchats aren't among them: they open from their parent's
    /// lineage, as they do unarchived.
    pub fn archived_page(&self, limit: usize, cx: &App) -> (usize, Vec<(MachineId, Thread)>) {
        self.archived(limit, false, cx)
    }

    fn archived(
        &self,
        limit: usize,
        with_subchats: bool,
        cx: &App,
    ) -> (usize, Vec<(MachineId, Thread)>) {
        let scope = self.scope(cx);
        let cached = self.cached_project_groups(cx);
        let shows_chats = Self::shows_chats(&scope, cx);
        let filter = Self::thread_machine_filter(cx);
        let copies = self.moved_copies(cx);
        let mut threads: Vec<(MachineId, &Thread)> = Vec::new();
        for client in &self.clients {
            let client = client.read(cx);
            let machine = client.machine();
            if !filter.shows(&machine) {
                continue;
            }
            threads.extend(
                client
                    .projects()
                    .read(cx)
                    .threads()
                    .iter()
                    .filter(|thread| {
                        let is_archived = match copies.get(&ThreadKey {
                            machine,
                            thread: thread.id,
                        }) {
                            Some(CopyPlace::Nowhere) => false,
                            Some(CopyPlace::Archived) => true,
                            Some(CopyPlace::Itself) | None => thread.archived_at.is_some(),
                        };
                        is_archived
                            && thread.task.is_none()
                            && (with_subchats || !thread.is_subchat())
                            && if thread.is_chat() {
                                shows_chats
                            } else {
                                match &scope {
                                    Scope::All => cached.by_project.contains_key(&ProjectKey {
                                        machine,
                                        project: thread.project_id,
                                    }),
                                    Scope::Chats => false,
                                    Scope::Group(key) => cached.group(key).is_some_and(|group| {
                                        group.contains(machine, thread.project_id)
                                    }),
                                }
                            }
                    })
                    .map(|thread| (machine, thread)),
            );
        }
        let count = threads.len();
        // Folded, only how many there are shows.
        if limit == 0 {
            return (count, Vec::new());
        }
        threads.sort_by_key(|(_, thread)| std::cmp::Reverse(thread.archived_at));
        let page = threads
            .into_iter()
            .take(limit)
            .map(|(machine, thread)| (machine, thread.clone()))
            .collect();
        (count, page)
    }

    /// Every machine's threads.
    pub(super) fn all_threads<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = (MachineId, &'a Thread)> {
        self.clients.iter().flat_map(move |client| {
            let client = client.read(cx);
            let machine = client.machine();
            let threads = client.projects().read(cx).threads();
            threads.iter().map(move |thread| (machine, thread))
        })
    }

    /// Every machine's threads, one of each that moved from one machine to another.
    fn listed_threads<'a>(&'a self, cx: &'a App) -> impl Iterator<Item = (MachineId, &'a Thread)> {
        let copies = self.moved_copies(cx);
        self.all_threads(cx).filter(move |(machine, thread)| {
            let key = ThreadKey {
                machine: *machine,
                thread: thread.id,
            };
            !matches!(
                copies.get(&key),
                Some(CopyPlace::Nowhere | CopyPlace::Archived)
            )
        })
    }

    fn threads_where(
        &self,
        cx: &App,
        filter: impl Fn(MachineId, &Thread) -> bool,
    ) -> Vec<(MachineId, Thread)> {
        self.listed_threads(cx)
            .filter(|(machine, thread)| filter(*machine, thread))
            .map(|(machine, thread)| (machine, thread.clone()))
            .collect()
    }

    /// The most pressing status among the group's threads.
    pub fn group_status(&self, group: &ProjectGroup, cx: &App) -> Option<ThreadStatus> {
        group
            .members
            .iter()
            .filter_map(|(machine, project)| {
                self.projects(*machine, cx)?
                    .read(cx)
                    .project_status(project.id)
            })
            .max()
    }
}

/// The sidebar's order of threads: the pinned ones as the user put them, then the rest.
fn in_list_order(
    order: ThreadOrder,
    (a_machine, a): (MachineId, &Thread),
    (b_machine, b): (MachineId, &Thread),
) -> Ordering {
    let created = |thread: &Thread| thread.created_at.or(thread.last_activity_at);
    let placement = match (a.is_pinned(), b.is_pinned()) {
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (true, true) => order_key::compare(
            (a.pin_order_key.as_deref(), a.pinned_at),
            (b.pin_order_key.as_deref(), b.pinned_at),
            false,
        ),
        (false, false) => match order {
            ThreadOrder::LastActivity => {
                return by_latest_activity((a_machine, a), (b_machine, b));
            }
            ThreadOrder::Created => order_key::compare(
                (a.active_order_key.as_deref(), created(a)),
                (b.active_order_key.as_deref(), created(b)),
                true,
            ),
        },
    };
    placement
        .then(b_machine.cmp(&a_machine))
        .then(b.id.cmp(&a.id))
}

/// How the unpinned threads follow [`ThreadOrder::LastActivity`]: latest active first.
pub fn by_latest_activity(
    (a_machine, a): (MachineId, &Thread),
    (b_machine, b): (MachineId, &Thread),
) -> Ordering {
    b.last_activity_at
        .cmp(&a.last_activity_at)
        .then(b_machine.cmp(&a_machine))
        .then(b.id.cmp(&a.id))
}

/// A machine's pages as a browser reaches them: through its network listener, at the address
/// it's connected at (`network/pages_proxy.rs` on the server), with its pages' token.
#[cfg(target_family = "wasm")]
fn browser_pages(
    client: &crate::server_client::ServerClient,
) -> Option<agentz_protocol::artifacts::ArtifactPages> {
    let pages = client.artifacts().pages.as_ref()?;
    let route = client.route_in_use()?;
    let origin = agentz_client::web_address::page_origin(&route.address).ok()?;
    Some(agentz_protocol::artifacts::ArtifactPages {
        address: origin,
        token: pages.token.clone(),
    })
}
