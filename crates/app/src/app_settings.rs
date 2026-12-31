//! App-wide preferences, saved as JSON in the data directory: the theme, picked the way Zed
//! picks it (a mode, plus one theme for light appearance and one for dark), the saved machines,
//! which projects the sidebar shows, and what the Usage and Stats sheets show.
//!
//! Agent settings belong to each machine's server; its client keeps the app's copy.

use std::path::PathBuf;
use std::sync::Arc;

use agentz_client::routes::{Route, RouteKind};
use agentz_protocol::models::FavoriteModel;
use anyhow::Result;
use gpui::{App, AppContext as _, Context, Entity, Global, Task, WindowAppearance};
use serde::{Deserialize, Serialize};
use theme::{ActiveTheme as _, Appearance, GlobalTheme, ThemeRegistry};
use util::ResultExt as _;

use crate::machines::{GroupKey, MachineId, ProjectGroupingMode, Scope};
use crate::shared_settings::{MachineSharing, SharedMachineSettings};
use crate::stats_view::StatsFilters;
use crate::theme_colors::{AccentColor, DARK_SURFACES, LIGHT_SURFACES, surface_or_default};
use crate::usage_view::UsageFilters;

mod dictation;
mod other_tabs;
mod panels;
mod reduce_motion;
mod snooze;
pub use dictation::*;
pub use panels::*;
pub use reduce_motion::ReduceMotion;
pub use snooze::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Follow macOS's light or dark appearance.
    #[default]
    System,
    Light,
    Dark,
}

/// Zed's `PlaySoundWhenAgentDone`, set for each sound, with a choice for another app in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaySound {
    Never,
    /// While the user can't see the agent: another thread or Settings is open, or another app
    /// is in front. Zed's `when_hidden`, which older settings files still say.
    #[serde(alias = "when_hidden")]
    WhenInAnotherThread,
    /// Only while another app is in front.
    WhenInAnotherApp,
    Always,
}

/// When publishing an artifact opens its page in the browser (`design/artifacts`, topic 3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactAutoOpen {
    /// While the thread that published it is on screen and agentZ is in front.
    #[default]
    WhenInThread,
    /// Every artifact's first publish.
    FirstPublish,
    Never,
}

impl ArtifactAutoOpen {
    pub const ALL: [Self; 3] = [Self::WhenInThread, Self::FirstPublish, Self::Never];

    pub fn label(self) -> &'static str {
        match self {
            Self::WhenInThread => "When I'm in the thread",
            Self::FirstPublish => "On a page's first publish",
            Self::Never => "Never",
        }
    }
}

/// Where in the thread panel a block the user placed sits: its top part, or pinned to its
/// foot. Lineage and Chats always take the room between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadPanelPart {
    Top,
    Bottom,
}

/// Which of an account's usage windows the composer's gauge shows, in a tab of the side panel
/// and in a phone's Thread settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageWindow {
    /// The shortest window, the 5-hour one, unless a longer window is
    /// used up: nothing works until that one resets, so it shows instead.
    #[default]
    Session,
    /// Whichever window has the least left.
    Tightest,
}

impl UsageWindow {
    pub const ALL: [Self; 2] = [Self::Session, Self::Tightest];

    pub fn label(self) -> &'static str {
        match self {
            Self::Session => "5-hour",
            Self::Tightest => "Lowest",
        }
    }
}

/// How long a thread may go without activity before it's archived, which each machine's server
/// does while the app is closed too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoArchive {
    #[default]
    Never,
    AfterOneDay,
    AfterThreeDays,
    AfterOneWeek,
}

