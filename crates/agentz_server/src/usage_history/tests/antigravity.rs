//! Antigravity's protobuf-in-SQLite conversations, with rows encoded as its client writes
//! them. These are usage metadata only; no conversation text is involved.

use agentz_protocol::usage_stats::SourceStatus;
use rusqlite::{Connection, params};

use super::*;

fn varint(mut number: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let byte = (number % 128) as u8;
        number /= 128;
        bytes.push(byte + if number > 0 { 128 } else { 0 });
        if number == 0 {
            return bytes;
        }
    }
}

fn proto_number(field: u64, value: u64) -> Vec<u8> {
    [varint(field * 8), varint(value)].concat()
}

fn proto_bytes(field: u64, bytes: &[u8]) -> Vec<u8> {
    [
        varint(field * 8 + 2),
        varint(bytes.len() as u64),
        bytes.to_vec(),
    ]
    .concat()
}

fn proto_text(field: u64, value: &str) -> Vec<u8> {
    proto_bytes(field, value.as_bytes())
}

fn write_db(path: &Path, generation_blobs: &[Vec<u8>], step_blobs: &[Vec<u8>]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("the database folder");
    }
    let connection = Connection::open(path).expect("the test database");
    connection
        .execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE gen_metadata (idx INTEGER, data BLOB);
             CREATE TABLE steps (idx INTEGER, metadata BLOB);",
        )
        .expect("the test tables");
    for (idx, blob) in generation_blobs.iter().enumerate() {
        connection
            .execute(
                "INSERT INTO gen_metadata VALUES (?, ?)",
                params![idx as i64, blob],
            )
            .expect("a generation row");
    }
    for (idx, blob) in step_blobs.iter().enumerate() {
        connection
            .execute("INSERT INTO steps VALUES (?, ?)", params![idx as i64, blob])
            .expect("a step row");
    }
}

fn read_database(path: &Path) -> Vec<super::super::Parsed> {
    super::super::antigravity::read(path).expect("the database reads")
}

fn inputs(cache: &ScanCache) -> BTreeSet<u64> {
    cache
        .files
        .values()
        .flat_map(|file| file.records.iter().map(|record| record.tokens.input))
        .collect()
}

#[test]
fn generation_step_and_retry_usage_have_their_own_models_and_one_key() {
    let home = tempfile::tempdir().expect("temp dir");
    let database = home.path().join("session-1.db");
    let stamp = proto_number(1, 1_780_000_000);
    let usage = [
        proto_number(2, 100),
        proto_number(3, 40),
        proto_number(4, 5),
        proto_number(5, 20),
        proto_number(9, 10),
        proto_text(11, "response-1"),
    ]
    .concat();
    let retry = [
        proto_number(1, 1026),
        proto_number(2, 12),
        proto_number(3, 3),
        proto_text(11, "retry-1"),
    ]
    .concat();
    let generation = proto_bytes(
        1,
        &[
            proto_bytes(4, &usage),
            proto_text(19, "Gemini 3 Pro"),
            proto_bytes(9, &proto_bytes(4, &stamp)),
        ]
        .concat(),
    );
    let step = [
        proto_bytes(9, &usage),
        proto_bytes(8, &stamp),
        proto_bytes(28, &proto_bytes(2, &retry)),
    ]
    .concat();
    write_db(&database, &[generation], &[step]);

    let parsed = read_database(&database);
    assert_eq!(parsed.len(), 3);
    let main: Vec<_> = parsed
        .iter()
        .filter(|record| record.model == "gemini-3-pro")
        .collect();
    assert_eq!(main.len(), 2);
    assert_eq!(main[0].key, main[1].key);
    assert_eq!(main[0].timestamp_ms, 1_780_000_000_000);
    assert_eq!(main[0].session, "session-1");
    assert_eq!(main[0].tokens.input, 100);
    assert_eq!(main[0].tokens.cache_read, 20);
    assert_eq!(main[0].tokens.cache_write, 5);
    assert_eq!(main[0].tokens.output, 40);
    assert_eq!(main[0].tokens.reasoning, 10);
    let retry = parsed
        .iter()
        .find(|record| record.model == "claude-opus-4-6")
        .expect("the retry");
    assert_eq!(retry.tokens.input, 12);
}

