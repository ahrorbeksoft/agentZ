//! The panels' widths and each thread's tabbed panel, kept on this device
//! (`panel-widths.json`, `design/panels` topics 3 to 5 and 9), with the window's place: the
//! sidebar's one width, and the
//! thread panel's and the tabbed panel's widths either per thread (the default) or one each for
//! every thread, as Settings › Appearance › Panel widths says. Both kinds are kept, so switching
//! loses neither. A thread's tabs are always its own, and whether the panel is open is the
//! whole app's (`design/december-26`, topic 4 A).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui::{App, AppContext as _, Context, Entity, Global, Pixels, Task, px};
use projects::ThreadId;
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use crate::app_settings::{AppSettingsStore, PanelWidths};
use crate::machines::{MachineId, ThreadKey};
use crate::main_window::WindowPlace;
use crate::tabbed_panel::{PanelState, PanelTab, PanelTabs};

/// The sidebar's width until it's dragged.
pub const DEFAULT_SIDEBAR_WIDTH: Pixels = px(290.);
/// The narrowest each panel gets, by dragging or as the window narrows (topic 4 B).
pub const MIN_SIDEBAR_WIDTH: Pixels = px(220.);
pub const MIN_AGENT_PANEL_WIDTH: Pixels = px(240.);
pub const MIN_TABBED_PANEL_WIDTH: Pixels = px(360.);
/// How long a drag rests before its width is written, so a drag isn't a write a frame.
const SAVE_AFTER: Duration = Duration::from_millis(400);

/// A panel whose width a thread may keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadPanel {
    /// The thread panel, docked.
    Agent,
    /// The tabbed panel, beside the thread.
    Tabbed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Widths {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tabbed: Option<f32>,
}

impl Widths {
    fn get(&self, panel: ThreadPanel) -> Option<Pixels> {
        match panel {
            ThreadPanel::Agent => self.agent,
            ThreadPanel::Tabbed => self.tabbed,
        }
        .map(px)
    }

    fn set(&mut self, panel: ThreadPanel, width: Option<Pixels>) {
        let width = width.map(f32::from);
        match panel {
            ThreadPanel::Agent => self.agent = width,
            ThreadPanel::Tabbed => self.tabbed = width,
        }
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// How a thread's panels were left, and its limit notice.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct ThreadLayout {
    #[serde(default, skip_serializing_if = "Widths::is_empty")]
    widths: Widths,
    #[serde(default, skip_serializing_if = "is_default")]
    tabs: PanelTabs,
    /// When the turn whose limit notice the user closed ended: it stays closed on this device
    /// until another turn stops at a limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    closed_limit_notice: Option<SystemTime>,
}

fn is_default(tabs: &PanelTabs) -> bool {
    *tabs == PanelTabs::default()
}

impl ThreadLayout {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window: Option<WindowPlace>,
    #[serde(default)]
    side_panel: PanelState,
    #[serde(default)]
    sidebar: Option<f32>,
    /// The widths every thread shows with Panel widths' "The same for every thread".
    #[serde(default)]
    shared: Widths,
    /// By [`thread_slug`].
    #[serde(default)]
    threads: BTreeMap<String, ThreadLayout>,
}

impl Saved {
    /// These, as another tab of the web app saved them, with what changed here from `before`
    /// to `now`: a thread's panels whole, each other width by itself.
    fn with_changes(mut self, before: &Saved, now: &Saved) -> Self {
        if now.side_panel != before.side_panel {
            self.side_panel = now.side_panel;
        }
        if now.sidebar != before.sidebar {
            self.sidebar = now.sidebar;
        }
        for panel in [ThreadPanel::Agent, ThreadPanel::Tabbed] {
            let width = now.shared.get(panel);
            if width != before.shared.get(panel) {
                self.shared.set(panel, width);
            }
        }
        for slug in before.threads.keys().chain(now.threads.keys()) {
            let layout = now.threads.get(slug);
            if layout == before.threads.get(slug) {
                continue;
            }
            match layout {
                Some(layout) => self.threads.insert(slug.clone(), layout.clone()),
                None => self.threads.remove(slug),
            };
        }
        self
    }
}

pub struct PanelLayouts {
    saved: Saved,
    /// The layouts as last read or written here, which another tab may have changed in the
    /// file since; `None` where only this app writes it ([`crate::storage::IS_SHARED`]).
    written: Option<Saved>,
    /// `None` in tests, which never touch the user's files.
    path: Option<PathBuf>,
    writes: projects::OrderedWrites,
    save: Option<Task<()>>,
}

struct GlobalPanelLayouts(Entity<PanelLayouts>);

impl Global for GlobalPanelLayouts {}

pub fn init(cx: &mut App) {
    let path = (!cfg!(test)).then(|| paths::data_dir().join("panel-widths.json"));
    let saved = path
        .as_deref()
        .map(|path| crate::storage::load_state(path).state)
        .unwrap_or_default();
    let layouts = cx.new(|cx| {
        let mut layouts = PanelLayouts::new(saved, path, cx);
        layouts.written = crate::storage::IS_SHARED.then(|| layouts.saved.clone());
        layouts
    });
    cx.set_global(GlobalPanelLayouts(layouts));
}

fn thread_slug(key: ThreadKey) -> String {
    format!("{}/{}", key.machine.slug(), key.thread.0)
}

fn shares_widths(cx: &App) -> bool {
    AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .panel_widths
        == PanelWidths::Shared
}

fn read(path: &Path) -> Option<Saved> {
    let bytes = crate::storage::read(path).log_err().flatten()?;
    serde_json::from_slice(&bytes).log_err()
}

fn write(write: projects::OrderedWrite, path: &Path, saved: &Saved) {
    write
        .write(|| crate::storage::write(path, &serde_json::to_vec(saved)?))
        .log_err();
}

impl PanelLayouts {
    fn new(saved: Saved, path: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        cx.on_app_quit(|this: &mut Self, _| {
            this.save_before_quitting();
            async {}
        })
        .detach();
        Self {
            saved,
            written: None,
            path,
            writes: projects::OrderedWrites::default(),
            save: None,
        }
    }

    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalPanelLayouts>().0.clone()
    }

