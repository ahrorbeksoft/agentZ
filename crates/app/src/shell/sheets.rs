//! The sheets over the dimmed window, as Zed's settings window laid out inside this one
//! (`design/planned-ui`, topic 1): Settings, and Usage and Stats, each a sheet of its own
//! (`design/usage-stats`, topic 2 B). One shows at a time, and a click on the dimmed app
//! closes it. Each grows with the window, centered under the title bar: 85% of it, between
//! [`SHEET_MIN`] and [`SHEET_MAX`] (`design/composer-subthreads` topic 12 A, which the user
//! took in place of 12 B's almost-the-whole-window: "they're so big").

use gpui::{
    AnyElement, BoxShadow, Context, Decorations, Entity, Focusable as _, MouseButton, Size, Window,
    size,
};
use ui::prelude::*;
use ui::utils::{WithRemSize, touch_rem_size};

use super::Shell;
use super::title_bar::TITLE_BAR_HEIGHT;
use crate::settings_page::SETTINGS_CORNER_RADIUS;
use crate::stats_view::{StatsView, StatsViewEvent};
use crate::usage_view::{UsageView, UsageViewEvent};
use crate::window_decorations::{self, RoundedTopCorners as _};
use crate::{NewThread, OpenStats, OpenUsage};

/// The least a sheet keeps from the window's edges (and from the title bar).
pub(super) const SHEET_INSET: Pixels = px(24.);
/// The share of the window under the title bar a sheet takes, between its least and most.
const SHEET_SHARE: f32 = 0.85;
pub(super) const SHEET_MIN: Size<Pixels> = size(px(860.), px(580.));
pub(super) const SHEET_MAX: Size<Pixels> = size(px(1020.), px(820.));
/// How much the window, title bar included, dims under a sheet.
const SHEET_DIM: f32 = 0.45;

/// A sheet's size in the space under the title bar: its share of it between [`SHEET_MIN`] and
/// [`SHEET_MAX`], never closer than [`SHEET_INSET`] to the edges.
pub(super) fn sheet_size(space: Size<Pixels>) -> Size<Pixels> {
    let side = |space: Pixels, least: Pixels, most: Pixels| {
        (space * SHEET_SHARE)
            .clamp(least, most)
            .min(space - SHEET_INSET * 2.)
            .max(px(0.))
    };
    size(
        side(space.width, SHEET_MIN.width, SHEET_MAX.width),
        side(space.height, SHEET_MIN.height, SHEET_MAX.height),
    )
}

/// Usage or Stats, shown as a sheet as Settings is.
#[derive(Clone)]
pub(super) enum UsageSheet {
    Usage(Entity<UsageView>),
    Stats(Entity<StatsView>),
}

impl UsageSheet {
    fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        match self {
            Self::Usage(view) => view.focus_handle(cx),
            Self::Stats(view) => view.focus_handle(cx),
        }
    }

    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::Stats(_) => "stats",
        }
    }

    fn into_any_element(self) -> AnyElement {
        match self {
            Self::Usage(view) => view.into_any_element(),
            Self::Stats(view) => view.into_any_element(),
        }
    }
}

