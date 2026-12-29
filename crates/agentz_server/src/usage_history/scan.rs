//! A scan: every source of a [`ScanPlan`] read against the last [`ScanCache`], so a file
//! that didn't change is taken from the cache and one that grew is read on from where it
//! was (t3code's incremental scan). Blocks on the file system, so it runs off the server's
//! state task.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{ScanProgress, SourceStatus, UsageAccount, UsageSource};

use super::files::{self, FileIdentity, Found, device_and_inode};
use super::scan_cache::{CachedFile, ScanCache};
use super::{RETENTION_DAYS, antigravity, claude, codex, devin, grok};
use crate::accounts::HistoryFormat;

/// Files changed this long before the retention cutoff are read too: a record's day depends
/// on the time zone it's counted in.
const TIME_ZONE_SLACK_MS: i64 = 36 * 60 * 60 * 1000;

/// Which of a home's sessions are agentZ's thread titles' ([`super::TITLE_RUN_MARKER`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TitleRuns {
    /// Every session is the source's.
    All,
    /// Only the title runs' sessions: an own home read with External off.
    Only,
    /// Every session but the title runs', which are counted as titles: an own home read for
    /// External.
    Skip,
}

/// A folder of history to read, and whose it is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SourcePlan {
    pub agent: AgentId,
    pub account: UsageAccount,
    pub format: HistoryFormat,
    pub folder: PathBuf,
    pub title_runs: TitleRuns,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScanPlan {
    /// Accounts' first: a folder an own home shares with an account is the account's.
    pub sources: Vec<SourcePlan>,
    pub now_ms: i64,
}

impl ScanPlan {
    pub fn retention_cutoff_ms(&self) -> i64 {
        self.now_ms - RETENTION_DAYS as i64 * 24 * 60 * 60 * 1000
    }
}

/// How far a running scan is, read by the requests that come meanwhile.
#[derive(Default)]
pub(crate) struct Progress {
    files_read: AtomicU64,
    files: AtomicU64,
}

impl Progress {
    pub fn get(&self) -> ScanProgress {
        ScanProgress {
            files_read: self.files_read.load(Ordering::Relaxed),
            files: self.files.load(Ordering::Relaxed),
        }
    }
}

pub(crate) struct Scanned {
    pub cache: ScanCache,
    pub sources: Vec<UsageSource>,
}

/// A source's folder, resolved.
struct Root {
    canonical: Option<PathBuf>,
    identity: Option<(u64, u64)>,
}

