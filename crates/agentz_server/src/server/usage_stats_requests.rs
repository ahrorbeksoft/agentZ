//! Stats' requests (`design/usage-stats/plan.md`): [`Request::UsageStats`] answered from
//! the agents' history files, scanned only when asked, at most once a minute unless the app
//! asks to refresh, and [`Request::SetModelPrice`]. Scans and answers run off the state task
//! ([`crate::usage_history`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::agents::AgentId;
use agentz_protocol::usage_stats::{
    ModelPrice, SourceStatus, UsageAccount, UsageSource, UsageStatsQuery,
};
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use projects::ProjectId;
use util::ResultExt as _;
use util::paths::PathExt as _;

use super::{ClientId, Input, Server};
use crate::accounts;
use crate::usage_history::price_list::{self, FETCH_FLOOR, LIST_MAX_AGE, PriceList};
use crate::usage_history::{
    self, AnswerPlan, Progress, ScanCache, ScanPlan, SourcePlan, TitleRuns, reads_external_history,
};

/// A scan this recent answers a request without another (t3code's `maxStaleMs`).
const FRESH_FOR: Duration = Duration::from_secs(60);
/// How long a request waits for a scan before it's answered with what's read so far.
const PROVISIONAL_AFTER: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct UsageStats {
    /// What the last scan read, once loaded from `usage-history.json`.
    cache: Option<Arc<ScanCache>>,
    loading: bool,
    last_scan: Option<LastScan>,
    running: Option<RunningScan>,
    waiting: Vec<Waiting>,
    /// A wake-up is due for the requests waiting.
    wake_scheduled: bool,
    prices: Option<Arc<PriceList>>,
    set_prices: Option<BTreeMap<String, ModelPrice>>,
    fetching_prices: bool,
    last_fetch: Option<Instant>,
    /// Models a list fetched since they were met didn't have either.
    checked_unlisted: HashSet<String>,
    writes: projects::OrderedWrites,
}

struct LastScan {
    started_at: Instant,
    ended_at: Instant,
    read_at: SystemTime,
    external: BTreeSet<AgentId>,
    sources: Vec<UsageSource>,
}

struct RunningScan {
    progress: Arc<Progress>,
    /// The cache as far as the scan got, for answers while it runs.
    partial: Option<Arc<ScanCache>>,
}

struct Waiting {
    client: ClientId,
    id: u64,
    query: UsageStatsQuery,
    since: Instant,
}

/// Adds a history source, and Codex's archive beside its live sessions when there is one.
/// Codex moves finished rollouts there; the move must not make their usage disappear.
fn push_history_source(sources: &mut Vec<SourcePlan>, source: SourcePlan) {
    let archived = (source.format == accounts::HistoryFormat::Codex
        && source
            .folder
            .file_name()
            .is_some_and(|name| name == "sessions"))
    .then(|| {
        source
            .folder
            .parent()
            .map(|home| home.join("archived_sessions"))
    })
    .flatten()
    .filter(|folder| folder.exists());
    sources.push(source.clone());
    if let Some(folder) = archived {
        sources.push(SourcePlan { folder, ..source });
    }
}

impl Server {
    pub(super) fn usage_stats_request(&mut self, client: ClientId, id: u64, request: Request) {
        match request {
            Request::UsageStats(query) => {
                self.usage_stats.waiting.push(Waiting {
                    client,
                    id,
                    query,
                    since: Instant::now(),
                });
                self.serve_usage_stats();
            }
            Request::SetModelPrice { model, price } => {
                let result = self.set_model_price(model, price).map(|()| Response::Ok);
                self.respond(client, id, result);
            }
            _ => self.respond(client, id, Err(anyhow!("not a Stats request"))),
        }
    }

