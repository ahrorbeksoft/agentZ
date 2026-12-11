//! Antigravity's conversation databases (t3code's `antigravityUsageReader.ts`): SQLite
//! stores whose generation and step metadata are small protobuf messages. They carry no
//! message text Stats reads: only the model, time, token counts and request ids. A database
//! is read whole when its main file or WAL changes, since rows are immutable once written.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow};
use regex::Regex;
use rusqlite::{Connection, OpenFlags};

use super::pricing::rate_model_fallback;
use super::{Parsed, Speed, Tokens, dedupe_key};

/// How long a read waits for Antigravity's own writes, which are short.
const BUSY_TIMEOUT: Duration = Duration::from_millis(250);

pub(super) fn accepts(name: &str) -> bool {
    name.ends_with(".db")
}

/// What decides whether a database is read again. New rows can live only in its WAL, whose
/// time and size are as much its state as the main file's; ctime catches a restored mtime.
pub(super) fn fingerprint(path: &Path) -> String {
    fn part(path: &Path) -> String {
        let Ok(metadata) = std::fs::metadata(path) else {
            return "-".to_string();
        };
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_millis());
        #[cfg(unix)]
        let changed = {
            use std::os::unix::fs::MetadataExt as _;
            metadata.ctime().max(0) as u128 * 1000
                + metadata.ctime_nsec().max(0) as u128 / 1_000_000
        };
        #[cfg(not(unix))]
        let changed = 0;
        format!("{}:{modified}:{changed}", metadata.len())
    }
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    format!("{}/{}", part(path), part(Path::new(&wal)))
}

#[derive(Clone, Debug, PartialEq)]
enum FieldValue {
    Number(u64),
    Bytes(Vec<u8>),
}

type Fields = BTreeMap<u64, Vec<FieldValue>>;

fn varint(bytes: &[u8], offset: &mut usize) -> Result<u64> {
    let mut value = 0u64;
    for shift in (0..70).step_by(7) {
        let Some(byte) = bytes.get(*offset).copied() else {
            return Err(anyhow!("truncated protobuf varint"));
        };
        *offset += 1;
        if shift == 63 && byte > 1 {
            return Err(anyhow!("protobuf varint overflows u64"));
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(value);
        }
    }
    Err(anyhow!("protobuf varint is too long"))
}

/// The protobuf fields of one metadata message. Unknown fixed-width fields are skipped;
/// every field Antigravity uses here is a varint or length-delimited.
fn parse_fields(bytes: &[u8]) -> Result<Fields> {
    let mut offset = 0;
    let mut result = Fields::new();
    while offset < bytes.len() {
        let tag = varint(bytes, &mut offset)?;
        let number = tag / 8;
        let wire = tag % 8;
        if number == 0 {
            return Err(anyhow!("protobuf field zero"));
        }
        let value = match wire {
            0 => FieldValue::Number(varint(bytes, &mut offset)?),
            1 | 2 | 5 => {
                let length = match wire {
                    2 => varint(bytes, &mut offset)? as usize,
                    1 => 8,
                    _ => 4,
                };
                if length > bytes.len().saturating_sub(offset) {
                    return Err(anyhow!("truncated protobuf field"));
                }
                let value = bytes[offset..offset + length].to_vec();
                offset += length;
                FieldValue::Bytes(value)
            }
            _ => return Err(anyhow!("unsupported protobuf wire type {wire}")),
        };
        result.entry(number).or_default().push(value);
    }
    Ok(result)
}

fn number_at(fields: &Fields, number: u64) -> u64 {
    match fields.get(&number).and_then(|values| values.first()) {
        Some(FieldValue::Number(value)) => *value,
        _ => 0,
    }
}

fn bytes_at(fields: &Fields, number: u64) -> Option<&[u8]> {
    match fields.get(&number).and_then(|values| values.first()) {
        Some(FieldValue::Bytes(bytes)) => Some(bytes),
        _ => None,
    }
}

fn nested(fields: &Fields, number: u64) -> Result<Fields> {
    match bytes_at(fields, number) {
        Some(bytes) => parse_fields(bytes),
        None => Ok(Fields::new()),
    }
}