impl AutoArchive {
    pub const ALL: [Self; 4] = [
        Self::Never,
        Self::AfterOneDay,
        Self::AfterThreeDays,
        Self::AfterOneWeek,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "Never",
            Self::AfterOneDay => "After a day",
            Self::AfterThreeDays => "After 3 days",
            Self::AfterOneWeek => "After a week",
        }
    }

    /// What the server is given: the days of inactivity.
    pub fn days(self) -> Option<u32> {
        match self {
            Self::Never => None,
            Self::AfterOneDay => Some(1),
            Self::AfterThreeDays => Some(3),
            Self::AfterOneWeek => Some(7),
        }
    }

    /// Label for any server day count, including custom ones set outside the dropdown.
    pub fn days_label(days: Option<u32>) -> String {
        match days {
            None => Self::Never.label().to_string(),
            Some(1) => Self::AfterOneDay.label().to_string(),
            Some(3) => Self::AfterThreeDays.label().to_string(),
            Some(7) => Self::AfterOneWeek.label().to_string(),
            Some(days) => format!("After {days} days"),
        }
    }
}

impl PlaySound {
    pub const ALL: [Self; 4] = [
        Self::Never,
        Self::WhenInAnotherThread,
        Self::WhenInAnotherApp,
        Self::Always,
    ];

    /// `is_visible` is whether the user can see the agent, and `is_window_active` whether
    /// agentZ is in front.
    pub fn should_play(self, is_visible: bool, is_window_active: bool) -> bool {
        match self {
            Self::Never => false,
            Self::WhenInAnotherThread => !is_visible,
            Self::WhenInAnotherApp => !is_window_active,
            Self::Always => true,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => "Never",
            Self::WhenInAnotherThread => "When in another thread",
            Self::WhenInAnotherApp => "When in another app",
            Self::Always => "Always",
        }
    }
}

/// A machine reached over SSH (herdr's saved endpoints). No secrets: authentication stays with
/// OpenSSH.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineProfile {
    pub id: u64,
    /// The name shown for it. Empty shows the target.
    #[serde(default)]
    pub label: String,
    /// What to give `ssh`: a host, an alias from `~/.ssh/config`, `user@host`, or
    /// `ssh://user@host:port`. Empty for a machine added from Found, reached over the network
    /// alone.
    pub target: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// The id its server reports, learned as it connects: routes found on the network are
    /// matched to it by this (design/network-access, round topic 1 A).
    #[serde(default)]
    pub machine_id: Option<String>,
    /// Where it was paired over the network (`host:port`), tried when nothing finds it there.
    #[serde(default)]
    pub addresses: Vec<String>,
    /// Where its server said it also listens, learned while connected (`design/connections`,
    /// topic 7 D): this network's addresses, its tailnet name, its relay host.
    #[serde(default)]
    pub learned_addresses: Vec<String>,
    /// Its own route order, once its routes were reordered (topic 4 B); `None` follows
    /// [`AppSettings::route_order`].
    #[serde(default)]
    pub route_order: Option<Vec<RouteKind>>,
    /// The one route it's held on (topic 3 C, Use Only This); the others aren't tried.
    #[serde(default)]
    pub pinned_route: Option<SavedRoute>,
    /// Routes switched off (topic 8 B): listed, dimmed and never tried.
    #[serde(default)]
    pub routes_off: Vec<SavedRoute>,
}

/// A route as a machine's settings name it: its kind and what's connected to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SavedRoute {
    pub kind: RouteKind,
    pub address: String,
}

impl SavedRoute {
    pub fn of(route: &Route) -> Self {
        Self {
            kind: route.kind,
            address: route.address.clone(),
        }
    }

    pub fn is(&self, route: &Route) -> bool {
        self.kind == route.kind && self.address == route.address
    }
}

