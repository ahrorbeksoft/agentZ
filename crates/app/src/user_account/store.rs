//! Global GPUI entity managing the user's agentZ account session and automatic encrypted cloud
//! sync (`design/user-account`).

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentz_protocol::agents::AgentId;
use agentz_protocol::models::ModelPreferences;
use anyhow::{Context as _, Result, anyhow};
use gpui::{App, AppContext as _, Context, Entity, Global, Subscription, Task};
use http_client::HttpClient;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use super::api::{
    AccountApi, ChangePasswordRequest, ChangePasswordVault, DeviceSession, LoginRequest,
    PutVaultResult, RegisterRequest, RemoteVault, is_unauthorized,
};
use super::crypto::{
    DEFAULT_KDF_ITERATIONS, WrongVaultKey, decode_vault_key, decrypt_vault, derive_keys_aside,
    encode_vault_key, encrypt_vault, random_salt_b64,
};
use super::model_defaults::ModelDefaults;
use super::vault::{
    SyncCategories, SyncedMachines, VaultPayload, apply_vault_to_settings, apply_vault_tokens,
    capture_local_vault, is_self_machine, machine_sync_key, merge_vaults, needs_first_sync_choice,
};

mod browser;
mod finish;
#[cfg(test)]
pub(crate) use browser::sign_out_confirmation;
pub(crate) use browser::sign_out_or_confirm;
mod relay;
use crate::app_settings::AppSettingsStore;
use crate::machines::Machines;
use crate::storage;

fn current_device_name() -> String {
    #[cfg(target_family = "wasm")]
    return crate::web_storage::browser_name();
    #[cfg(not(target_family = "wasm"))]
    crate::server_client::this_mac_name()
}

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
    pub remote_revision: u64,
    pub remote_vault: VaultPayload,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SyncStatus {
    SignedOut,
    SessionExpired(String),
    Idle,
    Syncing,
    Synced { at: i64 },
    NeedsFirstSyncChoice(Box<PendingFirstSync>),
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
    last_revision: u64,
    #[serde(default)]
    last_synced_at: Option<i64>,
    #[serde(default)]
    categories: SyncCategories,
    #[serde(default)]
    removed_machines: BTreeMap<String, i64>,
    /// Signed in with Remember me, as the desktop app always is. A browser signed in without
    /// it may be anyone's, so it only reads the account: it never changes the vault.
    #[serde(default = "remembered_by_default")]
    remembered: bool,
    #[serde(default)]
    model_defaults: ModelDefaults,
}

fn remembered_by_default() -> bool {
    true
}