    fn set_model_price(&mut self, model: String, price: Option<ModelPrice>) -> Result<()> {
        let model = model.trim().to_string();
        anyhow::ensure!(!model.is_empty(), "A price needs a model.");
        let data_dir = self.data_dir.clone();
        let set_prices = self
            .usage_stats
            .set_prices
            .get_or_insert_with(|| price_list::load_set_prices(&data_dir));
        match price {
            Some(price) => set_prices.insert(model, price),
            None => set_prices.remove(&model),
        };
        price_list::save_set_prices(&data_dir, set_prices)
    }

    /// Answers the requests waiting that can be, and starts what the others wait for.
    fn serve_usage_stats(&mut self) {
        let Some(cache) = self.usage_stats.cache.clone() else {
            self.load_usage_history();
            return;
        };
        let now = Instant::now();
        let mut still_waiting = Vec::new();
        for waiting in std::mem::take(&mut self.usage_stats.waiting) {
            let answered_by_scan = self.usage_stats.last_scan.as_ref().is_some_and(|scan| {
                scan.external == waiting.query.external
                    && if waiting.query.refresh {
                        scan.started_at >= waiting.since
                    } else {
                        scan.ended_at + FRESH_FOR >= waiting.since
                    }
            });
            if answered_by_scan {
                self.answer_usage_stats(waiting, cache.clone(), false);
            } else if now >= waiting.since + PROVISIONAL_AFTER && self.usage_stats.running.is_some()
            {
                let partial = self
                    .usage_stats
                    .running
                    .as_ref()
                    .and_then(|running| running.partial.clone())
                    .unwrap_or_else(|| cache.clone());
                self.answer_usage_stats(waiting, partial, true);
            } else {
                still_waiting.push(waiting);
            }
        }
        self.usage_stats.waiting = still_waiting;
        if self.usage_stats.running.is_none()
            && let Some(external) = self
                .usage_stats
                .waiting
                .first()
                .map(|waiting| waiting.query.external.clone())
        {
            self.scan_usage_history(external, cache);
        }
        self.wake_usage_stats();
    }

    /// Answers what's read so far to the requests that waited too long for the scan.
    fn wake_usage_stats(&mut self) {
        let Some(earliest) = self
            .usage_stats
            .waiting
            .iter()
            .map(|waiting| waiting.since)
            .min()
        else {
            return;
        };
        if self.usage_stats.wake_scheduled {
            return;
        }
        self.usage_stats.wake_scheduled = true;
        let wait = (earliest + PROVISIONAL_AFTER).saturating_duration_since(Instant::now());
        self.spawn_then(tokio::time::sleep(wait), |server, ()| {
            server.usage_stats.wake_scheduled = false;
            server.serve_usage_stats();
        });
    }

    fn load_usage_history(&mut self) {
        if self.usage_stats.loading {
            return;
        }
        self.usage_stats.loading = true;
        let data_dir = self.data_dir.clone();
        self.spawn_then(
            tokio::task::spawn_blocking(move || {
                (
                    ScanCache::load(&data_dir),
                    PriceList::load(&data_dir),
                    price_list::load_set_prices(&data_dir),
                )
            }),
            |server, loaded| {
                server.usage_stats.loading = false;
                let (cache, prices, set_prices) = match loaded {
                    Ok(loaded) => loaded,
                    Err(error) => {
                        log::error!("loading the usage history panicked: {error}");
                        (ScanCache::empty(), PriceList::built_in(), BTreeMap::new())
                    }
                };
                server.usage_stats.cache = Some(Arc::new(cache));
                server.usage_stats.prices = Some(Arc::new(prices));
                server.usage_stats.set_prices.get_or_insert(set_prices);
                // The set prices may be one, for the next client that connects.
                server
                    .unreadable_files
                    .extend(projects::take_unreadable(&server.data_dir));
                server.refresh_prices(false);
                server.serve_usage_stats();
            },
        );
    }

