//! The catalog's skills from elsewhere: those in the installed agents' own folders, and those in
//! a GitHub repository.

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use agentz_protocol::skills::{FoundKind, RepoRequest};
use agentz_protocol::{Request, Response};

use super::{CatalogAction, Failure, Tool, answered, arg, bare, request};

/// The found skills' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_skill_find" => Some(Ok(find())),
        "agentz_skill_adopt" => Some(Ok(adopt(arguments))),
        "agentz_skill_github_list" => Some(Ok(github_list(arguments))),
        "agentz_skill_github_add" => Some(Ok(github_add(arguments))),
        _ => None,
    }
}

fn find() -> CatalogAction {
    let start = answered(Request::FindSkills, |_, response| {
        let Response::FoundSkills(found) = response else {
            return None;
        };
        let found: Vec<Value> = found
            .iter()
            .map(|skill| {
                json!({
                    "name": skill.name,
                    "description": skill.description,
                    "path": skill.path,
                    "kind": match skill.kind {
                        FoundKind::Skill => "skill",
                        FoundKind::Command => "command",
                    },
                    "agentIds": skill.agents,
                    "alreadyAdded": skill.already_added,
                })
            })
            .collect();
        Some(json!({"found": found}))
    });
    bare(String::new(), Vec::new(), String::new(), start)
}

fn adopt(arguments: &Map<String, Value>) -> CatalogAction {
    let path = arg::text(arguments, "path");
    bare(
        format!("Add the skill at {path} to agentZ"),
        vec!["A copy becomes one of agentZ's skills, loaded by every account.".to_string()],
        format!("agentz_skill_adopt:{path}"),
        request(
            Request::AdoptSkill {
                path: PathBuf::from(&path),
            },
            json!({"added": path}),
        ),
    )
}

fn github_list(arguments: &Map<String, Value>) -> CatalogAction {
    let action = RepoRequest::List {
        repository: arg::text(arguments, "repository"),
    };
    let start = answered(Request::RepoSkills { action }, |_, response| {
        let Response::RepoSkills(list) = response else {
            return None;
        };
        let skills: Vec<Value> = list
            .skills
            .iter()
            .map(|skill| {
                json!({
                    "path": skill.path,
                    "name": skill.name,
                    "description": skill.description,
                })
            })
            .collect();
        Some(json!({
            "repository": list.repo,
            "ref": list.ref_name,
            "commit": list.commit,
            "skills": skills,
        }))
    });
    bare(String::new(), Vec::new(), String::new(), start)
}

fn github_add(arguments: &Map<String, Value>) -> CatalogAction {
    let repository = arg::text(arguments, "repository");
    let commit = arg::text(arguments, "commit");
    let paths: Vec<String> = arguments
        .get("paths")
        .and_then(Value::as_array)
        .map(|paths| {
            paths
                .iter()
                .filter_map(|path| path.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let mut lines = paths.clone();
    lines.push("Every account loads them. They're instructions somebody else wrote.".to_string());
    bare(
        format!("Add skills from {repository}"),
        lines,
        format!("agentz_skill_github_add:{repository}"),
        request(
            Request::RepoSkills {
                action: RepoRequest::Add {
                    repository,
                    commit,
                    paths: paths.clone(),
                },
            },
            json!({"added": paths}),
        ),
    )
}
