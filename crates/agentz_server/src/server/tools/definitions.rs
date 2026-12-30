//! The tools' MCP definitions, for `tools/list`.

use agentz_protocol::artifacts::DesignDefaults;
use serde_json::{Value, json};

use super::thread_kinds::STATES;
use super::{
    MAX_BATCH_TASKS, MAX_BATCH_THREADS, MAX_CHARS_PER_ITEM, MAX_PATCH_CHARS, MAX_PROMPT_CHARS,
    MAX_TASK_WAIT, MAX_TITLE_CHARS, MAX_WAIT, artifact_tools, background_wait, catalog, commands,
    project_tools, relay, secret_requests, terminals, usage,
};

/// The tools as MCP tool definitions, for `tools/list`. Names, descriptions and behavior follow
/// t3code's orchestrator tools, with `agentz_` for `t3_`.
pub(super) fn definitions(design_defaults: &DesignDefaults, native_subagents: bool) -> Value {
    let subagents = crate::orchestration_instructions::subagent_rule(native_subagents);
    let thread_id =
        json!({"type": "integer", "description": "A thread id from agentz_thread_list."});
    let client_request_id = json!({
        "type": "string",
        "maxLength": 256,
        "description": "Stable idempotency key to reuse when retrying this mutation.",
    });
    let workspace_strategy = |default: &str| {
        json!({
            "type": "object",
            "description": format!("Where the thread works. {default} type=worktree or pasture makes a new one on a new branch (branch, default agentz/<short id>; a taken one gets -2, -3, …, named in the answer) from baseRef (default: the checkout's current branch); a pasture is a copy-on-write clone of the whole project folder, so dependencies, .env and caches come along. type=existing reuses one of the project's worktrees or pastures by path, from agentz_workspace_list. type=root is the project's own checkout."),
            "properties": {
                "type": {"type": "string", "enum": ["root", "worktree", "pasture", "existing"]},
                "baseRef": {"type": "string", "maxLength": 256},
                "branch": {"type": "string", "maxLength": 256},
                "path": {"type": "string", "maxLength": 4096},
            },
            "required": ["type"],
            "additionalProperties": false,
        })
    };
    let account = json!({"type": "string", "maxLength": 256, "description": "For an agent with several accounts in agentz_agent_capabilities: one of them, by its account key or name. Each account has its own models. Defaults to the agent's default account."});
    let effort = json!({"type": "string", "maxLength": 256, "description": "How hard the agent thinks: an effort id or name the agent (or the chosen account) lists in efforts in agentz_agent_capabilities, such as low, medium, high, xhigh or max. It applies after any model switch, and fails the launch if the model doesn't offer it. Defaults to the agent's default."});
    let sidekick = json!({"type": "string", "maxLength": 256, "description": "A Devin fusion sidekick from agentz_agent_capabilities' fusion.sidekicks, with model as its lead (or model \"fusion\" for the default pairing). Only when the user asks for fusion or names a pairing."});
    let launch = json!({
        "type": "object",
        "properties": {
            "prompt": {"type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "The first message, a complete task for the new thread's agent. Without it the thread starts idle."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "Optional concise title. Without it, the prompt names the thread."},
            "agentId": {"type": "string", "description": "An installed agent from agentz_agent_capabilities. Defaults to this thread's agent."},
            "account": account,
            "model": {"type": "string", "description": "A model id or name the agent (or the chosen account) advertises in agentz_agent_capabilities, or for Devin a fusion lead's id or name (with sidekick), a full fusion id, or \"fusion\" for the default pairing. Defaults to this thread's model for the same agent, or the agent's default."},
            "sidekick": sidekick,
            "effort": effort,
            "workspaceStrategy": workspace_strategy("Defaults to the project's own checkout, whatever this thread's workspace."),
        },
        "additionalProperties": false,
    });
    // One delegated task's settings; `agentz_subthread_start_many` takes its idempotency key once for all.
    let delegated_task_properties = |with_request_id: bool| {
        let mut properties = json!({
            "task": {"type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "A self-contained task for one delegated child agent. No secrets in task: pass a file from agentz_secret_request."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS},
            "agentId": {"type": "string", "description": "An installed agent from agentz_agent_capabilities. Defaults to this thread's agent."},
            "account": account,
            "model": {"type": "string", "description": "A model id or name the agent (or the chosen account) advertises, or for Devin a fusion lead's id or name (with sidekick), a full fusion id, or \"fusion\" for the default pairing. Defaults to this thread's model for the same agent, or the agent's default."},
            "sidekick": sidekick,
            "effort": effort,
            "canDelegate": {"type": "boolean", "description": "Let the child delegate tasks of its own. Defaults to false."},
            "workspaceStrategy": workspace_strategy("Defaults to this thread's own folder, so parallel tasks that edit files should each get a worktree or pasture."),
        });
        if with_request_id {
            properties["clientRequestId"] = client_request_id.clone();
        } else {
            properties["machine"] = json!({
                "type": "string",
                "maxLength": 256,
                "description": "Another machine with this project, by its name in agentz_agent_capabilities' otherMachines, to run this task there. Omit for this machine.",
            });
        }
        properties
    };
    let mut delegate_task_properties = delegated_task_properties(true);
    delegate_task_properties["mode"] = json!({"type": "string", "enum": ["async", "wait"], "description": "async (the default) returns at once. wait only if this turn needs the result: it returns once the task ends, asks a question or an approval, or timeoutMs is up."});
    delegate_task_properties["timeoutMs"] = json!({"type": "integer", "minimum": 1, "maximum": MAX_TASK_WAIT.as_millis() as u64, "description": "Mode wait only. At most 45000 (the default). A timeout doesn't cancel the task."});
    let mut launch_with_request_id = launch.clone();
    launch_with_request_id["properties"]["clientRequestId"] = client_request_id.clone();
    let launch = one_of_several(launch, "agentz_thread_launch");
    let delegated_task = one_of_several(
        json!({
            "type": "object",
            "properties": delegated_task_properties(false),
            "required": ["task"],
            "additionalProperties": false,
        }),
        "agentz_subthread_start",
    );
    let mut tools = json!([
        {
            "name": "agentz_agent_capabilities",
            "title": "Get orchestration capabilities",
            "description": "List the agents installed on this machine with the models, efforts and modes each advertises (and, for an agent with several accounts, each account's), this thread's agent and model, the machine, and the agentZ thread-management features available to this thread. agentz_usage_limits tells how much of each account's limits is used, to choose where to send work.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_list",
            "title": "List agentZ threads",
            "description": "List the main threads of the calling thread's project, or with project of another project on this machine (agentz_project_list), newest first: the active ones, unless state asks for the snoozed or archived ones. counts says how many there are of each. subthreads and subchats on a thread say how many are under it: list those with parentThreadId. Filter by status or title, and go on with cursor=nextCursor.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "statuses": {"type": "array", "items": {"type": "string", "enum": ["idle", "starting", "running", "waiting_for_approval", "waiting_for_input", "queued", "needs_login", "failed"]}, "maxItems": 10},
                    "titleContains": {"type": "string", "maxLength": 256},
                    "state": {"type": "string", "enum": STATES, "description": "active (the default), snoozed, archived, or any."},
                    "parentThreadId": {"type": "integer", "description": "Lists what's under this thread instead: the subthreads its agent delegated and the subchats opened beside it."},
                    "cursor": {"type": "integer", "minimum": 0},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_read",
            "title": "Read an agentZ thread",
            "description": "Read a thread's state and a paginated timeline, from a thread in any project; a thread outside the calling project names its projectId and projectName. The default messages view returns user messages, agent messages and plans; activity also returns thoughts and summarized tool calls. Continue with afterPosition=nextPosition while hasMore is true: a page of long items holds fewer than limit. position reads the one item there, whatever its kind, as a context handoff names the items it left out. Long item text is cut at maxCharsPerItem and marked textTruncated.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "view": {"type": "string", "enum": ["messages", "activity"]},
                    "afterPosition": {"type": "integer", "minimum": 0, "description": "Return items after this position."},
                    "position": {"type": "integer", "minimum": 0, "description": "Return only the item at this position."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100},
                    "maxCharsPerItem": {"type": "integer", "minimum": 1, "maximum": MAX_CHARS_PER_ITEM},
                },
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_launch",
            "title": "Launch an agentZ thread",
            "description": "Create one ORDINARY TOP-LEVEL agentZ thread in this project, or with project in another project on this machine (agentz_project_list), optionally with a first prompt, agent, model and effort. Use it only when the user asks for a separate or new thread or conversation. The new thread is marked as created by this thread's agent. Use agentz_thread_wait or agentz_thread_read to follow its work.",
            "inputSchema": launch_with_request_id,
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_thread_launch_many",
            "title": "Create agentZ threads",
            "description": "Create one or more ORDINARY TOP-LEVEL agentZ threads in this project, or all in another project on this machine with project (agentz_project_list), sharing its checkout. This is not delegation. Prefer agentz_thread_launch for a single thread. Both require the user to request separate, new or top-level threads or conversations. Each entry may choose its agent, model and effort; omitted settings inherit.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threads": {"type": "array", "items": launch, "minItems": 1, "maxItems": MAX_BATCH_THREADS},
                    "clientRequestId": client_request_id,
                },
                "required": ["threads"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_thread_send",
            "title": "Send to an agentZ thread",
            "description": "Send a message to another agentZ thread, in any project. mode='auto' (the default) starts an idle thread's turn, steers a running thread directly if its agent takes messages mid-turn (delivery='steered'), or queues behind the running turn; queue always waits for the current turn; restart interrupts the running turn and sends the message once it has stopped. The message is marked as sent by this thread's agent. A task this thread delegated takes more work with agentz_subthread_send; a subagent an agent runs itself is read-only, so message its parent. A thread waiting on a question isn't steered: answer it with agentz_thread_questions. clientRequestId makes retries idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "message": {"type": "string", "maxLength": MAX_PROMPT_CHARS},
                    "mode": {"type": "string", "enum": ["auto", "queue", "restart"]},
                    "clientRequestId": client_request_id,
                },
                "required": ["threadId", "message"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_thread_wait",
            "title": "Wait for an agentZ thread",
            "description": "Wait until another thread, in any project, finishes its current turn and the messages queued for it, then return its status and last agent message. An idle thread returns immediately. timeoutMs defaults to 10 minutes; a timeout, or a message sent into this turn, returns timedOut=true and doesn't interrupt the work, so call again or read the thread later. A task this thread delegated returns its agentz_subthread_status at once: its end is announced to this thread, so end the turn instead of waiting.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "timeoutMs": {"type": "integer", "minimum": 0, "maximum": MAX_WAIT.as_millis() as u64},
                },
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_interrupt",
            "title": "Interrupt an agentZ thread",
            "description": "Stop the running turn of another thread, in any project, and drop the messages agents queued for it. A thread without a running turn returns no_active_run. clientRequestId makes retries idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "withSubthreads": {"type": "boolean", "description": "true also stops the subthreads its agent delegated."},
                    "reason": {"type": "string", "maxLength": 2000},
                    "clientRequestId": client_request_id,
                },
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "agentz_thread_update",
            "title": "Rename an agentZ thread",
            "description": "Rename a thread, in any project, with action='rename' and title. Omit threadId to rename this thread. The new title replaces automatic titles, as a rename by the user does.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "action": {"type": "string", "enum": ["rename"]},
                    "title": {"type": "string", "maxLength": MAX_TITLE_CHARS},
                    "clientRequestId": client_request_id,
                },
                "required": ["title"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_organize",
            "title": "Organize an agentZ thread",
            "description": "Pin, unpin, archive or unarchive a thread, in any project. Omit threadId for this thread. Pinned threads list first in the sidebar; pinning an archived thread brings it back. Archiving doesn't stop a turn in progress; archived threads move to Archived, unpinned. Deleting threads is left to the user.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "action": {"type": "string", "enum": ["pin", "unpin", "archive", "unarchive"]},
                    "clientRequestId": client_request_id,
                },
                "required": ["action"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_thread_diff",
            "title": "Read an agentZ thread's changes",
            "description": "Read the file changes a thread, in any project, made, from the git checkpoints agentZ takes before its first turn and after each turn. Omit threadId for this thread. scope='all' (the default) covers every finished turn; latest_turn only the last one. Changes are those of the thread's folder, so they include edits by anyone else working there at the same time. A turn still running isn't included yet. format='files' returns only the changed files with line counts; the default patch also returns the unified diff, cut at maxChars. status is not_repository outside git and no_turns before a turn has finished.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": thread_id,
                    "scope": {"type": "string", "enum": ["all", "latest_turn"]},
                    "format": {"type": "string", "enum": ["patch", "files"]},
                    "maxChars": {"type": "integer", "minimum": 1, "maximum": MAX_PATCH_CHARS},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_subthread_start",
            "title": "Delegate a child task",
            "description": format!("Delegate one task to an agentZ-owned child agent (a subagent, which agentZ calls a subthread) of THIS thread, which runs it with only the supplied task prompt, without the parent's conversation. {subagents} For several tasks at once, use agentz_subthread_start_many. The agent and model inherit from this thread unless given, effort is the agent's default unless given, and the child keeps this thread's mode. The child is not an ordinary top-level thread: it shows under this thread. A thread runs only so many tasks at once (the user's setting): one more isn't started and fails with subthread_limit_reached, which names the limit and the tasks running, so wait for one to end, stop one with agentz_subthread_cancel, or go on without it. By default (mode async) it returns at once: when the task ends, this thread is sent a message with its result, sent into this turn if this agent takes messages mid-turn and otherwise queued until it ends, so end the turn instead of polling or waiting; use agentz_subthread_status only when the result is needed mid-turn. mode wait is only for when this turn needs the result: it returns once the task ends, asks a question (hasPendingQuestion; read and answer it with agentz_thread_questions on childThreadId, or the user does) or asks for an approval (pendingApproval, which only the user gives), or after timeoutMs (at most 45000) with waitTimedOut, which leaves the task running. A question also wakes this thread with a message once its turn ends. A child can't delegate tasks of its own unless canDelegate is true. With machine, the child runs on that machine and still shows under this thread; its threadId is this machine's, so call agentz_subthread_status, agentz_subthread_send and agentz_subthread_cancel without machine. Keep the threadId for agentz_subthread_status, agentz_subthread_send and agentz_subthread_cancel."),
            "inputSchema": {
                "type": "object",
                "properties": delegate_task_properties,
                "required": ["task"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_subthread_start_many",
            "title": "Delegate child tasks",
            "description": format!("Delegate several tasks at once, each to its own agentZ-owned child agent of THIS thread, as agentz_subthread_start does for one. {subagents} Each task gets only its own task prompt, followed by the shared instructions when given (context or rules every child needs). Each entry may choose its title, agent, account, model, effort, workspace and machine; parallel tasks that edit files should each get a worktree or pasture. They start together, in order, up to the number of tasks a thread runs at once (the user's setting); each of the rest isn't started and fails with subthread_limit_reached, as in agentz_subthread_start. The result lists every task in order, with its threadId or its error. When they end, this thread is sent one message with their results, sent into this turn if this agent takes messages mid-turn and otherwise queued until it ends, so end the turn instead of polling or waiting. clientRequestId makes retries idempotent."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "items": delegated_task,
                        "minItems": 1,
                        "maxItems": MAX_BATCH_TASKS,
                    },
                    "instructions": {"type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "Shared instructions added after every task's own prompt."},
                    "clientRequestId": client_request_id,
                },
                "required": ["tasks"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_workspace_status",
            "title": "Get this thread's workspace",
            "description": "Report where this thread works: kind (checkout, worktree or pasture), whether it's attached to a worktree or pasture, its folder and branch, the branch it started from, and the project's own checkout. Call this before agentz_workspace_handoff to see whether a handoff is possible.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_workspace_list",
            "title": "List branches and workspaces",
            "description": "List the project repository's local branches (this thread's project, or with project another one, which a chat must name), most recently committed first, with the checkouts each is checked out in, and the project's worktrees and pastures with the threads working in each. pastures tells whether new pastures are copy_on_write, a full_copy (slow and as big as the project) or unsupported here.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "maxLength": 256, "description": "Only branches whose name contains this."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 1000},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_workspace_handoff",
            "title": "Hand off this thread to a new workspace",
            "description": "Move THIS thread into a new git worktree or pasture; `git worktree add` doesn't. It works on a new branch (branch, default agentz/<short id>; a taken one gets -2, -3, …, named in the answer) from baseRef (default: the checkout's current branch). A worktree has only tracked files; a pasture is a copy-on-write clone of the whole project folder, with dependencies, .env and caches. To launch a separate agent in a new or existing workspace, use agentz_thread_launch or agentz_subthread_start with workspaceStrategy instead. The agent restarts in the new folder once this turn ends, with the conversation kept when the agent can load sessions, so call this as the last action of the turn. To keep working, pass continuationPrompt with the remaining work: it starts the next turn there. Uncommitted changes in the checkout don't come along to a worktree. Fails if this thread already works in a worktree or pasture.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "type": {"type": "string", "enum": ["worktree", "pasture"]},
                    "branch": {"type": "string", "maxLength": 256},
                    "baseRef": {"type": "string", "maxLength": 256},
                    "continuationPrompt": {"type": "string", "maxLength": MAX_PROMPT_CHARS},
                    "clientRequestId": client_request_id,
                },
                "required": ["type"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true},
        },
        {
            "name": "agentz_workspace_sync",
            "title": "Sync this pasture from the project",
            "description": "For a thread in a pasture: fetch a branch from the project's checkout (default: the branch the pasture started from) and rebase the pasture's branch onto it, or merge with strategy=merge. Commit first: uncommitted changes to tracked files stop it. On conflicts the rebase or merge is undone and the conflicting files are named. Worktrees share the project's branches, so they don't need this.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "branch": {"type": "string", "maxLength": 256},
                    "strategy": {"type": "string", "enum": ["rebase", "merge"]},
                },
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "agentz_workspace_bring_back",
            "title": "Bring this pasture's branch to the project",
            "description": "For a thread in a pasture: create a branch in the project's checkout (default: the pasture's branch) at the pasture's HEAD, or fast-forward it there, ready to review and push from there. Only committed work comes along. A branch the checkout has checked out can't be updated; sync first if the branch has moved on.",
            "inputSchema": {
                "type": "object",
                "properties": {"branch": {"type": "string", "maxLength": 256}},
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "agentz_subthread_status",
            "title": "Get delegated task status",
            "description": "Read a task this thread delegated. status is running, waiting (for the user's approval, input or login), completed, failed, cancelled or interrupted. workState tells working, waiting_for_children (its turn ended but its own tasks are still running) and result_available apart. summary is the task's result once it has ended: the child's last message, or the error; changes counts the files its thread changed. hasPendingQuestion says its agent waits on an answer (agentz_thread_questions reads and answers it, on childThreadId, by the requestIds in pendingRequestIds), and pendingApproval names the oldest approval it waits on, which only the user gives. executedModel is the model its agent last answered with, which can differ from model. Reading an ended task's result means this thread isn't sent a message about it.",
            "inputSchema": {
                "type": "object",
                "properties": {"threadId": {"type": "integer", "description": "The threadId from agentz_subthread_start."}},
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true},
        },
        {
            "name": "agentz_subthread_cancel",
            "title": "Cancel delegated task",
            "description": "Stop a task this thread delegated, and the tasks it delegated in turn. This thread isn't sent a message about it. An ended task's result stays available.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": {"type": "integer"},
                    "reason": {"type": "string", "maxLength": 2000},
                    "clientRequestId": client_request_id,
                },
                "required": ["threadId"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true},
        },
        {
            "name": "agentz_subthread_send",
            "title": "Send to a delegated task",
            "description": "Send more work to a task this thread delegated, as a message from this thread. A running task gets it into its current turn if its agent takes messages mid-turn (delivery='steered'), and otherwise once its current turn ends (delivery='queued'). An ended task runs again with it, and this thread is sent a message with its new result once it ends, so end the turn instead of waiting. agentId, account, model or effort switch the task first, as the model picker does (once a running turn ends); only when the user asks. clientRequestId makes retries idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "threadId": {"type": "integer", "description": "The threadId from agentz_subthread_start or agentz_subthread_start_many."},
                    "message": {"type": "string", "maxLength": MAX_PROMPT_CHARS},
                    "agentId": {"type": "string"},
                    "account": {"type": "string", "maxLength": 256},
                    "model": {"type": "string", "maxLength": 256},
                    "effort": {"type": "string", "maxLength": 256},
                    "clientRequestId": client_request_id,
                },
                "required": ["threadId", "message"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
        {
            "name": "agentz_thread_questions",
            "title": "Answer a pending question",
            "description": "The questions a thread's agent waits on the user to answer, such as a delegated task's: list gives their requestIds, read one by requestId with its message, questions and schema, and respond answers it with answers. Omit threadId for this thread. Answer a task's question when the answer follows from the task or the user's instructions; otherwise ask the user first. Permission requests aren't listed: only the user answers them.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["list", "read", "respond"]},
                    "threadId": thread_id,
                    "requestId": {"type": "integer", "minimum": 0},
                    "answers": {"type": "object", "description": "With respond: the schema's fields, each a string (a choice's value), a list of them, a number or a boolean.", "additionalProperties": true},
                },
                "required": ["action"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": true, "openWorldHint": true},
        },
    ]);
    if let Value::Array(tools) = &mut tools {
        tools.extend(terminals::definitions());
        tools.extend(commands::definitions());
        tools.extend(background_wait::definitions());
        tools.extend(secret_requests::definitions());
        tools.extend(project_tools::definitions());
        tools.extend(artifact_tools::definitions(design_defaults));
        tools.extend(usage::definitions());
        tools.extend(catalog::wrapper_definitions());
        let machine = json!({
            "type": "string",
            "maxLength": 256,
            "description": "Another machine with this project, by its name in agentz_agent_capabilities' otherMachines. Thread ids are per machine, so pass it again for that machine's threads. Omit for this machine.",
        });
        let project = json!({
            "type": ["integer", "string"],
            "description": "Another project on this machine, by its projectId, name or path from agentz_project_list, to list or start threads there. Omit for this thread's project. A threadId alone reaches its thread in any project; with project, it must be that project's. With machine, a project here, for the checkout combined with it there (agentz_project_list's machines).",
        });
        let any_machine = json!({
            "type": "string",
            "maxLength": 256,
            "description": "Another machine, by its name in agentz_agent_capabilities' otherMachines, with this project or not. Thread ids are per machine, so pass it again for that machine's. Omit for this machine.",
        });
        for tool in tools {
            let name = tool["name"].as_str().unwrap_or_default().to_string();
            if project_tools::PROJECT_TOOLS.contains(&name.as_str())
                && let Some(properties) = tool["inputSchema"]["properties"].as_object_mut()
            {
                properties.insert("project".into(), project.clone());
            }
            if !relay::RELAYED_TOOLS.contains(&name.as_str()) {
                continue;
            }
            if let Some(properties) = tool["inputSchema"]["properties"].as_object_mut() {
                // Its own description, which names where the machine comes from.
                if properties.contains_key("machine") {
                    continue;
                }
                let machine = if relay::MACHINE_TOOLS.contains(&name.as_str()) {
                    &any_machine
                } else {
                    &machine
                };
                properties.insert("machine".into(), machine.clone());
            }
        }
    }
    tools
}

/// A tool's input as an item of the tool that takes several: its fields' descriptions are left
/// to `tool`, which has them. Most agents carry every definition in each request, where the
/// same words twice only cost.
fn one_of_several(mut item: Value, tool: &str) -> Value {
    if let Some(properties) = item["properties"].as_object_mut() {
        for (name, property) in properties {
            // Where a task runs is only this tool's.
            if name != "machine"
                && let Some(property) = property.as_object_mut()
            {
                property.remove("description");
            }
        }
    }
    item["description"] = json!(format!("Its fields are {tool}'s, which describes them."));
    item
}

#[cfg(test)]
mod tests {
    use agentz_protocol::mcp_servers::AGENTZ_TOOLS;

    /// Clients name the tools from the protocol's list, so it must be the server's.
    #[test]
    fn the_protocol_lists_every_tool_with_its_title() {
        let definitions = super::definitions(&Default::default(), true);
        let defined: Vec<(&str, &str)> = definitions
            .as_array()
            .into_iter()
            .flatten()
            .map(|tool| {
                (
                    tool["name"].as_str().unwrap_or_default(),
                    tool["title"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(defined, AGENTZ_TOOLS.to_vec());
    }

    /// The ordinary declared tools plus the catalog wrappers stay inside the tools/list
    /// bound — the deferred catalog definitions themselves are covered separately and grow.
    #[test]
    fn the_declared_tools_fit_the_budget() {
        let definitions = super::definitions(&Default::default(), true);
        let bytes = serde_json::to_string(&definitions).expect("JSON").len();
        assert!(
            bytes <= crate::server::tools::catalog::DECLARED_LIMIT,
            "the declared tools take {bytes} bytes"
        );
    }
}
