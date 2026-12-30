//! Step 1: agentZ's own tools got names of one pattern, `agentz_<thing>_<action>`, and a
//! subthread's id is `threadId` as any thread's. Kept conversations and the activity log name
//! them the new way, so their rows read as they did.

use std::path::Path;
use std::sync::LazyLock;

use agentz_protocol::thread::Entry;
use anyhow::{Context as _, Result};
use regex::Regex;
use serde_json::Value;

const NAMES: [(&str, &str); 20] = [
    ("orchestrator_capabilities", "agentz_agent_capabilities"),
    ("create_threads", "agentz_thread_launch_many"),
    ("delegate_tasks", "agentz_subthread_start_many"),
    ("delegate_task", "agentz_subthread_start"),
    ("task_status", "agentz_subthread_status"),
    ("task_send", "agentz_subthread_send"),
    ("task_cancel", "agentz_subthread_cancel"),
    ("request_secret", "agentz_secret_request"),
    ("agentz_usage", "agentz_usage_limits"),
    ("agentz_pending_request", "agentz_thread_questions"),
    ("agentz_clean_up_now", "agentz_storage_clean_up"),
    (
        "agentz_clean_build_output",
        "agentz_storage_clean_build_output",
    ),
    ("agentz_cleanup_rules", "agentz_storage_cleanup_rules"),
    ("agentz_shared_use", "agentz_settings_use_shared"),
    (
        "agentz_title_generation_set",
        "agentz_settings_title_generation",
    ),
    ("agentz_model_price", "agentz_usage_model_price"),
    ("agentz_terminal_shell", "agentz_settings_terminal_shell"),
    ("agentz_registry_refresh", "agentz_agent_registry_refresh"),
    ("agentz_custom_agent_save", "agentz_agent_custom_save"),
    ("agentz_custom_agent_remove", "agentz_agent_custom_remove"),
];

/// The keys an agent's report names the tool under.
const NAMED_BY: [&str; 4] = ["tool", "name", "toolName", "tool_name"];

fn renamed(name: &str) -> Option<&'static str> {
    NAMES
        .iter()
        .find(|(former, _)| *former == name)
        .map(|(_, current)| *current)
}

/// A call's title with its tool's new name: the name alone, or behind the server's however the
/// agent joins them ("mcp__agentz__task_send", "agentz: task_send", "Run
/// mcp_agentz_task_send?"). Other words, a command that mentions one say, stay.
fn renamed_title(title: &str) -> Option<String> {
    static BEHIND_SERVER: LazyLock<Regex> = LazyLock::new(|| {
        let mut names: Vec<&str> = NAMES.iter().map(|(former, _)| *former).collect();
        names.sort_by_key(|name| std::cmp::Reverse(name.len()));
        let names = names.join("|");
        Regex::new(&format!(r"(?i)(agentz[_./:\- ]{{1,3}})({names})\b")).expect("a fixed regex")
    });
    if let Some(current) = renamed(title.trim()) {
        return Some(current.to_string());
    }
    let found = BEHIND_SERVER.captures(title)?;
    let name = found.get(2)?;
    let current = renamed(name.as_str())?;
    Some(format!(
        "{}{current}{}",
        &title[..name.start()],
        &title[name.end()..]
    ))
}

/// Renames the tool where a call's input names it, at any depth. Whether it did.
fn rename_in_input(value: &mut Value) -> bool {
    match value {
        Value::Object(fields) => {
            let mut changed = false;
            for (key, value) in fields.iter_mut() {
                let current = match value {
                    Value::String(name) if NAMED_BY.contains(&key.as_str()) => renamed(name),
                    _ => None,
                };
                match current {
                    Some(current) => {
                        *value = Value::String(current.to_string());
                        changed = true;
                    }
                    None => changed |= rename_in_input(value),
                }
            }
            changed
        }
        Value::Array(items) => items
            .iter_mut()
            .fold(false, |changed, item| rename_in_input(item) | changed),
        _ => false,
    }
}

