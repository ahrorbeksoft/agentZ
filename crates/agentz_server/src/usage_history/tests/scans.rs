//! Scans of temporary homes: reading on from where a file was read, keeping what was read,
//! and reading a folder that two sources share once.

use agentz_protocol::usage_stats::SourceStatus;

use super::*;

/// A Claude Code line of one call, `output` tokens out, at `time`.
fn claude_line(message: &str, output: u64, time: &str, cwd: &str) -> String {
    format!(
        "{{\"type\":\"assistant\",\"sessionId\":\"s-{message}\",\"cwd\":\"{cwd}\",\"requestId\":\"r-{message}\",\
         \"timestamp\":\"{time}\",\"message\":{{\"id\":\"{message}\",\"model\":\"claude-opus-4-5\",\
         \"usage\":{{\"input_tokens\":1,\"output_tokens\":{output}}}}}}}\n"
    )
}

fn outputs(cache: &ScanCache) -> Vec<u64> {
    let mut outputs: Vec<u64> = cache
        .files
        .values()
        .flat_map(|file| file.records.iter().map(|record| record.tokens.output))
        .collect();
    outputs.sort_unstable();
    outputs
}

fn claude_source(account: UsageAccount, folder: &Path) -> SourcePlan {
    source("claude", account, HistoryFormat::ClaudeCode, folder)
}

#[test]
fn a_file_that_grew_is_read_on_from_where_it_was() {
    let home = tempfile::tempdir().expect("temp dir");
    let path = home.path().join("projects/-work-app/s.jsonl");
    let first = claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app");
    let second = claude_line("m2", 20, "2026-12-09T10:01:00Z", "/work/app");
    write(&path, &format!("{first}{second}"));
    let sources = vec![claude_source(account(1), &home.path().join("projects"))];
    let scanned = scan(sources.clone(), &ScanCache::empty());
    assert_eq!(outputs(&scanned.cache), vec![10, 20]);
    assert_eq!(scanned.sources[0].status, SourceStatus::Read);
    assert_eq!(scanned.sources[0].files, 1);

    // The first line changes in place, far before the bytes the resume point checks, and a
    // line is added: a read that goes on from where it was never sees the change.
    let changed_first = first.replace("\"output_tokens\":10", "\"output_tokens\":99");
    let third = claude_line("m3", 30, "2026-12-09T10:02:00Z", "/work/app");
    write(&path, &format!("{changed_first}{second}{third}"));
    let grown = scan(sources.clone(), &scanned.cache);
    assert_eq!(outputs(&grown.cache), vec![10, 20, 30]);

    // Rewritten shorter, it's read again from its start, with nothing counted twice.
    write(
        &path,
        &claude_line("m9", 90, "2026-12-09T11:00:00Z", "/work/app"),
    );
    let rewritten = scan(sources, &grown.cache);
    assert_eq!(outputs(&rewritten.cache), vec![90]);
}

#[test]
fn a_line_still_being_written_is_read_once_its_done() {
    let home = tempfile::tempdir().expect("temp dir");
    let path = home.path().join("projects/-work-app/s.jsonl");
    let line = claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app");
    let (start, rest) = line.split_at(40);
    write(&path, start);
    let sources = vec![claude_source(account(1), &home.path().join("projects"))];
    let scanned = scan(sources.clone(), &ScanCache::empty());
    assert_eq!(outputs(&scanned.cache), Vec::<u64>::new());
    write(&path, &format!("{start}{rest}"));
    let finished = scan(sources, &scanned.cache);
    assert_eq!(outputs(&finished.cache), vec![10]);
}

#[test]
fn deleted_files_are_kept_until_they_are_92_days_old() {
    let home = tempfile::tempdir().expect("temp dir");
    let path = home.path().join("projects/-work-app/s.jsonl");
    write(
        &path,
        &claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app"),
    );
    let sources = vec![claude_source(account(1), &home.path().join("projects"))];
    let scanned = scan(sources.clone(), &ScanCache::empty());
    std::fs::remove_file(&path).expect("deleted");
    // Claude Code's 30-day cleanup deletes transcripts; what was read of them stays.
    let after_cleanup = scan(sources.clone(), &scanned.cache);
    assert_eq!(outputs(&after_cleanup.cache), vec![10]);
    assert_eq!(after_cleanup.sources[0].files, 1);
    let much_later = scan_at(sources, &after_cleanup.cache, ms("2027-03-15T00:00:00Z"));
    assert!(much_later.cache.files.is_empty());
}