    /// Where the window was when it was last open.
    pub(crate) fn window(cx: &App) -> Option<WindowPlace> {
        Self::global(cx).read(cx).saved.window.clone()
    }

    pub(crate) fn set_window(place: WindowPlace, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            if layouts.saved.window.as_ref() != Some(&place) {
                layouts.saved.window = Some(place);
                layouts.save_once_rested(cx);
            }
        });
    }

    /// How the side panel is, for every thread.
    pub fn side_panel(cx: &App) -> PanelState {
        Self::global(cx).read(cx).saved.side_panel
    }

    pub fn set_side_panel(state: PanelState, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            if layouts.saved.side_panel == state {
                return;
            }
            layouts.saved.side_panel = state;
            layouts.changed(cx);
        });
    }

    /// The sidebar's width as set.
    pub fn sidebar_width(cx: &App) -> Pixels {
        Self::global(cx)
            .read(cx)
            .saved
            .sidebar
            .map_or(DEFAULT_SIDEBAR_WIDTH, px)
    }

    /// `None` puts it back to its default, as a double-click on its edge does.
    pub fn set_sidebar_width(width: Option<Pixels>, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            layouts.saved.sidebar = width.map(f32::from);
            layouts.changed(cx);
        });
    }

    /// Settings › Appearance's Reset Layout and View › Reset Layout: every width back to its
    /// default, for every thread and the shared ones.
    pub fn reset_sizes(cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            layouts.saved.sidebar = None;
            layouts.saved.shared = Widths::default();
            for layout in layouts.saved.threads.values_mut() {
                layout.widths = Widths::default();
            }
            layouts.changed(cx);
        });
    }

    /// The width `key` shows `panel` at, as set, or `None` for the panel's default.
    pub fn width(key: ThreadKey, panel: ThreadPanel, cx: &App) -> Option<Pixels> {
        let saved = &Self::global(cx).read(cx).saved;
        if shares_widths(cx) {
            saved.shared.get(panel)
        } else {
            saved
                .threads
                .get(&thread_slug(key))
                .and_then(|layout| layout.widths.get(panel))
        }
    }

    pub fn set_width(key: ThreadKey, panel: ThreadPanel, width: Option<Pixels>, cx: &mut App) {
        let shared = shares_widths(cx);
        Self::global(cx).update(cx, |layouts, cx| {
            if shared {
                layouts.saved.shared.set(panel, width);
            } else {
                layouts.thread(key).widths.set(panel, width);
            }
            layouts.changed(cx);
        });
    }

    /// `key`'s tabbed panel as it was left.
    pub fn tabs(key: ThreadKey, cx: &App) -> PanelTabs {
        Self::global(cx)
            .read(cx)
            .saved
            .threads
            .get(&thread_slug(key))
            .map(|layout| layout.tabs.clone())
            .unwrap_or_default()
    }

    /// Changes `key`'s tabbed panel, writing it only if it changed.
    pub fn update_tabs<R>(
        key: ThreadKey,
        update: impl FnOnce(&mut PanelTabs) -> R,
        cx: &mut App,
    ) -> R {
        Self::global(cx).update(cx, |layouts, cx| {
            let tabs = &mut layouts.thread(key).tabs;
            let before = tabs.clone();
            let result = update(tabs);
            if *tabs != before {
                layouts.changed(cx);
            }
            result
        })
    }

    /// When the turn ended whose limit notice was closed in `key`'s thread.
    pub fn closed_limit_notice(key: ThreadKey, cx: &App) -> Option<SystemTime> {
        Self::global(cx)
            .read(cx)
            .saved
            .threads
            .get(&thread_slug(key))?
            .closed_limit_notice
    }

    pub fn set_closed_limit_notice(key: ThreadKey, ended_at: Option<SystemTime>, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            layouts.thread(key).closed_limit_notice = ended_at;
            layouts.changed(cx);
        });
    }

    /// Closes `tab` in every thread's panel that has it: what it showed is gone.
    pub fn remove_tab(tab: &PanelTab, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            let mut has_changed = false;
            for layout in layouts.saved.threads.values_mut() {
                if layout.tabs.find(tab).is_some() {
                    layout.tabs.remove(tab);
                    has_changed = true;
                }
            }
            if has_changed {
                layouts.changed(cx);
            }
        });
    }

    /// Shows `tab` where `gone` was, in every thread's panel that has it.
    pub fn replace_tab(gone: &PanelTab, tab: &PanelTab, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            let mut has_changed = false;
            for layout in layouts.saved.threads.values_mut() {
                if layout.tabs.find(gone).is_some() {
                    layout.tabs.replace(gone, tab.clone());
                    has_changed = true;
                }
            }
            if has_changed {
                layouts.changed(cx);
            }
        });
    }

    /// Lets go of what a deleted thread's panels were like: a new thread opened with the panel
    /// open has tabs at once, and most drafts are never sent.
    pub fn forget(key: ThreadKey, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            if layouts.saved.threads.remove(&thread_slug(key)).is_some() {
                layouts.changed(cx);
            }
        });
    }

    /// Lets go of what's kept for `machine`'s threads that aren't there any more: deleted from
    /// another app, or while they weren't open here.
    pub fn forget_deleted(machine: MachineId, exists: impl Fn(ThreadId) -> bool, cx: &mut App) {
        let prefix = format!("{}/", machine.slug());
        Self::global(cx).update(cx, |layouts, cx| {
            let before = layouts.saved.threads.len();
            layouts.saved.threads.retain(|slug, _| {
                slug.strip_prefix(&prefix)
                    .and_then(|thread| thread.parse().ok())
                    .is_none_or(|thread| exists(ThreadId(thread)))
            });
            if layouts.saved.threads.len() < before {
                layouts.changed(cx);
            }
        });
    }

    fn thread(&mut self, key: ThreadKey) -> &mut ThreadLayout {
        self.saved.threads.entry(thread_slug(key)).or_default()
    }

    /// Draws the panels again and writes the file once the change has rested.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.saved.threads.retain(|_, layout| !layout.is_empty());
        cx.notify();
        self.save_once_rested(cx);
    }

    fn save_once_rested(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let write = self.writes.next();
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let Ok(false) = this.update(cx, |this, _| this.write_shared(&path)) else {
                return;
            };
            let Ok(saved) = this.read_with(cx, |this, _| this.saved.clone()) else {
                return;
            };
            cx.background_spawn(async move { self::write(write, &path, &saved) })
                .await;
        }));
    }

    /// Writes what changed here into the layouts as they're stored now, where other tabs write
    /// them too; false where only this app does. What the others changed shows once the page
    /// loads again: a panel doesn't move under the user.
    fn write_shared(&mut self, path: &Path) -> bool {
        let Some(before) = &self.written else {
            return false;
        };
        let merged = match read(path) {
            Some(stored) => stored.with_changes(before, &self.saved),
            None => self.saved.clone(),
        };
        let result = serde_json::to_vec(&merged)
            .map_err(anyhow::Error::from)
            .and_then(|json| crate::storage::write(path, &json));
        // One that failed goes with the next.
        if result.log_err().is_some() {
            self.written = Some(self.saved.clone());
        }
        true
    }

    /// A change still resting would be lost with the app.
    fn save_before_quitting(&mut self) {
        if self.save.take().is_none_or(|save| save.is_ready()) {
            return;
        }
        if let Some(path) = self.path.clone()
            && !self.write_shared(&path)
        {
            write(self.writes.next(), &path, &self.saved);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;

    /// A width dragged just before the app quits is there the next time.
    #[gpui::test]
    fn a_width_set_just_before_quitting_is_kept(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("panel-widths.json");
        let layouts = cx
            .update(|cx| cx.new(|cx| PanelLayouts::new(Saved::default(), Some(path.clone()), cx)));
        layouts.update(cx, |layouts, cx| {
            layouts.saved.sidebar = Some(340.);
            layouts.changed(cx);
        });
        cx.run_until_parked();
        assert!(!path.exists(), "a drag isn't a write a frame");
        cx.quit();
        let saved: Saved =
            serde_json::from_slice(&std::fs::read(&path).expect("the file")).expect("the widths");
        assert_eq!(saved.sidebar, Some(340.));
    }

    /// Two tabs of the web app save what each changed: the other's widths and threads stay, a
    /// thread forgotten goes, and what a tab still holds as it was isn't written back.
    #[gpui::test]
    fn two_tabs_keep_each_others_layouts(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("panel-widths.json");
        let layout = |width: f32| ThreadLayout {
            widths: Widths {
                agent: Some(width),
                tabbed: None,
            },
            tabs: PanelTabs::default(),
            closed_limit_notice: None,
        };
        let start = Saved {
            sidebar: Some(300.),
            threads: [
                ("local/1".to_string(), layout(250.)),
                ("local/2".to_string(), layout(250.)),
            ]
            .into(),
            ..Saved::default()
        };
        std::fs::write(&path, serde_json::to_vec(&start).expect("the layouts"))
            .expect("writes the file");
        let open_tab = |cx: &mut TestAppContext| {
            cx.new(|cx| {
                let mut layouts = PanelLayouts::new(start.clone(), Some(path.clone()), cx);
                layouts.written = Some(start.clone());
                layouts
            })
        };
        let first = open_tab(cx);
        let second = open_tab(cx);

        first.update(cx, |layouts, cx| {
            layouts.saved.sidebar = Some(400.);
            layouts.saved.threads.insert("local/3".into(), layout(330.));
            layouts.changed(cx);
        });
        cx.run_until_parked();
        cx.executor().advance_clock(SAVE_AFTER * 2);
        cx.run_until_parked();
        second.update(cx, |layouts, cx| {
            layouts.saved.shared.tabbed = Some(700.);
            layouts.saved.threads.insert("local/1".into(), layout(280.));
            layouts.saved.threads.remove("local/2");
            layouts.changed(cx);
        });
        cx.run_until_parked();
        cx.executor().advance_clock(SAVE_AFTER * 2);
        cx.run_until_parked();

        let saved = read(&path).expect("the layouts");
        assert_eq!(saved.sidebar, Some(400.));
        assert_eq!(saved.shared.tabbed, Some(700.));
        assert_eq!(
            saved.threads,
            BTreeMap::from([
                ("local/1".to_string(), layout(280.)),
                ("local/3".to_string(), layout(330.)),
            ])
        );
    }

    /// The file as agentZ left it before the side panel was the app's own keeps every width
    /// and tab, and the panel starts closed. The one tab its terminals had goes.
    #[test]
    fn a_file_from_before_still_loads() {
        let saved: Saved = serde_json::from_str(
            r#"{"mode": "workspace", "threads_mode": "full_screen", "sidebar": 340.0,
                "shared": {"tabbed": 700.0},
                "threads": {"local/5": {"widths": {"agent": 300.0}, "tabs": {
                    "root": {"Pane": 1}, "focus": 1, "is_open": true, "is_full_screen": true,
                    "groups": [[1, {"tabs": [{"kind": "gone"}, {"kind": "terminal"},
                        {"kind": "changes"}], "selected": 1}]]}}}}"#,
        )
        .expect("the file");
        assert_eq!(saved.side_panel, PanelState::Closed);
        assert_eq!(saved.sidebar, Some(340.));
        assert_eq!(saved.shared.tabbed, Some(700.));
        let thread = &saved.threads["local/5"];
        assert_eq!(thread.widths.agent, Some(300.));
        assert_eq!(thread.tabs.shown_tabs(), [&PanelTab::Changes]);
    }
}
