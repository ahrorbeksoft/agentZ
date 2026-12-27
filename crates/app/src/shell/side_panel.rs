//! The side panel's one state (`design/december-26`, topics 1 to 4 and 6): closed, open beside
//! the thread or full screen over its place, for the whole app. Its icon at the title bar's
//! right end and the button at the end of its tabs are all that change it. Closed, what's
//! opened takes the thread's place (`full_place.rs`), and the icon moves it beside the thread;
//! open, it's a tab (`tabbed_panel.rs`), and full screen the thread itself is one too.

use gpui::{App, Context, MouseButton, Window};
use ui::{Tooltip, prelude::*};

use super::Shell;
use crate::ToggleSidePanel;
use crate::machines::ThreadKey;
use crate::panel_layouts::PanelLayouts;
use crate::tabbed_panel::{PanelState, PanelTab, PanelTabs};

impl Shell {
    /// A phone has no panel: what's opened there covers the thread.
    pub(super) fn panel_state(&self, cx: &App) -> PanelState {
        if self.is_phone {
            PanelState::Closed
        } else {
            PanelLayouts::side_panel(cx)
        }
    }

    /// Whether what's opened takes the thread's place, with its own header and list
    /// (`full_place.rs`). A phone shows it its own way.
    pub(super) fn opens_in_place(&self, cx: &App) -> bool {
        !self.is_phone && self.panel_state(cx) == PanelState::Closed
    }

    /// Whether the panel has the thread's place, the thread being one of its tabs: full screen,
    /// or open in a window with no room for it beside the thread.
    pub(super) fn is_panel_full(&self, cx: &App) -> bool {
        match self.panel_state(cx) {
            PanelState::Closed => false,
            PanelState::Open => self.lacks_panel_room,
            PanelState::FullScreen => true,
        }
    }

