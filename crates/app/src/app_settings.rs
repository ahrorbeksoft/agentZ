//! App-wide preferences, saved as JSON in the data directory: the theme, picked the way Zed
//! picks it (a mode, plus one theme for light appearance and one for dark), a picture behind
//! the window, the saved machines, which projects the sidebar shows, and what the Usage and
//! Stats sheets show.
//!
//! Agent settings belong to each machine's server; its client keeps the app's copy.

use std::path::PathBuf;
use std::sync::Arc;

use agentz_protocol::artifacts::DesignDefaults;
use agentz_protocol::models::FavoriteModel;
use agentz_protocol::spaces::LayoutNode;
use anyhow::{Context as _, Result};
use gpui::{App, AppContext as _, Context, Entity, Global, Task, WindowAppearance};
use serde::{Deserialize, Serialize};
use theme::{ActiveTheme as _, DEFAULT_DARK_THEME, GlobalTheme, ThemeRegistry};
use util::ResultExt as _;

use crate::machines::{GroupKey, MachineId, ProjectGroupingMode, Scope};
use crate::shared_settings::{MachineSharing, SharedMachineSettings};
use crate::stats_view::StatsFilters;
use crate::theme_colors::{
    AccentColor, CURATED_DARK_THEMES, CURATED_LIGHT_THEMES, DEFAULT_CURATED_DARK_THEME,
    DEFAULT_CURATED_LIGHT_THEME,
};
use crate::usage_view::UsageFilters;
use crate::window_background;

const DEFAULT_LIGHT_THEME: &str = "One Light";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Follow macOS's light or dark appearance.
    #[default]
    System,
    Light,
    Dark,
}

/// What's behind the window's surfaces (`design/appearance`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowBackground {
    /// The theme's colors, solid.
    #[default]
    Solid,
    /// A picture of the user's, under the theme's colors.
    Picture,
}

impl WindowBackground {
    pub const ALL: [Self; 2] = [Self::Solid, Self::Picture];

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Picture => "Picture",
        }
    }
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

/// Which of an account's usage windows the composer's gauge and the agent pickers show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageWindow {
    /// The current session, the shortest window (the 5-hour one), unless a longer window is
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
            Self::Session => "Current session",
            Self::Tightest => "Lowest",
        }
    }
}

/// Where a click opens a subthread or a subchat (t3code's `sideThreadOpenTarget`, #52117):
/// ⌘-click or a middle click opens it in the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubthreadOpenTarget {
    /// Beside its parent, in place of the thread's panel.
    #[default]
    SidePanel,
    /// Full screen, in place of its parent.
    MainView,
}

impl SubthreadOpenTarget {
    pub const ALL: [Self; 2] = [Self::SidePanel, Self::MainView];

