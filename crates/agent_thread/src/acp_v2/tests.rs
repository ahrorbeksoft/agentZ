//! Tests of the translation, each a conversation's lines through a [`Translator`].

use base64::Engine as _;

use super::patches::v1_diffs;
use super::*;

fn line(value: Value) -> String {
    value.to_string()
}

fn parse(lines: &[String]) -> Vec<Value> {
    lines
        .iter()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect()
}

/// A translator that asked for v2 and got it.
fn on_v2() -> Translator {
    let mut translator = Translator::asking();
    translator.outgoing(line(json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {"protocolVersion": 1, "clientCapabilities": {}},
    })));
    translator.incoming(line(json!({
        "jsonrpc": "2.0", "id": 0,
        "result": {"protocolVersion": 2, "info": {"name": "agent", "version": "1"},
                   "capabilities": {}, "authMethods": []},
    })));
    assert!(translator.is_v2());
    translator
}

fn update(session: &str, update: Value) -> String {
    line(json!({"jsonrpc": "2.0", "method": "session/update",
                "params": {"sessionId": session, "update": update}}))
}

#[test]
fn asks_for_v2_and_goes_on_with_v1_unchanged() {
    let mut translator = Translator::asking();
    let sent = translator.outgoing(line(json!({
        "jsonrpc": "2.0", "id": 0, "method": "initialize",
        "params": {
            "protocolVersion": 1,
            "clientInfo": {"name": "agentZ", "version": "0.1.0"},
            "clientCapabilities": {
                "terminal": true,
                "auth": {"terminal": true, "_meta": {"gateway": true}},
                "elicitation": {"form": {}},
                "_meta": {"terminal-auth": true},
            },
        },
    })));
    let sent = parse(&sent.to_agent);
    let params = &sent[0]["params"];
    assert_eq!(params["protocolVersion"], 2);
    assert_eq!(params["info"]["name"], "agentZ");
    assert_eq!(params["clientInfo"]["name"], "agentZ");
    assert_eq!(params["clientCapabilities"]["terminal"], true);
    assert_eq!(
        params["capabilities"],
        json!({"auth": {"terminal": {}, "_meta": {"gateway": true}},
               "session": {"rewind": {}},
               "elicitation": {"form": {}}, "_meta": {"terminal-auth": true}})
    );
    let answer = line(json!({"jsonrpc": "2.0", "id": 0, "result": {
        "protocolVersion": 1, "agentCapabilities": {"loadSession": true}, "authMethods": []}}));
    assert_eq!(translator.incoming(answer.clone()), vec![answer]);
    assert!(!translator.is_v2());
    let prompt = line(
        json!({"jsonrpc": "2.0", "id": 1, "method": "session/prompt",
                             "params": {"sessionId": "s", "prompt": []}}),
    );
    assert_eq!(translator.outgoing(prompt.clone()).to_agent, vec![prompt]);
}

#[test]
fn reads_v2_initialize_as_v1() {
    let mut translator = Translator::asking();
    translator.outgoing(line(
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
                                    "params": {"protocolVersion": 1}}),
    ));
    let answer = translator.incoming(line(json!({"jsonrpc": "2.0", "id": 0, "result": {
        "protocolVersion": 2,
        "info": {"name": "claude-agent-acp", "version": "0.94.0"},
        "capabilities": {
            "session": {"prompt": {"image": {}, "embeddedContext": {}},
                        "mcp": {"stdio": {}, "http": {}}, "fork": {}, "delete": {}},
            "_meta": {"claudeCode": {}},
        },
        "authMethods": [
            {"type": "agent", "methodId": "claude-login", "name": "Log in"},
            {"type": "terminal", "methodId": "claude-terminal", "name": "Terminal",
             "args": ["--login"], "env": [{"name": "A", "value": "1"}]},
        ],
    }})));
    let answer = &parse(&answer)[0]["result"];
    assert_eq!(answer["protocolVersion"], 1);
    assert_eq!(answer["agentInfo"]["name"], "claude-agent-acp");
    let capabilities = &answer["agentCapabilities"];
    assert_eq!(capabilities["loadSession"], true);
    assert_eq!(
        capabilities["promptCapabilities"],
        json!({"image": true, "audio": false, "embeddedContext": true})
    );
    assert_eq!(capabilities["mcpCapabilities"]["http"], true);
    assert_eq!(capabilities["mcpCapabilities"]["acp"], false);
    assert_eq!(capabilities["sessionCapabilities"]["fork"], json!({}));
    assert_eq!(capabilities["sessionCapabilities"]["resume"], json!({}));
    assert_eq!(capabilities["auth"]["logout"], json!({}));
    assert_eq!(capabilities["_meta"], json!({"claudeCode": {}}));
    assert_eq!(
        answer["authMethods"],
        json!([
            {"id": "claude-login", "name": "Log in"},
            {"type": "terminal", "id": "claude-terminal", "name": "Terminal",
             "args": ["--login"], "env": {"A": "1"}},
        ])
    );
    let parsed: agent_client_protocol::v1::schema::InitializeResponse =
        serde_json::from_value(answer.clone()).expect("v1's InitializeResponse");
    assert!(parsed.agent_capabilities.load_session);
}