    /// Before drawing: follows a window resized across a phone's width, or across what the
    /// panel needs beside the thread.
    pub(super) fn sync_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_phone = crate::responsive::has_phone_chrome(window);
        if self.is_phone != is_phone {
            self.change_panel(
                |this, cx| {
                    this.is_phone = is_phone;
                    // A phone draws only the changes over its thread, and a window with the
                    // panel open has nothing in its thread's place.
                    let is_drawn = match this.full_place.open() {
                        Some((_, PanelTab::Changes)) => this.panel_state(cx) == PanelState::Closed,
                        _ => !is_phone,
                    };
                    if !is_drawn {
                        this.clear_full_place();
                    }
                },
                cx,
            );
        }
        let lacks_room = !self.set_widths_with(true, window, cx).panel_fits_beside();
        if self.lacks_panel_room != lacks_room {
            self.change_panel(
                |this, cx| {
                    this.keep_selected_tabs(cx);
                    this.lacks_panel_room = lacks_room;
                },
                cx,
            );
        }
    }

    /// What shows stays in front as the thread's own tab joins the panel's.
    fn keep_selected_tabs(&mut self, cx: &mut Context<Self>) {
        if let Some(thread) = self.active_thread
            && self.panel_state(cx) != PanelState::Closed
        {
            self.update_tabs_of(thread, PanelTabs::keep_selected, cx);
        }
    }

    pub(super) fn set_panel_state(&mut self, state: PanelState, cx: &mut Context<Self>) {
        self.change_panel(
            |this, cx| {
                if state == PanelState::FullScreen {
                    this.keep_selected_tabs(cx);
                }
                this.clear_full_place();
                PanelLayouts::set_side_panel(state, cx);
            },
            cx,
        );
    }

    /// Whether the icon has something to show: a chat with nothing opened has no changes.
    fn can_show_panel(&self, cx: &App) -> bool {
        let Some(thread) = self
            .active_thread
            .filter(|thread| self.open_threads.contains_key(thread))
        else {
            return false;
        };
        self.has_changes(thread, cx)
            || !PanelLayouts::tabs(thread, cx).is_empty()
            || self.thing_in_place(cx).is_some()
            || self.thread_covered_by(thread, cx).is_some()
    }

    /// The thread whose place `thread` has while the panel is closed: the one it was opened
    /// from.
    fn thread_covered_by(&self, thread: ThreadKey, cx: &App) -> Option<ThreadKey> {
        if !self.opens_in_place(cx) {
            return None;
        }
        let parent = self.parent_of(thread, cx)?;
        // One delegated to another machine works there.
        let parent = self.machines.read(cx).working_thread(parent, cx);
        self.thread(parent, cx).map(|_| parent)
    }

    /// The icon, ⌘⌥B: the panel closes, leaving the thread alone with its tabs kept, or shows
    /// them. What has the thread's place then moves beside it, selected, a subthread or a side
    /// chat too; with nothing opened yet there are the thread's changes.
    pub(super) fn toggle_side_panel(
        &mut self,
        _: &ToggleSidePanel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_sheet() {
            self.leave_sheets(window, cx);
        }
        if self.side_panel(cx).is_some() {
            self.set_panel_state(PanelState::Closed, cx);
            return;
        }
        if !self.can_show_panel(cx) {
            return;
        }
        let Some(thread) = self.active_thread else {
            return;
        };
        let in_place = self.thing_in_place(cx).map(|(_, tab)| tab);
        let covered = self
            .thread_covered_by(thread, cx)
            .filter(|_| in_place.is_none());
        self.change_panel(
            |this, cx| {
                if this.panel_state(cx) == PanelState::Closed {
                    this.clear_full_place();
                    PanelLayouts::set_side_panel(PanelState::Open, cx);
                }
                if let Some(tab) = &in_place {
                    this.update_tabs_of(thread, |tabs| tabs.open(tab.clone()), cx);
                } else if covered.is_none() && this.has_changes(thread, cx) {
                    let is_full = this.is_panel_full(cx);
                    this.update_tabs_of(
                        thread,
                        |tabs| {
                            // Over the thread's place too, the icon shows the panel.
                            if is_full && tabs.is_empty() {
                                tabs.open(PanelTab::Changes);
                            } else {
                                tabs.fill(PanelTab::Changes);
                            }
                        },
                        cx,
                    );
                }
            },
            cx,
        );
        if let Some(parent) = covered {
            self.move_beside(thread, parent, window, cx);
        }
        if in_place.is_some() {
            self.focus_panel_tab = in_place;
        }
    }

    /// Shows `parent` with the open thread as a tab beside it, in the view it has: what's typed
    /// in it, where it's scrolled and a dictation into it go along.
    fn move_beside(
        &mut self,
        thread: ThreadKey,
        parent: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = PanelTab::thread(thread);
        self.update_tabs_of(parent, |tabs| tabs.open(tab.clone()), cx);
        self.view_in_tab(thread, window, cx);
        self.open_thread(parent, window, cx);
        self.focus_panel_tab = Some(tab);
    }

    /// A thread gone to with nothing opened yet has its changes in the panel, behind the thread
    /// itself where that's a tab too. A chat has none: it's shown alone.
    pub(super) fn fill_panel(&mut self, thread: ThreadKey, cx: &mut Context<Self>) {
        if self.panel_state(cx) != PanelState::Closed && self.has_changes(thread, cx) {
            self.drop_gone_tabs(thread, cx);
            self.update_tabs_of(thread, |tabs| tabs.fill(PanelTab::Changes), cx);
        }
    }

    /// The button at the end of the tabs: full screen, or the thread back beside the panel.
    pub(super) fn toggle_panel_full_screen(&mut self, cx: &mut Context<Self>) {
        match self.panel_state(cx) {
            PanelState::Closed => {}
            PanelState::Open => self.set_panel_state(PanelState::FullScreen, cx),
            PanelState::FullScreen => self.set_panel_state(PanelState::Open, cx),
        }
    }

    /// Whether something else has the open thread's place: what was opened there, or another
    /// tab of a panel that fills it.
    pub(super) fn is_thread_covered(&self, cx: &App) -> bool {
        self.shown_panel(cx).is_some_and(|(_, tabs)| {
            self.panel_state(cx) == PanelState::Closed
                || self.is_panel_full(cx) && !tabs.shows(&PanelTab::Own)
        })
    }

    /// What covers the open thread, which has the keys in its place.
    pub(super) fn tab_over_thread(&self, cx: &App) -> Option<PanelTab> {
        if !self.is_thread_covered(cx) {
            return None;
        }
        let (_, tabs) = self.shown_panel(cx)?;
        let visible = tabs.visible_groups();
        let group = Some(tabs.focused())
            .filter(|group| visible.contains(group))
            .or(visible.first().copied())?;
        tabs.selected_tab(group).cloned()
    }

    /// Brings the open thread out from under what covers it, as something of it takes the
    /// focus: what's typed next would go nowhere otherwise.
    pub(super) fn show_own_thread(&mut self, cx: &mut Context<Self>) {
        if !self.is_thread_covered(cx) {
            return;
        }
        if self.panel_state(cx) == PanelState::Closed {
            self.leave_full_place(cx);
        } else {
            self.update_panel(|tabs| tabs.open(PanelTab::Own), cx);
        }
    }

    /// The panel's icon, at the title bar's right end as the sidebar's is at its left, lit
    /// while the panel shows.
    pub(super) fn render_panel_icon(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_shown = self.side_panel(cx).is_some();
        div()
            .debug_selector(|| "toggle-side-panel".into())
            .flex_none()
            // Keeps a press on it from starting a window drag.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                IconButton::new(
                    "toggle-side-panel",
                    if is_shown {
                        IconName::ThreadsSidebarRightOpen
                    } else {
                        IconName::ThreadsSidebarRightClosed
                    },
                )
                .icon_size(IconSize::Small)
                .toggle_state(is_shown)
                .disabled(!is_shown && !self.can_show_panel(cx))
                .tooltip(|_, cx| Tooltip::for_action("Toggle Side Panel", &ToggleSidePanel, cx))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_side_panel(&ToggleSidePanel, window, cx)
                })),
            )
    }
}
