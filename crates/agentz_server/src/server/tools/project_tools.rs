//! The machine's projects. `agentz_project_list` lists them, and the thread tools in
//! [`PROJECT_TOOLS`] take `project` (an id, name or path) to list and start another project's
//! threads; a thread id alone already reaches its thread in any project. Chats and threads in
//! no project stay out of reach.
//!
//! Adding a project, as the app's Add Project does: with `machine`, an agent that cloned a
//! repository on another machine adds the clone there, and once the app combines it with the
//! caller's project, the other tools reach that checkout. Any thread may add one, since it
//! runs nothing and the user can remove it; removing projects stays with the user.

use std::path::{Path, PathBuf};
use std::time::Instant;

use futures::FutureExt as _;
use projects::ProjectId;
use serde_json::{Value, json};

use super::{
    Arguments, CHAT_THREAD_TOOLS, Caller, Continuation, Failure, Outcome, Server, Step, failure,
    invalid,
};
use crate::repositories;

const MAX_PATH_CHARS: usize = 4_096;

/// The tools that take `project`, to work on another project's threads. With `machine`, it
/// names a project here, and the call goes to the checkout the app combines with it there.
pub(super) const PROJECT_TOOLS: [&str; 12] = [
    "agentz_thread_list",
    "agentz_thread_read",
    "agentz_thread_launch",
    "agentz_thread_launch_many",
    "agentz_thread_send",
    "agentz_thread_wait",
    "agentz_thread_interrupt",
    "agentz_thread_update",
    "agentz_thread_organize",
    "agentz_thread_diff",
    "agentz_workspace_list",
    "agentz_thread_questions",
];

/// The tools that start threads, which a chat has no project of its own for.
const STARTS_THREADS: [&str; 2] = ["agentz_thread_launch", "agentz_thread_launch_many"];

/// Makes a [`CHAT_THREAD_TOOLS`] tool's input schema a chat's: starting threads takes
/// `project`, and none of them reaches another machine.
pub(super) fn declare_for_chat(name: &str, schema: &mut Value) {
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.remove("machine");
    }
    if STARTS_THREADS.contains(&name) {
        match schema["required"].as_array_mut() {
            Some(required) => required.push(json!("project")),
            None => schema["required"] = json!(["project"]),
        }
    }
}

impl Server {
    /// `agentz_project_list`: the projects here, with the other machines where the app
    /// combines a checkout with each, for `machine`.
    pub(super) fn project_list(&self, caller: Caller) -> Outcome {
        let projects: Vec<Value> = self
            .projects
            .projects()
            .iter()
            .map(|project| {
                let mut listed = json!({
                    "projectId": project.id.0,
                    "name": project.name().to_string(),
                    "path": project.path,
                    "repository": project
                        .repository
                        .as_ref()
                        .map(|repository| repository.canonical_key.clone()),
                });
                // An app was let in on this machine, not told of the others.
                if caller.app.is_none() {
                    listed["isCaller"] = json!(caller.project_id == Some(project.id));
                    listed["machines"] = json!(self.relays.checkout_machines(Some(project.id)));
                }
                listed
            })
            .collect();
        Ok(Step::Done(json!({ "projects": projects })))
    }

    /// The project the call names with `project`: its id, its path, or its name when only one
    /// project has it.
    pub(super) fn project_argument(
        &self,
        arguments: &Arguments,
    ) -> Result<Option<ProjectId>, Failure> {
        let requested = match arguments.0.get("project") {
            // Ids are numbers, but agents often quote them.
            Some(Value::Number(number)) => number.to_string(),
            _ => match arguments.string("project", MAX_PATH_CHARS)? {
                Some(requested) => requested.to_string(),
                None => return Ok(None),
            },
        };
        let projects = self.projects.projects();
        if let Ok(id) = requested.parse()
            && let Some(project) = self.projects.project(ProjectId(id))
        {
            return Ok(Some(project.id));
        }
        let path: PathBuf = crate::directories::expand_home(Path::new(&requested))
            .components()
            .collect();
        if path.is_absolute() {
            let canonical = dunce::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if let Some(project) = projects
                .iter()
                .find(|project| project.path == path || project.path == canonical)
            {
                return Ok(Some(project.id));
            }
        }
        let named: Vec<ProjectId> = projects
            .iter()
            .filter(|project| project.name().eq_ignore_ascii_case(&requested))
            .map(|project| project.id)
            .collect();
        match named.as_slice() {
            [project_id] => Ok(Some(*project_id)),
            [] => Err(failure(
                "project_not_found",
                format!(
                    "There is no project {requested} on this machine. agentz_project_list lists \
                     them."
                ),
            )),
            _ => {
                let ids: Vec<String> = named.iter().map(|id| id.0.to_string()).collect();
                Err(invalid(format!(
                    "Several projects are named {requested} (ids {}). Pass its id or path.",
                    ids.join(", ")
                )))
            }
        }
    }

