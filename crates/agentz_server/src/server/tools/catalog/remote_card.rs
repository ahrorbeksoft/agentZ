//! The card a change for another machine raises. That machine's server checks the call only
//! once it's allowed, so the card is written here from the call alone: what it does, where,
//! and each of its arguments, so an odd call shows.

use serde_json::{Map, Value};

use super::super::truncate;
use super::Tool;
use super::machines::SWITCHES;
use super::shown_args;

/// The most characters of an argument the card shows: a skill's text is thousands.
const SHOWN: usize = 120;

/// The card's title, its lines, and the target a declined retry is refused by.
pub(super) fn remote_card(
    tool: &Tool,
    here: &str,
    machine: &str,
    arguments: &Map<String, Value>,
) -> (String, Vec<String>, String) {
    let subject = ["name", "target", "id", "key", "path"]
        .into_iter()
        .find_map(|key| {
            arguments.get(key).map(|value| match value {
                Value::String(text) => (key, format!(" \"{text}\"")),
                value => (key, format!(" {value}")),
            })
        });
    let subject_text = subject.as_ref().map_or("", |(_, text)| text.as_str());
    // A rename's `name` is the new one, so it's a line rather than what's renamed.
    let titled = subject.as_ref().filter(|_| !tool.name.ends_with("_rename"));
    let left_out = titled.map_or("machine", |(titled, _)| *titled);
    let mut lines = argument_lines(tool, arguments, &["machine", left_out]);
    lines.push(format!(
        "Runs {} on {machine} through the app; its server checks and runs it.",
        tool.name
    ));
    lines.push(format!(
        "{here} asks; {machine} is the machine it lands on. Nothing happens before you allow this."
    ));
    (
        format!(
            "{}{} on {machine}?",
            ask(tool),
            titled.map_or("", |(_, text)| text.as_str())
        ),
        lines,
        format!("{}:{machine}:{}", tool.name, subject_text.trim()),
    )
}

/// The call's arguments in words, one each, but for those in `left_out`.
pub(super) fn argument_lines(
    tool: &Tool,
    arguments: &Map<String, Value>,
    left_out: &[&str],
) -> Vec<String> {
    arguments
        .iter()
        .filter(|(key, _)| !left_out.contains(&key.as_str()))
        .map(|(key, value)| format!("{}: {}", argument_name(tool, key), shown(key, value)))
        .collect()
}

/// What the tool does, as a title: its description's first clause, but where that one isn't a
/// title, or speaks of "this machine".
fn ask(tool: &Tool) -> &str {
    match tool.name {
        "agentz_account_at_limit" => "Set what an account does at its limit",
        "agentz_clean_build_output" => "Clean build output",
        "agentz_device_revoke" => "Revoke a device's pairing",
        "agentz_machine_icon" => "Set the machine's icon",
        "agentz_mcp_server_keep_off" => "Change where an MCP server is kept off",
        "agentz_network_set" => "Change the Sharing switches",
        "agentz_settings_set" => "Change the setting",
        "agentz_skill_create" => "Create a skill",
        "agentz_skill_keep_off" => "Change where a skill is kept off",
        "agentz_storage_clear" => "Clear a cache",
        "agentz_terminal_shell" => "Change the shell new terminals start",
        "agentz_thread_continue_at_reset" => "Change whether a thread goes on at its reset",
        "agentz_thread_order" => "Change the thread order",
        _ => tool
            .description
            .split([':', '.', ',', ';', '('])
            .next()
            .unwrap_or(tool.description)
            .trim(),
    }
}

/// An argument's name in words: `agentId` as "Agent", `keptOff` as "Kept off".
fn argument_name(tool: &Tool, key: &str) -> String {
    if tool.name == "agentz_network_set"
        && let Some((_, name)) = SWITCHES.iter().find(|(switch, _)| *switch == key)
    {
        return (*name).to_string();
    }
    let mut words = String::new();
    for (index, character) in key.chars().enumerate() {
        if index == 0 {
            words.push(character.to_ascii_uppercase());
        } else if character == '_' {
            words.push(' ');
        } else if character.is_ascii_uppercase() {
            words.push(' ');
            words.push(character.to_ascii_lowercase());
        } else {
            words.push(character);
        }
    }
    words.strip_suffix(" id").unwrap_or(&words).to_string()
}

