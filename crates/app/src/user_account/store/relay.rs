//! Cloud Relay helpers for [`UserAccountStore`]: exposes account credentials when enabling
//! Cloud Relay on a machine and for the relay's short-lived access, and publishes/removes that
//! machine's relay route in the user's E2E-encrypted vault: as a change to the settings here,
//! which the sync sends as any other.

use agentz_protocol::network::RelayLinkGrant;
use gpui::Context;
#[cfg(target_family = "wasm")]
use util::ResultExt as _;

use crate::app_settings::{AppSettingsStore, MachineProfile};

use super::sync::local_machine_id;
use super::{AccountApi, UserAccountStore};

impl UserAccountStore {
    /// `(base_url, session_token, username)` for linking a machine's `agentz-server` to Cloud Relay.
    pub(crate) fn session_credentials(&self) -> Option<(String, String, String)> {
        let session = self.session.as_ref()?;
        Some((
            self.api.base_url().to_string(),
            session.session_token.clone(),
            session.username.clone(),
        ))
    }

    /// Signed in as `username`, as a sign-in would leave it, for the tests.
    #[cfg(test)]
    pub(crate) fn sign_in_for_test(&mut self, username: &str, cx: &mut Context<Self>) {
        use base64::Engine as _;

        self.session = Some(super::StoredAccountSession {
            user_id: format!("user-{username}"),
            username: username.to_string(),
            session_id: "session".into(),
            session_token: format!("session-of-{username}"),
            vault_key_b64: base64::engine::general_purpose::STANDARD.encode([7u8; 32]),
            last_synced_at: None,
            categories: Default::default(),
            asks_first_sync: false,
            remembered: true,
            given_models: Default::default(),
        });
        self.status = super::SyncStatus::Idle;
        cx.notify();
    }

    /// What signs this device's access to the account's machines over Cloud Relay: the API
    /// and this device's session (`server_client/relay_access.rs`).
    pub(crate) fn relay_access(&self) -> Option<(AccountApi, String)> {
        let session = self.session.as_ref()?;
        Some((self.api.clone(), session.session_token.clone()))
    }

    /// Publishes a newly linked machine's Cloud Relay hostname into the E2E-encrypted vault so
    /// browsers and other machines signed into this account connect automatically. No token
    /// goes with it: each device gets in over the relay with the account's short-lived access.
    pub(crate) fn publish_relay_machine(&mut self, grant: RelayLinkGrant, cx: &mut Context<Self>) {
        if !self.is_signed_in() {
            return;
        }
        let is_local = local_machine_id(cx).as_deref() == Some(grant.machine_id.as_str());
        let Some(settings) = AppSettingsStore::try_global(cx) else {
            return;
        };
        settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    if is_local {
                        let mut own: Vec<MachineProfile> =
                            settings.account.this_machine.take().into_iter().collect();
                        upsert_relay_profile(&mut own, &grant);
                        settings.account.this_machine = own.pop();
                        settings.account.this_machine_id = Some(grant.machine_id.clone());
                    } else {
                        upsert_relay_profile(&mut settings.machines, &grant);
                    }
                },
                cx,
            );
        });
        self.push_now(cx);
    }

    /// Removes a disabled Cloud Relay hostname from this device and the encrypted vault.
    pub(crate) fn remove_relay_hostname(
        &mut self,
        machine_id: &str,
        hostname: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(hostname) = hostname.map(str::trim).filter(|h| !h.is_empty()) else {
            return;
        };
        #[cfg(target_family = "wasm")]
        crate::web_storage::forget_token(hostname).log_err();

        let Some(settings) = AppSettingsStore::try_global(cx) else {
            return;
        };
        settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    for profile in settings
                        .machines
                        .iter_mut()
                        .chain(&mut settings.account.this_machine)
                    {
                        if profile.machine_id.as_deref() == Some(machine_id) {
                            profile.addresses.retain(|address| address != hostname);
                        }
                    }
                },
                cx,
            );
        });
        self.push_now(cx);
    }
}

fn upsert_relay_profile(profiles: &mut Vec<MachineProfile>, grant: &RelayLinkGrant) {
    if let Some(profile) = profiles
        .iter_mut()
        .find(|profile| profile.machine_id.as_deref() == Some(grant.machine_id.as_str()))
    {
        if !profile.addresses.contains(&grant.hostname) {
            profile.addresses.push(grant.hostname.clone());
        }
        return;
    }
    let next_id = profiles.iter().map(|m| m.id).max().unwrap_or(0) + 1;
    profiles.push(MachineProfile {
        id: next_id,
        label: grant.name.clone(),
        target: String::new(),
        enabled: true,
        machine_id: Some(grant.machine_id.clone()),
        addresses: vec![grant.hostname.clone()],
        ..MachineProfile::default()
    });
}
