//! Answers from the cache: each call once, the account's before an own home's, in its
//! period, place and price.

use agentz_protocol::usage_stats::{UsagePeriod, UsagePlace};
use projects::ProjectId;

use super::*;

fn claude_line(message: &str, output: u64, time: &str, session: &str, cwd: &str) -> String {
    format!(
        "{{\"type\":\"assistant\",\"sessionId\":\"{session}\",\"cwd\":\"{cwd}\",\"requestId\":\"r-{message}\",\
         \"timestamp\":\"{time}\",\"message\":{{\"id\":\"{message}\",\"model\":\"claude-opus-4-5\",\
         \"usage\":{{\"input_tokens\":1000000,\"output_tokens\":{output}}}}}}}\n"
    )
}

/// The scan of an account's home and the agent's own home, with these lines in each.
fn two_homes(account_lines: &str, own_lines: &str) -> ScanCache {
    let account_home = tempfile::tempdir().expect("temp dir");
    let own_home = tempfile::tempdir().expect("temp dir");
    write(
        &account_home.path().join("-work-app/a.jsonl"),
        account_lines,
    );
    write(&own_home.path().join("-work-app/b.jsonl"), own_lines);
    scan(
        vec![
            source(
                "agent",
                account(1),
                HistoryFormat::ClaudeCode,
                account_home.path(),
            ),
            source(
                "agent",
                UsageAccount::External,
                HistoryFormat::ClaudeCode,
                own_home.path(),
            ),
        ],
        &ScanCache::empty(),
    )
    .cache
}

fn external_plan() -> AnswerPlan {
    AnswerPlan {
        external: BTreeSet::from([agent("agent")]),
        ..answer_plan(december())
    }
}

#[test]
fn a_call_in_both_homes_counts_once_as_the_accounts() {
    let shared = claude_line("m1", 10, "2026-12-05T10:00:00Z", "s1", "/work/app");
    let only_own = claude_line("m2", 20, "2026-12-05T11:00:00Z", "s2", "/work/app");
    let cache = two_homes(&shared, &format!("{shared}{only_own}"));
    let stats = answer(&cache, &external_plan());
    let of =
        |account: UsageAccount| tokens_where(&stats, |bucket| bucket.account == account).output;
    assert_eq!(of(super::account(1)), 10);
    assert_eq!(of(UsageAccount::External), 20);
    // External stays out of the answer unless the agent is named.
    let stats = answer(&cache, &answer_plan(december()));
    assert_eq!(tokens_where(&stats, |_| true).output, 10);
}

#[test]
fn copies_of_a_message_count_at_their_largest() {
    let cache = two_homes(
        &format!(
            "{}{}",
            claude_line("m1", 5, "2026-12-05T10:00:00Z", "s1", "/work/app"),
            claude_line("m1", 50, "2026-12-05T10:00:01Z", "s1", "/work/app")
        ),
        &claude_line("m1", 30, "2026-12-05T10:00:01Z", "s1", "/work/app"),
    );
    let stats = answer(&cache, &external_plan());
    assert_eq!(stats.buckets.len(), 1);
    assert_eq!(stats.buckets[0].tokens.output, 50);
    assert_eq!(stats.buckets[0].calls, 1);
    assert_eq!(stats.buckets[0].account, super::account(1));
    // Priced once: a million input at $5, 50 out at $25 a million.
    assert!((stats.buckets[0].cost_usd - (5.0 + 50.0 * 25e-6)).abs() < 1e-9);
}