#[test]
fn a_model_less_step_uses_the_generation_at_its_index() {
    let home = tempfile::tempdir().expect("temp dir");
    let database = home.path().join("model-switch.db");
    let generations: Vec<Vec<u8>> = ["Gemini 3 Pro", "Claude Opus 4.6"]
        .into_iter()
        .map(|name| proto_bytes(1, &proto_text(19, name)))
        .collect();
    let steps: Vec<Vec<u8>> = (0..2)
        .map(|idx| proto_bytes(9, &proto_number(2, 10 + idx)))
        .collect();
    write_db(&database, &generations, &steps);
    let models: Vec<_> = read_database(&database)
        .into_iter()
        .map(|record| record.model)
        .collect();
    assert_eq!(models, vec!["gemini-3-pro", "claude-opus-4-6"]);
}

#[test]
fn model_numbers_have_their_known_names_and_stores_without_usage_are_empty() {
    let home = tempfile::tempdir().expect("temp dir");
    let database = home.path().join("numbered.db");
    let steps = vec![
        proto_bytes(9, &[proto_number(1, 1319), proto_number(2, 11)].concat()),
        proto_bytes(9, &[proto_number(1, 1132), proto_number(2, 12)].concat()),
    ];
    write_db(&database, &[], &steps);
    let models: Vec<_> = read_database(&database)
        .into_iter()
        .map(|record| record.model)
        .collect();
    assert_eq!(
        models,
        vec!["gemini-3.8-flash-medium", "gemini-3.5-flash-high"]
    );

    let summaries = home.path().join("conversation_summaries.db");
    let connection = Connection::open(&summaries).expect("the summaries database");
    connection
        .execute_batch("CREATE TABLE summaries (id INTEGER)")
        .expect("the summaries table");
    drop(connection);
    assert!(read_database(&summaries).is_empty());
}

#[test]
fn a_database_is_scanned_again_after_a_row_arrives() {
    let home = tempfile::tempdir().expect("temp dir");
    let database = home.path().join("session.db");
    let first = proto_bytes(9, &proto_number(2, 10));
    write_db(&database, &[], std::slice::from_ref(&first));
    let sources = vec![source(
        "antigravity-acp",
        UsageAccount::External,
        HistoryFormat::Antigravity,
        home.path(),
    )];
    let scanned = scan(sources.clone(), &ScanCache::empty());
    assert_eq!(inputs(&scanned.cache), BTreeSet::from([10]));
    assert_eq!(scanned.sources[0].status, SourceStatus::Read);

    // The row lands in the WAL, as a running agent's does: the main database stays as it was
    // until a checkpoint, which the last connection's close makes.
    let main_file = || {
        let metadata = std::fs::metadata(&database).expect("the database");
        (metadata.len(), metadata.modified().expect("a time"))
    };
    let scanned_file = main_file();
    let connection = Connection::open(&database).expect("the test database");
    connection
        .execute(
            "INSERT INTO steps VALUES (?, ?)",
            params![1, proto_bytes(9, &proto_number(2, 20))],
        )
        .expect("the new row");
    assert_eq!(main_file(), scanned_file);
    let again = scan(sources, &scanned.cache);
    assert_eq!(inputs(&again.cache), BTreeSet::from([10, 20]));
    drop(connection);
}

/// Reading a conversation leaves nothing beside it, which would also read as a change, and
/// still finds what's only in its WAL.
#[test]
fn a_read_leaves_the_agents_folder_as_it_was() {
    let home = tempfile::tempdir().expect("temp dir");
    // A name with what a URI escapes.
    let database = home.path().join("50% of #1?.db");
    write_db(&database, &[], &[proto_bytes(9, &proto_number(2, 10))]);
    let names = || {
        let entries = std::fs::read_dir(home.path()).expect("the folder");
        entries
            .map(|entry| entry.expect("an entry").file_name())
            .collect::<Vec<_>>()
    };
    let fingerprint = super::super::antigravity::fingerprint(&database);
    assert_eq!(read_database(&database).len(), 1);
    assert_eq!(names(), ["50% of #1?.db"]);
    std::fs::write(home.path().join("50% of #1?.db-wal"), "").expect("an empty WAL");
    assert_eq!(
        super::super::antigravity::fingerprint(&database),
        fingerprint
    );
    std::fs::remove_file(home.path().join("50% of #1?.db-wal")).expect("removed");

    let open = Connection::open(&database).expect("the test database");
    open.execute(
        "INSERT INTO steps VALUES (?, ?)",
        params![1, proto_bytes(9, &proto_number(2, 20))],
    )
    .expect("the new row");
    assert_eq!(read_database(&database).len(), 2);
}
