//! What discovery found ([`crate::discovery`]), given to the machines: a server whose machine
//! id is a saved machine's becomes routes of that machine (round topic 1 A); the rest are
//! Found under Settings › Machines (topic 2 A). Each saved machine's id is learned as it
//! connects, and kept in its profile, so its routes are found before it's connected to.

use gpui::{Context, Subscription};

use crate::app_settings::AppSettingsStore;
use crate::discovery::{Discovery, FoundMachine, split_found};

use super::{MachineId, Machines};

impl Machines {
    /// Servers found that aren't added, by name.
    pub fn found(&self) -> &[FoundMachine] {
        &self.found
    }

    pub(super) fn observe_discovery(cx: &mut Context<Self>) -> Option<Subscription> {
        let discovery = Discovery::try_global(cx)?;
        Some(cx.observe(&discovery, |this, _, cx| this.sync_found(cx)))
    }

    /// Gives each machine the routes found for it, and keeps the rest as Found.
    pub(super) fn sync_found(&mut self, cx: &mut Context<Self>) {
        let Some(discovery) = Discovery::try_global(cx) else {
            return;
        };
        let found = discovery.read(cx).found();
        let mut known: Vec<(MachineId, String)> = self
            .clients
            .iter()
            .filter_map(|client| {
                let client = client.read(cx);
                Some((client.machine(), client.machine_id()?))
            })
            .collect();
        // A switched-off machine is still added.
        known.extend(
            AppSettingsStore::global(cx)
                .read(cx)
                .settings()
                .machines
                .iter()
                .filter_map(|profile| {
                    Some((MachineId::Remote(profile.id), profile.machine_id.clone()?))
                }),
        );
        let (routes, unknown) = split_found(found, &known);
        for client in self.clients.clone() {
            let machine = client.read(cx).machine();
            let found = routes
                .iter()
                .find(|(id, _)| *id == machine)
                .map(|(_, routes)| routes.clone())
                .unwrap_or_default();
            client.update(cx, |client, cx| client.set_found_routes(found, cx));
        }
        if self.found != unknown {
            self.found = unknown;
            cx.notify();
        }
    }

    /// Keeps the id each saved machine's server reports in its profile, and prunes any
    /// saved remote profile that matches this desktop machine's own id (e.g. synced from web).
    pub(super) fn sync_machine_ids(&mut self, cx: &mut Context<Self>) {
        let store = AppSettingsStore::global(cx);
        let local_machine_id = self.local_machine_id(cx);
        let has_self_profile = local_machine_id.as_deref().is_some_and(|local_id| {
            store
                .read(cx)
                .settings()
                .machines
                .iter()
                .any(|profile| crate::user_account::is_self_machine(profile, Some(local_id)))
        });
        let learned: Vec<(u64, String)> = self
            .clients
            .iter()
            .filter_map(|client| {
                let client = client.read(cx);
                let MachineId::Remote(id) = client.machine() else {
                    return None;
                };
                let machine_id = client.connection()?.welcome().machine.id.clone();
                let saved = store
                    .read(cx)
                    .settings()
                    .machines
                    .iter()
                    .find(|profile| profile.id == id)?
                    .machine_id
                    .clone();
                (saved.as_ref() != Some(&machine_id)).then_some((id, machine_id))
            })
            .collect();
        if learned.is_empty() && !has_self_profile {
            return;
        }
        store.update(cx, |store, cx| {
            store.update(
                |settings| {
                    for (id, machine_id) in learned {
                        if let Some(profile) = settings
                            .machines
                            .iter_mut()
                            .find(|profile| profile.id == id)
                        {
                            profile.machine_id = Some(machine_id);
                        }
                    }
                    while let Some(local_id) = local_machine_id.as_deref()
                        && let Some(index) = settings.machines.iter().position(|profile| {
                            crate::user_account::is_self_machine(profile, Some(local_id))
                        })
                    {
                        // It came from the account before this computer knew its own id, and
                        // stays there for the other devices.
                        let profile = settings.machines.remove(index);
                        if settings.account.base.is_some() {
                            settings.account.this_machine.get_or_insert(profile);
                        }
                    }
                },
                cx,
            )
        });
    }
}