    pub fn label(self) -> &'static str {
        match self {
            Self::SidePanel => "Side panel",
            Self::MainView => "Main view",
        }
    }

    /// Where ⌘-click opens it: the other place.
    pub fn other(self) -> Self {
        match self {
            Self::SidePanel => Self::MainView,
            Self::MainView => Self::SidePanel,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    pub window_background: WindowBackground,
    /// The picture Choose… copied for the window: its copies' name in the data directory.
    pub background_picture: Option<String>,
    /// The picture shows blurred, as color and light rather than detail.
    pub soften_background_picture: bool,
    /// How much of the theme's color covers the picture, from 1 (all of it) down to
    /// `1 - window_background::MAX_SHOWS_THROUGH`.
    pub background_picture_opacity: f32,
    pub machines: Vec<MachineProfile>,
    pub scope: Scope,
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
    /// The sidebar was hidden with Cmd-B, in Agents and Workspaces alike.
    pub is_sidebar_hidden: bool,
    /// Tabs saved with Save Layout…, which open in any workspace on any machine.
    pub saved_layouts: Vec<SavedLayout>,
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
    /// Threads left alone this long are archived, going by their last activity.
    pub auto_archive: AutoArchive,
    /// How many subthreads a thread runs at once; more wait their turn. `None` is no limit:
    /// every one starts at once. Given to every machine's server.
    pub subthread_limit: Option<u32>,
    /// Where a click opens a subthread or a subchat: the side panel by default, ⌘-click the
    /// other place (Settings › Subthreads › Where they open).
    pub subthread_open_target: SubthreadOpenTarget,
    /// Shared's model preferences for each agent: the models its pickers leave out, and their
    /// order (Settings › Agents › an agent › Models). Every machine's agent follows them,
    /// unless an account sets its own; given to every machine's server.
    pub model_preferences: std::collections::BTreeMap<
        agentz_protocol::agents::AgentId,
        agentz_protocol::models::ModelPreferences,
    >,
    /// Every favorite model, across agents, in the order of the picker's Favorites and of
    /// ⌘1–⌘9 (`design/model-picker`, topic 6 A).
    #[serde(default)]
    pub favorite_models: Vec<FavoriteModel>,
    /// Agents are asked for ACP v2 before v1, on every machine. Experimental and off by
    /// default: most agents' v2 isn't stable yet.
    pub acp_v2: bool,
    /// Agents are told agentZ takes their predictions of the next prompt, shown in the empty
    /// composer (`design/prompt-suggestions`, topic 3 A, t3code's Labs switch), on every
    /// machine. Off by default: each prediction is a request on the user's plan.
    pub prompt_suggestions: bool,
    /// Threads a restart of the server cut short go on by themselves once it's back, on every
    /// machine (t3code's "Continue threads after restarts", on by default).
    pub continue_after_restarts: bool,
    /// The app checks GitHub for a new release hourly and downloads it, ready for Update
    /// (`design/updates/` topics 1 A and 5 D). Off, it checks only when asked.
    pub download_updates: bool,
    /// Agents use their own subagents for same-agent work they split off by themselves
    /// (t3code's `nativeSubagents`, on by default); off, every subagent is a subthread. A
    /// subthread the user asks for is always one. Given to every machine's server; set in
    /// Settings › Subthreads.
    pub native_subagents: bool,
    /// When a published artifact's page opens in the browser.
    pub artifact_auto_open: ArtifactAutoOpen,
    /// Which of an account's windows the composer's usage gauge and its agent picker show.
    pub usage_window: UsageWindow,
    /// What agents' designs are like unless they hear otherwise (`design/artifacts-2`, topic
    /// 21), given to every machine's server for its agents' design tool.
    pub design_defaults: DesignDefaults,
    /// A project's own (by its [`GroupKey`]), in place of `design_defaults`.
    pub project_design_defaults: std::collections::BTreeMap<GroupKey, DesignDefaults>,
    pub play_sound_when_finished: PlaySound,
    /// When a permission request or a question arrives. Always by default, as herdr plays its
    /// request sound: it needs an answer either way.
    pub play_sound_when_input_needed: PlaySound,
    /// Both sounds' volume, from 0 (silent) to 1 (full), on top of the system's, as macOS's
    /// Alert volume.
    pub sound_volume: f32,
    /// System notifications show only while another app is in front, as t3code's do.
    pub notify_when_unfocused: bool,
    /// Zed's `reduce_motion`: spinners, pulsing labels and sliding rows hold still.
    pub reduce_motion: bool,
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedLayout {
    pub name: String,
    pub layout: LayoutNode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::default(),
            light_theme: DEFAULT_CURATED_LIGHT_THEME.to_string(),
            dark_theme: DEFAULT_CURATED_DARK_THEME.to_string(),
            accent_color: AccentColor::default(),
            window_background: WindowBackground::default(),
            background_picture: None,
            soften_background_picture: false,
            background_picture_opacity: window_background::DEFAULT_OPACITY,
            machines: Vec::new(),
            scope: Scope::default(),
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
            auto_archive: AutoArchive::default(),
            subthread_limit: Some(agentz_protocol::DEFAULT_SUBTHREAD_LIMIT),
            subthread_open_target: SubthreadOpenTarget::default(),
            model_preferences: Default::default(),
            favorite_models: Vec::new(),
            acp_v2: false,
            prompt_suggestions: false,
            continue_after_restarts: true,
            download_updates: true,
            native_subagents: true,
            artifact_auto_open: ArtifactAutoOpen::default(),
            usage_window: UsageWindow::default(),
            design_defaults: DesignDefaults::default(),
            project_design_defaults: Default::default(),
            play_sound_when_finished: PlaySound::WhenInAnotherThread,
            play_sound_when_input_needed: PlaySound::Always,
            sound_volume: 1.,
            notify_when_unfocused: true,
            reduce_motion: false,
            last_editor: None,
            opened_over_ssh: false,
            saved_layouts: Vec::new(),
            shared: SharedMachineSettings::default(),
            thread_panel_order: Vec::new(),
            thread_panel_items: Default::default(),
            thread_panel_parts: Default::default(),
            usage_filters: UsageFilters::default(),
            stats_filters: StatsFilters::default(),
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

    /// Saves a layout, in place of one with the same name.
    pub fn save_layout(&mut self, layout: SavedLayout) {
        match self
            .saved_layouts
            .iter_mut()
            .find(|saved| saved.name == layout.name)
        {
            Some(saved) => *saved = layout,
            None => self.saved_layouts.push(layout),
        }
    }
}

pub struct AppSettingsStore {
    settings: AppSettings,
    path: PathBuf,
    /// Where Shared's skills keep their files.
    shared_skills_folder: PathBuf,
    writes: projects::OrderedWrites,
    _save: Option<Task<()>>,
}

struct GlobalAppSettings(Entity<AppSettingsStore>);

impl Global for GlobalAppSettings {}

/// Loads the settings and applies the theme. Call after the themes are registered.
pub fn init(cx: &mut App) {
    let path = paths::settings_file();
    let settings = read_settings(&path).log_err().flatten().unwrap_or_default();
    apply_theme(&settings, cx);
    cx.set_reduce_motion(settings.reduce_motion);
    let store = cx.new(|_| AppSettingsStore {
        settings,
        path,
        shared_skills_folder: paths::data_dir().join("shared-skills"),
        writes: projects::OrderedWrites::default(),
        _save: None,
    });
    cx.set_global(GlobalAppSettings(store));
}

/// Default settings, never read from or saved to the user's file.
#[cfg(test)]
pub fn init_for_test(cx: &mut App) {
    let settings = AppSettings::default();
    apply_theme(&settings, cx);
    static NEXT_FOLDER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let folder = NEXT_FOLDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let store = cx.new(|_| AppSettingsStore {
        settings,
        path: std::env::temp_dir().join("agentz-test-settings.json"),
        shared_skills_folder: std::env::temp_dir().join(format!(
            "agentz-test-shared-skills-{}-{folder}",
            std::process::id()
        )),
        writes: projects::OrderedWrites::default(),
        _save: None,
    });
    cx.set_global(GlobalAppSettings(store));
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

    pub fn shared_skills_folder(&self) -> &PathBuf {
        &self.shared_skills_folder
    }

    pub fn update(&mut self, change: impl FnOnce(&mut AppSettings), cx: &mut Context<Self>) {
        let previous = self.settings.clone();
        change(&mut self.settings);
        if self.settings == previous {
            return;
        }
        apply_theme(&self.settings, cx);
        cx.set_reduce_motion(self.settings.reduce_motion);
        let path = self.path.clone();
        let settings = self.settings.clone();
        let write = self.writes.next();
        self._save = Some(cx.background_spawn(async move {
            write.write(|| write_settings(&path, &settings)).log_err();
        }));
        cx.notify();
    }

    /// Re-applies the theme, for when macOS switches between light and dark.
    pub fn reapply_theme(&self, cx: &mut App) {
        apply_theme(&self.settings, cx);
    }
}

fn apply_theme(settings: &AppSettings, cx: &mut App) {
    let is_dark = match settings.theme_mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    let (name, fallback) = if is_dark {
        let name = if CURATED_DARK_THEMES.contains(&settings.dark_theme.as_str()) {
            settings.dark_theme.as_str()
        } else {
            DEFAULT_CURATED_DARK_THEME
        };
        (name, DEFAULT_DARK_THEME)
    } else {
        let name = if CURATED_LIGHT_THEMES.contains(&settings.light_theme.as_str()) {
            settings.light_theme.as_str()
        } else {
            DEFAULT_CURATED_LIGHT_THEME
        };
        (name, DEFAULT_LIGHT_THEME)
    };
    let registry = ThemeRegistry::global(cx);
    match registry.get(name).or_else(|_| registry.get(fallback)) {
        Ok(theme) => {
            let theme =
                crate::theme_colors::apply_surface_and_accent(theme, settings.accent_color, cx);
            let (theme, picture_changed) = window_background::apply(theme, settings, cx);
            // Compared by identity rather than name: at startup the active theme is the
            // built-in fallback, which shares its name with the bundled "One Dark".
            if !Arc::ptr_eq(cx.theme(), &theme) {
                GlobalTheme::update_theme(cx, theme);
                cx.refresh_windows();
            } else if picture_changed {
                cx.refresh_windows();
            }
            #[cfg(target_family = "wasm")]
            save_web_loading_theme(cx, is_dark, settings.is_sidebar_hidden);
        }
        Err(error) => log::error!("{error:#}"),
    }
}

/// Persists the resolved theme colors and sidebar state to `localStorage` so `index.html`
/// paints a matching app-shell skeleton before the WebAssembly module finishes starting.
#[cfg(target_family = "wasm")]
fn save_web_loading_theme(cx: &App, is_dark: bool, sidebar_hidden: bool) {
    let channel = |value: f32| (value * 255.).round().clamp(0., 255.) as u8;
    let css = |color: gpui::Hsla| {
        let rgba = color.to_rgb();
        let (r, g, b) = (channel(rgba.r), channel(rgba.g), channel(rgba.b));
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
        "appearance": if is_dark { "dark" } else { "light" },
        "sidebarHidden": sidebar_hidden,
    });
    if let Ok(text) = serde_json::to_string(&payload) {
        crate::web_storage::set("agentZ:web-theme", &text).log_err();
    }
    if let Some(document) = web_sys::window().and_then(|window| window.document())
        && let Ok(Some(meta)) = document.query_selector("meta[name=\"theme-color\"]")
    {
        let opaque_title = colors.background.blend(colors.title_bar_background);
        let rgba = opaque_title.to_rgb();
        let hex = format!(
            "#{:02x}{:02x}{:02x}",
            channel(rgba.r),
            channel(rgba.g),
            channel(rgba.b)
        );
        meta.set_attribute("content", &hex).ok();
    }
}

fn read_settings(path: &std::path::Path) -> Result<Option<AppSettings>> {
    let Some(bytes) = crate::storage::read(path)? else {
        return Ok(None);
    };
    let mut settings: AppSettings =
        serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))?;
    carry_per_agent_favorites(&mut settings);
    Ok(Some(settings))
}

