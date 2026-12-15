//! What a call is from its title, when that's all ACP gives: agentZ's tools however an
//! agent names them, and Antigravity's own tools and proxied MCP calls in words.

use std::path::Path;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::mcp_servers::AGENTZ_SERVER_NAME;
use agentz_protocol::setup::catalog_wording;
use agentz_protocol::thread::ToolCall;
use serde_json::Value;

use super::row_parts::{ActionLabel, CallState, LabelPart};
use super::{OwnTool, arguments_in, display_path, raw_input, text_in};

/// An MCP call Antigravity made through `call_mcp_tool`, the proxy `agy acp` reaches the MCP
/// tools its context budget left out with: the server and tool its input names, and what it
/// passed them (t3code's `extractMcpToolCallIdentity`).
pub(super) struct ProxiedMcpCall {
    server: String,
    tool: String,
    pub(super) arguments: Value,
}

impl ProxiedMcpCall {
    pub(super) fn of(tool_call: &ToolCall) -> Option<Self> {
        // Told apart by title before the input is parsed, as most calls aren't one.
        if !is_mcp_proxy_title(&tool_call.title) {
            return None;
        }
        let Value::Object(mut input) = raw_input(tool_call)? else {
            return None;
        };
        Some(Self {
            server: text_in(input.get("ServerName"))?,
            tool: text_in(input.get("ToolName"))?,
            arguments: arguments_in(input.remove("Arguments")),
        })
    }

    /// agentZ's tool it called, when it called the `agentz` server.
    pub(super) fn own_tool(&self) -> Option<OwnTool> {
        if !self.server.eq_ignore_ascii_case(AGENTZ_SERVER_NAME) {
            return None;
        }
        own_tool_in(&self.tool)
    }

    /// The catalog tool it reached, when it's one on agentZ's server.
    pub(super) fn catalog_tool(&self) -> Option<String> {
        if !self.server.eq_ignore_ascii_case(AGENTZ_SERVER_NAME) {
            return None;
        }
        tool_in(&self.tool, &catalog_tool_named)
    }
}

/// Whether the title is one Antigravity gives a `call_mcp_tool` call: the proxy's name, as
/// "Running call_mcp_tool" or bare, or "MCP Tool <tool>".
pub(super) fn is_mcp_proxy_title(title: &str) -> bool {
    let title = title.trim();
    title.contains("call_mcp_tool") || title.starts_with("MCP Tool ")
}

/// The tool an Antigravity title names: agy titles a call "Running <tool>", or "Run <tool>"
/// ("Run <tool>?" while it asks for permission), and a proxied MCP call "MCP Tool <tool>".
/// Only one word counts, so "Run tests" names no tool any agent wrote out.
fn antigravity_tool_name(title: &str) -> Option<&str> {
    let title = title.trim();
    let name = ["Running ", "Run ", "MCP Tool "]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))?;
    let name = name.strip_suffix('?').unwrap_or(name).trim();
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
}

/// agentZ's tool a call's title names: its bare name, or a title that names the `agentz` server
/// with one of agentZ's tools, however the agent joins them ("mcp__agentz__delegate_task",
/// "agentz/delegate_task", "delegate_task (agentz MCP Server)", Antigravity's "Run
/// mcp_agentz_delegate_task?"). ACP gives no tool name, and only agentZ's own tool names count,
/// so the match can be loose.
pub(super) fn own_tool_in_title(title: &str) -> Option<OwnTool> {
    tool_in_title(title, OwnTool::named)
}

/// One of agentZ's setup catalog's tools (`agentz_workspace_remove`, …) by a title naming
/// it, as a Claude caller is given them as ordinary tools rather than through
/// `agentz_tool_call`.
pub(super) fn catalog_tool_in_title(title: &str) -> Option<String> {
    tool_in_title(title, catalog_tool_named)
}

fn catalog_tool_named(name: &str) -> Option<String> {
    catalog_wording(name).map(|_| name.to_string())
}

