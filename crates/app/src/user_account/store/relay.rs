//! Cloud Relay helpers for [`UserAccountStore`]: exposes account credentials when enabling
//! Cloud Relay on a machine, and publishes/removes that machine's relay route + device token
//! in the user's E2E-encrypted vault.

use agentz_protocol::network::RelayLinkGrant;
use gpui::Context;
use util::ResultExt as _;

use crate::app_settings::{AppSettingsStore, MachineProfile};

use super::{
    SyncedDesktopToken, SyncedMachines, SyncedWebToken, UserAccountStore, VaultPayload,
    is_self_machine, local_machine_id, unix_now,
};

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
            last_revision: 0,
            last_synced_at: None,
            categories: Default::default(),
            removed_machines: Default::default(),
        });
        self.status = super::SyncStatus::Idle;
        cx.notify();
    }

    /// Publishes a newly linked machine's Cloud Relay hostname and device token into the
    /// E2E-encrypted vault so browsers and other machines signed into this account connect
    /// automatically.
    pub(crate) fn publish_relay_machine(&mut self, grant: RelayLinkGrant, cx: &mut Context<Self>) {
        if !self.is_signed_in() {
            return;
        }
        let local_id = local_machine_id(cx);
        let is_local = local_id.as_deref() == Some(grant.machine_id.as_str());
        // The relay's token is new: every device's older one for this machine gives way to it.
        let now = unix_now();

        #[cfg(not(target_family = "wasm"))]
        let preserved_fingerprint = if !is_local {
            use crate::server_client::network::{KeptToken, load_tokens, save_tokens_map};

            let mut tokens = load_tokens().unwrap_or_default();
            let fingerprint = tokens
                .get(&grant.machine_id)
                .map(|kept| kept.fingerprint.clone())
                .unwrap_or_default();
            tokens.insert(
                grant.machine_id.clone(),
                KeptToken {
                    device: grant.device.clone(),
                    token: grant.token.clone(),
                    fingerprint: fingerprint.clone(),
                    issued_at: now,
                },
            );
            save_tokens_map(&tokens).log_err();
            fingerprint
        } else {
            String::new()
        };
        #[cfg(target_family = "wasm")]
        let preserved_fingerprint = {
            crate::web_storage::keep_token(
                &grant.hostname,
                crate::web_storage::DeviceToken {
                    device: grant.device.0.clone(),
                    token: grant.token.clone(),
                    issued_at: now,
                },
            )
            .log_err();
            String::new()
        };

        // Update local settings when linking a remote machine from this device.
        if !is_local && let Some(settings_store) = AppSettingsStore::try_global(cx) {
            self.applying_remote = true;
            settings_store.update(cx, |store, cx| {
                store.update(
                    |settings| {
                        upsert_relay_profile(
                            &mut settings.machines,
                            &grant.machine_id,
                            &grant.name,
                            &grant.hostname,
                        );
                    },
                    cx,
                );
            });
            self.applying_remote = false;
        }

        // Update the cached remote vault so `capture_local_vault` preserves this desktop
        // machine's own relay profile (filtered out locally) and its browser/desktop tokens.
        let vault = self
            .last_remote_vault
            .get_or_insert_with(VaultPayload::default);
        let machines = vault.machines.get_or_insert_with(SyncedMachines::default);
        machines.updated_at = now;
        upsert_relay_profile(
            &mut machines.profiles,
            &grant.machine_id,
            &grant.name,
            &grant.hostname,
        );
        let machine_key = format!("id:{}", grant.machine_id);
        machines.removed.remove(&machine_key);

        let existing_fp = machines
            .desktop_tokens
            .get(&grant.machine_id)
            .map(|t| t.fingerprint.clone())
            .filter(|fp| !fp.is_empty())
            .unwrap_or(preserved_fingerprint);
        machines.desktop_tokens.insert(
            grant.machine_id.clone(),
            SyncedDesktopToken {
                device: grant.device.0.clone(),
                token: grant.token.clone(),
                fingerprint: existing_fp,
                issued_at: now,
            },
        );
        machines.web_tokens.insert(
            grant.hostname.clone(),
            SyncedWebToken {
                device: grant.device.0,
                token: grant.token,
                issued_at: now,
            },
        );

        if let Some(session) = &mut self.session {
            session.removed_machines.remove(&machine_key);
        }
        self.persist_session();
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
        if let Some(vault) = &mut self.last_remote_vault
            && let Some(machines) = &mut vault.machines
        {
            for profile in &mut machines.profiles {
                if profile.machine_id.as_deref() == Some(machine_id) {
                    profile.addresses.retain(|addr| addr != hostname);
                }
            }
            machines.web_tokens.remove(hostname);
            machines.updated_at = unix_now();
        }
        #[cfg(target_family = "wasm")]
        crate::web_storage::forget_token(hostname).log_err();

        let local_id = local_machine_id(cx);
        if let Some(settings_store) = AppSettingsStore::try_global(cx) {
            let mut next = settings_store.read(cx).settings().clone();
            let before = next.clone();
            for profile in &mut next.machines {
                if !is_self_machine(profile, local_id.as_deref())
                    && profile.machine_id.as_deref() == Some(machine_id)
                {
                    profile.addresses.retain(|addr| addr != hostname);
                }
            }
            if next != before {
                self.applying_remote = true;
                settings_store.update(cx, |store, cx| {
                    store.update(|settings| *settings = next, cx);
                });
                self.applying_remote = false;
            }
        }
        if self.is_signed_in() {
            self.push_now(cx);
        }
    }
}

fn upsert_relay_profile(
    profiles: &mut Vec<MachineProfile>,
    machine_id: &str,
    name: &str,
    hostname: &str,
) {
    if let Some(profile) = profiles
        .iter_mut()
        .find(|profile| profile.machine_id.as_deref() == Some(machine_id))
    {
        if !profile.addresses.iter().any(|addr| addr == hostname) {
            profile.addresses.push(hostname.to_string());
        }
        return;
    }
    let next_id = profiles.iter().map(|m| m.id).max().unwrap_or(0) + 1;
    profiles.push(MachineProfile {
        id: next_id,
        label: name.to_string(),
        target: String::new(),
        enabled: true,
        machine_id: Some(machine_id.to_string()),
        addresses: vec![hostname.to_string()],
        ..MachineProfile::default()
    });
}