    fn scan_usage_history(&mut self, external: BTreeSet<AgentId>, cache: Arc<ScanCache>) {
        let plan = self.usage_scan_plan(&external);
        let progress = Arc::new(Progress::default());
        let started_at = Instant::now();
        self.usage_stats.running = Some(RunningScan {
            progress: progress.clone(),
            partial: None,
        });
        let inputs = self.inputs.clone();
        let work = tokio::task::spawn_blocking(move || {
            let mut source_done = |partial: &ScanCache| {
                let partial = Arc::new(partial.clone());
                inputs
                    .unbounded_send(Input::Run(Box::new(move |server| {
                        if let Some(running) = &mut server.usage_stats.running {
                            running.partial = Some(partial);
                        }
                    })))
                    .ok();
            };
            let scanned = usage_history::scan(&plan, &cache, &progress, &mut source_done);
            let changed = scanned.cache != *cache;
            (scanned, changed)
        });
        self.spawn_then(work, move |server, scanned| {
            server.usage_stats.running = None;
            let (scanned, changed) = match scanned {
                Ok(scanned) => scanned,
                Err(error) => {
                    log::error!("scanning the usage history panicked: {error}");
                    for waiting in std::mem::take(&mut server.usage_stats.waiting) {
                        server.respond(
                            waiting.client,
                            waiting.id,
                            Err(anyhow!("reading the agents' history failed")),
                        );
                    }
                    return;
                }
            };
            let cache = Arc::new(scanned.cache);
            server.usage_stats.cache = Some(cache.clone());
            server.usage_stats.last_scan = Some(LastScan {
                started_at,
                ended_at: Instant::now(),
                read_at: SystemTime::now(),
                external,
                sources: scanned.sources,
            });
            if changed {
                let data_dir = server.data_dir.clone();
                let write = server.usage_stats.writes.next();
                server.runtime.spawn_blocking(move || {
                    write.write(|| cache.save(&data_dir)).log_err();
                });
            }
            server.serve_usage_stats();
        });
    }