/// The favorites agents had before they became global join it once, without losing the
/// hidden and ordered models around them. A favorite they share isn't repeated, and their old
/// lists go so another load doesn't bring removed ones back.
fn carry_per_agent_favorites(settings: &mut AppSettings) {
    for (agent_id, preferences) in &mut settings.model_preferences {
        for model in std::mem::take(&mut preferences.favorites) {
            let favorite = FavoriteModel::new(agent_id.clone(), None, model);
            if !settings.favorite_models.contains(&favorite) {
                settings.favorite_models.push(favorite);
            }
        }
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
    use gpui::TestAppContext;
    use theme::ThemeRegistry;

    use super::{AppSettings, MachineProfile, PlaySound, read_settings};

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

        let settings = read_settings(&path)
            .expect("the settings parse")
            .expect("the settings are there");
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
                },
                MachineProfile {
                    id: 2,
                    label: String::new(),
                    target: "devbox1".into(),
                    enabled: false,
                    machine_id: None,
                    addresses: Vec::new(),
                },
            ]
        );
    }

    /// Favorites from before they became global join that list as the settings load, without
    /// losing the hiding and ordering around them or repeating one already there.
    #[test]
    fn per_agent_favorites_load_into_the_global_list() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "favorite_models": [{"agent_id": "mock", "model": "opus"}],
                "model_preferences": {
                    "mock": {
                        "hidden": ["haiku"],
                        "favorites": ["opus", "sonnet"],
                        "order": ["opus", "sonnet"],
                    }
                },
            }))
            .expect("the settings serialize"),
        )
        .expect("writes the settings");

        let settings = read_settings(&path)
            .expect("the settings parse")
            .expect("the settings are there");
        let preferences = settings
            .model_preferences
            .get(&agentz_protocol::agents::AgentId::new("mock"))
            .expect("Mock's preferences");
        assert!(preferences.favorites.is_empty());
        assert!(preferences.hidden.contains("haiku"));
        assert_eq!(preferences.order, ["opus", "sonnet"]);
        assert_eq!(
            settings.favorite_models,
            [
                agentz_protocol::models::FavoriteModel::new(
                    agentz_protocol::agents::AgentId::new("mock"),
                    None,
                    "opus"
                ),
                agentz_protocol::models::FavoriteModel::new(
                    agentz_protocol::agents::AgentId::new("mock"),
                    None,
                    "sonnet"
                ),
            ]
        );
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

    /// A bundled theme that doesn't parse is only logged, and left out of the list.
    #[gpui::test]
    fn bundled_themes_load(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            let registry = ThemeRegistry::global(cx);
            for name in [
                "One Dark",
                "One Light",
                "JetBrains Dark",
                "JetBrains Light",
                "JetBrains Islands Dark",
                "JetBrains Islands Light",
                "One Dark Classic Atom",
                "One Dark Pro Night Flat",
                "Claude Code Inspired Dark",
                "Claude Vellum Light",
                "Claude Onyx Dark",
                "Claude Warm",
                "Claude Warm Light",
                "T3 Code Dark",
                "T3 Code Light",
                "Ocean Dark",
                "Ocean Light",
                "Grove Dark",
                "Grove Light",
                "Ember Dark",
                "Ember Light",
                "Iris Dark",
                "Iris Light",
                "T3 Chat Dark",
                "T3 Chat Light",
            ] {
                assert!(registry.get(name).is_ok(), "{name} isn't loaded");
            }
        });
    }
}