impl MachineProfile {
    pub fn display_label(&self) -> String {
        if !self.label.trim().is_empty() {
            self.label.trim().to_string()
        } else if self.target.is_empty() {
            self.addresses.first().cloned().unwrap_or_default()
        } else {
            self.target.clone()
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub theme_mode: ThemeMode,
    pub light_theme: String,
    pub dark_theme: String,
    /// Independent accent paired with the curated surface themes (`design/app-redesign` 2 B).
    pub accent_color: AccentColor,
    pub machines: Vec<MachineProfile>,
    pub scope: Scope,
    /// The machines whose threads the sidebar lists, picked under the project picker's
    /// Machines (`design/upstream-features` topic 3 A).
    #[serde(default)]
    pub(crate) thread_machines: crate::sheet_header::MachineFilter,
    /// The sidebar search's recent queries, newest first (topic 4 A): this device's, as
    /// t3code keeps them in the browser's storage.
    #[serde(default)]
    pub recent_searches: Vec<String>,
    /// How checkouts of one repository are combined in the projects list.
    pub project_grouping: ProjectGroupingMode,
    /// Per project (by [`GroupKey::of_project`]), in place of `project_grouping`.
    pub project_grouping_overrides: std::collections::BTreeMap<GroupKey, ProjectGroupingMode>,
    /// The combining mode General's switch turns back on.
    pub last_combined_grouping: ProjectGroupingMode,
    /// Combined projects named by their repository show it as `owner/repo`, as t3code does,
    /// rather than just `repo`.
    pub show_repository_owner: bool,
    /// The size of the app's text in pixels, which Cmd-+ and Cmd-- step and Settings ›
    /// Appearance sets (`text_size`): everything else, code and terminals included, keeps its
    /// size relative to it.
    pub text_size: f32,
    /// The sidebar was hidden with Cmd-B.
    pub is_sidebar_hidden: bool,
    /// Zed's `agent.use_modifier_to_send`: Cmd-Enter sends and Enter makes a new line.
    pub use_modifier_to_send: bool,
    /// The agent's thoughts show in threads, each a row that opens to it. Off, they're hidden.
    pub show_thinking: bool,
    /// Chats show among the sidebar's threads, in the project picker, New Chat and search. Off,
    /// they're hidden and kept.
    pub chats: bool,
    /// The sidebar groups the threads whose agents are working under Working, t3code's Working
    /// shelf. Off by default, as there.
    pub working_group: bool,
    /// What every snooze menu lists (`snooze/options.rs`).
    pub snooze_options: Vec<SnoozeOption>,
    /// A message sent to a snoozed thread leaves it snoozed, until its time or until it needs
    /// the user. Off, sending wakes it.
    pub keep_snoozed: bool,
    /// Every favorite model, across agents, in the order of the picker's Favorites and of
    /// ⌘1–⌘9 (`design/model-picker`, topic 6 A).
    #[serde(default)]
    pub favorite_models: Vec<FavoriteModel>,
    /// The app checks GitHub for a new release hourly and downloads it, ready for Update
    /// (`design/updates/` topics 1 A and 5 D). Off, it checks only when asked.
    pub download_updates: bool,
    /// When a published artifact's page opens in the browser.
    pub artifact_auto_open: ArtifactAutoOpen,
    /// Which of an account's windows the composer's usage gauge shows.
    pub usage_window: UsageWindow,
    /// Dictation: its shortcut and mode, languages, finish, sounds, microphone and clean-up.
    pub dictation: DictationSettings,
    /// The thread panel docked or as a card (`design/panels`, topic 2 A).
    pub thread_panel: ThreadPanelStyle,
    /// Whose widths the thread panel and Changes keep (`design/panels`, topic 5).
    pub panel_widths: PanelWidths,
    pub play_sound_when_finished: PlaySound,
    /// When a permission request or a question arrives. Always by default, as herdr plays its
    /// request sound: it needs an answer either way.
    pub play_sound_when_input_needed: PlaySound,
    /// Both sounds' volume, from 0 (silent) to 1 (full), on top of the system's, as macOS's
    /// Alert volume.
    pub sound_volume: f32,
    /// System notifications show only while another app is in front, as t3code's do.
    pub notify_when_unfocused: bool,
    /// Only a thread that needs the user (an approval, a question, a failed turn) raises a system notification
    /// or plays a sound; finished turns stay quiet, as t3code's "Only when a thread needs you"
    /// (`design/upstream-features`, topic 1 A).
    pub notify_only_when_needed: bool,
    /// Zed's `reduce_motion`: spinners, pulsing labels and sliding rows hold still. What moves
    /// asks `App::reduce_motion`, which this decides.
    pub reduce_motion: ReduceMotion,
    /// Blurs email addresses behind a segmented soft blur (click to reveal/hide each one) and
    /// masks them in tooltips. Kept local to this device so screen sharing on one machine doesn't
    /// blur others.
    pub privacy_mode: bool,
    /// The app says when it's used, and how much with which agent (`telemetry`). Kept local to
    /// this device: an older app's sync would lose that it was turned off.
    pub share_usage: bool,
    /// The editor Open in Editor last opened something in (an id of
    /// [`agentz_protocol::editors::EDITORS`]), which its button opens next.
    pub last_editor: Option<String>,
    /// A thread on another machine has been opened in an editor over SSH, so its menu stops
    /// reminding that the SSH key is needed.
    pub opened_over_ssh: bool,
    /// What machines share: Settings' Shared, which each machine follows unless it sets its
    /// own (`design/settings-2`, topic 2).
    pub shared: SharedMachineSettings,
    /// The thread panel's blocks in the order the user dragged them to, by id
    /// (`agent_view::thread_panel::blocks`; t3code's `threadDetailsOrder`). Empty is the
    /// default order.
    #[serde(default)]
    pub thread_panel_order: Vec<String>,
    /// The thread panel's blocks shown or hidden unlike their default, by id (t3code's
    /// `threadDetailsItems`).
    #[serde(default)]
    pub thread_panel_items: std::collections::BTreeMap<String, bool>,
    /// The thread panel's blocks in Top or Bottom unlike their default, by id
    /// (`design/thread-panel-3`, topic 3 A).
    #[serde(default)]
    pub thread_panel_parts: std::collections::BTreeMap<String, ThreadPanelPart>,
    /// The machines the Usage sheet shows (`design/usage-stats` topic 18 D).
    pub usage_filters: UsageFilters,
    /// The Stats sheet's range, Cost or Tokens, and the machines and agents it shows.
    pub stats_filters: StatsFilters,
    /// The order every machine's routes are tried in, unless a machine has its own
    /// (`design/connections`, topic 4 B).
    pub route_order: Vec<RouteKind>,
    /// What the agentZ account's sync knows of these settings (`user_account`).
    pub(crate) account: crate::user_account::AccountSync,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::default(),
            light_theme: LIGHT_SURFACES[0].to_string(),
            dark_theme: DARK_SURFACES[0].to_string(),
            accent_color: AccentColor::default(),
            machines: Vec::new(),
            scope: Scope::default(),
            thread_machines: Default::default(),
            recent_searches: Vec::new(),
            project_grouping: ProjectGroupingMode::default(),
            project_grouping_overrides: Default::default(),
            last_combined_grouping: ProjectGroupingMode::default(),
            show_repository_owner: true,
            text_size: crate::text_size::DEFAULT_TEXT_SIZE,
            is_sidebar_hidden: false,
            use_modifier_to_send: false,
            show_thinking: false,
            chats: true,
            working_group: false,
            snooze_options: default_snooze_options(),
            keep_snoozed: false,
            favorite_models: Vec::new(),
            download_updates: true,
            artifact_auto_open: ArtifactAutoOpen::default(),
            usage_window: UsageWindow::default(),
            dictation: DictationSettings::default(),
            thread_panel: ThreadPanelStyle::default(),
            panel_widths: PanelWidths::default(),
            play_sound_when_finished: PlaySound::WhenInAnotherThread,
            play_sound_when_input_needed: PlaySound::Always,
            sound_volume: 1.,
            notify_when_unfocused: true,
            notify_only_when_needed: false,
            reduce_motion: ReduceMotion::default(),
            privacy_mode: false,
            share_usage: true,
            last_editor: None,
            opened_over_ssh: false,
            shared: SharedMachineSettings::default(),
            thread_panel_order: Vec::new(),
            thread_panel_items: Default::default(),
            thread_panel_parts: Default::default(),
            usage_filters: UsageFilters::default(),
            stats_filters: StatsFilters::default(),
            route_order: RouteKind::DEFAULT_ORDER.to_vec(),
            account: Default::default(),
        }
    }
}

