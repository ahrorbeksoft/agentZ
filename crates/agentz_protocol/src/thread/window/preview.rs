//! A tool call as a window sends it: everything its collapsed row reads, with its long output,
//! input and diffs cut short and what the agent sent left out. A row reads a call's kind and
//! title, its command and its lines, the paths it touched and its diffs' line counts, its own
//! tools' JSON answers and how a command ended (the end of its output), so those stay as they
//! were: JSON keeps its shape with long strings cut, a long input string keeps its line count,
//! a web search keeps the pages it found, and a long output keeps its start and its end.

use serde_json::Value;

use super::{ElidedBody, ceil_char_boundary, floor_char_boundary};
use crate::thread::{Entry, FileDiff, ToolCall};

/// A call whose output, diffs and input come to at most this many bytes is sent with them
/// whole, so opening it needs nothing more; only what the agent sent is left out.
pub const INLINE_BODY_BYTES: usize = 2 * 1024;
/// How much of a long output's start, and of its end, a preview keeps.
const TEXT_HEAD_BYTES: usize = 256;
const TEXT_TAIL_BYTES: usize = 256;
/// A longer output is cut; a shorter one is kept whole.
const TEXT_PART_BYTES: usize = TEXT_HEAD_BYTES + TEXT_TAIL_BYTES;
/// How long a string in a call's JSON input or answer stays.
const JSON_STRING_BYTES: usize = 256;
/// The most lines a cut command keeps a mark for, so it still reads "+40 lines".
const KEPT_LINE_MARKS: usize = 1000;
/// The keys a command is under in a call's input, as the app reads them
/// (`tool_calls::commands::command`): cut, a command keeps its line count.
const COMMAND_KEYS: [&str; 5] = [
    "command",
    "cmd",
    "CommandLine",
    "commandLine",
    "command_line",
];

/// An entry as a window sends it, and what was left out of it.
pub fn preview_entry(index: usize, entry: &Entry) -> (Entry, Option<ElidedBody>) {
    match entry {
        Entry::ToolCall(tool_call) => match preview_tool_call(index, tool_call) {
            Some((preview, elided)) => (Entry::ToolCall(preview), Some(elided)),
            None => (entry.clone(), None),
        },
        _ => (entry.clone(), None),
    }
}

/// What a client holding a running call by its preview is told of it while it's short enough
/// to go whole: nothing left out, so it's held cut short from the start and its output's
/// growth comes as its preview's edits rather than whole. `None` for a call that goes whole
/// anyway or has ended (it won't grow).
pub(super) fn tracked_body(index: usize, tool_call: &ToolCall) -> Option<ElidedBody> {
    let running = matches!(
        tool_call.status,
        agent_client_protocol::v1::schema::ToolCallStatus::Pending
            | agent_client_protocol::v1::schema::ToolCallStatus::InProgress
    );
    (running && !keeps_whole(tool_call)).then(|| ElidedBody {
        entry: index,
        bytes: (body_bytes(tool_call) + sent_bytes(tool_call)) as u64,
        complete: true,
        sent: 0,
        diff_lines: Vec::new(),
    })
}

/// About how many bytes an entry's preview is, to fill a page by.
pub(super) fn preview_bytes(entry: &Entry) -> usize {
    const ENTRY_BYTES: usize = 64;
    ENTRY_BYTES
        + match entry {
            Entry::UserMessage(text) | Entry::AgentMessage(text) | Entry::AgentThought(text) => {
                text.len()
            }
            Entry::ToolCall(tool_call) => {
                let header = tool_call.title.len()
                    + tool_call
                        .locations
                        .iter()
                        .map(|path| path.as_os_str().len())
                        .sum::<usize>()
                    + 256;
                let body = body_bytes(tool_call);
                if keeps_whole(tool_call) {
                    header + body + sent_bytes(tool_call)
                } else if body <= INLINE_BODY_BYTES {
                    header + body
                } else {
                    // Each cut part keeps about its head and tail.
                    header
                        + (tool_call.text.len() + 1) * TEXT_PART_BYTES
                        + tool_call.diffs.len() * 64
                }
            }
            Entry::Compaction(compaction) => compaction.summary.len(),
            Entry::Plan | Entry::Unloaded => 0,
        }
}

/// A call that's sent whole: an agent's subagent, whose card shows its report, and a plan to
/// approve, which find searches. A running call is cut short too, its output's end sliding
/// as it streams, as a long build's would otherwise go whole.
fn keeps_whole(tool_call: &ToolCall) -> bool {
    tool_call.subthread.is_some()
        || (matches!(
            tool_call.kind,
            agent_client_protocol::v1::schema::ToolKind::SwitchMode
        ) && !tool_call.text.is_empty())
}

fn body_bytes(tool_call: &ToolCall) -> usize {
    tool_call.text.iter().map(String::len).sum::<usize>()
        + tool_call.diffs.iter().map(diff_bytes).sum::<usize>()
        + tool_call.raw_input.as_ref().map_or(0, String::len)
}

fn sent_bytes(tool_call: &ToolCall) -> usize {
    tool_call.sent.iter().map(String::len).sum()
}

fn diff_bytes(diff: &FileDiff) -> usize {
    diff.old_text.as_ref().map_or(0, String::len) + diff.new_text.len()
}

