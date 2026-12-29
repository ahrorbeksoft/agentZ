//! What this device keeps of a machine goes with it: its conversations' copy
//! (`server_client/local_copy.rs`), which threads were seen, the messages that never got
//! through to it, and the token that lets this device in. Numbers are used again, so what's
//! left would become the next machine's. One that's only switched off keeps it all.

use std::collections::BTreeSet;

use gpui::Context;
use util::ResultExt as _;

use super::{MachineId, Machines};
use crate::app_settings::{AppSettingsStore, MachineProfile};
use crate::server_client::local_copy;
use crate::thread_entity::unsent;

impl Machines {
    /// As the app starts: what was left by machines removed before, or written again by a
    /// save that was on its way as its machine was removed.
    pub(super) fn forget_removed_before(&mut self, cx: &mut Context<Self>) {
        let store = AppSettingsStore::global(cx).read(cx);
        self.saved = store.settings().machines.clone();
        let switched_off = self.saved.iter().filter(|profile| !profile.enabled);
        let switched_off = switched_off.map(|profile| MachineId::Remote(profile.id));
        local_copy::clean_unread(switched_off.collect(), cx);
        // One the settings lost to a value that couldn't be read wasn't removed.
        if !store.were_read_whole() {
            return;
        }
        let kept: BTreeSet<MachineId> = self
            .saved
            .iter()
            .map(|profile| MachineId::Remote(profile.id))
            .collect();
        local_copy::delete_others(kept, cx).detach();
    }

    /// Forgets the machines that went from the settings since the last call.
    pub(crate) fn forget_removed(&mut self, cx: &mut Context<Self>) {
        let saved = &AppSettingsStore::global(cx).read(cx).settings().machines;
        if self.saved == *saved {
            return;
        }
        let saved = saved.clone();
        let before = std::mem::replace(&mut self.saved, saved);
        let removed: Vec<MachineProfile> = before
            .into_iter()
            .filter(|profile| !self.saved.iter().any(|kept| kept.id == profile.id))
            .collect();
        if removed.is_empty() {
            return;
        }
        for profile in &removed {
            let machine = MachineId::Remote(profile.id);
            local_copy::delete(machine, cx).detach();
            unsent::forget_machine(machine);
        }
        self.forget_tokens(&removed, cx);
    }

    /// A browser's tokens are kept by address.
    #[cfg(target_family = "wasm")]
    fn forget_tokens(&self, removed: &[MachineProfile], _: &mut Context<Self>) {
        for address in removed.iter().flat_map(|profile| &profile.addresses) {
            let is_kept = self
                .saved
                .iter()
                .any(|profile| profile.addresses.contains(address));
            if !is_kept {
                crate::web_storage::forget_token(address).log_err();
            }
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn forget_tokens(&self, removed: &[MachineProfile], cx: &mut Context<Self>) {
        use gpui::AppContext as _;

        // This computer's own is for the account's other devices.
        let this_machine = self.local_machine_id(cx);
        let ids: Vec<String> = removed
            .iter()
            .filter_map(|profile| profile.machine_id.clone())
            .filter(|id| {
                this_machine.as_ref() != Some(id)
                    && !self
                        .saved
                        .iter()
                        .any(|profile| profile.machine_id.as_ref() == Some(id))
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        cx.background_spawn(async move {
            crate::server_client::network::update_tokens(|tokens| {
                for id in &ids {
                    tokens.remove(id);
                }
            })
            .log_err();
        })
        .detach();
    }
}
