//! The catalog's projects and what's said in them: cloning one, the skills a project keeps, the
//! instructions every agent gets, and the search of the threads' messages.

use std::path::PathBuf;

use serde_json::{Map, Value, json};

use agentz_protocol::instructions::Instructions;
use agentz_protocol::message_search::MessageSearch;
use agentz_protocol::{Request, Response};

use super::settings::project;
use super::{
    CatalogAction, Failure, Server, Start, Tool, answered, arg, bare, failure, invalid, request,
};
use crate::server::tools::thread_kinds;

/// The most matches a search answers, and how many without `limit`.
const MAX_MATCHES: u64 = 50;
const DEFAULT_MATCHES: u64 = 20;

/// The project tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_message_search" => Some(message_search(server, arguments)),
        "agentz_project_clone" => Some(project_clone(arguments)),
        "agentz_project_skill_list" => Some(project_skill_list(server, arguments)),
        "agentz_project_skills_share" => Some(project_skills_share(server, arguments)),
        "agentz_project_skill_keep_off" => Some(project_skill_keep_off(server, arguments)),
        "agentz_instructions_get" => Some(Ok(instructions_get())),
        "agentz_instructions_set" => Some(instructions_set(server, arguments)),
        _ => None,
    }
}

/// Go To's search, in every project's threads: chats stay out of reach, as for
/// `agentz_thread_read`.
fn message_search(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let query = arg::text(arguments, "query");
    if query.trim().is_empty() {
        return Err(invalid("query can't be empty."));
    }
    let only = arguments
        .contains_key("project")
        .then(|| project(server, arguments))
        .transpose()?;
    let limit = arg::opt_int(arguments, "limit")
        .unwrap_or(DEFAULT_MATCHES)
        .clamp(1, MAX_MATCHES) as usize;
    let threads = server
        .projects
        .threads()
        .iter()
        .filter(|thread| match only {
            Some(project_id) => thread.project_id == project_id,
            None => server.projects.project(thread.project_id).is_some(),
        })
        .filter(|thread| !thread.has_moved())
        .map(|thread| thread.id)
        .collect();
    let search = MessageSearch {
        query,
        threads,
        limit,
    };
    let start = answered(Request::SearchMessages(search), |server, response| {
        let Response::MessageMatches(matches) = response else {
            return None;
        };
        let matches: Vec<Value> = matches
            .into_iter()
            .filter_map(|found| {
                let thread = server.projects.thread(found.thread_id)?;
                Some(json!({
                    "threadId": found.thread_id.0,
                    "threadTitle": thread.title,
                    "projectId": thread.project_id.0,
                    "threadKind": thread_kinds::kind(thread),
                    "threadState": server.thread_state(thread),
                    "position": found.entry,
                    "from": if found.from_user { "user" } else { "agent" },
                    "text": found.snippet,
                    "writtenAt": found.written_at.map(crate::server::tools::timestamp),
                }))
            })
            .collect();
        Some(json!({"matches": matches}))
    });
    Ok(bare(String::new(), Vec::new(), String::new(), start))
}

fn project_clone(arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let url = arg::text(arguments, "url");
    let path = arg::text(arguments, "path");
    let start: Start = Box::new({
        let (url, path) = (url.clone(), PathBuf::from(&path));
        move |server, finish| {
            server.clone_project_then(url, path, |server, result| {
                let result = result
                    .map(|project_id| {
                        json!({
                            "projectId": project_id.0,
                            "path": server
                                .projects
                                .project(project_id)
                                .map(|project| project.path.clone()),
                        })
                    })
                    .map_err(|error| failure("orchestration_error", format!("{error:#}")));
                finish(server, result);
            });
        }
    });
    Ok(bare(
        format!("Clone {url} as a project"),
        vec![format!("Into {path}.")],
        format!("agentz_project_clone:{path}"),
        start,
    ))
}

fn project_skill_list(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let project_id = project(server, arguments)?;
    let start = answered(
        Request::ProjectSkills(project_id),
        move |server, response| {
            let Response::ProjectSkills(found) = response else {
                return None;
            };
            let project = server.projects.project(project_id)?;
            let skills: Vec<Value> = found
                .skills
                .iter()
                .map(|skill| {
                    json!({
                        "name": skill.name,
                        "description": skill.description,
                        "folder": skill.folder,
                        "agentIds": skill.agents,
                        "keptOff": project.kept_off_skills.contains(&skill.name),
                    })
                })
                .collect();
            Some(json!({
                "projectId": project_id.0,
                "sharedWithEveryAgent": project.share_project_skills,
                "skills": skills,
                "error": found.error,
            }))
        },
    );
    Ok(bare(String::new(), Vec::new(), String::new(), start))
}

/// The project's name for the card and the log.
fn project_name(server: &Server, project_id: projects::ProjectId) -> String {
    server
        .projects
        .project(project_id)
        .map(|project| project.name().to_string())
        .unwrap_or_else(|| project_id.0.to_string())
}

fn project_skills_share(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let project_id = project(server, arguments)?;
    let on = arg::boolean(arguments, "on");
    let name = project_name(server, project_id);
    Ok(bare(
        match on {
            true => format!("Give every agent {name}'s skills"),
            false => format!("Stop giving every agent {name}'s skills"),
        },
        Vec::new(),
        format!("agentz_project_skills_share:{}", project_id.0),
        request(
            Request::SetProjectSkills { project_id, on },
            json!({"sharedWithEveryAgent": on}),
        ),
    ))
}

fn project_skill_keep_off(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let project_id = project(server, arguments)?;
    let skill = arg::text(arguments, "name");
    let off = arg::boolean(arguments, "keptOff");
    let name = project_name(server, project_id);
    Ok(bare(
        match off {
            true => format!("Keep the skill {skill} off in {name}"),
            false => format!("Use the skill {skill} in {name} again"),
        },
        Vec::new(),
        format!("agentz_project_skill_keep_off:{}:{skill}", project_id.0),
        request(
            Request::SetProjectSkillKeptOff {
                project_id,
                name: skill.clone(),
                off,
            },
            json!({"name": skill, "keptOff": off}),
        ),
    ))
}

fn instructions_get() -> CatalogAction {
    let start: Start = Box::new(|server, finish| {
        let answer = json!({
            "text": server.instructions.text,
            "alsoAgentsOwn": server.instructions.also_agents_own,
        });
        finish(server, Ok(answer));
    });
    bare(String::new(), Vec::new(), String::new(), start)
}

fn instructions_set(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let text = arg::text(arguments, "text");
    let also_agents_own = match arguments.contains_key("alsoAgentsOwn") {
        true => arg::boolean(arguments, "alsoAgentsOwn"),
        false => server.instructions.also_agents_own,
    };
    let shown = match text.trim().is_empty() {
        true => "They're emptied.".to_string(),
        false => text.clone(),
    };
    Ok(bare(
        "Change the instructions every agent gets".to_string(),
        vec![shown],
        "agentz_instructions_set".to_string(),
        request(
            Request::SetInstructions(Instructions {
                text,
                also_agents_own,
            }),
            json!({"changed": true}),
        ),
    ))
}