impl AppSettings {
    /// Saves a new machine and returns its id.
    pub fn add_machine(&mut self, label: String, target: String) -> u64 {
        let id = self
            .machines
            .iter()
            .map(|machine| machine.id)
            .max()
            .map_or(1, |id| id + 1);
        self.machines.push(MachineProfile {
            id,
            label,
            target,
            enabled: true,
            machine_id: None,
            addresses: Vec::new(),
            ..MachineProfile::default()
        });
        // A machine added now takes Shared's, as it would have from the start.
        *self.shared.sharing_mut(MachineId::Remote(id)) = MachineSharing::following();
        id
    }

    /// Stars or unstars `model` on the target in the global favorites.
    pub fn set_favorite_model(
        &mut self,
        agent_id: agentz_protocol::agents::AgentId,
        account: Option<projects::AccountId>,
        model: impl Into<String>,
        is_favorite: bool,
    ) {
        let model = model.into();
        let position = self.favorite_models.iter().position(|favorite| {
            favorite.agent_id == agent_id && favorite.account == account && favorite.model == model
        });
        match (position, is_favorite) {
            (Some(position), false) => {
                self.favorite_models.remove(position);
            }
            (None, true) => self
                .favorite_models
                .push(FavoriteModel::new(agent_id, account, model)),
            _ => {}
        }
    }

