//! A call to an MCP server's tool, whichever agent made it (`design/small-and-wide`, topics 9 A
//! and 10 A): the server and the tool, what was passed, and the sentence its row says: what it
//! did, what it acted on, then the server and what came of it.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ToolCall;
use serde_json::{Map, Value};

use super::answer::{cut, is_link, listed, unwrapped, without_scheme};
use super::known_tools::server_tool;
use super::row_parts::{ActionLabel, CallState, LabelPart};
use super::titles::ProxiedMcpCall;
use super::tool_words::{ToolPhrase, is_plural, is_verb, words_of};
use super::{arguments_in, commands, json_in, raw_input, text_in};

pub(super) struct McpCall {
    /// The server's name, as its user gave it.
    pub(super) server: String,
    pub(super) tool: String,
    pub(super) arguments: Value,
}

/// A failure's own words fit the row up to this long.
const REASON: usize = 60;
/// The longest id shown for what a call made.
const ID: usize = 24;

impl McpCall {
    pub(super) fn of(tool_call: &ToolCall) -> Option<Self> {
        if let Some(proxied) = ProxiedMcpCall::of(tool_call) {
            return Some(Self {
                server: proxied.server,
                tool: proxied.tool,
                arguments: proxied.arguments,
            });
        }
        if let Some(call) = Self::in_input(tool_call) {
            return Some(call);
        }
        let (server, tool) = named_apart(tool_call)?;
        Some(Self {
            server: server_name(&server),
            tool,
            arguments: raw_input(tool_call).unwrap_or(Value::Null),
        })
    }

    /// Codex's, whose input names the server and the tool beside what it passed.
    fn in_input(tool_call: &ToolCall) -> Option<Self> {
        if !names_a_server(tool_call) {
            return None;
        }
        let Value::Object(mut input) = raw_input(tool_call)? else {
            return None;
        };
        Some(Self {
            server: server_name(&text_in(input.get("server"))?),
            tool: text_in(input.get("tool"))?,
            arguments: arguments_in(input.remove("arguments")),
        })
    }

    pub(super) fn label(&self, tool_call: &ToolCall) -> ActionLabel {
        let state = CallState::of_call(tool_call);
        let phrase = ToolPhrase::of(&self.tool, &self.server);
        let subject = subject_in(&self.arguments);
        let outcome = match state {
            CallState::Running => None,
            CallState::Failed => failure(tool_call),
            CallState::Done => tool_call
                .text
                .iter()
                .find_map(|text| json_in(text))
                .and_then(|answer| outcome(&answer, &phrase, &self.tool, subject.as_ref())),
        };
        let known = server_tool(&self.server, &self.tool, &self.arguments);
        let parts = known.map(|known| known.parts(state)).unwrap_or_else(|| {
            let mut parts = vec![LabelPart::Words(phrase.words(state, subject.is_some()))];
            parts.extend(subject);
            parts
        });
        ActionLabel {
            parts,
            detail: Some(self.server.clone()).filter(|server| !server.is_empty()),
            outcome,
        }
    }

    /// What the call asked for, a line for each thing it passed; a query or some code alone is
    /// shown as it is.
    pub(super) fn request(&self) -> Vec<RequestLine> {
        request_lines(&self.arguments)
    }
}

/// A line of what a call asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct RequestLine {
    pub name: Option<String>,
    pub value: String,
}

pub(super) fn request_lines(arguments: &Value) -> Vec<RequestLine> {
    let Value::Object(fields) = arguments else {
        return Vec::new();
    };
    let is_alone = fields.len() == 1;
    fields
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| RequestLine {
            name: (!(is_alone && CODE_KEYS.contains(&key.as_str()))).then(|| key.clone()),
            value: match value {
                Value::String(text) => text.trim().to_string(),
                value => value.to_string(),
            },
        })
        .collect()
}