#[test]
fn answers_a_prompt_when_its_turn_goes_idle() {
    let mut translator = on_v2();
    translator.outgoing(line(
        json!({"jsonrpc": "2.0", "id": 5, "method": "session/prompt",
                                    "params": {"sessionId": "s", "prompt": []}}),
    ));
    // Its own prompt shows in the thread already.
    let echo = update(
        "s",
        json!({"sessionUpdate": "user_message", "messageId": "u1",
                                  "content": [{"type": "text", "text": "hi"}]}),
    );
    let echoed = parse(&translator.incoming(echo));
    assert_eq!(echoed.len(), 1);
    assert_eq!(echoed[0]["method"], PROMPT_MESSAGE_ID_NOTIFICATION);
    assert_eq!(echoed[0]["params"]["messageId"], "u1");
    let receipt = line(json!({"jsonrpc": "2.0", "id": 5, "result": {"messageId": "u1"}}));
    assert!(translator.incoming(receipt).is_empty());
    let running = update(
        "s",
        json!({"sessionUpdate": "state_update", "state": "running"}),
    );
    assert_eq!(
        parse(&translator.incoming(running))[0]["params"]["update"]["state"],
        "running"
    );
    let idle = translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "state_update", "state": "idle", "stopReason": "cancelled"}),
    ));
    let idle = parse(&idle);
    assert_eq!(idle.len(), 2);
    assert_eq!(idle[0]["params"]["update"]["state"], "idle");
    assert_eq!(idle[1]["id"], 5);
    assert_eq!(idle[1]["result"]["stopReason"], "cancelled");
    // The agent's own work after it answers nothing.
    let idle = translator.incoming(update(
        "s",
        json!({"sessionUpdate": "state_update",
                                                      "state": "idle"}),
    ));
    assert_eq!(idle.len(), 1);
}

#[test]
fn fails_a_prompt_whose_turn_failed() {
    let mut translator = on_v2();
    translator.outgoing(line(
        json!({"jsonrpc": "2.0", "id": 5, "method": "session/prompt",
                                    "params": {"sessionId": "s", "prompt": []}}),
    ));
    translator.incoming(line(
        json!({"jsonrpc": "2.0", "id": 5, "result": {"messageId": "u"}}),
    ));
    let idle = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "state_update", "state": "idle", "stopReason": "error",
        "error": {"code": -32000, "message": "Authentication required"}}),
    )));
    assert_eq!(idle[1]["error"]["code"], -32000);
}

#[test]
fn reports_a_steered_prompt_taken_in() {
    let mut translator = on_v2();
    translator.outgoing(line(
        json!({"jsonrpc": "2.0", "id": 5, "method": "session/prompt",
                                    "params": {"sessionId": "s", "prompt": []}}),
    ));
    translator.incoming(update(
        "s",
        json!({"sessionUpdate": "user_message", "messageId": "u1"}),
    ));
    let steered = translator.outgoing(line(json!({
        "jsonrpc": "2.0", "id": 6, "method": "session/prompt",
        "params": {"sessionId": "s", "prompt": [], "_meta": {STEERED_PROMPT_META: 1}}})));
    assert!(parse(&steered.to_agent)[0]["params"].get("_meta").is_none());
    // Claude Agent takes it in once the first turn ends.
    let idle = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"}),
    )));
    assert_eq!(idle.len(), 2);
    assert_eq!(idle[1]["id"], 5);
    let taken = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "user_message", "messageId": "u2"}),
    )));
    assert_eq!(taken[0]["method"], PROMPT_TAKEN_NOTIFICATION);
    assert_eq!(taken[0]["params"]["sessionId"], "s");
    // Its answer comes after: v1's was given at the idle already.
    let idle = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"}),
    )));
    assert_eq!(idle[1]["id"], 6);
    assert!(
        translator
            .incoming(line(
                json!({"jsonrpc": "2.0", "id": 6, "result": {"messageId": "u2"}})
            ))
            .is_empty()
    );
}