    /// Moves `dragged` to `target`'s place in the global favorites, as dragging its row onto
    /// the target's in the picker does.
    pub fn move_favorite_model(&mut self, dragged: &FavoriteModel, target: &FavoriteModel) {
        let Some(from) = self
            .favorite_models
            .iter()
            .position(|favorite| favorite == dragged)
        else {
            return;
        };
        let Some(to) = self
            .favorite_models
            .iter()
            .position(|favorite| favorite == target)
        else {
            return;
        };
        if from == to {
            return;
        }
        let favorite = self.favorite_models.remove(from);
        self.favorite_models.insert(to, favorite);
    }
}

pub struct AppSettingsStore {
    settings: AppSettings,
    path: PathBuf,
    /// Where Shared's skills keep their files.
    shared_skills_folder: PathBuf,
    /// Another tab of the web app may change the file ([`other_tabs`]).
    shares_storage: bool,
    writes: projects::OrderedWrites,
    _save: Option<Task<()>>,
    /// The file was read whole as the app started, so nothing here stands in for a setting
    /// that couldn't be read.
    were_read_whole: bool,
}

struct GlobalAppSettings(Entity<AppSettingsStore>);

impl Global for GlobalAppSettings {}

/// Loads the settings and applies the theme. Call after the themes are registered.
pub fn init(cx: &mut App) {
    let path = paths::settings_file();
    let projects::LoadedState {
        state: settings,
        is_whole: were_read_whole,
    } = crate::storage::load_state::<AppSettings>(&path);
    apply_theme(&settings, cx);
    #[cfg(target_family = "wasm")]
    save_web_loading_theme(&settings, cx);
    reduce_motion::init(&settings, cx);
    let store = cx.new(|_| AppSettingsStore {
        settings,
        path,
        shared_skills_folder: paths::data_dir().join("shared-skills"),
        shares_storage: crate::storage::IS_SHARED,
        writes: projects::OrderedWrites::default(),
        _save: None,
        were_read_whole,
    });
    cx.set_global(GlobalAppSettings(store));
    crate::panel_layouts::init(cx);
}

/// Default settings, never read from or saved to the user's file.
#[cfg(test)]
pub fn init_for_test(cx: &mut App) {
    let settings = AppSettings::default();
    apply_theme(&settings, cx);
    reduce_motion::init(&settings, cx);
    static NEXT_FOLDER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let folder = NEXT_FOLDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let store = cx.new(|_| AppSettingsStore {
        settings,
        path: std::env::temp_dir().join("agentz-test-settings.json"),
        shared_skills_folder: std::env::temp_dir().join(format!(
            "agentz-test-shared-skills-{}-{folder}",
            std::process::id()
        )),
        shares_storage: false,
        writes: projects::OrderedWrites::default(),
        _save: None,
        were_read_whole: true,
    });
    cx.set_global(GlobalAppSettings(store));
    crate::panel_layouts::init(cx);
}

