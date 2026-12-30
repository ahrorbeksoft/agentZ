use serde_json::json;

use super::*;

/// A Claude Code that starts a command in the foreground, echoes what it reads, and moves the
/// command to the background when asked, answering the request.
const FAKE_CLI: &str = r#"
import json, sys
print(json.dumps({"type": "system", "subtype": "task_started", "task_id": "t1",
                  "task_type": "local_bash", "is_backgrounded": False}), flush=True)
for line in sys.stdin:
    message = json.loads(line)
    print(json.dumps({"type": "got", "message": message}), flush=True)
    if message.get("type") == "control_request":
        print(json.dumps({"type": "control_response", "response": {
            "subtype": "success", "request_id": message["request_id"],
            "response": {"backgrounded": True}}}), flush=True)
        print(json.dumps({"type": "system", "subtype": "task_updated", "task_id": "t1",
                          "patch": {"is_backgrounded": True}}), flush=True)
"#;

#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if let Ok(mut output) = self.0.lock() {
            output.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Output {
    fn messages(&self) -> Vec<Value> {
        let output = self
            .0
            .lock()
            .map(|output| output.clone())
            .unwrap_or_default();
        output
            .split(|byte| *byte == b'\n')
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect()
    }

    fn wait_for(&self, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let messages = self.messages();
            if done(&messages) {
                return messages;
            }
            assert!(Instant::now() < deadline, "timed out: {messages:#?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn python() -> OsString {
    if cfg!(windows) {
        OsString::from("python")
    } else {
        OsString::from("python3")
    }
}

fn got(messages: &[Value]) -> Vec<Value> {
    messages
        .iter()
        .filter(|message| message["type"] == "got")
        .map(|message| message["message"].clone())
        .collect()
}

/// A user message that reaches a turn whose command runs in the foreground is followed by
/// Claude Code's Ctrl-B, once; the adapter sees neither the request's answer nor a change to
/// what it sent.
#[test]
fn backgrounds_foreground_work_when_a_message_arrives() {
    let python = python();
    let script = tempfile::NamedTempFile::new().expect("script");
    std::fs::write(script.path(), FAKE_CLI).expect("writing the script");
    let (input, mut adapter) = std::io::pipe().expect("pipe");
    let output = Output::default();
    let proxied = std::thread::spawn({
        let output = output.clone();
        let arguments = vec![script.path().as_os_str().to_owned()];
        move || proxy(&python, &arguments, input, output, HOLD_LIMIT)
    });
    output.wait_for(|messages| {
        messages
            .iter()
            .any(|message| message["subtype"] == "task_started")
    });

    let steer = json!({"type": "user", "priority": "next",
                       "message": {"role": "user", "content": "use tabs"}});
    writeln!(adapter, "{steer}").expect("writing");
    let messages = output.wait_for(|messages| got(messages).len() == 2);
    let received = got(&messages);
    assert_eq!(received[0], steer, "the message goes on unchanged");
    assert_eq!(
        received[1]["request"],
        json!({"subtype": "background_tasks"})
    );
    assert!(
        !messages
            .iter()
            .any(|message| message["type"] == "control_response"),
        "the answer is the proxy's: {messages:#?}"
    );

    // Nothing runs in the foreground now, so the next message goes alone.
    let next = json!({"type": "user", "message": {"role": "user", "content": "thanks"}});
    writeln!(adapter, "{next}").expect("writing");
    output.wait_for(|messages| got(messages).len() == 3);
    std::thread::sleep(Duration::from_millis(200));
    let received = got(&output.messages());
    assert_eq!(received.len(), 3, "{received:#?}");
    assert_eq!(received[2], next);

    drop(adapter);
    let code = proxied.join().expect("proxy thread").expect("proxy");
    assert_eq!(code, 0);
}

/// A Claude Code that runs a command it can move only from the third time it's asked, as it does
/// one it hasn't registered as work of its own yet.
const REFUSING_CLI: &str = r#"
import json, sys
print(json.dumps({"type": "assistant", "parent_tool_use_id": None, "message": {
    "id": "msg1", "role": "assistant",
    "content": [{"type": "tool_use", "id": "call1", "name": "Bash"}]}}), flush=True)
asked = 0
for line in sys.stdin:
    message = json.loads(line)
    print(json.dumps({"type": "got", "message": message}), flush=True)
    if message.get("type") == "control_request":
        asked += 1
        print(json.dumps({"type": "control_response", "response": {
            "subtype": "success", "request_id": message["request_id"],
            "response": {"backgrounded": asked >= 3}}}), flush=True)
"#;

/// A command is asked for as soon as a message comes, by its call, and again each second until
/// Claude Code moves it; the adapter sees none of the answers.
#[test]
fn asks_again_until_the_command_moves() {
    let python = python();
    let script = tempfile::NamedTempFile::new().expect("script");
    std::fs::write(script.path(), REFUSING_CLI).expect("writing the script");
    let (input, mut adapter) = std::io::pipe().expect("pipe");
    let output = Output::default();
    let proxied = std::thread::spawn({
        let output = output.clone();
        let arguments = vec![script.path().as_os_str().to_owned()];
        move || proxy(&python, &arguments, input, output, HOLD_LIMIT)
    });
    output.wait_for(|messages| {
        messages
            .iter()
            .any(|message| message["type"] == "assistant")
    });

    let steer = user_message_json("m1", "wyd?");
    writeln!(adapter, "{steer}").expect("writing");
    let messages = output.wait_for(|messages| got(messages).len() == 4);
    let received = got(&messages);
    assert_eq!(received[0], steer, "the message goes first");
    for request in &received[1..] {
        assert_eq!(
            request["request"],
            json!({"subtype": "background_tasks", "tool_use_id": "call1"})
        );
    }
    std::thread::sleep(RETRY_INTERVAL + Duration::from_millis(300));
    let messages = output.messages();
    assert_eq!(got(&messages).len(), 4, "moved, it isn't asked for again");
    assert!(
        !messages
            .iter()
            .any(|message| message["type"] == "control_response"),
        "the answers are the proxy's: {messages:#?}"
    );

    drop(adapter);
    let code = proxied.join().expect("proxy thread").expect("proxy");
    assert_eq!(code, 0);
}

/// A Claude Code that runs two commands of one message, one after the other, and starts the
/// second once the first moved or ended, as it does.
const BATCH_CLI: &str = r#"
import json, sys
def say(message):
    print(json.dumps(message), flush=True)
def call(id):
    say({"type": "assistant", "parent_tool_use_id": None, "message": {
        "id": "msg1", "role": "assistant",
        "content": [{"type": "tool_use", "id": id, "name": "Bash"}]}})
call("suite")
call("lint")
running = ["suite", "lint"]
for line in sys.stdin:
    message = json.loads(line)
    say({"type": "got", "message": message})
    if message.get("type") == "control_request":
        moves = running[:1] == [message["request"].get("tool_use_id")]
        say({"type": "control_response", "response": {
            "subtype": "success", "request_id": message["request_id"],
            "response": {"backgrounded": moves}}})
        if moves:
            say({"type": "user", "parent_tool_use_id": None, "message": {"content": [
                {"type": "tool_result", "tool_use_id": running.pop(0)}]}})
"#;

/// The user's message that waited four minutes: commands sent together run one after another,
/// so the slow first one was kept for the next. Past the limit both move, and the message is in.
#[test]
fn a_message_waits_only_so_long_for_a_batch() {
    let python = python();
    let script = tempfile::NamedTempFile::new().expect("script");
    std::fs::write(script.path(), BATCH_CLI).expect("writing the script");
    let (input, mut adapter) = std::io::pipe().expect("pipe");
    let output = Output::default();
    let limit = Duration::from_secs(2);
    let proxied = std::thread::spawn({
        let output = output.clone();
        let arguments = vec![script.path().as_os_str().to_owned()];
        move || proxy(&python, &arguments, input, output, limit)
    });
    let returned = |messages: &[Value]| -> Vec<Value> {
        messages
            .iter()
            .filter(|message| message["type"] == "user")
            .map(|message| message["message"]["content"][0]["tool_use_id"].clone())
            .collect()
    };
    let is_call = |message: &&Value| message["type"] == "assistant";
    output.wait_for(|messages| messages.iter().filter(is_call).count() == 2);

    let sent = Instant::now();
    writeln!(adapter, "{}", user_message_json("m1", "wyd?")).expect("writing");
    let messages = output.wait_for(|messages| !returned(messages).is_empty());
    assert!(sent.elapsed() >= limit, "{messages:#?}");
    let messages = output.wait_for(|messages| returned(messages).len() == 2);
    assert_eq!(returned(&messages), ["suite", "lint"]);

    drop(adapter);
    let code = proxied.join().expect("proxy thread").expect("proxy");
    assert_eq!(code, 0);
}

/// A message as the adapter sends one into a turn.
fn user_message_json(id: &str, text: &str) -> Value {
    json!({"type": "user", "uuid": id, "priority": "next",
           "message": {"role": "user", "content": [{"type": "text", "text": text}]}})
}

/// The main conversation's call `id`, sent as Claude Code sends each block of assistant
/// message `batch`.
fn tool_use(batch: &str, id: &str, name: &str) -> Value {
    json!({"type": "assistant", "parent_tool_use_id": null, "message": {
        "id": batch, "content": [{"type": "tool_use", "id": id, "name": name}]}})
}

/// The main conversation's call `id` returning.
fn tool_result(id: &str) -> Value {
    json!({"type": "user", "parent_tool_use_id": null, "message": {
        "content": [{"type": "tool_result", "tool_use_id": id}]}})
}

/// Claude Code reporting the call `tool`'s command as foreground work.
fn task_started(task: &str, tool: &str) -> Value {
    json!({"type": "system", "subtype": "task_started", "task_id": task,
           "tool_use_id": tool, "is_backgrounded": false})
}

/// Claude Code saying what became of the message `id`.
fn lifecycle(id: &str, state: &str) -> Value {
    json!({"type": "command_lifecycle", "command_uuid": id, "state": state})
}

/// Claude starting to write the assistant message `id`, or, without one, ending it.
fn writing(id: Option<&str>) -> Value {
    let event = match id {
        Some(id) => json!({"type": "message_start", "message": {"id": id}}),
        None => json!({"type": "message_stop"}),
    };
    json!({"type": "stream_event", "parent_tool_use_id": null, "event": event})
}

/// The calls the requests ask to have moved.
fn calls(requests: Option<String>) -> Vec<String> {
    requests
        .unwrap_or_default()
        .lines()
        .map(|line| {
            let request: Value = serde_json::from_str(line).expect("a request a line");
            request["request"]["tool_use_id"]
                .as_str()
                .expect("a call")
                .to_string()
        })
        .collect()
}

impl Turn {
    /// The message `id` comes and reaches Claude Code: the calls it has moved.
    fn message_comes(&mut self, id: &str) -> Vec<String> {
        self.message_arrives(&mut user_message_json(id, "use tabs"));
        calls(self.message_sent())
    }

    fn follows(&mut self, message: Value) -> Vec<String> {
        calls(self.follow(&message))
    }
}

/// The user's stuck messages: Claude loaded tools in the message it ran a build from, so the
/// call waited on the build, the build stayed for the call, and the message waited on both.
#[test]
fn loading_tools_behind_a_command_doesnt_keep_it() {
    let mut turn = Turn::default();
    turn.follows(tool_use("msg1", "build", "Bash"));
    turn.follows(tool_use("msg1", "load", "ToolSearch"));
    assert_eq!(turn.message_comes("m1"), ["build", "load"]);

    // A read of what the command writes does keep it: Claude Code would start the read as soon
    // as the command moved.
    let mut turn = Turn::default();
    turn.follows(tool_use("msg1", "write", "Bash"));
    turn.follows(tool_use("msg1", "read", "Read"));
    assert_eq!(turn.message_comes("m1"), ["read"]);
    assert!(turn.follows(task_started("t1", "write")).is_empty());
    assert_eq!(turn.follows(tool_result("read")), ["write"]);
}

/// A later call of a batch that already runs waits on nothing, whatever Claude Code said of it.
#[test]
fn calls_that_run_side_by_side_keep_nothing() {
    for started in [
        task_started("t2", "second"),
        json!({"type": "tool_progress", "tool_use_id": "second", "parent_tool_use_id": null}),
        json!({"type": "tool_progress", "tool_use_id": "second-heartbeat-1",
               "parent_tool_use_id": "second"}),
        json!({"type": "control_request", "request_id": "r1", "request": {
            "subtype": "can_use_tool", "tool_name": "mcp__x__y", "tool_use_id": "second"}}),
        json!({"type": "control_request", "request_id": "r1", "request": {
            "subtype": "hook_callback", "callback_id": "hook_0", "tool_use_id": "second"}}),
    ] {
        let mut turn = Turn::default();
        turn.follows(tool_use("msg1", "first", "Bash"));
        turn.follows(tool_use("msg1", "second", "mcp__x__y"));
        assert_eq!(turn.message_comes("m1"), ["second"]);
        assert_eq!(turn.follows(started.clone()), ["first"], "{started}");
    }
}

/// While Claude writes on, a call that needs the command may come yet.
#[test]
fn keeps_a_command_until_its_message_is_written() {
    let mut turn = Turn::default();
    turn.follows(writing(Some("msg1")));
    turn.follows(tool_use("msg1", "write", "Bash"));
    assert!(turn.message_comes("m1").is_empty());
    assert!(turn.follows(task_started("t1", "write")).is_empty());
    // However long the message waited: nothing is taken in before then.
    assert!(calls(turn.stop_holding(Instant::now())).is_empty());
    assert_eq!(turn.follows(writing(None)), ["write"]);

    // One that broke off isn't waited for: its end never comes.
    let mut turn = Turn::default();
    turn.follows(lifecycle("start", "started"));
    turn.follows(writing(Some("msg1")));
    turn.follows(tool_use("msg1", "write", "Bash"));
    assert!(turn.message_comes("m1").is_empty());
    assert_eq!(
        turn.follows(tool_use("msg2", "again", "Bash")),
        ["write", "again"]
    );
}

/// A message that comes while Claude writes waits behind the command it writes next, which
/// moves; the step after that took the message in.
#[test]
fn moves_a_command_started_after_the_message_came() {
    let text = json!({"type": "assistant", "parent_tool_use_id": null, "message": {
        "id": "msg1", "content": [{"type": "text", "text": "Building it."}]}});
    // Whether some of what Claude writes has come by then or none of it.
    for written_before in [true, false] {
        let mut turn = Turn::default();
        turn.message_comes("start");
        if written_before {
            turn.follows(text.clone());
        }
        assert!(turn.message_comes("m1").is_empty(), "nothing runs yet");
        turn.follows(text.clone());
        assert_eq!(turn.follows(tool_use("msg1", "build", "Bash")), ["build"]);
        turn.follows(tool_result("build"));
        assert!(turn.follows(tool_use("msg2", "test", "Bash")).is_empty());
        assert!(turn.follows(task_started("t2", "test")).is_empty());
    }
}

/// Where Claude Code says when it takes a message in, that's what ends its wait: one that came
/// as the step's results had just gone to Claude waits on the next step too.
#[test]
fn a_message_waits_until_claude_code_says_it_took_it_in() {
    let mut turn = Turn::default();
    turn.message_comes("start");
    turn.follows(lifecycle("start", "started"));
    turn.follows(tool_use("msg1", "edit", "Edit"));
    turn.message_comes("m1");
    turn.follows(lifecycle("m1", "queued"));
    turn.follows(tool_result("edit"));
    assert_eq!(turn.follows(tool_use("msg2", "build", "Bash")), ["build"]);
    turn.follows(tool_result("build"));
    turn.follows(lifecycle("m1", "started"));
    assert!(turn.follows(tool_use("msg3", "test", "Bash")).is_empty());

    // Claude Code keeps one for another reason past that: moving more commands is no help.
    turn.message_comes("m2");
    assert_eq!(turn.follows(tool_use("msg4", "lint", "Bash")), ["lint"]);
    assert!(turn.follows(tool_use("msg5", "docs", "Bash")).is_empty());
}

/// A message sent as a turn ends, or into one Claude Code began by itself before it said
/// anything, still has the commands that turn runs moved.
#[test]
fn a_message_waits_on_a_turn_that_starts_unseen() {
    let mut turn = Turn::default();
    turn.message_comes("start");
    turn.follows(lifecycle("start", "started"));
    turn.follows(json!({"type": "result", "subtype": "success"}));
    // Claude Code goes on with a background command's result, which only it knows yet.
    turn.message_comes("m1");
    assert_eq!(turn.follows(tool_use("msg1", "build", "Bash")), ["build"]);
    turn.follows(tool_result("build"));
    turn.follows(lifecycle("m1", "started"));

    // Of two sent as the turn ends, the first starts the next turn and the second waits in it.
    turn.message_comes("m2");
    turn.message_comes("m3");
    turn.follows(json!({"type": "result", "subtype": "success"}));
    turn.follows(lifecycle("m2", "started"));
    assert_eq!(turn.follows(tool_use("msg2", "test", "Bash")), ["test"]);

    // Withdrawn, it waits no more.
    turn.follows(lifecycle("m3", "cancelled"));
    assert!(turn.follows(tool_use("msg2", "lint", "Bash")).is_empty());
}

/// The message that starts a turn waits on nothing: its commands run in the foreground.
#[test]
fn a_turns_first_message_moves_nothing() {
    let mut turn = Turn::default();
    for id in ["first", "second"] {
        assert!(turn.message_comes(id).is_empty());
        assert!(turn.follows(tool_use(id, id, "Bash")).is_empty());
        assert!(
            turn.follows(task_started(id, id)).is_empty(),
            "the {id} turn"
        );
        turn.follows(json!({"type": "result", "subtype": "success"}));
    }
}

/// A subagent's commands are its own: moving one would only leave the subagent without it.
#[test]
fn leaves_a_subagents_commands_alone() {
    let mut turn = Turn::default();
    turn.follows(tool_use("msg1", "agent", "Agent"));
    turn.follows(
        json!({"type": "assistant", "parent_tool_use_id": "agent", "message": {
            "id": "sub1", "content": [{"type": "tool_use", "id": "inner", "name": "Bash"}]}}),
    );
    assert_eq!(turn.message_comes("m1"), ["agent"]);
    assert!(turn.follows(task_started("t1", "inner")).is_empty());
}

/// Claude Code is asked only so often for a call it can't move, such as an MCP server's, and
/// anew once it reports the call as work it can or another message comes.
#[test]
fn stops_asking_for_a_call_that_never_moves() {
    let mut turn = Turn::default();
    turn.follows(tool_use("msg1", "call", "Bash"));
    let mut asked = turn.message_comes("m1");
    let mut request = 0;
    let mut ask_until_it_stops = |turn: &mut Turn, mut asked: Vec<String>| {
        let mut times = 0;
        while !asked.is_empty() {
            assert_eq!(asked, ["call"]);
            times += 1;
            request += 1;
            let answer = json!({"type": "control_response", "response": {
                "subtype": "success", "request_id": format!("agentz-background-{request}"),
                "response": {"backgrounded": false}}});
            let answer = turn.answered(&answer);
            assert_ne!(answer, Answer::NotOurs);
            asked = calls(turn.ask_again());
            assert_eq!(asked.is_empty(), answer == Answer::Settled);
        }
        times
    };
    assert_eq!(ask_until_it_stops(&mut turn, asked), 15);
    asked = turn.follows(task_started("t1", "call"));
    assert_eq!(ask_until_it_stops(&mut turn, asked), 15);
    asked = turn.message_comes("m2");
    assert_eq!(ask_until_it_stops(&mut turn, asked), 15);
}

/// A message held behind a batch moves the batch's next command as the first ends.
#[test]
fn moves_a_batchs_next_command_for_a_held_message() {
    let mut turn = Turn::default();
    for id in ["first", "second", "third"] {
        turn.follows(tool_use("msg1", id, "Bash"));
    }
    assert_eq!(turn.message_comes("m1"), ["third"], "it's last");
    assert!(
        turn.follows(tool_result("first")).is_empty(),
        "the third waits on the second"
    );
    assert_eq!(turn.follows(tool_result("third")), ["second"]);
}

/// A message that waited long enough no longer waits for its batch, and one that came since does
/// until its own time is up.
#[test]
fn a_batch_holds_each_message_only_so_long() {
    let mut turn = Turn::default();
    turn.follows(tool_use("msg1", "suite", "Bash"));
    turn.follows(tool_use("msg1", "lint", "Bash"));
    let before = Instant::now();
    assert_eq!(turn.message_comes("m1"), ["lint"]);
    assert!(calls(turn.stop_holding(before)).is_empty(), "it came later");
    assert_eq!(calls(turn.stop_holding(Instant::now())), ["suite"]);

    // Taken in, it moves nothing for the next.
    turn.follows(lifecycle("m1", "started"));
    turn.follows(tool_result("suite"));
    turn.follows(tool_result("lint"));
    turn.follows(tool_use("msg2", "build", "Bash"));
    turn.follows(tool_use("msg2", "run", "Bash"));
    assert_eq!(turn.message_comes("m2"), ["run"]);
}

/// What Claude Code would keep a message for until the turn ends: its priority while a request
/// is open, and a path it takes for a command. A command it keeps anyway moves nothing.
#[test]
fn a_message_claude_code_would_keep_goes_into_the_turn() {
    let mut turn = Turn::default();
    turn.follows(tool_use("msg1", "build", "Bash"));

    let mut later = user_message_json("m1", "use tabs");
    later["priority"] = json!("later");
    assert!(turn.message_arrives(&mut later));
    assert_eq!(later, user_message_json("m1", "use tabs"));

    let mut path = user_message_json("m2", "/etc/hosts is wrong");
    assert!(turn.message_arrives(&mut path));
    assert_eq!(path["client_composed"], true);

    let mut plain = user_message_json("m3", "see /etc/hosts");
    assert!(!turn.message_arrives(&mut plain));
    assert_eq!(plain, user_message_json("m3", "see /etc/hosts"));

    let mut turn = Turn::default();
    turn.follows(tool_use("msg1", "build", "Bash"));
    let mut command = user_message_json("m1", "/compact keep the plan");
    assert!(!turn.message_arrives(&mut command));
    assert!(calls(turn.message_sent()).is_empty());

    // Starting a turn, a path's message goes as the adapter sent it.
    let mut turn = Turn::default();
    assert!(!turn.message_arrives(&mut user_message_json("m1", "/etc/hosts is wrong")));
}

/// On Windows the CLI beside the adapter is `claude.exe`, and one named by npm's `claude.cmd`,
/// which can't be started as a program, is the `claude.exe` behind it. Missed, Claude Code runs
/// without the proxy.
#[test]
fn finds_claude_code_as_the_adapter_does_on_windows() {
    let folder = tempfile::tempdir().expect("folder");
    let folder = folder.path();
    let write = |path: &str, contents: &str| {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        std::fs::write(&path, contents).expect("a file");
        path
    };
    let command = |named: Option<&Path>| AgentCommand {
        path: folder.join("adapter/claude-agent-acp.exe"),
        args: Vec::new(),
        env: named
            .map(|named| (EXECUTABLE_VARIABLE.to_string(), named.display().to_string()))
            .into_iter()
            .collect(),
        env_remove: Vec::new(),
    };
    assert_eq!(real_cli(&command(None), true), None);
    let beside = write("adapter/claude.exe", "MZ");
    assert_eq!(real_cli(&command(None), true), Some(beside));
    assert_eq!(real_cli(&command(None), false), None);

    let shim = write("npm/claude.cmd", "@echo off");
    assert_eq!(real_cli(&command(Some(&shim)), true), None);
    let behind = "npm/node_modules/@anthropic-ai/claude-code/bin/claude.exe";
    write(behind, "Claude Code's install step was skipped");
    assert_eq!(real_cli(&command(Some(&shim)), true), None);
    let behind = write(behind, "MZ");
    assert_eq!(real_cli(&command(Some(&shim)), true), Some(behind));

    // Another batch file may choose another CLI, so the adapter refuses it itself.
    let wrapper = write("npm/work-claude.bat", "@echo off");
    assert_eq!(real_cli(&command(Some(&wrapper)), true), None);
}
