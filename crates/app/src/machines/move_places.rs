//! Where a thread can go: each machine's copy of its project, the agent it would run there and
//! that agent's account, from what the app knows of the machines already.

use std::path::{Path, PathBuf};

use agentz_protocol::accounts::{Account, AccountChoice, AgentAccounts};
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread_move::without_login;
use gpui::{App, SharedString};
use projects::{AccountId, Project, RepositoryIdentity, Thread};

use super::project_groups::path_in_repository;
use super::thread_moves::Destination;
use super::{MachineId, Machines, ThreadKey};
use crate::agent_view::agent_on_machine;
use crate::project_store::ThreadStatus;
use crate::server_client::{MachineStatus, ServerClient};

/// A machine a thread could go to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MovePlace {
    pub machine: MachineId,
    pub project: ProjectThere,
    /// Why it can't go there now, in two words: "Offline".
    pub unusable: Option<SharedString>,
    /// The agent it runs there, by its id and name, when the machine lacks the thread's own.
    pub uses_agent: Option<(AgentId, SharedString)>,
}

/// The thread's project on another machine.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ProjectThere {
    /// A chat needs none.
    NotNeeded,
    /// Its folders there, the likeliest first.
    Folders(Vec<(Destination, PathBuf)>),
    /// It can be cloned there.
    ToClone(CloneOf),
    /// It has no remote, so a copy of it elsewhere can't be told.
    NoRemote,
}

/// What Clone and Move clones, and where unless the user says otherwise.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CloneOf {
    pub url: String,
    /// `github.com/sam/storefront`.
    pub repository: SharedString,
    /// `storefront`.
    pub name: SharedString,
    pub folder: String,
}

impl Machines {
    /// The machines the thread could go to, in the app's order: every one but its own, once
    /// each however many entries it has.
    pub(crate) fn move_places(&self, key: ThreadKey, cx: &App) -> Vec<MovePlace> {
        let Some(source) = self.client(key.machine, cx) else {
            return Vec::new();
        };
        let source = source.read(cx);
        let store = source.projects().read(cx);
        let Some(thread) = store.thread(key.thread) else {
            return Vec::new();
        };
        let project = store.project(thread.project_id);
        let agent_id = thread.agent_id.clone().map(AgentId::new);
        let mut seen = vec![source.machine_id()];
        let mut places = Vec::new();
        for client in self.clients() {
            let there = client.read(cx);
            let id = there.machine_id();
            if there.machine() == key.machine || (id.is_some() && seen.contains(&id)) {
                continue;
            }
            seen.push(id);
            let (mut unusable, uses_agent) = match &agent_id {
                Some(agent_id) => agent_on_machine(Some(client), agent_id, cx),
                None => (None, None),
            };
            if matches!(there.status(), MachineStatus::NeedsUpdate { .. }) {
                unusable = Some("Needs an update".into());
            }
            places.push(MovePlace {
                machine: there.machine(),
                project: project_there(thread, project, there, cx),
                unusable,
                uses_agent,
            });
        }
        places
    }

    /// Whether a thread's menu offers to move it, and whether it can go now: not while it works.
    /// `None` for what isn't a thread to move, and without another machine.
    pub(crate) fn offers_move(&self, key: ThreadKey, cx: &App) -> Option<bool> {
        let store = self.projects(key.machine, cx)?;
        let store = store.read(cx);
        let thread = store.thread(key.thread)?;
        let can_go = !thread.is_draft
            && thread.terminal.is_none()
            && thread.task.is_none()
            && !thread.is_subchat()
            && !thread.in_workspaces()
            && thread.archived_at.is_none()
            && !thread.has_moved();
        if !can_go || !self.has_machine_beside(key.machine, cx) {
            return None;
        }
        let works = matches!(
            store.thread_status(key.thread),
            Some(ThreadStatus::Working | ThreadStatus::Moving)
        );
        let waits = thread.accepted_move().is_some();
        Some(
            !works && !waits && self.is_online(key.machine, cx) && self.running_move(key).is_none(),
        )
    }