/// A tool `named` knows in a title, however an agent names agentZ's tools.
fn tool_in_title<T>(title: &str, named: impl Fn(&str) -> Option<T>) -> Option<T> {
    let title = title.trim();
    let title = antigravity_tool_name(title).unwrap_or(title);
    if let Some(tool) = named(title) {
        return Some(tool);
    }
    if !title.to_ascii_lowercase().contains(AGENTZ_SERVER_NAME) {
        return None;
    }
    title
        .split(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
        })
        .find_map(|word| tool_in(word, &named))
}

fn own_tool_in(word: &str) -> Option<OwnTool> {
    tool_in(word, &OwnTool::named)
}

/// agentZ's tool in one word of a title: bare, or after the server's name and a separator
/// (`agentz_<tool>`, `mcp__agentz__<tool>`).
fn tool_in<T>(word: &str, named: &impl Fn(&str) -> Option<T>) -> Option<T> {
    if let Some(tool) = named(word) {
        return Some(tool);
    }
    let lowered = word.to_ascii_lowercase();
    let rest = ["mcp__", "mcp_", "mcp-"]
        .iter()
        .find_map(|prefix| lowered.strip_prefix(prefix))
        .unwrap_or(&lowered);
    let rest = rest.strip_prefix(AGENTZ_SERVER_NAME)?;
    let tool = rest.trim_start_matches(['_', '-', '.']);
    let separators = rest.len() - tool.len();
    if !(1..=3).contains(&separators) {
        return None;
    }
    named(tool)
}

/// A plain call's line when its title is only its tool's name, as Antigravity titles its own
/// tools ("Running view_file", "Run run_command?") and the MCP tools it reaches through
/// `call_mcp_tool`: what it did, from its input, as other agents' titles say it ("Read
/// sidebar.rs", "Ran cargo test"). `None` for any other call, whose title already says it.
pub fn plain_label(tool_call: &ToolCall, folder: Option<&Path>) -> Option<ActionLabel> {
    if let Some(proxied) = ProxiedMcpCall::of(tool_call) {
        // agentZ's own tools are rows of their own ([`ToolCallKind::Own`]).
        if proxied.own_tool().is_some() {
            return None;
        }
        return Some(ActionLabel {
            parts: vec![LabelPart::Name(proxied.tool)],
            detail: Some(proxied.server),
        });
    }
    let Some(name) = antigravity_tool_name(&tool_call.title) else {
        return generic_plain_label(tool_call, folder);
    };
    let input = raw_input(tool_call).unwrap_or(Value::Null);
    let field = |keys: &[&str]| keys.iter().find_map(|key| text_in(input.get(*key)));
    // A path the call's locations or diff give, when its input hasn't come yet.
    let path = |keys: &[&str]| {
        field(keys)
            .or_else(|| {
                tool_call
                    .locations
                    .first()
                    .or_else(|| tool_call.diffs.first().map(|diff| &diff.path))
                    .map(|path| path.to_string_lossy().into_owned())
            })
            .map(|path| LabelPart::Code(display_path(&path, folder)))
    };
    // Searching the thread's whole folder is searching, so only another folder is named.
    let place = |keys: &[&str]| {
        field(keys)
            .filter(|path| folder.is_none_or(|folder| Path::new(path) != folder))
            .map(|path| LabelPart::Code(display_path(&path, folder)))
    };
    const PATH: [&str; 6] = [
        "AbsolutePath",
        "absolute_path",
        "TargetFile",
        "File",
        "path",
        "file_path",
    ];
    const SEARCH_PATH: [&str; 4] = ["SearchPath", "SearchDirectory", "DirectoryPath", "path"];
    let phrase = match name {
        "view_file" | "view_file_outline" | "view_code_item" | "client_view_file" => Phrase {
            verbs: ["Read", "Reading", "Read"],
            joint: None,
            subject: path(&PATH),
            stand_in: Some("a file"),
            place: None,
        },
        "replace_file_content" | "multi_replace_file_content" => Phrase {
            verbs: ["Edit", "Editing", "Edited"],
            joint: None,
            subject: path(&PATH),
            stand_in: Some("a file"),
            place: None,
        },
        "write_to_file" => Phrase {
            verbs: ["Write", "Writing", "Wrote"],
            joint: None,
            subject: path(&PATH),
            stand_in: Some("a file"),
            place: None,
        },
        "run_command" => Phrase {
            verbs: ["Run", "Running", "Ran"],
            joint: None,
            subject: field(&["CommandLine", "command_line", "commandLine", "command"])
                .map(LabelPart::Code),
            stand_in: Some("a command"),
            place: None,
        },
        "grep_search" => Phrase {
            verbs: ["Search", "Searching", "Searched"],
            joint: Some("for"),
            subject: field(&["Query", "query", "Pattern", "pattern"]).map(LabelPart::Code),
            stand_in: Some("the code"),
            place: place(&SEARCH_PATH),
        },
        "find_by_name" => Phrase {
            verbs: ["Search", "Searching", "Searched"],
            joint: Some("for"),
            subject: field(&["Pattern", "pattern", "Query", "query"]).map(LabelPart::Code),
            stand_in: Some("for files"),
            place: place(&SEARCH_PATH),
        },
        "list_dir" => Phrase {
            verbs: ["List", "Listing", "Listed"],
            joint: None,
            subject: path(&["DirectoryPath", "SearchPath", "path"]),
            stand_in: Some("a folder"),
            place: None,
        },
        "search_web" => Phrase {
            verbs: ["Search the web", "Searching the web", "Searched the web"],
            joint: Some("for"),
            subject: field(&["Query", "query"]).map(LabelPart::Title),
            stand_in: None,
            place: None,
        },
        "read_url_content" => Phrase {
            verbs: ["Read", "Reading", "Read"],
            joint: None,
            subject: field(&["Url", "url", "URL"]).map(LabelPart::Code),
            stand_in: Some("a page"),
            place: None,
        },
        _ => return generic_plain_label(tool_call, folder),
    };
    Some(phrase.label(CallState::of_call(tool_call)))
}

