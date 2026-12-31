//! Usage telemetry, a lean take on t3code's: on the days the app is used it tells agent.1lc.uz
//! its version, its platform and how many messages went to each agent, under a random install
//! id, so agentZ's owner sees how many people use it (`site/web/worker/telemetry.ts`). Nothing
//! else leaves: no text, file, project, machine or account, and a custom agent goes as "custom",
//! since its name can say whose it is.
//!
//! Settings › General › Privacy turns it off, which also forgets the id. Only a published app
//! reports, and the web app at agent.1lc.uz: a development build never does.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::agents::AgentId;
use anyhow::{Context as _, Result};
use chrono::{DateTime, NaiveDate, Utc};
use gpui::{App, AppContext as _, Context, Entity, Global, Subscription, Task};
use http_client::HttpClient;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use crate::app_settings::AppSettingsStore;
use crate::server_client::ServerClient;
use crate::user_account::AccountApi;
use crate::user_account::api::DEFAULT_ACCOUNT_BASE_URL;

/// Once the app has settled, as the first check for updates waits.
const STARTUP_DELAY: Duration = Duration::from_secs(15);
const REPORT_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// How long a day that couldn't be reported waits: `REPORTED_DAYS` in the Worker.
const KEPT_DAYS: i64 = 7;
/// What messages to agents the user added go under.
const CUSTOM_AGENT: &str = "custom";

/// `telemetry.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    install: Option<String>,
    days: BTreeMap<NaiveDate, KeptDay>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct KeptDay {
    version: String,
    platform: String,
    messages: BTreeMap<String, u32>,
    /// The server has all of this.
    reported: bool,
}

#[derive(Serialize)]
struct Report<'a> {
    install: &'a str,
    days: Vec<DayReport<'a>>,
}

#[derive(Serialize)]
struct DayReport<'a> {
    day: NaiveDate,
    version: &'a str,
    platform: &'a str,
    messages: &'a BTreeMap<String, u32>,
}

struct Telemetry {
    api: AccountApi,
    path: PathBuf,
    reporting: Option<Task<()>>,
    _hourly: Task<()>,
    _settings: Subscription,
}

struct GlobalTelemetry(Entity<Telemetry>);

impl Global for GlobalTelemetry {}

pub(crate) fn init(http_client: Arc<dyn HttpClient>, cx: &mut App) {
    let api = AccountApi::new(http_client);
    if !is_published(&api) || asks_not_to_be_tracked() {
        return;
    }
    start(api, paths::data_dir().join("telemetry.json"), cx);
}

fn start(api: AccountApi, path: PathBuf, cx: &mut App) {
    let telemetry = cx.new(|cx| Telemetry::new(api, path, cx));
    cx.set_global(GlobalTelemetry(telemetry));
}

#[cfg(not(target_family = "wasm"))]
fn is_published(api: &AccountApi) -> bool {
    crate::server_client::RELEASE_TAG.is_some() && api.base_url() == DEFAULT_ACCOUNT_BASE_URL
}

/// The web app is published where it's served.
#[cfg(target_family = "wasm")]
fn is_published(api: &AccountApi) -> bool {
    api.base_url() == DEFAULT_ACCOUNT_BASE_URL
}

/// <https://consoledonottrack.com>, which t3code honors too.
fn asks_not_to_be_tracked() -> bool {
    std::env::var("DO_NOT_TRACK").is_ok_and(|value| !value.is_empty() && value != "0")
}

/// The window came to the front: the app is in use today.
pub(crate) fn window_activated(cx: &mut App) {
    if let Some(telemetry) = global(cx) {
        telemetry.update(cx, |telemetry, cx| telemetry.in_use(cx));
    }
}

/// The user sent a message to `agent`, on `client`'s machine.
pub(crate) fn message_sent(agent: &AgentId, client: &Entity<ServerClient>, cx: &mut App) {
    let Some(telemetry) = global(cx) else {
        return;
    };
    let registry = client.read(cx).registry().read(cx);
    let is_known = registry
        .agent(agent)
        .is_some_and(|agent| !agent.is_custom());
    let name = if is_known { &agent.0 } else { CUSTOM_AGENT };
    let name = name.to_string();
    telemetry.update(cx, |telemetry, cx| telemetry.count_message(name, cx));
}

fn global(cx: &App) -> Option<Entity<Telemetry>> {
    cx.try_global::<GlobalTelemetry>()
        .map(|global| global.0.clone())
}

