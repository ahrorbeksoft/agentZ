//! Claude Code's transcripts, which Qoder writes too (t3code's `claudeUsage.ts`): a JSON line
//! per event, of which the assistant's carry `message.usage`.

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::Value;

use super::{Parsed, Speed, Tokens, dedupe_key, timestamp_ms, token_count};

/// Lines without it carry no usage, so they aren't parsed.
pub(super) const MARKERS: &[&str] = &["\"usage\""];

/// Claude Code's model for local placeholders that never reached the API.
const SYNTHETIC_MODEL: &str = "<synthetic>";

pub(super) fn accepts(name: &str) -> bool {
    name.ends_with(".jsonl")
}

#[derive(Deserialize)]
struct Line<'a> {
    #[serde(rename = "type", borrow)]
    kind: Option<Cow<'a, str>>,
    timestamp: Option<Value>,
    #[serde(rename = "requestId", borrow)]
    request_id: Option<Cow<'a, str>>,
    #[serde(rename = "sessionId", borrow)]
    session_id: Option<Cow<'a, str>>,
    #[serde(borrow)]
    cwd: Option<Cow<'a, str>>,
    #[serde(rename = "costUSD")]
    cost: Option<f64>,
    #[serde(borrow)]
    message: Option<Message<'a>>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(borrow)]
    id: Option<Cow<'a, str>>,
    #[serde(borrow)]
    model: Option<Cow<'a, str>>,
    usage: Option<Value>,
}

/// The calls on one line: the model's own, and each advisor call it made, which runs on
/// another model at its own rates and shows only in `iterations`. A message repeats on
/// every content block it streamed, with the same key, so copies are merged later.
/// `session` names the file's session where a line doesn't.
pub(super) fn parse_line(line: &[u8], session: &str, out: &mut Vec<Parsed>) {
    let Ok(line) = serde_json::from_slice::<Line>(line) else {
        return;
    };
    if line.kind.as_deref() != Some("assistant") {
        return;
    }
    let Some(message) = line.message else {
        return;
    };
    let Some(Value::Object(usage)) = message.usage else {
        return;
    };
    let Some(timestamp_ms) = line.timestamp.as_ref().and_then(timestamp_ms) else {
        return;
    };
    let model = message.model.as_deref().unwrap_or_default();
    if model.is_empty() || model == SYNTHETIC_MODEL {
        return;
    }
    let key = (message.id.is_some() || line.request_id.is_some()).then(|| {
        format!(
            "{}:{}",
            message.id.as_deref().unwrap_or_default(),
            line.request_id.as_deref().unwrap_or_default()
        )
    });
    let session = line.session_id.as_deref().unwrap_or(session).to_string();
    let cwd = line.cwd.map(Cow::into_owned);
    let speed = if usage.get("speed").and_then(Value::as_str) == Some("fast") {
        Speed::Fast
    } else {
        Speed::Standard
    };
    out.push(Parsed {
        timestamp_ms,
        model: model.to_string(),
        session: session.clone(),
        cwd: cwd.clone(),
        tokens: tokens(&usage),
        reported_cost: line.cost.filter(|cost| cost.is_finite()),
        speed,
        key: key.as_deref().map_or(0, |key| dedupe_key(&["claude", key])),
        calls: 1,
    });
    let Some(Value::Array(iterations)) = usage.get("iterations") else {
        return;
    };
    for (index, iteration) in iterations.iter().enumerate() {
        let Value::Object(advisor) = iteration else {
            continue;
        };
        if advisor.get("type").and_then(Value::as_str) != Some("advisor_message") {
            continue;
        }
        let model = advisor
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if model.is_empty() || model == SYNTHETIC_MODEL {
            continue;
        }
        let index = index.to_string();
        out.push(Parsed {
            timestamp_ms,
            model: model.to_string(),
            session: session.clone(),
            cwd: cwd.clone(),
            tokens: tokens(advisor),
            reported_cost: None,
            speed,
            key: key
                .as_deref()
                .map_or(0, |key| dedupe_key(&["claude", key, "advisor", &index])),
            calls: 1,
        });
    }
}

/// Anthropic's `input_tokens` leave out the cache, and its output has thinking in it,
/// unseparated.
fn tokens(usage: &serde_json::Map<String, Value>) -> Tokens {
    let cache_write = token_count(usage.get("cache_creation_input_tokens"));
    let cache_write_1h = token_count(
        usage
            .get("cache_creation")
            .and_then(|split| split.get("ephemeral_1h_input_tokens")),
    );
    Tokens {
        input: token_count(usage.get("input_tokens")),
        cache_read: token_count(usage.get("cache_read_input_tokens")),
        cache_write,
        cache_write_1h: cache_write_1h.min(cache_write),
        output: token_count(usage.get("output_tokens")),
        reasoning: 0,
    }
}
