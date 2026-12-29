//! Grok's `sessions/<url-encoded folder>/<session>/updates.jsonl`, the ACP updates of each
//! session (t3code's `grokTranscriptUsage.ts`): each turn ends in a `turn_completed` update
//! with its usage, split by model, and its cost.

use serde::Deserialize;
use serde_json::Value;

use super::{Parsed, Speed, Tokens, dedupe_key, token_count};

pub(super) const MARKERS: &[&str] = &["\"turn_completed\""];

/// Grok's costs are in ticks of 10⁻¹⁰ dollars.
const TICKS_PER_DOLLAR: f64 = 10_000_000_000.0;

pub(super) fn accepts(name: &str) -> bool {
    name == "updates.jsonl"
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<Value>,
    params: Option<Params>,
}

#[derive(Deserialize)]
struct Params {
    #[serde(rename = "sessionId")]
    session_id: Option<String>,
    #[serde(rename = "_meta")]
    meta: Option<Value>,
    update: Option<Update>,
}

#[derive(Deserialize)]
struct Update {
    #[serde(rename = "sessionUpdate")]
    session_update: Option<String>,
    prompt_id: Option<String>,
    usage: Option<Value>,
}

struct Totals {
    tokens: Tokens,
    calls: u64,
    cost: Option<f64>,
}

impl Totals {
    /// Grok's `inputTokens` include the cache, as Codex's do.
    fn read(usage: &Value) -> Option<Self> {
        usage.as_object()?;
        let input = token_count(usage.get("inputTokens"));
        let cache_read = token_count(usage.get("cachedReadTokens"));
        let cache_write = token_count(usage.get("cacheCreationTokens"));
        let output = token_count(usage.get("outputTokens"));
        Some(Self {
            tokens: Tokens {
                input: input.saturating_sub(cache_read + cache_write),
                cache_read,
                cache_write,
                cache_write_1h: 0,
                output,
                reasoning: token_count(usage.get("reasoningTokens")).min(output),
            },
            calls: token_count(usage.get("modelCalls")),
            cost: usage
                .get("costUsdTicks")
                .and_then(Value::as_f64)
                .filter(|ticks| ticks.is_finite() && *ticks >= 0.0)
                .map(|ticks| ticks / TICKS_PER_DOLLAR),
        })
    }
}

/// A turn's calls, by model. A model without its own cost gets a share of what the turn's
/// cost leaves, by its tokens. `cwd` is the folder the session's folder is named after.
pub(super) fn parse_line(line: &[u8], cwd: Option<&str>, out: &mut Vec<Parsed>) {
    let Ok(line) = serde_json::from_slice::<Line>(line) else {
        return;
    };
    let Some(params) = line.params else {
        return;
    };
    let Some(update) = params.update else {
        return;
    };
    if update.session_update.as_deref() != Some("turn_completed") {
        return;
    }
    let Some(top) = update.usage.as_ref().and_then(Totals::read) else {
        return;
    };
    let timestamp_ms = params
        .meta
        .as_ref()
        .and_then(|meta| meta.get("agentTimestampMs"))
        .and_then(Value::as_f64)
        .or_else(|| {
            let seconds_or_ms = line.timestamp.as_ref()?.as_f64()?;
            Some(if seconds_or_ms > 1e12 {
                seconds_or_ms
            } else {
                seconds_or_ms * 1000.0
            })
        })
        .filter(|ms| ms.is_finite());
    let Some(timestamp_ms) = timestamp_ms.map(|ms| ms as i64) else {
        return;
    };
    let session = params.session_id.unwrap_or_default();
    let parsed = |model: &str, totals: &Totals, cost: Option<f64>, calls: u64| Parsed {
        timestamp_ms,
        model: model.to_string(),
        session: session.clone(),
        cwd: cwd.map(str::to_string),
        tokens: totals.tokens,
        reported_cost: cost,
        speed: Speed::Standard,
        // Without a prompt id, two updates in the same second can't be told apart.
        key: update.prompt_id.as_deref().map_or(0, |prompt_id| {
            dedupe_key(&[
                "grok",
                &session,
                prompt_id,
                &timestamp_ms.to_string(),
                model,
            ])
        }),
        calls: calls.max(1) as u32,
    };

    let models: Vec<(&str, Totals)> = update
        .usage
        .as_ref()
        .and_then(|usage| usage.get("modelUsage"))
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(model, _)| !model.is_empty())
        .filter_map(|(model, usage)| Some((model.as_str(), Totals::read(usage)?)))
        // A split of zeros says nothing: the turn's own totals count then.
        .filter(|(_, totals)| totals.tokens.total() > 0)
        .collect();
    if models.is_empty() {
        if top.tokens.total() > 0 {
            out.push(parsed("grok", &top, top.cost, top.calls));
        }
        return;
    }
    let mut ticked = 0.0;
    let mut unticked_tokens = 0;
    for (_, totals) in &models {
        match totals.cost {
            Some(cost) => ticked += cost,
            None => unticked_tokens += totals.tokens.total(),
        }
    }
    let remaining = top.cost.map(|cost| (cost - ticked).max(0.0));
    let single = models.len() == 1;
    for (model, totals) in &models {
        let tokens = totals.tokens.total();
        let cost = totals.cost.or_else(|| {
            let remaining = remaining?;
            (unticked_tokens > 0).then(|| remaining * tokens as f64 / unticked_tokens as f64)
        });
        let calls = match totals.calls {
            0 if single => top.calls,
            0 => 1,
            calls => calls,
        };
        out.push(parsed(model, totals, cost, calls));
    }
}

/// The folder a session's folder is named after: its name decoded from a URL's escapes.
pub(super) fn session_folder_cwd(updates: &std::path::Path) -> Option<String> {
    let name = updates.parent()?.parent()?.file_name()?.to_str()?;
    url::form_urlencoded::parse(format!("x={}", name.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, cwd)| cwd.into_owned())
}