pub(crate) struct UserAccountStore {
    api: AccountApi,
    persist: bool,
    session: Option<StoredAccountSession>,
    status: SyncStatus,
    pub(super) last_remote_vault: Option<VaultPayload>,
    /// This computer's model preferences as the vault being sent has them, and the client's
    /// settings they were last compared at (`model_defaults.rs`).
    pub(super) captured_models: Option<BTreeMap<AgentId, ModelPreferences>>,
    pub(super) models_revision: u64,
    sessions: Vec<DeviceSession>,
    loading_sessions: bool,
    /// Another device is being signed out.
    ending_session: bool,
    /// What the list of devices last failed with, and at what.
    devices_error: Option<(&'static str, String)>,
    /// A new account or password is on its way, which the server may have taken already.
    committing: bool,
    /// Snapshot of known machine sync keys so local removals create tombstones.
    known_machine_keys: HashSet<String>,
    /// True while applying a pulled vault to `AppSettingsStore` so the observer doesn't echo push.
    applying_remote: bool,
    /// Counts the settings' changes made here, so a sync that ends after one doesn't undo it.
    local_edits: u64,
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
        let status = match &session {
            Some(s) => match s.last_synced_at {
                Some(at) => SyncStatus::Synced { at },
                None => SyncStatus::Idle,
            },
            None => SyncStatus::SignedOut,
        };
        let mut known_machine_keys = HashSet::new();
        let settings_subscription = AppSettingsStore::try_global(cx).map(|settings_store| {
            for profile in &settings_store.read(cx).settings().machines {
                known_machine_keys.insert(machine_sync_key(profile));
            }
            cx.observe(&settings_store, |this, store, cx| {
                this.on_settings_changed(&store, cx);
            })
        });

        let poll_task = cx.spawn(async move |this, cx| {
            // Pull once shortly after startup if already signed in.
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                if this.is_signed_in() && !this.has_pending_first_sync() {
                    this.sync_now(cx);
                }
            });
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;
                let keep_running = this
                    .update(cx, |this, cx| {
                        if this.is_signed_in()
                            && !this.has_pending_first_sync()
                            && !matches!(this.status, SyncStatus::Syncing)
                        {
                            this.sync_now(cx);
                        }
                    })
                    .is_ok();
                if !keep_running {
                    break;
                }
            }
        });

        #[cfg(target_family = "wasm")]
        let storage_task = if persist {
            browser::watch_storage(cx)
        } else {
            None
        };

        Self {
            api,
            persist,
            session,
            status,
            last_remote_vault: None,
            captured_models: None,
            models_revision: 0,
            sessions: Vec::new(),
            loading_sessions: false,
            ending_session: false,
            devices_error: None,
            committing: false,
            known_machine_keys,
            applying_remote: false,
            local_edits: 0,
            pending_push: None,
            _poll_task: poll_task,
            #[cfg(target_family = "wasm")]
            _storage_task: storage_task,
            _settings_subscription: settings_subscription,
            _models_subscription: Self::watch_models(cx),
        }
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

    /// What this device keeps of the account's model preferences, while it may change the
    /// account: a browser that only reads it changes no machine either.
    pub(super) fn model_defaults(&self) -> Option<&ModelDefaults> {
        self.session
            .as_ref()
            .filter(|session| session.remembered)
            .map(|session| &session.model_defaults)
    }

    pub(super) fn model_defaults_mut(&mut self) -> Option<&mut ModelDefaults> {
        self.session
            .as_mut()
            .filter(|session| session.remembered)
            .map(|session| &mut session.model_defaults)
    }

    /// The account has a vault, which hasn't been read since the app started.
    pub(super) fn is_vault_unread(&self) -> bool {
        self.last_remote_vault.is_none()
            && self
                .session
                .as_ref()
                .is_some_and(|session| session.last_revision > 0)
    }

    pub(super) fn persist_session(&self) {
        if !self.persist {
            return;
        }
        if let Some(session) = &self.session {
            save_session(session).log_err();
        }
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
        self.persist_session();
        cx.notify();
        self.schedule_push(cx);
    }

    fn on_settings_changed(
        &mut self,
        settings_store: &Entity<AppSettingsStore>,
        cx: &mut Context<Self>,
    ) {
        let local_id = local_machine_id(cx);
        let self_key = local_id.as_deref().map(|id| format!("id:{id}"));
        let current_keys: HashSet<String> = settings_store
            .read(cx)
            .settings()
            .machines
            .iter()
            .filter(|profile| !is_self_machine(profile, local_id.as_deref()))
            .map(machine_sync_key)
            .collect();
        let pruned_self_only = self_key.as_deref().is_some_and(|key| {
            self.known_machine_keys.contains(key)
                && self.known_machine_keys.len() == current_keys.len() + 1
                && current_keys
                    .iter()
                    .all(|existing| self.known_machine_keys.contains(existing))
        });
        if !self.applying_remote
            && let Some(session) = &mut self.session
        {
            let now = unix_now();
            let mut removed_any = false;
            if let Some(key) = self_key.as_deref()
                && session.removed_machines.remove(key).is_some()
            {
                removed_any = true;
            }
            for old_key in &self.known_machine_keys {
                if self_key.as_deref() == Some(old_key.as_str()) {
                    continue;
                }
                if !current_keys.contains(old_key) {
                    session.removed_machines.insert(old_key.clone(), now);
                    removed_any = true;
                }
            }
            for key in &current_keys {
                if session.removed_machines.remove(key).is_some() {
                    removed_any = true;
                }
            }
            if removed_any {
                self.persist_session();
            }
        }
        self.known_machine_keys = current_keys;
        if !self.applying_remote {
            self.local_edits += 1;
        }

        if self.applying_remote
            || pruned_self_only
            || !self.is_signed_in()
            || self.has_pending_first_sync()
        {
            return;
        }
        self.schedule_push(cx);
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
        let device_kind = if cfg!(target_family = "wasm") {
            "browser"
        } else {
            "desktop"
        };
        let persist = self.persist;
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
                    device_kind,
                    remember,
                })
                .await;
            this.update(cx, |this, cx| this.set_committing(false, cx))?;
            let auth = auth?;
            let stored = StoredAccountSession {
                user_id: auth.user.id,
                username: auth.user.username,
                session_id: auth.session_id,
                session_token: auth.session_token,
                vault_key_b64: encode_vault_key(&derived.vault_key),
                last_revision: auth.vault_revision,
                last_synced_at: None,
                categories: SyncCategories::default(),
                removed_machines: BTreeMap::new(),
                remembered: remember,
                model_defaults: ModelDefaults::default(),
            };
            if persist {
                keep_signed_in_data(remember)?;
                save_session(&stored)?;
            }
            this.update(cx, |this, cx| {
                this.session = Some(stored);
                this.status = SyncStatus::Idle;
                this.last_remote_vault = None;
                cx.notify();
                // Nothing goes up from a browser signed in without Remember me.
                this.push_now(cx);
                this.refresh_sessions(cx);
            })?;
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
        let device_kind = if cfg!(target_family = "wasm") {
            "browser"
        } else {
            "desktop"
        };
        let persist = self.persist;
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
                    device_kind,
                    remember,
                })
                .await?;
            let remote = api.get_vault(&auth.session_token).await?;
            let remote_vault = decrypt_remote_vault(&derived.vault_key, &remote).await?;

            let stored = StoredAccountSession {
                user_id: auth.user.id,
                username: auth.user.username,
                session_id: auth.session_id,
                session_token: auth.session_token,
                vault_key_b64: encode_vault_key(&derived.vault_key),
                last_revision: remote.revision,
                last_synced_at: remote.updated_at,
                categories: SyncCategories::default(),
                removed_machines: BTreeMap::new(),
                remembered: remember,
                model_defaults: ModelDefaults::default(),
            };
            if persist {
                keep_signed_in_data(remember)?;
                save_session(&stored)?;
            }

            let needs_choice = this.update(cx, |this, cx| {
                this.session = Some(stored);
                this.last_remote_vault = remote_vault.clone();
                let local_settings = AppSettingsStore::try_global(cx)
                    .map(|store| store.read(cx).settings().clone())
                    .unwrap_or_default();
                let local_id = local_machine_id(cx);
                let needs_choice = match remote_vault {
                    // A browser that only reads the account takes the cloud's setup as it is.
                    Some(vault)
                        if remember
                            && needs_first_sync_choice(
                                &local_settings,
                                &vault,
                                local_id.as_deref(),
                            ) =>
                    {
                        let local_machines = local_settings
                            .machines
                            .iter()
                            .filter(|profile| !is_self_machine(profile, local_id.as_deref()))
                            .count();
                        let cloud_machines = vault.machines.as_ref().map_or(0, |m| {
                            m.profiles
                                .iter()
                                .filter(|profile| !is_self_machine(profile, local_id.as_deref()))
                                .count()
                        });
                        this.status =
                            SyncStatus::NeedsFirstSyncChoice(Box::new(PendingFirstSync {
                                local_machines,
                                cloud_machines,
                                remote_revision: remote.revision,
                                remote_vault: vault,
                            }));
                        true
                    }
                    Some(vault) => {
                        this.apply_remote_vault(&vault, cx);
                        let now = remote.updated_at.unwrap_or_else(unix_now);
                        if let Some(session) = &mut this.session {
                            session.last_synced_at = Some(now);
                        }
                        this.persist_session();
                        this.status = SyncStatus::Synced { at: now };
                        false
                    }
                    None => {
                        this.status = SyncStatus::Idle;
                        this.push_now(cx);
                        false
                    }
                };
                this.refresh_sessions(cx);
                cx.notify();
                needs_choice
            })?;
            Ok(needs_choice)
        })
    }

    /// Resolves the first-sign-in Merge / Use cloud / Push local prompt (topic 5 B).
    pub(crate) fn resolve_first_sync(&mut self, choice: FirstSyncChoice, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_first_sync().cloned() else {
            return;
        };
        match choice {
            FirstSyncChoice::UseCloud => {
                self.apply_remote_vault(&pending.remote_vault, cx);
                let now = unix_now();
                if let Some(session) = &mut self.session {
                    session.last_revision = pending.remote_revision;
                    session.last_synced_at = Some(now);
                    session.removed_machines.clear();
                }
                self.persist_session();
                self.last_remote_vault = Some(pending.remote_vault);
                self.status = SyncStatus::Synced { at: now };
                cx.notify();
            }
            FirstSyncChoice::PushLocal => {
                if let Some(session) = &mut self.session {
                    session.last_revision = pending.remote_revision;
                    // All of this device's is a change to the account's.
                    session.model_defaults.sent = Some(BTreeMap::new());
                }
                self.persist_session();
                self.status = SyncStatus::Idle;
                cx.notify();
                self.push_now(cx);
            }
            FirstSyncChoice::Merge => {
                let local = self.capture_current_vault(cx);
                let merged = merge_vaults(&local, &pending.remote_vault, None);
                self.apply_remote_vault(&merged, cx);
                self.last_remote_vault = Some(merged);
                if let Some(session) = &mut self.session {
                    session.last_revision = pending.remote_revision;
                }
                self.persist_session();
                self.status = SyncStatus::Idle;
                cx.notify();
                self.push_now(cx);
            }
        }
    }

    pub(crate) fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.sign_out_and(false, cx);
    }

    /// Signs out, and with `delete_local_data` (offered on the web) then deletes everything
    /// agentZ keeps in this browser and reloads (`browser_data.rs`).
    pub(crate) fn sign_out_and(&mut self, delete_local_data: bool, cx: &mut Context<Self>) {
        let previous = self.session.take();
        self.pending_push = None;
        self.last_remote_vault = None;
        self.sessions.clear();
        self.devices_error = None;
        self.status = SyncStatus::SignedOut;
        if self.persist {
            remove_session().log_err();
        }
        #[cfg(target_family = "wasm")]
        self.clear_browser_synced_machines(cx);
        cx.notify();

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
        crate::web_storage::replace_tokens(&BTreeMap::new()).log_err();
        if let Some(settings_store) = AppSettingsStore::try_global(cx)
            && !settings_store.read(cx).settings().machines.is_empty()
        {
            self.applying_remote = true;
            settings_store.update(cx, |store, cx| {
                store.update(|settings| settings.machines.clear(), cx);
            });
            self.applying_remote = false;
        }
    }

    fn handle_session_expired(&mut self, token: &str, message: String, cx: &mut Context<Self>) {
        if !self
            .session
            .as_ref()
            .is_some_and(|session| session.session_token == token)
        {
            return;
        }
        self.session = None;
        self.pending_push = None;
        self.last_remote_vault = None;
        self.sessions.clear();
        self.devices_error = None;
        self.loading_sessions = false;
        self.status = SyncStatus::SessionExpired(message);
        if self.persist {
            remove_session().log_err();
            // Ended from another device, or by a password change: this browser keeps nothing
            // of the account, as Delete local data.
            browser::session_ended(cx);
        }
        cx.notify();
    }

    #[cfg(any(target_family = "wasm", test))]
    fn apply_external_session(
        &mut self,
        stored: Option<StoredAccountSession>,
        cx: &mut Context<Self>,
    ) {
        match stored {
            None => {
                if self.session.is_none() {
                    return;
                }
                self.session = None;
                self.pending_push = None;
                self.last_remote_vault = None;
                self.sessions.clear();
                self.devices_error = None;
                self.loading_sessions = false;
                self.status = SyncStatus::SignedOut;
                #[cfg(target_family = "wasm")]
                self.clear_browser_synced_machines(cx);
                cx.notify();
            }
            Some(next) => {
                if let Some(current) = &mut self.session
                    && current.session_token == next.session_token
                {
                    current.vault_key_b64 = next.vault_key_b64;
                    current.last_revision = next.last_revision;
                    current.last_synced_at = next.last_synced_at;
                    current.categories = next.categories;
                    current.removed_machines = next.removed_machines;
                    current.model_defaults = next.model_defaults;
                    if let Some(at) = next.last_synced_at
                        && matches!(self.status, SyncStatus::Idle | SyncStatus::Synced { .. })
                    {
                        self.status = SyncStatus::Synced { at };
                    }
                    cx.notify();
                    return;
                }
                self.pending_push = None;
                self.last_remote_vault = None;
                self.sessions.clear();
                self.devices_error = None;
                self.loading_sessions = false;
                self.status = match next.last_synced_at {
                    Some(at) => SyncStatus::Synced { at },
                    None => SyncStatus::Idle,
                };
                self.session = Some(next);
                cx.notify();
                self.sync_now(cx);
                self.refresh_sessions(cx);
            }
        }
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
        let snapshot = self.capture_current_vault(cx);
        let base = self.last_remote_vault.clone();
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

            // Fetch latest remote revision so we re-encrypt the most up-to-date vault.
            let remote = match api.get_vault(&session.session_token).await {
                Ok(remote) => remote,
                Err(error) => {
                    if is_unauthorized(&error) {
                        let message = format!("{error:#}");
                        let _ = this.update(cx, |this, cx| {
                            this.handle_session_expired(&session.session_token, message, cx);
                        });
                    }
                    return Err(error);
                }
            };
            let merged = match decrypt_remote_vault(&current_keys.vault_key, &remote).await {
                Ok(Some(remote_vault)) => merge_vaults(&snapshot, &remote_vault, base.as_ref()),
                Ok(None) => snapshot,
                // The account server's words, for the password it would refuse next.
                Err(error) if error.is::<WrongVaultKey>() => {
                    return Err(anyhow!("Current password is incorrect."));
                }
                Err(error) => return Err(error),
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
                            expected_revision: remote.revision,
                            nonce: &nonce,
                            ciphertext: &ciphertext,
                        }),
                    },
                )
                .await;
            this.update(cx, |this, cx| this.set_committing(false, cx))?;
            let response = response?;
            this.update(cx, |this, cx| {
                if let Some(active) = &mut this.session {
                    active.vault_key_b64 = encode_vault_key(&new_keys.vault_key);
                    active.last_revision = response.vault_revision;
                    active.last_synced_at = Some(unix_now());
                }
                this.persist_session();
                this.last_remote_vault = Some(merged);
                this.refresh_sessions(cx);
                cx.notify();
            })?;
            Ok(())
        })
    }

    pub(crate) fn schedule_push(&mut self, cx: &mut Context<Self>) {
        if !self.is_signed_in() || self.has_pending_first_sync() || self.is_read_only() {
            return;
        }
        self.pending_push = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE_PUSH).await;
            let _ = this.update(cx, |this, cx| this.push_now(cx));
        }));
    }

    /// Pulls latest remote vault, merges any changes, and pushes back if newer.
    pub(crate) fn sync_now(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.has_pending_first_sync() {
            return;
        }
        let Ok(vault_key) = decode_vault_key(&session.vault_key_b64) else {
            self.handle_session_expired(
                &session.session_token,
                "Stored vault key is invalid; sign in again.".into(),
                cx,
            );
            return;
        };
        if !session.remembered {
            self.pull_only(session, vault_key, cx);
            return;
        }
        self.status = SyncStatus::Syncing;
        cx.notify();
        let api = self.api.clone();
        let has_cached_remote = self.last_remote_vault.is_some();
        let local_snapshot = self.capture_current_vault(cx);
        let (base, edits) = (self.last_remote_vault.clone(), self.local_edits);

        cx.spawn(async move |this, cx| {
            let outcome: Result<(u64, i64, Option<VaultPayload>)> = async {
                let remote = api.get_vault(&session.session_token).await?;
                if remote.revision == 0 {
                    let plaintext = serde_json::to_vec(&local_snapshot)?;
                    let (nonce, ciphertext) = encrypt_vault(vault_key, plaintext).await?;
                    match api
                        .put_vault(&session.session_token, 0, &nonce, &ciphertext)
                        .await?
                    {
                        PutVaultResult::Updated {
                            revision,
                            updated_at,
                        } => Ok((revision, updated_at, Some(local_snapshot))),
                        PutVaultResult::Conflict(latest) => {
                            let remote_vault = decrypt_remote_vault(&vault_key, &latest)
                                .await?
                                .unwrap_or_default();
                            let merged =
                                merge_vaults(&local_snapshot, &remote_vault, base.as_ref());
                            let (rev, at) = push_merged_vault(
                                &api,
                                &session.session_token,
                                &vault_key,
                                latest.revision,
                                &merged,
                            )
                            .await?;
                            Ok((rev, at, Some(merged)))
                        }
                    }
                } else if remote.revision > session.last_revision {
                    let remote_vault = decrypt_remote_vault(&vault_key, &remote)
                        .await?
                        .unwrap_or_default();
                    let merged = merge_vaults(&local_snapshot, &remote_vault, base.as_ref());
                    if merged != remote_vault {
                        let (rev, at) = push_merged_vault(
                            &api,
                            &session.session_token,
                            &vault_key,
                            remote.revision,
                            &merged,
                        )
                        .await?;
                        Ok((rev, at, Some(merged)))
                    } else {
                        Ok((
                            remote.revision,
                            remote.updated_at.unwrap_or_else(unix_now),
                            Some(remote_vault),
                        ))
                    }
                } else if !has_cached_remote {
                    // Hydrate `last_remote_vault` after restart so later pushes preserve
                    // opposite-platform tokens and this desktop machine's remote profile.
                    let remote_vault = decrypt_remote_vault(&vault_key, &remote).await?;
                    Ok((
                        remote.revision,
                        remote.updated_at.unwrap_or_else(unix_now),
                        remote_vault,
                    ))
                } else {
                    Ok((
                        remote.revision,
                        remote.updated_at.unwrap_or_else(unix_now),
                        None,
                    ))
                }
            }
            .await;

            let _ = this.update(cx, |this, cx| {
                this.finish_sync(&session.session_token, outcome, Some(edits), cx);
            });
        })
        .detach();
    }

    pub(crate) fn push_now(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.has_pending_first_sync() || !session.remembered {
            return;
        }
        let Ok(vault_key) = decode_vault_key(&session.vault_key_b64) else {
            self.handle_session_expired(
                &session.session_token,
                "Stored vault key is invalid; sign in again.".into(),
                cx,
            );
            return;
        };
        self.status = SyncStatus::Syncing;
        cx.notify();
        let api = self.api.clone();
        let needs_remote_hydration = self.is_vault_unread();
        let local_snapshot = self.capture_current_vault(cx);
        let (base, edits) = (self.last_remote_vault.clone(), self.local_edits);

        cx.spawn(async move |this, cx| {
            let outcome: Result<(u64, i64, Option<VaultPayload>)> = async {
                let (expected_revision, to_push) = if needs_remote_hydration {
                    let remote = api.get_vault(&session.session_token).await?;
                    let payload = match decrypt_remote_vault(&vault_key, &remote).await? {
                        Some(remote_vault) => {
                            merge_vaults(&local_snapshot, &remote_vault, base.as_ref())
                        }
                        None => local_snapshot.clone(),
                    };
                    (remote.revision, payload)
                } else {
                    (session.last_revision, local_snapshot.clone())
                };
                let plaintext = serde_json::to_vec(&to_push)?;
                let (nonce, ciphertext) = encrypt_vault(vault_key, plaintext).await?;
                match api
                    .put_vault(
                        &session.session_token,
                        expected_revision,
                        &nonce,
                        &ciphertext,
                    )
                    .await?
                {
                    PutVaultResult::Updated {
                        revision,
                        updated_at,
                    } => Ok((revision, updated_at, Some(to_push))),
                    PutVaultResult::Conflict(latest) => {
                        let remote_vault = decrypt_remote_vault(&vault_key, &latest)
                            .await?
                            .unwrap_or_default();
                        let merged = merge_vaults(&local_snapshot, &remote_vault, base.as_ref());
                        let (rev, at) = push_merged_vault(
                            &api,
                            &session.session_token,
                            &vault_key,
                            latest.revision,
                            &merged,
                        )
                        .await?;
                        Ok((rev, at, Some(merged)))
                    }
                }
            }
            .await;

            let _ = this.update(cx, |this, cx| {
                this.finish_sync(&session.session_token, outcome, Some(edits), cx);
            });
        })
        .detach();
    }

    fn capture_current_vault(&mut self, cx: &App) -> VaultPayload {
        let settings = AppSettingsStore::try_global(cx)
            .map(|store| store.read(cx).settings().clone())
            .unwrap_or_default();
        let categories = self.categories();
        let removed = self
            .session
            .as_ref()
            .map(|s| &s.removed_machines)
            .cloned()
            .unwrap_or_default();
        let now = unix_now();
        let agent_defaults = categories
            .agent_defaults
            .then(|| self.capture_model_preferences(now, cx))
            .flatten();
        let local_id = local_machine_id(cx);
        capture_local_vault(
            &settings,
            &categories,
            agent_defaults,
            &removed,
            self.last_remote_vault.as_ref(),
            local_id.as_deref(),
            now,
        )
    }

    fn apply_remote_vault(&mut self, vault: &VaultPayload, cx: &mut Context<Self>) {
        let categories = self.categories();
        apply_vault_tokens(vault, &categories);
        let Some(settings_store) = AppSettingsStore::try_global(cx) else {
            return;
        };
        let mut next = settings_store.read(cx).settings().clone();
        let before = next.clone();
        let local_id = local_machine_id(cx);
        apply_vault_to_settings(vault, &mut next, &categories, local_id.as_deref());
        if next != before {
            self.applying_remote = true;
            settings_store.update(cx, |store, cx| {
                store.update(|settings| *settings = next, cx);
            });
            self.applying_remote = false;
        }
    }
}