/// Whether a call's input is Codex's for an MCP tool, which it reports as a command. Told
/// apart by its keys before it's parsed: a command quoting such an input has them escaped.
pub(super) fn names_a_server(tool_call: &ToolCall) -> bool {
    tool_call
        .raw_input
        .as_deref()
        .is_some_and(|input| input.contains("\"server\":") && input.contains("\"tool\":"))
        && raw_input(tool_call).is_some_and(|input| {
            text_in(input.get("server")).is_some() && text_in(input.get("tool")).is_some()
        })
}

/// Whether the call is an MCP tool's whatever kind its agent gave it: Codex and Antigravity
/// report theirs as commands.
pub(super) fn is_proxied(tool_call: &ToolCall) -> bool {
    names_a_server(tool_call) || ProxiedMcpCall::of(tool_call).is_some()
}

/// The server and tool in the agent's name for the tool (Claude Agent's `mcp__linear__create`)
/// or in the call's title, however an agent joins them.
fn named_apart(tool_call: &ToolCall) -> Option<(String, String)> {
    let name = tool_call.tool_name.as_deref().unwrap_or_default();
    let title = tool_call.title.trim();
    if let Some(named) = in_mcp_name(name).or_else(|| in_mcp_name(title)) {
        return Some(named);
    }
    if !matches!(tool_call.kind, acp::ToolKind::Other) {
        return None;
    }
    // Devin's: "Calling create_issue", then "Called create_issue from linear".
    for prefix in ["Calling ", "Called "] {
        if let Some(rest) = title.strip_prefix(prefix) {
            let (tool, server) = rest.split_once(" from ").unwrap_or((rest, ""));
            if is_identifier(tool) && (name == "mcp_call_tool" || !server.is_empty()) {
                return Some((server.trim().to_string(), tool.to_string()));
            }
        }
    }
    // An agent that says what its tools are called has said this one isn't an MCP server's.
    if !name.is_empty() && name != title && name != "mcp_call_tool" {
        return None;
    }
    let (title, is_tool) = match title.strip_prefix("Tool: ") {
        Some(title) => (title, true),
        None => (title, false),
    };
    // "create_issue (linear MCP Server)", as Gemini's.
    if let Some((tool, server)) = title.split_once(" (")
        && let Some(server) = server.strip_suffix(" MCP Server)")
        && is_identifier(tool)
    {
        return Some((server.to_string(), tool.to_string()));
    }
    for separator in [": ", "/", "___"] {
        if let Some((server, tool)) = title.split_once(separator)
            && is_identifier(tool)
            && is_identifier(server)
            // Not a path, nor a heading ("Workflow: Verify").
            && (is_tool || is_verb(&words_of(tool)[0]) && !tool.starts_with(char::is_uppercase))
        {
            return Some((server.to_string(), tool.to_string()));
        }
    }
    // OpenCode's `linear_create_issue`, which a verb after its first word tells from a tool of
    // its own.
    let (server, tool) = title.split_once('_')?;
    let words = words_of(tool);
    (is_identifier(title)
        && words.len() > 1
        && !is_verb(&server.to_lowercase())
        && is_verb(&words[0]))
    .then(|| (server.to_string(), tool.to_string()))
}

/// `mcp__linear__create_issue`: the server is up to the next `__`, as Claude Code splits it.
fn in_mcp_name(name: &str) -> Option<(String, String)> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, tool) = rest.split_once("__")?;
    (!server.is_empty() && is_identifier(tool)).then(|| (server.to_string(), tool.to_string()))
}

pub(super) fn is_identifier(text: &str) -> bool {
    !text.is_empty()
        && text.chars().any(char::is_alphabetic)
        && text
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '_' | '-' | '.'))
}

/// A server as its user knows it: Claude's connectors and plugins come under longer names.
fn server_name(name: &str) -> String {
    if let Some(connector) = name
        .strip_prefix("claude_ai_")
        .or_else(|| name.strip_prefix("claude.ai "))
    {
        return connector.replace('_', " ");
    }
    if let Some(plugin) = name.strip_prefix("plugin_") {
        // `plugin_linear_linear`: the plugin's name, then its server's.
        let half = plugin.len() / 2;
        if plugin.is_char_boundary(half)
            && plugin.get(half + 1..) == Some(&plugin[..half])
            && plugin.as_bytes().get(half) == Some(&b'_')
        {
            return plugin[..half].to_string();
        }
        return plugin.to_string();
    }
    name.to_string()
}

