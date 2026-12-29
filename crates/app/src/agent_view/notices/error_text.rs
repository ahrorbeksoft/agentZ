//! An error's words as its callout shows them, as t3code's error banner does
//! (`getThreadErrorBannerMessage`, `ExpandableText`): the message of a JSON error, and
//! whether the text is long enough to be cut at three lines.

use serde_json::Value;

/// How many lines an error shows until it's opened (t3code's `line-clamp-3`).
pub(crate) const ERROR_LINES: usize = 3;

/// About how many characters a line of the callout holds, whatever its width: past three such
/// lines an error is cut, as t3code's `ExpandableText` cuts it at 180 characters.
const LINE_CHARACTERS: usize = 60;

/// What an error that carries JSON says: the message in an API's payload, or an ACP error's
/// words without its data. None for any other text.
pub(crate) fn json_error_message(text: &str) -> Option<String> {
    api_error_message(text).or_else(|| acp_error_message(text))
}

/// An ACP error's words without the data `agent_thread` puts after them ("Quota exceeded
/// ({"poolId": …})"), or what that data says when it has words of its own.
fn acp_error_message(text: &str) -> Option<String> {
    let text = text.trim().strip_suffix(')')?;
    let (words, data) = text.match_indices("({").find_map(|(start, _)| {
        let data: serde_json::Map<String, Value> = serde_json::from_str(&text[start + 1..]).ok()?;
        Some((text[..start].trim(), data))
    })?;
    let said = ["message", "details"]
        .into_iter()
        .filter_map(|key| data.get(key)?.as_str())
        .map(str::trim)
        .find(|said| !said.is_empty())
        .unwrap_or(words);
    (!said.is_empty()).then(|| said.to_string())
}

/// The message of an error that carries a JSON payload (`{"error": {"message": …}}`, as
/// Anthropic's, OpenAI's and Google's APIs answer) with its status when there's one:
/// "Overloaded · 529".
fn api_error_message(text: &str) -> Option<String> {
    let (start, payload) = text
        .match_indices('{')
        .find_map(|(start, _)| Some((start, first_json_value(&text[start..])?)))?;
    let error = payload.get("error")?;
    let message = error.get("message")?.as_str()?.trim();
    if message.is_empty() {
        return None;
    }
    // Google's payload says its status in it; Anthropic's is before it ("API Error: 529 {…").
    let status = error
        .get("code")
        .and_then(Value::as_u64)
        .or_else(|| payload.get("status").and_then(Value::as_u64))
        .filter(|code| is_http_status(*code))
        .or_else(|| status_before(&text[..start]));
    Some(match status {
        Some(status) => format!("{message} · {status}"),
        None => message.to_string(),
    })
}

/// The JSON object at the start of `text`, whatever follows it (a stack trace).
fn first_json_value(text: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(text)
        .into_iter::<Value>()
        .next()?
        .ok()
        .filter(Value::is_object)
}

/// The last HTTP error status among the words before an error's payload.
fn status_before(text: &str) -> Option<u64> {
    text.split(|character: char| !character.is_ascii_digit())
        .filter(|word| word.len() == 3)
        .filter_map(|word| word.parse().ok())
        .rfind(|code| is_http_status(*code))
}

fn is_http_status(code: u64) -> bool {
    (400..600).contains(&code)
}

/// Whether an error shown as `shown` is cut until it's opened: when it's only the message of a
/// longer text, or runs past three lines, its own or those it wraps to.
pub(crate) fn can_expand(text: &str, shown: &str) -> bool {
    let lines = |text: &str| -> usize {
        text.trim()
            .lines()
            .map(|line| line.chars().count().div_ceil(LINE_CHARACTERS).max(1))
            .sum()
    };
    shown != text || lines(text) > ERROR_LINES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_json_error_is_its_message_and_status() {
        let anthropic = "API Error: 529 {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\
                         \"message\":\"Overloaded\"},\"request_id\":\"req_011\"}\n    at \
                         APIClient.makeStatusError (core.js:312:21)";
        assert_eq!(
            json_error_message(anthropic).as_deref(),
            Some("Overloaded · 529")
        );
        let google = "{\"error\":{\"code\":429,\"message\":\"Quota exceeded\",\"status\":\
                      \"RESOURCE_EXHAUSTED\"}}";
        assert_eq!(
            json_error_message(google).as_deref(),
            Some("Quota exceeded · 429")
        );
        let openai = "{\"error\":{\"message\":\"Rate limit reached\",\"code\":\"rate_limit\"}}";
        assert_eq!(
            json_error_message(openai).as_deref(),
            Some("Rate limit reached")
        );
        assert_eq!(json_error_message("API Error: Connection error."), None);
        assert_eq!(json_error_message("{\"message\":\"no error in it\"}"), None);
        assert_eq!(json_error_message("{not json} at line 3"), None);
    }

    #[test]
    fn an_acp_error_is_its_words_without_its_data() {
        let quota = "Quota exceeded ({\"poolId\":\"plan\",\"meterId\":\"five_hour\"})";
        assert_eq!(json_error_message(quota).as_deref(), Some("Quota exceeded"));
        let details = "Internal error ({\"details\":\"The model isn't available (yet)\"})";
        assert_eq!(
            json_error_message(details).as_deref(),
            Some("The model isn't available (yet)")
        );
        assert_eq!(json_error_message("Stopped (signal 9)"), None);
        assert_eq!(json_error_message("Unexpected token ({x})"), None);
    }

    #[test]
    fn long_or_broken_errors_are_cut() {
        assert!(!can_expand("Connection error.", "Connection error."));
        // All of it shows already.
        assert!(!can_expand("one\ntwo", "one\ntwo"));
        assert!(can_expand("one\ntwo\nthree\nfour", "one\ntwo\nthree\nfour"));
        // Two lines, the first of which wraps to three.
        let wrapping = format!("{}\ntwo", "word ".repeat(30));
        assert!(can_expand(&wrapping, &wrapping));
        let long = "word ".repeat(40);
        assert!(can_expand(&long, &long));
        assert!(can_expand("{…}", "Overloaded · 529"));
    }
}
