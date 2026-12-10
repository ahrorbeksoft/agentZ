//! Devin's `sessions.db`, an SQLite database in WAL mode: `sessions` (`id`,
//! `working_directory`, `model`) and `message_nodes` (`row_id`, `session_id`, `created_at`,
//! `chat_message`, JSON whose assistant messages carry `metadata.metrics`). Opened read-only,
//! and read on from the highest row read before. t3code has no reader of it; the fields are
//! the plan's (`design/usage-stats/plan.md` › What each format gives), not checked against a
//! real database yet.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use super::{Parsed, Speed, Tokens, dedupe_key, timestamp_ms, token_count};

/// The database's name in its folder.
pub(super) const DATABASE: &str = "sessions.db";

/// How long a read waits for Devin's own writes, which are short.
const BUSY_TIMEOUT: Duration = Duration::from_millis(250);

pub(super) struct DevinRead {
    pub parsed: Vec<Parsed>,
    /// The highest row read, where the next read goes on from.
    pub last_row: i64,
}

/// The calls in the rows after `after_row`.
pub(super) fn read(database: &Path, after_row: i64) -> Result<DevinRead> {
    let connection = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("opening {}", database.display()))?;
    connection.busy_timeout(BUSY_TIMEOUT)?;

    let mut sessions: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    let mut statement = connection.prepare("SELECT * FROM sessions")?;
    let columns: Vec<String> = statement
        .column_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    let column = |name: &str| columns.iter().position(|column| column == name);
    let (id_column, folder_column, model_column) =
        (column("id"), column("working_directory"), column("model"));
    if let Some(id_column) = id_column {
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let text = |index: Option<usize>| -> Option<String> {
                row.get::<_, Option<String>>(index?).ok().flatten()
            };
            if let Some(id) = text(Some(id_column)) {
                sessions.insert(id, (text(folder_column), text(model_column)));
            }
        }
    }

    let mut statement = connection.prepare(
        "SELECT row_id, session_id, created_at, chat_message FROM message_nodes \
         WHERE row_id > ?1 ORDER BY row_id",
    )?;
    let mut rows = statement.query([after_row])?;
    let mut read = DevinRead {
        parsed: Vec::new(),
        last_row: after_row,
    };
    while let Some(row) = rows.next()? {
        let row_id: i64 = row.get(0)?;
        read.last_row = read.last_row.max(row_id);
        let session: Option<String> = row.get(1).ok().flatten();
        let created_at = match row.get::<_, SqlValue>(2)? {
            SqlValue::Integer(number) => Value::from(number),
            SqlValue::Real(number) => Value::from(number),
            SqlValue::Text(text) => Value::from(text),
            _ => Value::Null,
        };
        let Some(message) = row
            .get::<_, Option<String>>(3)
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        else {
            continue;
        };
        let session = session.unwrap_or_default();
        let (cwd, session_model) = sessions.get(&session).cloned().unwrap_or_default();
        if let Some(parsed) =
            parse_message(&message, &session, cwd, session_model, &created_at, row_id)
        {
            read.parsed.push(parsed);
        }
    }
    Ok(read)
}

fn parse_message(
    message: &Value,
    session: &str,
    cwd: Option<String>,
    session_model: Option<String>,
    created_at: &Value,
    row_id: i64,
) -> Option<Parsed> {
    if message
        .get("role")
        .and_then(Value::as_str)
        .is_some_and(|role| role != "assistant")
    {
        return None;
    }
    let metadata = message.get("metadata")?;
    let metrics = metadata.get("metrics")?.as_object()?;
    let timestamp_ms = metadata
        .get("created_at")
        .and_then(timestamp_ms)
        .or_else(|| timestamp_ms(created_at))?;
    let model = metadata
        .get("generation_model")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or(session_model)
        .filter(|model| !model.is_empty())
        .unwrap_or_else(|| "devin".to_string());
    let input = token_count(metrics.get("input_tokens"));
    let cache_read = token_count(metrics.get("cache_read_tokens"));
    let cache_write = token_count(metrics.get("cache_creation_tokens"));
    // Whether `input_tokens` takes in the cache isn't known yet: where the context's input
    // is just `input_tokens`, it does, as Codex's do.
    let includes_cache = metrics
        .get("context_input_tokens")
        .and_then(Value::as_u64)
        .is_some_and(|context| context == input && input >= cache_read + cache_write);
    let tokens = Tokens {
        input: if includes_cache {
            input - cache_read - cache_write
        } else {
            input
        },
        cache_read,
        cache_write,
        cache_write_1h: 0,
        output: token_count(metrics.get("output_tokens")),
        reasoning: 0,
    };
    if tokens.total() == 0 {
        return None;
    }
    let key = match metadata.get("request_id").and_then(Value::as_str) {
        Some(request_id) => dedupe_key(&["devin", session, request_id]),
        None => dedupe_key(&["devin", session, &row_id.to_string()]),
    };
    Some(Parsed {
        timestamp_ms,
        model,
        session: session.to_string(),
        cwd,
        tokens,
        reported_cost: None,
        speed: Speed::Standard,
        key,
        calls: 1,
    })
}