fn text_at(fields: &Fields, number: u64) -> String {
    bytes_at(fields, number)
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn timestamp_ms(fields: &Fields) -> Option<i64> {
    let seconds = number_at(fields, 1);
    (seconds > 0).then(|| {
        let milliseconds = seconds.min(i64::MAX as u64 / 1000) as i64 * 1000;
        milliseconds.saturating_add((number_at(fields, 2) / 1_000_000).min(i64::MAX as u64) as i64)
    })
}

static PARENTHESIZED_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*\(([^)]*)\)\s*$").expect("a valid pattern"));
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("a valid pattern"));
static CLAUDE_ORDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^claude-(\d+(?:\.\d+)?)-(sonnet|opus|haiku)").expect("a valid pattern")
});
static CONCRETE_MODEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:gemini-\d|claude-(?:sonnet|opus|haiku)-\d|gpt-)").expect("a valid pattern")
});
static GEMINI3_AGENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^gemini-3-flash-(?:agent(?:-[ab])?|[ab])$").expect("a valid pattern")
});

/// Antigravity's display names as model ids: "Gemini 3.8 Flash High" is
/// `gemini-3.8-flash-high`, and Claude's generation moves behind the family.
fn model_name(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    let lowercase = name.to_lowercase();
    let normalized = PARENTHESIZED_SUFFIX.replace(&lowercase, "-$1").into_owned();
    let normalized = WHITESPACE.replace_all(&normalized, "-");
    if normalized.starts_with("claude-") {
        return CLAUDE_ORDER
            .replace(&normalized, "claude-$2-$1")
            .replace('.', "-");
    }
    normalized.into_owned()
}

fn is_concrete_model(model: &str) -> bool {
    CONCRETE_MODEL.is_match(model) && !GEMINI3_AGENT.is_match(model)
}

/// The model ids Antigravity has used, for rows that carry no name. New names are learned
/// from the same database first; this table is the offline fallback t3code cross-checked
/// against ccusage and agent-cost-dashboard.
fn static_model_name(id: u64) -> Option<&'static str> {
    Some(match id {
        246 => "gemini-2.5-pro",
        312 => "gemini-2.5-flash",
        313 | 329 => "gemini-2.5-flash-thinking",
        330 => "gemini-2.5-flash-lite",
        281 | 282 => "claude-sonnet-4",
        290 | 291 => "claude-opus-4",
        333 | 334 => "claude-sonnet-4-5",
        340 | 341 => "claude-haiku-4-5",
        342 => "gpt-oss-120b-medium",
        1026 => "claude-opus-4-6",
        1035 => "claude-sonnet-4-6",
        1016 | 1036 | 1037 => "gemini-3.1-pro",
        1018 | 1047 | 1084 => "gemini-3-flash-preview",
        1020 => "gemini-3.5-flash-medium",
        1021 => "gemini-3.1-flash-image",
        1050 => "gemini-3.1-flash-lite",
        1071 => "gemini-3.6-flash-high",
        1072 => "gemini-3.6-flash-medium",
        1073 => "gemini-3.6-flash-low",
        1132 | 1133 => "gemini-3.5-flash-high",
        1187 => "gemini-3.5-flash-extra-low",
        1196 | 1266 => "gemini-3.6-flash",
        1298 => "gemini-3.7-flash-high",
        1299 => "gemini-3.7-flash-medium",
        1300 => "gemini-3.7-flash-low",
        1301 => "gemini-3.7-flash-tiered",
        1318 => "gemini-3.8-flash-high",
        1319 => "gemini-3.8-flash-medium",
        1320 => "gemini-3.8-flash-low",
        1322 => "gemini-3.8-flash-tiered",
        1402 => "claude-opus-5-5",
        1417..=1419 => "gemini-4-argon",
        1427 | 1437 => "gemini-4-carbon",
        1525..=1527 => "gemini-4-hydrogen",
        1532 | 1533 => "gemini-4-neon",
        1537 => "gemini-pro-orchestrator-neon",
        1667 => "gemini-pro-orchestrator",
        1669 => "gemini-4-hydrogen-orchestrator",
        1681 => "gemini-pro-orchestrator-argon",
        _ => return None,
    })
}

struct Metadata {
    model: String,
    model_id: u64,
    timestamp_ms: Option<i64>,
    usages: Vec<Fields>,
}