    /// T3 Code's Antigravity provider profiles. Antigravity keeps each profile's usage in
    /// the profile rather than the shared `~/.gemini`, so the CLI's own home alone misses
    /// work done there; removed profiles stay on disk and still count, as t3code counts them.
    fn t3_antigravity_profiles(&self) -> Vec<PathBuf> {
        let t3_home = match &self.agent_cli_home {
            Some(home) => home.join(".t3"),
            None => std::env::var_os("T3CODE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| util::paths::home_dir().join(".t3")),
        };
        let profiles = t3_home.join("userdata/providers/antigravity");
        let entries: Vec<PathBuf> = match std::fs::read_dir(profiles) {
            Ok(entries) => entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect(),
            Err(_) => Vec::new(),
        };
        let mut result = Vec::new();
        for profile in entries {
            for root in [
                profile.join("antigravity-acp"),
                profile.join("usage-home/.gemini"),
            ] {
                if root.is_dir() {
                    result.push(root);
                }
            }
        }
        result.sort();
        result
    }

    /// Antigravity's data roots outside `.gemini` (t3code's `ANTIGRAVITY_DATA_DIR`, or the
    /// default `.config/antigravity`). Tests' `agent_cli_home` stands for the user's home.
    fn antigravity_data_roots(&self) -> Vec<PathBuf> {
        if self.agent_cli_home.is_none()
            && let Some(value) = std::env::var_os("ANTIGRAVITY_DATA_DIR")
        {
            let roots: Vec<PathBuf> = value
                .to_string_lossy()
                .split(',')
                .map(|root| crate::directories::expand_home(std::path::Path::new(root.trim())))
                .filter(|root| !root.as_os_str().is_empty())
                .collect();
            if !roots.is_empty() {
                return roots;
            }
        }
        let home = self
            .agent_cli_home
            .clone()
            .unwrap_or_else(|| util::paths::home_dir().clone());
        vec![home.join(".config/antigravity")]
    }

    /// Every account's history, then the title runs in an own home, then the own homes
    /// External names; and the accounts of agents whose history isn't read, to say so.
    fn usage_scan_plan(&self, external: &BTreeSet<AgentId>) -> ScanPlan {
        let mut agents: BTreeSet<AgentId> = self
            .accounts
            .all()
            .iter()
            .filter(|(_, accounts)| !accounts.accounts.is_empty())
            .map(|(agent_id, _)| agent_id.clone())
            .collect();
        agents.extend(external.iter().cloned());
        agents.extend(self.registry.installed().cloned());
        if !external.is_empty() {
            // Work outside agentZ needn't be on an agent agentZ has installed: the CLI's own
            // home is there all the same. Any consent to read outside homes covers every
            // built-in agent whose history Stats knows.
            agents.extend(
                accounts::BUILT_IN_DESCRIPTIONS
                    .iter()
                    .map(|agent_id| AgentId::new(*agent_id)),
            );
        }
        let mut accounts_first = Vec::new();
        let mut titles = Vec::new();
        let mut own_homes = Vec::new();
        for agent_id in agents {
            let Some(description) = self.account_description(&agent_id) else {
                continue;
            };
            let Some(history) = description.history.clone() else {
                continue;
            };
            for account in &self.accounts.get(&agent_id).accounts {
                let Some(home) = accounts::home(&self.data_dir, &agent_id, account.id).log_err()
                else {
                    continue;
                };
                push_history_source(
                    &mut accounts_first,
                    SourcePlan {
                        agent: agent_id.clone(),
                        account: UsageAccount::Account(account.id),
                        format: history.format,
                        folder: home.join(&history.folder),
                        title_runs: TitleRuns::All,
                    },
                );
            }
            let own_folder = match &self.agent_cli_home {
                // Tests name a home of their own, and the server's environment then
                // doesn't move it, as for agents' sessions in terminals.
                Some(home) => Some(home.join(&description.normal_home).join(&history.folder)),
                None => description
                    .external_path(self.skills_user_home(), &history.folder)
                    .log_err(),
            };
            let Some(own_folder) = own_folder else {
                continue;
            };
            let installed = self
                .registry
                .installed()
                .any(|installed| *installed == agent_id);
            if history.title_runs && installed {
                titles.push(SourcePlan {
                    agent: agent_id.clone(),
                    account: UsageAccount::ThreadTitles,
                    format: history.format,
                    folder: own_folder.clone(),
                    title_runs: TitleRuns::Only,
                });
            }
            let named = external.contains(&agent_id);
            if named
                || (!named && reads_external_history(external, &agent_id) && own_folder.exists())
            {
                push_history_source(
                    &mut own_homes,
                    SourcePlan {
                        agent: agent_id.clone(),
                        account: UsageAccount::External,
                        format: history.format,
                        folder: own_folder,
                        title_runs: if history.title_runs {
                            TitleRuns::Skip
                        } else {
                            TitleRuns::All
                        },
                    },
                );
            }
            if agent_id.0.as_str() == "antigravity-acp"
                && reads_external_history(external, &agent_id)
            {
                for profile in self.t3_antigravity_profiles() {
                    own_homes.push(SourcePlan {
                        agent: agent_id.clone(),
                        account: UsageAccount::External,
                        format: history.format,
                        folder: profile,
                        title_runs: TitleRuns::All,
                    });
                }
                for folder in self
                    .antigravity_data_roots()
                    .into_iter()
                    .filter(|root| root.is_dir())
                {
                    own_homes.push(SourcePlan {
                        agent: agent_id.clone(),
                        account: UsageAccount::External,
                        format: history.format,
                        folder,
                        title_runs: TitleRuns::All,
                    });
                }
            }
        }
        accounts_first.extend(titles);
        accounts_first.extend(own_homes);
        ScanPlan {
            sources: accounts_first,
            now_ms: now_ms(),
        }
    }

    /// The own home of every agent with accounts or installed whose history is read, for
    /// Stats' External tooltip. Other built-ins' existing homes are read too when the
    /// switch is on; they have no switch of their own.
    fn external_homes(&self) -> BTreeMap<AgentId, String> {
        let mut agents: BTreeSet<AgentId> = self
            .accounts
            .all()
            .iter()
            .filter(|(_, accounts)| !accounts.accounts.is_empty())
            .map(|(agent_id, _)| agent_id.clone())
            .collect();
        agents.extend(self.registry.installed().cloned());
        agents
            .into_iter()
            .filter_map(|agent_id| {
                let description = self.account_description(&agent_id)?;
                description.history.as_ref()?;
                let home = match &self.agent_cli_home {
                    Some(home) => home.join(&description.normal_home),
                    None => description.external_home(self.skills_user_home()),
                };
                Some((agent_id, home.compact().to_string_lossy().into_owned()))
            })
            .collect()
    }

    /// The sources of agents whose history isn't read, which Stats says aren't counted.
    fn uncounted_usage_sources(&self, external: &BTreeSet<AgentId>) -> Vec<UsageSource> {
        let mut sources = Vec::new();
        for (agent_id, agent_accounts) in self.accounts.all() {
            let Some(description) = self.account_description(agent_id) else {
                continue;
            };
            if description.history.is_some() {
                continue;
            }
            for account in &agent_accounts.accounts {
                if let Some(home) = accounts::home(&self.data_dir, agent_id, account.id).log_err() {
                    sources.push(UsageSource {
                        agent: agent_id.clone(),
                        account: UsageAccount::Account(account.id),
                        folder: home,
                        status: SourceStatus::NotCounted,
                        files: 0,
                    });
                }
            }
            if external.contains(agent_id) {
                sources.push(UsageSource {
                    agent: agent_id.clone(),
                    account: UsageAccount::External,
                    folder: description.external_home(self.skills_user_home()),
                    status: SourceStatus::NotCounted,
                    files: 0,
                });
            }
        }
        sources
    }

    fn answer_usage_stats(&mut self, waiting: Waiting, cache: Arc<ScanCache>, provisional: bool) {
        let Waiting {
            client, id, query, ..
        } = waiting;
        let state = &self.usage_stats;
        let prices = state
            .prices
            .clone()
            .unwrap_or_else(|| Arc::new(PriceList::built_in()));
        let last_scan = state.last_scan.as_ref();
        let mut sources = last_scan
            .filter(|scan| scan.external == query.external)
            .map(|scan| scan.sources.clone())
            .unwrap_or_default();
        sources.extend(self.uncounted_usage_sources(&query.external));
        let scanning = state
            .running
            .as_ref()
            .filter(|_| provisional)
            .map(|running| running.progress.get());
        let plan = AnswerPlan {
            range: query.range,
            time_zone: query.time_zone,
            external: query.external,
            machine_id: self.machine.id.clone(),
            read_at: last_scan.map_or(SystemTime::now(), |scan| scan.read_at),
            scanning,
            sources,
            now_ms: now_ms(),
            accounts: self
                .accounts
                .all()
                .iter()
                .map(|(agent_id, accounts)| {
                    let ids = accounts.accounts.iter().map(|account| account.id).collect();
                    (agent_id.clone(), ids)
                })
                .collect(),
            thread_sessions: self.thread_sessions(),
            folders: self.project_folders(),
            data_dir: self.data_dir.clone(),
            set_prices: state.set_prices.clone().unwrap_or_default(),
            price_source: prices.source.clone(),
            prices_updated_at: prices.updated_at,
        };
        let table = prices.table.clone();
        let external_homes = self.external_homes();
        self.spawn_then(
            tokio::task::spawn_blocking(move || usage_history::answer(&cache, &plan, &table)),
            move |server, answered| match answered {
                Ok((mut stats, unlisted)) => {
                    stats.external_homes = external_homes;
                    server.fetch_prices_for(unlisted);
                    server.respond(client, id, Ok(Response::UsageStats(stats)));
                }
                Err(error) => {
                    server.respond(client, id, Err(anyhow!("counting usage failed: {error}")))
                }
            },
        );
    }

    /// Each thread's sessions, its earlier agents' included, by agent and session id.
    fn thread_sessions(&self) -> HashMap<(AgentId, String), ProjectId> {
        let mut sessions = HashMap::new();
        for thread in self.projects.threads() {
            if let (Some(agent_id), Some(session_id)) = (&thread.agent_id, &thread.session_id) {
                sessions.insert(
                    (AgentId::new(agent_id.clone()), session_id.clone()),
                    thread.project_id,
                );
            }
            for session in &thread.other_sessions {
                sessions.insert(
                    (
                        AgentId::new(session.agent_id.clone()),
                        session.session_id.clone(),
                    ),
                    thread.project_id,
                );
            }
        }
        sessions
    }

    /// Projects' folders, worktrees and pastures, and chats' folders.
    fn project_folders(&self) -> Vec<(std::path::PathBuf, ProjectId)> {
        let mut folders = Vec::new();
        for project in self.projects.projects() {
            folders.push((project.path.clone(), project.id));
            for workspace in &project.workspaces {
                folders.push((workspace.path.clone(), project.id));
            }
        }
        for thread in self.projects.threads() {
            if thread.is_chat()
                && let Some(folder) = &thread.workspace
            {
                folders.push((folder.clone(), ProjectId::CHATS));
            }
        }
        folders
    }

    /// Fetches LiteLLM's list again once it's a day old, or `early` for a model it lacks,
    /// never twice within [`FETCH_FLOOR`]. Answers don't wait for it.
    fn refresh_prices(&mut self, early: bool) {
        let state = &self.usage_stats;
        let Some(prices) = &state.prices else {
            return;
        };
        let age = SystemTime::now()
            .duration_since(prices.updated_at)
            .unwrap_or_default();
        let due = early
            || age >= LIST_MAX_AGE
            || prices.source != agentz_protocol::usage_stats::PriceSource::LiteLlm;
        if !due
            || state.fetching_prices
            || state
                .last_fetch
                .is_some_and(|at| at.elapsed() < FETCH_FLOOR)
        {
            return;
        }
        self.usage_stats.fetching_prices = true;
        self.usage_stats.last_fetch = Some(Instant::now());
        let http = self.http_client.clone();
        let data_dir = self.data_dir.clone();
        let work = async move {
            let prices = price_list::fetch(http).await?;
            tokio::task::spawn_blocking(move || {
                PriceList::fetched(&data_dir, prices, SystemTime::now())
            })
            .await?
        };
        self.spawn_then(work, |server, fetched| {
            server.usage_stats.fetching_prices = false;
            match fetched {
                Ok(prices) => server.usage_stats.prices = Some(Arc::new(prices)),
                Err(error) => log::info!("couldn't fetch LiteLLM's prices: {error:#}"),
            }
        });
    }

    /// One early fetch for models the list doesn't have, as new ones appear in it within
    /// days (t3code's `refreshForUnlistedModels`).
    fn fetch_prices_for(&mut self, unlisted: BTreeSet<String>) {
        let unchecked: Vec<String> = unlisted
            .into_iter()
            .filter(|model| !self.usage_stats.checked_unlisted.contains(model))
            .collect();
        if unchecked.is_empty() {
            return;
        }
        let fetched_recently = self
            .usage_stats
            .last_fetch
            .is_some_and(|at| at.elapsed() < FETCH_FLOOR);
        if !fetched_recently {
            self.refresh_prices(true);
        }
        if self.usage_stats.fetching_prices || fetched_recently {
            self.usage_stats.checked_unlisted.extend(unchecked);
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}
