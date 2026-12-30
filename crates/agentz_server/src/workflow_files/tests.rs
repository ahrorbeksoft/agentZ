use std::io::Write as _;

use serde_json::json;

use super::*;

struct TestRun {
    home: tempfile::TempDir,
    folder: PathBuf,
}

impl TestRun {
    fn new() -> Self {
        let home = tempfile::tempdir().expect("temp dir");
        let folder = home
            .path()
            .join("projects/shop/session-1/subagents/workflows/wf_1");
        std::fs::create_dir_all(&folder).expect("make the folder");
        Self { home, folder }
    }

    fn write(&self, file: &str, text: &str) {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.folder.join(file))
            .expect("open");
        file.write_all(text.as_bytes()).expect("write");
    }

    fn say(&self, agent: &str, line: Value) {
        self.write(&format!("agent-{agent}.jsonl"), &format!("{line}\n"));
    }

    fn journal(&self, line: Value) {
        self.write("journal.jsonl", &format!("{line}\n"));
    }

    fn end(&self, progress: Value) {
        let folder = self.home.path().join("projects/shop/session-1/workflows");
        std::fs::create_dir_all(&folder).expect("make the folder");
        std::fs::write(
            folder.join("wf_1.json"),
            json!({"workflowProgress": progress}).to_string(),
        )
        .expect("write");
    }
}

/// The steps in words.
fn told(steps: &[Step]) -> Vec<String> {
    steps
        .iter()
        .map(|step| match step {
            Step::Started {
                agent,
                label,
                phase,
            } => format!("{agent} started: {label} in {phase}"),
            Step::Prompted { agent, prompt } => format!("{agent} asked: {prompt}"),
            Step::Ended { agent, end } => format!("{agent} ended: {end:?}"),
            Step::Updated { agent, update } => match update {
                acp::SessionUpdate::AgentMessageChunk(chunk) => match &chunk.content {
                    acp::ContentBlock::Text(text) => format!("{agent} said: {}", text.text),
                    other => format!("{agent} said: {other:?}"),
                },
                acp::SessionUpdate::ToolCall(call) => {
                    format!("{agent} calls {:?}: {}", call.kind, call.title)
                }
                acp::SessionUpdate::ToolCallUpdate(update) => {
                    format!("{agent} call {:?}", update.fields.status)
                }
                other => format!("{agent}: {other:?}"),
            },
        })
        .collect()
}

fn assistant(blocks: Value) -> Value {
    json!({"type": "assistant", "uuid": "u", "message": {"id": "m", "content": blocks}})
}

fn user(content: Value) -> Value {
    json!({"type": "user", "uuid": "u", "message": {"role": "user", "content": content}})
}

/// Lines as Claude Code 2.1.358 writes them.
#[test]
fn an_agent_is_followed_from_its_prompt_to_its_result() {
    let run = TestRun::new();
    let mut reader = RunReader::new(run.folder.clone());
    assert_eq!(reader.read(), (Vec::new(), false));

    run.journal(json!({"type": "launched", "inputSha256": "0"}));
    run.journal(
        json!({"type": "started", "key": "k1", "agentId": "a1", "label": "look:cart",
                        "phase": "Look"}),
    );
    run.say(
        "a1",
        user(json!(
            "[Workflow harness — computed task] The computed task text follows:\n  Read it.\n    Twice."
        )),
    );
    run.say(
        "a1",
        json!({"type": "user", "isMeta": true, "message": {"content": "<system-reminder>"}}),
    );
    run.say("a1", json!({"type": "attachment", "attachment": {}}));
    run.say(
        "a1",
        assistant(json!([{"type": "thinking", "thinking": ""},
                         {"type": "tool_use", "id": "t1", "name": "Bash",
                          "input": {"command": "ls"}}])),
    );
    let (steps, _) = reader.read();
    assert_eq!(told(&steps), ["a1 started: look:cart in Look"]);
    let (steps, _) = reader.read();
    assert_eq!(
        told(&steps),
        ["a1 asked: Read it.\n  Twice.", "a1 calls Execute: ls"]
    );

    // Its result comes in the journal before the end of its conversation is written.
    run.journal(json!({"type": "result", "key": "k1", "agentId": "a1", "result": "All fine."}));
    assert_eq!(told(&reader.read().0), Vec::<String>::new());
    run.say(
        "a1",
        user(
            json!([{"type": "tool_result", "tool_use_id": "t1", "content": "a.ts",
                     "is_error": true}]),
        ),
    );
    run.say(
        "a1",
        assistant(json!([{"type": "text", "text": "All fine."}])),
    );
    assert_eq!(
        told(&reader.read().0),
        [
            "a1 call Some(Failed)",
            "a1 said: All fine.",
            "a1 ended: Completed"
        ]
    );
}

