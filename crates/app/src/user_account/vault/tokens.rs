//! The device tokens in the vault: the desktop app's, for the user's machines on their network
//! and tailnet. A browser never keeps them: it may be anyone's, and reaches the machines over
//! Cloud Relay with the account's short-lived access.

use std::collections::BTreeMap;

use super::{SyncedDesktopToken, VaultPayload};

/// The tokens this device keeps, to go up where they're newer than the vault's.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn load_local_tokens() -> BTreeMap<String, SyncedDesktopToken> {
    use util::ResultExt as _;

    crate::server_client::network::load_tokens()
        .log_err()
        .unwrap_or_default()
        .into_iter()
        .map(|(machine_id, kept)| {
            (
                machine_id,
                SyncedDesktopToken {
                    device: kept.device.0,
                    token: kept.token,
                    fingerprint: kept.fingerprint,
                    issued_at: kept.issued_at,
                },
            )
        })
        .collect()
}

#[cfg(target_family = "wasm")]
pub(crate) fn load_local_tokens() -> BTreeMap<String, SyncedDesktopToken> {
    BTreeMap::new()
}

/// Keeps the vault's tokens in `machine-tokens.json`, a newer one kept here staying.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn keep_vault_tokens(vault: &VaultPayload) {
    use agentz_protocol::network::DeviceId;
    use util::ResultExt as _;

    use crate::server_client::network::{KeptToken, update_tokens};

    let Some(machines) = &vault.machines else {
        return;
    };
    if machines.desktop_tokens.is_empty() {
        return;
    }
    update_tokens(|tokens| {
        for (machine_id, token) in &machines.desktop_tokens {
            let kept = KeptToken {
                device: DeviceId(token.device.clone()),
                token: token.token.clone(),
                fingerprint: token.fingerprint.clone(),
                issued_at: token.issued_at,
            };
            if tokens
                .get(machine_id)
                .is_none_or(|local| *local != kept && local.issued_at <= kept.issued_at)
            {
                tokens.insert(machine_id.clone(), kept);
            }
        }
    })
    .log_err();
}

#[cfg(target_family = "wasm")]
pub(crate) fn keep_vault_tokens(_: &VaultPayload) {}
