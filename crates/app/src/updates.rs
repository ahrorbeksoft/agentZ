//! The app's own updates and one Update for the app and its servers (`design/updates/`,
//! steps 3 and 4 of its plan). The app reads GitHub's latest release 15 seconds after it
//! starts, every hour and 15 seconds after the Mac wakes (topic 1 A, t3code's timing); a newer
//! one is downloaded, checked and installed in place of the app in the background (topic 4
//! A), and only then shows, as Update in the title bar (topic 2 C), which also covers every
//! outdated server. Update lists what it reaches in a dialog first (topic 3 A); servers move
//! to the app's new version, then the app restarts. A development build, or a copy where
//! `install.sh` doesn't put it, only checks and shows. Settings › General › Updates and the
//! agentZ menu's Check for Updates… check on demand (topic 5 D), and the first launch of a new
//! version says so (topic 6 C).
//!
//! `install.rs` downloads and swaps the app, `plan.rs` lists what an Update reaches, `run.rs`
//! runs it, `button.rs` is the title bar's Update and its list, `dialog.rs` the dialog, and
//! `notice.rs` the notice after restarting.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription, Task, actions,
};
use http_client::HttpClient;
use releases::{DownloadStep, Release};
use util::ResultExt as _;

use crate::app_settings::AppSettingsStore;
use crate::confirm_dialog::ConfirmRequest;
use crate::server_client::VERSION;

mod button;
mod carried_drafts;
// The web app runs no server of its own to catch up with.
#[cfg(not(target_family = "wasm"))]
mod catch_up;
mod dialog;
#[cfg(not(target_family = "wasm"))]
mod install;
#[cfg(target_family = "wasm")]
#[path = "updates/install_web.rs"]
mod install;
mod notice;
mod plan;
mod run;
#[cfg(test)]
mod tests;
mod web_check;

pub(crate) use button::{UpdateButton, UpdateButtonEvent};
pub(crate) use carried_drafts::{
    CarriedDraft, carried_for, now as carried_now, register as register_composer,
};
pub(crate) use dialog::UpdateDialog;
pub(crate) use notice::render_updated_notice;

actions!(
    agentz,
    [
        /// Looks for a new release of agentZ now, and downloads it.
        CheckForUpdates
    ]
);

/// t3code's `AUTO_UPDATE_STARTUP_DELAY`: the first check, once the app has settled.
const STARTUP_DELAY: Duration = Duration::from_secs(15);
/// After the Mac wakes, once the network is back.
const WAKE_DELAY: Duration = Duration::from_secs(15);
/// t3code's and Zed's poll interval.
const CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// How often the web app checks `/version.json` for a newer deploy.
#[cfg(target_family = "wasm")]
const WEB_CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Zed's `UP_TO_DATE_DISPLAY_DURATION`, for a check asked for from the menu.
const UP_TO_DATE_DURATION: Duration = Duration::from_secs(4);
/// How long "Updated to agentZ …" stays in the corner.
const NOTICE_DURATION: Duration = Duration::from_secs(12);

/// Where the app's own update is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AppUpdate {
    /// Not checked yet, or nothing newer than this app.
    None,
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    Installing {
        version: String,
    },
    /// Installed in place of this app: Update restarts into it.
    Ready {
        version: String,
    },
    /// Newer than this app, which doesn't update itself, for `reason`.
    Available {
        version: String,
        reason: String,
    },
    /// Checking (when asked for), downloading or installing failed.
    Failed {
        error: String,
    },
}

pub(crate) enum UpdatesEvent {
    /// The window asks at once: whether to stop a server's turns or restart it, to update it, or
    /// to restart one that couldn't hand over and keeps running the old binary (topic 10 D).
    Ask(ConfirmRequest),
}