/// Enriches generic ACP tool titles (`"Read file"`, `"Edit file"`, `"Search for ..."`, etc.)
/// using `locations`, `diffs`, and `raw_input` (mirrors t3code's `deriveToolActivityPresentation`).
fn generic_plain_label(tool_call: &ToolCall, folder: Option<&Path>) -> Option<ActionLabel> {
    let input = raw_input(tool_call).unwrap_or(Value::Null);
    let field = |keys: &[&str]| keys.iter().find_map(|key| text_in(input.get(*key)));
    const PATH_KEYS: [&str; 8] = [
        "file_path",
        "filePath",
        "path",
        "AbsolutePath",
        "absolute_path",
        "TargetFile",
        "File",
        "target_file",
    ];
    let primary_path = || {
        tool_call
            .locations
            .first()
            .or_else(|| tool_call.diffs.first().map(|diff| &diff.path))
            .map(|path| path.to_string_lossy().into_owned())
            .or_else(|| field(&PATH_KEYS))
    };
    let title = tool_call.title.trim();
    let lowered = title.to_ascii_lowercase();
    let state = CallState::of_call(tool_call);

    match tool_call.kind {
        acp::ToolKind::Read
            if matches!(
                lowered.as_str(),
                "" | "read" | "read file" | "read files" | "read_file" | "view_file" | "tool"
            ) =>
        {
            let path = primary_path()?;
            let mut label = Phrase {
                verbs: ["Read", "Reading", "Read"],
                joint: None,
                subject: Some(LabelPart::Code(display_path(&path, folder))),
                stand_in: None,
                place: None,
            }
            .label(state);
            label.detail = read_line_range(tool_call, &input);
            Some(label)
        }
        acp::ToolKind::Edit | acp::ToolKind::Delete | acp::ToolKind::Move
            if tool_call.diffs.is_empty()
                && matches!(
                    lowered.as_str(),
                    "" | "edit"
                        | "edit file"
                        | "edit_file"
                        | "write"
                        | "write file"
                        | "write_file"
                        | "delete"
                        | "delete file"
                        | "move"
                        | "move file"
                        | "tool"
                ) =>
        {
            let path = primary_path()?;
            let verbs = if matches!(tool_call.kind, acp::ToolKind::Delete)
                || lowered.starts_with("delete")
            {
                ["Delete", "Deleting", "Deleted"]
            } else if matches!(tool_call.kind, acp::ToolKind::Move) || lowered.starts_with("move") {
                ["Move", "Moving", "Moved"]
            } else if lowered.starts_with("write") {
                ["Write", "Writing", "Wrote"]
            } else {
                ["Edit", "Editing", "Edited"]
            };
            Some(
                Phrase {
                    verbs,
                    joint: None,
                    subject: Some(LabelPart::Code(display_path(&path, folder))),
                    stand_in: None,
                    place: None,
                }
                .label(state),
            )
        }
        acp::ToolKind::Search => {
            let query = field(&["query", "pattern", "Query", "Pattern", "glob"]);
            let raw_place = field(&[
                "path",
                "SearchPath",
                "SearchDirectory",
                "DirectoryPath",
                "directory",
            ])
            .or_else(|| {
                tool_call
                    .locations
                    .first()
                    .map(|path| path.to_string_lossy().into_owned())
            });
            let place = raw_place
                .filter(|path| {
                    let trimmed = path.trim();
                    !trimmed.is_empty()
                        && trimmed != "."
                        && trimmed != "./"
                        && folder.is_none_or(|folder| Path::new(trimmed) != folder)
                })
                .map(|path| LabelPart::Code(display_path(&path, folder)));
            if query.is_none() && place.is_none() {
                return None;
            }
            Some(
                Phrase {
                    verbs: ["Search", "Searching", "Searched"],
                    joint: Some("for"),
                    subject: query.map(LabelPart::Code),
                    stand_in: Some("the code"),
                    place,
                }
                .label(state),
            )
        }
        _ => None,
    }
}