/// Arguments shown in the code font: what runs, or where something is.
const CODE_KEYS: [&str; 6] = ["sql", "query", "code", "command", "script", "statement"];
/// The arguments a call acts on, in the order they're tried.
const SUBJECT_KEYS: [&str; 22] = [
    "title",
    "name",
    "subject",
    "sql",
    "query",
    "q",
    "search",
    "searchQuery",
    "search_query",
    "question",
    "code",
    "command",
    "url",
    "uri",
    "path",
    "file_path",
    "filePath",
    "identifier",
    "key",
    "description",
    "message",
    "text",
];

/// What a call acted on, from what it passed.
pub(super) fn subject_in(arguments: &Value) -> Option<LabelPart> {
    let Value::Object(fields) = arguments else {
        return None;
    };
    let named = SUBJECT_KEYS
        .iter()
        .find_map(|key| Some((*key, text_in(fields.get(*key))?)));
    if let Some((key, text)) = named {
        return Some(subject_part(key, &text));
    }
    if let Some(repository) = repository_in(fields) {
        return Some(LabelPart::Code(repository));
    }
    // An argument that holds the rest, as `{"issue": {"title": …}}`.
    let nested = fields.values().find_map(|value| {
        let inner = value.as_object()?;
        ["title", "name", "query"]
            .iter()
            .find_map(|key| Some(subject_part(key, &text_in(inner.get(*key))?)))
    });
    // Else the first thing it named, but not how it's to be listed.
    nested.or_else(|| {
        fields.iter().find_map(|(key, value)| {
            let is_setting = words_of(key).iter().any(|word| {
                matches!(
                    word.as_str(),
                    "cursor"
                        | "limit"
                        | "format"
                        | "order"
                        | "sort"
                        | "mode"
                        | "type"
                        | "after"
                        | "before"
                        | "page"
                )
            });
            if is_setting {
                return None;
            }
            Some(subject_part(key, &text_in(Some(value))?))
        })
    })
}

/// A GitHub tool's `owner` and `repo`, with the issue or pull request it's about.
fn repository_in(fields: &Map<String, Value>) -> Option<String> {
    let owner = text_in(fields.get("owner"))?;
    let repository = text_in(fields.get("repo"))?;
    let number = fields.iter().find_map(|(key, value)| {
        words_of(key)
            .last()
            .is_some_and(|word| word == "number")
            .then(|| value.as_u64())
            .flatten()
    });
    Some(match number {
        Some(number) => format!("{owner}/{repository}#{number}"),
        None => format!("{owner}/{repository}"),
    })
}

fn subject_part(key: &str, text: &str) -> LabelPart {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    if is_link(line) {
        return LabelPart::Code(without_scheme(line));
    }
    let words = words_of(key);
    let names_a_place = words.last().is_some_and(|word| {
        matches!(
            word.as_str(),
            "id" | "sql"
                | "code"
                | "command"
                | "path"
                | "uri"
                | "url"
                | "key"
                | "ref"
                | "branch"
                | "sha"
                | "slug"
        )
    });
    // A query is words, unless it's SQL.
    let is_sql = [
        "select ", "with ", "insert ", "update ", "delete ", "explain ",
    ]
    .iter()
    .any(|word| {
        line.get(..word.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(word))
    }) && key != "title"
        && (line.contains('*') || line.contains('(') || line.to_lowercase().contains(" from "));
    if names_a_place || is_sql {
        LabelPart::Code(line.to_string())
    } else {
        LabelPart::Name(line.to_string())
    }
}