pub(crate) struct Updates {
    http_client: Arc<dyn HttpClient>,
    app: AppUpdate,
    /// The app may replace itself here; otherwise why not.
    installed_app: Result<PathBuf, String>,
    /// A check is reading the release.
    checking: bool,
    /// The check now, or the last one, was asked for, so its steps show in the title bar, as
    /// Zed shows them only for a manual check.
    manual: bool,
    checked_at: Option<SystemTime>,
    /// Check for Updates… found nothing: "Up to Date" shows for a moment.
    showing_up_to_date: bool,
    run: Option<run::UpdateRun>,
    /// Newer web build detected on the origin; while set, the browser must reload before
    /// updating any server or agent.
    web_reload: Option<web_check::WebVersion>,
    #[cfg(target_family = "wasm")]
    web_check_task: Option<Task<()>>,
    #[cfg(target_family = "wasm")]
    _web_check_timer: Option<Task<()>>,
    #[cfg(target_family = "wasm")]
    _web_visibility: Option<wasm_bindgen::closure::Closure<dyn FnMut()>>,
    /// The version this launch is the first of, after an update installed it.
    updated_notice: Option<String>,
    check_task: Option<Task<()>>,
    next_check: Option<Task<()>>,
    up_to_date_timer: Option<Task<()>>,
    notice_timer: Option<Task<()>>,
    /// This Mac's server as last caught up with (`catch_up.rs`), so it's acted on once.
    #[cfg(not(target_family = "wasm"))]
    caught_up_with: Option<catch_up::LocalServer>,
    #[cfg(not(target_family = "wasm"))]
    catch_up_task: Option<Task<()>>,
    /// Restart to Update was asked for, in a test, where nothing relaunches.
    #[cfg(test)]
    restarted_for_test: bool,
    /// What the restart in a test carried of the composers.
    #[cfg(test)]
    carried_for_test: Vec<CarriedDraft>,
    #[cfg(test)]
    installed_version_for_test: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<UpdatesEvent> for Updates {}

struct GlobalUpdates(Entity<Updates>);

impl Global for GlobalUpdates {}

pub(crate) fn init(http_client: Arc<dyn HttpClient>, cx: &mut App) {
    dialog::init(cx);
    let updates = cx.new(|cx| {
        let installed_app = install::installed_app();
        let mut this = Updates::new(http_client, installed_app.clone(), cx);
        let weak = cx.weak_entity();
        this._subscriptions.push(cx.on_system_wake(move |cx| {
            weak.update(cx, |this, cx| this.schedule_check(WAKE_DELAY, cx))
                .ok();
        }));
        let settings = AppSettingsStore::global(cx);
        this._subscriptions
            .push(cx.observe(&settings, |this, _, cx| {
                if !automatic_updates(cx) {
                    this.next_check = None;
                } else if this.next_check.is_none() && this.check_task.is_none() {
                    this.schedule_check(STARTUP_DELAY, cx);
                }
            }));
        this.schedule_check(STARTUP_DELAY, cx);
        // The first launch of a version an update installed says so, and the app it replaced
        // goes.
        this.updated_notice = install::take_updated_to(&install::updates_dir(), VERSION);
        if this.updated_notice.is_some() {
            this.notice_timer = Some(this.dismiss_notice_after(NOTICE_DURATION, cx));
        }
        if let Ok(app) = installed_app {
            // Started now; nothing waits for it.
            drop(install::on_runtime(async move {
                install::remove_previous(&app).await.log_err();
            }));
        }
        let updates_dir = install::updates_dir();
        carried_drafts::restore(
            carried_drafts::take(&updates_dir),
            #[cfg(not(target_family = "wasm"))]
            updates_dir,
            cx,
        );
        #[cfg(not(target_family = "wasm"))]
        if let Some(machines) = crate::machines::Machines::try_global(cx) {
            let local = machines.read(cx).local_client().clone();
            let subscription = this.watch_local_server(&local, cx);
            this._subscriptions.push(subscription);
        }
        #[cfg(target_family = "wasm")]
        this.start_web_checks(cx);
        this
    });
    cx.set_global(GlobalUpdates(updates));
    cx.on_action(|_: &CheckForUpdates, cx| {
        Updates::global(cx).update(cx, |updates, cx| updates.check(true, cx))
    });
}

/// Updates for the views' tests: nothing checks by itself, and `installed_app` says where the
/// app would install.
#[cfg(test)]
pub(crate) fn init_for_test(cx: &mut App) {
    dialog::init(cx);
    let updates = cx.new(|cx| {
        Updates::new(
            http_client::FakeHttpClient::with_404_response(),
            Err("Runs from target/debug, so it doesn't update itself.".into()),
            cx,
        )
    });
    cx.set_global(GlobalUpdates(updates));
}

/// Settings › General › Updates › Download updates automatically. Never in the web app: the
/// page is the update, served with each release, so it has nothing to download, and asking
/// GitHub from a browser only fails.
fn automatic_updates(cx: &App) -> bool {
    !cfg!(target_family = "wasm")
        && AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .download_updates
}

/// Refreshes the agent registry on every connected machine so manual update checks discover
/// newly released agent versions too.
fn refresh_machine_registries(cx: &mut App) {
    let Some(machines) = crate::machines::Machines::try_global(cx) else {
        return;
    };
    let clients: Vec<_> = machines.read(cx).clients().into_iter().cloned().collect();
    for client in clients {
        let registry = client.read(cx).registry().clone();
        registry.update(cx, |registry, cx| registry.refresh(cx));
    }
}

impl Updates {
    fn new(
        http_client: Arc<dyn HttpClient>,
        installed_app: Result<PathBuf, String>,
        _: &mut Context<Self>,
    ) -> Self {
        Self {
            http_client,
            app: AppUpdate::None,
            installed_app,
            checking: false,
            manual: false,
            checked_at: None,
            showing_up_to_date: false,
            run: None,
            web_reload: None,
            #[cfg(target_family = "wasm")]
            web_check_task: None,
            #[cfg(target_family = "wasm")]
            _web_check_timer: None,
            #[cfg(target_family = "wasm")]
            _web_visibility: None,
            updated_notice: None,
            check_task: None,
            next_check: None,
            up_to_date_timer: None,
            notice_timer: None,
            #[cfg(not(target_family = "wasm"))]
            caught_up_with: None,
            #[cfg(not(target_family = "wasm"))]
            catch_up_task: None,
            #[cfg(test)]
            restarted_for_test: false,
            #[cfg(test)]
            carried_for_test: Vec::new(),
            #[cfg(test)]
            installed_version_for_test: None,
            _subscriptions: Vec::new(),
        }
    }