/// One generation or step metadata blob. A retry carries another usage beside the first;
/// its own model id decides which model it belongs to.
fn metadata(bytes: &[u8], step: bool) -> Result<Metadata> {
    let root = parse_fields(bytes)?;
    if !step && bytes_at(&root, 1).is_none() {
        return Err(anyhow!("missing generation metadata"));
    }
    let data = if step { root } else { nested(&root, 1)? };
    let model_fields = if step {
        nested(&data, 24)?
    } else {
        data.clone()
    };
    let mut usages = Vec::new();
    if let Some(usage) = bytes_at(&data, if step { 9 } else { 4 }) {
        usages.push(parse_fields(usage)?);
    }
    let retry_field = if step { 28 } else { 17 };
    for retry in data.get(&retry_field).into_iter().flatten() {
        let FieldValue::Bytes(retry) = retry else {
            return Err(anyhow!("invalid retry metadata"));
        };
        if let Some(usage) = bytes_at(&parse_fields(retry)?, 2) {
            usages.push(parse_fields(usage)?);
        }
    }
    let names = [
        model_name(&text_at(&model_fields, if step { 12 } else { 19 })),
        model_name(&text_at(&model_fields, if step { 8 } else { 21 })),
    ];
    let model = names
        .iter()
        .find(|name| is_concrete_model(name))
        .or_else(|| {
            names.iter().find(|name| {
                !name.is_empty() && !name.starts_with("model_") && !name.starts_with("model-")
            })
        })
        .cloned()
        .unwrap_or_default();
    let timestamp_ms = if step {
        nested(&data, 8)
            .ok()
            .and_then(|fields| timestamp_ms(&fields))
            .or_else(|| {
                nested(&data, 1)
                    .ok()
                    .and_then(|fields| timestamp_ms(&fields))
            })
    } else {
        nested(&data, 9)
            .and_then(|wrapper| nested(&wrapper, 4))
            .ok()
            .and_then(|fields| timestamp_ms(&fields))
    };
    Ok(Metadata {
        model,
        model_id: match number_at(&model_fields, if step { 1 } else { 3 }) {
            0 => usages.first().map_or(0, |usage| number_at(usage, 1)),
            id => id,
        },
        timestamp_ms,
        usages,
    })
}

fn read_metadata(connection: &Connection, table: &str, step: bool) -> Result<Vec<(i64, Metadata)>> {
    let column = if step { "metadata" } else { "data" };
    let mut statement = connection.prepare(&format!(
        "SELECT idx, {column} FROM {table} WHERE {column} IS NOT NULL ORDER BY idx"
    ))?;
    let mut rows = statement.query([])?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        let idx: i64 = row.get(0)?;
        let bytes: Vec<u8> = row.get(1)?;
        entries.push((idx, metadata(&bytes, step)?));
    }
    Ok(entries)
}

fn remember_model(models: &mut HashMap<u64, Option<String>>, id: u64, model: String) {
    if id == 0 || !is_concrete_model(&model) {
        return;
    }
    match models.get_mut(&id) {
        None => {
            models.insert(id, Some(model));
        }
        Some(previous) if previous.as_deref() == Some(model.as_str()) => {}
        Some(previous) => {
            let same_rate = match (previous.as_deref(), Some(model.as_str())) {
                (Some(previous), Some(model)) => rate_model_key(previous) == rate_model_key(model),
                _ => false,
            };
            if !same_rate {
                *previous = None;
            }
        }
    }
}

fn rate_model_key(model: &str) -> String {
    rate_model_fallback(model).unwrap_or_else(|| model.to_string())
}

fn modified_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_millis() as i64)
}