/// Claude Code keeps a slash command for the turn's end and takes the message sent after it
/// first: that one is reported taken in, by the thread's number for it.
#[test]
fn reports_which_steered_prompt_was_taken_in() {
    let mut translator = on_v2();
    for (id, text) in [(5, "/compact"), (6, "use tabs")] {
        translator.outgoing(line(json!({
            "jsonrpc": "2.0", "id": id, "method": "session/prompt",
            "params": {"sessionId": "s", "prompt": [{"type": "text", "text": text}],
                       "_meta": {STEERED_PROMPT_META: id - 4}}})));
    }
    for (text, prompt) in [("use tabs", 2), ("/compact", 1)] {
        let taken = parse(&translator.incoming(update(
            "s",
            json!({"sessionUpdate": "user_message", "messageId": text,
                   "content": [{"type": "text", "text": text}]}),
        )));
        assert_eq!(taken[0]["method"], PROMPT_TAKEN_NOTIFICATION);
        assert_eq!(taken[0]["params"]["prompt"], prompt, "{text}");
    }
}

#[test]
fn takes_a_prompt_in_by_its_answer_before_its_echo() {
    let mut translator = on_v2();
    translator.outgoing(line(json!({
        "jsonrpc": "2.0", "id": 6, "method": "session/prompt",
        "params": {"sessionId": "s", "prompt": [], "_meta": {STEERED_PROMPT_META: 1}}})));
    let taken = parse(&translator.incoming(line(json!({
        "jsonrpc": "2.0", "id": 6, "result": {"messageId": "u2"}}))));
    assert_eq!(taken[0]["method"], PROMPT_TAKEN_NOTIFICATION);
    let echo = update(
        "s",
        json!({"sessionUpdate": "user_message", "messageId": "u2",
                                  "content": [{"type": "text", "text": "more"}]}),
    );
    let echoed = parse(&translator.incoming(echo));
    assert_eq!(echoed.len(), 1);
    assert_eq!(echoed[0]["method"], PROMPT_MESSAGE_ID_NOTIFICATION);
    assert_eq!(echoed[0]["params"]["messageId"], "u2");
}

/// Codex echoes a prompt as a chunk for each of its parts, once its MCP servers started.
#[test]
fn a_prompt_echoed_in_chunks_isnt_shown_again() {
    let mut translator = on_v2();
    let text = |text: &str| json!({"type": "text", "text": text});
    for (id, prompt) in [(5, "first"), (6, "second")] {
        translator.outgoing(line(json!({
            "jsonrpc": "2.0", "id": id, "method": "session/prompt",
            "params": {"sessionId": "s", "prompt": [text("<rules>"), text(prompt)],
                       "_meta": {STEERED_PROMPT_META: id}}})));
    }
    let mut chunk = |message_id: &str, content: Value| {
        parse(&translator.incoming(update(
            "s",
            json!({"sessionUpdate": "user_message_chunk", "messageId": message_id,
                   "content": content}),
        )))
    };
    for (message_id, prompt, prompt_text) in [("u1", 5, "first"), ("u2", 6, "second")] {
        let echoed = chunk(message_id, text("<rules>"));
        assert_eq!(echoed.len(), 2, "{echoed:?}");
        assert_eq!(echoed[0]["method"], PROMPT_TAKEN_NOTIFICATION);
        assert_eq!(echoed[0]["params"]["prompt"], prompt);
        assert_eq!(echoed[1]["method"], PROMPT_MESSAGE_ID_NOTIFICATION);
        assert_eq!(echoed[1]["params"]["messageId"], message_id);
        assert_eq!(chunk(message_id, text(prompt_text)), Vec::<Value>::new());
    }
    // One that's none of the thread's prompts shows.
    let shown = chunk("u3", text("from elsewhere"));
    assert_eq!(
        shown[0]["params"]["update"]["content"]["text"],
        "from elsewhere"
    );
}