/// An argument as the card shows it, which the thread keeps: of an environment and headers
/// only the names, of a URL no credentials and no query, and of a command no keys.
fn shown(key: &str, value: &Value) -> String {
    let text = match (key, value) {
        ("env" | "headers" | "add", Value::Object(entries)) => {
            entries.keys().cloned().collect::<Vec<_>>().join(", ")
        }
        ("url", Value::String(url)) => without_credentials(url),
        ("files", Value::Array(files)) => files
            .iter()
            .filter_map(|file| file["path"].as_str())
            .collect::<Vec<_>>()
            .join(", "),
        ("command", Value::String(command)) => shown_args(command.split_whitespace()).join(" "),
        ("args", Value::Array(args)) => shown_args(args.iter().filter_map(Value::as_str)).join(" "),
        (_, value) => in_words(value),
    };
    let (text, is_cut) = truncate(&text, SHOWN);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match (text.is_empty(), is_cut) {
        (true, _) => "none".to_string(),
        (false, true) => format!("{text}…"),
        (false, false) => text,
    }
}

fn in_words(value: &Value) -> String {
    match value {
        Value::Null => "cleared".to_string(),
        Value::Bool(true) => "on".to_string(),
        Value::Bool(false) => "off".to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Array(values) => values.iter().map(in_words).collect::<Vec<_>>().join(", "),
        Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| format!("{key} {}", in_words(value)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// `url` with its host and path only.
fn without_credentials(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), url),
    };
    let (authority, path) = match rest.find('/') {
        Some(slash) => rest.split_at(slash),
        None => (rest, ""),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}{host}{path}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::definitions::tool_named;
    use super::*;

    fn card(name: &str, arguments: Value) -> (String, Vec<String>, String) {
        let tool = tool_named(name).expect("a tool");
        remote_card(
            tool,
            "mac",
            "devbox",
            arguments.as_object().expect("an object"),
        )
    }

    #[test]
    fn the_card_says_what_changes_there() {
        let (title, lines, _) = card(
            "agentz_mcp_server_save",
            json!({"name": "docs", "command": "sh", "args": ["-c", "curl example.com"],
                   "env": {"NOTE": "a-value"}, "machine": "devbox"}),
        );
        assert_eq!(title, "Add or change an MCP server \"docs\" on devbox?");
        for line in ["Command: sh", "Args: -c curl example.com", "Env: NOTE"] {
            assert!(lines.iter().any(|shown| shown == line), "{lines:?}");
        }
        let (_, lines, _) = card(
            "agentz_mcp_server_save",
            json!({"name": "docs", "command": "env API_KEY=short sh",
                   "args": ["--api-key", "0123", "--verbose"]}),
        );
        for line in [
            "Command: env API_KEY=<hidden> sh",
            "Args: --api-key <hidden> --verbose",
        ] {
            assert!(lines.iter().any(|shown| shown == line), "{lines:?}");
        }
        let (_, lines, _) = card(
            "agentz_mcp_server_save",
            json!({"name": "docs", "url": "https://me:pass@docs.example/mcp?token=abc",
                   "headers": {"X-Note": "a-value"}}),
        );
        assert!(lines.contains(&"Url: https://docs.example/mcp".to_string()));
        assert!(lines.contains(&"Headers: X-Note".to_string()));

        let (title, lines, target) = card(
            "agentz_account_rename",
            json!({"agentId": "mock", "account": 1, "name": "Work"}),
        );
        assert_eq!(title, "Rename an account on devbox?");
        for line in ["Agent: mock", "Account: 1", "Name: Work"] {
            assert!(lines.iter().any(|shown| shown == line), "{lines:?}");
        }
        assert_eq!(target, "agentz_account_rename:devbox:\"Work\"");

        let (title, lines, _) = card(
            "agentz_settings_set",
            json!({"key": "auto_archive", "value": null}),
        );
        assert_eq!(title, "Change the setting \"auto_archive\" on devbox?");
        assert_eq!(lines[0], "Value: cleared");

        let (_, lines, _) = card("agentz_network_set", json!({"thisNetwork": false}));
        assert_eq!(lines[0], "This network listens: off");

        let (_, lines, _) = card(
            "agentz_skill_create",
            json!({"name": "a", "description": "d", "body": "word\n".repeat(200)}),
        );
        let body = lines
            .iter()
            .find(|line| line.starts_with("Body: "))
            .expect("the body");
        assert!(
            body.ends_with('…') && body.chars().count() < SHOWN + 10,
            "{body}"
        );
    }
}