impl AppSettingsStore {
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalAppSettings>().0.clone()
    }

    /// The settings, once they're loaded.
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalAppSettings>()
            .map(|global| global.0.clone())
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    /// Whether these are the user's settings, every one of them: false when some couldn't be
    /// read and have their defaults.
    pub fn were_read_whole(&self) -> bool {
        self.were_read_whole
    }

    /// The settings as the app reads them from `json`, their file's text, as it starts.
    #[cfg(test)]
    pub fn read_for_test(&mut self, json: &str, cx: &mut Context<Self>) {
        let read = projects::parse_state(json.as_bytes());
        self.were_read_whole = read.unreadable.is_none();
        self.update(|settings| *settings = read.state, cx);
    }

    pub fn shared_skills_folder(&self) -> &PathBuf {
        &self.shared_skills_folder
    }

    pub fn update(&mut self, change: impl FnOnce(&mut AppSettings), cx: &mut Context<Self>) {
        let before = self.newest();
        let mut settings = before.clone();
        change(&mut settings);
        let has_changed = settings != before;
        // Another tab's change counts too, though there's nothing to write for it.
        if !has_changed && settings == self.settings {
            return;
        }
        self.settings = settings;
        self.show(cx);
        if has_changed {
            self.save(cx);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_family = "wasm")]
        save_web_loading_theme(&self.settings, cx);
        if self.shares_storage {
            self.save_shared();
            return;
        }
        let path = self.path.clone();
        let settings = self.settings.clone();
        let write = self.writes.next();
        self._save = Some(cx.background_spawn(async move {
            write.write(|| write_settings(&path, &settings)).log_err();
        }));
    }

    /// Puts the settings to use as they are now.
    fn show(&mut self, cx: &mut Context<Self>) {
        apply_theme(&self.settings, cx);
        reduce_motion::apply(&self.settings, cx);
        cx.notify();
    }

    /// Re-applies the theme, for when macOS switches between light and dark.
    pub fn reapply_theme(&self, cx: &mut App) {
        apply_theme(&self.settings, cx);
        #[cfg(target_family = "wasm")]
        save_web_loading_theme(&self.settings, cx);
    }
}

fn is_dark(settings: &AppSettings, cx: &App) -> bool {
    match settings.theme_mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

fn apply_theme(settings: &AppSettings, cx: &mut App) {
    let name = if is_dark(settings, cx) {
        surface_or_default(&settings.dark_theme, Appearance::Dark)
    } else {
        surface_or_default(&settings.light_theme, Appearance::Light)
    };
    match ThemeRegistry::global(cx).get(name) {
        Ok(surface) => {
            let theme = crate::theme_colors::apply_accent(surface, settings.accent_color, cx);
            // Compared by identity rather than name: at startup the active theme is the
            // built-in fallback, which shares its name with the bundled "One Dark".
            if !Arc::ptr_eq(cx.theme(), &theme) {
                GlobalTheme::update_theme(cx, theme);
                cx.refresh_windows();
            }
            #[cfg(target_family = "wasm")]
            tint_browser_bar(cx);
        }
        Err(error) => log::error!("{error:#}"),
    }
}

/// A color's channel as CSS writes it.
#[cfg(target_family = "wasm")]
fn css_channel(value: f32) -> u8 {
    (value * 255.).round().clamp(0., 255.) as u8
}

/// Persists the resolved theme colors and sidebar state to `localStorage` so `index.html`
/// paints a matching app-shell skeleton before the WebAssembly module finishes starting. Call
/// it once the theme is applied, and not for another tab's change, which that tab did.
#[cfg(target_family = "wasm")]
fn save_web_loading_theme(settings: &AppSettings, cx: &App) {
    let css = |color: gpui::Hsla| {
        let rgba = color.to_rgb();
        let (r, g, b) = (
            css_channel(rgba.r),
            css_channel(rgba.g),
            css_channel(rgba.b),
        );
        if rgba.a >= 0.995 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("rgba({r}, {g}, {b}, {:.3})", rgba.a.clamp(0., 1.))
        }
    };
    let colors = cx.theme().colors();
    let title_bar = css(colors.title_bar_background);
    let payload = serde_json::json!({
        "bg": css(colors.background),
        "titleBar": title_bar,
        "panel": css(colors.panel_background),
        "editor": css(colors.editor_background),
        "surface": css(crate::theme_colors::composer_background(cx)),
        "border": css(colors.border),
        "composerBorder": css(crate::theme_colors::composer_outline(cx)),
        "fg": css(colors.text),
        "muted": css(colors.text_muted),
        "accent": css(colors.text_accent),
        "appearance": if is_dark(settings, cx) { "dark" } else { "light" },
        "sidebarHidden": settings.is_sidebar_hidden,
    });
    if let Ok(text) = serde_json::to_string(&payload) {
        crate::web_storage::set("agentZ:web-theme", &text).log_err();
    }
}

