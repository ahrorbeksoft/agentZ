//! Two devices' changes put together (`design/user-account`, topic 5 B): a three-way merge of
//! what this device last had from the account (the base), what it has now, and what the account
//! has. What only one side changed is taken from it, down to one preference, one machine's
//! address or one shared skill. What both changed is taken from the later one.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context as _, Result};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

use super::{
    SyncedAgentDefaults, SyncedMachines, SyncedPreferences, SyncedSharedSetup, VAULT_VERSION,
    VaultPayload, in_vault_order, is_same_machine,
};
use crate::app_settings::MachineProfile;
use crate::shared_settings::{MachineSharing, SharedMachineSettings};

const IN_BROWSER: bool = cfg!(target_family = "wasm");

/// `local`, this device's side, merged with `remote`, the account's. It's equal to `remote`
/// when this device adds nothing to it, so nothing needs to go up. `edited_at` is when this
/// device last changed something that hasn't gone up, where that's known: a change from before
/// a restart counts as the earlier one.
///
/// With no base (the first sync), a machine only one side has was added there, and a setting
/// left at its default says nothing. Where both sides set one, a desktop app keeps its own, as
/// it always has, and a browser takes the account's. Settings that couldn't be read whole have
/// a base of their own ([`VaultPayload::as_base_of_unread`]).
pub(crate) fn merge_vaults(
    base: Option<&VaultPayload>,
    local: &VaultPayload,
    edited_at: Option<i64>,
    remote: &VaultPayload,
) -> Result<VaultPayload> {
    merge_vaults_on(IN_BROWSER, base, local, edited_at, remote)
}

fn merge_vaults_on(
    in_browser: bool,
    base: Option<&VaultPayload>,
    local: &VaultPayload,
    edited_at: Option<i64>,
    remote: &VaultPayload,
) -> Result<VaultPayload> {
    // What an app from before wrote (VAULT_VERSION) isn't a change made there: the desktop
    // app keeps its own over it. A browser, whose copy was the account's to begin with, takes
    // it, and leaves the version for a desktop app to settle.
    let is_from_before = remote.version < VAULT_VERSION;
    let base = base.filter(|_| in_browser || !is_from_before);
    let sides = Sides {
        edited_at,
        in_browser,
    };
    Ok(VaultPayload {
        version: if in_browser && is_from_before {
            remote.version
        } else {
            VAULT_VERSION
        },
        machines: sides.section(
            base.and_then(|base| base.machines.as_ref()),
            local.machines.as_ref(),
            remote.machines.as_ref(),
        )?,
        preferences: sides.section(
            base.and_then(|base| base.preferences.as_ref()),
            local.preferences.as_ref(),
            remote.preferences.as_ref(),
        )?,
        shared_setup: sides.section(
            base.and_then(|base| base.shared_setup.as_ref()),
            local.shared_setup.as_ref(),
            remote.shared_setup.as_ref(),
        )?,
        agent_defaults: sides.section(
            base.and_then(|base| base.agent_defaults.as_ref()),
            local.agent_defaults.as_ref(),
            remote.agent_defaults.as_ref(),
        )?,
    })
}

impl VaultPayload {
    /// Whether this device's side ([`super::capture_vault`]) has a change that isn't in `base`,
    /// what it last had from the account.
    pub(crate) fn differs_from(&self, base: Option<&VaultPayload>) -> bool {
        fn differs<S: PartialEq>(
            local: &Option<S>,
            base: Option<&VaultPayload>,
            section: impl Fn(&VaultPayload) -> &Option<S>,
        ) -> bool {
            local.is_some() && base.is_none_or(|base| section(base) != local)
        }
        differs(&self.machines, base, |base| &base.machines)
            || differs(&self.preferences, base, |base| &base.preferences)
            || differs(&self.shared_setup, base, |base| &base.shared_setup)
            || differs(&self.agent_defaults, base, |base| &base.agent_defaults)
    }

