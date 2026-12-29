//! What the account keeps of the app's setup (`design/user-account`, topic 4): the vault's
//! schema, and how this device's settings go into it and come out of it. Two devices' changes
//! are merged in `vault/merge.rs`. Serialized to JSON and AES-256-GCM encrypted before leaving
//! the client.
//!
//! A machine's number is each device's own (`MachineProfile::id`, and This Mac is another
//! computer on each), so the vault names a machine by the id its server reports, and what the
//! settings key by number ([`MachineNames`]) is translated on the way in and out. What names a
//! machine that never reported an id stays on this device.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentz_protocol::agents::AgentId;
use agentz_protocol::models::{FavoriteModel, ModelPreferences};
use serde::{Deserialize, Serialize};

use crate::app_settings::{
    AppSettings, ArtifactAutoOpen, MachineProfile, PlaySound, ReduceMotion, SnoozeOption,
    ThemeMode, ThreadPanelPart, UsageWindow,
};
use crate::machines::{GroupKey, MachineId, ProjectGroupingMode, ProjectKey};
use crate::shared_settings::{MachineSharing, SharedMachineSettings};
use crate::stats_view::StatsFilters;
use crate::theme_colors::AccentColor;

mod merge;
mod tokens;
pub(crate) use merge::merge_vaults;
pub(crate) use tokens::{keep_vault_tokens, load_local_tokens};

/// 2 since a device sends only what it changed. An app from before stamped all it had as
/// changed at every sync, so a vault it wrote (version 1) says nothing of what changed there.
pub(crate) const VAULT_VERSION: u32 = 2;

/// Which categories this device pushes and pulls (Settings › Account switches, topic 7 A).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncCategories {
    pub machines: bool,
    pub preferences: bool,
    pub shared_setup: bool,
    pub agent_defaults: bool,
}

