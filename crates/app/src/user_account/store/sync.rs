//! The account's one sync: it gets the vault, merges this device's changes with the account's
//! (`vault/merge.rs`), sends the result where it says something new, and brings it into the
//! settings under any change made meanwhile. The poll, a change here, Sync Now and signing in
//! all go through it, one at a time.

use std::sync::Arc;

use anyhow::{Context as _, Result, anyhow};
use gpui::{App, Context};

use super::super::api::{AccountApi, PutVaultResult, RemoteVault, is_unauthorized};
use super::super::crypto::{WrongVaultKey, decode_vault_key, decrypt_vault, encrypt_vault};
use super::super::vault::{
    AccountSync, SyncCategories, VaultPayload, apply_vault_to_settings, capture_vault,
    is_self_machine, keep_vault_tokens, load_local_tokens, merge_vaults, needs_first_sync_choice,
};
use super::model_defaults::{capture_agent_defaults, models_machine};
use super::{
    DEBOUNCE_PUSH, FirstSyncChoice, PendingFirstSync, SyncStatus, UserAccountStore, unix_now,
};
use crate::app_settings::{AppSettings, AppSettingsStore};
use crate::machines::Machines;

const PASSWORD_CHANGED: &str =
    "This account's password was changed. Sign out and in again to sync.";

/// What asked for a sync, the most pressing last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SyncReason {
    /// The minute's look at what other devices changed, which shows only what it finds.
    Poll,
    /// Something changed here.
    Push,
    /// The user: Sync Now, or signing in.
    Asked,
}

/// The account's vault as this device last saw it.
#[derive(Clone)]
pub(super) struct HeldVault {
    pub(super) revision: u64,
    pub(super) vault: VaultPayload,
}

impl HeldVault {
    /// An account nothing was synced to yet.
    pub(super) fn empty() -> Self {
        Self {
            revision: 0,
            vault: VaultPayload::default(),
        }
    }
}

/// A sync's end: what the account has now, and this device's changes merged with it. They're
/// the same, but in a browser that only reads the account.
pub(super) struct Synced {
    pub(super) held: HeldVault,
    pub(super) merged: VaultPayload,
}

/// This device's side of a sync, as it starts.
pub(super) struct Local {
    /// What this device last had from the account.
    pub(super) base: Option<Arc<VaultPayload>>,
    pub(super) side: VaultPayload,
    /// The machine `side`'s models are.
    pub(super) models_machine: Option<String>,
}

impl UserAccountStore {
    /// Sync Now.
    pub(crate) fn sync_now(&mut self, cx: &mut Context<Self>) {
        self.sync(SyncReason::Asked, cx);
    }

    /// Sends what changed here, if anything did.
    pub(crate) fn push_now(&mut self, cx: &mut Context<Self>) {
        if !self.can_push() {
            return;
        }
        let Some(settings) = AppSettingsStore::try_global(cx) else {
            return;
        };
        let settings = settings.read(cx).settings();
        let base = settings.account.base_for(models_machine(cx).as_deref());
        if self.capture(settings, cx).differs_from(base.as_deref()) {
            self.sync(SyncReason::Push, cx);
        }
    }

