//! The catalog's work under way: a thread's queued messages, its new worktree or pasture that
//! couldn't be made, its terminal, and the local servers threads started.

use serde_json::{Map, Value, json};

use agentz_protocol::terminal::TerminalKey;
use agentz_protocol::{ConnectionId, Request, prompt_markdown};
use projects::{LocalServer, ThreadId};

use super::{
    CatalogAction, Failure, Server, Start, Tool, arg, bare, failure, invalid, request, threads,
};

/// The work tools' [`CatalogAction`], or `None` for another area's.
pub(super) fn action(
    server: &Server,
    tool: &Tool,
    arguments: &Map<String, Value>,
    changed_by: Option<ThreadId>,
) -> Option<Result<CatalogAction, Failure>> {
    match tool.name {
        "agentz_queue_list" => Some(queue_list(server, arguments)),
        "agentz_queue_send_now" => Some(queue_send_now(server, arguments)),
        "agentz_queue_remove" => Some(queue_remove(server, arguments)),
        "agentz_workspace_setup" => Some(workspace_setup(server, arguments)),
        "agentz_terminal_restart" => Some(terminal_restart(server, arguments, changed_by)),
        "agentz_terminal_stop" => Some(terminal_stop(server, arguments, changed_by)),
        "agentz_local_server_list" => Some(Ok(local_server_list())),
        "agentz_local_server_stop" => Some(local_server_stop(server, arguments)),
        _ => None,
    }
}

/// How much of a queued message the list shows.
const MAX_QUEUED_CHARS: usize = 2_000;

fn queue_list(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let thread_id = threads::thread(server, arguments)?;
    let start: Start = Box::new(move |server, finish| {
        let messages: Vec<Value> = server
            .queues
            .queued(thread_id)
            .iter()
            .map(|message| {
                let text = prompt_markdown(
                    &message.prompt,
                    |thread_id| threads::thread_title(server, thread_id),
                    |path| path.is_dir(),
                );
                let shown: String = text.chars().take(MAX_QUEUED_CHARS).collect();
                json!({
                    "messageId": message.id,
                    "textTruncated": shown.len() < text.len(),
                    "text": shown,
                })
            })
            .collect();
        finish(
            server,
            Ok(json!({"threadId": thread_id.0, "messages": messages})),
        );
    });
    Ok(bare(String::new(), Vec::new(), String::new(), start))
}