    /// This side with `other`'s sections where it has none: a category that's switched off
    /// keeps what it last had, for when it's switched on again.
    pub(crate) fn or_sections_of(self, other: Option<&VaultPayload>) -> Self {
        let Some(other) = other else {
            return self;
        };
        Self {
            version: self.version,
            machines: self.machines.or_else(|| other.machines.clone()),
            preferences: self.preferences.or_else(|| other.preferences.clone()),
            shared_setup: self.shared_setup.or_else(|| other.shared_setup.clone()),
            agent_defaults: self.agent_defaults.or_else(|| other.agent_defaults.clone()),
        }
    }

    /// The base for this side when its settings couldn't be read whole, `known` being the one
    /// that was read with them. Defaults stand in for what couldn't be read, and a machine may
    /// be missing: none of it is a change made here, so nothing goes up over the account's
    /// own, which comes back. A machine, a shared skill or an MCP server that `known` doesn't
    /// have was added here since, and still goes up.
    pub(crate) fn as_base_of_unread(mut self, known: Option<&VaultPayload>) -> Self {
        if let Some(machines) = &mut self.machines {
            let known = known.and_then(|known| known.machines.as_ref());
            machines.profiles.retain(|machine| {
                known.is_some_and(|known| {
                    known
                        .profiles
                        .iter()
                        .any(|other| is_same_machine(other, machine))
                })
            });
        }
        if let Some(setup) = &mut self.shared_setup {
            let known = known
                .and_then(|known| known.shared_setup.clone())
                .unwrap_or_default();
            setup.shared.skills.retain(|skill| {
                let mut known = known.shared.skills.iter();
                known.any(|other| other.name == skill.name)
            });
            setup.shared.mcp_servers.retain(|server| {
                let mut known = known.shared.mcp_servers.iter();
                known.any(|other| other.name == server.name)
            });
            setup
                .machines
                .retain(|name, _| known.machines.contains_key(name));
        }
        self.or_sections_of(known)
    }
}

struct Sides {
    edited_at: Option<i64>,
    in_browser: bool,
}

impl Sides {
    /// `base` is `None` when what this device last had of it isn't known.
    fn section<S: Section>(
        &self,
        base: Option<&S>,
        local: Option<&S>,
        remote: Option<&S>,
    ) -> Result<Option<S>> {
        let edited_at = || {
            self.edited_at
                .unwrap_or_else(|| chrono::Utc::now().timestamp())
        };
        let (local, remote) = match (local, remote) {
            (Some(local), Some(remote)) => (local, remote),
            // Missing on one side isn't removed there: the category is switched off, or was
            // first synced by the other.
            (Some(local), None) => return Ok(Some(local.clone().stamped(edited_at()))),
            (None, remote) => return Ok(remote.cloned()),
        };
        let merged = match base {
            Some(base) => {
                let local_is_newer = self.edited_at.unwrap_or_default() >= remote.updated_at();
                S::merge(base, local, remote, local_is_newer)?
            }
            None => S::merge(&local.unknown_base(remote), local, remote, !self.in_browser)?,
        };
        let merged = merged.stamped(remote.updated_at());
        Ok(Some(if merged == *remote {
            merged
        } else {
            merged.stamped(edited_at().max(remote.updated_at()))
        }))
    }
}

/// One of the vault's categories.
trait Section: Clone + Default + PartialEq {
    fn updated_at(&self) -> i64;
    fn stamped(self, updated_at: i64) -> Self;

    /// What to merge against when what this device last had isn't known.
    fn unknown_base(&self, _remote: &Self) -> Self {
        Self::default()
    }

    fn merge(base: &Self, local: &Self, remote: &Self, local_is_newer: bool) -> Result<Self>;
}

impl Section for SyncedMachines {
    fn updated_at(&self) -> i64 {
        self.updated_at
    }

    fn stamped(self, updated_at: i64) -> Self {
        Self { updated_at, ..self }
    }