#[test]
fn passes_a_prompt_ended_before_it_was_taken_in() {
    let mut translator = on_v2();
    translator.outgoing(line(
        json!({"jsonrpc": "2.0", "id": 5, "method": "session/prompt",
                                    "params": {"sessionId": "s", "prompt": []}}),
    ));
    let cancelled = line(json!({"jsonrpc": "2.0", "id": 5,
                                "error": {"code": -32800, "message": "Request cancelled"}}));
    assert_eq!(translator.incoming(cancelled.clone()), vec![cancelled]);
    let idle = translator.incoming(update(
        "s",
        json!({"sessionUpdate": "state_update",
                                                      "state": "idle"}),
    ));
    assert_eq!(idle.len(), 1);
}

/// What an agent sends after a failed resume is live, and it can come before the thread hears
/// of the error, unless the agent has no such session.
#[test]
fn says_a_resume_failed_ahead_of_its_error() {
    let mut translator = on_v2();
    let mut resume = |code: i64| {
        translator.outgoing(line(json!({
            "jsonrpc": "2.0", "id": 2, "method": "session/load",
            "params": {"sessionId": "s", "cwd": "/p", "mcpServers": []}})));
        let error = line(json!({"jsonrpc": "2.0", "id": 2,
                                "error": {"code": code, "message": "No"}}));
        let lines = parse(&translator.incoming(error));
        assert!(translator.replaying.is_empty());
        lines
    };
    let failed = resume(-32602);
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[0]["method"], RESUME_FAILED_NOTIFICATION);
    assert_eq!(failed[0]["params"]["sessionId"], "s");
    assert_eq!(failed[1]["error"]["code"], -32602);
    let not_found = resume(-32002);
    assert_eq!(not_found.len(), 1);
    assert_eq!(not_found[0]["error"]["code"], -32002);
}

#[test]
fn loads_a_session_by_resuming_it_with_its_replay() {
    let mut translator = on_v2();
    let sent = translator.outgoing(line(json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/load",
        "params": {"sessionId": "s", "cwd": "/p", "mcpServers": [
            {"name": "a", "command": "/bin/a", "args": [], "env": []},
            {"type": "sse", "name": "b", "url": "http://b", "headers": []}]}})));
    let sent = &parse(&sent.to_agent)[0];
    assert_eq!(sent["method"], "session/resume");
    assert_eq!(sent["params"]["replayFrom"], json!({"type": "start"}));
    assert_eq!(
        sent["params"]["mcpServers"],
        json!([
        {"type": "stdio", "name": "a", "command": "/bin/a", "args": [], "env": []}])
    );
    // v2 clears each message before replaying it.
    let cleared = update(
        "s",
        json!({"sessionUpdate": "user_message", "messageId": "u1",
                                     "content": []}),
    );
    assert!(translator.incoming(cleared).is_empty());
    let replayed = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "user_message", "messageId": "u1",
        "content": [{"type": "text", "text": "hello"}]}),
    )));
    assert_eq!(
        replayed[0]["params"]["update"]["sessionUpdate"],
        "user_message_chunk"
    );
    assert_eq!(replayed[0]["params"]["update"]["content"]["text"], "hello");
    // The replay's end goes to the thread as it is, and what follows is live.
    let complete =
        parse(&translator.incoming(update("s", json!({"sessionUpdate": "replay_complete"}))));
    assert_eq!(
        complete[0]["params"]["update"]["sessionUpdate"],
        "replay_complete"
    );
    assert!(translator.replaying.is_empty());
    let answer = parse(
        &translator.incoming(line(json!({"jsonrpc": "2.0", "id": 2, "result": {
            "configOptions": [{"configId": "mode", "name": "Mode", "type": "select",
                               "currentValue": "default",
                               "options": [{"groupId": "g", "name": "G", "options": []}]}],
            "availableCommands": [{"name": "compact", "description": "Compact",
                                   "input": {"type": "text", "hint": "focus"}}],
        }}))),
    );
    assert_eq!(answer.len(), 2);
    let option = &answer[0]["result"]["configOptions"][0];
    assert_eq!(option["id"], "mode");
    assert_eq!(option["options"][0]["group"], "g");
    assert!(answer[0]["result"].get("availableCommands").is_none());
    assert_eq!(
        answer[1]["params"]["update"],
        json!({"sessionUpdate": "available_commands_update", "availableCommands": [
            {"name": "compact", "description": "Compact", "input": {"hint": "focus"}}]})
    );
    assert!(translator.replaying.is_empty());
}

