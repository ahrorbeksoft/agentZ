//! A web search or a page read, the same for every agent (`design/small-and-wide`, topic 35 A):
//! the pages a search found, a line each, and a page's text without what the agent's tool
//! wrote around it.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ToolCall, web_results};
use serde_json::Value;

use super::answer::{Block, Page, is_link, listed, without_scheme};
use super::mcp::{count_of, failure};
use super::row_parts::{ActionLabel, CallState, LabelPart};
use super::titles::antigravity_tool_name;
use super::{commands, json_in, raw_input, text_in};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum WebCall {
    Search(Option<String>),
    Page(String),
    /// Codex looking for some text in a page it opened.
    Find {
        pattern: String,
        url: String,
    },
}

impl WebCall {
    pub(super) fn of(tool_call: &ToolCall) -> Option<Self> {
        let title = tool_call.title.trim();
        let name = tool_call
            .tool_name
            .as_deref()
            .or_else(|| antigravity_tool_name(title))
            .unwrap_or(title);
        let is_web_search = matches!(
            name,
            "WebSearch" | "web_search" | "search_web" | "websearch" | "google_web_search"
        ) || title.starts_with("Web search")
            || title.starts_with("Searched web for ")
            || title.starts_with("Searching web for ")
            || title.ends_with(" on Web");
        let is_page = matches!(
            name,
            "WebFetch" | "web_fetch" | "webfetch" | "read_url_content" | "fetch_url"
        ) || title.starts_with("Open page: ")
            || title.starts_with("Find in page");
        let is_fetch = matches!(tool_call.kind, acp::ToolKind::Fetch);
        if !(is_web_search || is_page || is_fetch) {
            return None;
        }
        let input = raw_input(tool_call).unwrap_or(Value::Null);
        // Codex's says what it did in `action`.
        let action = input.get("action").filter(|action| action.is_object());
        let field = |keys: &[&str]| {
            keys.iter().find_map(|key| {
                action
                    .and_then(|action| text_in(action.get(*key)))
                    .or_else(|| text_in(input.get(*key)))
            })
        };
        let url = field(&["url", "Url", "URL", "uri"]).or_else(|| url_in_title(title));
        if let (Some(pattern), Some(url)) = (field(&["pattern"]), &url) {
            return Some(Self::Find {
                pattern,
                url: url.clone(),
            });
        }
        if let Some(url) = url
            && !is_web_search
        {
            return Some(Self::Page(url));
        }
        let query =
            field(&["query", "Query", "q", "search_term"]).or_else(|| query_in_title(title));
        (is_web_search || (is_fetch && query.is_some())).then_some(Self::Search(query))
    }

    pub(super) fn label(&self, tool_call: &ToolCall, pages: usize) -> ActionLabel {
        let state = CallState::of_call(tool_call);
        let verb = |verbs: [&str; 3]| {
            LabelPart::Words(
                match state {
                    CallState::Failed => verbs[0],
                    CallState::Running => verbs[1],
                    CallState::Done => verbs[2],
                }
                .to_string(),
            )
        };
        let (parts, mut outcome) = match self {
            Self::Search(query) => {
                let mut parts = vec![verb([
                    "Search the web",
                    "Searching the web",
                    "Searched the web",
                ])];
                if let Some(query) = query {
                    parts.push(LabelPart::Words("for".to_string()));
                    parts.push(LabelPart::Name(query.clone()));
                }
                let found = if pages > 0 {
                    Some(count_of(pages, "results"))
                } else {
                    // Devin says only how many: "Found 6 results".
                    said_count(tool_call).map(|count| count_of(count, "results"))
                };
                (parts, found)
            }
            Self::Page(url) => (
                vec![
                    verb(["Read", "Reading", "Read"]),
                    LabelPart::Code(without_scheme(url)),
                ],
                None,
            ),
            Self::Find { pattern, url } => (
                vec![
                    verb(["Search", "Searching", "Searched"]),
                    LabelPart::Code(without_scheme(url)),
                    LabelPart::Words("for".to_string()),
                    LabelPart::Name(pattern.clone()),
                ],
                None,
            ),
        };
        match state {
            CallState::Running => outcome = None,
            CallState::Failed => outcome = failure(tool_call),
            CallState::Done if matches!(self, Self::Search(_)) && outcome.is_none() => {
                // The agent kept its results to itself (design/tool-calls-4, topic 7).
                if tool_call.text.iter().all(|text| text.trim().is_empty()) {
                    outcome = Some("results not sent".to_string());
                }
            }
            CallState::Done => {}
        }
        ActionLabel {
            parts,
            detail: None,
            outcome,
        }
    }
}