fn preview_tool_call(index: usize, tool_call: &ToolCall) -> Option<(ToolCall, ElidedBody)> {
    if keeps_whole(tool_call) {
        return None;
    }
    let body = body_bytes(tool_call);
    let complete = body <= INLINE_BODY_BYTES;
    if complete && tool_call.sent.is_empty() {
        return None;
    }
    let mut elided = ElidedBody {
        entry: index,
        bytes: (body + sent_bytes(tool_call)) as u64,
        complete,
        sent: tool_call.sent.len(),
        diff_lines: Vec::new(),
    };
    let mut preview = header(tool_call);
    if complete {
        preview.text = tool_call.text.clone();
        preview.diffs = tool_call.diffs.clone();
        preview.raw_input = tool_call.raw_input.clone();
        return Some((preview, elided));
    }
    preview.text = tool_call
        .text
        .iter()
        .map(|text| cut_answer(tool_call, text))
        .collect();
    preview.raw_input = tool_call.raw_input.as_deref().map(cut_input);
    if tool_call.diffs.iter().map(diff_bytes).sum::<usize>() <= INLINE_BODY_BYTES {
        preview.diffs = tool_call.diffs.clone();
    } else {
        elided.diff_lines = tool_call.diffs.iter().map(FileDiff::line_counts).collect();
        preview.diffs = tool_call
            .diffs
            .iter()
            .map(|diff| FileDiff {
                path: diff.path.clone(),
                old_text: diff.old_text.as_ref().map(|_| String::new()),
                new_text: String::new(),
                start_line: diff.start_line,
            })
            .collect();
    }
    Some((preview, elided))
}

/// The call without its body: its output, diffs, input and what the agent sent. Every field
/// is named, so a new one is placed on one side or the other.
fn header(tool_call: &ToolCall) -> ToolCall {
    let ToolCall {
        id,
        title,
        kind,
        status,
        text: _,
        diffs: _,
        locations,
        location_lines,
        raw_input: _,
        terminals,
        images,
        image_sizes,
        started_at,
        duration,
        subthread,
        answer,
        stopped,
        can_cancel,
        mode_switch,
        tool_name,
        folder,
        exit_code,
        task_id,
        links,
        sent: _,
    } = tool_call;
    ToolCall {
        id: id.clone(),
        title: title.clone(),
        kind: *kind,
        status: *status,
        text: Vec::new(),
        diffs: Vec::new(),
        locations: locations.clone(),
        location_lines: location_lines.clone(),
        raw_input: None,
        terminals: terminals.clone(),
        images: images.clone(),
        image_sizes: image_sizes.clone(),
        started_at: *started_at,
        duration: *duration,
        subthread: *subthread,
        answer: answer.clone(),
        stopped: *stopped,
        can_cancel: *can_cancel,
        mode_switch: mode_switch.clone(),
        tool_name: tool_name.clone(),
        folder: folder.clone(),
        exit_code: *exit_code,
        task_id: task_id.clone(),
        links: links.clone(),
        sent: Vec::new(),
    }
}

/// A web search's answer keeps the pages it found, which its row counts; any other output is
/// [`cut_output`].
fn cut_answer(tool_call: &ToolCall, text: &str) -> String {
    use agent_client_protocol::v1::schema::ToolKind;
    if text.len() > TEXT_PART_BYTES
        && matches!(tool_call.kind, ToolKind::Fetch)
        && let Some(results) = crate::thread::web_results::kept(text)
    {
        return results;
    }
    cut_output(text)
}

/// A call's output part: JSON keeps its shape with its long strings cut, and other text its
/// start and its end, where a command says how it ended.
fn cut_output(text: &str) -> String {
    if text.len() <= TEXT_PART_BYTES {
        return text.to_string();
    }
    if let Some(json) = cut_json(text, false) {
        return json;
    }
    let head = floor_char_boundary(text, TEXT_HEAD_BYTES);
    let tail = ceil_char_boundary(text, text.len() - TEXT_TAIL_BYTES);
    format!("{}\n…\n{}", &text[..head], &text[tail..])
}

/// A call's input, markdown with its JSON in a code block: its long strings cut, a command
/// keeping its line count, as its row counts its lines.
fn cut_input(text: &str) -> String {
    if text.len() <= TEXT_PART_BYTES {
        return text.to_string();
    }
    cut_json(text, true)
        .unwrap_or_else(|| text[..floor_char_boundary(text, TEXT_PART_BYTES)].into())
}

/// JSON in `text`, fenced as code or not, with its long strings cut; `None` when it isn't
/// a JSON object or array.
fn cut_json(text: &str, keep_lines: bool) -> Option<String> {
    let trimmed = text.trim();
    let (fence, body) = match trimmed.strip_prefix("```") {
        Some(fenced) => {
            let (language, body) = fenced.split_once('\n')?;
            (Some(language), body.trim_end().trim_end_matches('`'))
        }
        None => (None, trimmed),
    };
    let mut value = serde_json::from_str::<Value>(body).ok()?;
    if !value.is_object() && !value.is_array() {
        return None;
    }
    cut_strings(&mut value, keep_lines, false);
    let json = serde_json::to_string_pretty(&value).ok()?;
    Some(match fence {
        Some(language) => format!("```{language}\n{json}\n```"),
        None => json,
    })
}

/// Cuts the long strings in `value`; `is_command` when it's a command's, under one of
/// [`COMMAND_KEYS`], whose lines are kept when `keep_lines`.
fn cut_strings(value: &mut Value, keep_lines: bool, is_command: bool) {
    match value {
        Value::String(text) if text.len() > JSON_STRING_BYTES => {
            let head = floor_char_boundary(text, JSON_STRING_BYTES);
            let mut cut = text[..head].to_string();
            cut.push('…');
            if keep_lines && is_command {
                let lines = text[head..].matches('\n').count().min(KEPT_LINE_MARKS);
                for _ in 0..lines {
                    cut.push_str("\n…");
                }
            }
            *text = cut;
        }
        Value::Array(values) => {
            for value in values {
                cut_strings(value, keep_lines, false);
            }
        }
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                cut_strings(value, keep_lines, COMMAND_KEYS.contains(&key.as_str()));
            }
        }
        _ => {}
    }
}