/// Gives the browser's own bar the theme's color.
#[cfg(target_family = "wasm")]
fn tint_browser_bar(cx: &App) {
    let colors = cx.theme().colors();
    if let Some(document) = web_sys::window().and_then(|window| window.document())
        && let Ok(Some(meta)) = document.query_selector("meta[name=\"theme-color\"]")
    {
        // At phone width the browser's bar sits over the phone header, which is the panel's
        // colour, not the desktop title bar's (`design/mobile-view`, topic 15 A).
        let phone_width = web_sys::window()
            .and_then(|window| window.inner_width().ok())
            .and_then(|width| width.as_f64())
            .is_some_and(|width| width < 640.);
        let bar = if phone_width {
            colors.panel_background
        } else {
            colors.title_bar_background
        };
        let opaque_title = colors.background.blend(bar);
        let rgba = opaque_title.to_rgb();
        let hex = format!(
            "#{:02x}{:02x}{:02x}",
            css_channel(rgba.r),
            css_channel(rgba.g),
            css_channel(rgba.b)
        );
        meta.set_attribute("content", &hex).ok();
    }
}

fn write_settings(path: &std::path::Path, settings: &AppSettings) -> Result<()> {
    let json = serde_json::to_vec_pretty(settings)?;
    crate::storage::write(path, &json)
}

/// Whether Cmd-B hid the sidebar.
pub fn is_sidebar_hidden(cx: &App) -> bool {
    AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .is_sidebar_hidden
}

#[cfg(test)]
mod tests {
    use super::{AccentColor, AppSettings, MachineProfile, PlaySound};

    /// A file from before the in-another-app choice and the volume keeps its sounds' choices,
    /// at full volume.
    #[test]
    fn older_sound_settings_load() {
        let settings: AppSettings = serde_json::from_value(serde_json::json!({
            "play_sound_when_finished": "when_hidden",
            "play_sound_when_input_needed": "never",
        }))
        .expect("the settings parse");
        assert_eq!(
            settings.play_sound_when_finished,
            PlaySound::WhenInAnotherThread
        );
        assert_eq!(settings.play_sound_when_input_needed, PlaySound::Never);
        assert_eq!(settings.sound_volume, 1.);

        let saved = serde_json::to_value(&settings).expect("the settings serialize");
        assert_eq!(saved["play_sound_when_finished"], "when_in_another_thread");
        assert_eq!(
            serde_json::to_value(PlaySound::WhenInAnotherApp).expect("a value"),
            "when_in_another_app"
        );
    }

