//! Codex's rollouts (t3code's `codexUsage.ts`, ported closely): `token_count` events carry
//! cumulative counters and the last request's, with no model, so the model is carried from
//! the last `turn_context`, and what was counted so far is kept between lines and scans
//! ([`CodexState`]). Counters rewind and restart on resumes and forks, and an interrupted
//! turn can end before its snapshot; each case is handled as t3code does.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Parsed, Speed, Tokens, dedupe_key, timestamp_ms};

/// Lines that carry usage, or the model, tier and session that later usage belongs to.
pub(super) const MARKERS: &[&str] = &[
    "\"token_count\"",
    "\"token_usage_record\"",
    "\"turn_context\"",
    "\"thread_settings_applied\"",
    "\"session_meta\"",
];

/// Forks copy and restamp their parent's history in a burst (gaps of 0 to 40 ms), while a
/// child's own usage follows a model turn (5 s or more).
const FORK_COPY_MAX_GAP_MS: i64 = 1000;

pub(super) fn accepts(name: &str) -> bool {
    name.ends_with(".jsonl") || name.ends_with(".jsonl.zst")
}

/// A request's usage, or a session's so far: input (cache included), cache reads, cache
/// writes, output, reasoning (in output) and the total.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Usage([u64; 6]);

const INPUT: usize = 0;
const CACHED: usize = 1;
const CACHE_WRITE: usize = 2;
const OUTPUT: usize = 3;
const REASONING: usize = 4;
const TOTAL: usize = 5;

impl Usage {
    /// Only usage that adds up: cache within input, reasoning within output, and a total of
    /// at least both.
    fn checked(fields: [u64; 6]) -> Option<Self> {
        (fields[CACHED] + fields[CACHE_WRITE] <= fields[INPUT]
            && fields[REASONING] <= fields[OUTPUT]
            && fields[TOTAL] >= fields[INPUT] + fields[OUTPUT])
            .then_some(Self(fields))
    }

    fn read(value: Option<&Value>) -> Option<Self> {
        let value = value?.as_object()?;
        let field = |name: &str| -> Option<Option<u64>> {
            match value.get(name) {
                None => Some(None),
                Some(value) => value.as_u64().map(Some),
            }
        };
        let input = field("input_tokens")??;
        let output = field("output_tokens")??;
        Self::checked([
            input,
            field("cached_input_tokens")?.unwrap_or(0),
            field("cache_write_input_tokens")?.unwrap_or(0),
            output,
            field("reasoning_output_tokens")?.unwrap_or(0),
            field("total_tokens")?.unwrap_or(input + output),
        ])
    }

    fn sent(&self) -> u64 {
        self.0[INPUT] + self.0[OUTPUT]
    }

    fn plus(previous: Option<Self>, last: &Self) -> Option<Self> {
        let previous = previous.unwrap_or_default();
        Self::checked(std::array::from_fn(|index| {
            previous.0[index] + last.0[index]
        }))
    }

    fn minus(&self, other: &Self) -> Option<Self> {
        let mut fields = [0; 6];
        for (index, field) in fields.iter_mut().enumerate() {
            *field = self.0[index].checked_sub(other.0[index])?;
        }
        Self::checked(fields)
    }

    fn signature(&self) -> String {
        self.0.map(|field| field.to_string()).join(",")
    }
}

/// A request that a `token_usage_record` reported without an id, billed once a snapshot
/// explains it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Unreported {
    timestamp_ms: i64,
    model: String,
    speed: Speed,
    usage: Usage,
}

/// Raised when a change to the parser finds calls in files read already: each is read again
/// from its start. The other agents' calls, and those of files that are gone, stay, which
/// raising the cache's version would drop.
pub(super) const PARSER: u32 = 1;

