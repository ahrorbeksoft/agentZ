//! A thread as Markdown, in Zed's format ("Open Thread as Markdown", `AcpThread::to_markdown`):
//! "## User" and "## Assistant" sections, thinking in `<thinking>`, each tool call as
//! "**Tool Call: …**" with its status and content, and compactions as Zed writes them.

use agent_client_protocol::v1::schema as acp;

use super::{Compaction, Entry, FileDiff, ToolAnswer, ToolCall};

/// The conversation of `entries` as Markdown. `terminal_text` reads what a terminal the agent
/// ran a tool in shows, by its id, while the server still has it.
pub fn thread_markdown(
    entries: &[Entry],
    terminal_text: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut markdown = String::new();
    // Zed's assistant message holds the agent's text and thoughts up to its next tool call or
    // message.
    let mut assistant_chunks: Vec<String> = Vec::new();
    let end_assistant = |markdown: &mut String, chunks: &mut Vec<String>| {
        if !chunks.is_empty() {
            markdown.push_str(&format!("## Assistant\n\n{}\n\n", chunks.join("\n\n")));
            chunks.clear();
        }
    };
    for entry in entries {
        match entry {
            Entry::AgentMessage(text) => assistant_chunks.push(text.clone()),
            Entry::AgentThought(text) => {
                assistant_chunks.push(format!("<thinking>\n{text}\n</thinking>"))
            }
            Entry::UserMessage(text) => {
                end_assistant(&mut markdown, &mut assistant_chunks);
                markdown.push_str(&format!("## User\n\n{text}\n\n"));
            }
            Entry::ToolCall(tool_call) => {
                end_assistant(&mut markdown, &mut assistant_chunks);
                markdown.push_str(&tool_call_markdown(tool_call, terminal_text));
            }
            Entry::Compaction(compaction) => {
                end_assistant(&mut markdown, &mut assistant_chunks);
                markdown.push_str(&compaction_markdown(compaction));
            }
            // Zed keeps the plan out of the thread's entries.
            Entry::Plan | Entry::Unloaded => {}
        }
    }
    end_assistant(&mut markdown, &mut assistant_chunks);
    markdown
}

/// Zed's `ToolCall::to_markdown`: its label and status, then each of its contents.
fn tool_call_markdown(
    tool_call: &ToolCall,
    terminal_text: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut markdown = format!(
        "**Tool Call: {}**\nStatus: {}\n\n",
        tool_call.title,
        status(tool_call)
    );
    let is_command = matches!(tool_call.kind, acp::ToolKind::Execute);
    let mut contents: Vec<String> = Vec::new();
    for text in &tool_call.text {
        // A command's output goes in a code block, as Zed writes its terminal's.
        if is_command && !text.trim_start().starts_with("```") {
            contents.push(code_block(text));
        } else {
            contents.push(text.clone());
        }
    }
    contents.extend(tool_call.diffs.iter().map(diff_markdown));
    contents.extend(tool_call.terminals.iter().filter_map(|terminal| {
        let text = terminal_text(terminal)?;
        Some(format!("Terminal:\n{}\n", code_block(&text)))
    }));
    for content in contents {
        markdown.push_str(&content);
        markdown.push_str("\n\n");
    }
    markdown
}

/// Zed's words for a tool call's status.
fn status(tool_call: &ToolCall) -> &'static str {
    if tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied) {
        return "Rejected";
    }
    match tool_call.status {
        acp::ToolCallStatus::Completed => "Completed",
        acp::ToolCallStatus::Failed => "Failed",
        _ if tool_call.stopped => "Canceled",
        acp::ToolCallStatus::Pending => "Pending",
        _ => "In Progress",
    }
}

/// Zed's `Diff::to_markdown`: the file and its new text.
fn diff_markdown(diff: &FileDiff) -> String {
    format!(
        "Diff: {}\n{}\n",
        diff.path.display(),
        code_block(&diff.new_text)
    )
}

