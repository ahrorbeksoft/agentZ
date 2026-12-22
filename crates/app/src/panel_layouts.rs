//! The panels' widths and each thread's tabbed panel, kept on this device
//! (`panel-widths.json`, `design/panels` topics 3 to 5 and 9): the sidebar's one width, and the
//! thread panel's and the tabbed panel's widths either per thread (the default) or one each for
//! every thread, as Settings › Appearance › Panel widths says. Both kinds are kept, so switching
//! loses neither. A thread's tabs, and whether its panel is open, are always its own. The
//! layout mode (`layout_mode`) is kept here too, one for the app.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Entity, Global, Pixels, Task, px};
use serde::{Deserialize, Serialize};
use util::ResultExt as _;

use crate::app_settings::{AppSettingsStore, PanelWidths};
use crate::layout_mode::LayoutMode;
use crate::machines::ThreadKey;
use crate::tabbed_panel::PanelTabs;

/// The sidebar's width until it's dragged.
pub const DEFAULT_SIDEBAR_WIDTH: Pixels = px(290.);
/// The narrowest each panel gets, by dragging or as the window narrows (topic 4 B).
pub const MIN_SIDEBAR_WIDTH: Pixels = px(220.);
pub const MIN_AGENT_PANEL_WIDTH: Pixels = px(240.);
pub const MIN_TABBED_PANEL_WIDTH: Pixels = px(360.);
/// The tabbed panel's width until it's dragged: the Changes panel's before it.
pub const DEFAULT_TABBED_PANEL_WIDTH: Pixels = px(520.);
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

/// How a thread's panels were left.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct ThreadLayout {
    #[serde(default, skip_serializing_if = "Widths::is_empty")]
    widths: Widths,
    #[serde(default, skip_serializing_if = "is_default")]
    tabs: PanelTabs,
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
    #[serde(default)]
    mode: LayoutMode,
    /// The last of the modes that show threads, which what goes to a thread goes back to.
    #[serde(default)]
    threads_mode: LayoutMode,
    #[serde(default)]
    sidebar: Option<f32>,
    /// The widths every thread shows with Panel widths' "The same for every thread".
    #[serde(default)]
    shared: Widths,
    /// By [`thread_slug`].
    #[serde(default)]
    threads: BTreeMap<String, ThreadLayout>,
}

pub struct PanelLayouts {
    saved: Saved,
    /// `None` in tests, which never touch the user's files.
    path: Option<PathBuf>,
    writes: projects::OrderedWrites,
    save: Option<Task<()>>,
}

/// Every panel's size went back to its default.
pub struct LayoutReset;

impl gpui::EventEmitter<LayoutReset> for PanelLayouts {}

struct GlobalPanelLayouts(Entity<PanelLayouts>);

impl Global for GlobalPanelLayouts {}

pub fn init(cx: &mut App) {
    let path = (!cfg!(test)).then(|| paths::data_dir().join("panel-widths.json"));
    let saved = path
        .as_deref()
        .and_then(|path| crate::storage::read(path).log_err().flatten())
        .and_then(|bytes| serde_json::from_slice(&bytes).log_err())
        .unwrap_or_default();
    let layouts = cx.new(|cx| PanelLayouts::new(saved, path, cx));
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
            path,
            writes: projects::OrderedWrites::default(),
            save: None,
        }
    }

    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalPanelLayouts>().0.clone()
    }

    /// How the main area is laid out.
    pub fn mode(cx: &App) -> LayoutMode {
        Self::global(cx).read(cx).saved.mode
    }

    /// The mode threads show in: the one now, or the last before Workspace.
    pub fn threads_mode(cx: &App) -> LayoutMode {
        let saved = &Self::global(cx).read(cx).saved;
        if saved.mode.shows_threads() {
            saved.mode
        } else {
            saved.threads_mode
        }
    }

    pub fn set_mode(mode: LayoutMode, cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            if layouts.saved.mode == mode {
                return;
            }
            layouts.saved.mode = mode;
            if mode.shows_threads() {
                layouts.saved.threads_mode = mode;
            }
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
    /// default, for every thread and the shared ones. Thread views put their terminals back
    /// to their height as they hear it.
    pub fn reset_sizes(cx: &mut App) {
        Self::global(cx).update(cx, |layouts, cx| {
            layouts.saved.sidebar = None;
            layouts.saved.shared = Widths::default();
            for layout in layouts.saved.threads.values_mut() {
                layout.widths = Widths::default();
            }
            layouts.changed(cx);
            cx.emit(LayoutReset);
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

    fn thread(&mut self, key: ThreadKey) -> &mut ThreadLayout {
        self.saved.threads.entry(thread_slug(key)).or_default()
    }

    /// Draws the panels again and writes the file once the change has rested.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.saved.threads.retain(|_, layout| !layout.is_empty());
        cx.notify();
        let Some(path) = self.path.clone() else {
            return;
        };
        let write = self.writes.next();
        self.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let Ok(saved) = this.read_with(cx, |this, _| this.saved.clone()) else {
                return;
            };
            cx.background_spawn(async move { self::write(write, &path, &saved) })
                .await;
        }));
    }

    /// A change still resting would be lost with the app.
    fn save_before_quitting(&mut self) {
        if self.save.take().is_none_or(|save| save.is_ready()) {
            return;
        }
        if let Some(path) = &self.path {
            write(self.writes.next(), path, &self.saved);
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
}