    /// A machine made or linked with Proton's cloud machines, which agentZ no longer has,
    /// still loads, as the SSH machine it is, and the settings around it are kept.
    #[test]
    fn a_proton_machine_loads_as_an_ssh_machine() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "opened_over_ssh": true,
                "charges_without_asking": [{"provider": "proton", "account": "me@example.com"}],
                "machines": [
                    {
                        "id": 1,
                        "label": "proton-cloud",
                        "target": "proton",
                        "enabled": true,
                        "cloud": {"provider": "proton", "machine": "c-1"},
                    },
                    {"id": 2, "label": "", "target": "devbox1", "enabled": false},
                ],
            }))
            .expect("the settings serialize"),
        )
        .expect("writes the settings");

        let settings = crate::storage::load_state::<AppSettings>(&path);
        assert!(settings.is_whole);
        let settings = settings.state;
        assert!(settings.opened_over_ssh);
        assert_eq!(
            settings.machines,
            vec![
                MachineProfile {
                    id: 1,
                    label: "proton-cloud".into(),
                    target: "proton".into(),
                    enabled: true,
                    machine_id: None,
                    addresses: Vec::new(),
                    ..MachineProfile::default()
                },
                MachineProfile {
                    id: 2,
                    label: String::new(),
                    target: "devbox1".into(),
                    enabled: false,
                    machine_id: None,
                    addresses: Vec::new(),
                    ..MachineProfile::default()
                },
            ]
        );
    }

    /// Leftover server-side keys from older `settings.json` files are ignored on load without
    /// losing the app's own settings around them.
    #[test]
    fn leftover_server_settings_in_settings_json_still_load() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "show_thinking": true,
                "sound_volume": 0.4,
                "favorite_models": [{"agent_id": "mock", "model": "opus"}],
                "model_preferences": {"mock": {"hidden": ["haiku"], "order": ["opus"]}},
                "acp_v2": true,
                "prompt_suggestions": true,
                "continue_after_restarts": false,
                "native_subagents": false,
                "subthread_limit": 8,
                "auto_archive": "after_three_days",
                "design_defaults": {"variants": 4},
                "project_design_defaults": {"repo:acme/web": {"variants": 2}},
            }))
            .expect("the settings serialize"),
        )
        .expect("writes the settings");

        let settings = crate::storage::load_state::<AppSettings>(&path);
        assert!(settings.is_whole);
        let settings = settings.state;
        assert!(settings.show_thinking);
        assert_eq!(settings.sound_volume, 0.4);
        assert_eq!(
            settings.favorite_models,
            [agentz_protocol::models::FavoriteModel::new(
                agentz_protocol::agents::AgentId::new("mock"),
                None,
                "opus"
            )]
        );
    }

    /// A value this build doesn't know, as an older one doesn't after going back, leaves every
    /// other setting, the machine it's part of included.
    #[test]
    fn one_unknown_choice_leaves_the_other_settings() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{
                "accent_color": "from-the-future",
                "machines": [
                    {
                        "id": 1,
                        "label": "devbox1",
                        "target": "devbox1",
                        "enabled": true,
                        "route_order": ["carrier-pigeon"],
                        "addresses": ["10.0.0.2"]
                    },
                    {"id": 2, "label": "proton", "target": "proton", "enabled": true}
                ],
                "dictation": {"languages": ["uz"], "shortcut_mode": 7}
            }"#,
        )
        .expect("writes the settings");
        let loaded = crate::storage::load_state::<AppSettings>(&path);
        assert!(!loaded.is_whole);
        let settings = loaded.state;
        assert_eq!(settings.accent_color, AccentColor::default());
        assert_eq!(
            settings
                .machines
                .iter()
                .map(|machine| machine.target.as_str())
                .collect::<Vec<_>>(),
            ["devbox1", "proton"]
        );
        assert_eq!(settings.machines[0].addresses, ["10.0.0.2"]);
        assert_eq!(settings.dictation.languages, ["uz"]);
    }

    #[test]
    fn sounds_play_where_their_choice_says() {
        // (on the thread, in another thread, in another app)
        let places = |when: PlaySound| {
            (
                when.should_play(true, true),
                when.should_play(false, true),
                when.should_play(false, false),
            )
        };
        assert_eq!(places(PlaySound::Never), (false, false, false));
        assert_eq!(places(PlaySound::WhenInAnotherThread), (false, true, true));
        assert_eq!(places(PlaySound::WhenInAnotherApp), (false, false, true));
        assert_eq!(places(PlaySound::Always), (true, true, true));
    }
}