    pub(crate) fn schedule_push(&mut self, cx: &mut Context<Self>) {
        if !self.can_push() {
            return;
        }
        self.pending_push = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE_PUSH).await;
            this.update(cx, |this, cx| this.push_now(cx)).ok();
        }));
    }

    /// Nothing goes up while the first sync's question is open, whose answer may be to drop it.
    fn can_push(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.remembered && !session.asks_first_sync)
    }

    pub(super) fn sync(&mut self, reason: SyncReason, cx: &mut Context<Self>) {
        let Some(session) = &self.session else {
            return;
        };
        // A new password's request carries the vault, under a key this session doesn't have yet.
        if self.has_pending_first_sync() || self.committing {
            return;
        }
        let Ok(vault_key) = decode_vault_key(&session.vault_key_b64) else {
            let token = session.session_token.clone();
            self.handle_session_expired(
                &token,
                "Stored vault key is invalid; sign in again.".into(),
                cx,
            );
            return;
        };
        // One that's still running a minute after the last look hangs: it's given up, as it is
        // for Sync Now.
        let is_stuck = reason == SyncReason::Poll && self.next_sync.is_some();
        if self.running_sync.is_some() && reason != SyncReason::Asked && !is_stuck {
            self.next_sync = self.next_sync.max(Some(reason));
            return;
        }
        let reason = reason.max(self.next_sync.take().unwrap_or(reason));
        let token = session.session_token.clone();
        let asks_first_sync = session.asks_first_sync;
        let is_read_only = !session.remembered;
        let syncs_machines = session.categories.machines;
        if reason != SyncReason::Poll {
            self.set_status(SyncStatus::Syncing, cx);
        }
        let api = self.api.clone();
        let held = self.held.clone();
        if asks_first_sync {
            self.running_sync = Some(cx.spawn(async move |this, cx| {
                let found = fetch(&api, &token, &vault_key, None).await;
                this.update(cx, |this, cx| {
                    this.running_sync = None;
                    match found {
                        Ok(held) if this.is_session(&token) => {
                            this.settle_first_sync(held, cx);
                        }
                        Ok(_) => {}
                        Err(error) => this.sync_failed(&token, error, cx),
                    }
                })
                .ok();
            }));
            return;
        }

        let Local {
            base,
            side: local,
            models_machine,
        } = self.local_side(cx);
        let edited_at = self.edited_at;
        // Replaces one still running: whatever became of it, the next merge finds out.
        self.running_sync = Some(cx.spawn(async move |this, cx| {
            let synced = async {
                let mut local_with_tokens = local.clone();
                if let Some(machines) = &mut local_with_tokens.machines
                    && !is_read_only
                {
                    machines.desktop_tokens = cx
                        .background_executor()
                        .spawn(async { load_local_tokens() })
                        .await;
                }
                let mut held = match held {
                    // Its own change goes on top of what it last saw; the account says if
                    // another device was first.
                    Some(held) if reason == SyncReason::Push => held,
                    held => fetch(&api, &token, &vault_key, held).await?,
                };
                let merge = |held: &HeldVault| {
                    merge_vaults(base.as_deref(), &local_with_tokens, edited_at, &held.vault)
                };
                for _ in 0..2 {
                    let merged = merge(&held)?;
                    if is_read_only || (held.revision > 0 && merged == held.vault) {
                        return Ok(Synced { held, merged });
                    }
                    match put(&api, &token, &vault_key, held.revision, &merged).await? {
                        PutVaultResult::Updated { revision } => {
                            let held = HeldVault {
                                revision,
                                vault: merged.clone(),
                            };
                            return Ok(Synced { held, merged });
                        }
                        PutVaultResult::Conflict(latest) => {
                            held = open(&vault_key, latest).await?;
                        }
                    }
                }
                Err(anyhow!("Vault changed again during sync; try Sync Now."))
            }
            .await;
            // Before the machines they're for are connected to.
            if let Ok(synced) = &synced
                && syncs_machines
            {
                let vault = synced.merged.clone();
                cx.background_executor()
                    .spawn(async move { keep_vault_tokens(&vault) })
                    .await;
            }
            this.update(cx, |this, cx| {
                this.running_sync = None;
                match synced {
                    Ok(synced) if this.is_session(&token) => {
                        let known = this.held.as_ref().map(|held| held.revision);
                        let is_new = known != Some(synced.held.revision);
                        match this.take_in(&local, models_machine, synced, cx) {
                            Ok(()) => this.synced(is_new, cx),
                            Err(error) => this.sync_failed(&token, error, cx),
                        }
                    }
                    Ok(_) => {}
                    Err(error) => this.sync_failed(&token, error, cx),
                }
                if let Some(reason) = this.next_sync.take() {
                    this.sync(reason, cx);
                }
            })
            .ok();
        }));
    }

    pub(super) fn is_session(&self, token: &str) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.session_token == token)
    }

    fn sync_failed(&mut self, token: &str, error: anyhow::Error, cx: &mut Context<Self>) {
        if !self.is_session(token) {
            return;
        }
        let message = format!("{error:#}");
        if is_unauthorized(&error) {
            self.handle_session_expired(token, message, cx);
        } else if error.is::<WrongVaultKey>() {
            // Changed there by a request whose answer never came back here, say.
            self.set_status(SyncStatus::Error(PASSWORD_CHANGED.into()), cx);
        } else {
            self.set_status(SyncStatus::Error(message), cx);
        }
    }

    /// The status, told only as it changes: the whole window draws again with it.
    pub(super) fn set_status(&mut self, status: SyncStatus, cx: &mut Context<Self>) {
        if self.status != status {
            self.status = status;
            cx.notify();
        }
    }

    /// This device and the account agree as of now. A look that found nothing new only moves
    /// the time, which is neither written nor drawn for its own sake.
    pub(super) fn synced(&mut self, is_new: bool, cx: &mut Context<Self>) {
        let at = unix_now();
        if let Some(session) = &mut self.session {
            session.last_synced_at = Some(at);
        }
        if is_new {
            self.save_session(cx);
        }
        let status = SyncStatus::Synced { at };
        if is_new || !matches!(self.status, SyncStatus::Synced { .. }) {
            self.set_status(status, cx);
        } else {
            self.status = status;
        }
    }

    /// Brings a finished sync into the settings. `sent` is this device's side as the sync read
    /// it, `models_machine`'s models in it: what changed here since is newer than what it
    /// brought, so it stays, and goes up next (a route switched on or off in the browser took a
    /// second click when the first one's sync ended after it).
    pub(super) fn take_in(
        &mut self,
        sent: &VaultPayload,
        models_machine: Option<String>,
        synced: Synced,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let Synced { held, merged } = synced;
        let Some(store) = AppSettingsStore::try_global(cx) else {
            self.held = Some(held);
            return Ok(());
        };
        let categories = self.categories();
        let live_machine_id = local_machine_id(cx);
        let before = store.read(cx).settings().clone();
        let local = self.capture(&before, cx);
        let is_edited_since = local.differs_from(Some(sent));
        let incoming = if is_edited_since {
            merge_vaults(Some(sent), &local, self.edited_at, &merged)?
        } else {
            merged
        };

        let mut next = before.clone();
        apply_vault_to_settings(
            &incoming,
            &mut next,
            &categories,
            live_machine_id.as_deref(),
        );
        // What this device has once it's as the account is. Captured from the settings rather
        // than kept as the account's: what the vault says of a machine that isn't here never
        // reads as removed here.
        let mut as_the_account = before.clone();
        apply_vault_to_settings(
            &held.vault,
            &mut as_the_account,
            &categories,
            live_machine_id.as_deref(),
        );
        let base = VaultPayload {
            // The machine's own, which the settings don't hold: as this sync sent them, so one
            // changed since still goes up.
            agent_defaults: sent.agent_defaults.clone(),
            ..self.capture(&as_the_account, cx)
        }
        .or_sections_of(before.account.base.as_deref());
        if before.account.base.as_deref() != Some(&base) {
            next.account.base = Some(base.into());
        }
        if sent.agent_defaults.is_some() {
            next.account.models_machine = models_machine;
        }
        if live_machine_id.is_some() {
            next.account.this_machine_id = live_machine_id;
        }

        self.held = Some(held);
        self.last_captured = Some(self.capture(&next, cx));
        if !is_edited_since {
            self.edited_at = None;
        }
        forget_removed_skills(&before, &next, cx);
        store.update(cx, |store, cx| {
            store.update(|settings| *settings = next, cx)
        });
        if is_edited_since {
            self.schedule_push(cx);
        }
        self.give_model_preferences(cx);
        Ok(())
    }

    /// The settings changed: what's synced of them goes up, unless it came from the account.
    pub(super) fn on_settings_changed(&mut self, cx: &mut Context<Self>) {
        if self.session.is_none() {
            return;
        }
        let Some(store) = AppSettingsStore::try_global(cx) else {
            return;
        };
        let store = store.read(cx);
        let settings = store.settings();
        let captured = self.capture(settings, cx);
        if self.last_captured.as_ref() == Some(&captured) {
            return;
        }
        let base = settings.account.base_for(models_machine(cx).as_deref());
        if captured.differs_from(base.as_deref()) {
            // What fills in for settings that couldn't be read, as this machine's own do for
            // the shared ones, never counts as newer than the account's before those are in.
            let fills_in = self.held.is_none() && !store.were_read_whole();
            self.edited_at = (!fills_in).then(unix_now);
            self.schedule_push(cx);
        } else {
            // Changed back before it went up.
            self.edited_at = None;
            self.pending_push = None;
        }
        self.last_captured = Some(captured);
    }

    /// The models changed on the machine they're read from, or with `was_read` false, its
    /// session says only now which it has: what of them the account lacks goes up, but isn't a
    /// change made just now.
    pub(super) fn on_models_changed(&mut self, was_read: bool, cx: &mut Context<Self>) {
        if was_read {
            self.on_settings_changed(cx);
            return;
        }
        if self.session.is_none() {
            return;
        }
        let Some(store) = AppSettingsStore::try_global(cx) else {
            return;
        };
        let settings = store.read(cx).settings();
        let captured = self.capture(settings, cx);
        let base = settings.account.base_for(models_machine(cx).as_deref());
        if captured.differs_from(base.as_deref()) {
            self.schedule_push(cx);
        }
        self.last_captured = Some(captured);
    }

    pub(super) fn local_side(&self, cx: &App) -> Local {
        let models_machine = models_machine(cx);
        let Some(store) = AppSettingsStore::try_global(cx) else {
            return Local {
                base: None,
                side: VaultPayload::default(),
                models_machine,
            };
        };
        let settings = store.read(cx).settings();
        Local {
            base: settings.account.base_for(models_machine.as_deref()),
            side: self.capture(settings, cx),
            models_machine,
        }
    }

    pub(super) fn capture(&self, settings: &AppSettings, cx: &App) -> VaultPayload {
        capture_vault(
            settings,
            &self.categories(),
            capture_agent_defaults(cx),
            local_machine_id(cx).as_deref(),
        )
    }

    /// The account was just signed in to, or its question was put off before a restart: asks
    /// how to combine the two setups, or with nothing here to lose, takes the account's.
    /// Returns whether it asks.
    pub(super) fn settle_first_sync(&mut self, held: HeldVault, cx: &mut Context<Self>) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        let settings = AppSettingsStore::try_global(cx)
            .map(|store| store.read(cx).settings().clone())
            .unwrap_or_default();
        let this_machine = local_machine_id(cx);
        // A browser that only reads the account takes its setup as it is.
        let asks = session.remembered
            && held.revision > 0
            && needs_first_sync_choice(&settings, &held.vault, this_machine.as_deref());
        if asks {
            let is_other = |profile: &&crate::app_settings::MachineProfile| {
                !is_self_machine(profile, this_machine.as_deref())
            };
            let pending = PendingFirstSync {
                local_machines: settings.machines.iter().filter(is_other).count(),
                cloud_machines: held.vault.machines.as_ref().map_or(0, |machines| {
                    machines.profiles.iter().filter(is_other).count()
                }),
            };
            self.held = Some(held);
            self.set_status(SyncStatus::NeedsFirstSyncChoice(pending), cx);
        } else {
            let choice = if held.revision > 0 {
                FirstSyncChoice::UseCloud
            } else {
                FirstSyncChoice::PushLocal
            };
            self.held = Some(held);
            self.start_syncing(choice, cx);
        }
        asks
    }

    /// Resolves the first-sign-in Merge / Use cloud / Push local prompt (topic 5 B).
    pub(crate) fn resolve_first_sync(&mut self, choice: FirstSyncChoice, cx: &mut Context<Self>) {
        if self.has_pending_first_sync() {
            self.start_syncing(choice, cx);
        }
    }

    /// The first sync, with the vault in `held`. Each choice is a base to merge from: with the
    /// cloud's setup alone nothing here counts as a change, with this device's alone the
    /// account's whole vault does as one it had and changed, and with both, neither is known
    /// to have come first.
    fn start_syncing(&mut self, choice: FirstSyncChoice, cx: &mut Context<Self>) {
        if choice != FirstSyncChoice::Merge
            && let Some(held) = &mut self.held
        {
            // The user settled what it says, whichever app wrote it.
            held.vault.version = super::super::vault::VAULT_VERSION;
        }
        let base = match choice {
            FirstSyncChoice::Merge => None,
            FirstSyncChoice::UseCloud => self.nothing_changed_here(cx),
            FirstSyncChoice::PushLocal => self.held.as_ref().map(|held| {
                let mut vault = held.vault.clone();
                // The settings' file holds no tokens.
                if let Some(machines) = &mut vault.machines {
                    machines.desktop_tokens.clear();
                }
                vault
            }),
        };
        // This computer's own profile isn't in its settings, which doesn't remove it.
        let this_machine = local_machine_id(cx).and_then(|id| {
            let machines = base.as_ref()?.machines.as_ref()?;
            machines
                .profiles
                .iter()
                .find(|profile| is_self_machine(profile, Some(&id)))
                .cloned()
        });
        let models_machine = models_machine(cx);
        self.update_account(cx, |account| {
            account.base = base.map(Into::into);
            account.models_machine = models_machine;
            if account.this_machine.is_none() {
                account.this_machine = this_machine;
            }
        });
        // The question may have waited while another device went on: what it changed meanwhile
        // isn't in `held`, and this device's setup goes over that too.
        self.edited_at = (choice == FirstSyncChoice::PushLocal).then(unix_now);
        if let Some(session) = &mut self.session {
            session.asks_first_sync = false;
        }
        self.save_session(cx);
        self.set_status(SyncStatus::Idle, cx);
        // From the vault in hand.
        self.sync(SyncReason::Push, cx);
    }

    /// The settings as they are, as a base: the account's setup then comes in over them.
    /// This computer's own profile isn't part of a setup, and still goes up, as do the models
    /// of agents the account has none for.
    pub(super) fn nothing_changed_here(&self, cx: &App) -> Option<VaultPayload> {
        let store = AppSettingsStore::try_global(cx)?;
        let settings = store.read(cx).settings();
        let mut settings = settings.clone();
        settings.account.this_machine = None;
        Some(VaultPayload {
            agent_defaults: None,
            ..self.capture(&settings, cx)
        })
    }

    /// As the app starts: settings that couldn't be read whole hold defaults, which mustn't
    /// read as changes made here ([`VaultPayload::as_base_of_unread`]). Kept in the settings,
    /// so it holds after another start too, whose file is whole again.
    pub(super) fn settle_unread_settings(&mut self, cx: &mut Context<Self>) {
        let is_synced = self
            .session
            .as_ref()
            .is_some_and(|session| !session.asks_first_sync);
        let Some(store) = AppSettingsStore::try_global(cx).filter(|_| is_synced) else {
            return;
        };
        let store = store.read(cx);
        if store.were_read_whole() {
            return;
        }
        let settings = store.settings();
        let base = capture_vault(
            settings,
            // One that's switched off now can be switched on later.
            &SyncCategories::default(),
            None,
            local_machine_id(cx).as_deref(),
        )
        .as_base_of_unread(settings.account.base.as_deref());
        self.update_account(cx, |account| account.base = Some(base.into()));
    }

    /// Changes what the settings keep of the sync.
    pub(super) fn update_account(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut AccountSync),
    ) {
        if let Some(store) = AppSettingsStore::try_global(cx) {
            store.update(cx, |store, cx| {
                store.update(|settings| change(&mut settings.account), cx)
            });
        }
    }
}

