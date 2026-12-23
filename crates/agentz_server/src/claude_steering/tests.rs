use std::time::{Duration, Instant};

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
        move || proxy(&python, &arguments, input, output)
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

/// A Claude Code that starts a tool call and reports its command as foreground work only after
/// a user message came, as it does some seconds into a command.
const LATE_REPORTING_CLI: &str = r#"
import json, sys
print(json.dumps({"type": "assistant", "parent_tool_use_id": None, "message": {
    "role": "assistant", "content": [{"type": "tool_use", "id": "call1", "name": "Bash"}]}}),
    flush=True)
for line in sys.stdin:
    message = json.loads(line)
    print(json.dumps({"type": "got", "message": message}), flush=True)
    if message.get("type") == "user":
        print(json.dumps({"type": "system", "subtype": "task_started", "task_id": "t1",
                          "tool_use_id": "call1", "is_backgrounded": False}), flush=True)
"#;

/// A message that comes before the running command is reported waits on its tool call, and
/// the command is moved to the background once it's reported.
#[test]
fn backgrounds_work_reported_after_a_message_came() {
    let python = python();
    let script = tempfile::NamedTempFile::new().expect("script");
    std::fs::write(script.path(), LATE_REPORTING_CLI).expect("writing the script");
    let (input, mut adapter) = std::io::pipe().expect("pipe");
    let output = Output::default();
    let proxied = std::thread::spawn({
        let output = output.clone();
        let arguments = vec![script.path().as_os_str().to_owned()];
        move || proxy(&python, &arguments, input, output)
    });
    output.wait_for(|messages| {
        messages
            .iter()
            .any(|message| message["type"] == "assistant")
    });

    let steer = json!({"type": "user", "priority": "next",
                       "message": {"role": "user", "content": "wyd?"}});
    writeln!(adapter, "{steer}").expect("writing");
    let messages = output.wait_for(|messages| got(messages).len() == 2);
    let received = got(&messages);
    assert_eq!(received[0], steer);
    assert_eq!(
        received[1]["request"],
        json!({"subtype": "background_tasks"})
    );

    drop(adapter);
    let code = proxied.join().expect("proxy thread").expect("proxy");
    assert_eq!(code, 0);
}

/// Once a step's tool calls return, its waiting message is taken in, and the next step's
/// command runs in the foreground.
#[test]
fn a_returned_tool_call_takes_its_message_in() {
    let mut state = State::default();
    note_work(&mut state, &tool_use("msg1", "call1"));
    assert!(
        message_arrived(&mut state).is_none(),
        "nothing reported yet"
    );
    note_work(&mut state, &tool_result("call1"));
    note_work(&mut state, &tool_use("msg2", "call2"));
    assert!(
        note_work(&mut state, &task_started("t2", "call2")).is_none(),
        "no message waits"
    );

    // A subagent's tool calls aren't the turn's step.
    let mut state = State::default();
    let subagent_call = json!({"type": "assistant", "parent_tool_use_id": "agent1",
        "message": {"content": [{"type": "tool_use", "id": "call2"}]}});
    note_work(&mut state, &subagent_call);
    assert!(state.running_tools.is_empty());
}

/// A message that comes while Claude writes waits behind the command it writes next, which
/// moves once it's reported; the step after that took the message in.
#[test]
fn moves_a_command_started_after_the_message_came() {
    let text = json!({"type": "assistant", "parent_tool_use_id": null, "message": {
        "id": "msg1", "content": [{"type": "text", "text": "Building it."}]}});
    // Whether some of what Claude writes has come by then or none of it.
    for written_before in [true, false] {
        let mut state = State::default();
        message_arrived(&mut state);
        if written_before {
            note_work(&mut state, &text);
        }
        assert!(message_arrived(&mut state).is_none(), "nothing runs yet");
        note_work(&mut state, &text);
        note_work(&mut state, &tool_use("msg1", "build"));
        let request = note_work(&mut state, &task_started("t1", "build"))
            .expect("the message waits on the command");
        assert!(request.contains("background_tasks"), "{request}");
        note_work(
            &mut state,
            &json!({"type": "system", "subtype": "task_updated", "task_id": "t1",
                    "patch": {"is_backgrounded": true}}),
        );
        note_work(&mut state, &tool_result("build"));
        note_work(&mut state, &tool_use("msg2", "test"));
        assert!(note_work(&mut state, &task_started("t2", "test")).is_none());
    }
}

/// The message that starts a turn waits on nothing: its commands run in the foreground.
#[test]
fn a_turns_first_message_moves_nothing() {
    let mut state = State::default();
    for turn in ["first", "second"] {
        assert!(message_arrived(&mut state).is_none());
        note_work(&mut state, &tool_use(turn, turn));
        assert!(
            note_work(&mut state, &task_started(turn, turn)).is_none(),
            "the {turn} turn"
        );
        note_work(&mut state, &json!({"type": "result", "subtype": "success"}));
    }
}

