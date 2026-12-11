//! Stats against the server: the mock agent writes Claude Code's transcript lines into its
//! account's home as it answers (`MOCK_HISTORY`), and the server counts them. Its own home
//! is a temporary folder, never the user's.

use std::collections::BTreeSet;

use agentz_protocol::usage_stats::{
    ModelPrice, SourceStatus, UsageAccount, UsagePlace, UsageRange, UsageStats, UsageStatsQuery,
};

use super::*;

fn history_description(own_home: &Path) -> crate::AgentDescription {
    crate::AgentDescription {
        normal_home: own_home.to_string_lossy().into_owned(),
        variables: BTreeMap::from([("MOCK_HISTORY".into(), "1".into())]),
        history: Some(crate::accounts::HistoryFiles {
            format: crate::accounts::HistoryFormat::ClaudeCode,
            folder: "projects".into(),
            title_runs: false,
        }),
        ..mock_accounts()
    }
}

fn today() -> String {
    jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date()
        .to_string()
}

fn query(external: &[&str], refresh: bool) -> UsageStatsQuery {
    UsageStatsQuery {
        range: UsageRange::Days {
            since: today(),
            until: today(),
        },
        time_zone: "UTC".into(),
        external: external
            .iter()
            .map(|agent| AgentId::new(agent.to_string()))
            .collect(),
        refresh,
    }
}

impl TestClient {
    async fn usage_stats(&mut self, query: UsageStatsQuery) -> UsageStats {
        match self.ok(Request::UsageStats(query)).await {
            Response::UsageStats(stats) => stats,
            response => panic!("unexpected response: {response:?}"),
        }
    }
}

fn calls_of(stats: &UsageStats, account: &UsageAccount) -> u64 {
    stats
        .buckets
        .iter()
        .filter(|bucket| bucket.account == *account)
        .map(|bucket| bucket.calls)
        .sum()
}