/// The address in "Fetch https://…", "Open page: …" and the like.
fn url_in_title(title: &str) -> Option<String> {
    title
        .split_whitespace()
        .map(|word| word.trim_matches(['`', '"', '\'', '(', ')', ',']))
        .find(|word| is_link(word))
        .map(str::to_string)
}

fn query_in_title(title: &str) -> Option<String> {
    let query = [
        "Web search: ",
        "Searched web for ",
        "Searching web for ",
        "Search ",
    ]
    .iter()
    .find_map(|prefix| title.strip_prefix(prefix))
    .or_else(|| title.strip_suffix(" on Web"))?;
    let query = query.trim();
    let query = query
        .strip_prefix('"')
        .and_then(|query| query.strip_suffix('"'))
        .unwrap_or(query);
    (!query.is_empty()).then(|| query.to_string())
}

/// How many results a search says it found, when it sent only that.
fn said_count(tool_call: &ToolCall) -> Option<usize> {
    tool_call.text.iter().find_map(|text| {
        let rest = text.trim().strip_prefix("Found ")?;
        let (count, rest) = rest.split_once(' ')?;
        rest.starts_with("result").then(|| count.parse().ok())?
    })
}

/// The pages a search found, each once.
pub(super) fn pages(tool_call: &ToolCall) -> Vec<Page> {
    let mut found: Vec<(String, String)> = Vec::new();
    for text in &tool_call.text {
        match json_in(text) {
            Some(value) => found.extend(pages_in_json(&value)),
            None => found.extend(web_results::in_text(text)),
        }
    }
    found.extend(
        tool_call
            .links
            .iter()
            .filter(|link| is_link(&link.uri))
            .map(|link| (link.name.clone(), link.uri.clone())),
    );
    let mut pages: Vec<Page> = Vec::new();
    for (title, url) in found {
        if pages.iter().any(|page| page.url == url) {
            continue;
        }
        let site = site_of(&url);
        let title = title.trim().trim_start_matches(['#', '>', ' ']).trim();
        pages.push(Page {
            title: if title.is_empty() || is_link(title) {
                without_scheme(&url)
            } else {
                title.to_string()
            },
            url,
            site,
        });
    }
    pages
}

fn pages_in_json(value: &Value) -> Vec<(String, String)> {
    let Some((_, items)) = listed(value) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let url = ["url", "link", "uri", "href"]
                .iter()
                .find_map(|key| text_in(item.get(*key)))
                .filter(|url| is_link(url))?;
            let title = ["title", "name"]
                .iter()
                .find_map(|key| text_in(item.get(*key)))
                .unwrap_or_default();
            Some((title, url))
        })
        .collect()
}

/// The site a page is on: its host, without `www.`.
fn site_of(url: &str) -> String {
    let address = without_scheme(url);
    let host = address
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(&address)
        .to_string();
    host.rsplit('@').next().unwrap_or(&host).to_string()
}