/// What came of a call that ended well: how many it listed, or the id of what it made.
fn outcome(
    answer: &Value,
    phrase: &ToolPhrase,
    tool: &str,
    subject: Option<&LabelPart>,
) -> Option<String> {
    if let Some((key, items)) = listed(answer) {
        let words = words_of(tool);
        let runs_a_query = matches!(subject, Some(LabelPart::Code(_)))
            && words
                .iter()
                .any(|word| matches!(word.as_str(), "query" | "sql"));
        let noun = if runs_a_query {
            "rows".to_string()
        } else if phrase.searches() {
            "results".to_string()
        } else {
            key.map(|key| words_of(key).join(" "))
                .filter(|key| is_plural(key))
                .or_else(|| phrase.plural().map(str::to_string))
                .unwrap_or_else(|| "items".to_string())
        };
        return Some(count_of(items.len(), &noun));
    }
    let Value::Object(fields) = unwrapped(answer) else {
        return None;
    };
    let identifier = ["identifier", "key", "id", "number"]
        .iter()
        .find_map(|key| {
            let value = fields.get(*key)?;
            match value {
                Value::Number(number) if *key == "number" => Some(format!("#{number}")),
                value => text_in(Some(value)),
            }
        })?;
    // A long random id says nothing in a row, and one the row says already is enough.
    let is_said = subject.is_some_and(|subject| match subject {
        LabelPart::Words(text)
        | LabelPart::Name(text)
        | LabelPart::Code(text)
        | LabelPart::Title(text) => *text == identifier,
    });
    (identifier.chars().count() <= ID && !is_said).then_some(identifier)
}

/// "4 rows", "1 row", "No results".
pub(super) fn count_of(count: usize, many: &str) -> String {
    if count == 0 {
        return format!("no {many}");
    }
    if count > 1 {
        return format!("{count} {many}");
    }
    let one = if let Some(stem) = many.strip_suffix("ies") {
        format!("{stem}y")
    } else if let Some(stem) = many
        .strip_suffix("es")
        .filter(|stem| {
            ["ch", "sh", "ss", "x"]
                .iter()
                .any(|end| stem.ends_with(end))
                || stem.ends_with("status")
                || stem.ends_with("alias")
        })
        .filter(|stem| !stem.ends_with("cach"))
    {
        stem.to_string()
    } else {
        many.strip_suffix('s').unwrap_or(many).to_string()
    };
    format!("1 {one}")
}

/// Why a call failed, when that's short enough for its row; being signed out in the same words
/// for every server.
pub(super) fn failure(tool_call: &ToolCall) -> Option<String> {
    if tool_call.stopped {
        return None;
    }
    let text = tool_call.text.iter().find_map(|text| {
        let text = commands::output(text);
        (!text.trim().is_empty()).then_some(text)
    })?;
    let reason = match json_in(&text) {
        Some(value) => ["message", "error", "detail", "reason"]
            .iter()
            .find_map(|key| {
                let value = value.get(*key)?;
                text_in(Some(value)).or_else(|| text_in(value.get("message")))
            })?,
        None => text,
    };
    let line = reason.lines().find(|line| !line.trim().is_empty())?.trim();
    let lowered = line.to_lowercase();
    if [
        "unauthorized",
        "not authenticated",
        "unauthenticated",
        "not signed in",
        "not logged in",
        "authentication required",
        "requires authentication",
        "needs authentication",
        "invalid_token",
    ]
    .iter()
    .any(|word| lowered.contains(word))
        || says_401(&lowered)
    {
        return Some("not signed in".to_string());
    }
    let line = line
        .strip_prefix("Error: ")
        .or_else(|| line.strip_prefix("MCP error "))
        .unwrap_or(line)
        .trim_end_matches('.');
    (line.chars().count() <= REASON).then(|| cut(line, REASON))
}