/// A line of the mock's own home, as a `claude` run outside agentZ would leave.
fn own_line(message: &str) -> String {
    let now = jiff::Timestamp::now().to_string();
    format!(
        "{{\"type\":\"assistant\",\"sessionId\":\"outside\",\"cwd\":\"/elsewhere\",\
         \"requestId\":\"r-{message}\",\"timestamp\":\"{now}\",\"message\":{{\"id\":\"{message}\",\
         \"model\":\"sonnet\",\"usage\":{{\"input_tokens\":10,\"output_tokens\":5}}}}}}\n"
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn stats_count_an_accounts_turns_under_their_project() {
    let Some(command) = mock_agent() else {
        return;
    };
    let own_home = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        history_description(own_home.path()),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    assert!(
        client
            .welcome
            .capabilities
            .iter()
            .any(|capability| capability == agentz_protocol::CAPABILITY_USAGE_STATS)
    );
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    prompt_and_wait(&mut client, thread_id, "hello").await;
    let project_id = client
        .project_thread(thread_id)
        .expect("the thread")
        .project_id;

    let stats = client.usage_stats(query(&[], false)).await;
    assert_eq!(stats.machine_id, client.welcome.machine.id);
    // The menu's External switch names the folder it would read, though it's off.
    assert_eq!(stats.external_homes.len(), 1);
    assert_eq!(stats.scanning, None);
    assert_eq!(stats.buckets.len(), 1);
    let bucket = &stats.buckets[0];
    assert_eq!(bucket.account, UsageAccount::Account(AccountId(1)));
    assert_eq!(bucket.place, UsagePlace::Project(project_id));
    assert_eq!(bucket.model, "sonnet");
    assert_eq!(bucket.tokens.input, 1000);
    assert_eq!(bucket.tokens.cache_read, 2000);
    assert_eq!(bucket.tokens.output, 100);
    assert_eq!(bucket.period.day, today());
    // "sonnet" alone names no generation, so it has no published price.
    assert_eq!(bucket.unpriced_tokens, 3100);
    assert_eq!(stats.sessions.len(), 1);
    let source = stats
        .sources
        .iter()
        .find(|source| source.account == UsageAccount::Account(AccountId(1)))
        .expect("the account's source");
    assert_eq!(source.status, SourceStatus::Read);
    assert_eq!(source.files, 1);
    // The own home isn't read with External off.
    assert!(
        !stats
            .sources
            .iter()
            .any(|source| source.account == UsageAccount::External)
    );

    // Set Price, kept on the machine: the next answer prices with it.
    client
        .ok(Request::SetModelPrice {
            model: "sonnet".into(),
            price: Some(ModelPrice::PerMillion {
                input: 1.0,
                output: 10.0,
                cache_read: Some(0.1),
                cache_write: None,
            }),
        })
        .await;
    prompt_and_wait(&mut client, thread_id, "hello again").await;
    // Within the minute an answer comes from the last scan; Refresh scans again, reading
    // on from where the transcript was read.
    let cached = client.usage_stats(query(&[], false)).await;
    assert_eq!(calls_of(&cached, &UsageAccount::Account(AccountId(1))), 1);
    let refreshed = client.usage_stats(query(&[], true)).await;
    assert_eq!(
        calls_of(&refreshed, &UsageAccount::Account(AccountId(1))),
        2
    );
    let cost: f64 = refreshed.buckets.iter().map(|bucket| bucket.cost_usd).sum();
    // Twice 1,000 in at $1, 2,000 read at $0.10 and 100 out at $10, per million.
    assert!(
        (cost - 2.0 * (0.001 + 0.0002 + 0.001)).abs() < 1e-9,
        "{cost}"
    );
    assert!(refreshed.prices.set.contains_key("sonnet"));
    assert!(server.data_dir.path().join("model-prices.json").exists());
    // The scan is kept for the next start.
    client
        .wait_until(|_| server.data_dir.path().join("usage-history.json").exists())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn external_is_read_only_while_named_and_never_counts_an_account_twice() {
    let Some(command) = mock_agent() else {
        return;
    };
    let own_home = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        history_description(own_home.path()),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    prompt_and_wait(&mut client, thread_id, "hello").await;

    // The own home holds a call of its own, and a copy of the account's transcript, as a
    // session copied by hand would.
    let account_projects = account_home(server.data_dir.path(), AccountId(1)).join("projects");
    let own_projects = own_home.path().join("projects");
    write_copy(&account_projects, &own_projects.join("copied"));
    let outside = own_projects.join("-elsewhere/outside.jsonl");
    std::fs::create_dir_all(outside.parent().expect("a folder")).expect("the folder");
    std::fs::write(&outside, own_line("m-outside")).expect("written");

    let off = client.usage_stats(query(&[], true)).await;
    assert_eq!(calls_of(&off, &UsageAccount::External), 0);
    assert_eq!(calls_of(&off, &UsageAccount::Account(AccountId(1))), 1);

    let on = client.usage_stats(query(&["mock"], true)).await;
    assert_eq!(calls_of(&on, &UsageAccount::External), 1);
    assert_eq!(calls_of(&on, &UsageAccount::Account(AccountId(1))), 1);
    let external = on
        .sources
        .iter()
        .find(|source| source.account == UsageAccount::External)
        .expect("the own home's source");
    assert_eq!(external.status, SourceStatus::Read);
    assert_eq!(external.folder, own_projects);
    let place = on
        .buckets
        .iter()
        .find(|bucket| bucket.account == UsageAccount::External)
        .map(|bucket| bucket.place.clone());
    assert_eq!(place, Some(UsagePlace::NotInProject));

    // Switched off, its history leaves the cache with the next scan.
    let off_again = client.usage_stats(query(&[], true)).await;
    assert_eq!(calls_of(&off_again, &UsageAccount::External), 0);
    // The scan's answer comes before its cache write lands, and no event follows the write.
    let written = tokio::time::timeout(TIMEOUT, async {
        loop {
            if std::fs::read_to_string(server.data_dir.path().join("usage-history.json"))
                .is_ok_and(|cache| !cache.contains("External"))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(written.is_ok(), "the scan cache still counts the own home");
}

/// Copies every transcript under `from` into `to`, keeping their names.
fn write_copy(from: &Path, to: &Path) {
    let mut found = BTreeSet::new();
    let mut folders = vec![from.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("the folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.insert(path);
            }
        }
    }
    assert!(!found.is_empty(), "the account has a transcript");
    for path in found {
        let target = to.join(path.strip_prefix(from).expect("inside"));
        std::fs::create_dir_all(target.parent().expect("a folder")).expect("the folder");
        std::fs::copy(&path, &target).expect("copied");
    }
}

/// One Codex request at `time`, in the rollout format's cumulative counters.
fn codex_rollout(session: &str, time: &str, input: u64, cached: u64, output: u64) -> String {
    let usage = json!({
        "input_tokens": input,
        "cached_input_tokens": cached,
        "output_tokens": output,
        "reasoning_output_tokens": 0,
        "total_tokens": input + output,
    });
    [
        json!({
            "timestamp": time,
            "type": "session_meta",
            "payload": {"id": session, "cwd": "/elsewhere"},
        }),
        json!({
            "timestamp": time,
            "type": "turn_context",
            "payload": {"model": "gpt-5-codex"},
        }),
        json!({
            "timestamp": time,
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {"total_token_usage": usage, "last_token_usage": usage},
            },
        }),
    ]
    .into_iter()
    .map(|line| line.to_string() + "\n")
    .collect()
}

/// An Antigravity step-only database with one usage of `input` tokens (small enough for
/// the one-byte protobuf varints the test uses).
fn antigravity_step_db(path: &Path, input: u8) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    let connection = rusqlite::Connection::open(path).expect("the database");
    connection
        .execute_batch("CREATE TABLE steps (idx INTEGER, metadata BLOB)")
        .expect("the steps table");
    connection
        .execute(
            "INSERT INTO steps VALUES (?, ?)",
            rusqlite::params![0, vec![74, 2, 16, input]],
        )
        .expect("a step row");
}

#[tokio::test(flavor = "multi_thread")]
async fn external_reads_homes_of_agents_agentz_does_not_run_and_codexs_archive() {
    let Some(command) = mock_agent() else {
        return;
    };
    let own_home = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        history_description(own_home.path()),
    ) else {
        return;
    };
    // The tests' user home is the data directory. Codex and Grok aren't installed in
    // agentZ here, but their CLIs' own histories are work outside agentZ all the same.
    let cli_home = server.data_dir.path();
    let now = jiff::Timestamp::now();
    let time = now.to_string();
    let codex_sessions = cli_home.join(".codex/sessions");
    let codex_archived = cli_home.join(".codex/archived_sessions");
    std::fs::create_dir_all(&codex_sessions).expect("sessions");
    std::fs::create_dir_all(&codex_archived).expect("archived");
    std::fs::write(
        codex_sessions.join("rollout-live.jsonl"),
        codex_rollout("codex-live", &time, 1_000, 800, 100),
    )
    .expect("live rollout");
    std::fs::write(
        codex_archived.join("rollout-archived.jsonl"),
        codex_rollout("codex-archived", &time, 100, 80, 10),
    )
    .expect("archived rollout");
    let grok_session = cli_home.join(".grok/sessions/%2Felsewhere/grok-out");
    std::fs::create_dir_all(&grok_session).expect("grok session");
    let now_ms = now.as_millisecond();
    std::fs::write(
        grok_session.join("updates.jsonl"),
        json!({
            "timestamp": now_ms,
            "params": {
                "sessionId": "grok-out",
                "_meta": {"agentTimestampMs": now_ms},
                "update": {
                    "sessionUpdate": "turn_completed",
                    "prompt_id": "p-out",
                    "usage": {
                        "inputTokens": 1100,
                        "cachedReadTokens": 1000,
                        "outputTokens": 50,
                        "modelCalls": 1,
                        "modelUsage": {
                            "grok-4.7": {
                                "inputTokens": 1100,
                                "cachedReadTokens": 1000,
                                "outputTokens": 50,
                                "modelCalls": 1,
                            },
                        },
                    },
                },
            },
        })
        .to_string()
            + "\n",
    )
    .expect("grok updates");

    let mut client = server.connect().await;
    let stats = client.usage_stats(query(&["mock"], true)).await;
    let calls = |agent: &str| -> u64 {
        stats
            .buckets
            .iter()
            .filter(|bucket| bucket.agent == AgentId::new(agent))
            .filter(|bucket| bucket.account == UsageAccount::External)
            .map(|bucket| bucket.calls)
            .sum()
    };
    // Two Codex requests: one still in sessions, one moved to archived_sessions.
    assert_eq!(calls("codex-acp"), 2);
    assert_eq!(calls("grok-build"), 1);
    for folder in [codex_sessions, codex_archived] {
        assert!(
            stats.sources.iter().any(|source| {
                source.agent == AgentId::new("codex-acp")
                    && source.account == UsageAccount::External
                    && source.folder == folder
                    && source.status == SourceStatus::Read
            }),
            "missing Codex source {folder:?}: {:?}",
            stats.sources
        );
    }
    assert!(
        stats.sources.iter().any(|source| {
            source.agent == AgentId::new("grok-build")
                && source.account == UsageAccount::External
                && source.status == SourceStatus::Read
        }),
        "missing Grok source: {:?}",
        stats.sources
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn external_reads_t3codes_antigravity_profiles() {
    let Some(command) = mock_agent() else {
        return;
    };
    let own_home = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        history_description(own_home.path()),
    ) else {
        return;
    };
    // T3 Code's isolated Antigravity profiles are outside the CLI's shared home too.
    let profile = server
        .data_dir
        .path()
        .join(".t3/userdata/providers/antigravity/profile-one");
    antigravity_step_db(
        &profile.join("antigravity-acp/conversations/session.db"),
        20,
    );
    // Antigravity's own data dir can be outside `.gemini` altogether.
    let data_home = server.data_dir.path().join(".config/antigravity");
    antigravity_step_db(&data_home.join("conversations/direct.db"), 30);

    let mut client = server.connect().await;
    let stats = client.usage_stats(query(&["mock"], true)).await;
    let calls = stats
        .buckets
        .iter()
        .filter(|bucket| bucket.agent == AgentId::new("antigravity-acp"))
        .filter(|bucket| bucket.account == UsageAccount::External)
        .map(|bucket| bucket.calls)
        .sum::<u64>();
    assert_eq!(calls, 2);
    assert!(
        stats.sources.iter().any(|source| {
            source.agent == AgentId::new("antigravity-acp")
                && source.account == UsageAccount::External
                && source.folder == profile.join("antigravity-acp")
                && source.status == SourceStatus::Read
        }),
        "missing T3 Antigravity profile source: {:?}",
        stats.sources
    );
    assert!(
        stats.sources.iter().any(|source| {
            source.agent == AgentId::new("antigravity-acp")
                && source.account == UsageAccount::External
                && source.folder == data_home
                && source.status == SourceStatus::Read
        }),
        "missing Antigravity data-home source: {:?}",
        stats.sources
    );
}
