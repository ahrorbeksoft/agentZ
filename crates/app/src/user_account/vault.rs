//! Plaintext vault schema and section-level merge rules (`design/user-account`, topics 4 & 5).
//!
//! Serialized to JSON and AES-256-GCM encrypted before leaving the client.

use std::collections::BTreeMap;

use agentz_protocol::agents::AgentId;
use agentz_protocol::artifacts::DesignDefaults;
use agentz_protocol::models::{FavoriteModel, ModelPreferences};
use serde::{Deserialize, Serialize};

use crate::app_settings::{
    AppSettings, ArtifactAutoOpen, MachineProfile, PlaySound, SavedLayout, SubthreadOpenTarget,
    ThemeMode, ThreadPanelPart, UsageWindow,
};
use crate::machines::{GroupKey, ProjectGroupingMode};
use crate::shared_settings::{
    SharedAutoArchive, SharedGeneralSettings, SharedMachineSettings, SharedSubthreads,
};
use crate::stats_view::StatsFilters;
use crate::theme_colors::AccentColor;
use crate::usage_view::UsageFilters;

pub(crate) const VAULT_VERSION: u32 = 1;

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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncedMachines {
    pub updated_at: i64,
    pub profiles: Vec<MachineProfile>,
    /// Machine keys removed on any device (`machine_id`, SSH target, or primary address -> unix secs).
    pub removed: BTreeMap<String, i64>,
    /// Desktop `machine-tokens.json` entries keyed by server `machine_id`.
    pub desktop_tokens: BTreeMap<String, SyncedDesktopToken>,
    /// Web `localStorage` device tokens keyed by server address.
    pub web_tokens: BTreeMap<String, SyncedWebToken>,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SyncedWebToken {
    pub device: String,
    pub token: String,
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
    pub project_grouping_overrides: BTreeMap<GroupKey, ProjectGroupingMode>,
    pub last_combined_grouping: ProjectGroupingMode,
    pub show_repository_owner: bool,
    pub text_size: f32,
    pub saved_layouts: Vec<SavedLayout>,
    pub use_modifier_to_send: bool,
    pub show_thinking: bool,
    pub chats: bool,
    pub working_group: bool,
    pub subthread_open_target: SubthreadOpenTarget,
    pub favorite_models: Vec<FavoriteModel>,
    pub download_updates: bool,
    pub artifact_auto_open: ArtifactAutoOpen,
    pub usage_window: UsageWindow,
    pub play_sound_when_finished: PlaySound,
    pub play_sound_when_input_needed: PlaySound,
    pub sound_volume: f32,
    pub notify_when_unfocused: bool,
    pub reduce_motion: bool,
    pub thread_panel_order: Vec<String>,
    pub thread_panel_items: BTreeMap<String, bool>,
    pub thread_panel_parts: BTreeMap<String, ThreadPanelPart>,
    pub usage_filters: UsageFilters,
    pub stats_filters: StatsFilters,
}

impl Default for SyncedPreferences {
    fn default() -> Self {
        Self::from_settings(&AppSettings::default(), 0)
    }
}

impl SyncedPreferences {
    pub fn from_settings(settings: &AppSettings, updated_at: i64) -> Self {
        Self {
            updated_at,
            theme_mode: settings.theme_mode,
            light_theme: settings.light_theme.clone(),
            dark_theme: settings.dark_theme.clone(),
            accent_color: settings.accent_color,
            project_grouping: settings.project_grouping,
            project_grouping_overrides: settings.project_grouping_overrides.clone(),
            last_combined_grouping: settings.last_combined_grouping,
            show_repository_owner: settings.show_repository_owner,
            text_size: settings.text_size,
            saved_layouts: settings.saved_layouts.clone(),
            use_modifier_to_send: settings.use_modifier_to_send,
            show_thinking: settings.show_thinking,
            chats: settings.chats,
            working_group: settings.working_group,
            subthread_open_target: settings.subthread_open_target,
            favorite_models: settings.favorite_models.clone(),
            download_updates: settings.download_updates,
            artifact_auto_open: settings.artifact_auto_open,
            usage_window: settings.usage_window,
            play_sound_when_finished: settings.play_sound_when_finished,
            play_sound_when_input_needed: settings.play_sound_when_input_needed,
            sound_volume: settings.sound_volume,
            notify_when_unfocused: settings.notify_when_unfocused,
            reduce_motion: settings.reduce_motion,
            thread_panel_order: settings.thread_panel_order.clone(),
            thread_panel_items: settings.thread_panel_items.clone(),
            thread_panel_parts: settings.thread_panel_parts.clone(),
            usage_filters: settings.usage_filters.clone(),
            stats_filters: settings.stats_filters.clone(),
        }
    }

    pub fn apply_to(&self, settings: &mut AppSettings) {
        settings.theme_mode = self.theme_mode;
        settings.light_theme = self.light_theme.clone();
        settings.dark_theme = self.dark_theme.clone();
        settings.accent_color = self.accent_color;
        settings.project_grouping = self.project_grouping;
        settings.project_grouping_overrides = self.project_grouping_overrides.clone();
        settings.last_combined_grouping = self.last_combined_grouping;
        settings.show_repository_owner = self.show_repository_owner;
        settings.text_size = self.text_size;
        settings.saved_layouts = self.saved_layouts.clone();
        settings.use_modifier_to_send = self.use_modifier_to_send;
        settings.show_thinking = self.show_thinking;
        settings.chats = self.chats;
        settings.working_group = self.working_group;
        settings.subthread_open_target = self.subthread_open_target;
        settings.favorite_models = self.favorite_models.clone();
        settings.download_updates = self.download_updates;
        settings.artifact_auto_open = self.artifact_auto_open;
        settings.usage_window = self.usage_window;
        settings.play_sound_when_finished = self.play_sound_when_finished;
        settings.play_sound_when_input_needed = self.play_sound_when_input_needed;
        settings.sound_volume = self.sound_volume;
        settings.notify_when_unfocused = self.notify_when_unfocused;
        settings.reduce_motion = self.reduce_motion;
        settings.thread_panel_order = self.thread_panel_order.clone();
        settings.thread_panel_items = self.thread_panel_items.clone();
        settings.thread_panel_parts = self.thread_panel_parts.clone();
        settings.usage_filters = self.usage_filters.clone();
        settings.stats_filters = self.stats_filters.clone();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncedSharedSetup {
    pub updated_at: i64,
    pub shared: SharedMachineSettings,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SyncedAgentDefaults {
    pub updated_at: i64,
    pub model_preferences: BTreeMap<AgentId, ModelPreferences>,
    pub general: SharedGeneralSettings,
    pub subthreads: SharedSubthreads,
    pub auto_archive: SharedAutoArchive,
    pub design_defaults: DesignDefaults,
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

    let default = AppSettings::default();
    let has_divergent_prefs = match &remote.preferences {
        Some(prefs) => {
            (settings.theme_mode != default.theme_mode && settings.theme_mode != prefs.theme_mode)
                || (settings.dark_theme != default.dark_theme
                    && settings.dark_theme != prefs.dark_theme)
                || (settings.light_theme != default.light_theme
                    && settings.light_theme != prefs.light_theme)
                || (settings.accent_color != default.accent_color
                    && settings.accent_color != prefs.accent_color)
                || (!settings.favorite_models.is_empty()
                    && settings.favorite_models != prefs.favorite_models)
                || (!settings.saved_layouts.is_empty()
                    && settings.saved_layouts != prefs.saved_layouts)
        }
        None => {
            settings.theme_mode != default.theme_mode
                || settings.dark_theme != default.dark_theme
                || settings.light_theme != default.light_theme
                || settings.accent_color != default.accent_color
                || !settings.favorite_models.is_empty()
                || !settings.saved_layouts.is_empty()
        }
    };
    if has_divergent_prefs {
        return true;
    }

    settings.shared != default.shared
        && remote
            .shared_setup
            .as_ref()
            .is_none_or(|setup| setup.shared != settings.shared)
}

pub(crate) fn load_local_desktop_tokens() -> BTreeMap<String, SyncedDesktopToken> {
    #[cfg(not(target_family = "wasm"))]
    {
        crate::server_client::network::load_tokens()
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
    {
        BTreeMap::new()
    }
}

pub(crate) fn load_local_web_tokens() -> BTreeMap<String, SyncedWebToken> {
    #[cfg(target_family = "wasm")]
    {
        crate::web_storage::all_tokens()
            .unwrap_or_default()
            .into_iter()
            .map(|(address, kept)| {
                (
                    address,
                    SyncedWebToken {
                        device: kept.device,
                        token: kept.token,
                        issued_at: kept.issued_at,
                    },
                )
            })
            .collect()
    }
    #[cfg(not(target_family = "wasm"))]
    {
        BTreeMap::new()
    }
}

pub(crate) fn apply_vault_tokens(vault: &VaultPayload, categories: &SyncCategories) {
    if !categories.machines {
        return;
    }
    let Some(machines) = &vault.machines else {
        return;
    };
    #[cfg(not(target_family = "wasm"))]
    {
        use crate::server_client::network::{KeptToken, load_tokens, save_tokens_map};
        use agentz_protocol::network::DeviceId;

        let mut merged = load_tokens().unwrap_or_default();
        let mut changed = false;
        for (machine_id, token) in &machines.desktop_tokens {
            let kept = KeptToken {
                device: DeviceId(token.device.clone()),
                token: token.token.clone(),
                fingerprint: token.fingerprint.clone(),
                issued_at: token.issued_at,
            };
            // One this device got after the vault's stays, and goes up with the next push.
            if merged
                .get(machine_id)
                .is_none_or(|local| local != &kept && local.issued_at <= kept.issued_at)
            {
                merged.insert(machine_id.clone(), kept);
                changed = true;
            }
        }
        if changed && let Err(error) = save_tokens_map(&merged) {
            log::error!("failed to save synced machine tokens: {error:#}");
        }
    }
    #[cfg(target_family = "wasm")]
    {
        use crate::web_storage::{DeviceToken, all_tokens, replace_tokens};

        let mut merged = all_tokens().unwrap_or_default();
        let mut changed = false;
        for (address, token) in &machines.web_tokens {
            let kept = DeviceToken {
                device: token.device.clone(),
                token: token.token.clone(),
                issued_at: token.issued_at,
            };
            // One this browser got after the vault's stays, and goes up with the next push.
            if merged
                .get(address)
                .is_none_or(|local| local != &kept && local.issued_at <= kept.issued_at)
            {
                merged.insert(address.clone(), kept);
                changed = true;
            }
        }
        // Also derive browser tokens from desktop tokens for any synced machine address when
        // no browser-specific token exists yet.
        for profile in &machines.profiles {
            let Some(machine_id) = profile.machine_id.as_deref() else {
                continue;
            };
            let Some(desktop) = machines.desktop_tokens.get(machine_id) else {
                continue;
            };
            for address in &profile.addresses {
                if !merged.contains_key(address) {
                    merged.insert(
                        address.clone(),
                        DeviceToken {
                            device: desktop.device.clone(),
                            token: desktop.token.clone(),
                            issued_at: desktop.issued_at,
                        },
                    );
                    changed = true;
                }
            }
        }
        if changed && let Err(error) = replace_tokens(&merged) {
            log::error!("failed to save synced browser tokens: {error:#}");
        }
    }
}

/// Captures a local vault snapshot for upload (preserving any untouched remote tokens from the
/// opposite platform and this desktop machine's own remote profile so other devices keep it).
pub(crate) fn capture_local_vault(
    settings: &AppSettings,
    categories: &SyncCategories,
    agent_defaults: Option<SyncedAgentDefaults>,
    removed_machines: &BTreeMap<String, i64>,
    previous_remote: Option<&VaultPayload>,
    local_machine_id: Option<&str>,
    now: i64,
) -> VaultPayload {
    let machines = if categories.machines {
        // A token kept here goes up only when it's newer than the vault's: a device that
        // missed a machine's new token (its relay enabled again) mustn't put back the old one,
        // which the machine no longer takes.
        let desktop_tokens = newest_tokens(
            previous_remote
                .and_then(|v| v.machines.as_ref())
                .map(|m| m.desktop_tokens.clone())
                .unwrap_or_default(),
            load_local_desktop_tokens(),
            |token| token.issued_at,
        );
        let web_tokens = newest_tokens(
            previous_remote
                .and_then(|v| v.machines.as_ref())
                .map(|m| m.web_tokens.clone())
                .unwrap_or_default(),
            load_local_web_tokens(),
            |token| token.issued_at,
        );

        let mut profiles: Vec<MachineProfile> = settings
            .machines
            .iter()
            .filter(|profile| !is_self_machine(profile, local_machine_id))
            .cloned()
            .collect();
        if let Some(local_id) = local_machine_id
            && let Some(remote_machines) = previous_remote.and_then(|v| v.machines.as_ref())
        {
            for profile in &remote_machines.profiles {
                if is_self_machine(profile, Some(local_id)) {
                    profiles.push(profile.clone());
                }
            }
        }

        let self_key = local_machine_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(|id| format!("id:{id}"));
        let removed: BTreeMap<String, i64> = removed_machines
            .iter()
            .filter(|(key, _)| self_key.as_deref() != Some(key.as_str()))
            .map(|(key, &ts)| (key.clone(), ts))
            .collect();

        Some(SyncedMachines {
            updated_at: now,
            profiles,
            removed,
            desktop_tokens,
            web_tokens,
        })
    } else {
        previous_remote.and_then(|v| v.machines.clone())
    };

    let preferences = if categories.preferences {
        Some(SyncedPreferences::from_settings(settings, now))
    } else {
        previous_remote.and_then(|v| v.preferences.clone())
    };

    let shared_setup = if categories.shared_setup {
        Some(SyncedSharedSetup {
            updated_at: now,
            shared: settings.shared.clone(),
        })
    } else {
        previous_remote.and_then(|v| v.shared_setup.clone())
    };

    let agent_defaults = if categories.agent_defaults {
        agent_defaults.or_else(|| previous_remote.and_then(|v| v.agent_defaults.clone()))
    } else {
        previous_remote.and_then(|v| v.agent_defaults.clone())
    };

    VaultPayload {
        version: VAULT_VERSION,
        machines,
        preferences,
        shared_setup,
        agent_defaults,
    }
}

/// Merges a local vault with a remote vault section-by-section so concurrent edits across
/// devices don't clobber each other (`design/user-account`, topic 5 B).
pub(crate) fn merge_vaults(local: &VaultPayload, remote: &VaultPayload) -> VaultPayload {
    VaultPayload {
        version: VAULT_VERSION,
        machines: merge_machines(local.machines.as_ref(), remote.machines.as_ref()),
        preferences: newest_by(
            local.preferences.as_ref(),
            remote.preferences.as_ref(),
            |p| p.updated_at,
        ),
        shared_setup: newest_by(
            local.shared_setup.as_ref(),
            remote.shared_setup.as_ref(),
            |s| s.updated_at,
        ),
        agent_defaults: newest_by(
            local.agent_defaults.as_ref(),
            remote.agent_defaults.as_ref(),
            |d| d.updated_at,
        ),
    }
}

fn newest_by<T: Clone>(local: Option<&T>, remote: Option<&T>, ts: impl Fn(&T) -> i64) -> Option<T> {
    match (local, remote) {
        (Some(l), Some(r)) => Some(if ts(l) >= ts(r) { l.clone() } else { r.clone() }),
        (Some(l), None) => Some(l.clone()),
        (None, Some(r)) => Some(r.clone()),
        (None, None) => None,
    }
}

fn merge_machines(
    local: Option<&SyncedMachines>,
    remote: Option<&SyncedMachines>,
) -> Option<SyncedMachines> {
    let (local, remote) = match (local, remote) {
        (Some(l), Some(r)) => (l, r),
        (Some(l), None) => return Some(l.clone()),
        (None, Some(r)) => return Some(r.clone()),
        (None, None) => return None,
    };

    let mut removed = remote.removed.clone();
    for (key, &ts) in &local.removed {
        removed
            .entry(key.clone())
            .and_modify(|existing| *existing = (*existing).max(ts))
            .or_insert(ts);
    }

    let mut by_key: BTreeMap<String, MachineProfile> = BTreeMap::new();
    let local_newer = local.updated_at >= remote.updated_at;
    let (first, second) = if local_newer {
        (remote, local)
    } else {
        (local, remote)
    };

    for source in [first, second] {
        for profile in &source.profiles {
            let key = machine_sync_key(profile);
            if removed
                .get(&key)
                .is_some_and(|&removed_at| removed_at > source.updated_at)
            {
                continue;
            }
            by_key
                .entry(key)
                .and_modify(|existing| merge_machine_profile(existing, profile))
                .or_insert_with(|| profile.clone());
        }
    }

    // Re-assign clean sequential local IDs while keeping existing local IDs where possible.
    let mut profiles: Vec<MachineProfile> = by_key.into_values().collect();
    let mut next_id = profiles.iter().map(|m| m.id).max().unwrap_or(0) + 1;
    let mut seen_ids = std::collections::HashSet::new();
    for profile in &mut profiles {
        if profile.id == 0 || !seen_ids.insert(profile.id) {
            profile.id = next_id;
            seen_ids.insert(next_id);
            next_id += 1;
        }
    }

    let desktop_tokens = newest_tokens(
        first.desktop_tokens.clone(),
        second.desktop_tokens.clone(),
        |token| token.issued_at,
    );
    let web_tokens = newest_tokens(
        first.web_tokens.clone(),
        second.web_tokens.clone(),
        |token| token.issued_at,
    );

    Some(SyncedMachines {
        updated_at: local.updated_at.max(remote.updated_at),
        profiles,
        removed,
        desktop_tokens,
        web_tokens,
    })
}

/// `base`'s tokens with `incoming`'s added, an incoming one replacing `base`'s for the same
/// machine only when the machine issued it later.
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

fn merge_machine_profile(target: &mut MachineProfile, incoming: &MachineProfile) {
    if !incoming.label.trim().is_empty() {
        target.label = incoming.label.clone();
    }
    if !incoming.target.trim().is_empty() {
        target.target = incoming.target.clone();
    }
    if incoming.machine_id.is_some() {
        target.machine_id = incoming.machine_id.clone();
    }
    for address in &incoming.addresses {
        if !target.addresses.contains(address) {
            target.addresses.push(address.clone());
        }
    }
    target.enabled = incoming.enabled;
}

pub(crate) fn apply_vault_to_settings(
    vault: &VaultPayload,
    settings: &mut AppSettings,
    categories: &SyncCategories,
    local_machine_id: Option<&str>,
) {
    if categories.machines
        && let Some(machines) = &vault.machines
    {
        settings.machines = machines
            .profiles
            .iter()
            .filter(|profile| !is_self_machine(profile, local_machine_id))
            .cloned()
            .collect();
    }
    if categories.preferences
        && let Some(preferences) = &vault.preferences
    {
        preferences.apply_to(settings);
    }
    if categories.shared_setup
        && let Some(shared_setup) = &vault.shared_setup
    {
        settings.shared = shared_setup.shared.clone();
    }
}