/// Whether a line gives 401 as its status, and not as part of an issue's or a port's number.
fn says_401(line: &str) -> bool {
    line.match_indices("401").any(|(at, found)| {
        let joins = |character: char| character.is_alphanumeric() || matches!(character, '#' | '-');
        let (before, after) = (&line[..at], &line[at + found.len()..]);
        if before.ends_with(joins) || after.starts_with(joins) {
            return false;
        }
        let before = before.trim_end_matches([' ', ':', '=']);
        let word = before
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default();
        before.is_empty()
            || before.ends_with('(')
            || word == "http"
            || word.starts_with("http/")
            || ["status", "code", "error", "returned"]
                .iter()
                .any(|said| word.ends_with(said))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn call(title: &str, name: Option<&str>, input: Value, answer: &str) -> ToolCall {
        ToolCall {
            tool_name: name.map(str::to_string),
            raw_input: Some(format!("```json\n{input}\n```")),
            text: (!answer.is_empty())
                .then(|| answer.to_string())
                .into_iter()
                .collect(),
            ..ToolCall::new(
                acp::ToolCallId::new("call"),
                title.to_string(),
                acp::ToolKind::Other,
                acp::ToolCallStatus::Completed,
            )
        }
    }

    fn line(tool_call: &ToolCall) -> String {
        McpCall::of(tool_call)
            .expect("an MCP call")
            .label(tool_call)
            .plain_text()
    }

    #[test]
    fn every_agents_mcp_call_reads_the_same() {
        let input = json!({"title": "Pay button does nothing in Safari", "team": "STO"});
        let answer = r#"{"id": "STO-142", "title": "Pay button does nothing in Safari"}"#;
        let said = "Created issue Pay button does nothing in Safari linear · STO-142";
        for (title, name) in [
            ("linear: create_issue", Some("mcp__linear__create_issue")),
            ("mcp__linear__create_issue", None),
            ("Called create_issue from linear", Some("mcp_call_tool")),
            ("create_issue (linear MCP Server)", None),
            ("Tool: linear/create_issue", None),
            ("linear___create_issue", None),
            ("linear_create_issue", None),
        ] {
            assert_eq!(
                line(&call(title, name, input.clone(), answer)),
                said,
                "{title}"
            );
        }
        // Codex and Antigravity report theirs as commands.
        let mut codex = call(
            "linear: create_issue",
            None,
            json!({"server": "linear", "tool": "create_issue", "arguments": input}),
            answer,
        );
        codex.kind = acp::ToolKind::Execute;
        assert_eq!(line(&codex), said);
        let mut antigravity = call(
            "MCP Tool create_issue",
            None,
            json!({"ServerName": "linear", "ToolName": "create_issue", "Arguments": input}),
            answer,
        );
        antigravity.kind = acp::ToolKind::Execute;
        assert_eq!(line(&antigravity), said);
    }

    #[test]
    fn a_command_or_another_tool_is_no_mcp_call() {
        let mut command = call(
            "Terminal",
            None,
            json!({"command": "echo '{\"server\": \"a\", \"tool\": \"b\"}'"}),
            "",
        );
        command.kind = acp::ToolKind::Execute;
        assert!(McpCall::of(&command).is_none());
        for title in [
            "ToolSearch",
            "Load skill: support",
            "Workflow: Verify the branch",
            "list_dir",
            "view_file",
            "Listed MCP tools for linear",
        ] {
            assert!(
                McpCall::of(&call(title, None, json!({}), "")).is_none(),
                "{title}"
            );
        }
    }

    #[test]
    fn a_row_says_what_came_of_it() {
        let query = json!({"sql": "select status, count(*) from orders\ngroup by status"});
        let rows = r#"[{"status": "paid"}, {"status": "failed"}]"#;
        assert_eq!(
            line(&call("postgres: query", None, query, rows)),
            "Ran query select status, count(*) from orders postgres · 2 rows"
        );
        let issues = r#"{"issues": [{"id": "A-1"}], "nextCursor": null}"#;
        assert_eq!(
            line(&call(
                "linear: list_issues",
                None,
                json!({"query": "checkout"}),
                issues
            )),
            "Listed issues checkout linear · 1 issue"
        );
        assert_eq!(
            line(&call(
                "exa: search",
                None,
                json!({"query": "gpui"}),
                r#"{"results": []}"#
            )),
            "Searched for gpui exa · no results"
        );
        // What it made has an id the row can say; a random one it can't.
        let made = r#"{"id": "26591b1f147513a71b1f46ccddf4ed40", "name": "web"}"#;
        assert_eq!(
            line(&call(
                "vercel: create_project",
                None,
                json!({"name": "web"}),
                made
            )),
            "Created project web vercel"
        );
        assert_eq!(
            line(&call(
                "github: get_pull_request",
                None,
                json!({"owner": "zed-industries", "repo": "zed", "pullNumber": 12}),
                ""
            )),
            "Got pull request zed-industries/zed#12 github"
        );
        assert_eq!(
            line(&call(
                "claude.ai: whoami",
                Some("mcp__claude_ai_Cloudflare__whoami"),
                json!({}),
                ""
            )),
            "Used whoami Cloudflare"
        );
    }

    #[test]
    fn one_of_a_list_is_spelled_as_one() {
        for (many, one) in [
            ("addresses", "1 address"),
            ("processes", "1 process"),
            ("branches", "1 branch"),
            ("caches", "1 cache"),
            ("aliases", "1 alias"),
            ("statuses", "1 status"),
            ("databases", "1 database"),
            ("cases", "1 case"),
            ("pull requests", "1 pull request"),
            ("queries", "1 query"),
        ] {
            assert_eq!(count_of(1, many), one);
        }
        // "status" is one already.
        let checks = call(
            "ci: get_checks",
            None,
            json!({}),
            r#"{"status": [{"a": 1}]}"#,
        );
        assert!(line(&checks).ends_with("1 check"), "{}", line(&checks));
    }

    #[test]
    fn a_failure_says_why_in_a_few_words() {
        let failed = |text: &str| ToolCall {
            status: acp::ToolCallStatus::Failed,
            ..call(
                "sentry: list_issues",
                None,
                json!({"query": "checkout"}),
                text,
            )
        };
        assert_eq!(
            line(&failed("```\nMCP error 401: Unauthorized\n```")),
            "List issues checkout sentry · not signed in"
        );
        for (said, reason) in [
            ("Request failed with status code 401", "not signed in"),
            ("HTTP 401", "not signed in"),
            ("Issue #1401 not found", "Issue #1401 not found"),
            (
                "https://a.dev/issues/401 not found",
                "https://a.dev/issues/401 not found",
            ),
            ("No issue has the number 401", "No issue has the number 401"),
            ("Request 8f401a2 failed", "Request 8f401a2 failed"),
        ] {
            assert_eq!(
                line(&failed(said)),
                format!("List issues checkout sentry · {reason}")
            );
        }
        assert_eq!(
            line(&failed(r#"{"error": {"message": "Project not found."}}"#)),
            "List issues checkout sentry · Project not found"
        );
        assert_eq!(
            line(&failed(&"x".repeat(200))),
            "List issues checkout sentry"
        );
        let running = ToolCall {
            status: acp::ToolCallStatus::InProgress,
            ..call(
                "sentry: list_issues",
                None,
                json!({"query": "checkout"}),
                "",
            )
        };
        assert_eq!(line(&running), "Listing issues checkout sentry");
    }

    #[test]
    fn a_request_is_what_was_passed() {
        let request = |arguments| {
            request_lines(&arguments)
                .into_iter()
                .map(|line| (line.name, line.value))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            request(json!({"sql": "select 1"})),
            [(None, "select 1".to_string())]
        );
        assert_eq!(
            request(json!({"title": "Pay", "labels": ["bug"], "parent": null})),
            [
                (Some("title".to_string()), "Pay".to_string()),
                (Some("labels".to_string()), r#"["bug"]"#.to_string()),
            ]
        );
        assert_eq!(request(json!({})), []);
    }

    #[test]
    fn servers_go_by_the_name_their_user_knows() {
        assert_eq!(server_name("claude_ai_Google_Drive"), "Google Drive");
        assert_eq!(server_name("plugin_linear_linear"), "linear");
        assert_eq!(server_name("cloudflare-mcp"), "cloudflare-mcp");
    }
}
