//! Each format's parser over the fixtures.

use super::*;
use crate::usage_history::{Speed, Tokens};

fn model<'a>(file: &'a CachedFile, record: &super::super::Record) -> &'a str {
    &file.models[record.model as usize]
}

#[test]
fn claude_reads_each_call_and_its_advisors_and_leaves_an_unfinished_line() {
    let path = fixture("claude/session.jsonl");
    let file = read(HistoryFormat::ClaudeCode, &path);
    let calls: Vec<(&str, Tokens, Option<f64>, Speed)> = file
        .records
        .iter()
        .map(|record| {
            (
                model(&file, record),
                record.tokens,
                record.reported_cost,
                record.speed,
            )
        })
        .collect();
    let opus_first = Tokens {
        input: 10,
        cache_read: 5000,
        cache_write: 1000,
        cache_write_1h: 600,
        output: 5,
        reasoning: 0,
    };
    assert_eq!(
        calls,
        vec![
            // A message repeats on each content block; both copies are read, to merge later.
            (
                "claude-opus-4-5-20251101",
                opus_first,
                None,
                Speed::Standard
            ),
            (
                "claude-opus-4-5-20251101",
                Tokens {
                    output: 50,
                    ..opus_first
                },
                None,
                Speed::Standard
            ),
            (
                "claude-sonnet-4-5",
                Tokens {
                    input: 20,
                    cache_read: 2000,
                    output: 30,
                    ..Tokens::default()
                },
                None,
                Speed::Fast
            ),
            // The advisor's call is its own, at its model's rates.
            (
                "claude-opus-4-5",
                Tokens {
                    input: 300,
                    output: 40,
                    ..Tokens::default()
                },
                None,
                Speed::Fast
            ),
            // `<synthetic>` is skipped; an older line's cost is kept.
            (
                "claude-mystery-9",
                Tokens {
                    input: 100,
                    output: 100,
                    ..Tokens::default()
                },
                Some(0.5),
                Speed::Standard
            ),
        ]
    );
    assert_eq!(file.records[0].key, file.records[1].key);
    assert_ne!(file.records[2].key, file.records[3].key);
    assert_eq!(file.sessions.len(), 1);
    assert_eq!(file.sessions[0].id, "claude-s1");
    assert_eq!(file.sessions[0].cwd.as_deref(), Some("/work/app"));
    // The last line has no newline yet: the next read starts at it.
    let contents = std::fs::read(&path).expect("the fixture");
    let last_newline = contents
        .iter()
        .rposition(|byte| *byte == b'\n')
        .expect("lines");
    assert_eq!(file.resume.offset, last_newline as u64 + 1);
}

#[test]
fn codex_counts_requests_from_cumulative_counters() {
    let file = read(HistoryFormat::Codex, &fixture("codex/rollout.jsonl"));
    let calls: Vec<(&str, u64, u64, u64, u64)> = file
        .records
        .iter()
        .map(|record| {
            let tokens = record.tokens;
            (
                model(&file, record),
                tokens.input,
                tokens.cache_read,
                tokens.output,
                tokens.reasoning,
            )
        })
        .collect();
    assert_eq!(
        calls,
        vec![
            // Input leaves the cache out; the same snapshot sent twice counts once, and a
            // snapshot of nothing (the context's size) not at all.
            ("gpt-5-codex", 200, 800, 100, 40),
            ("gpt-5-codex", 300, 1700, 200, 60),
            // The model the next turn's context names.
            ("gpt-5", 500, 500, 100, 0),
            // A session resumed in a new process starts its counters again.
            ("gpt-5", 600, 0, 50, 0),
        ]
    );
    assert_eq!(file.sessions[0].id, "codex-s1");
    assert_eq!(file.sessions[0].cwd.as_deref(), Some("/work/app"));
}

#[test]
fn codex_bills_an_interrupted_turns_requests_and_a_ledgers_once() {
    let file = read(
        HistoryFormat::Codex,
        &fixture("codex/rollout-interrupted.jsonl"),
    );
    let inputs: Vec<(u64, u64)> = file
        .records
        .iter()
        .map(|record| (record.tokens.input, record.tokens.output))
        .collect();
    // The two requests reported without ids before the snapshot that explains them, though
    // the last snapshot came once more in between, and
    // the ledger's request, which the snapshot after it doesn't count again.
    assert_eq!(inputs, vec![(100, 10), (200, 20), (300, 30), (50, 5)]);
}

#[test]
fn codex_forks_dont_count_their_parents_history() {
    let file = read(HistoryFormat::Codex, &fixture("codex/rollout-fork.jsonl"));
    let calls: Vec<(u64, u64)> = file
        .records
        .iter()
        .map(|record| (record.tokens.input, record.tokens.output))
        .collect();
    assert_eq!(calls, vec![(500, 50)]);
    // The copied ancestor's meta doesn't take the session.
    assert_eq!(file.sessions[0].id, "codex-fork");
}

