//! The title bar's switch between the layout modes (`layout_mode`; `design/small-and-wide`,
//! topic 12 A), and going from one to another. Full Screen and Side show a thread, and
//! Workspace its panes (`workspace.rs`), the thread open in one being the one in focus in the
//! next.

use gpui::{App, Context, IntoElement, Window};
use ui::{ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonWithIcon, Tooltip, prelude::*};

use super::Shell;
use crate::layout_mode::{self, LayoutMode};
use crate::panel_layouts::PanelLayouts;

/// What the main area shows: a thread, or the workspaces' panes. The layout mode says.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MainView {
    Agents,
    Workspaces,
}

impl Shell {
    /// The mode the main area is in. A phone has no room to choose in: a thread's changes and
    /// terminals open there as they do in Side.
    pub(super) fn mode(&self, cx: &App) -> LayoutMode {
        match PanelLayouts::mode(cx) {
            LayoutMode::FullScreen if self.is_phone => LayoutMode::Side,
            mode => mode,
        }
    }

    /// Follows a window resized across a phone's width, where the mode can change.
    pub(super) fn sync_phone(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_phone = crate::responsive::has_phone_chrome(window);
        if self.is_phone != is_phone {
            self.is_phone = is_phone;
            self.sync_panel(cx);
        }
    }

    pub(super) fn view(&self, cx: &App) -> MainView {
        if self.mode(cx).shows_threads() {
            MainView::Agents
        } else {
            MainView::Workspaces
        }
    }

    pub(super) fn set_view(&mut self, view: MainView, window: &mut Window, cx: &mut Context<Self>) {
        let mode = match view {
            MainView::Agents => PanelLayouts::threads_mode(cx),
            MainView::Workspaces => LayoutMode::Workspace,
        };
        self.set_mode(mode, window, cx);
    }

    pub(super) fn set_mode(
        &mut self,
        mode: LayoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_page = None;
        self.usage_sheet = None;
        self.sheet_previous_focus = None;
        self.change_mode(mode, window, cx);
        self.focus_main(window, cx);
        self.mark_active_thread_viewed(window, cx);
        self.sync_panel(cx);
        self.open_pending_draft(window, cx);
    }

    pub(super) fn show_full_screen(
        &mut self,
        _: &layout_mode::FullScreen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_mode(LayoutMode::FullScreen, window, cx);
    }

    pub(super) fn show_side(
        &mut self,
        _: &layout_mode::Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_mode(LayoutMode::Side, window, cx);
    }

    pub(super) fn show_workspace(
        &mut self,
        _: &layout_mode::Workspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_mode(LayoutMode::Workspace, window, cx);
    }

    /// Goes to `mode`, for the caller to focus and sync what it shows.
    pub(super) fn change_mode(
        &mut self,
        mode: LayoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.view(cx);
        let threads_mode = PanelLayouts::threads_mode(cx);
        PanelLayouts::set_mode(mode, cx);
        if PanelLayouts::threads_mode(cx) != threads_mode {
            self.carry_open_thing(mode, window, cx);
        }
        let view = self.view(cx);
        if view != before {
            self.carry_drafts(view, cx);
            self.spaces_view.update(cx, |spaces_view, cx| {
                spaces_view.set_visible(view == MainView::Workspaces, window, cx)
            });
        }
    }

    /// Zed's ToggleButtonGroup, filled, its selected side tinted with the accent
    /// (`design/theme-colors`, topic 3): each mode's icon and name, or its icon alone where
    /// the title bar has no room, with its key in the tooltip.
    pub(super) fn render_mode_switch(
        &self,
        icons_only: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let shell = cx.entity().downgrade();
        let mode = self.mode(cx);
        let segment = |mode: LayoutMode| {
            let shell = shell.clone();
            let on_click = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| shell.switch_mode(mode, window, cx))
                    .ok();
            };
            let segment = if icons_only {
                ToggleButtonWithIcon::icon_only(mode.label(), mode.icon(), on_click)
            } else {
                ToggleButtonWithIcon::new(mode.label(), mode.icon(), on_click)
            };
            segment
                .tooltip(move |_, cx| Tooltip::for_action(mode.label(), mode.action().as_ref(), cx))
        };
        ToggleButtonGroup::single_row("layout-mode", LayoutMode::ALL.map(segment))
            .style(ToggleButtonGroupStyle::Filled)
            .auto_width()
            .label_size(LabelSize::Small)
            .selected_index(
                LayoutMode::ALL
                    .iter()
                    .position(|candidate| *candidate == mode)
                    .unwrap_or_default(),
            )
    }
}