fn compaction_markdown(compaction: &Compaction) -> String {
    let status = match compaction.status {
        acp::CompactionStatus::InProgress => "In Progress",
        acp::CompactionStatus::Completed => "Completed",
        acp::CompactionStatus::Failed => "Failed",
        acp::CompactionStatus::Cancelled => "Canceled",
        _ => "Unknown",
    };
    let mut markdown = format!("## Context Compaction ({status})\n\n");
    if !compaction.summary.is_empty() {
        markdown.push_str(&compaction.summary);
        markdown.push_str("\n\n");
    }
    if let Some(error) = &compaction.error {
        markdown.push_str(&format!("**Error:** {error}\n\n"));
    }
    markdown
}

/// `text` in a fence longer than any run of backticks in it, so it can't close early.
fn code_block(text: &str) -> String {
    let longest_run = text
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest_run.max(2) + 1);
    format!("{fence}\n{}\n{fence}", text.trim_end_matches('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool_call(title: &str, kind: acp::ToolKind, text: &str) -> ToolCall {
        let mut tool_call = ToolCall::new(
            acp::ToolCallId::new("call"),
            title.into(),
            kind,
            acp::ToolCallStatus::Completed,
        );
        if !text.is_empty() {
            tool_call.text.push(text.into());
        }
        tool_call
    }

    #[test]
    fn writes_zeds_format() {
        let mut edit = tool_call("Edit `main.rs`", acp::ToolKind::Edit, "");
        edit.diffs.push(FileDiff {
            path: "/tmp/demo/main.rs".into(),
            old_text: Some("fn main() {}\n".into()),
            new_text: "fn main() {\n    run();\n}\n".into(),
            start_line: None,
        });
        let mut command = tool_call("Run `cargo test`", acp::ToolKind::Execute, "ok: 3 passed\n");
        command.terminals.push("term-1".into());
        let entries = vec![
            Entry::UserMessage("Fix the build".into()),
            Entry::AgentThought("Look at main first.".into()),
            Entry::AgentMessage("I'll edit it.".into()),
            Entry::ToolCall(edit),
            Entry::ToolCall(command),
            Entry::Plan,
            Entry::AgentMessage("Done.".into()),
        ];
        let markdown = thread_markdown(&entries, &|terminal| {
            (terminal == "term-1").then(|| "$ cargo test\nok".to_string())
        });
        assert_eq!(
            markdown,
            "## User\n\nFix the build\n\n\
             ## Assistant\n\n<thinking>\nLook at main first.\n</thinking>\n\nI'll edit it.\n\n\
             **Tool Call: Edit `main.rs`**\nStatus: Completed\n\n\
             Diff: /tmp/demo/main.rs\n```\nfn main() {\n    run();\n}\n```\n\n\n\
             **Tool Call: Run `cargo test`**\nStatus: Completed\n\n\
             ```\nok: 3 passed\n```\n\n\
             Terminal:\n```\n$ cargo test\nok\n```\n\n\n\
             ## Assistant\n\nDone.\n\n"
        );
    }

    #[test]
    fn statuses_and_compactions_read_as_zeds() {
        let mut denied = tool_call("Delete it", acp::ToolKind::Delete, "");
        denied.answer = Some(ToolAnswer::Chose(super::super::PermissionOption {
            id: acp::PermissionOptionId::new("reject"),
            name: "Reject".into(),
            kind: acp::PermissionOptionKind::RejectOnce,
        }));
        assert_eq!(status(&denied), "Rejected");
        let mut stopped = tool_call("Wait", acp::ToolKind::Other, "");
        stopped.status = acp::ToolCallStatus::InProgress;
        stopped.stopped = true;
        assert_eq!(status(&stopped), "Canceled");

        let mut compaction = Compaction::new(acp::CompactionId::new("c"));
        compaction.status = acp::CompactionStatus::Completed;
        compaction.summary = "Kept the plan.".into();
        assert_eq!(
            thread_markdown(&[Entry::Compaction(compaction)], &|_| None),
            "## Context Compaction (Completed)\n\nKept the plan.\n\n"
        );
    }

    #[test]
    fn output_with_backticks_keeps_its_fence() {
        assert_eq!(code_block("a ``` b"), "````\na ``` b\n````");
    }
}