#[test]
fn grok_copies_count_at_their_smallest() {
    let home = tempfile::tempdir().expect("temp dir");
    let own = tempfile::tempdir().expect("temp dir");
    let updates = std::fs::read_to_string(fixture("grok/updates.jsonl")).expect("the fixture");
    write(&home.path().join("%2Fwork/grok-s1/updates.jsonl"), &updates);
    // A larger copy of the first turn, from a transcript before Grok split its prompts.
    let larger = updates.replace("\"outputTokens\":60", "\"outputTokens\":600");
    write(&own.path().join("%2Fwork/grok-s1/updates.jsonl"), &larger);
    let cache = scan(
        vec![
            source("agent", account(1), HistoryFormat::Grok, home.path()),
            source(
                "agent",
                UsageAccount::External,
                HistoryFormat::Grok,
                own.path(),
            ),
        ],
        &ScanCache::empty(),
    )
    .cache;
    let stats = answer(&cache, &external_plan());
    let fast = tokens_where(&stats, |bucket| bucket.model == "grok-code-fast-1");
    assert_eq!(fast.output, 60);
    assert_eq!(
        tokens_where(&stats, |bucket| bucket.account == UsageAccount::External).total(),
        0
    );
}

#[test]
fn sessions_belong_to_their_threads_projects_and_folders() {
    let lines = [
        claude_line(
            "m1",
            1,
            "2026-12-05T10:00:00Z",
            "thread-session",
            "/elsewhere",
        ),
        claude_line("m2", 2, "2026-12-05T10:00:00Z", "s2", "/work/app/src"),
        claude_line(
            "m3",
            3,
            "2026-12-05T10:00:00Z",
            "s3",
            "/data/pastures/app/feature-x",
        ),
        claude_line(
            "m4",
            4,
            "2026-12-05T10:00:00Z",
            "s4",
            "/tmp/agentz-title-77",
        ),
        claude_line(
            "m5",
            50,
            "2026-12-05T10:00:00Z",
            "s5",
            "/data/chats/2026-12-05-trip-1",
        ),
        claude_line("m6", 6, "2026-12-05T10:00:00Z", "s6", "/somewhere/else"),
    ]
    .concat();
    let cache = two_homes(&lines, "");
    let plan = AnswerPlan {
        thread_sessions: HashMap::from([(
            (agent("agent"), "thread-session".to_string()),
            ProjectId(7),
        )]),
        folders: vec![(PathBuf::from("/work/app"), ProjectId(3))],
        ..answer_plan(december())
    };
    let stats = answer(&cache, &plan);
    let places: BTreeSet<(UsagePlace, u64)> = stats
        .buckets
        .iter()
        .map(|bucket| (bucket.place.clone(), bucket.tokens.output))
        .collect();
    assert_eq!(
        places,
        BTreeSet::from([
            (UsagePlace::Project(ProjectId(7)), 1),
            // Its folder, and a pasture whose workspace is gone, by its repository's name.
            (UsagePlace::Project(ProjectId(3)), 2 + 3),
            (UsagePlace::ThreadTitles, 4),
            (UsagePlace::Project(ProjectId::CHATS), 50),
            (UsagePlace::NotInProject, 6),
        ])
    );
}

#[test]
fn threads_from_before_accounts_are_external_under_their_project() {
    let cache = two_homes(
        "",
        &claude_line("m1", 10, "2026-12-05T10:00:00Z", "old-thread", "/x"),
    );
    let plan = AnswerPlan {
        thread_sessions: HashMap::from([(
            (agent("agent"), "old-thread".to_string()),
            ProjectId(4),
        )]),
        ..external_plan()
    };
    let stats = answer(&cache, &plan);
    assert_eq!(stats.buckets.len(), 1);
    assert_eq!(stats.buckets[0].account, UsageAccount::External);
    assert_eq!(stats.buckets[0].place, UsagePlace::Project(ProjectId(4)));
}

#[test]
fn a_removed_accounts_calls_say_so() {
    let cache = two_homes(
        &claude_line("m1", 10, "2026-12-05T10:00:00Z", "s1", "/x"),
        "",
    );
    let plan = AnswerPlan {
        accounts: HashMap::new(),
        ..answer_plan(december())
    };
    let stats = answer(&cache, &plan);
    assert_eq!(
        stats.buckets[0].account,
        UsageAccount::Removed(AccountId(1))
    );
}