#[test]
fn a_result_in_fields_is_told_in_words() {
    let run = TestRun::new();
    let mut reader = RunReader::new(run.folder.clone());
    let result = json!({"files_read": ["a.ts"], "summary": "Fine.", "is_safe": true, "open": []});
    run.journal(json!({"type": "started", "key": "k1", "agentId": "a1", "label": "look"}));
    reader.read();
    run.say(
        "a1",
        assistant(
            json!([{"type": "tool_use", "id": "t1", "name": "StructuredOutput",
                          "input": result}]),
        ),
    );
    run.say(
        "a1",
        user(json!([{"type": "tool_result", "tool_use_id": "t1", "content": "provided"}])),
    );
    run.journal(json!({"type": "result", "key": "k1", "agentId": "a1", "result": result}));
    reader.read();
    assert_eq!(
        told(&reader.read().0),
        [
            "a1 said: Fine.\n\nFiles read:\n\n- a.ts\n\nIs safe: yes\n\nOpen: none",
            "a1 ended: Completed"
        ]
    );
}

#[test]
fn agents_without_a_result_end_as_the_run_says() {
    let run = TestRun::new();
    let mut reader = RunReader::new(run.folder.clone());
    for (key, agent) in [("k1", "a1"), ("k1", "a2"), ("k2", "a3")] {
        run.journal(json!({"type": "started", "key": key, "agentId": agent, "label": agent}));
    }
    // The second is another try at what the first was for.
    assert_eq!(
        told(&reader.read().0),
        [
            "a1 started: a1 in ",
            "a1 ended: Failed",
            "a2 started: a2 in ",
            "a3 started: a3 in ",
        ]
    );
    run.end(json!([{"type": "workflow_agent", "agentId": "a2", "state": "error"}]));
    assert_eq!(reader.read(), (Vec::new(), false));
    let (steps, is_over) = reader.read();
    assert!(is_over);
    assert_eq!(told(&steps), ["a2 ended: Failed", "a3 ended: Cancelled"]);
}

#[test]
fn a_line_is_read_once_whole_and_one_too_long_is_left_out() {
    let run = TestRun::new();
    let mut tail = Tail::new(run.folder.join("lines.jsonl"));
    run.write("lines.jsonl", "{\"a\": 1}\n{\"a\":");
    assert_eq!(tail.lines().expect("read"), [json!({"a": 1})]);
    run.write("lines.jsonl", " 2}\n");
    assert_eq!(tail.lines().expect("read"), [json!({"a": 2})]);
    let long = "x".repeat(PART as usize + 10);
    run.write(
        "lines.jsonl",
        &format!("{{\"a\": \"{long}\"}}\n{{\"a\": 3}}\n"),
    );
    assert_eq!(tail.lines().expect("read"), Vec::<Value>::new());
    assert!(!tail.is_at_end);
    assert_eq!(tail.lines().expect("read"), [json!({"a": 3})]);
    assert!(tail.is_at_end);
}

#[test]
fn only_a_run_in_the_agents_home_is_read() {
    let home = Path::new("/data/accounts/claude/1");
    let run = "/data/accounts/claude/1/projects/shop/s/subagents/workflows/wf_1";
    assert_eq!(run_folder(Path::new(run), home), Some(PathBuf::from(run)));
    for elsewhere in [
        "/data/accounts/claude/2/projects/shop/s/subagents/workflows/wf_1",
        "/data/accounts/claude/1/projects/../../2/s/subagents/workflows/wf_1",
        "/data/accounts/claude/1/projects/shop/s/subagents/workflows/other",
        "/data/accounts/claude/1/projects/wf_1",
    ] {
        assert_eq!(run_folder(Path::new(elsewhere), home), None, "{elsewhere}");
    }
}
