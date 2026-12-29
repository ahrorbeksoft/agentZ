//! Global GPUI entity managing the user's agentZ account session (`design/user-account`): who's
//! signed in, how, and the devices signed in with it. Its automatic encrypted cloud sync is
//! `store/sync.rs`, Cloud Relay's part `store/relay.rs` and the browser's `store/browser.rs`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use gpui::{
    App, AppContext as _, AsyncApp, Context, Entity, Global, Subscription, Task, TaskExt as _,
    WeakEntity,
};
use http_client::HttpClient;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::api::{
    AccountApi, AuthResponse, ChangePasswordRequest, ChangePasswordVault, DeviceSession,
    LoginRequest, RegisterRequest, is_unauthorized,
};
use super::crypto::{
    DEFAULT_KDF_ITERATIONS, WrongVaultKey, derive_keys_aside, encode_vault_key, encrypt_vault,
    random_salt_b64,
};
use super::vault::{AccountSync, SyncCategories, VaultPayload, merge_vaults};

mod browser;
mod connected_apps;
#[cfg(test)]
pub(crate) use browser::sign_out_confirmation;
pub(crate) use browser::sign_out_or_confirm;
mod model_defaults;
mod relay;
mod sync;
use sync::{HeldVault, Local, SyncReason, Synced};

use crate::app_settings::AppSettingsStore;
use crate::storage;

fn current_device_name() -> String {
    #[cfg(target_family = "wasm")]
    return crate::web_storage::browser_name();
    #[cfg(not(target_family = "wasm"))]
    crate::server_client::this_mac_name()
}

const DEVICE_KIND: &str = if cfg!(target_family = "wasm") {
    "browser"
} else {
    "desktop"
};

const DEBOUNCE_PUSH: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_secs(60);

