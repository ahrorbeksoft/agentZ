//! `agentz_background_wait`, after t3code's `t3_background_wait`: the agent says which of the
//! commands it left running it waits for, so its thread shows Waiting, not done, until they
//! end and the agent goes on with what they bring. ACP v2 lists background work, but not
//! whether the agent waits for it, and a dev server it leaves running looks the same.

use serde_json::{Value, json};

use super::{Arguments, Caller, Outcome, Server, Step, failure, invalid};
use crate::server::ConnectionId;

const MAX_TASK_IDS: usize = 20;
const MAX_TASK_ID_CHARS: usize = 256;

impl Server {
    pub(super) fn background_wait(&mut self, caller: Caller, arguments: &Arguments) -> Outcome {
        let thread_id = caller
            .thread_id
            .ok_or_else(|| invalid("agentz_background_wait marks a thread's own work."))?;
        let task_ids = match arguments.array("taskIds")? {
            None => Vec::new(),
            Some(values) => {
                if values.len() > MAX_TASK_IDS {
                    return Err(invalid(format!(
                        "taskIds takes at most {MAX_TASK_IDS} ids."
                    )));
                }
                values
                    .iter()
                    .map(|value| match value.as_str().map(str::trim) {
                        Some(id) if !id.is_empty() && id.chars().count() <= MAX_TASK_ID_CHARS => {
                            Ok(id.to_string())
                        }
                        _ => Err(invalid("Each of taskIds must be a non-empty string.")),
                    })
                    .collect::<Result<Vec<_>, _>>()?
            }
        };
        let waiting = arguments.bool("waiting")?.unwrap_or(true);
        let wait = self
            .update_thread(ConnectionId::Thread(thread_id), |thread| {
                thread.await_background(&task_ids, waiting)
            })
            .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
        if wait.matched.is_empty() {
            return Err(failure(
                "task_not_found",
                if wait.running.is_empty() {
                    "No command of this thread is running in the background.".to_string()
                } else {
                    format!(
                        "No running background command of this thread matches {}. Running: {}. \
                         Call it without taskIds for all of them.",
                        task_ids.join(", "),
                        wait.running.join(", ")
                    )
                },
            ));
        }
        Ok(Step::Done(json!({
            "matched": wait.matched,
            "unmatched": wait.unmatched,
            "waiting": waiting,
        })))
    }
}

pub(super) fn definitions() -> Vec<Value> {
    vec![json!({
        "name": "agentz_background_wait",
        "title": "Wait on background work",
        "description": "Keep this thread Waiting, not done, for background commands or monitors you started and will go on with once they end (tests, a build, a timer): pass their taskIds once started, or none for every command running in the background. Not for dev servers or work you leave running. waiting=false clears the mark.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "taskIds": {"type": "array", "items": {"type": "string", "maxLength": MAX_TASK_ID_CHARS}, "maxItems": MAX_TASK_IDS, "description": "The ids the background commands were started with."},
                "waiting": {"type": "boolean", "description": "false takes the mark off. Defaults to true."},
            },
            "additionalProperties": false,
        },
        // It only marks what holds the thread, so plan mode lets it run.
        "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        // Claude Code defers MCP tools behind ToolSearch, and an agent that calls this one
        // without loading it guesses its arguments.
        "_meta": {"anthropic/alwaysLoad": true},
    })]
}