    fn merge(base: &Self, local: &Self, remote: &Self, local_is_newer: bool) -> Result<Self> {
        let find = |machines: &'_ [MachineProfile], machine: &MachineProfile| {
            machines
                .iter()
                .position(|other| is_same_machine(other, machine))
        };
        let mut profiles = Vec::new();
        let mut only_remote: Vec<&MachineProfile> = remote.profiles.iter().collect();
        for machine in &local.profiles {
            let there = only_remote
                .iter()
                .position(|other| is_same_machine(other, machine))
                .map(|index| only_remote.remove(index));
            let before = find(&base.profiles, machine)
                .or_else(|| find(&base.profiles, there?))
                .map(|index| &base.profiles[index]);
            match (before, there) {
                (before, Some(there)) => {
                    profiles.push(merge_machine(before, machine, there, local_is_newer))
                }
                (None, None) => profiles.push(machine.clone()),
                // Removed on another device, whatever was changed here.
                (Some(_), None) => {}
            }
        }
        profiles.extend(
            only_remote
                .into_iter()
                // One this device had and doesn't any more was removed here.
                .filter(|machine| find(&base.profiles, machine).is_none())
                .cloned(),
        );
        let profiles = in_vault_order(profiles);

        let mut desktop_tokens = newest_tokens(
            remote.desktop_tokens.clone(),
            local.desktop_tokens.clone(),
            |token| token.issued_at,
        );
        for machine in removed_machines(base, &profiles) {
            desktop_tokens.remove(machine);
        }
        Ok(Self {
            updated_at: 0,
            profiles,
            desktop_tokens,
        })
    }
}

/// The ids of `base`'s machines that aren't among `profiles`: what let this account's devices
/// in there goes with them.
fn removed_machines<'a>(
    base: &'a SyncedMachines,
    profiles: &'a [MachineProfile],
) -> impl Iterator<Item = &'a str> {
    base.profiles
        .iter()
        .filter_map(|profile| profile.machine_id.as_deref())
        .filter(move |id| {
            !profiles
                .iter()
                .any(|profile| profile.machine_id.as_deref() == Some(*id))
        })
}

fn merge_machine(
    base: Option<&MachineProfile>,
    local: &MachineProfile,
    remote: &MachineProfile,
    local_is_newer: bool,
) -> MachineProfile {
    let unset = MachineProfile {
        enabled: true,
        ..MachineProfile::default()
    };
    let base = base.unwrap_or(&unset);
    // In full, so a field added to a machine is merged too.
    macro_rules! newest {
        ($field:ident) => {
            pick(&base.$field, &local.$field, &remote.$field, local_is_newer).clone()
        };
    }
    MachineProfile {
        id: 0,
        label: newest!(label),
        target: newest!(target),
        enabled: newest!(enabled),
        machine_id: newest!(machine_id),
        addresses: merge_list(
            &base.addresses,
            &local.addresses,
            &remote.addresses,
            local_is_newer,
            String::clone,
        ),
        learned_addresses: newest!(learned_addresses),
        route_order: newest!(route_order),
        pinned_route: newest!(pinned_route),
        routes_off: newest!(routes_off),
    }
}

impl Section for SyncedPreferences {
    fn updated_at(&self) -> i64 {
        self.updated_at
    }

    fn stamped(self, updated_at: i64) -> Self {
        Self { updated_at, ..self }
    }

    fn merge(base: &Self, local: &Self, remote: &Self, local_is_newer: bool) -> Result<Self> {
        Ok(Self {
            // An entry at a time: this device's side leaves out those of machines it doesn't
            // have, which a change to another's mustn't take from the account.
            project_grouping_overrides: merge_map(
                &base.project_grouping_overrides,
                &local.project_grouping_overrides,
                &remote.project_grouping_overrides,
                local_is_newer,
            ),
            usage_hides_machines: merge_set(
                &base.usage_hides_machines,
                &local.usage_hides_machines,
                &remote.usage_hides_machines,
                local_is_newer,
            ),
            ..merge_fields(base, local, remote, local_is_newer)?
        })
    }
}

impl Section for SyncedSharedSetup {
    fn updated_at(&self) -> i64 {
        self.updated_at
    }

    fn stamped(self, updated_at: i64) -> Self {
        Self { updated_at, ..self }
    }

    /// The first machine's own settings start Shared by themselves, so those at their
    /// defaults weren't set by anyone.
    fn unknown_base(&self, _remote: &Self) -> Self {
        fn unset<T: Clone + Default + PartialEq>(value: &Option<T>) -> Option<T> {
            value.clone().filter(|value| *value == T::default())
        }
        Self {
            shared: SharedMachineSettings {
                title_generation: unset(&self.shared.title_generation),
                cleanup_rules: unset(&self.shared.cleanup_rules),
                instructions: unset(&self.shared.instructions),
                general: unset(&self.shared.general),
                auto_archive: unset(&self.shared.auto_archive),
                subthreads: unset(&self.shared.subthreads),
                design_defaults: unset(&self.shared.design_defaults),
                ..SharedMachineSettings::default()
            },
            ..Self::default()
        }
    }