/// The user shares usage. Settings that couldn't be read may have said not to.
fn is_shared(cx: &App) -> bool {
    let store = AppSettingsStore::global(cx).read(cx);
    store.were_read_whole() && store.settings().share_usage
}

fn platform() -> String {
    if cfg!(target_family = "wasm") {
        "web".into()
    } else {
        format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
    }
}

fn today() -> NaiveDate {
    DateTime::<Utc>::from(crate::clock::now()).date_naive()
}

impl Telemetry {
    fn new(api: AccountApi, path: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            api,
            path,
            reporting: None,
            _hourly: cx.spawn(async move |this, cx| {
                let mut delay = STARTUP_DELAY;
                loop {
                    cx.background_executor().timer(delay).await;
                    delay = REPORT_INTERVAL;
                    let updated = this.update(cx, |this, cx| {
                        // Left in front over midnight, it's in use the next day too.
                        if cx.active_window().is_some() {
                            this.in_use(cx);
                        }
                        this.report(cx);
                    });
                    if updated.is_err() {
                        break;
                    }
                }
            }),
            _settings: cx.observe(&AppSettingsStore::global(cx), |this, _, cx| {
                if !AppSettingsStore::global(cx).read(cx).settings().share_usage {
                    this.forget();
                }
            }),
        }
    }

    /// Read afresh each time: a browser's tabs share it.
    fn kept(&self) -> Kept {
        crate::storage::load_state(&self.path).state
    }

    fn keep(&self, kept: &Kept) {
        serde_json::to_vec(kept)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| crate::storage::write_quickly(&self.path, &bytes))
            .log_err();
    }

    fn forget(&mut self) {
        self.reporting = None;
        if self.kept() != Kept::default() {
            self.keep(&Kept::default());
        }
    }

    fn in_use(&mut self, cx: &mut Context<Self>) {
        if is_shared(cx) && !self.kept().days.contains_key(&today()) {
            self.change_today(|_| {});
            self.report(cx);
        }
    }

    /// Goes with the next hourly report.
    fn count_message(&mut self, agent: String, cx: &mut Context<Self>) {
        if is_shared(cx) {
            self.change_today(|day| *day.messages.entry(agent).or_default() += 1);
        }
    }

    fn change_today(&self, change: impl FnOnce(&mut KeptDay)) {
        let today = today();
        let mut kept = self.kept();
        kept.days
            .retain(|day, _| (today - *day).num_days() <= KEPT_DAYS);
        let day = kept.days.entry(today).or_insert_with(|| KeptDay {
            version: String::new(),
            platform: platform(),
            messages: BTreeMap::new(),
            reported: false,
        });
        day.version = crate::server_client::VERSION.into();
        day.reported = false;
        change(day);
        self.keep(&kept);
    }

    /// Sends the days the server doesn't have, whole. One that fails goes with the next.
    fn report(&mut self, cx: &mut Context<Self>) {
        if !is_shared(cx) {
            return;
        }
        let mut kept = self.kept();
        let today = today();
        kept.days
            .retain(|day, kept| !kept.reported && (today - *day).num_days() <= KEPT_DAYS);
        if kept.days.is_empty() {
            return;
        }
        let install = match kept.install.take() {
            Some(install) => install,
            None => match self.new_install() {
                Ok(install) => install,
                Err(error) => {
                    log::warn!("couldn't make an install id: {error:#}");
                    return;
                }
            },
        };
        let api = self.api.clone();
        let sent = kept.days;
        self.reporting = Some(cx.spawn(async move |this, cx| {
            let report = Report {
                install: &install,
                days: sent
                    .iter()
                    .map(|(day, kept)| DayReport {
                        day: *day,
                        version: &kept.version,
                        platform: &kept.platform,
                        messages: &kept.messages,
                    })
                    .collect(),
            };
            if let Err(error) = api.report_usage(&report).await {
                log::info!("couldn't report usage: {error:#}");
                return;
            }
            this.update(cx, |this, _| {
                let mut kept = this.kept();
                for (day, sent) in &sent {
                    // A message sent meanwhile goes with the next.
                    if let Some(day) = kept.days.get_mut(day).filter(|day| *day == sent) {
                        day.reported = true;
                    }
                }
                this.keep(&kept);
            })
            .ok();
        }));
    }

    fn new_install(&self) -> Result<String> {
        use base64::Engine as _;
        let random = crate::user_account::crypto::random_salt_b64()?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(random)
            .context("reading the random bytes")?;
        let install: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut kept = self.kept();
        kept.install = Some(install.clone());
        self.keep(&kept);
        Ok(install)
    }
}

#[cfg(test)]
mod tests;