    /// The caller of a thread tool, for the project it names: listing and starting threads
    /// there, and finding a thread id only there. A chat starts threads only in a project it
    /// names, and the tools it reads with take `project` themselves.
    pub(super) fn scoped_to_project(
        &self,
        caller: Caller,
        name: &str,
        arguments: &Arguments,
    ) -> Result<Caller, Failure> {
        if !PROJECT_TOOLS.contains(&name) {
            return Ok(caller);
        }
        if caller.is_chat() {
            // Still a chat's call where it names another machine, for the relay to refuse.
            let is_elsewhere = arguments
                .string("machine", 256)?
                .is_some_and(|machine| self.is_other_machine(machine));
            if is_elsewhere || !CHAT_THREAD_TOOLS.contains(&name) {
                return Ok(caller);
            }
        }
        let required = caller.is_chat() && STARTS_THREADS.contains(&name);
        let Some(project_id) = self.chat_project(arguments, required)? else {
            return Ok(caller);
        };
        // A call relayed from another machine came for the checkout it names, and stays there:
        // the relaying server resolved `project` to it already.
        if caller.relayed && caller.app.is_none() && caller.project_id != Some(project_id) {
            return Err(failure(
                "capability_denied",
                "A call from another machine reaches only the project it was sent for.",
            ));
        }
        Ok(Caller {
            project_id: Some(project_id),
            named_project: true,
            ..caller
        })
    }

    pub(super) fn project_add(&mut self, arguments: &Arguments) -> Outcome {
        let path = arguments
            .string("path", MAX_PATH_CHARS)?
            .ok_or_else(|| invalid("path is required."))?;
        // Collecting the components drops a trailing `/` left by completion.
        let path: PathBuf = crate::directories::expand_home(Path::new(path))
            .components()
            .collect();
        if !path.is_absolute() {
            return Err(invalid("path must be absolute or start with ~."));
        }
        if !path.is_dir() {
            return Err(invalid(format!(
                "{} isn't a folder on this machine.",
                path.display()
            )));
        }
        let canonical = dunce::canonicalize(&path).unwrap_or(path);
        let already_added = self
            .projects
            .projects()
            .iter()
            .any(|project| project.path == canonical);
        let project_id = self.projects.add_project(canonical.clone());
        let resolved = repositories::resolve(canonical.clone());
        // Looked up here rather than left to the next repository refresh, so the answer says
        // which repository it is and the app can combine it with its others right away.
        Ok(Step::Then(
            async move {
                let resolved = resolved.await;
                Box::new(move |server: &mut Server| {
                    server.repository_checks.finish(
                        canonical.clone(),
                        matches!(resolved, Ok(Some(_))),
                        Instant::now(),
                    );
                    match resolved {
                        Ok(repository) => {
                            server
                                .projects
                                .set_project_repository(project_id, repository);
                        }
                        Err(error) => log::warn!(
                            "couldn't look up {}'s repository: {error:#}",
                            canonical.display()
                        ),
                    }
                    let project = server.projects.project(project_id).ok_or_else(|| {
                        failure("project_not_found", "The project was removed meanwhile.")
                    })?;
                    Ok(Step::Done(json!({
                        "projectId": project.id.0,
                        "name": project.name().to_string(),
                        "path": project.path,
                        "repository": project
                            .repository
                            .as_ref()
                            .map(|repository| repository.canonical_key.clone()),
                        "alreadyAdded": already_added,
                    })))
                }) as Continuation
            }
            .boxed(),
        ))
    }
}

pub(super) fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "agentz_project_add",
            "title": "Add an agentZ project",
            "description": "Add a folder as a project in agentZ, as the user's Add Project does, or find the project it already is. Use it after cloning a repository on another machine (in a terminal from agentz_terminal_start with folder), with machine: once the app combines the clone with this project, which it does for the same repository unless the user's project grouping keeps them apart, the tools that take machine work in it. There, combinedWithThisProject says whether it did. repository is the repository's remote as host/owner/name, or null outside git or without a remote.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "maxLength": MAX_PATH_CHARS, "description": "The folder, an absolute path or one starting with ~ on the machine."},
                    "clientRequestId": {"type": "string", "maxLength": 256, "description": "Stable idempotency key to reuse when retrying this mutation."},
                },
                "required": ["path"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
        }),
        json!({
            "name": "agentz_project_list",
            "title": "List agentZ projects",
            "description": "List the agentZ projects on this machine: projectId, name, path, repository (the remote as host/owner/name, or null outside git or without a remote), isCaller for this thread's project, and machines, the other machines where agentZ combines a checkout with it. Pass a project's id, name or path as project to the thread tools to list and start threads there; a threadId alone reaches its thread in any project.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        }),
    ]
}