    fn merge(base: &Self, local: &Self, remote: &Self, local_is_newer: bool) -> Result<Self> {
        let mut shared = merge_fields(&base.shared, &local.shared, &remote.shared, local_is_newer)?;
        shared.skills = merge_list(
            &base.shared.skills,
            &local.shared.skills,
            &remote.shared.skills,
            local_is_newer,
            |skill| skill.name.clone(),
        );
        // As `put_skill` keeps them.
        shared
            .skills
            .sort_by(|one, other| one.name.cmp(&other.name));
        shared.mcp_servers = merge_list(
            &base.shared.mcp_servers,
            &local.shared.mcp_servers,
            &remote.shared.mcp_servers,
            local_is_newer,
            |server| server.name.clone(),
        );

        // A machine at a time, and of one both changed, a note at a time: two devices write
        // down what they gave it at once.
        let mut machines = BTreeMap::new();
        let unset = MachineSharing::default();
        for name in local.machines.keys().chain(remote.machines.keys()) {
            if machines.contains_key(name) {
                continue;
            }
            let (before, here, there) = (
                base.machines.get(name),
                local.machines.get(name),
                remote.machines.get(name),
            );
            let merged = match (here, there) {
                (Some(here), Some(there)) => Some(merge_sharing(
                    before.unwrap_or(&unset),
                    here,
                    there,
                    local_is_newer,
                )),
                _ => pick(&before, &here, &there, local_is_newer).cloned(),
            };
            if let Some(merged) = merged {
                machines.insert(name.clone(), merged);
            }
        }
        Ok(Self {
            updated_at: 0,
            shared,
            machines,
        })
    }
}

fn merge_sharing(
    base: &MachineSharing,
    local: &MachineSharing,
    remote: &MachineSharing,
    local_is_newer: bool,
) -> MachineSharing {
    MachineSharing {
        own: merge_map(&base.own, &local.own, &remote.own, local_is_newer),
        skills_given: merge_map(
            &base.skills_given,
            &local.skills_given,
            &remote.skills_given,
            local_is_newer,
        ),
        mcp_servers_given: merge_set(
            &base.mcp_servers_given,
            &local.mcp_servers_given,
            &remote.mcp_servers_given,
            local_is_newer,
        ),
        mcp_conflicts: merge_map(
            &base.mcp_conflicts,
            &local.mcp_conflicts,
            &remote.mcp_conflicts,
            local_is_newer,
        ),
        skill_conflicts: merge_map(
            &base.skill_conflicts,
            &local.skill_conflicts,
            &remote.skill_conflicts,
            local_is_newer,
        ),
    }
}

impl Section for SyncedAgentDefaults {
    fn updated_at(&self) -> i64 {
        self.updated_at
    }

    fn stamped(self, updated_at: i64) -> Self {
        Self { updated_at, ..self }
    }

    /// A machine's own as it was first seen aren't a change to the account's: only the agents
    /// that has nothing for are added.
    fn unknown_base(&self, remote: &Self) -> Self {
        let mut model_preferences = self.model_preferences.clone();
        model_preferences.retain(|agent, _| remote.model_preferences.contains_key(agent));
        Self {
            model_preferences,
            ..Self::default()
        }
    }

    /// An agent at a time: two devices that change two agents' models at once keep both.
    fn merge(base: &Self, local: &Self, remote: &Self, local_is_newer: bool) -> Result<Self> {
        Ok(Self {
            updated_at: 0,
            model_preferences: merge_map(
                &base.model_preferences,
                &local.model_preferences,
                &remote.model_preferences,
                local_is_newer,
            ),
        })
    }
}