/// Commands of a batch that run at once wait on nothing in it, so a message moves them all.
#[test]
fn moves_commands_that_run_side_by_side() {
    let mut state = State::default();
    note_work(&mut state, &tool_use("msg1", "first"));
    note_work(&mut state, &tool_use("msg1", "second"));
    note_work(&mut state, &task_started("t1", "first"));
    note_work(&mut state, &task_started("t2", "second"));
    assert!(message_arrived(&mut state).is_some());

    // One that comes before the second is reported goes once it is.
    let mut state = State::default();
    note_work(&mut state, &tool_use("msg1", "first"));
    note_work(&mut state, &tool_use("msg1", "second"));
    note_work(&mut state, &task_started("t1", "first"));
    assert!(message_arrived(&mut state).is_none());
    assert!(note_work(&mut state, &task_started("t2", "second")).is_some());
}

/// Other lines and messages to an idle turn pass as they are.
#[test]
fn passes_everything_else_unchanged() {
    let mut state = State::default();
    note_work(
        &mut state,
        &json!({"type": "system", "subtype": "task_started", "task_id": "t1",
                "is_backgrounded": true}),
    );
    assert!(state.foreground.is_empty(), "already in the background");
    note_work(
        &mut state,
        &json!({"type": "system", "subtype": "task_started", "task_id": "t2",
                "is_backgrounded": false}),
    );
    note_work(
        &mut state,
        &json!({"type": "system", "subtype": "task_notification", "task_id": "t2",
                "status": "completed"}),
    );
    assert!(state.foreground.is_empty(), "it ended");
    note_work(
        &mut state,
        &json!({"type": "system", "subtype": "task_started", "task_id": "t3",
                "is_backgrounded": false}),
    );
    note_work(&mut state, &json!({"type": "result", "subtype": "success"}));
    assert!(state.foreground.is_empty(), "the turn ended");
    assert!(message_arrived(&mut state).is_none());
    assert!(!is_user_message(b"not json\n"));
    assert!(!is_user_message(br#"{"type":"control_request"}"#));
}

/// The main conversation's call `id`, sent as Claude Code sends each block of assistant
/// message `batch`.
fn tool_use(batch: &str, id: &str) -> Value {
    json!({"type": "assistant", "parent_tool_use_id": null, "message": {
        "id": batch, "content": [{"type": "tool_use", "id": id}]}})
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

/// A command that a later call in its batch waits on, such as a read of the file it writes,
/// stays in the foreground when a message comes: Claude Code would start the read as soon as
/// the command moved. Once the later call returns, the command is moved.
#[test]
fn keeps_work_a_later_call_in_its_batch_waits_on() {
    let mut state = State::default();
    note_work(&mut state, &tool_use("msg1", "write"));
    note_work(&mut state, &tool_use("msg1", "read"));
    let started = json!({"type": "system", "subtype": "task_started", "task_id": "t1",
                         "tool_use_id": "write", "is_backgrounded": false});
    assert!(note_work(&mut state, &started).is_none());
    assert!(
        message_arrived(&mut state).is_none(),
        "the read waits on the command"
    );

    let read_returned = json!({"type": "user", "parent_tool_use_id": null, "message": {
        "content": [{"type": "tool_result", "tool_use_id": "read"}]}});
    let request = note_work(&mut state, &read_returned).expect("the command moves now");
    assert!(request.contains("background_tasks"), "{request}");

    // A batch's last call, or a call alone in its batch, moves at once.
    let mut state = State::default();
    note_work(&mut state, &tool_use("msg1", "read"));
    note_work(&mut state, &tool_use("msg1", "write"));
    note_work(&mut state, &tool_use("msg2", "other"));
    let started = json!({"type": "system", "subtype": "task_started", "task_id": "t1",
                         "tool_use_id": "write", "is_backgrounded": false});
    note_work(&mut state, &started);
    assert!(message_arrived(&mut state).is_some());
}

/// A message held behind a batch moves the batch's next foreground command once it's
/// reported, unless a call after that one waits on it too.
#[test]
fn moves_a_batchs_next_command_for_a_held_message() {
    let mut state = State::default();
    for id in ["first", "second", "read"] {
        note_work(&mut state, &tool_use("msg1", id));
    }
    let first = json!({"type": "system", "subtype": "task_started", "task_id": "t1",
                       "tool_use_id": "first", "is_backgrounded": false});
    note_work(&mut state, &first);
    assert!(message_arrived(&mut state).is_none());
    note_work(
        &mut state,
        &json!({"type": "system", "subtype": "task_notification", "task_id": "t1"}),
    );
    let returned = json!({"type": "user", "parent_tool_use_id": null, "message": {
        "content": [{"type": "tool_result", "tool_use_id": "first"}]}});
    assert!(note_work(&mut state, &returned).is_none());
    let second = json!({"type": "system", "subtype": "task_started", "task_id": "t2",
                        "tool_use_id": "second", "is_backgrounded": false});
    assert!(
        note_work(&mut state, &second).is_none(),
        "the read waits on the second command too"
    );
}
