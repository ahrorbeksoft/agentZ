//! Unit tests of the sidebar's labels: lineage, subthread counts, branches and relative times.

use super::parts::{lineage_label, repository_branch, subthreads_tooltip};
use crate::subthread_state::SubthreadState::{AwaitingInput, Completed, PendingApproval, Working};

#[test]
fn the_lineage_counts_subthreads_and_subchats() {
    assert_eq!(lineage_label(&[], 0), None);
    assert_eq!(lineage_label(&[], 1).as_deref(), Some("1 subchat"));
    assert_eq!(
        lineage_label(&[Working, Completed], 0).as_deref(),
        Some("2 subthreads, 1 working")
    );
    assert_eq!(
        lineage_label(&[Completed], 3).as_deref(),
        Some("1 subthread · 3 subchats")
    );
}

/// Those that wait for the user aren't counted as working.
#[test]
fn a_badge_tells_the_subthreads_that_need_the_user_from_those_at_work() {
    assert_eq!(subthreads_tooltip(&[]), None);
    assert_eq!(
        subthreads_tooltip(&[Completed]).as_deref(),
        Some("1 subthread")
    );
    assert_eq!(
        subthreads_tooltip(&[Working]).as_deref(),
        Some("1 subthread: 1 working")
    );
    assert_eq!(
        subthreads_tooltip(&[AwaitingInput, PendingApproval, Working, Completed]).as_deref(),
        Some("4 subthreads: 2 need you, 1 working")
    );
}

#[test]
fn a_branch_names_its_repository_under_another_title() {
    assert_eq!(
        repository_branch(Some("agentZ"), Some("agentZ"), "main"),
        "main"
    );
    assert_eq!(
        repository_branch(Some("Claude Code"), Some("agentZ"), "main"),
        "agentZ/main"
    );
    assert_eq!(repository_branch(None, Some("agentZ"), "main"), "main");
    assert_eq!(repository_branch(Some("app"), None, "main"), "main");
}
use crate::machines::project_at;
use projects::{Project, ProjectId, Workspace, WorkspaceKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn project(id: u64, path: &str, workspaces: &[&str]) -> Project {
    Project {
        share_project_skills: false,
        kept_off_skills: Vec::new(),
        id: ProjectId(id),
        path: PathBuf::from(path),
        custom_name: None,
        icon: None,
        workspaces: workspaces
            .iter()
            .map(|path| Workspace {
                kind: WorkspaceKind::Worktree,
                path: PathBuf::from(path),
                branch: None,
                base: None,
                created_at: SystemTime::UNIX_EPOCH,
                removed: false,
            })
            .collect(),
        repository: None,
    }
}

#[test]
fn a_folder_belongs_to_the_deepest_project_holding_it() {
    let projects = [
        project(1, "/code", &[]),
        project(2, "/code/api", &["/worktrees/api-fix"]),
    ];
    let id = |folder: &str| project_at(&projects, Path::new(folder)).map(|project| project.id);
    assert_eq!(id("/code/api/src"), Some(ProjectId(2)));
    assert_eq!(id("/code/web"), Some(ProjectId(1)));
    assert_eq!(id("/worktrees/api-fix/src"), Some(ProjectId(2)));
    // A sibling whose name only starts the same isn't inside.
    assert_eq!(id("/code/api-old"), Some(ProjectId(1)));
    assert_eq!(id("/tmp"), None);
}