/// What the parser carries between lines, and between scans of a file that grew.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct CodexState {
    /// The [`PARSER`] that read the file.
    pub parser: u32,
    model: String,
    speed: Speed,
    session: String,
    cwd: Option<String>,
    last_signature: Option<Usage>,
    last_cumulative: Option<Usage>,
    sequence_start: Option<(i64, Usage)>,
    latest_cumulative_at_ms: Option<i64>,
    unreported: Option<Vec<Unreported>>,
    ledger_active: bool,
    saw_session_meta: bool,
    suppressing_fork_copies: bool,
    fork_copy_anchor_ms: i64,
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<Value>,
    #[serde(rename = "type")]
    kind: Option<String>,
    payload: Option<Payload>,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<Value>,
    id: Option<Value>,
    session_id: Option<Value>,
    response_id: Option<Value>,
    model: Option<Value>,
    cwd: Option<Value>,
    thread_settings: Option<Value>,
    forked_from_id: Option<Value>,
    source: Option<Value>,
    info: Option<Value>,
    usage: Option<Value>,
}

fn text(value: &Option<Value>) -> Option<&str> {
    value.as_ref()?.as_str()
}

pub(super) fn parse_line(line: &[u8], state: &mut CodexState, out: &mut Vec<Parsed>) {
    let Ok(line) = serde_json::from_slice::<Line>(line) else {
        return;
    };
    let Some(payload) = line.payload else {
        return;
    };
    let timestamp = line.timestamp.as_ref().and_then(timestamp_ms);
    match line.kind.as_deref() {
        Some("session_meta") => {
            // Only the first: copied ancestors' metas would take the later records for theirs.
            if state.saw_session_meta {
                return;
            }
            state.saw_session_meta = true;
            if let Some(id) = text(&payload.id).or(text(&payload.session_id)) {
                state.session = id.to_string();
            }
            state.cwd = text(&payload.cwd).map(str::to_string);
            if let Some(timestamp) = timestamp
                && is_fork(&payload)
            {
                state.suppressing_fork_copies = true;
                state.fork_copy_anchor_ms = timestamp;
            }
            return;
        }
        Some("turn_context") => {
            state.ledger_active = false;
            if let Some(model) = text(&payload.model) {
                state.model = model.to_string();
            }
            return;
        }
        Some("token_usage_record") => return usage_record(&payload, timestamp, state, out),
        _ => {}
    }
    match text(&payload.kind) {
        Some("thread_settings_applied") => {
            let tier = payload
                .thread_settings
                .as_ref()
                .and_then(|settings| settings.get("service_tier"))
                .and_then(Value::as_str);
            state.speed = match tier {
                Some("priority" | "fast") => Speed::Fast,
                Some("ultrafast") => Speed::Ultrafast,
                _ => Speed::Standard,
            };
        }
        Some("token_count") => token_count(&payload, timestamp, state, out),
        _ => {}
    }
}

/// Requests a ledger reports by id count as they come: snapshots can leave compaction out.
fn usage_record(
    payload: &Payload,
    timestamp: Option<i64>,
    state: &mut CodexState,
    out: &mut Vec<Parsed>,
) {
    let (Some(timestamp), Some(usage)) = (timestamp, Usage::read(payload.usage.as_ref())) else {
        return;
    };
    if state.model.is_empty() || is_fork_copy(state, timestamp) {
        return;
    }
    let unreported = Unreported {
        timestamp_ms: timestamp,
        model: state.model.clone(),
        speed: state.speed,
        usage,
    };
    match text(&payload.response_id).filter(|id| !id.is_empty()) {
        Some(response_id) => {
            let pending = state.unreported.take().unwrap_or_default();
            state.ledger_active = true;
            for request in &pending {
                state.last_cumulative = Usage::plus(state.last_cumulative, &request.usage);
            }
            state.last_cumulative = Usage::plus(state.last_cumulative, &usage);
            date_baseline(state, timestamp);
            for request in &pending {
                out.push(record(state, request, None));
            }
            out.push(record(state, &unreported, Some(response_id)));
        }
        None => {
            state.ledger_active = false;
            state
                .unreported
                .get_or_insert_with(Vec::new)
                .push(unreported);
        }
    }
}

