use std::os::unix::net::UnixStream;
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
    let python = OsString::from("python3");
    let script = tempfile::NamedTempFile::new().expect("script");
    std::fs::write(script.path(), FAKE_CLI).expect("writing the script");
    let (mut adapter, input) = UnixStream::pair().expect("pipe");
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
    let state = Mutex::new(state);
    assert!(background_request(&state).is_none());
    assert!(!is_user_message(b"not json\n"));
    assert!(!is_user_message(br#"{"type":"control_request"}"#));
}