    fn has_machine_beside(&self, machine: MachineId, cx: &App) -> bool {
        let own = self
            .client(machine, cx)
            .and_then(|client| client.read(cx).machine_id());
        self.clients().iter().any(|client| {
            let client = client.read(cx);
            client.machine() != machine && (own.is_none() || client.machine_id() != own)
        })
    }

    /// The account the thread goes on with there, and whether it's the login it has here: the
    /// account's synced copy, or the one with the same email. Otherwise the agent's account for
    /// new threads.
    pub(crate) fn account_there(
        &self,
        key: ThreadKey,
        to: MachineId,
        agent_id: &AgentId,
        cx: &App,
    ) -> (AccountChoice, bool) {
        let found = (|| {
            let (source, target) = (self.client(key.machine, cx)?, self.client(to, cx)?);
            let (source, target) = (source.read(cx), target.read(cx));
            let thread = source.projects().read(cx).thread(key.thread)?.clone();
            if thread.agent_id.as_deref() != Some(&*agent_id.0) {
                return None;
            }
            same_account(
                source.agent_accounts(agent_id)?,
                thread.account?,
                source.machine_id().as_deref(),
                target.agent_accounts(agent_id)?,
                target.machine_id().as_deref(),
            )
        })();
        match found {
            Some(account) => (AccountChoice::Account(account), true),
            None => (AccountChoice::Default, false),
        }
    }
}

/// The account in `there` with the login `account` has in `here`.
fn same_account(
    here: &AgentAccounts,
    account: AccountId,
    here_id: Option<&str>,
    there: &AgentAccounts,
    there_id: Option<&str>,
) -> Option<AccountId> {
    // The machine and account a login is from, its own when it isn't synced.
    let origin = |account: &Account, machine: Option<&str>| match &account.synced_from {
        Some(from) => Some((from.machine_id.clone(), from.account)),
        None => Some((machine?.to_string(), account.id)),
    };
    let own = here.account(account)?;
    let own_origin = origin(own, here_id);
    let email = |accounts: &AgentAccounts, account: AccountId| {
        accounts
            .status(Some(account))
            .and_then(|read| read.status.email.as_ref())
            .map(|email| email.trim().to_lowercase())
            .filter(|email| !email.is_empty())
    };
    let own_email = email(here, account);
    let usable = || {
        there
            .accounts
            .iter()
            .filter(|account| !account.choices.paused)
    };
    usable()
        .find(|other| own_origin.is_some() && origin(other, there_id) == own_origin)
        .or_else(|| {
            usable().find(|other| own_email.is_some() && email(there, other.id) == own_email)
        })
        .map(|account| account.id)
}

fn project_there(
    thread: &Thread,
    project: Option<&Project>,
    there: &ServerClient,
    cx: &App,
) -> ProjectThere {
    if thread.is_chat() {
        return ProjectThere::NotNeeded;
    }
    let Some((project, repository)) =
        project.and_then(|project| Some((project, project.repository.as_ref()?)))
    else {
        return ProjectThere::NoRemote;
    };
    let projects = there.projects().read(cx).projects();
    let folders = folders_there(project, repository, projects);
    if !folders.is_empty() {
        return ProjectThere::Folders(folders);
    }
    let url = without_login(&repository.remote_url);
    let name = repository
        .name
        .clone()
        .unwrap_or_else(|| project.folder_name().to_string());
    ProjectThere::ToClone(CloneOf {
        repository: repository.canonical_key.clone().into(),
        folder: clone_folder(projects, &name),
        name: name.into(),
        url,
    })
}