#[test]
fn renames_requests_v2_names_otherwise() {
    let mut translator = on_v2();
    let sent = translator.outgoing(line(json!({"jsonrpc": "2.0", "id": 3,
        "method": "authenticate", "params": {"methodId": "login"}})));
    assert_eq!(parse(&sent.to_agent)[0]["method"], "auth/login");
    let sent = translator.outgoing(line(json!({"jsonrpc": "2.0", "id": 4,
        "method": "session/set_config_option",
        "params": {"sessionId": "s", "configId": "model", "value": "opus"}})));
    assert_eq!(parse(&sent.to_agent)[0]["params"]["type"], "id");
    let refused = translator.outgoing(line(json!({"jsonrpc": "2.0", "id": 7,
        "method": "session/set_mode", "params": {"sessionId": "s", "modeId": "plan"}})));
    assert!(refused.to_agent.is_empty());
    assert_eq!(parse(&refused.to_sdk)[0]["error"]["code"], -32601);
}

#[test]
fn asks_permission_about_the_subject_tool_call() {
    let mut translator = on_v2();
    let request = parse(&translator.incoming(line(json!({
        "jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
        "params": {"sessionId": "s", "title": "Allow?", "options": [],
                   "subject": {"type": "tool_call", "toolCall": {
                       "toolCallId": "t", "title": "rm a", "rawOutput": null,
                       "status": "pending"}}}}))));
    let params = &request[0]["params"];
    assert_eq!(
        params["toolCall"],
        json!({"toolCallId": "t", "title": "rm a",
                                          "status": "pending"})
    );
    assert!(params.get("title").is_none());
    let request = parse(&translator.incoming(line(json!({
        "jsonrpc": "2.0", "id": 10, "method": "session/request_permission",
        "params": {"sessionId": "s", "title": "Run ls?", "options": [],
                   "subject": {"type": "command", "command": "ls", "cwd": "/p"}}}))));
    let tool_call = &request[0]["params"]["toolCall"];
    assert_eq!(tool_call["title"], "Run ls?");
    assert_eq!(tool_call["kind"], "execute");
    assert_eq!(tool_call["rawInput"]["command"], "ls");
    let parsed: agent_client_protocol::v1::schema::RequestPermissionRequest =
        serde_json::from_value(request[0]["params"].clone()).expect("v1's request");
    assert_eq!(
        parsed.tool_call.tool_call_id.0.as_ref(),
        "agentz-permission-1"
    );
}

#[test]
fn reports_tool_calls_as_v1_does() {
    let mut translator = on_v2();
    let reported = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "t", "title": "Run",
        "kind": "execute", "status": "cancelled", "rawInput": null, "name": "Bash",
        "content": [{"type": "terminal", "terminalId": "t1"}]}),
    )));
    let reported = &reported[0]["params"]["update"];
    assert_eq!(reported["status"], "failed");
    assert!(reported.get("name").is_none());
    assert_eq!(reported["_meta"]["claudeCode"]["toolName"], "Bash");
    assert!(reported.get("rawInput").is_none());
    assert_eq!(reported["content"], json!([]));
    let output = base64::engine::general_purpose::STANDARD.encode("one\n");
    let shown = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "terminal_update", "terminalId": "t1",
        "output": {"data": output}}),
    )));
    let more = base64::engine::general_purpose::STANDARD.encode("two\n");
    assert_eq!(
        shown[0]["params"]["update"]["content"][0]["content"]["text"],
        "```console\none\n```"
    );
    let shown = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "terminal_output_chunk", "terminalId": "t1", "data": more}),
    )));
    assert_eq!(
        shown[0]["params"]["update"]["content"][0]["content"]["text"],
        "```console\none\ntwo\n```"
    );
    // CRLF reads as one line end, even split between two chunks.
    for part in ["three\r", "\nfour\r\n"] {
        let data = base64::engine::general_purpose::STANDARD.encode(part);
        translator.incoming(update(
            "s",
            json!({
            "sessionUpdate": "terminal_output_chunk", "terminalId": "t1", "data": data}),
        ));
    }
    let terminal = translator
        .terminals
        .iter()
        .find(|terminal| terminal.id == "t1");
    assert_eq!(
        terminal.map(|terminal| terminal.text.as_str()),
        Some("one\ntwo\nthree\nfour\n")
    );
    let chunk = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "tool_call_content_chunk", "toolCallId": "t",
        "content": {"type": "content", "content": {"type": "text", "text": "done"}}}),
    )));
    assert_eq!(
        chunk[0]["params"]["update"]["content"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    let plan = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "plan_update",
        "plan": {"type": "items", "planId": "plan", "entries": [
            {"content": "a", "priority": "high", "status": "pending"}]}}),
    )));
    assert_eq!(plan[0]["params"]["update"]["sessionUpdate"], "plan_update");
    assert_eq!(
        plan[0]["params"]["update"]["plan"]["entries"][0]["content"],
        "a"
    );
}