/// The queued message the call names, which is still there.
fn queued_message(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<(ThreadId, u64), Failure> {
    let thread_id = threads::thread(server, arguments)?;
    let id = arg::int(arguments, "messageId")?;
    let is_queued = server
        .queues
        .queued(thread_id)
        .iter()
        .any(|message| message.id == id);
    if !is_queued {
        return Err(invalid(format!(
            "Message {id} isn't in the thread's queue. agentz_queue_list names those that are."
        )));
    }
    Ok((thread_id, id))
}

fn queue_send_now(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let (thread_id, id) = queued_message(server, arguments)?;
    let title = threads::thread_title(server, thread_id);
    Ok(bare(
        format!("Send a queued message now in the thread \"{title}\""),
        vec!["The agent's turn stops for it.".to_string()],
        format!("agentz_queue_send_now:{thread_id:?}:{id}"),
        request(
            Request::SendQueuedMessageNow {
                connection: ConnectionId::Thread(thread_id),
                id,
            },
            json!({"sent": id}),
        ),
    ))
}

fn queue_remove(server: &Server, arguments: &Map<String, Value>) -> Result<CatalogAction, Failure> {
    let (thread_id, id) = queued_message(server, arguments)?;
    let title = threads::thread_title(server, thread_id);
    Ok(bare(
        format!("Remove a queued message from the thread \"{title}\""),
        vec!["What you wrote in it is deleted, unsent.".to_string()],
        format!("agentz_queue_remove:{thread_id:?}:{id}"),
        request(
            Request::RemoveQueuedMessage {
                connection: ConnectionId::Thread(thread_id),
                id,
            },
            json!({"removed": id}),
        ),
    ))
}

fn workspace_setup(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let thread_id = threads::thread(server, arguments)?;
    let title = threads::thread_title(server, thread_id);
    let (summary, request_made, done) = match arg::text(arguments, "action").as_str() {
        "retry" => (
            format!("Make the workspace of the thread \"{title}\" again"),
            Request::RetryWorkspaceSetup(thread_id),
            "retrying",
        ),
        "use_local" => (
            format!("Have the thread \"{title}\" work in the project's folder"),
            Request::UseLocal(thread_id),
            "using_local",
        ),
        other => return Err(invalid(format!("action can't be {other}."))),
    };
    Ok(bare(
        summary,
        Vec::new(),
        format!("agentz_workspace_setup:{thread_id:?}"),
        request(request_made, json!({"status": done})),
    ))
}

/// The terminal of the thread the call names: its own, or an agent thread's drawer. A thread
/// reaches those of its own project, as with the terminal tools.
fn terminal(
    server: &Server,
    arguments: &Map<String, Value>,
    changed_by: Option<ThreadId>,
) -> Result<TerminalKey, Failure> {
    let thread_id = threads::thread(server, arguments)?;
    let project = |thread_id| {
        server
            .projects
            .thread(thread_id)
            .map(|thread| thread.project_id)
    };
    if changed_by.is_some_and(|caller| project(caller) != project(thread_id)) {
        return Err(failure(
            "thread_not_found",
            format!("There is no thread {} in this project.", thread_id.0),
        ));
    }
    let key = match server.projects.thread(thread_id) {
        Some(thread) if thread.terminal.is_some() => TerminalKey::Thread(thread_id),
        _ => TerminalKey::Drawer(thread_id),
    };
    if !server.terminals.running.contains_key(&key) {
        return Err(invalid("That terminal isn't running."));
    }
    Ok(key)
}

fn terminal_restart(
    server: &Server,
    arguments: &Map<String, Value>,
    changed_by: Option<ThreadId>,
) -> Result<CatalogAction, Failure> {
    let key = terminal(server, arguments, changed_by)?;
    Ok(bare(
        "Restart a terminal".to_string(),
        vec!["What runs in it ends, and its command starts again.".to_string()],
        format!("agentz_terminal_restart:{key:?}"),
        request(Request::RestartTerminal(key), json!({"restarted": true})),
    ))
}

fn terminal_stop(
    server: &Server,
    arguments: &Map<String, Value>,
    changed_by: Option<ThreadId>,
) -> Result<CatalogAction, Failure> {
    let key = terminal(server, arguments, changed_by)?;
    Ok(bare(
        "Stop a terminal".to_string(),
        vec!["What runs in it ends. Its thread stays.".to_string()],
        format!("agentz_terminal_stop:{key:?}"),
        request(Request::CloseTerminal(key), json!({"stopped": true})),
    ))
}

/// Every local server, with the thread that started it.
fn local_servers(server: &Server) -> impl Iterator<Item = (ThreadId, &LocalServer)> {
    server.projects.threads().iter().flat_map(|thread| {
        let servers = server.projects.local_servers(thread.id).iter();
        servers.map(|local| (thread.id, local))
    })
}

fn local_server_list() -> CatalogAction {
    let start: Start = Box::new(|server, finish| {
        let servers: Vec<Value> = local_servers(server)
            .map(|(thread_id, local)| {
                json!({
                    "port": local.port,
                    "pid": local.pid,
                    "threadId": thread_id.0,
                    "threadTitle": threads::thread_title(server, thread_id),
                })
            })
            .collect();
        finish(server, Ok(json!({"servers": servers})));
    });
    bare(String::new(), Vec::new(), String::new(), start)
}

fn local_server_stop(
    server: &Server,
    arguments: &Map<String, Value>,
) -> Result<CatalogAction, Failure> {
    let port = arg::int(arguments, "port")?;
    let found = local_servers(server).find(|(_, local)| u64::from(local.port) == port);
    let Some((_, local)) = found else {
        return Err(invalid(format!(
            "No thread started a server on port {port}. agentz_local_server_list names them."
        )));
    };
    Ok(bare(
        format!("Stop the server on port {port}"),
        Vec::new(),
        format!("agentz_local_server_stop:{port}"),
        request(
            Request::StopLocalServer { pid: local.pid },
            json!({"stopped": port}),
        ),
    ))
}