#[test]
fn an_own_home_inside_an_accounts_folder_is_the_accounts() {
    let data = tempfile::tempdir().expect("temp dir");
    let account_home = data.path().join("accounts/claude/1");
    write(
        &account_home.join("projects/-work-app/s.jsonl"),
        &claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app"),
    );
    // A `CLAUDE_CONFIG_DIR` pointing into the account's folder.
    let sources = vec![
        claude_source(account(1), &account_home.join("projects")),
        claude_source(UsageAccount::External, &account_home.join("projects")),
    ];
    let scanned = scan(sources, &ScanCache::empty());
    assert_eq!(outputs(&scanned.cache), vec![10]);
    assert_eq!(scanned.sources[1].status, SourceStatus::SameAs(account(1)));
    assert!(
        scanned
            .cache
            .files
            .values()
            .all(|file| file.account == account(1))
    );
}

#[cfg(unix)]
#[test]
fn an_own_home_holding_an_accounts_folder_leaves_it_to_the_account() {
    let own = tempfile::tempdir().expect("temp dir");
    let projects = own.path().join("projects");
    write(
        &projects.join("-work-app/own.jsonl"),
        &claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app"),
    );
    // An account's history folder that sits inside the own home's.
    let account_folder = projects.join("-work-app/accounts-history");
    write(
        &account_folder.join("-work-app/account.jsonl"),
        &claude_line("m2", 20, "2026-12-09T10:00:00Z", "/work/app"),
    );
    let scanned = scan(
        vec![
            claude_source(account(1), &account_folder),
            claude_source(UsageAccount::External, &projects),
        ],
        &ScanCache::empty(),
    );
    let by_account: Vec<(UsageAccount, u64)> = scanned
        .cache
        .files
        .values()
        .flat_map(|file| {
            file.records
                .iter()
                .map(|record| (file.account.clone(), record.tokens.output))
        })
        .collect();
    assert_eq!(
        by_account.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([(account(1), 20), (UsageAccount::External, 10)])
    );
}

#[cfg(unix)]
#[test]
fn links_to_other_folders_are_not_followed() {
    let home = tempfile::tempdir().expect("temp dir");
    let elsewhere = tempfile::tempdir().expect("temp dir");
    write(
        &elsewhere.path().join("-work-app/s.jsonl"),
        &claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app"),
    );
    let projects = home.path().join("projects");
    std::fs::create_dir_all(&projects).expect("the folder");
    std::os::unix::fs::symlink(elsewhere.path(), projects.join("linked")).expect("a link");
    let scanned = scan(
        vec![claude_source(account(1), &projects)],
        &ScanCache::empty(),
    );
    assert!(scanned.cache.files.is_empty());
}

#[test]
fn title_runs_are_read_apart_from_the_rest_of_an_own_home() {
    let own = tempfile::tempdir().expect("temp dir");
    let projects = own.path().join("projects");
    write(
        &projects.join("-private-tmp-agentz-title-1234/t.jsonl"),
        &claude_line(
            "t1",
            5,
            "2026-12-09T10:00:00Z",
            "/private/tmp/agentz-title-1234",
        ),
    );
    write(
        &projects.join("-work-app/s.jsonl"),
        &claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app"),
    );
    let titles = SourcePlan {
        title_runs: TitleRuns::Only,
        ..claude_source(UsageAccount::ThreadTitles, &projects)
    };
    let external = SourcePlan {
        title_runs: TitleRuns::Skip,
        ..claude_source(UsageAccount::External, &projects)
    };
    // External off: only the titles' sessions are read.
    let off = scan(vec![titles.clone()], &ScanCache::empty());
    assert_eq!(outputs(&off.cache), vec![5]);
    let on = scan(vec![titles.clone(), external], &off.cache);
    let accounts: BTreeSet<(UsageAccount, u64)> = on
        .cache
        .files
        .values()
        .flat_map(|file| {
            file.records
                .iter()
                .map(|record| (file.account.clone(), record.tokens.output))
        })
        .collect();
    assert_eq!(
        accounts,
        BTreeSet::from([
            (UsageAccount::ThreadTitles, 5),
            (UsageAccount::External, 10)
        ])
    );
    // Switched off again, the own home's history goes from the cache.
    let off_again = scan(vec![titles], &on.cache);
    assert_eq!(outputs(&off_again.cache), vec![5]);
}

