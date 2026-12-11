//! What the scans read, kept in `usage-history.json` (t3code's `usageScanCache.ts`): for
//! each history file, what it was when read, where to go on from, and its model calls. Calls
//! are kept rather than daily totals, so copies in other files count once and any time zone
//! still works, and they stay after their file is deleted (Claude Code's 30-day cleanup) until
//! they're [`super::RETENTION_DAYS`] old. It's derived data: one from another version is
//! dropped, which costs one scan.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::UsageAccount;
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use super::codex::CodexState;
use super::files::{FileIdentity, Resume};
use super::{Parsed, Record};
use crate::accounts::HistoryFormat;

/// Bumped when what's kept changes, which drops older caches.
const VERSION: u32 = 1;

pub(crate) fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("usage-history.json")
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ScanCache {
    version: u32,
    /// By the file's path.
    pub(super) files: BTreeMap<PathBuf, Arc<CachedFile>>,
}

/// One history file as last read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct CachedFile {
    pub agent: AgentId,
    pub account: UsageAccount,
    pub format: HistoryFormat,
    pub identity: FileIdentity,
    #[serde(default)]
    pub resume: Resume,
    /// Codex's parser's state at `resume`.
    #[serde(default)]
    pub codex: Option<CodexState>,
    /// The highest row of an SQLite database read.
    #[serde(default)]
    pub last_row: Option<i64>,
    /// An Antigravity database's main-file/WAL fingerprint when it was read.
    #[serde(default)]
    pub database_fingerprint: String,
    pub models: Vec<String>,
    pub sessions: Vec<Session>,
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Session {
    pub id: String,
    /// The folder it worked in, as its history says.
    pub cwd: Option<String>,
}

impl CachedFile {
    pub fn new(agent: AgentId, account: UsageAccount, format: HistoryFormat) -> Self {
        Self {
            agent,
            account,
            format,
            identity: FileIdentity::default(),
            resume: Resume::default(),
            codex: None,
            last_row: None,
            database_fingerprint: String::new(),
            models: Vec::new(),
            sessions: Vec::new(),
            records: Vec::new(),
        }
    }

    /// Adds calls a parser read, naming their models and sessions in the file's tables.
    pub fn add(&mut self, parsed: Vec<Parsed>) {
        for call in parsed {
            let model = match self.models.iter().position(|model| *model == call.model) {
                Some(index) => index,
                None => {
                    self.models.push(call.model);
                    self.models.len() - 1
                }
            };
            let session = match self
                .sessions
                .iter()
                .rposition(|session| session.id == call.session)
            {
                Some(index) => {
                    let session = &mut self.sessions[index];
                    if session.cwd.is_none() {
                        session.cwd = call.cwd;
                    }
                    index
                }
                None => {
                    self.sessions.push(Session {
                        id: call.session,
                        cwd: call.cwd,
                    });
                    self.sessions.len() - 1
                }
            };
            self.records.push(Record {
                timestamp_ms: call.timestamp_ms,
                model: model as u32,
                session: session as u32,
                tokens: call.tokens,
                reported_cost: call.reported_cost,
                speed: call.speed,
                key: call.key,
                calls: call.calls,
            });
        }
    }
}

impl ScanCache {
    /// The cache the last scans left, or an empty one when there's none, or it's from
    /// another version or can't be read.
    pub fn load(data_dir: &Path) -> Self {
        let path = path(data_dir);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    log::warn!("couldn't read {}: {error}", path.display());
                }
                return Self::empty();
            }
        };
        match serde_json::from_slice::<Self>(&bytes) {
            Ok(cache) if cache.version == VERSION => cache,
            Ok(_) => Self::empty(),
            Err(error) => {
                log::warn!("dropping {}, which didn't parse: {error}", path.display());
                Self::empty()
            }
        }
    }

    pub fn empty() -> Self {
        Self {
            version: VERSION,
            files: BTreeMap::new(),
        }
    }

    /// Written durably, for its owner only, as every state file is.
    pub fn save(&self, data_dir: &Path) -> Result<()> {
        let path = path(data_dir);
        let json = serde_json::to_vec(self)?;
        projects::write_durably(&path, &path.with_extension("json.tmp"), |file| {
            file.write_all(&json)
        })
        .with_context(|| format!("saving {}", path.display()))
    }
}