impl Default for SyncCategories {
    fn default() -> Self {
        Self {
            machines: true,
            preferences: true,
            shared_setup: true,
            agent_defaults: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct VaultPayload {
    pub version: u32,
    pub machines: Option<SyncedMachines>,
    pub preferences: Option<SyncedPreferences>,
    pub shared_setup: Option<SyncedSharedSetup>,
    pub agent_defaults: Option<SyncedAgentDefaults>,
}

impl Default for VaultPayload {
    fn default() -> Self {
        Self {
            version: VAULT_VERSION,
            machines: None,
            preferences: None,
            shared_setup: None,
            agent_defaults: None,
        }
    }
}

/// What the settings keep of the account's sync, in their own file: read back together, the
/// two always match, so a change made offline or just before quitting is still told apart from
/// one made on another device after a restart.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AccountSync {
    /// The synced settings as this device had them at its last sync. What differs from it now
    /// was changed here and hasn't gone up; what the account has unlike it was changed on
    /// another device. `None` before the first sync.
    pub base: Option<Arc<VaultPayload>>,
    /// The machine whose model preferences `base` has, by the id its server reports
    /// ([`Self::base_for`]).
    pub models_machine: Option<String>,
    /// The id this computer's own server reports, kept for the seconds after a start in which
    /// it hasn't connected yet.
    pub this_machine_id: Option<String>,
    /// This computer's own profile, which other devices reach it by: it's in the account and
    /// never among this device's machines.
    pub this_machine: Option<MachineProfile>,
}

impl AccountSync {
    /// [`Self::base`], without model preferences that aren't `models_machine`'s: in a browser
    /// the machine they're read from can become another, which changed nothing by having others.
    pub fn base_for(&self, models_machine: Option<&str>) -> Option<Arc<VaultPayload>> {
        let mut base = self.base.clone()?;
        if self.models_machine.is_some()
            && self.models_machine.as_deref() != models_machine
            && base.agent_defaults.is_some()
        {
            Arc::make_mut(&mut base).agent_defaults = None;
        }
        Some(base)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncedMachines {
    pub updated_at: i64,
    /// In the order of their keys and numbered from 1, so the same machines make the same list
    /// on every device ([`in_vault_order`]).
    pub profiles: Vec<MachineProfile>,
    /// Desktop `machine-tokens.json` entries keyed by server `machine_id`, for the user's
    /// own computers on the machines' network or tailnet. A browser never keeps them: it may
    /// be anyone's, and reaches machines over Cloud Relay with the account's short-lived
    /// access, which takes no token (`server_client/relay_access.rs`).
    pub desktop_tokens: BTreeMap<String, SyncedDesktopToken>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SyncedDesktopToken {
    pub device: String,
    pub token: String,
    pub fingerprint: String,
    /// When the machine issued it, in seconds since the epoch (0 before this was kept): the
    /// newest token for a machine wins wherever tokens meet, so a stale one never replaces it.
    #[serde(default)]
    pub issued_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncedPreferences {
    pub updated_at: i64,
    pub theme_mode: ThemeMode,
    pub light_theme: String,
    pub dark_theme: String,
    pub accent_color: AccentColor,
    pub project_grouping: ProjectGroupingMode,
    /// By the project's machine, as the vault names it, and its number there.
    pub project_grouping_overrides: BTreeMap<GroupKey, ProjectGroupingMode>,
    pub last_combined_grouping: ProjectGroupingMode,
    pub show_repository_owner: bool,
    pub text_size: f32,
    pub use_modifier_to_send: bool,
    pub show_thinking: bool,
    pub chats: bool,
    pub working_group: bool,
    pub snooze_options: Vec<SnoozeOption>,
    pub keep_snoozed: bool,
    pub favorite_models: Vec<FavoriteModel>,
    pub download_updates: bool,
    pub artifact_auto_open: ArtifactAutoOpen,
    pub usage_window: UsageWindow,
    pub play_sound_when_finished: PlaySound,
    pub play_sound_when_input_needed: PlaySound,
    pub sound_volume: f32,
    pub notify_when_unfocused: bool,
    pub notify_only_when_needed: bool,
    pub reduce_motion: ReduceMotion,
    pub thread_panel_order: Vec<String>,
    pub thread_panel_items: BTreeMap<String, bool>,
    pub thread_panel_parts: BTreeMap<String, ThreadPanelPart>,
    /// The machines Usage leaves out, as the vault names them.
    pub usage_hides_machines: BTreeSet<String>,
    pub stats_filters: StatsFilters,
}

impl Default for SyncedPreferences {
    fn default() -> Self {
        Self::from_settings(&AppSettings::default(), 0)
    }
}

impl SyncedPreferences {
    /// All but what's keyed by a machine, which [`capture_vault`] adds.
    pub fn from_settings(settings: &AppSettings, updated_at: i64) -> Self {
        Self {
            updated_at,
            theme_mode: settings.theme_mode,
            light_theme: settings.light_theme.clone(),
            dark_theme: settings.dark_theme.clone(),
            accent_color: settings.accent_color,
            project_grouping: settings.project_grouping,
            project_grouping_overrides: BTreeMap::new(),
            last_combined_grouping: settings.last_combined_grouping,
            show_repository_owner: settings.show_repository_owner,
            text_size: settings.text_size,
            use_modifier_to_send: settings.use_modifier_to_send,
            show_thinking: settings.show_thinking,
            chats: settings.chats,
            working_group: settings.working_group,
            snooze_options: settings.snooze_options.clone(),
            keep_snoozed: settings.keep_snoozed,
            favorite_models: settings.favorite_models.clone(),
            download_updates: settings.download_updates,
            artifact_auto_open: settings.artifact_auto_open,
            usage_window: settings.usage_window,
            play_sound_when_finished: settings.play_sound_when_finished,
            play_sound_when_input_needed: settings.play_sound_when_input_needed,
            sound_volume: settings.sound_volume,
            notify_when_unfocused: settings.notify_when_unfocused,
            notify_only_when_needed: settings.notify_only_when_needed,
            reduce_motion: settings.reduce_motion,
            thread_panel_order: settings.thread_panel_order.clone(),
            thread_panel_items: settings.thread_panel_items.clone(),
            thread_panel_parts: settings.thread_panel_parts.clone(),
            usage_hides_machines: BTreeSet::new(),
            stats_filters: settings.stats_filters.clone(),
        }
    }

    /// All but what's keyed by a machine, which [`apply_vault_to_settings`] does.
    pub fn apply_to(&self, settings: &mut AppSettings) {
        settings.theme_mode = self.theme_mode;
        settings.light_theme = self.light_theme.clone();
        settings.dark_theme = self.dark_theme.clone();
        settings.accent_color = self.accent_color;
        settings.project_grouping = self.project_grouping;
        settings.last_combined_grouping = self.last_combined_grouping;
        settings.show_repository_owner = self.show_repository_owner;
        settings.text_size = self.text_size;
        settings.use_modifier_to_send = self.use_modifier_to_send;
        settings.show_thinking = self.show_thinking;
        settings.chats = self.chats;
        settings.working_group = self.working_group;
        settings.snooze_options = self.snooze_options.clone();
        settings.keep_snoozed = self.keep_snoozed;
        settings.favorite_models = self.favorite_models.clone();
        settings.download_updates = self.download_updates;
        settings.artifact_auto_open = self.artifact_auto_open;
        settings.usage_window = self.usage_window;
        settings.play_sound_when_finished = self.play_sound_when_finished;
        settings.play_sound_when_input_needed = self.play_sound_when_input_needed;
        settings.sound_volume = self.sound_volume;
        settings.notify_when_unfocused = self.notify_when_unfocused;
        settings.notify_only_when_needed = self.notify_only_when_needed;
        settings.reduce_motion = self.reduce_motion;
        settings.thread_panel_order = self.thread_panel_order.clone();
        settings.thread_panel_items = self.thread_panel_items.clone();
        settings.thread_panel_parts = self.thread_panel_parts.clone();
        settings.stats_filters = self.stats_filters.clone();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncedSharedSetup {
    pub updated_at: i64,
    /// Without its `machines`, which are keyed by this device's numbers.
    pub shared: SharedMachineSettings,
    /// What each machine takes from Shared and was given, as the vault names it.
    pub machines: BTreeMap<String, MachineSharing>,
}

/// What a machine is given when it's new and has none of its own (`model_defaults.rs`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncedAgentDefaults {
    pub updated_at: i64,
    pub model_preferences: BTreeMap<AgentId, ModelPreferences>,
}

/// Stable deduplication key for a saved machine profile across devices.
pub(crate) fn machine_sync_key(profile: &MachineProfile) -> String {
    if let Some(id) = profile
        .machine_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        return format!("id:{id}");
    }
    if !profile.target.trim().is_empty() {
        return format!("ssh:{}", profile.target.trim());
    }
    if let Some(address) = profile.addresses.first() {
        return format!("addr:{address}");
    }
    format!("label:{}", profile.display_label())
}

/// Whether `profile` represents this desktop machine itself (so Desktop shouldn't add itself
/// as a remote machine when pulling a vault populated by a browser or another device).
pub(crate) fn is_self_machine(profile: &MachineProfile, local_machine_id: Option<&str>) -> bool {
    let Some(local_id) = local_machine_id.map(str::trim).filter(|id| !id.is_empty()) else {
        return false;
    };
    profile
        .machine_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|id| id == local_id)
}

/// What a device's [`SyncedPreferences`] hold that signing in doesn't ask about: when they
/// were read, and what changes just by using the app.
const NOT_ASKED_ABOUT: [&str; 4] = [
    "updated_at",
    "last_combined_grouping",
    "usage_hides_machines",
    "stats_filters",
];

/// Whether the cloud's preferences would replace one set on this device: neither the default
/// nor what the cloud has.
fn would_lose_a_preference(
    local: Option<&SyncedPreferences>,
    remote: Option<&SyncedPreferences>,
) -> bool {
    let fields = |preferences: &SyncedPreferences| match serde_json::to_value(preferences) {
        Ok(serde_json::Value::Object(fields)) => fields,
        _ => Default::default(),
    };
    let default = SyncedPreferences::default();
    let local = fields(local.unwrap_or(&default));
    let remote = fields(remote.unwrap_or(&default));
    let default = fields(&default);
    local
        .iter()
        .filter(|(name, _)| !NOT_ASKED_ABOUT.contains(&name.as_str()))
        .any(|(name, value)| default.get(name) != Some(value) && remote.get(name) != Some(value))
}

/// Whether signing in should prompt Merge / Use Cloud / Keep Local: true only when this device
/// has meaningful local machines or non-default settings not already matching the cloud vault.
pub(crate) fn needs_first_sync_choice(
    settings: &AppSettings,
    remote: &VaultPayload,
    local_machine_id: Option<&str>,
) -> bool {
    let remote_machine_keys: std::collections::HashSet<String> = remote
        .machines
        .as_ref()
        .map(|machines| machines.profiles.iter().map(machine_sync_key).collect())
        .unwrap_or_default();
    let has_local_only_machine = settings
        .machines
        .iter()
        .filter(|profile| !is_self_machine(profile, local_machine_id))
        .any(|profile| !remote_machine_keys.contains(&machine_sync_key(profile)));
    if has_local_only_machine {
        return true;
    }

    let local = capture_vault(settings, &SyncCategories::default(), None, local_machine_id);
    if would_lose_a_preference(local.preferences.as_ref(), remote.preferences.as_ref()) {
        return true;
    }

    let default = AppSettings::default();
    let shared = shared_without_machines(&settings.shared);
    shared != default.shared
        && remote
            .shared_setup
            .as_ref()
            .is_none_or(|setup| setup.shared != shared)
}

fn shared_without_machines(shared: &SharedMachineSettings) -> SharedMachineSettings {
    SharedMachineSettings {
        machines: BTreeMap::new(),
        ..shared.clone()
    }
}

/// This device's machines by the names the vault has for them, the ids their servers report.
struct MachineNames<'a> {
    this_machine: Option<&'a str>,
    profiles: &'a [MachineProfile],
}

impl MachineNames<'_> {
    fn name(&self, machine: MachineId) -> Option<&str> {
        match machine {
            MachineId::Local => self.this_machine,
            MachineId::Remote(id) => self
                .profiles
                .iter()
                .find(|profile| profile.id == id)?
                .machine_id
                .as_deref(),
        }
    }

    fn machine(&self, name: &str) -> Option<MachineId> {
        if self.this_machine == Some(name) {
            return Some(MachineId::Local);
        }
        self.profiles
            .iter()
            .find(|profile| profile.machine_id.as_deref() == Some(name))
            .map(|profile| MachineId::Remote(profile.id))
    }

    /// Whether it's one of this device's machines that the vault can't name yet, so what's
    /// kept for it is only here.
    fn is_unnamed(&self, machine: MachineId) -> bool {
        let is_known = match machine {
            MachineId::Local => true,
            MachineId::Remote(id) => self.profiles.iter().any(|profile| profile.id == id),
        };
        is_known && self.name(machine).is_none()
    }

    fn group(&self, key: &GroupKey) -> Option<GroupKey> {
        let project = key.project()?;
        let name = self.name(project.machine)?;
        Some(GroupKey(format!("{name}/{}", project.project.0)))
    }

    fn group_here(&self, key: &GroupKey) -> Option<GroupKey> {
        let (name, project) = key.0.rsplit_once('/')?;
        Some(GroupKey::of_project(ProjectKey {
            machine: self.machine(name)?,
            project: projects::ProjectId(project.parse().ok()?),
        }))
    }
}

/// The id of the computer the app runs on: as its server says now (`live`), or as it last did.
fn this_machine_id(settings: &AppSettings, live: Option<&str>) -> Option<String> {
    live.map(str::to_string)
        .or_else(|| settings.account.this_machine_id.clone())
}

/// `profiles` as the vault keeps them: each machine once, in the order of their keys, numbered
/// from 1. A machine saved twice (over SSH and from Found) is one, with both ways to it.
fn in_vault_order(profiles: impl IntoIterator<Item = MachineProfile>) -> Vec<MachineProfile> {
    let mut by_key: BTreeMap<String, MachineProfile> = BTreeMap::new();
    for profile in profiles {
        match by_key.entry(machine_sync_key(&profile)) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(profile);
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let kept = entry.get_mut();
                if kept.target.trim().is_empty() {
                    kept.target = profile.target;
                }
                for address in profile.addresses {
                    if !kept.addresses.contains(&address) {
                        kept.addresses.push(address);
                    }
                }
            }
        }
    }
    by_key
        .into_values()
        .zip(1..)
        .map(|(profile, id)| MachineProfile { id, ..profile })
        .collect()
}

/// Whether both are the same machine: by the ids their servers report, or while one hasn't
/// learned it, by how they're reached.
fn is_same_machine(one: &MachineProfile, other: &MachineProfile) -> bool {
    let id = |profile: &MachineProfile| {
        profile
            .machine_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
    };
    if let (Some(one), Some(other)) = (id(one), id(other)) {
        return one == other;
    }
    let (one_target, other_target) = (one.target.trim(), other.target.trim());
    if !one_target.is_empty() && !other_target.is_empty() {
        return one_target == other_target;
    }
    if one.addresses.is_empty() || other.addresses.is_empty() {
        return machine_sync_key(one) == machine_sync_key(other);
    }
    one.addresses
        .iter()
        .any(|address| other.addresses.contains(address))
}

/// This device's side of a sync: the settings as the vault keeps them, without the device
/// tokens, which are in a file of their own. A category switched off is left out.
///
/// What the vault says of machines this device doesn't have isn't in it, and neither is it in
/// [`AccountSync::base`], which is captured the same way: so it never reads as removed here.
pub(crate) fn capture_vault(
    settings: &AppSettings,
    categories: &SyncCategories,
    agent_defaults: Option<SyncedAgentDefaults>,
    live_machine_id: Option<&str>,
) -> VaultPayload {
    let this_machine = this_machine_id(settings, live_machine_id);
    let names = MachineNames {
        this_machine: this_machine.as_deref(),
        profiles: &settings.machines,
    };
    VaultPayload {
        version: VAULT_VERSION,
        machines: categories.machines.then(|| SyncedMachines {
            profiles: in_vault_order(
                settings
                    .machines
                    .iter()
                    .filter(|profile| !is_self_machine(profile, this_machine.as_deref()))
                    .chain(&settings.account.this_machine)
                    .cloned(),
            ),
            ..SyncedMachines::default()
        }),
        preferences: categories.preferences.then(|| SyncedPreferences {
            project_grouping_overrides: settings
                .project_grouping_overrides
                .iter()
                .filter_map(|(key, mode)| Some((names.group(key)?, *mode)))
                .collect(),
            usage_hides_machines: settings
                .usage_filters
                .machines
                .hidden()
                .filter_map(|machine| names.name(*machine).map(str::to_string))
                .collect(),
            ..SyncedPreferences::from_settings(settings, 0)
        }),
        shared_setup: categories.shared_setup.then(|| SyncedSharedSetup {
            updated_at: 0,
            shared: shared_without_machines(&settings.shared),
            machines: settings
                .shared
                .machines
                .iter()
                .filter_map(|(slug, sharing)| {
                    let name = names.name(MachineId::from_slug(slug)?)?;
                    Some((name.to_string(), sharing.clone()))
                })
                .collect(),
        }),
        agent_defaults: agent_defaults.filter(|_| categories.agent_defaults),
    }
}

/// Brings the vault into the settings. Machines keep the numbers they have here, which
/// everything else on this device names them by, and new ones get the next free.
pub(crate) fn apply_vault_to_settings(
    vault: &VaultPayload,
    settings: &mut AppSettings,
    categories: &SyncCategories,
    live_machine_id: Option<&str>,
) {
    let this_machine = this_machine_id(settings, live_machine_id);
    if categories.machines
        && let Some(machines) = &vault.machines
    {
        let is_this_machine =
            |profile: &&MachineProfile| is_self_machine(profile, this_machine.as_deref());
        if this_machine.is_some() {
            settings.account.this_machine = machines.profiles.iter().find(is_this_machine).cloned();
        }
        let mut incoming: Vec<&MachineProfile> = machines
            .profiles
            .iter()
            .filter(|profile| !is_this_machine(profile))
            .collect();
        let mut next_id = settings
            .machines
            .iter()
            .map(|profile| profile.id)
            .max()
            .map_or(1, |id| id + 1);
        let mut profiles = Vec::new();
        for saved in &settings.machines {
            if let Some(index) = incoming
                .iter()
                .position(|profile| is_same_machine(profile, saved))
            {
                profiles.push(MachineProfile {
                    id: saved.id,
                    ..incoming.remove(index).clone()
                });
            }
        }
        for profile in incoming {
            profiles.push(MachineProfile {
                id: next_id,
                ..profile.clone()
            });
            next_id += 1;
        }
        settings.machines = profiles;
    }

    let names = MachineNames {
        this_machine: this_machine.as_deref(),
        profiles: &settings.machines,
    };
    // What's kept for a machine the vault can't name yet stays; the rest is as the vault says.
    let mut overrides = settings.project_grouping_overrides.clone();
    overrides.retain(|key, _| {
        key.project()
            .is_some_and(|project| names.is_unnamed(project.machine))
    });
    let mut hidden = settings.usage_filters.machines.clone();
    for machine in settings.usage_filters.machines.hidden() {
        if !names.is_unnamed(*machine) {
            hidden.set_shown(machine, true);
        }
    }
    let mut sharing = settings.shared.machines.clone();
    sharing.retain(|slug, _| {
        MachineId::from_slug(slug).is_some_and(|machine| names.is_unnamed(machine))
    });
    if let Some(preferences) = &vault.preferences {
        overrides.extend(
            preferences
                .project_grouping_overrides
                .iter()
                .filter_map(|(key, mode)| Some((names.group_here(key)?, *mode))),
        );
        for machine in &preferences.usage_hides_machines {
            if let Some(machine) = names.machine(machine) {
                hidden.set_shown(&machine, false);
            }
        }
    }
    if let Some(shared_setup) = &vault.shared_setup {
        sharing.extend(
            shared_setup
                .machines
                .iter()
                .filter_map(|(name, sharing)| Some((names.machine(name)?.slug(), sharing.clone()))),
        );
    }

    if categories.preferences
        && let Some(preferences) = &vault.preferences
    {
        preferences.apply_to(settings);
        settings.project_grouping_overrides = overrides;
        settings.usage_filters.machines = hidden;
    }
    if categories.shared_setup
        && let Some(shared_setup) = &vault.shared_setup
    {
        settings.shared = SharedMachineSettings {
            machines: sharing,
            ..shared_setup.shared.clone()
        };
    }
}