impl Shell {
    /// Closes the sheets over the thread, which gets the focus.
    pub(super) fn leave_sheets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_settings(cx);
        self.usage_sheet = None;
        self.sheet_previous_focus = None;
        self.focus_main(window, cx);
        self.mark_shown_threads_viewed(window, cx);
        self.sync_panel(cx);
        self.open_pending_draft(window, cx);
    }

    /// Whether a sheet is over the window: Settings, Usage or Stats.
    pub(super) fn has_sheet(&self) -> bool {
        self.settings_page.is_some() || self.usage_sheet.is_some()
    }

    /// The title bar's share of the dim under a sheet. It doesn't take the mouse: the title
    /// bar under it still drags the window and its window buttons still work.
    pub(super) fn render_title_bar_dim(&self, window: &Window) -> Option<AnyElement> {
        if crate::responsive::is_phone(window) {
            return None;
        }
        Some(
            div()
                .debug_selector(|| "sheet-title-bar-dim".into())
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(TITLE_BAR_HEIGHT)
                .bg(gpui::black().opacity(SHEET_DIM))
                .map(|dim| match window_decorations::frame(window) {
                    Decorations::Client { tiling } => dim.rounded_top_corners(tiling),
                    Decorations::Server => dim,
                })
                .into_any_element(),
        )
    }

    /// The sheet shown, `name` naming its elements in tests (`settings-sheet`, `usage-sheet`):
    /// centered under the title bar, [`sheet_size`] for the window.
    pub(super) fn render_sheet(
        &self,
        name: &'static str,
        content: AnyElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if crate::responsive::has_phone_chrome(window) {
            let insets = crate::responsive::SafeAreaInsets::current();
            return div()
                .id(SharedString::from(format!("{name}-sheet-backdrop")))
                .debug_selector(move || format!("{name}-sheet-backdrop"))
                .absolute()
                .inset_0()
                // The header's color runs on under the status bar.
                .bg(cx.theme().colors().panel_background)
                .occlude()
                .pt(insets.top)
                .pl(insets.left)
                .pr(insets.right)
                .child(
                    div()
                        .id(SharedString::from(format!("{name}-sheet")))
                        .debug_selector(move || format!("{name}-sheet"))
                        .size_full()
                        .bg(cx.theme().colors().editor_background)
                        .child(
                            WithRemSize::new(touch_rem_size(window.rem_size(), cx))
                                .size_full()
                                .child(content),
                        ),
                )
                .into_any_element();
        }
        let viewport = window.viewport_size();
        let sheet_size = sheet_size(size(
            viewport.width,
            (viewport.height - TITLE_BAR_HEIGHT).max(px(0.)),
        ));
        let backdrop = format!("{name}-backdrop");
        let sheet = format!("{name}-sheet");
        let fills_space = crate::responsive::is_narrow_desktop(window);
        div()
            .id(SharedString::from(backdrop.clone()))
            .debug_selector(move || backdrop)
            .absolute()
            .top(TITLE_BAR_HEIGHT)
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(SHEET_DIM))
            // As the modal layer: nothing under it gets the mouse, and pressing on it closes.
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_sheet(window, cx)),
            )
            .child(
                div()
                    .id(SharedString::from(sheet.clone()))
                    .debug_selector(move || sheet)
                    .flex_none()
                    .map(|sheet| {
                        if fills_space {
                            sheet.w_full().h_full()
                        } else {
                            sheet
                                .w(sheet_size.width)
                                .h(sheet_size.height)
                                .rounded(SETTINGS_CORNER_RADIUS)
                                .shadow(vec![
                                    BoxShadow::new(px(0.), px(24.), gpui::black().opacity(0.55))
                                        .blur_radius(px(64.)),
                                ])
                        }
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content),
            )
            .into_any_element()
    }

    /// The open sheet, to draw over the window.
    pub(super) fn shown_sheet(&self) -> Option<(&'static str, AnyElement)> {
        if let Some((page, _)) = &self.settings_page {
            return Some(("settings", page.clone().into_any_element()));
        }
        let (sheet, _) = self.usage_sheet.as_ref()?;
        Some((sheet.name(), sheet.clone().into_any_element()))
    }

    pub(super) fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_page.is_some() {
            self.close_settings(window, cx);
        } else {
            self.close_usage_sheet(window, cx);
        }
    }

    /// Closes whatever sheet is open for another, which keeps the focus to give back.
    /// Returns whether one was open.
    pub(super) fn replace_sheet(&mut self, cx: &mut Context<Self>) -> bool {
        let had_settings = self.drop_settings(cx);
        let had_sheet = self.usage_sheet.take().is_some();
        had_settings || had_sheet
    }

    pub(super) fn open_usage(
        &mut self,
        _: &OpenUsage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((sheet @ UsageSheet::Usage(_), _)) = &self.usage_sheet {
            window.focus(&sheet.focus_handle(cx), cx);
            return;
        }
        let view = cx.new(UsageView::new);
        let subscription =
            cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                UsageViewEvent::Close => this.close_usage_sheet(window, cx),
                UsageViewEvent::OpenStats => this.open_stats(&OpenStats, window, cx),
                UsageViewEvent::Confirm(request) => {
                    this.open_confirm_dialog(request.clone(), window, cx)
                }
                UsageViewEvent::OpenAccount { machine, agent_id } => {
                    this.open_agent_accounts(*machine, agent_id, window, cx)
                }
                UsageViewEvent::InstallAgent { machine } => {
                    this.open_machine_registry(*machine, window, cx)
                }
                UsageViewEvent::AddAccount { machine, agent_id } => {
                    this.open_add_account(*machine, agent_id.as_ref(), window, cx)
                }
            });
        self.show_usage_sheet(UsageSheet::Usage(view), subscription, window, cx);
    }

    pub(super) fn open_stats(
        &mut self,
        _: &OpenStats,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((sheet @ UsageSheet::Stats(_), _)) = &self.usage_sheet {
            window.focus(&sheet.focus_handle(cx), cx);
            return;
        }
        let view = cx.new(StatsView::new);
        let subscription =
            cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                StatsViewEvent::Close => this.close_usage_sheet(window, cx),
                StatsViewEvent::OpenUsage => this.open_usage(&OpenUsage, window, cx),
                StatsViewEvent::NewThread => {
                    this.close_usage_sheet(window, cx);
                    this.new_thread(&NewThread, window, cx)
                }
            });
        self.show_usage_sheet(UsageSheet::Stats(view), subscription, window, cx);
    }

    fn show_usage_sheet(
        &mut self,
        sheet: UsageSheet,
        subscription: gpui::Subscription,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.replace_sheet(cx) {
            self.sheet_previous_focus = window.focused(cx);
        }
        window.focus(&sheet.focus_handle(cx), cx);
        self.usage_sheet = Some((sheet, subscription));
        cx.notify();
    }

    pub(super) fn close_usage_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.usage_sheet.take().is_none() {
            return;
        }
        self.give_back_sheet_focus(window, cx);
    }

    /// Focus goes back where it was as the sheet opened, unless that's gone meanwhile.
    pub(super) fn give_back_sheet_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self
            .sheet_previous_focus
            .take()
            .filter(|focus| focus.is_rendered(window))
        {
            Some(focus) => window.focus(&focus, cx),
            None => self.focus_main(window, cx),
        }
        self.mark_shown_threads_viewed(window, cx);
        self.open_pending_draft(window, cx);
        cx.notify();
    }

    /// The open Usage or Stats sheet's focus, which takes focus back from what it opened.
    pub(super) fn usage_sheet_focus(&self, cx: &App) -> Option<gpui::FocusHandle> {
        self.usage_sheet
            .as_ref()
            .map(|(sheet, _)| sheet.focus_handle(cx))
    }
}