/// Optional dim line range for a `Read` call, from its `offset`/`limit` input or location line.
fn read_line_range(tool_call: &ToolCall, input: &Value) -> Option<String> {
    let offset = input
        .get("offset")
        .and_then(Value::as_u64)
        .or_else(|| {
            tool_call
                .location_lines
                .first()
                .copied()
                .flatten()
                .map(u64::from)
        })
        .filter(|offset| *offset > 0);
    let limit = input
        .get("limit")
        .and_then(Value::as_u64)
        .filter(|limit| *limit > 0);
    match (offset, limit) {
        (Some(start), Some(count)) => {
            Some(format!("lines {start}–{}", start.saturating_add(count - 1)))
        }
        (Some(start), None) => Some(format!("from line {start}")),
        (None, Some(count)) => Some(format!("{count} lines")),
        (None, None) => None,
    }
}

/// What one of Antigravity's own tools did, for [`plain_label`].
struct Phrase {
    /// Its verb as an order, while it runs, and once it's done, as [`OwnTool::sentence`]'s.
    verbs: [&'static str; 3],
    /// Words between the verb and what it acted on ("for").
    joint: Option<&'static str>,
    subject: Option<LabelPart>,
    /// Words in place of the subject (and its joint) when the input doesn't name it.
    stand_in: Option<&'static str>,
    /// The folder it searched in.
    place: Option<LabelPart>,
}

impl Phrase {
    fn label(self, state: CallState) -> ActionLabel {
        let [base, present, past] = self.verbs;
        let verb = match state {
            CallState::Running => present,
            CallState::Done => past,
            CallState::Failed => base,
        };
        let mut parts = vec![LabelPart::Words(verb.to_string())];
        match self.subject {
            Some(subject) => {
                parts.extend(self.joint.map(|joint| LabelPart::Words(joint.to_string())));
                parts.push(subject);
            }
            None => parts.extend(
                self.stand_in
                    .map(|stand_in| LabelPart::Name(stand_in.to_string())),
            ),
        }
        if let Some(place) = self.place {
            parts.push(LabelPart::Words("in".to_string()));
            parts.push(place);
        }
        ActionLabel {
            parts,
            detail: None,
        }
    }
}