#[test]
fn a_removed_accounts_history_is_kept() {
    let home = tempfile::tempdir().expect("temp dir");
    write(
        &home.path().join("projects/-work-app/s.jsonl"),
        &claude_line("m1", 10, "2026-12-09T10:00:00Z", "/work/app"),
    );
    let scanned = scan(
        vec![claude_source(account(2), &home.path().join("projects"))],
        &ScanCache::empty(),
    );
    let without = scan(Vec::new(), &scanned.cache);
    assert_eq!(outputs(&without.cache), vec![10]);
}

#[test]
fn missing_folders_say_so() {
    let home = tempfile::tempdir().expect("temp dir");
    let scanned = scan(
        vec![claude_source(account(1), &home.path().join("projects"))],
        &ScanCache::empty(),
    );
    assert_eq!(scanned.sources[0].status, SourceStatus::Missing);
}

#[test]
fn the_cache_survives_saving_and_loading() {
    let home = tempfile::tempdir().expect("temp dir");
    let data = tempfile::tempdir().expect("temp dir");
    write(
        &home.path().join("sessions/2026/12/01/rollout.jsonl"),
        &std::fs::read_to_string(fixture("codex/rollout.jsonl")).expect("the fixture"),
    );
    let scanned = scan(
        vec![source(
            "codex",
            account(1),
            HistoryFormat::Codex,
            &home.path().join("sessions"),
        )],
        &ScanCache::empty(),
    );
    scanned.cache.save(data.path()).expect("saved");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(data.path().join("usage-history.json"))
            .expect("the file")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    assert_eq!(ScanCache::load(data.path()), scanned.cache);
    // One from another version is dropped.
    std::fs::write(
        data.path().join("usage-history.json"),
        r#"{"version": 0, "files": {}}"#,
    )
    .expect("written");
    assert_eq!(ScanCache::load(data.path()), ScanCache::empty());
}

/// Rollouts an older parser read are read again, once, and only those: what was read of a
/// file that's gone since stays.
#[test]
fn rollouts_are_read_again_by_a_newer_parser() {
    let home = tempfile::tempdir().expect("temp dir");
    let rollout = std::fs::read_to_string(fixture("codex/rollout.jsonl")).expect("the fixture");
    let kept = home.path().join("rollout-2026-12-01T09-00-00-kept.jsonl");
    let gone = home.path().join("rollout-2026-12-01T09-00-00-gone.jsonl");
    write(&kept, &rollout);
    write(&gone, &rollout.replace("codex-s1", "codex-gone"));
    let sources = vec![source(
        "codex",
        account(1),
        HistoryFormat::Codex,
        home.path(),
    )];
    let first = scan(sources.clone(), &ScanCache::empty()).cache;
    let calls = |cache: &ScanCache, path: &Path| cache.files[path].records.len();
    assert_eq!((calls(&first, &kept), calls(&first, &gone)), (4, 4));

    // As an older parser left them: with a call it missed, and without its number.
    let mut old = first;
    for file in old.files.values_mut() {
        let file = std::sync::Arc::make_mut(file);
        file.records.pop();
        file.codex = Some(Default::default());
    }
    std::fs::remove_file(&gone).expect("deleted");
    let again = scan(sources, &old).cache;
    assert_eq!((calls(&again, &kept), calls(&again, &gone)), (4, 3));
}
