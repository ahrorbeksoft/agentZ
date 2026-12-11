//! An error's words as its callout shows them, as t3code's error banner does
//! (`getThreadErrorBannerMessage`, `ExpandableText`): the message of a JSON error, and
//! whether the text is long enough to be cut at three lines.

use serde_json::Value;

/// How many lines an error shows until it's opened (t3code's `line-clamp-3`).
pub(crate) const ERROR_LINES: usize = 3;

/// Past this many characters an error is cut too, as t3code's `ExpandableText` cuts it,
/// whatever its width: about three lines of the callout.
const LONG_ERROR_CHARACTERS: usize = 180;

/// The message of an error that carries a JSON payload (`{"error": {"message": …}}`, as
/// Anthropic's, OpenAI's and Google's APIs answer) with its status when there's one:
/// "Overloaded · 529". None for any other text.
pub(crate) fn json_error_message(text: &str) -> Option<String> {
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
/// longer text, has line breaks, or runs past three lines.
pub(crate) fn can_expand(text: &str, shown: &str) -> bool {
    shown != text || text.contains('\n') || text.chars().count() > LONG_ERROR_CHARACTERS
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
    fn long_or_broken_errors_are_cut() {
        assert!(!can_expand("Connection error.", "Connection error."));
        assert!(can_expand("one\ntwo", "one\ntwo"));
        let long = "word ".repeat(40);
        assert!(can_expand(&long, &long));
        assert!(can_expand("{…}", "Overloaded · 529"));
    }
}