fn local_machine_id(cx: &App) -> Option<String> {
    Machines::try_global(cx).and_then(|machines| machines.read(cx).local_machine_id(cx))
}

async fn decrypt_remote_vault(
    vault_key: &[u8; 32],
    remote: &RemoteVault,
) -> Result<Option<VaultPayload>> {
    let (Some(nonce), Some(ciphertext)) = (&remote.nonce, &remote.ciphertext) else {
        return Ok(None);
    };
    let bytes = decrypt_vault(*vault_key, nonce.clone(), ciphertext.clone()).await?;
    let vault: VaultPayload = serde_json::from_slice(&bytes).context("parsing decrypted vault")?;
    Ok(Some(vault))
}

async fn push_merged_vault(
    api: &AccountApi,
    token: &str,
    vault_key: &[u8; 32],
    expected_revision: u64,
    merged: &VaultPayload,
) -> Result<(u64, i64)> {
    let plaintext = serde_json::to_vec(merged)?;
    let (nonce, ciphertext) = encrypt_vault(*vault_key, plaintext).await?;
    match api
        .put_vault(token, expected_revision, &nonce, &ciphertext)
        .await?
    {
        PutVaultResult::Updated {
            revision,
            updated_at,
        } => Ok((revision, updated_at)),
        PutVaultResult::Conflict(_) => {
            Err(anyhow!("Vault changed again during sync; try Sync Now."))
        }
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

fn remove_session() -> Result<()> {
    storage::remove(&session_path())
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