#[test]
fn codex_reads_a_compressed_rollout_whole() {
    let dir = tempfile::tempdir().expect("temp dir");
    let plain = std::fs::read(fixture("codex/rollout.jsonl")).expect("the fixture");
    let path = dir
        .path()
        .join("rollout-2026-12-01T09-00-00-codex-s1.jsonl.zst");
    std::fs::write(
        &path,
        zstd::encode_all(plain.as_slice(), 3).expect("compressed"),
    )
    .expect("written");
    let compressed = read(HistoryFormat::Codex, &path);
    let uncompressed = read(HistoryFormat::Codex, &fixture("codex/rollout.jsonl"));
    assert_eq!(compressed.records, uncompressed.records);
    // Read again whole whenever it changes.
    assert_eq!(compressed.resume.offset, 0);
}

#[test]
fn grok_splits_a_turn_by_model_and_shares_its_cost() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir
        .path()
        .join("sessions/%2Fwork%2Fapp/grok-s1/updates.jsonl");
    write(
        &path,
        &std::fs::read_to_string(fixture("grok/updates.jsonl")).expect("the fixture"),
    );
    let file = read(HistoryFormat::Grok, &path);
    let calls: Vec<(&str, u64, u64, u64, u64, Option<f64>, u32)> = file
        .records
        .iter()
        .map(|record| {
            let tokens = record.tokens;
            (
                model(&file, record),
                tokens.input,
                tokens.cache_read,
                tokens.output,
                tokens.reasoning,
                record.reported_cost.map(|cost| (cost * 1e6).round() / 1e6),
                record.calls,
            )
        })
        .collect();
    assert_eq!(
        calls,
        vec![
            ("grok-code-fast-1", 100, 900, 60, 30, Some(0.003), 2),
            // Without its own cost, what the turn's cost leaves.
            ("grok-4-fast", 100, 100, 20, 0, Some(0.002), 1),
            // A turn without a split is the agent's.
            ("grok", 500, 0, 50, 0, None, 1),
            // And so is one whose split says only zeros, with its cost.
            ("grok", 300, 0, 30, 0, Some(0.001), 2),
        ]
    );
    assert_eq!(file.records[0].timestamp_ms, 1_796_119_260_500);
    assert_eq!(file.records[2].timestamp_ms, 1_796_119_320_000);
    assert_eq!(file.sessions[0].cwd.as_deref(), Some("/work/app"));
}

#[test]
fn devin_reads_its_database_on_from_the_last_row() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = dir.path().join(".local/share/devin/cli");
    std::fs::create_dir_all(&folder).expect("the folder");
    let database = folder.join("sessions.db");
    let connection = rusqlite::Connection::open(&database).expect("a database");
    connection
        .execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE sessions (id TEXT PRIMARY KEY, working_directory TEXT, model TEXT,
                 created_at INTEGER, last_activity_at INTEGER, metadata TEXT);
             CREATE TABLE message_nodes (row_id INTEGER PRIMARY KEY AUTOINCREMENT,
                 session_id TEXT, created_at INTEGER, chat_message TEXT);
             INSERT INTO sessions VALUES ('devin-s1', '/work/app', 'swe-2', 0, 0,
                 '{\"total_credit_cost\": 3}');",
        )
        .expect("the tables");
    let add = |created_at: &str, message: serde_json::Value| {
        connection
            .execute(
                "INSERT INTO message_nodes (session_id, created_at, chat_message) \
                 VALUES ('devin-s1', ?1, ?2)",
                (created_at, message.to_string()),
            )
            .expect("a row");
    };
    add(
        "2026-12-01T10:00:00Z",
        serde_json::json!({"role": "user", "content": "hi"}),
    );
    add(
        "2026-12-01T10:00:05Z",
        serde_json::json!({"role": "assistant", "content": "hello", "metadata": {
            "generation_model": "swe-2", "request_id": "r1",
            "metrics": {"input_tokens": 1200, "output_tokens": 40, "cache_read_tokens": 1000,
                "cache_creation_tokens": 100, "context_input_tokens": 1200}}}),
    );
    let sources = vec![source("devin", account(1), HistoryFormat::Devin, &folder)];
    let first = scan(sources.clone(), &ScanCache::empty());
    let file = first.cache.files.values().next().expect("the database");
    assert_eq!(file.last_row, Some(2));
    assert_eq!(
        file.records
            .iter()
            .map(|record| record.tokens)
            .collect::<Vec<_>>(),
        // Its context's input is `input_tokens`, so that takes the cache in.
        vec![Tokens {
            input: 100,
            cache_read: 1000,
            cache_write: 100,
            output: 40,
            ..Tokens::default()
        }]
    );
    assert_eq!(file.sessions[0].cwd.as_deref(), Some("/work/app"));

    add(
        "2026-12-02T10:00:00Z",
        serde_json::json!({"role": "assistant", "metadata": {"request_id": "r2",
            "metrics": {"input_tokens": 50, "output_tokens": 5}}}),
    );
    let second = scan(sources, &first.cache);
    let file = second.cache.files.values().next().expect("the database");
    assert_eq!(file.last_row, Some(3));
    assert_eq!(file.records.len(), 2);
    // A message with no model of its own is its session's.
    assert_eq!(file.models[file.records[1].model as usize], "swe-2");
}