/// Reads every source, calling `source_done` with the cache as it is after each, for answers
/// given while the scan runs.
pub(crate) fn scan(
    plan: &ScanPlan,
    previous: &ScanCache,
    progress: &Progress,
    source_done: &mut dyn FnMut(&ScanCache),
) -> Scanned {
    let cutoff_ms = plan.retention_cutoff_ms();
    let roots: Vec<Root> = plan
        .sources
        .iter()
        .map(|source| {
            let canonical = dunce::canonicalize(&source.folder).ok();
            let identity = canonical.as_ref().and_then(|folder| {
                let metadata = std::fs::metadata(folder).ok()?;
                Some(device_and_inode(folder, &metadata))
            });
            Root {
                canonical,
                identity,
            }
        })
        .collect();

    let mut statuses: Vec<Option<SourceStatus>> = vec![None; plan.sources.len()];
    for (index, source) in plan.sources.iter().enumerate() {
        let Some(canonical) = &roots[index].canonical else {
            statuses[index] = Some(SourceStatus::Missing);
            continue;
        };
        for (other_index, other) in plan.sources.iter().enumerate() {
            let Some(other_canonical) = &roots[other_index].canonical else {
                continue;
            };
            if other.agent != source.agent || !matches!(other.account, UsageAccount::Account(_)) {
                continue;
            }
            if matches!(source.account, UsageAccount::Account(_)) {
                // An account's history must never be in the agent's own home: it would be
                // read twice there, so dedupe would be all that kept it from counting twice.
                if other_index != index && canonical.starts_with(other_canonical) {
                    log::warn!(
                        "{}'s history folder {} is inside another account's",
                        source.agent,
                        source.folder.display()
                    );
                }
                continue;
            }
            // The agent's own home moved into an account's folder (`CLAUDE_CONFIG_DIR`
            // pointing there): that part is the account's.
            if canonical.starts_with(other_canonical) {
                statuses[index] = Some(SourceStatus::SameAs(other.account.clone()));
                break;
            }
        }
        if matches!(source.account, UsageAccount::External) {
            for (other_index, other) in plan.sources.iter().enumerate() {
                if let (Some(other_canonical), UsageAccount::Account(_)) =
                    (&roots[other_index].canonical, &other.account)
                    && other.agent == source.agent
                    && other_canonical.starts_with(canonical)
                {
                    log::warn!(
                        "{}'s account folder {} is inside its own home {}",
                        source.agent,
                        other.folder.display(),
                        source.folder.display()
                    );
                }
            }
        }
    }

    let read_sources: HashSet<(AgentId, UsageAccount)> = plan
        .sources
        .iter()
        .zip(&statuses)
        .filter(|(_, status)| status.is_none())
        .map(|(source, _)| (source.agent.clone(), source.account.clone()))
        .collect();
    // Removed accounts' history stays until retention; an own home read no more goes now.
    let mut cache = ScanCache::empty();
    cache.files = previous
        .files
        .iter()
        .filter(|(_, file)| {
            matches!(
                file.account,
                UsageAccount::Account(_) | UsageAccount::Removed(_)
            ) || read_sources.contains(&(file.agent.clone(), file.account.clone()))
        })
        .map(|(path, file)| (path.clone(), file.clone()))
        .collect();

    let mut reports = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for (index, source) in plan.sources.iter().enumerate() {
        let report = |status: SourceStatus, files: u64| UsageSource {
            agent: source.agent.clone(),
            account: source.account.clone(),
            folder: source.folder.clone(),
            status,
            files,
        };
        if let Some(status) = statuses[index].clone() {
            let kept = kept_files(&cache, source);
            reports.push(report(status, kept));
            continue;
        }
        let skip: HashSet<(u64, u64)> = roots
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .filter_map(|(_, root)| root.identity)
            .filter(|identity| Some(*identity) != roots[index].identity)
            .collect();
        let walked = match source.format {
            HistoryFormat::Devin => {
                let database = source.folder.join(devin::DATABASE);
                let found = std::fs::metadata(&database)
                    .ok()
                    .filter(|metadata| metadata.is_file())
                    .map(|metadata| Found {
                        identity: FileIdentity::of(&database, &metadata),
                        path: database,
                    });
                files::Walked {
                    files: found.into_iter().collect(),
                    failures: 0,
                }
            }
            format => {
                let accepts: &dyn Fn(&str) -> bool = match format {
                    HistoryFormat::Codex => &codex::accepts,
                    HistoryFormat::Grok => &grok::accepts,
                    HistoryFormat::Antigravity => &antigravity::accepts,
                    _ => &claude::accepts,
                };
                files::walk(
                    &source.folder,
                    cutoff_ms - TIME_ZONE_SLACK_MS,
                    &skip,
                    source.title_runs,
                    accepts,
                    format != HistoryFormat::Antigravity,
                )
            }
        };
        progress
            .files
            .fetch_add(walked.files.len() as u64, Ordering::Relaxed);
        let mut failures = walked.failures;
        let mut last_error = None;
        for found in walked.files {
            seen.insert(found.path.clone());
            let previous_file = cache
                .files
                .get(&found.path)
                .filter(|file| file.agent == source.agent && file.account == source.account)
                .cloned();
            let unchanged = previous_file
                .as_ref()
                .is_some_and(|file| match source.format {
                    HistoryFormat::Devin => false,
                    HistoryFormat::Antigravity => {
                        file.database_fingerprint == antigravity::fingerprint(&found.path)
                    }
                    HistoryFormat::Codex => {
                        file.identity == found.identity && read_by_this_parser(file)
                    }
                    _ => file.identity == found.identity,
                });
            if !unchanged {
                match read_file(source, &found, previous_file.as_deref()) {
                    Ok(file) => {
                        cache.files.insert(found.path.clone(), Arc::new(file));
                    }
                    Err(error) => {
                        failures += 1;
                        last_error = Some(format!("{}: {error:#}", found.path.display()));
                    }
                }
            }
            progress.files_read.fetch_add(1, Ordering::Relaxed);
        }
        let status = match (failures, last_error) {
            (0, _) => SourceStatus::Read,
            (failures, error) => {
                if let Some(error) = &error {
                    log::warn!("couldn't read {}'s history: {error}", source.agent);
                }
                SourceStatus::Partial(match failures {
                    1 => "1 file or folder couldn't be read".to_string(),
                    failures => format!("{failures} files or folders couldn't be read"),
                })
            }
        };
        reports.push(report(status, kept_files(&cache, source)));
        source_done(&cache);
    }

    // Retention: old calls go, and a file whose calls all went goes once it's gone or old.
    for file in cache.files.values_mut() {
        if file
            .records
            .iter()
            .any(|record| record.timestamp_ms < cutoff_ms)
        {
            Arc::make_mut(file)
                .records
                .retain(|record| record.timestamp_ms >= cutoff_ms);
        }
    }
    cache
        .files
        .retain(|path, file| !file.records.is_empty() || seen.contains(path));
    Scanned {
        cache,
        sources: reports,
    }
}