#[test]
fn days_are_the_time_zones() {
    let cache = two_homes(
        &[
            claude_line("m1", 1, "2026-12-01T20:00:00Z", "s1", "/x"),
            // Before the range in Tashkent (UTC+5), after it in UTC.
            claude_line("m2", 2, "2026-11-30T20:00:00Z", "s1", "/x"),
        ]
        .concat(),
        "",
    );
    let plan = AnswerPlan {
        time_zone: "Asia/Tashkent".into(),
        ..answer_plan(december())
    };
    let stats = answer(&cache, &plan);
    let days: Vec<(&str, u64)> = stats
        .buckets
        .iter()
        .map(|bucket| (bucket.period.day.as_str(), bucket.tokens.output))
        .collect();
    assert_eq!(days, vec![("2026-12-01", 2), ("2026-12-02", 1)]);
    assert_eq!(stats.periods.len(), 10);
    assert_eq!(stats.periods[0].day, "2026-12-01");
    // An unknown zone counts in UTC.
    let plan = AnswerPlan {
        time_zone: "Mars/Olympus_Mons".into(),
        ..answer_plan(december())
    };
    assert_eq!(answer(&cache, &plan).buckets.len(), 1);
}

#[test]
fn the_past_hours_are_counted_by_the_hour() {
    let cache = two_homes(
        &[
            claude_line("m1", 1, "2026-12-10T09:30:00Z", "s1", "/x"),
            claude_line("m2", 2, "2026-12-10T11:59:00Z", "s1", "/x"),
            claude_line("m3", 3, "2026-12-09T11:00:00Z", "s2", "/x"),
        ]
        .concat(),
        "",
    );
    let stats = answer(&cache, &answer_plan(UsageRange::Hours(24)));
    assert_eq!(stats.periods.len(), 24);
    assert_eq!(
        stats.periods.first(),
        Some(&UsagePeriod {
            day: "2026-12-09".into(),
            hour: Some(13)
        })
    );
    let hours: Vec<(Option<u8>, u64)> = stats
        .buckets
        .iter()
        .map(|bucket| (bucket.period.hour, bucket.tokens.output))
        .collect();
    // 25 hours ago is out of the window.
    assert_eq!(hours, vec![(Some(9), 1), (Some(11), 2)]);
}

#[test]
fn sessions_are_counted_apart_from_buckets() {
    let cache = two_homes(
        &[
            claude_line("m1", 1, "2026-12-05T10:00:00Z", "s1", "/x"),
            claude_line("m2", 2, "2026-12-06T10:00:00Z", "s1", "/x"),
            claude_line("m3", 3, "2026-12-06T10:00:00Z", "s2", "/x"),
        ]
        .concat(),
        "",
    );
    let stats = answer(&cache, &answer_plan(december()));
    assert_eq!(stats.sessions.len(), 2);
    let long = stats
        .sessions
        .iter()
        .find(|session| session.periods.len() == 2)
        .expect("the session over two days");
    assert_eq!(long.models, vec!["claude-opus-4-5".to_string()]);
}

#[test]
fn unpriced_models_are_named_for_a_newer_list() {
    let home = tempfile::tempdir().expect("temp dir");
    write(
        &home.path().join("-x/s.jsonl"),
        &claude_line("m1", 1, "2026-12-05T10:00:00Z", "s1", "/x")
            .replace("claude-opus-4-5", "claude-opus-9"),
    );
    let cache = scan(
        vec![source(
            "agent",
            account(1),
            HistoryFormat::ClaudeCode,
            home.path(),
        )],
        &ScanCache::empty(),
    )
    .cache;
    let (stats, unlisted) = super::super::answer(&cache, &answer_plan(december()), &rate_table());
    assert_eq!(stats.buckets[0].unpriced_tokens, 1_000_001);
    assert_eq!(stats.buckets[0].cost_usd, 0.0);
    assert_eq!(unlisted, BTreeSet::from(["claude-opus-9".to_string()]));
}