/// The side that changed since `base`, or of two that did, the newer one.
fn pick<'a, T: PartialEq>(base: &T, local: &'a T, remote: &'a T, local_is_newer: bool) -> &'a T {
    if local == base || local == remote {
        remote
    } else if remote == base || local_is_newer {
        local
    } else {
        remote
    }
}

/// Merges a struct a field at a time, each whole. Through JSON, as the vault holds it, so a
/// field added later is merged with nothing to add here.
fn merge_fields<T: Serialize + DeserializeOwned>(
    base: &T,
    local: &T,
    remote: &T,
    local_is_newer: bool,
) -> Result<T> {
    fn fields(value: &impl Serialize) -> Result<Map<String, Value>> {
        match serde_json::to_value(value).context("reading the account's settings")? {
            Value::Object(fields) => Ok(fields),
            _ => anyhow::bail!("the account's settings aren't an object"),
        }
    }
    let (base, local, remote) = (fields(base)?, fields(local)?, fields(remote)?);
    let mut merged = Map::new();
    for name in local.keys().chain(remote.keys()) {
        if let Some(value) = pick(
            &base.get(name),
            &local.get(name),
            &remote.get(name),
            local_is_newer,
        ) {
            merged.insert(name.clone(), (*value).clone());
        }
    }
    serde_json::from_value(Value::Object(merged)).context("merging the account's settings")
}

/// Merges a list both sides changed an item at a time, told apart by `key`: what either added
/// or removed is. A list only one side changed is taken as it is, order included.
fn merge_list<T: Clone + PartialEq>(
    base: &[T],
    local: &[T],
    remote: &[T],
    local_is_newer: bool,
    key: impl Fn(&T) -> String,
) -> Vec<T> {
    if local == base {
        return remote.to_vec();
    }
    if remote == base {
        return local.to_vec();
    }
    let find = |list: &'_ [T], name: &str| list.iter().position(|item| key(item) == name);
    let added_here = local
        .iter()
        .filter(|item| find(remote, &key(item)).is_none());
    remote
        .iter()
        .chain(added_here)
        .filter_map(|item| {
            let name = key(item);
            let of = |list: &'_ [T]| find(list, &name);
            let (before, here, there) = (
                of(base).map(|index| &base[index]),
                of(local).map(|index| &local[index]),
                of(remote).map(|index| &remote[index]),
            );
            pick(&before, &here, &there, local_is_newer).cloned()
        })
        .collect()
}

/// Merges a map a key at a time.
fn merge_map<K: Clone + Ord, T: Clone + PartialEq>(
    base: &BTreeMap<K, T>,
    local: &BTreeMap<K, T>,
    remote: &BTreeMap<K, T>,
    local_is_newer: bool,
) -> BTreeMap<K, T> {
    local
        .keys()
        .chain(remote.keys())
        .filter_map(|key| {
            let (before, here, there) = (base.get(key), local.get(key), remote.get(key));
            let value = pick(&before, &here, &there, local_is_newer).cloned()?;
            Some((key.clone(), value))
        })
        .collect()
}

/// Merges a set an item at a time: what one side added or removed since `base`.
fn merge_set<T: Clone + Ord>(
    base: &BTreeSet<T>,
    local: &BTreeSet<T>,
    remote: &BTreeSet<T>,
    local_is_newer: bool,
) -> BTreeSet<T> {
    let has = |set: &BTreeSet<T>, item: &T| set.contains(item);
    local
        .union(remote)
        .filter(|item| {
            *pick(
                &has(base, item),
                &has(local, item),
                &has(remote, item),
                local_is_newer,
            )
        })
        .cloned()
        .collect()
}

/// `base`'s tokens with `incoming`'s added, an incoming one replacing `base`'s for the same
/// machine only when the machine issued it later: a device that missed a machine's new token
/// mustn't put back the old one, which the machine no longer takes.
pub(crate) fn newest_tokens<T>(
    mut base: BTreeMap<String, T>,
    incoming: BTreeMap<String, T>,
    issued_at: impl Fn(&T) -> i64,
) -> BTreeMap<String, T> {
    for (key, token) in incoming {
        match base.get(&key) {
            Some(kept) if issued_at(kept) >= issued_at(&token) => {}
            _ => {
                base.insert(key, token);
            }
        }
    }
    base
}

#[cfg(test)]
mod tests;
