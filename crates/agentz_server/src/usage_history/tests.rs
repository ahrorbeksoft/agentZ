//! The history readers over made-up files in `fixtures/` and temporary homes, never an
//! agent's real one. The helpers are here; the tests are by topic in `tests/`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{
    PriceSource, UsageAccount, UsageBucket, UsageRange, UsageStats, UsageTokens,
};
use projects::AccountId;

use super::files::{FileIdentity, Found};
use super::pricing::RateTable;
use super::scan::Progress;
use super::scan_cache::CachedFile;
use super::{AnswerPlan, ScanCache, ScanPlan, SourcePlan, TitleRuns, parse_time};
use crate::accounts::HistoryFormat;

mod answers;
mod antigravity;
mod parsers;
mod pricing;
mod scans;

/// The time the tests' scans and answers take for now.
const NOW: &str = "2026-12-10T12:00:00Z";

fn now_ms() -> i64 {
    ms(NOW)
}

fn ms(time: &str) -> i64 {
    parse_time(time).expect("a valid time")
}

fn fixture(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/usage_history/fixtures")
        .join(path)
}

fn agent(id: &str) -> AgentId {
    AgentId::new(id.to_string())
}

fn source(
    agent_id: &str,
    account: UsageAccount,
    format: HistoryFormat,
    folder: &Path,
) -> SourcePlan {
    SourcePlan {
        agent: agent(agent_id),
        account,
        format,
        folder: folder.to_path_buf(),
        title_runs: TitleRuns::All,
    }
}

fn account(id: u64) -> UsageAccount {
    UsageAccount::Account(AccountId(id))
}

/// One file read whole, as its source's scan would.
fn read(format: HistoryFormat, path: &Path) -> CachedFile {
    let metadata = std::fs::metadata(path).expect("the fixture");
    let found = Found {
        path: path.to_path_buf(),
        identity: FileIdentity::of(path, &metadata),
    };
    super::scan::read_file(
        &source("agent", account(1), format, Path::new("/")),
        &found,
        None,
    )
    .expect("reads")
}

fn scan(sources: Vec<SourcePlan>, previous: &ScanCache) -> super::scan::Scanned {
    scan_at(sources, previous, now_ms())
}

fn scan_at(sources: Vec<SourcePlan>, previous: &ScanCache, now_ms: i64) -> super::scan::Scanned {
    let plan = ScanPlan { sources, now_ms };
    super::scan(&plan, previous, &Progress::default(), &mut |_| {})
}

/// LiteLLM-shaped prices for the tests, each a made-up number per million tokens.
fn rate_table() -> RateTable {
    RateTable::parse(&serde_json::json!({
        "claude-opus-4-5": {
            "input_cost_per_token": 5e-6,
            "output_cost_per_token": 2.5e-5,
            "cache_read_input_token_cost": 5e-7,
            "cache_creation_input_token_cost": 6.25e-6,
            "cache_creation_input_token_cost_above_1hr": 1e-5,
            "provider_specific_entry": {"fast": 6}
        },
        "anthropic/claude-sonnet-4-5": {
            "input_cost_per_token": 3e-6,
            "output_cost_per_token": 1.5e-5,
            "cache_read_input_token_cost": 3e-7,
            "input_cost_per_token_above_200k_tokens": 6e-6,
            "output_cost_per_token_above_200k_tokens": 2.25e-5
        },
        "openrouter/anthropic/claude-sonnet-4-5": {
            "input_cost_per_token": 9e-6,
            "output_cost_per_token": 9e-5
        },
        "gpt-5-codex": {
            "input_cost_per_token": 1.25e-6,
            "output_cost_per_token": 1e-5,
            "cache_read_input_token_cost": 1.25e-7,
            "input_cost_per_token_priority": 2.5e-6,
            "output_cost_per_token_priority": 2e-5
        },
        "xai/grok-code-fast-1": {
            "input_cost_per_token": 2e-7,
            "output_cost_per_token": 1.5e-6,
            "cache_read_input_token_cost": 2e-8
        },
        "xai/grok-4.7": {
            "input_cost_per_token": 3e-7,
            "output_cost_per_token": 2e-6
        },
        "gemini/gemini-4-neon": {
            "input_cost_per_token": 4e-7,
            "output_cost_per_token": 3e-6
        },
        "claude-opus-5-5": {
            "input_cost_per_token": 6e-6,
            "output_cost_per_token": 3e-5
        },
        "no-output-model": {"input_cost_per_token": 1e-6}
    }))
}

fn answer_plan(range: UsageRange) -> AnswerPlan {
    AnswerPlan {
        range,
        time_zone: "UTC".into(),
        external: BTreeSet::new(),
        machine_id: "machine-1".into(),
        read_at: SystemTime::UNIX_EPOCH,
        scanning: None,
        sources: Vec::new(),
        now_ms: now_ms(),
        accounts: HashMap::from([(agent("agent"), HashSet::from([AccountId(1)]))]),
        thread_sessions: HashMap::new(),
        folders: Vec::new(),
        data_dir: PathBuf::from("/data"),
        set_prices: BTreeMap::new(),
        price_source: PriceSource::BuiltIn,
        prices_updated_at: SystemTime::UNIX_EPOCH,
    }
}

fn december() -> UsageRange {
    UsageRange::Days {
        since: "2026-12-01".into(),
        until: "2026-12-10".into(),
    }
}

fn answer(cache: &ScanCache, plan: &AnswerPlan) -> UsageStats {
    super::answer(cache, plan, &rate_table()).0
}

/// The tokens of the buckets `keep` takes, added up.
fn tokens_where(stats: &UsageStats, keep: impl Fn(&UsageBucket) -> bool) -> UsageTokens {
    let mut tokens = UsageTokens::default();
    for bucket in stats.buckets.iter().filter(|bucket| keep(bucket)) {
        tokens.add(&bucket.tokens);
    }
    tokens
}

fn write(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(path, contents).expect("written");
}