struct GlobalUserAccount(Entity<UserAccountStore>);
impl Global for GlobalUserAccount {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FirstSyncChoice {
    Merge,
    UseCloud,
    PushLocal,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PendingFirstSync {
    pub local_machines: usize,
    pub cloud_machines: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SyncStatus {
    SignedOut,
    SessionExpired(String),
    Idle,
    Syncing,
    Synced { at: i64 },
    NeedsFirstSyncChoice(PendingFirstSync),
    Error(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredAccountSession {
    user_id: String,
    username: String,
    session_id: String,
    session_token: String,
    vault_key_b64: String,
    #[serde(default)]
    last_synced_at: Option<i64>,
    #[serde(default)]
    categories: SyncCategories,
    /// This device's setup and the account's haven't been put together yet, and the user may
    /// have put off saying how: nothing syncs either way until they do, after a restart and in
    /// a browser's other tabs too.
    #[serde(default)]
    asks_first_sync: bool,
    /// Signed in with Remember me, as the desktop app always is. A browser signed in without
    /// it may be anyone's, so it only reads the account: it never changes the vault.
    #[serde(default = "remembered_by_default")]
    remembered: bool,
    /// The machines the app reached since signing in, by their server's id: each is given the
    /// account's model preferences once, as it's first reached (`store/model_defaults.rs`).
    /// One emptied later is the user's doing.
    #[serde(default)]
    given_models: BTreeSet<String>,
}

fn remembered_by_default() -> bool {
    true
}

pub(crate) struct UserAccountStore {
    api: AccountApi,
    persist: bool,
    session: Option<StoredAccountSession>,
    status: SyncStatus,
    session_writes: projects::OrderedWrites,
    /// The account's whole vault, to send a change without fetching it first. `None` until the
    /// first sync after a start.
    held: Option<HeldVault>,
    /// The sync that's running, and what asked for another meanwhile.
    running_sync: Option<Task<()>>,
    next_sync: Option<SyncReason>,
    /// The synced settings as they last changed, so a change to anything else (the sidebar
    /// hidden, a project picked) sends nothing.
    last_captured: Option<VaultPayload>,
    /// When a synced setting that hasn't gone up was changed here.
    edited_at: Option<i64>,
    seen_models: Option<model_defaults::SeenModels>,
    sessions: Vec<DeviceSession>,
    loading_sessions: bool,
    /// Another device is being signed out.
    ending_session: bool,
    /// What the list of devices last failed with, and at what.
    devices_error: Option<(&'static str, String)>,
    /// A new account or password is on its way, which the server may have taken already.
    committing: bool,
    apps: connected_apps::AppsState,
    pending_push: Option<Task<()>>,
    _poll_task: Task<()>,
    #[cfg(target_family = "wasm")]
    _storage_task: Option<Task<()>>,
    _settings_subscription: Option<Subscription>,
    _models_subscription: Option<Subscription>,
}

pub(crate) fn init(http: Arc<dyn HttpClient>, cx: &mut App) {
    let api = AccountApi::new(http);
    let store = cx.new(|cx| UserAccountStore::new(api, true, cx));
    cx.set_global(GlobalUserAccount(store));
}

#[cfg(test)]
pub(crate) fn init_with_client(api: AccountApi, cx: &mut App) {
    let store = cx.new(|cx| UserAccountStore::new(api, false, cx));
    cx.set_global(GlobalUserAccount(store));
}

impl UserAccountStore {
    pub(crate) fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalUserAccount>()
            .map(|global| global.0.clone())
    }

    fn new(api: AccountApi, persist: bool, cx: &mut Context<Self>) -> Self {
        let session = if persist { load_session() } else { None };
        let status = status_of(session.as_ref());
        let settings_subscription = AppSettingsStore::try_global(cx).map(|settings_store| {
            cx.observe(&settings_store, |this, _, cx| this.on_settings_changed(cx))
        });

        let poll_task = cx.spawn(async move |this, cx| {
            // Once shortly after startup if already signed in, then every minute.
            cx.background_executor().timer(Duration::from_secs(2)).await;
            while this
                .update(cx, |this, cx| {
                    // Again where the account's server couldn't be asked before.
                    this.learn_connected_apps(cx);
                    this.sync(SyncReason::Poll, cx)
                })
                .is_ok()
            {
                cx.background_executor().timer(POLL_INTERVAL).await;
            }
        });

        #[cfg(target_family = "wasm")]
        let storage_task = if persist {
            browser::watch_storage(cx)
        } else {
            None
        };

        let mut this = Self {
            api,
            persist,
            session,
            status,
            session_writes: projects::OrderedWrites::default(),
            held: None,
            running_sync: None,
            next_sync: None,
            last_captured: None,
            edited_at: None,
            seen_models: None,
            sessions: Vec::new(),
            apps: Default::default(),
            loading_sessions: false,
            ending_session: false,
            devices_error: None,
            committing: false,
            pending_push: None,
            _poll_task: poll_task,
            #[cfg(target_family = "wasm")]
            _storage_task: storage_task,
            _settings_subscription: settings_subscription,
            _models_subscription: Self::watch_models(cx),
        };
        this.settle_unread_settings(cx);
        this
    }

    pub(crate) fn base_url(&self) -> &str {
        self.api.base_url()
    }

    pub(crate) fn is_signed_in(&self) -> bool {
        self.session.is_some()
    }

    pub(crate) fn username(&self) -> Option<&str> {
        self.session.as_ref().map(|s| s.username.as_str())
    }

    pub(crate) fn status(&self) -> &SyncStatus {
        &self.status
    }

    pub(crate) fn last_synced_at(&self) -> Option<i64> {
        self.session.as_ref().and_then(|s| s.last_synced_at)
    }

    pub(crate) fn categories(&self) -> SyncCategories {
        self.session
            .as_ref()
            .map(|s| s.categories.clone())
            .unwrap_or_default()
    }

    pub(crate) fn sessions(&self) -> &[DeviceSession] {
        &self.sessions
    }

    pub(crate) fn is_ending_session(&self) -> bool {
        self.ending_session
    }

    /// Why the devices couldn't be loaded, or one signed out.
    pub(crate) fn devices_error(&self) -> Option<&(&'static str, String)> {
        self.devices_error.as_ref()
    }

    /// Whether the account is being made, or its password changed, so that the dialog that asked
    /// stays: closed then, this device missed the key that opens the vault from then on.
    pub(crate) fn is_committing(&self) -> bool {
        self.committing
    }

    fn set_committing(&mut self, committing: bool, cx: &mut Context<Self>) {
        self.committing = committing;
        if committing {
            // One that started while the keys were derived still has the old one, and would say
            // that the password was changed elsewhere.
            self.running_sync = None;
            self.next_sync = None;
        }
        cx.notify();
    }

    pub(crate) fn is_loading_sessions(&self) -> bool {
        self.loading_sessions
    }

    pub(crate) fn pending_first_sync(&self) -> Option<&PendingFirstSync> {
        match &self.status {
            SyncStatus::NeedsFirstSyncChoice(pending) => Some(pending),
            _ => None,
        }
    }

    pub(crate) fn has_pending_first_sync(&self) -> bool {
        self.pending_first_sync().is_some()
    }

    /// Keeps the session as it is now, or removes the kept one once signed out: in the
    /// background, a later one never overtaken by an earlier.
    fn save_session(&mut self, cx: &mut Context<Self>) {
        self.write_session(cx).detach_and_log_err(cx);
    }

    fn write_session(&mut self, cx: &mut Context<Self>) -> Task<Result<()>> {
        if !self.persist {
            return Task::ready(Ok(()));
        }
        let session = self.session.clone();
        let write = self.session_writes.next();
        cx.background_spawn(async move {
            write.write(|| match &session {
                Some(session) => save_session(session),
                None => storage::remove(&session_path()),
            })
        })
    }

    /// Whoever was signed in isn't any more: nothing of their sync is left to go on.
    fn leave_session(&mut self, status: SyncStatus, cx: &mut Context<Self>) {
        self.session = None;
        self.reset_sync();
        self.sessions.clear();
        self.devices_error = None;
        self.apps = Default::default();
        self.loading_sessions = false;
        self.status = status;
        self.update_account(cx, |account| *account = AccountSync::default());
        cx.notify();
    }

    fn reset_sync(&mut self) {
        self.held = None;
        self.running_sync = None;
        self.next_sync = None;
        self.pending_push = None;
        self.last_captured = None;
        self.edited_at = None;
    }

    pub(crate) fn set_category(
        &mut self,
        update: impl FnOnce(&mut SyncCategories),
        cx: &mut Context<Self>,
    ) {
        let Some(session) = &mut self.session else {
            return;
        };
        update(&mut session.categories);
        self.save_session(cx);
        cx.notify();
        // Switched on, what it held back goes both ways.
        self.sync(SyncReason::Poll, cx);
    }

    /// Creates a new account, signs in, and uploads this device's initial encrypted vault.
    pub(crate) fn register(
        &mut self,
        username: String,
        password: String,
        invite_code: String,
        remember: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let api = self.api.clone();
        let device_name = current_device_name();
        cx.spawn(async move |this, cx| {
            let salt = random_salt_b64()?;
            let derived =
                derive_keys_aside(password, salt.clone(), DEFAULT_KDF_ITERATIONS, cx).await?;
            this.update(cx, |this, cx| this.set_committing(true, cx))?;
            let auth = api
                .register(&RegisterRequest {
                    username: username.trim(),
                    invite_code: invite_code.trim(),
                    client_salt: &salt,
                    kdf_iterations: DEFAULT_KDF_ITERATIONS,
                    auth_key: &derived.auth_key_b64,
                    device_name: &device_name,
                    device_kind: DEVICE_KIND,
                    remember,
                })
                .await;
            this.update(cx, |this, cx| this.set_committing(false, cx))?;
            let auth = auth?;
            let vault = HeldVault::empty();
            Self::signed_in(&this, auth, &derived.vault_key, remember, vault, cx).await?;
            Ok(())
        })
    }

    /// Signs in to an existing account and runs first-sign-in sync (prompting Merge / Replace
    /// if both this device and the cloud vault have existing setup, per topic 5 B).
    pub(crate) fn login(
        &mut self,
        username: String,
        password: String,
        remember: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<bool>> {
        let api = self.api.clone();
        let device_name = current_device_name();
        cx.spawn(async move |this, cx| {
            let trimmed = username.trim().to_string();
            let prelogin = api.prelogin(&trimmed).await?;
            let derived =
                derive_keys_aside(password, prelogin.client_salt, prelogin.kdf_iterations, cx)
                    .await?;
            let auth = api
                .login(&LoginRequest {
                    username: &trimmed,
                    auth_key: &derived.auth_key_b64,
                    device_name: &device_name,
                    device_kind: DEVICE_KIND,
                    remember,
                })
                .await?;
            let vault = sync::fetch(&api, &auth.session_token, &derived.vault_key, None).await?;
            Self::signed_in(&this, auth, &derived.vault_key, remember, vault, cx).await
        })
    }

    /// Keeps the session, then puts this device's setup and the account's together. Returns
    /// whether the user is asked how.
    async fn signed_in(
        this: &WeakEntity<Self>,
        auth: AuthResponse,
        vault_key: &[u8; 32],
        remember: bool,
        vault: HeldVault,
        cx: &mut AsyncApp,
    ) -> Result<bool> {
        let session = StoredAccountSession {
            user_id: auth.user.id,
            username: auth.user.username,
            session_id: auth.session_id,
            session_token: auth.session_token,
            vault_key_b64: encode_vault_key(vault_key),
            last_synced_at: None,
            categories: SyncCategories::default(),
            asks_first_sync: true,
            remembered: remember,
            given_models: BTreeSet::new(),
        };
        let written = this.update(cx, |this, cx| {
            this.reset_sync();
            if this.persist {
                keep_signed_in_data(remember)?;
            }
            this.apps = Default::default();
            this.session = Some(session);
            anyhow::Ok(this.write_session(cx))
        })??;
        if let Err(error) = written.await {
            this.update(cx, |this, cx| this.leave_session(SyncStatus::SignedOut, cx))?;
            return Err(error);
        }
        this.update(cx, |this, cx| {
            let asks = this.settle_first_sync(vault, cx);
            this.refresh_sessions(cx);
            cx.notify();
            asks
        })
    }

    pub(crate) fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.sign_out_and(false, cx);
    }

    /// Signs out, and with `delete_local_data` (offered on the web) then deletes everything
    /// agentZ keeps in this browser and reloads (`browser_data.rs`).
    pub(crate) fn sign_out_and(&mut self, delete_local_data: bool, cx: &mut Context<Self>) {
        let previous = self.session.clone();
        self.leave_session(SyncStatus::SignedOut, cx);
        self.save_session(cx);
        #[cfg(target_family = "wasm")]
        self.clear_browser_synced_machines(cx);

        let api = self.api.clone();
        let persist = self.persist;
        cx.spawn(async move |_, _| {
            // Ended before a reload, which would cancel the request.
            if let Some(session) = previous
                && let Err(error) = api.logout(&session.session_token).await
            {
                log::warn!("signing out on the server: {error:#}");
            }
            if persist {
                browser::after_sign_out(delete_local_data).await;
            }
        })
        .detach();
    }

    /// On web, signing out disconnects synced machines and removes their browser tokens from
    /// `localStorage` so a shared browser does not retain live credentials.
    #[cfg(target_family = "wasm")]
    fn clear_browser_synced_machines(&mut self, cx: &mut Context<Self>) {
        crate::web_storage::forget_all_tokens().log_err();
        if let Some(settings_store) = AppSettingsStore::try_global(cx) {
            settings_store.update(cx, |store, cx| {
                store.update(|settings| settings.machines.clear(), cx);
            });
        }
    }

    fn handle_session_expired(&mut self, token: &str, message: String, cx: &mut Context<Self>) {
        if !self.is_session(token) {
            return;
        }
        self.leave_session(SyncStatus::SessionExpired(message), cx);
        self.save_session(cx);
        if self.persist {
            // Ended from another device, or by a password change: this browser keeps nothing
            // of the account, as Delete local data.
            browser::session_ended(cx);
        }
    }

    #[cfg(any(target_family = "wasm", test))]
    fn apply_external_session(
        &mut self,
        stored: Option<StoredAccountSession>,
        cx: &mut Context<Self>,
    ) {
        let Some(next) = stored else {
            if self.session.is_some() {
                self.leave_session(SyncStatus::SignedOut, cx);
                #[cfg(target_family = "wasm")]
                self.clear_browser_synced_machines(cx);
            }
            return;
        };
        let answered = self
            .session
            .as_ref()
            .filter(|session| session.session_token == next.session_token)
            .map(|session| session.asks_first_sync && !next.asks_first_sync);
        match answered {
            // How another tab stands: this one has its own copy of the settings, and its own
            // sync brings them up to date.
            Some(false) => {
                self.session = Some(next);
                cx.notify();
            }
            // The first sync's question was answered there, and the account holds the answer.
            Some(true) => {
                self.session = Some(next);
                self.reset_sync();
                let base = self.nothing_changed_here(cx);
                self.update_account(cx, |account| account.base = base.map(Into::into));
                self.set_status(status_of(self.session.as_ref()), cx);
                self.sync(SyncReason::Asked, cx);
            }
            None => {
                self.reset_sync();
                self.sessions.clear();
                self.devices_error = None;
                self.apps = Default::default();
                self.status = status_of(Some(&next));
                self.session = Some(next);
                cx.notify();
                self.sync(SyncReason::Asked, cx);
                self.refresh_sessions(cx);
            }
        }
    }

    /// What the session's file holds, for a test to start the app again with.
    #[cfg(test)]
    pub(crate) fn kept_session_for_test(&self) -> String {
        serde_json::to_string(&self.session).expect("the session's file")
    }

    /// Started with the session kept, as [`Self::new`] reads it.
    #[cfg(test)]
    pub(crate) fn start_with_for_test(&mut self, session: String, cx: &mut Context<Self>) {
        self.session = serde_json::from_str(&session).expect("the session's file");
        self.status = status_of(self.session.as_ref());
        self.reset_sync();
        self.settle_unread_settings(cx);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn held_vault_for_test(&self) -> Option<&VaultPayload> {
        self.held.as_ref().map(|held| &held.vault)
    }

    /// The app quit: nothing of it runs any more.
    #[cfg(test)]
    pub(crate) fn close_for_test(&mut self, _: &mut Context<Self>) {
        self.reset_sync();
        self._poll_task = Task::ready(());
        self._settings_subscription = None;
        self._models_subscription = None;
    }

    #[cfg(test)]
    pub(crate) fn simulate_external_sign_out(&mut self, cx: &mut Context<Self>) {
        self.apply_external_session(None, cx);
    }

    pub(crate) fn refresh_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.session.as_ref().map(|s| s.session_token.clone()) else {
            return;
        };
        self.loading_sessions = true;
        cx.notify();
        self.refresh_connected_apps(cx);
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let result = api.list_sessions(&token).await;
            let _ = this.update(cx, |this, cx| {
                this.loading_sessions = false;
                match result {
                    Ok(sessions) => {
                        this.sessions = sessions;
                        this.devices_error = None;
                        cx.notify();
                    }
                    Err(error) if is_unauthorized(&error) => {
                        this.handle_session_expired(&token, format!("{error:#}"), cx);
                    }
                    Err(error) => {
                        log::warn!("failed to load account sessions: {error:#}");
                        this.devices_error =
                            Some(("Couldn't load your devices", format!("{error:#}")));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn revoke_session(&mut self, session_id: String, cx: &mut Context<Self>) {
        let Some(token) = self.session.as_ref().map(|s| s.session_token.clone()) else {
            return;
        };
        if std::mem::replace(&mut self.ending_session, true) {
            return;
        }
        cx.notify();
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let result = api.revoke_session(&token, &session_id).await;
            this.update(cx, |this, cx| {
                this.ending_session = false;
                match result {
                    Ok(()) => {
                        this.sessions.retain(|session| session.id != session_id);
                        this.devices_error = None;
                    }
                    Err(error) if is_unauthorized(&error) => {
                        this.handle_session_expired(&token, format!("{error:#}"), cx);
                    }
                    Err(error) => {
                        log::warn!("failed to revoke account session: {error:#}");
                        this.devices_error =
                            Some(("Couldn't sign out the device", format!("{error:#}")));
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    pub(crate) fn change_password(
        &mut self,
        current_password: String,
        new_password: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(session) = self.session.clone() else {
            return Task::ready(Err(anyhow!("Not signed in.")));
        };
        let api = self.api.clone();
        let Local {
            base,
            side: local,
            models_machine,
        } = self.local_side(cx);
        let edited_at = self.edited_at;
        // It would send the vault under the key that's about to change.
        self.running_sync = None;
        self.next_sync = None;
        self.pending_push = None;
        cx.spawn(async move |this, cx| {
            let prelogin = api.prelogin(&session.username).await?;
            let current_keys = derive_keys_aside(
                current_password,
                prelogin.client_salt,
                prelogin.kdf_iterations,
                cx,
            )
            .await?;
            let new_salt = random_salt_b64()?;
            let new_keys =
                derive_keys_aside(new_password, new_salt.clone(), DEFAULT_KDF_ITERATIONS, cx)
                    .await?;

            // The latest whole, to re-encrypt the most up-to-date vault.
            let token = &session.session_token;
            let held = match sync::fetch(&api, token, &current_keys.vault_key, None).await {
                Ok(held) => held,
                // The account server's words, for the password it would refuse next.
                Err(error) if error.is::<WrongVaultKey>() => {
                    return Err(error.context("Current password is incorrect."));
                }
                Err(error) => {
                    if is_unauthorized(&error) {
                        let message = format!("{error:#}");
                        this.update(cx, |this, cx| {
                            this.handle_session_expired(token, message, cx);
                        })?;
                    }
                    return Err(error);
                }
            };
            // An open first-sync question stays open: the vault is only re-encrypted.
            let merged = if session.asks_first_sync {
                held.vault.clone()
            } else {
                merge_vaults(base.as_deref(), &local, edited_at, &held.vault)?
            };
            let plaintext = serde_json::to_vec(&merged)?;
            let (nonce, ciphertext) = encrypt_vault(new_keys.vault_key, plaintext).await?;
            this.update(cx, |this, cx| this.set_committing(true, cx))?;
            let response = api
                .change_password(
                    &session.session_token,
                    &ChangePasswordRequest {
                        current_auth_key: &current_keys.auth_key_b64,
                        new_client_salt: &new_salt,
                        new_kdf_iterations: DEFAULT_KDF_ITERATIONS,
                        new_auth_key: &new_keys.auth_key_b64,
                        vault: Some(ChangePasswordVault {
                            expected_revision: held.revision,
                            nonce: &nonce,
                            ciphertext: &ciphertext,
                        }),
                    },
                )
                .await;
            this.update(cx, |this, cx| this.set_committing(false, cx))?;
            let response = response?;
            this.update(cx, |this, cx| {
                let Some(active) = &mut this.session else {
                    return Ok(());
                };
                active.vault_key_b64 = encode_vault_key(&new_keys.vault_key);
                let asks_first_sync = active.asks_first_sync;
                this.save_session(cx);
                let held = HeldVault {
                    revision: response.vault_revision,
                    vault: merged.clone(),
                };
                if asks_first_sync {
                    this.held = Some(held);
                } else {
                    this.take_in(&local, models_machine, Synced { held, merged }, cx)?;
                    this.synced(true, cx);
                }
                this.refresh_sessions(cx);
                cx.notify();
                Ok(())
            })?
        })
    }
}

fn status_of(session: Option<&StoredAccountSession>) -> SyncStatus {
    match session.map(|session| session.last_synced_at) {
        Some(Some(at)) => SyncStatus::Synced { at },
        Some(None) => SyncStatus::Idle,
        None => SyncStatus::SignedOut,
    }
}

fn session_path() -> PathBuf {
    paths::data_dir().join("account-session.json")
}

fn load_session() -> Option<StoredAccountSession> {
    let bytes = storage::read(&session_path()).log_err().flatten()?;
    serde_json::from_slice(&bytes).log_err()
}

fn save_session(session: &StoredAccountSession) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(session).context("encoding account session")?;
    storage::write(&session_path(), &bytes)
}

/// Where what signing in writes is kept: in the browser's storage with Remember me, in the
/// tab's memory without it (`browser_data.rs`). The desktop app always keeps it.
fn keep_signed_in_data(remember: bool) -> Result<()> {
    #[cfg(target_family = "wasm")]
    if !remember {
        crate::web_storage::keep_in_memory().context("keeping the account in this tab")?;
    }
    #[cfg(not(target_family = "wasm"))]
    debug_assert!(remember, "the desktop app always remembers its account");
    Ok(())
}

fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}
