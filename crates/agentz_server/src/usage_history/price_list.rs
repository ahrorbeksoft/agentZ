//! Where a machine's prices come from (t3code's `UsageService.ts` rates): LiteLLM's
//! published list, fetched at most once a day and kept in `usage-prices.json`, else the copy
//! built into the server (`prices-snapshot.json`, made by `tooling/usage-prices-snapshot.py`
//! at each release); and the prices the user set, kept in `model-prices.json`.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentz_protocol::usage_stats::{ModelPrice, PriceSource};
use anyhow::{Context as _, Result, anyhow};
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient, Request};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::pricing::RateTable;

const LITELLM_URL: &str =
    "https://raw.githubusercontent.com/BerriAI/litellm/main/model_prices_and_context_window.json";
/// GitHub's API, where its raw files can't be reached.
const LITELLM_API_URL: &str = "https://api.github.com/repos/BerriAI/litellm/contents/model_prices_and_context_window.json?ref=main";
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// How old the list may get before it's fetched again.
pub(crate) const LIST_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// The least time between two fetches, failed ones and early ones for a model the list
/// lacks included.
pub(crate) const FETCH_FLOOR: Duration = Duration::from_secs(60 * 60);

const SNAPSHOT: &str = include_str!("prices-snapshot.json");

/// LiteLLM's list as saved: its prices only, the rest of each entry left out.
#[derive(Serialize, Deserialize)]
struct SavedList {
    fetched_at: SystemTime,
    prices: Value,
}

pub(crate) struct PriceList {
    pub table: Arc<RateTable>,
    pub source: PriceSource,
    pub updated_at: SystemTime,
}

fn saved_path(data_dir: &Path) -> PathBuf {
    data_dir.join("usage-prices.json")
}

fn set_prices_path(data_dir: &Path) -> PathBuf {
    data_dir.join("model-prices.json")
}

impl PriceList {
    /// The list last fetched, else the server's copy. Blocks on reading it.
    pub fn load(data_dir: &Path) -> Self {
        let path = saved_path(data_dir);
        let saved = std::fs::read(&path).ok().and_then(|bytes| {
            match serde_json::from_slice::<SavedList>(&bytes) {
                Ok(saved) => Some(saved),
                Err(error) => {
                    log::warn!("couldn't read {}: {error}", path.display());
                    None
                }
            }
        });
        if let Some(saved) = saved {
            let table = RateTable::parse(&saved.prices);
            if table.len() > 0 {
                return Self {
                    table: Arc::new(table),
                    source: PriceSource::LiteLlm,
                    updated_at: saved.fetched_at,
                };
            }
        }
        Self::built_in()
    }

    pub fn built_in() -> Self {
        let snapshot: SavedList = serde_json::from_str(SNAPSHOT).unwrap_or_else(|error| {
            log::error!("the built-in prices don't parse: {error}");
            SavedList {
                fetched_at: SystemTime::UNIX_EPOCH,
                prices: Value::Null,
            }
        });
        Self {
            table: Arc::new(RateTable::parse(&snapshot.prices)),
            source: PriceSource::BuiltIn,
            updated_at: snapshot.fetched_at,
        }
    }

    /// A list just fetched, saved for when the machine is offline.
    pub fn fetched(data_dir: &Path, prices: Value, fetched_at: SystemTime) -> Result<Self> {
        let table = RateTable::parse(&prices);
        anyhow::ensure!(table.len() > 0, "LiteLLM's list had no prices");
        let path = saved_path(data_dir);
        let json = serde_json::to_vec(&SavedList { fetched_at, prices })?;
        projects::write_durably(&path, &path.with_extension("json.tmp"), |file| {
            file.write_all(&json)
        })
        .with_context(|| format!("saving {}", path.display()))?;
        Ok(Self {
            table: Arc::new(table),
            source: PriceSource::LiteLlm,
            updated_at: fetched_at,
        })
    }
}

/// LiteLLM's list, its entries cut to their prices.
pub(crate) async fn fetch(http: Arc<dyn HttpClient>) -> Result<Value> {
    let document = match get(&http, LITELLM_URL, "application/json").await {
        Ok(document) => document,
        Err(error) => {
            log::info!("couldn't fetch LiteLLM's prices ({error:#}), trying GitHub's API");
            get(&http, LITELLM_API_URL, "application/vnd.github.raw+json").await?
        }
    };
    Ok(prices_only(document))
}

async fn get(http: &Arc<dyn HttpClient>, url: &str, accept: &str) -> Result<Value> {
    let request = Request::builder()
        .uri(url)
        .header("Accept", accept)
        .body(AsyncBody::empty())?;
    let read = async {
        let mut response = http
            .send(request)
            .await
            .with_context(|| format!("requesting {url}"))?;
        anyhow::ensure!(
            response.status().is_success(),
            "{url} answered {}",
            response.status()
        );
        let mut body = Vec::new();
        response
            .body_mut()
            .read_to_end(&mut body)
            .await
            .with_context(|| format!("reading {url}"))?;
        Ok(serde_json::from_slice(&body)?)
    };
    tokio::time::timeout(FETCH_TIMEOUT, read)
        .await
        .map_err(|_| anyhow!("{url} didn't answer in {}s", FETCH_TIMEOUT.as_secs()))?
}

/// Each entry's prices and what they depend on, which is all [`RateTable::parse`] reads.
pub(crate) fn prices_only(document: Value) -> Value {
    let Value::Object(entries) = document else {
        return Value::Null;
    };
    let kept: Map<String, Value> = entries
        .into_iter()
        .filter_map(|(name, entry)| {
            let Value::Object(entry) = entry else {
                return None;
            };
            let prices: Map<String, Value> = entry
                .into_iter()
                .filter(|(field, value)| {
                    (field.contains("cost_per_token") || field.starts_with("cache_"))
                        && value.is_number()
                        || field == "provider_specific_entry"
                })
                .collect();
            (!prices.is_empty()).then(|| (name, Value::Object(prices)))
        })
        .collect();
    Value::Object(kept)
}

/// The prices the user set on this machine.
pub(crate) fn load_set_prices(data_dir: &Path) -> BTreeMap<String, ModelPrice> {
    crate::agent_settings::read_json(&set_prices_path(data_dir))
        .unwrap_or_else(|error| {
            log::warn!("{error:#}");
            None
        })
        .unwrap_or_default()
}

pub(crate) fn save_set_prices(
    data_dir: &Path,
    prices: &BTreeMap<String, ModelPrice>,
) -> Result<()> {
    crate::agent_settings::write_json(&set_prices_path(data_dir), prices)
}