/// Every usage row in one conversation database. Stores that don't have generation or step
/// metadata, such as `conversation_summaries.db`, are not conversations and read as empty.
pub(super) fn read(database: &Path) -> Result<Vec<Parsed>> {
    let connection = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("opening {}", database.display()))?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    let mut statement =
        connection.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
    let mut rows = statement.query([])?;
    let mut tables = Vec::new();
    while let Some(row) = rows.next()? {
        tables.push(row.get::<_, String>(0)?);
    }
    drop(rows);
    drop(statement);
    if !tables.iter().any(|table| table == "gen_metadata")
        && !tables.iter().any(|table| table == "steps")
    {
        return Ok(Vec::new());
    }
    let generations = if tables.iter().any(|table| table == "gen_metadata") {
        read_metadata(&connection, "gen_metadata", false)?
    } else {
        Vec::new()
    };
    let mut trajectory_timestamp = None;
    if tables
        .iter()
        .any(|table| table == "trajectory_metadata_blob")
    {
        let mut statement = connection.prepare("SELECT data FROM trajectory_metadata_blob")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let bytes: Vec<u8> = row.get(0)?;
            if trajectory_timestamp.is_none()
                && let Ok(root) = parse_fields(&bytes)
                && let Ok(time) = nested(&root, 2)
            {
                trajectory_timestamp = timestamp_ms(&time);
            }
        }
    }
    let steps = if tables.iter().any(|table| table == "steps") {
        read_metadata(&connection, "steps", true)?
    } else {
        Vec::new()
    };

    let mut learned_models = HashMap::new();
    for (_, entry) in generations.iter().chain(&steps) {
        if !entry.model.is_empty() {
            remember_model(&mut learned_models, entry.model_id, entry.model.clone());
        }
    }
    let generation_models: HashMap<i64, &Metadata> = generations
        .iter()
        .map(|(idx, entry)| (*idx, entry))
        .collect();
    let session = database
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fallback_timestamp = modified_ms(database);
    let mut parsed = Vec::new();
    for (source, entries) in [("step", &steps), ("generation", &generations)] {
        for (index, (idx, entry)) in entries.iter().enumerate() {
            for (usage_index, usage) in entry.usages.iter().enumerate() {
                let usage_model_id = match number_at(usage, 1) {
                    0 => entry.model_id,
                    id => id,
                };
                let matches = |metadata: &Metadata| {
                    usage_model_id == 0 || metadata.model_id == usage_model_id
                };
                let generation = (source == "step")
                    .then(|| generation_models.get(idx).copied())
                    .flatten();
                let model = if matches(entry) && !entry.model.is_empty() {
                    entry.model.clone()
                } else if generation.is_some_and(|generation| matches(generation)) {
                    generation
                        .map(|generation| generation.model.clone())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let output = number_at(usage, 3)
                    .max(number_at(usage, 9).saturating_add(number_at(usage, 10)));
                let tokens = Tokens {
                    input: number_at(usage, 2),
                    cache_read: number_at(usage, 5),
                    cache_write: number_at(usage, 4),
                    cache_write_1h: 0,
                    output,
                    reasoning: output.min(number_at(usage, 9)),
                };
                if tokens.input == 0
                    && tokens.cache_read == 0
                    && tokens.cache_write == 0
                    && tokens.output == 0
                {
                    continue;
                }
                let keys: Vec<String> = [11, 12, 7]
                    .into_iter()
                    .filter_map(|number| {
                        let id = text_at(usage, number);
                        (!id.is_empty()).then(|| format!("antigravity:{number}:{id}"))
                    })
                    .collect();
                let key = keys.first().cloned().unwrap_or_else(|| {
                    format!("antigravity:{session}:{source}:{index}:{usage_index}")
                });
                let learned = learned_models
                    .get(&usage_model_id)
                    .and_then(|model| model.as_ref());
                let fallback = static_model_name(usage_model_id);
                let model = if is_concrete_model(&model) {
                    model
                } else if let Some(model) = learned {
                    model.clone()
                } else if let Some(model) = fallback {
                    model.to_string()
                } else if !model.is_empty() {
                    model
                } else if usage_model_id > 0 {
                    format!("antigravity-model-{usage_model_id}")
                } else {
                    "antigravity-unknown".to_string()
                };
                parsed.push(Parsed {
                    timestamp_ms: entry
                        .timestamp_ms
                        .or(trajectory_timestamp)
                        .unwrap_or(fallback_timestamp),
                    model,
                    session: session.clone(),
                    cwd: None,
                    tokens,
                    reported_cost: None,
                    speed: Speed::Standard,
                    key: dedupe_key(&[&key]),
                    calls: 1,
                });
            }
        }
    }
    Ok(parsed)
}