fn token_count(
    payload: &Payload,
    timestamp: Option<i64>,
    state: &mut CodexState,
    out: &mut Vec<Parsed>,
) {
    let Some(info) = payload.info.as_ref().filter(|info| info.is_object()) else {
        return;
    };
    // Codex may send these again once the model or the time is known.
    let Some(timestamp) = timestamp.filter(|_| !state.model.is_empty()) else {
        return;
    };
    let counters = |name: &str| info.get(name).filter(|value| !value.is_null());
    let raw_last = counters("last_token_usage");
    let raw_cumulative = counters("total_token_usage");
    // Limits alone, with nothing counted.
    if raw_last.is_none() && raw_cumulative.is_none() {
        return;
    }
    let last = Usage::read(raw_last);
    let has_cumulative = raw_cumulative.is_some();
    let cumulative = Usage::read(raw_cumulative);

    if is_fork_copy(state, timestamp) {
        // Billed in the parent already, but the child's baseline.
        if let Some(cumulative) = cumulative {
            rebase(state, cumulative, timestamp);
        } else if !has_cumulative
            && let Some(last) = last
            && Some(last) != state.last_signature
        {
            state.last_cumulative = Usage::plus(state.last_cumulative, &last);
            date_baseline(state, timestamp);
        }
        state.last_signature = last;
        return;
    }
    // Snapshots rewind on a resume and leave compaction out; a ledger's requests count.
    if state.ledger_active {
        if let Some(cumulative) = cumulative {
            rebase(state, cumulative, timestamp);
        }
        return;
    }

    let previous = state.last_cumulative;
    let latest_at = state.latest_cumulative_at_ms;
    let pending = state.unreported.clone();
    // A valid snapshot is the next baseline even when the request beside it isn't.
    let unchanged = cumulative.is_some() && cumulative == previous;
    if let Some(cumulative) = cumulative {
        rebase(state, cumulative, timestamp);
        // The last counters again, as Codex sends with a limits' refresh after an interrupted
        // turn: the requests noted since are still to come in the next ones.
        if unchanged {
            state.unreported = pending.clone();
        }
    }
    let Some(last) = last.filter(|_| !has_cumulative || cumulative.is_some()) else {
        return;
    };
    // Counters of nothing report the context's size, not a request.
    if last.sent() == 0 {
        state.last_signature = None;
        return;
    }
    if unchanged {
        return;
    }
    if last.0[TOTAL] != last.sent() {
        return;
    }

    let mut bridged = Vec::new();
    if let Some(cumulative) = cumulative {
        // A session resumed in a new Codex process starts its counters at this request.
        let restarted = cumulative == last;
        let sequence_start = (timestamp, last);
        // Only the same event is a replay; a later request can restart with the same counts.
        if restarted && Some(sequence_start) == state.sequence_start {
            state.last_cumulative = previous;
            state.unreported = pending;
            if latest_at.is_none() {
                state.latest_cumulative_at_ms = None;
            }
            return;
        }
        let lowered = previous
            .is_some_and(|previous| (0..6).any(|index| cumulative.0[index] < previous.0[index]));
        let rewound = lowered && latest_at.is_some_and(|at| timestamp > at);
        let reconciled = match previous {
            Some(previous) if !rewound => cumulative.minus(&previous) == Some(last),
            _ => cumulative.minus(&last).is_some(),
        };
        if !restarted && !reconciled {
            match unreported_requests(previous, &cumulative, &last, pending.as_deref()) {
                Some(requests) => bridged = requests,
                None => {
                    // A snapshot from before the baseline is a replay, not the next one.
                    let replayed = latest_at.is_some_and(|at| {
                        timestamp < at || (timestamp == at && lowered && cumulative.sent() > 0)
                    });
                    if replayed {
                        state.last_cumulative = previous;
                        if pending.is_some() {
                            state.unreported = pending;
                        }
                    }
                    return;
                }
            }
        }
        if restarted {
            state.sequence_start = Some(sequence_start);
        }
    } else {
        if Some(last) == state.last_signature {
            return;
        }
        // Moves the expected totals on, so the same snapshot sent again is stale.
        let Some(advanced) = Usage::plus(previous, &last) else {
            return;
        };
        state.last_cumulative = Some(advanced);
        date_baseline(state, timestamp);
    }
    state.last_signature = Some(last);
    for request in &bridged {
        out.push(record(state, request, None));
    }
    let request = Unreported {
        timestamp_ms: timestamp,
        model: state.model.clone(),
        speed: state.speed,
        usage: last,
    };
    out.push(record(state, &request, None));
}