/// One tool call's title, input and output, if it's one of the renamed tools'.
fn rename_call(title: &mut String, input: Option<&mut String>, output: &mut [String]) -> bool {
    let new_title = renamed_title(title);
    let mut is_renamed = new_title.is_some();
    if let Some(new_title) = new_title {
        *title = new_title;
    }
    if let Some(input) = input {
        // Kept as it's shown, in a fence.
        let (before, json, after) = match input.trim().strip_prefix("```") {
            Some(fenced) => match (fenced.split_once('\n'), fenced.rfind("\n```")) {
                (Some((language, body)), Some(end)) if end > language.len() => (
                    format!("```{language}\n"),
                    body[..end - language.len() - 1].to_string(),
                    "\n```",
                ),
                _ => (String::new(), String::new(), ""),
            },
            None => (String::new(), input.clone(), ""),
        };
        let mut value = serde_json::from_str::<Value>(&json).unwrap_or_default();
        if rename_in_input(&mut value) {
            *input = format!("{before}{value}{after}");
            is_renamed = true;
        }
        if is_renamed {
            *input = input.replace("\"taskId\"", "\"threadId\"");
        }
    }
    if is_renamed {
        for text in output {
            *text = text.replace("\"taskId\"", "\"threadId\"");
        }
    }
    is_renamed
}

/// The conversation of a thread that a server from before hands over while it runs.
pub(crate) fn in_entries(entries: &mut [Entry]) {
    for entry in entries {
        if let Entry::ToolCall(call) = entry {
            rename_call(&mut call.title, call.raw_input.as_mut(), &mut call.text);
        }
    }
}

/// Renames in every tool call of a kept conversation. Whether any was.
fn in_transcript(transcript: &mut Value) -> bool {
    let Some(entries) = transcript.get_mut("entries").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for call in entries
        .iter_mut()
        .filter_map(|entry| entry.get_mut("ToolCall"))
    {
        let text = |value: Option<&Value>| value.and_then(Value::as_str).map(String::from);
        let Some(mut title) = text(call.get("title")) else {
            continue;
        };
        let mut input = text(call.get("raw_input"));
        let mut output: Vec<String> = call
            .get("text")
            .and_then(Value::as_array)
            .map(|texts| texts.iter().filter_map(|it| text(Some(it))).collect())
            .unwrap_or_default();
        if !rename_call(&mut title, input.as_mut(), &mut output) {
            continue;
        }
        changed = true;
        call["title"] = title.into();
        if let Some(input) = input {
            call["raw_input"] = input.into();
        }
        if call.get("text").is_some() {
            call["text"] = output.into();
        }
    }
    changed
}

pub(super) fn run(data_dir: &Path) -> Result<()> {
    let folder = data_dir.join("transcripts");
    let files = match std::fs::read_dir(&folder) {
        Ok(files) => files,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return in_activity(&data_dir.join("activity.jsonl"));
        }
        Err(error) => return Err(error).context("reading the kept conversations"),
    };
    for file in files {
        let path = file.context("reading the kept conversations")?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        if !NAMES.iter().any(|(former, _)| text.contains(former)) {
            continue;
        }
        // One that can't be read is set aside as its thread opens.
        let Ok(mut transcript) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if in_transcript(&mut transcript) {
            replace(&path, &serde_json::to_vec(&transcript)?)?;
        }
    }
    in_activity(&data_dir.join("activity.jsonl"))
}

fn in_activity(path: &Path) -> Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("reading the activity"),
    };
    let mut changed = false;
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            let Ok(mut entry) = serde_json::from_str::<Value>(line) else {
                return line.to_string();
            };
            let Some(current) = entry["tool"].as_str().and_then(renamed) else {
                return line.to_string();
            };
            entry["tool"] = current.into();
            changed = true;
            entry.to_string()
        })
        .collect();
    if !changed {
        return Ok(());
    }
    replace(path, format!("{}\n", lines.join("\n")).as_bytes())
}