/// A tool call the agent lets the client cancel is marked so, and its cancel goes as
/// `tool_call/cancel`, or as `terminal/cancel` when it's its terminal the agent cancels.
#[test]
fn cancels_tool_calls_and_terminals_the_agent_lets_cancel() {
    let mut translator = on_v2();
    let watcher = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "watch", "title": "Watch",
        "status": "in_progress", "capabilities": {"cancel": {}}}),
    )));
    assert_eq!(
        watcher[0]["params"]["update"]["_meta"][CANCELABLE_META],
        true
    );
    assert!(watcher[0]["params"]["update"].get("capabilities").is_none());
    let cancel = |translator: &mut Translator, id: u64, tool_call: &str| {
        translator.outgoing(line(json!({
            "jsonrpc": "2.0", "id": id, "method": CANCEL_TOOL_CALL,
            "params": {"sessionId": "s", "toolCallId": tool_call}})))
    };
    let sent = cancel(&mut translator, 7, "watch");
    let sent = &parse(&sent.to_agent)[0];
    assert_eq!(sent["method"], CANCEL_TOOL_CALL);
    assert_eq!(sent["params"]["toolCallId"], "watch");

    let server = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "tool_call_update", "toolCallId": "dev", "title": "npm run dev",
        "status": "in_progress", "content": [{"type": "terminal", "terminalId": "t9"}]}),
    )));
    assert_eq!(
        server[0]["params"]["update"]["_meta"][CANCELABLE_META],
        false
    );
    let marked = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "terminal_update", "terminalId": "t9",
        "capabilities": {"cancel": {}}}),
    )));
    assert_eq!(
        marked[0]["params"]["update"]["_meta"][CANCELABLE_META],
        true
    );
    let sent = cancel(&mut translator, 8, "dev");
    let sent = &parse(&sent.to_agent)[0];
    assert_eq!(sent["method"], "terminal/cancel");
    assert_eq!(sent["params"]["terminalId"], "t9");

    // One it can't cancel is answered at once.
    let refused = cancel(&mut translator, 9, "other");
    assert!(refused.to_agent.is_empty());
    assert_eq!(parse(&refused.to_sdk)[0]["error"]["code"], -32602);
}

#[test]
fn reads_diffs_from_their_patches() {
    let patch = "diff --git /p/a.rs /p/a.rs\n--- /p/a.rs\n+++ /p/a.rs\n\
                 @@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n\
                 @@ -10,1 +10,2 @@\n--- not a header\n+ten\n+eleven\n\\ No newline at end of file\n\
                 diff --git /p/b.rs /p/b.rs\nnew file mode 100644\n--- /dev/null\n+++ /p/b.rs\n\
                 @@ -0,0 +1 @@\n+new\n";
    let diffs = v1_diffs(&json!({
        "type": "diff",
        "changes": [{"operation": "modify", "path": "/p/a.rs"},
                    {"operation": "add", "path": "/p/b.rs"}],
        "patch": {"format": "git_patch", "text": patch},
    }));
    assert_eq!(
        diffs,
        vec![
            json!({"type": "diff", "path": "/p/a.rs", "oldText": "one\ntwo\nthree\n",
                   "newText": "one\n2\nthree\n"}),
            json!({"type": "diff", "path": "/p/a.rs", "oldText": "-- not a header\n",
                   "newText": "ten\neleven"}),
            json!({"type": "diff", "path": "/p/b.rs", "oldText": null, "newText": "new\n"}),
        ]
    );
    assert!(
        v1_diffs(&json!({"type": "diff", "changes": [
        {"operation": "modify", "path": "/p/a.rs"}]}))
        .is_empty()
    );
}

