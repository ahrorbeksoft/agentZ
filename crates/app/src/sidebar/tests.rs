//! Unit tests of the sidebar's labels: lineage, subthread counts, branches and relative times.

use super::parts::{format_relative_time, lineage_label, repository_branch, subthreads_label};

#[test]
fn the_lineage_counts_subthreads_and_subchats() {
    assert_eq!(lineage_label(0, 0, 0), None);
    assert_eq!(lineage_label(0, 0, 1).as_deref(), Some("1 subchat"));
    assert_eq!(
        lineage_label(2, 1, 0).as_deref(),
        Some("2 subthreads, 1 running")
    );
    assert_eq!(
        lineage_label(1, 0, 3).as_deref(),
        Some("1 subthread · 3 subchats")
    );
}

#[test]
fn subthreads_are_counted_with_those_running() {
    assert_eq!(subthreads_label(0, 0), None);
    assert_eq!(subthreads_label(1, 0).as_deref(), Some("1 subthread"));
    assert_eq!(subthreads_label(3, 0).as_deref(), Some("3 subthreads"));
    assert_eq!(
        subthreads_label(3, 1).as_deref(),
        Some("3 subthreads, 1 running")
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
use std::time::{Duration, SystemTime};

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

#[test]
fn relative_times() {
    let now = crate::clock::now();
    let ago = |seconds| now - Duration::from_secs(seconds);
    assert_eq!(format_relative_time(ago(5), now), "now");
    assert_eq!(format_relative_time(ago(5 * 60), now), "5m");
    assert_eq!(format_relative_time(ago(3 * 3600), now), "3h");
    assert_eq!(format_relative_time(ago(2 * 86400), now), "2d");
    assert_eq!(format_relative_time(ago(15 * 86400), now), "2w");
    assert_eq!(
        format_relative_time(now + Duration::from_secs(60), now),
        "now"
    );
}