fn replace(path: &Path, contents: &[u8]) -> Result<()> {
    projects::write_durably(path, &path.with_extension("migrating"), |file| {
        std::io::Write::write_all(file, contents)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_title_is_renamed_however_the_agent_wrote_it() {
        for (title, expected) in [
            ("task_send", Some("agentz_subthread_send")),
            ("agentz_usage", Some("agentz_usage_limits")),
            (
                "mcp__agentz__agentz_usage",
                Some("mcp__agentz__agentz_usage_limits"),
            ),
            (
                "Run mcp_agentz_delegate_tasks?",
                Some("Run mcp_agentz_agentz_subthread_start_many?"),
            ),
            ("agentz: task_send", Some("agentz: agentz_subthread_send")),
            ("agentz_usage_stats", None),
            ("mcp__agentz__agentz_usage_stats", None),
            ("grep task_send", None),
            ("mcp__other__task_send", None),
        ] {
            assert_eq!(renamed_title(title).as_deref(), expected, "{title}");
        }
    }

    #[test]
    fn calls_get_their_new_names_and_nothing_else_does() {
        let data_dir = tempfile::tempdir().expect("temp dir");
        let folder = data_dir.path().join("transcripts");
        std::fs::create_dir_all(&folder).expect("a folder");
        let call = |title: &str, input: Value, text: &str| {
            json!({"ToolCall": {
                "title": title, "kind": "other", "text": [text],
                "raw_input": format!("```json\n{input}\n```"),
            }})
        };
        let path = folder.join("7.json");
        let entries = json!([
            {"UserMessage": "Use delegate_task for this"},
            call("mcp__agentz__delegate_task", json!({"task": "build"}), "{\"taskId\":8}"),
            call("agentz: agentz_tool_call", json!({"name": "agentz_shared_use"}), "done"),
            call("mcp__agentz__task_status", json!({"taskId": 8}), "{\"taskId\":8}"),
            call("git commit -m 'Name request_secret'", json!({"command": "git"}), "taskId"),
            call("agentz_thread_list", json!({}), "[]"),
        ]);
        std::fs::write(&path, json!({"entries": entries, "plan": null}).to_string())
            .expect("write");
        let activity = data_dir.path().join("activity.jsonl");
        std::fs::write(
            &activity,
            "{\"tool\":\"agentz_clean_up_now\",\"id\":1}\nnot json\n",
        )
        .expect("write");

        // Again is no harm: a start that was cut short does it.
        for _ in 0..2 {
            run(data_dir.path()).expect("renames");
            let read: Value =
                serde_json::from_slice(&std::fs::read(&path).expect("read")).expect("JSON");
            let entries = &read["entries"];
            let call = |index: usize| &entries[index]["ToolCall"];
            assert_eq!(entries[0]["UserMessage"], "Use delegate_task for this");
            assert_eq!(call(1)["title"], "mcp__agentz__agentz_subthread_start");
            assert_eq!(call(1)["text"][0], "{\"threadId\":8}");
            assert_eq!(
                call(2)["raw_input"],
                "```json\n{\"name\":\"agentz_settings_use_shared\"}\n```"
            );
            assert_eq!(call(3)["raw_input"], "```json\n{\"threadId\":8}\n```");
            assert_eq!(call(4)["title"], "git commit -m 'Name request_secret'");
            assert_eq!(call(4)["text"][0], "taskId");
            assert_eq!(call(5)["title"], "agentz_thread_list");
            let activity = std::fs::read_to_string(&activity).expect("read");
            let (first, rest) = activity.split_once('\n').expect("two lines");
            let first: Value = serde_json::from_str(first).expect("JSON");
            assert_eq!(first["tool"], "agentz_storage_clean_up");
            assert_eq!(rest, "not json\n");
        }
    }
}