#[test]
fn carries_its_state_to_another_connection() {
    let mut translator = on_v2();
    translator.outgoing(line(
        json!({"jsonrpc": "2.0", "id": 5, "method": "session/prompt",
                                    "params": {"sessionId": "s", "prompt": []}}),
    ));
    let carried: Translator =
        serde_json::from_str(&serde_json::to_string(&translator).expect("serialized"))
            .expect("deserialized");
    let mut translator = carried;
    assert!(translator.is_v2());
    translator.incoming(line(
        json!({"jsonrpc": "2.0", "id": 5, "result": {"messageId": "u"}}),
    ));
    let idle = parse(&translator.incoming(update(
        "s",
        json!({
        "sessionUpdate": "state_update", "state": "idle", "stopReason": "end_turn"}),
    )));
    assert_eq!(idle[1]["id"], 5);
}

#[test]
fn patches_each_sessions_context_counts_for_v1() {
    let mut translator = on_v2();
    let mut usage = |session: &str, patch: Value| {
        let mut patch = patch;
        patch["sessionUpdate"] = "usage_update".into();
        let lines = parse(&translator.incoming(update(session, patch)));
        let update = &lines[0]["params"]["update"];
        (
            update["used"].clone(),
            update["size"].clone(),
            update["cost"].clone(),
        )
    };
    let cost = json!({"amount": 0.42, "currency": "USD"});
    assert_eq!(
        usage("a", json!({"cost": cost})),
        (json!(0), json!(0), cost)
    );
    assert_eq!(
        usage("a", json!({"size": 10000})),
        (json!(0), json!(10000), Value::Null)
    );
    assert_eq!(
        usage("a", json!({"used": 3000})),
        (json!(3000), json!(10000), Value::Null)
    );
    assert_eq!(
        usage("b", json!({"used": 1})),
        (json!(1), json!(0), Value::Null)
    );
    assert_eq!(
        usage("a", json!({"size": null})),
        (json!(3000), json!(0), Value::Null)
    );
}

/// A command left running stays cancelable by its terminal however many calls come after it, and
/// its output still shows: only the calls that are over are forgotten.
#[test]
fn keeps_a_cancelable_terminals_call_past_later_calls() {
    let mut translator = on_v2();
    let call = |id: &str, terminal: &str| {
        update(
            "s",
            json!({
                "sessionUpdate": "tool_call_update", "toolCallId": id, "kind": "execute",
                "content": [{"type": "terminal", "terminalId": terminal}],
            }),
        )
    };
    translator.incoming(call("dev", "dev-terminal"));
    translator.incoming(update(
        "s",
        json!({
            "sessionUpdate": "terminal_update", "terminalId": "dev-terminal",
            "capabilities": {"cancel": {}},
        }),
    ));
    for index in 0..TOOL_CALLS_KEPT + 6 {
        let terminal = format!("terminal-{index}");
        translator.incoming(call(&format!("call-{index}"), &terminal));
        translator.incoming(update(
            "s",
            json!({
                "sessionUpdate": "terminal_update", "terminalId": terminal,
                "output": {"data": "b2s="},
            }),
        ));
    }
    assert_eq!(translator.tool_calls.len(), TOOL_CALLS_KEPT);
    assert_eq!(translator.terminals.len(), TERMINALS_KEPT);
    let (method, params) = translator.cancel_request("s", "dev").expect("cancelable");
    assert_eq!(method, "terminal/cancel");
    assert_eq!(params["terminalId"], "dev-terminal");
    let shown = parse(&translator.incoming(update(
        "s",
        json!({
            "sessionUpdate": "terminal_update", "terminalId": "dev-terminal",
            "output": {"data": "cmVhZHk="},
        }),
    )));
    assert_eq!(shown[0]["params"]["update"]["toolCallId"], "dev");

    // The agent takes it back once the command ends, and it goes with the others.
    translator.incoming(update(
        "s",
        json!({
            "sessionUpdate": "terminal_update", "terminalId": "dev-terminal",
            "capabilities": {"cancel": null},
        }),
    ));
    translator.incoming(call("last", "last-terminal"));
    assert_eq!(translator.cancel_request("s", "dev"), None);
    assert!(translator.tool_calls.iter().all(|call| call.id != "dev"));
}