/// What a search wrote beside its results, as Claude's notes on what it found.
pub(super) fn search_notes(text: &str) -> String {
    let notes = web_results::without_results(text);
    notes
        .trim()
        .lines()
        .skip_while(|line| {
            line.trim().is_empty() || line.starts_with("Web search results for query")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// A page's own text: without the line on how it was fetched, the marks around it and the
/// page's front matter.
pub(super) fn page_text(text: &str) -> String {
    let text = commands::output(text);
    let mut body = text.trim();
    if body.starts_with("Fetched http") {
        body = body
            .split_once('\n')
            .map_or("", |(_, rest)| rest)
            .trim_start();
    }
    if let Some(inner) = body.strip_prefix("<fetched-web-content>") {
        body = inner
            .trim_end()
            .strip_suffix("</fetched-web-content>")
            .unwrap_or(inner)
            .trim();
    }
    if let Some(front) = body.strip_prefix("---\n")
        && let Some((matter, rest)) = front.split_once("\n---\n")
        && matter
            .lines()
            .any(|line| line.contains(": ") || line.ends_with(':'))
    {
        body = rest.trim_start();
    }
    body.to_string()
}

/// What a page read opens to.
pub(super) fn page_blocks(tool_call: &ToolCall) -> Vec<Block> {
    tool_call
        .text
        .iter()
        .enumerate()
        .filter(|(_, text)| !page_text(text).is_empty())
        .map(|(part, _)| Block::Markdown(part))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn call(title: &str, kind: acp::ToolKind, input: Value, answer: &str) -> ToolCall {
        ToolCall {
            raw_input: Some(input.to_string()),
            text: (!answer.is_empty())
                .then(|| answer.to_string())
                .into_iter()
                .collect(),
            ..ToolCall::new(
                acp::ToolCallId::new("call"),
                title.to_string(),
                kind,
                acp::ToolCallStatus::Completed,
            )
        }
    }

    fn line(tool_call: &ToolCall) -> String {
        WebCall::of(tool_call)
            .expect("a web call")
            .label(tool_call, pages(tool_call).len())
            .plain_text()
    }

    #[test]
    fn every_agents_search_reads_the_same() {
        let query = "stripe payment element";
        let said = |outcome: &str| format!("Searched the web for {query} · {outcome}");
        let links = r#"[{"title":"Accept a payment","url":"https://docs.stripe.com/a"},{"title":"Forms","url":"https://nextjs.org/b"}]"#;
        let claude = call(
            &format!("Search \"{query}\""),
            acp::ToolKind::Fetch,
            json!({"query": query}),
            &format!(
                "Web search results for query: \"{query}\"\n\nLinks: {links}\n\nThe element takes **cards**."
            ),
        );
        assert_eq!(line(&claude), said("2 results"));
        assert_eq!(
            pages(&claude)
                .into_iter()
                .map(|page| (page.title, page.site))
                .collect::<Vec<_>>(),
            [
                (
                    "Accept a payment".to_string(),
                    "docs.stripe.com".to_string()
                ),
                ("Forms".to_string(), "nextjs.org".to_string()),
            ]
        );
        assert_eq!(
            search_notes(&claude.text[0]),
            "The element takes **cards**."
        );
        let devin = call(
            &format!("Searched web for {query}"),
            acp::ToolKind::Fetch,
            json!({"query": query}),
            &format!("Found 5 result(s) for \"{query}\""),
        );
        assert_eq!(line(&devin), said("5 results"));
        let antigravity = call(
            &format!("\"{query}\" on Web"),
            acp::ToolKind::Search,
            json!({"query": query}),
            "",
        );
        assert_eq!(line(&antigravity), said("results not sent"));
        let codex = call(
            &format!("Web search: {query}"),
            acp::ToolKind::Search,
            json!({"query": query, "action": {"type": "search", "query": query}}),
            "",
        );
        assert_eq!(line(&codex), said("results not sent"));
        // Searching the code is no web search.
        assert!(
            WebCall::of(&call(
                "Search for 'web_routes'",
                acp::ToolKind::Search,
                json!({"query": "web_routes"}),
                ""
            ))
            .is_none()
        );
    }

    #[test]
    fn a_page_reads_by_its_address() {
        let page = call(
            "Fetch https://docs.stripe.com/payments/",
            acp::ToolKind::Fetch,
            json!({"url": "https://docs.stripe.com/payments/", "prompt": "What is it?"}),
            "",
        );
        assert_eq!(line(&page), "Read docs.stripe.com/payments");
        let opened = call(
            "Open page: https://zed.dev",
            acp::ToolKind::Search,
            json!({"query": "", "action": {"type": "openPage", "url": "https://zed.dev"}}),
            "",
        );
        assert_eq!(line(&opened), "Read zed.dev");
        let found = call(
            "Find in page for 'gpui' in https://zed.dev",
            acp::ToolKind::Search,
            json!({"action": {"type": "findInPage", "pattern": "gpui", "url": "https://zed.dev"}}),
            "",
        );
        assert_eq!(line(&found), "Searched zed.dev for gpui");
    }

    #[test]
    fn a_pages_text_is_its_own() {
        let fetched = "Fetched https://a.dev (HTTP 200 OK, text/markdown, 75 characters).\n<fetched-web-content>\n---\ntitle: Pay\n---\n\n# Accept a payment\n\nText\n</fetched-web-content>";
        assert_eq!(page_text(fetched), "# Accept a payment\n\nText");
        assert_eq!(page_text("Plain text\n---\nmore"), "Plain text\n---\nmore");
    }

    #[test]
    fn results_come_in_other_shapes_too() {
        let titles = |answer: &str| {
            pages(&call(
                "WebSearch",
                acp::ToolKind::Fetch,
                json!({"query": "a"}),
                answer,
            ))
            .into_iter()
            .map(|page| page.title)
            .collect::<Vec<_>>()
        };
        assert_eq!(
            titles(
                "Accept a payment (https://docs.stripe.com/a)\nForms (https://nextjs.org/b)\nForms again (https://nextjs.org/b)"
            ),
            ["Accept a payment", "Forms"]
        );
        assert_eq!(
            titles(
                "1. [Accept a payment](https://docs.stripe.com/a)\n- [Forms](https://nextjs.org/b)"
            ),
            ["Accept a payment", "Forms"]
        );
        assert_eq!(
            titles(
                r#"{"results": [{"title": "Forms", "url": "https://nextjs.org/b", "text": "…"}]}"#
            ),
            ["Forms"]
        );
        assert_eq!(titles("See https://nextjs.org for more."), [] as [&str; 0]);
    }
}