    pub(crate) fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalUpdates>().0.clone()
    }

    pub(crate) fn app(&self) -> &AppUpdate {
        &self.app
    }

    pub(crate) fn web_reload(&self) -> Option<&web_check::WebVersion> {
        self.web_reload.as_ref()
    }

    #[cfg(any(target_family = "wasm", test))]
    pub(crate) fn set_web_reload(
        &mut self,
        version: Option<web_check::WebVersion>,
        cx: &mut Context<Self>,
    ) {
        if self.web_reload != version {
            self.web_reload = version;
            cx.notify();
        }
    }

    /// Checks `/version.json` for a newer web build (no-op on native builds).
    #[cfg_attr(not(target_family = "wasm"), allow(unused_variables))]
    pub(crate) fn check_web(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        {
            self.web_check_task = Some(cx.spawn(async move |this, cx| {
                if let Some(deployed) = web_check::check_deployed().await {
                    this.update(cx, |this, cx| this.set_web_reload(Some(deployed), cx))
                        .ok();
                }
            }));
        }
    }

    /// Updates the service worker, drops the older builds' caches, and reloads the browser page.
    pub(crate) fn hard_reload_web(&self) {
        #[cfg(target_family = "wasm")]
        if let Some(deployed) = &self.web_reload {
            web_check::hard_reload(deployed.build.clone());
        }
    }