/// Deletes the files of skills taken out of Shared, or replaced, on another device. A browser's
/// are its machine's, which that device may be, so it leaves them.
#[cfg(not(target_family = "wasm"))]
fn forget_removed_skills(before: &AppSettings, next: &AppSettings, cx: &App) {
    use gpui::TaskExt as _;

    use crate::shared_settings::skill_files;

    for skill in &before.shared.skills {
        let now = next
            .shared
            .skills
            .iter()
            .find(|kept| kept.name == skill.name);
        match now {
            None => skill_files::delete(skill.name.clone(), cx).detach_and_log_err(cx),
            Some(now) if now.revision != skill.revision => {
                skill_files::delete_earlier(now, cx).detach_and_log_err(cx)
            }
            Some(_) => {}
        }
    }
}

#[cfg(target_family = "wasm")]
fn forget_removed_skills(_: &AppSettings, _: &AppSettings, _: &App) {}

pub(super) fn local_machine_id(cx: &App) -> Option<String> {
    Machines::try_global(cx).and_then(|machines| machines.read(cx).local_machine_id(cx))
}

/// The account's vault. With one `held` the account answers whether it's still that, and
/// sends it only when it isn't.
pub(super) async fn fetch(
    api: &AccountApi,
    token: &str,
    vault_key: &[u8; 32],
    held: Option<HeldVault>,
) -> Result<HeldVault> {
    let remote = api
        .get_vault(token, held.as_ref().map(|held| held.revision))
        .await?;
    match held {
        Some(held) if held.revision == remote.revision => Ok(held),
        _ => open(vault_key, remote).await,
    }
}

pub(super) async fn open(vault_key: &[u8; 32], remote: RemoteVault) -> Result<HeldVault> {
    let mut held = HeldVault {
        revision: remote.revision,
        vault: VaultPayload::default(),
    };
    if let (Some(nonce), Some(ciphertext)) = (remote.nonce, remote.ciphertext) {
        let bytes = decrypt_vault(*vault_key, nonce, ciphertext).await?;
        held.vault = serde_json::from_slice(&bytes).context("parsing decrypted vault")?;
        // An app from before kept these by its own machines' numbers.
        if let Some(setup) = &mut held.vault.shared_setup {
            setup.shared.machines.clear();
        }
    }
    Ok(held)
}

async fn put(
    api: &AccountApi,
    token: &str,
    vault_key: &[u8; 32],
    expected_revision: u64,
    vault: &VaultPayload,
) -> Result<PutVaultResult> {
    let (nonce, ciphertext) = encrypt_vault(*vault_key, serde_json::to_vec(vault)?).await?;
    api.put_vault(token, expected_revision, &nonce, &ciphertext)
        .await
}