/// The requests a ledger reported without ids since the last snapshot, when they explain
/// the whole gap to this one, whose last request is the final one's remainder.
fn unreported_requests(
    previous: Option<Usage>,
    cumulative: &Usage,
    last: &Usage,
    pending: Option<&[Unreported]>,
) -> Option<Vec<Unreported>> {
    let (previous, pending) = (previous?, pending?);
    let gap = cumulative.minus(&previous)?;
    let explained = (0..6).all(|index| {
        gap.0[index]
            == pending
                .iter()
                .map(|request| request.usage.0[index])
                .sum::<u64>()
    });
    if !explained {
        return None;
    }
    let (last_request, earlier) = pending.split_last()?;
    let remainder = last_request.usage.minus(last)?;
    let mut requests = earlier.to_vec();
    requests.push(Unreported {
        usage: remainder,
        ..last_request.clone()
    });
    requests.retain(|request| request.usage.sent() > 0);
    Some(requests)
}

/// Every move of the baseline dates it, so an older snapshot sent again later is never taken
/// for a rewind.
fn date_baseline(state: &mut CodexState, timestamp: i64) {
    state.latest_cumulative_at_ms = Some(
        state
            .latest_cumulative_at_ms
            .unwrap_or(timestamp)
            .max(timestamp),
    );
}

/// Zeroed counters rebase, so the sequence start measured against them is forgotten.
fn rebase(state: &mut CodexState, cumulative: Usage, timestamp: i64) {
    state.last_cumulative = Some(cumulative);
    date_baseline(state, timestamp);
    state.unreported = None;
    if cumulative.sent() == 0 {
        state.sequence_start = None;
    }
}

fn is_fork(payload: &Payload) -> bool {
    text(&payload.forked_from_id).is_some()
        || payload
            .source
            .as_ref()
            .and_then(|source| source.pointer("/subagent/thread_spawn/parent_thread_id"))
            .is_some_and(Value::is_string)
}

/// The first usage line past the copied burst ends the suppression for the rest of the file.
fn is_fork_copy(state: &mut CodexState, timestamp: i64) -> bool {
    if !state.suppressing_fork_copies {
        return false;
    }
    if timestamp - state.fork_copy_anchor_ms < FORK_COPY_MAX_GAP_MS {
        state.fork_copy_anchor_ms = timestamp;
        return true;
    }
    state.suppressing_fork_copies = false;
    state.last_signature = None;
    false
}

/// Codex's `input_tokens` include the cache. A request is known by its response's id, else
/// by its session, time and counts, so a rollout copied where it moved counts once.
fn record(state: &CodexState, request: &Unreported, response_id: Option<&str>) -> Parsed {
    let usage = request.usage.0;
    let key = match response_id {
        Some(response_id) => dedupe_key(&["codex", &state.session, response_id]),
        None => dedupe_key(&[
            "codex",
            &state.session,
            &request.timestamp_ms.to_string(),
            &request.usage.signature(),
        ]),
    };
    Parsed {
        timestamp_ms: request.timestamp_ms,
        model: request.model.clone(),
        session: state.session.clone(),
        cwd: state.cwd.clone(),
        tokens: Tokens {
            input: usage[INPUT] - usage[CACHED] - usage[CACHE_WRITE],
            cache_read: usage[CACHED],
            cache_write: usage[CACHE_WRITE],
            cache_write_1h: 0,
            output: usage[OUTPUT],
            reasoning: usage[REASONING],
        },
        reported_cost: None,
        speed: request.speed,
        key,
        calls: 1,
    }
}