fn kept_files(cache: &ScanCache, source: &SourcePlan) -> u64 {
    cache
        .files
        .values()
        .filter(|file| file.agent == source.agent && file.account == source.account)
        .count() as u64
}

/// A file read again: on from where it was read if it only grew, else from its start.
pub(super) fn read_file(
    source: &SourcePlan,
    found: &Found,
    previous: Option<&CachedFile>,
) -> anyhow::Result<CachedFile> {
    let path = &found.path;
    if source.format == HistoryFormat::Antigravity {
        let mut file = CachedFile::new(source.agent.clone(), source.account.clone(), source.format);
        // Before the read: a row written during it changes the database again, and the next
        // scan reads it.
        file.database_fingerprint = antigravity::fingerprint(path);
        file.add(antigravity::read(path)?);
        file.identity = found.identity;
        return Ok(file);
    }
    if source.format == HistoryFormat::Devin {
        let mut file = match previous {
            Some(previous) if previous.identity.same_file(&found.identity) => previous.clone(),
            _ => CachedFile::new(source.agent.clone(), source.account.clone(), source.format),
        };
        let read = devin::read(path, file.last_row.unwrap_or(0))?;
        file.add(read.parsed);
        file.last_row = Some(read.last_row);
        file.identity = found.identity;
        return Ok(file);
    }
    let resumed = match previous {
        Some(previous)
            if source.format == HistoryFormat::Codex && !read_by_this_parser(previous) =>
        {
            false
        }
        Some(previous) => {
            files::resumable(path, &found.identity, &previous.identity, &previous.resume)?
        }
        None => false,
    };
    let mut file = match previous {
        Some(previous) if resumed => previous.clone(),
        _ => CachedFile::new(source.agent.clone(), source.account.clone(), source.format),
    };
    let mut parsed = Vec::new();
    let resume = match source.format {
        HistoryFormat::Codex => {
            let mut state = file.codex.take().unwrap_or_default();
            let resume = files::read_lines(path, file.resume.offset, codex::MARKERS, |line| {
                codex::parse_line(line, &mut state, &mut parsed)
            })?;
            state.parser = codex::PARSER;
            file.codex = Some(state);
            resume
        }
        HistoryFormat::Grok => {
            let cwd = grok::session_folder_cwd(path);
            files::read_lines(path, file.resume.offset, grok::MARKERS, |line| {
                grok::parse_line(line, cwd.as_deref(), &mut parsed)
            })?
        }
        HistoryFormat::ClaudeCode | HistoryFormat::Devin | HistoryFormat::Antigravity => {
            let session = session_of(path);
            files::read_lines(path, file.resume.offset, claude::MARKERS, |line| {
                claude::parse_line(line, &session, &mut parsed)
            })?
        }
    };
    file.add(parsed);
    file.resume = resume;
    file.identity = found.identity;
    Ok(file)
}

/// Whether a rollout was read by the Codex parser as it is now ([`codex::PARSER`]).
fn read_by_this_parser(file: &CachedFile) -> bool {
    file.codex
        .as_ref()
        .is_some_and(|state| state.parser == codex::PARSER)
}

/// The session a Claude Code transcript is, by its name, for lines that don't say.
fn session_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}
