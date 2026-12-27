//! The title bar's switch between the layout modes (`layout_mode`; `design/small-and-wide`,
//! topic 12 A), and going from one to the other with the same thread open.

use gpui::{App, Context, IntoElement, Window};
use ui::{ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonWithIcon, Tooltip, prelude::*};

use super::Shell;
use crate::layout_mode::{self, LayoutMode};
use crate::panel_layouts::PanelLayouts;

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

    pub(super) fn set_mode(
        &mut self,
        mode: LayoutMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if PanelLayouts::mode(cx) != mode {
            PanelLayouts::set_mode(mode, cx);
            self.carry_open_thing(mode, window, cx);
        }
        self.leave_sheets(window, cx);
    }

    /// Closes the sheets over the thread, which gets the focus.
    pub(super) fn leave_sheets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_page = None;
        self.usage_sheet = None;
        self.sheet_previous_focus = None;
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
        self.set_mode(LayoutMode::FullScreen, window, cx);
    }

    pub(super) fn show_side(
        &mut self,
        _: &layout_mode::Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_mode(LayoutMode::Side, window, cx);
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
                    .update(cx, |shell, cx| shell.set_mode(mode, window, cx))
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