    #[cfg(target_family = "wasm")]
    fn start_web_checks(&mut self, cx: &mut Context<Self>) {
        self.check_web(cx);
        let weak = cx.weak_entity();
        self._web_check_timer = Some(cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(WEB_CHECK_INTERVAL).await;
                if weak.update(cx, |this, cx| this.check_web(cx)).is_err() {
                    break;
                }
            }
        }));
        let weak = cx.weak_entity();
        let mut async_app = cx.to_async();
        self._web_visibility = Some(web_check::watch_visibility(move || {
            weak.update(&mut async_app, |this, cx| this.check_web(cx))
                .ok();
        }));
    }

    pub(crate) fn is_checking(&self) -> bool {
        self.checking
    }

    pub(crate) fn is_manual(&self) -> bool {
        self.manual
    }

    pub(crate) fn checked_at(&self) -> Option<SystemTime> {
        self.checked_at
    }

    pub(crate) fn showing_up_to_date(&self) -> bool {
        self.showing_up_to_date
    }

    /// Why this app doesn't update itself, when it doesn't.
    pub(crate) fn not_installable(&self) -> Option<&str> {
        self.installed_app.as_ref().err().map(String::as_str)
    }

    /// The version installed in place of this app, which Update restarts into.
    pub(crate) fn ready_version(&self) -> Option<&str> {
        match &self.app {
            AppUpdate::Ready { version } => Some(version),
            _ => None,
        }
    }

    pub(crate) fn updated_notice(&self) -> Option<&str> {
        self.updated_notice.as_deref()
    }

    pub(crate) fn dismiss_updated_notice(&mut self, cx: &mut Context<Self>) {
        self.updated_notice = None;
        self.notice_timer = None;
        cx.notify();
    }

    fn dismiss_notice_after(&self, delay: Duration, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.dismiss_updated_notice(cx))
                .ok();
        })
    }

    /// The next automatic check, `delay` from now, in place of the one waiting.
    fn schedule_check(&mut self, delay: Duration, cx: &mut Context<Self>) {
        if !automatic_updates(cx) {
            self.next_check = None;
            return;
        }
        self.next_check = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
                this.next_check = None;
                this.check(false, cx);
            })
            .ok();
        }));
    }

    /// Reads the latest release and, when it's newer than this app (or than the update
    /// already installed), downloads and installs it. `manual` when asked for, so its steps
    /// and its failure show; an automatic check that fails only logs, and the next one tries
    /// again.
    pub(crate) fn check(&mut self, manual: bool, cx: &mut Context<Self>) {
        // The web app is updated where it's served (`automatic_updates`).
        if cfg!(target_family = "wasm") {
            if manual {
                self.check_web(cx);
                refresh_machine_registries(cx);
            }
            return;
        }
        if manual {
            refresh_machine_registries(cx);
            self.manual = true;
            self.showing_up_to_date = false;
            self.up_to_date_timer = None;
            if matches!(self.app, AppUpdate::Failed { .. }) {
                self.app = AppUpdate::None;
            }
            cx.notify();
        }
        let busy = self.checking
            || matches!(
                self.app,
                AppUpdate::Downloading { .. } | AppUpdate::Installing { .. }
            );
        if busy {
            // Its download may still fail, so the next look isn't given up.
            if !manual {
                self.schedule_check(CHECK_INTERVAL, cx);
            }
            return;
        }
        self.manual = manual;
        self.checking = true;
        cx.notify();
        let http_client = self.http_client.clone();
        let current = self.ready_version().unwrap_or(VERSION).to_string();
        let releases_url = releases::releases_url();
        self.check_task = Some(cx.spawn(async move |this, cx| {
            let read = cx.background_spawn(async move {
                releases::read_release(http_client.as_ref(), &releases_url, None).await
            });
            let release = read.await;
            let release = this
                .update(cx, |this, cx| {
                    this.checking = false;
                    // This is that task: dropping its handle here would cancel it at its
                    // next await, before a download it starts can finish.
                    if let Some(task) = this.check_task.take() {
                        task.detach();
                    }
                    this.schedule_check(CHECK_INTERVAL, cx);
                    cx.notify();
                    // Check for Updates may have been asked for meanwhile.
                    this.found(release, &current, this.manual, cx)
                })
                .ok()
                .flatten();
            if let Some(release) = release {
                Self::download(this, release, cx).await;
            }
        }));
    }

    /// What a check found: nothing newer, or the release to download, when this app updates
    /// itself.
    fn found(
        &mut self,
        release: anyhow::Result<Release>,
        current: &str,
        manual: bool,
        cx: &mut Context<Self>,
    ) -> Option<Release> {
        let release = match release {
            Ok(release) => release,
            Err(error) => {
                log::warn!("checking for updates failed: {error:#}");
                if manual {
                    self.app = AppUpdate::Failed {
                        error: format!("Couldn't check for updates: {error:#}"),
                    };
                }
                return None;
            }
        };
        self.checked_at = Some(crate::clock::now());
        if !releases::is_newer(release.version(), current) {
            if manual && self.ready_version().is_none() {
                self.show_up_to_date(cx);
            }
            if !matches!(self.app, AppUpdate::Ready { .. }) {
                self.app = AppUpdate::None;
            }
            return None;
        }
        match &self.installed_app {
            Err(reason) => {
                self.app = AppUpdate::Available {
                    version: release.version().to_string(),
                    reason: reason.clone(),
                };
                None
            }
            Ok(_) => Some(release),
        }
    }

    fn show_up_to_date(&mut self, cx: &mut Context<Self>) {
        self.showing_up_to_date = true;
        self.up_to_date_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UP_TO_DATE_DURATION).await;
            this.update(cx, |this, cx| {
                this.showing_up_to_date = false;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Downloads, checks and installs the release in place of the app, its steps shown as
    /// they come.
    async fn download(this: gpui::WeakEntity<Self>, release: Release, cx: &mut gpui::AsyncApp) {
        let version = release.version().to_string();
        let Ok((http_client, Ok(app))) = this.update(cx, |this, cx| {
            this.app = AppUpdate::Downloading {
                version: version.clone(),
                percent: None,
            };
            cx.notify();
            (this.http_client.clone(), this.installed_app.clone())
        }) else {
            return;
        };
        let (sender, mut steps) = mpsc::unbounded();
        let install = install::on_runtime(async move {
            let asset = install::asset_name()
                .await
                .ok_or_else(|| anyhow::anyhow!("agentZ isn't released for this computer"))?;
            install::download_and_install(
                http_client.as_ref(),
                &release,
                &asset,
                &app,
                &install::updates_dir(),
                &|step| {
                    sender.unbounded_send(step).ok();
                },
            )
            .await
            .map_err(anyhow::Error::from)
        });
        while let Some(step) = steps.next().await {
            this.update(cx, |this, cx| {
                this.app = match step {
                    DownloadStep::Downloading { received, total } => AppUpdate::Downloading {
                        version: version.clone(),
                        percent: total
                            .filter(|total| *total > 0)
                            .map(|total| (received.saturating_mul(100) / total).min(100) as u8),
                    },
                    DownloadStep::Verifying | DownloadStep::Installing => AppUpdate::Installing {
                        version: version.clone(),
                    },
                };
                cx.notify();
            })
            .ok();
        }
        let result = match install.await {
            Ok(result) => result,
            Err(error) => Err(anyhow::anyhow!("the update stopped: {error}")),
        };
        this.update(cx, |this, cx| {
            this.app = match result {
                Ok(()) => {
                    log::info!("installed agentZ {version}; it opens on Restart to Update");
                    AppUpdate::Ready { version }
                }
                Err(error) => {
                    log::error!("updating agentZ failed: {error:#}");
                    AppUpdate::Failed {
                        error: format!("{error:#}"),
                    }
                }
            };
            cx.notify();
        })
        .ok();
    }

    /// Opens the installed update and quits (topic 4 A). The app is only a window onto its
    /// servers, so this stops nothing.
    fn restart(&mut self, cx: &mut Context<Self>) {
        let Ok(app) = self.installed_app.clone() else {
            return;
        };
        // What's typed goes with it: a composer's text reaches its machine only while it's
        // connected, and this app may have been refused by its own server's update.
        let drafts = carried_drafts::collect(cx);
        #[cfg(test)]
        {
            drop(app);
            self.restarted_for_test = true;
            self.carried_for_test = drafts;
        }
        #[cfg(not(test))]
        cx.spawn(async move |this, cx| {
            #[cfg(not(target_family = "wasm"))]
            carried_drafts::write(&install::updates_dir(), &drafts).log_err();
            #[cfg(target_family = "wasm")]
            drop(drafts);
            let relaunch = install::on_runtime(async move { install::relaunch(&app).await }).await;
            let relaunch = match relaunch {
                Ok(result) => result,
                Err(error) => Err(anyhow::anyhow!("the restart stopped: {error}")),
            };
            match relaunch {
                Ok(()) => cx.update(|cx| cx.quit()),
                Err(error) => {
                    log::error!("restarting into the update failed: {error:#}");
                    // The composers still hold what was theirs.
                    #[cfg(not(target_family = "wasm"))]
                    {
                        let waiting = cx.update(|cx| carried_drafts::waiting(cx));
                        carried_drafts::write(&install::updates_dir(), &waiting).log_err();
                    }
                    this.update(cx, |this, cx| {
                        this.app = AppUpdate::Failed {
                            error: format!("Couldn't restart: {error:#}"),
                        };
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_app_for_test(&mut self, app: AppUpdate, cx: &mut Context<Self>) {
        self.app = app;
        if matches!(self.app, AppUpdate::Ready { .. }) {
            self.installed_app = Ok(PathBuf::from("/Applications/agentZ.app"));
        }
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn restarted_for_test(&self) -> bool {
        self.restarted_for_test
    }

    #[cfg(test)]
    pub(crate) fn carried_for_test(&self) -> &[CarriedDraft] {
        &self.carried_for_test
    }
}
