//! The pages in what a web search answered, as agents write them: Claude Code's "Links: […]",
//! or a line each, "Title (https://…)" or "[Title](https://…)". A window keeps them when it
//! cuts a long answer, since a search's row counts them.

use serde_json::Value;

/// The line Claude Code gives a search's results on, as JSON.
const LINKS: &str = "Links: [";
/// The most results a cut answer keeps, and the longest line of one.
const KEPT_RESULTS: usize = 40;
const RESULT_BYTES: usize = 400;

/// Each result's title and address, in order.
pub fn in_text(text: &str) -> Vec<(String, String)> {
    text.lines().flat_map(results_in).collect()
}

/// The answer without its results.
pub fn without_results(text: &str) -> String {
    text.lines()
        .filter(|line| results_in(line).is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The results alone, a line each, for an answer cut short; `None` when it has none.
pub(super) fn kept(text: &str) -> Option<String> {
    let lines: Vec<String> = in_text(text)
        .into_iter()
        .filter(|(title, url)| title.len() + url.len() <= RESULT_BYTES)
        .take(KEPT_RESULTS)
        .map(|(title, url)| format!("{title} ({url})"))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn results_in(line: &str) -> Vec<(String, String)> {
    let line = line.trim();
    if line.starts_with(LINKS) {
        return links_json(line).unwrap_or_default();
    }
    result(line).into_iter().collect()
}

fn links_json(line: &str) -> Option<Vec<(String, String)>> {
    let json = line.strip_prefix("Links: ")?;
    let Value::Array(links) = serde_json::from_str(json).ok()? else {
        return None;
    };
    Some(
        links
            .iter()
            .filter_map(|link| {
                let url = link.get("url")?.as_str()?.to_string();
                let title = link.get("title").and_then(Value::as_str).unwrap_or(&url);
                Some((title.to_string(), url))
            })
            .collect(),
    )
}

/// A line that's a result and nothing else.
fn result(line: &str) -> Option<(String, String)> {
    let line = unlisted(line);
    // "[Title](https://…)": a title may have brackets of its own.
    if let Some(rest) = line.strip_prefix('[')
        && let Some((title, url)) = rest.rsplit_once("](")
        && let Some(url) = url.strip_suffix(')')
        && is_address(url)
    {
        return Some((title.to_string(), url.to_string()));
    }
    let (title, url) = line
        .rfind(" (http")
        .map(|at| (&line[..at], &line[at + 2..]))?;
    let url = url.strip_suffix(')')?;
    (!title.trim().is_empty() && is_address(url)).then(|| (title.trim().into(), url.into()))
}

/// The line without its bullet or number.
fn unlisted(line: &str) -> &str {
    let bare = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .unwrap_or(line);
    match bare.split_once(". ") {
        Some((number, rest))
            if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            rest.trim_start()
        }
        _ => bare,
    }
}

fn is_address(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_are_found_however_an_agent_lists_them() {
        let claude = concat!(
            "Web search results for query: \"gpui\"\n\n",
            "Links: [{\"title\":\"GPUI\",\"url\":\"https://gpui.rs/\"}]\n\n",
            "GPUI is a UI framework.",
        );
        let gpui = ("GPUI".to_string(), "https://gpui.rs/".to_string());
        assert_eq!(in_text(claude), std::slice::from_ref(&gpui));
        assert!(without_results(claude).ends_with("GPUI is a UI framework."));
        assert!(!without_results(claude).contains("https://"));
        assert_eq!(
            in_text(
                "1. [GPUI](https://gpui.rs/)\n- Zed (2) (https://zed.dev)\nSee (https://no.dev) too"
            ),
            [gpui, ("Zed (2)".to_string(), "https://zed.dev".to_string())]
        );
    }

    #[test]
    fn a_cut_answer_keeps_its_results_alone() {
        assert_eq!(kept("Nothing here"), None);
        assert_eq!(
            kept("Notes\n- GPUI (https://gpui.rs/)\nMore").as_deref(),
            Some("GPUI (https://gpui.rs/)")
        );
    }
}