/// The project's folders among another machine's projects: the same folder of the same
/// repository, a checkout from the same remote first, then the one added last. A checkout
/// that's a project by another of its folders has it too.
fn folders_there(
    project: &Project,
    repository: &RepositoryIdentity,
    there: &[Project],
) -> Vec<(Destination, PathBuf)> {
    let inside = path_in_repository(&project.path, &repository.root_path).unwrap_or_default();
    let same_repository: Vec<(&Project, &RepositoryIdentity)> = there
        .iter()
        .filter_map(|other| Some((other, other.repository.as_ref()?)))
        .filter(|(_, other)| other.canonical_key == repository.canonical_key)
        .collect();
    let mut folders: Vec<(bool, u64, Destination, PathBuf)> = same_repository
        .iter()
        .filter(|(other, there)| {
            path_in_repository(&other.path, &there.root_path).unwrap_or_default() == inside
        })
        .map(|(other, there)| {
            (
                there.remote_url == repository.remote_url,
                other.id.0,
                Destination::Project(other.id),
                other.path.clone(),
            )
        })
        .collect();
    if folders.is_empty() {
        for (other, there) in &same_repository {
            let path = inside
                .split('/')
                .filter(|name| !name.is_empty())
                .fold(there.root_path.clone(), |path, name| path.join(name));
            if !folders.iter().any(|(.., listed)| *listed == path) {
                folders.push((
                    there.remote_url == repository.remote_url,
                    other.id.0,
                    Destination::Folder(path.clone()),
                    path,
                ));
            }
        }
    }
    folders.sort_by_key(|(same_remote, id, ..)| std::cmp::Reverse((*same_remote, *id)));
    folders
        .into_iter()
        .map(|(_, _, destination, path)| (destination, path))
        .collect()
}

/// Where a clone goes unless the user says otherwise: beside the machine's newest project.
fn clone_folder(projects: &[Project], name: &str) -> String {
    let beside = projects
        .iter()
        .max_by_key(|project| project.id.0)
        .and_then(|project| {
            let top = project
                .repository
                .as_ref()
                .map_or(project.path.as_path(), |repository| &repository.root_path);
            top.parent()
        })
        .filter(|parent| *parent != Path::new("/"));
    match beside {
        Some(parent) => {
            let parent = parent.to_string_lossy();
            // The path is that machine's, whose separators may not be this one's.
            let separator = if parent.contains('\\') { '\\' } else { '/' };
            format!("{parent}{separator}{name}")
        }
        None => format!("~/projects/{name}"),
    }
}

#[cfg(test)]
mod tests {
    use projects::ProjectId;

    use super::*;

    fn project(id: u64, path: &str, root: &str, url: &str) -> Project {
        Project {
            id: ProjectId(id),
            path: path.into(),
            custom_name: None,
            icon: None,
            workspaces: Vec::new(),
            repository: Some(RepositoryIdentity {
                canonical_key: "github.com/sam/shop".into(),
                root_path: root.into(),
                remote_name: "origin".into(),
                remote_url: url.into(),
                display_name: Some("sam/shop".into()),
                name: Some("shop".into()),
            }),
            share_project_skills: false,
            kept_off_skills: Vec::new(),
        }
    }

    /// The same folder of the repository there, one cloned from the same remote first; without
    /// one, that folder of its checkout.
    #[test]
    fn a_projects_folder_is_found_on_another_machine() {
        let ssh = "git@github.com:sam/shop.git";
        let https = "https://github.com/sam/shop";
        let own = project(1, "/mac/shop/web", "/mac/shop", ssh);
        let repository = own.repository.clone().expect("a repository");
        let find = |there: &[Project]| folders_there(&own, &repository, there);

        let there = [
            project(3, "/srv/a/web", "/srv/a", ssh),
            project(4, "/srv/b/web", "/srv/b", https),
            project(5, "/srv/c/web", "/srv/c", ssh),
            project(6, "/srv/c", "/srv/c", ssh),
        ];
        let ids: Vec<Destination> = find(&there).into_iter().map(|(place, _)| place).collect();
        assert_eq!(ids, [5, 3, 4].map(|id| Destination::Project(ProjectId(id))));
        assert_eq!(
            find(&there[3..]),
            [(
                Destination::Folder("/srv/c/web".into()),
                PathBuf::from("/srv/c/web")
            )]
        );
        assert!(find(&[]).is_empty());
        assert_eq!(clone_folder(&there, "shop"), "/srv/shop");
        assert_eq!(clone_folder(&[], "shop"), "~/projects/shop");
    }
}
