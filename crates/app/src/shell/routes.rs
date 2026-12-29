//! What the shell shows as a route (`web_routes`), on every target: which route the current
//! UI state is, what showing a route does, and how a route is titled. The browser's history
//! glue that consumes these stays in `browser.rs`; keeping the mapping itself target-independent
//! lets the phone's navigation — where the list and its open thread are different routes —
//! be tested headlessly.

use gpui::{Context, Window};

use super::{Shell, UsageSheet};
use crate::responsive::has_phone_chrome;
use crate::web_routes::Route;

#[cfg_attr(not(any(test, target_family = "wasm")), allow(dead_code))]
impl Shell {
    /// The route what's on screen now answers to. On the phone the thread list is Home even
    /// while a thread stays open underneath it, because the list is what shows.
    pub(super) fn current_route(&self, window: &Window) -> Route {
        if self.settings_page.is_some() {
            Route::Settings
        } else if let Some((sheet, _)) = &self.usage_sheet {
            match sheet {
                UsageSheet::Usage(_) => Route::Usage,
                UsageSheet::Stats(_) => Route::Stats,
            }
        } else if has_phone_chrome(window) && !self.mobile_showing_thread {
            Route::Home
        } else {
            self.active_thread.map_or(Route::Home, Route::Thread)
        }
    }

    /// Shows what a route names: its thread, view or sheet. On the phone, Home pops a pushed
    /// thread back to the list, so the browser's Back button — which goes Thread → Home —
    /// lands on the list instead of leaving a hidden thread open.
    pub(super) fn show_route(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        match route {
            Route::Thread(thread) => {
                let thread = self.machines.read(cx).working_thread(thread, cx);
                let is_under_sheet = self.active_thread == Some(thread)
                    && (!has_phone_chrome(window) || self.mobile_showing_thread);
                // Back from a sheet: what was open under it stays as it was, where opening the
                // thread would close a file or the changes in its place. A thread that's gone
                // has nothing else to show.
                if self.has_sheet() && (is_under_sheet || self.thread(thread, cx).is_none()) {
                    self.close_sheet(window, cx);
                } else {
                    self.open_thread(thread, window, cx);
                }
            }
            Route::Settings => self.open_settings(&crate::OpenSettings, window, cx),
            Route::Usage => self.open_usage(&crate::OpenUsage, window, cx),
            Route::Stats => self.open_stats(&crate::OpenStats, window, cx),
            Route::Home => {
                if self.settings_page.is_some() {
                    self.close_settings(window, cx);
                }
                if self.usage_sheet.is_some() {
                    self.close_usage_sheet(window, cx);
                }
                self.leave_sheets(window, cx);
                if has_phone_chrome(window) && self.mobile_showing_thread {
                    self.mobile_go_back(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// The browser tab's title at a route, as each of its history entries is named. A thread
    /// that hasn't arrived yet is untitled; its title comes once its first message is answered.
    pub(super) fn route_title(&self, route: Route, cx: &gpui::App) -> String {
        match route {
            Route::Thread(thread) => self.thread(thread, cx).map_or_else(
                || "agentZ".to_string(),
                |thread| format!("{} · agentZ", thread.title),
            ),
            Route::Settings => "Settings · agentZ".to_string(),
            Route::Usage => "Usage · agentZ".to_string(),
            Route::Stats => "Stats · agentZ".to_string(),
            Route::Home => "agentZ".to_string(),
        }
    }
}
