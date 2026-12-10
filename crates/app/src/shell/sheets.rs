//! The sheets over the dimmed window, as Zed's settings window laid out inside this one
//! (`design/planned-ui`, topic 1): Settings, and Usage and Stats, each a sheet of its own
//! (`design/usage-stats`, topic 2 B). One shows at a time, and a click on the dimmed app
//! closes it. Each covers the window but the title bar, 24 px in from its edges, and follows
//! the window as it resizes (`design/composer-subthreads` topic 12 B, as t3code's Settings and
//! Usage pages take the window).

use gpui::{AnyElement, BoxShadow, Context, Entity, Focusable as _, MouseButton, Window};
use ui::prelude::*;

use super::Shell;
use super::title_bar::TITLE_BAR_HEIGHT;
use crate::settings_page::SETTINGS_CORNER_RADIUS;
use crate::stats_view::{StatsView, StatsViewEvent};
use crate::usage_view::{UsageView, UsageViewEvent};
use crate::{OpenStats, OpenUsage};

/// How far in from the window's edges (and from the title bar) a sheet sits.
pub(super) const SHEET_INSET: Pixels = px(24.);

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
    /// Whether a sheet is over the window: Settings, Usage or Stats.
    pub(super) fn has_sheet(&self) -> bool {
        self.settings_page.is_some() || self.usage_sheet.is_some()
    }

    /// The sheet shown, `name` naming its elements in tests (`settings-sheet`, `usage-sheet`):
    /// the window below the title bar, [`SHEET_INSET`] in from its edges.
    pub(super) fn render_sheet(
        &self,
        name: &'static str,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let backdrop = format!("{name}-backdrop");
        let sheet = format!("{name}-sheet");
        div()
            .id(SharedString::from(backdrop.clone()))
            .debug_selector(move || backdrop)
            .absolute()
            .top(TITLE_BAR_HEIGHT)
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .p(SHEET_INSET)
            .bg(gpui::black().opacity(0.45))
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
                    .size_full()
                    .rounded(SETTINGS_CORNER_RADIUS)
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(24.), gpui::black().opacity(0.55))
                            .blur_radius(px(64.)),
                    ])
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content),
            )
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
    pub(super) fn replace_sheet(&mut self) -> bool {
        let had_settings = self.settings_page.take().is_some();
        if had_settings {
            self.account_dialog = None;
        }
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
                UsageViewEvent::Confirm(request) => {
                    this.open_confirm_dialog(request.clone(), window, cx)
                }
                UsageViewEvent::OpenAccount { machine, agent_id } => {
                    this.open_agent_accounts(*machine, agent_id, window, cx)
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
        if !self.replace_sheet() {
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
        self.mark_active_thread_viewed(window, cx);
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
