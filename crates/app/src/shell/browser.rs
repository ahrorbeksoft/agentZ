//! The shell in a browser: files dropped on or pasted into the page (`web_transfer`) go to the
//! open thread's composer, as a drop on the desktop app's composer does, and the address bar
//! and the browser's history follow what's shown (`web_routes`).

use std::time::Duration;

use gpui::{Context, Window};

use super::{Shell, ThreadView};
use crate::web_routes::Route;
use crate::web_transfer::Transfer;

impl Shell {
    pub(crate) fn take_transfer(
        &mut self,
        transfer: Transfer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_sheet() {
            return;
        }
        let view = self
            .active_thread
            .and_then(|thread_id| self.open_threads.get(&thread_id))
            .map(|open_thread| open_thread.view.clone());
        let Some(ThreadView::Agent(view)) = view else {
            return;
        };
        view.update(cx, |view, cx| match transfer {
            Transfer::Files(files) => view.attach_browser_files(files, window, cx),
            Transfer::Refused(reasons) => view.attachments_refused(&reasons, cx),
            Transfer::Folder(name) => view.attachment_failed(
                format!("{name} is a folder, which a browser can't attach. Drop its files."),
                cx,
            ),
        });
    }
}

/// The browser's history, kept in step with what's shown (`web_routes`).
mod history {
    use std::cell::RefCell;

    use crate::web_routes::Route;

    #[derive(Clone, Copy)]
    pub(super) enum PendingRoute {
        /// Waiting for the thread the page was opened at to arrive with its machine.
        Waiting { route: Route, asked_at: f64 },
        /// `show_route` has been deferred for the initial route and hasn't finished yet.
        Applying(Route),
    }

    thread_local! {
        /// The path last put in the address bar.
        pub(super) static SHOWN: RefCell<Option<String>> = const { RefCell::new(None) };
        /// The route the page was opened at, until its machine has it and `show_route` runs,
        /// with when it was asked for (`Date.now()`), to stop waiting for one that never comes.
        pub(super) static OPENED_AT: RefCell<Option<PendingRoute>> = const { RefCell::new(None) };
        /// Set by Back or Forward: what they show next takes the place of the entry they
        /// went to, keeping the entries after it for Forward.
        pub(super) static REPLACE_NEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub(super) fn has_pending_route() -> bool {
        OPENED_AT.with(|opened| opened.borrow().is_some())
    }

    pub(super) fn take_applying(route: Route) -> bool {
        OPENED_AT.with(|opened| {
            let mut opened = opened.borrow_mut();
            if matches!(*opened, Some(PendingRoute::Applying(pending)) if pending == route) {
                *opened = None;
                true
            } else {
                false
            }
        })
    }

    pub(super) fn location_path() -> String {
        web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_default()
    }

    /// Names the tab, as each history entry is named.
    pub(super) fn show_title(title: &str) {
        thread_local! {
            static TITLE: RefCell<String> = const { RefCell::new(String::new()) };
        }
        if TITLE.with(|shown| *shown.borrow() == title) {
            return;
        }
        if let Some(document) = web_sys::window().and_then(|window| window.document()) {
            document.set_title(title);
        }
        TITLE.with(|shown| *shown.borrow_mut() = title.to_string());
    }

    /// Puts `path` in the address bar as a new entry, or in place of the current one.
    pub(super) fn show(path: &str, replace: bool) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(history) = window.history() else {
            return;
        };
        let shown = if replace {
            history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(path))
        } else {
            history.push_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(path))
        };
        if let Err(error) = shown {
            log::warn!("couldn't show {path} in the address bar: {error:?}");
        }
    }

    /// Signals `index.html` once the initial route is mounted so the per-page loading skeleton
    /// cross-fades straight into the target page without flashing an intermediate empty state.
    pub(super) fn mark_ready() {
        thread_local! {
            static SIGNALED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        if SIGNALED.with(|signaled| signaled.replace(true)) {
            return;
        }
        let Some(window) = web_sys::window() else {
            return;
        };
        if let Some(root) = window.document().and_then(|doc| doc.document_element()) {
            root.set_attribute("data-agentz-ready", "1").ok();
        }
        if let Ok(event) = web_sys::Event::new("agentz-ready") {
            window.dispatch_event(&event).ok();
        }
    }
}

/// How long the page waits for the thread it was opened at to arrive with its machine.
const OPENED_THREAD_WAIT_MS: f64 = 30_000.;

impl Shell {
    /// Starts keeping the address bar in step: the thread the page was opened at opens once
    /// its machine has it, and Back and Forward show what was shown.
    pub(crate) fn listen_to_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use futures::StreamExt as _;
        use wasm_bindgen::JsCast as _;
        use wasm_bindgen::closure::Closure;

        let opened_at = Route::parse(&history::location_path());
        if opened_at != Route::Home {
            history::OPENED_AT.with(|opened| {
                *opened.borrow_mut() = Some(history::PendingRoute::Waiting {
                    route: opened_at,
                    asked_at: js_sys::Date::now(),
                });
            });
            // Nothing else may draw the page once the wait is over.
            let wait = Duration::from_millis(OPENED_THREAD_WAIT_MS as u64 + 100);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        let (sender, mut popped) = futures::channel::mpsc::unbounded::<String>();
        let on_pop = Closure::<dyn FnMut()>::new(move || {
            sender.unbounded_send(history::location_path()).ok();
        });
        if let Some(browser) = web_sys::window() {
            browser
                .add_event_listener_with_callback("popstate", on_pop.as_ref().unchecked_ref())
                .ok();
        }
        // Kept for as long as the page.
        on_pop.forget();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(path) = popped.next().await {
                let applied = this.update_in(cx, |this, window, cx| {
                    history::SHOWN.with(|shown| *shown.borrow_mut() = Some(path.clone()));
                    history::OPENED_AT.with(|opened| opened.borrow_mut().take());
                    history::REPLACE_NEXT.with(|replace| replace.set(true));
                    this.show_route(Route::parse(&path), window, cx);
                });
                if applied.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Whether the shell is still waiting to open the route the browser page loaded at.
    pub(super) fn has_pending_browser_route(&self) -> bool {
        history::has_pending_route()
    }

    /// Called as the shell draws: opens the thread the page was opened at once it's there,
    /// and otherwise puts what's shown in the address bar, as a new entry of the history.
    pub(super) fn sync_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let route = self.current_route(window);
        if let Some(pending) = history::OPENED_AT.with(|opened| *opened.borrow()) {
            match pending {
                history::PendingRoute::Applying(_) => return,
                history::PendingRoute::Waiting {
                    route: opened_at,
                    asked_at,
                } => {
                    let arrived = match opened_at {
                        Route::Thread(thread) => self.thread(thread, cx).is_some(),
                        Route::Home | Route::Settings | Route::Usage | Route::Stats => true,
                    };
                    // It wins over the new thread the app opens as it starts, until it's clearly
                    // not coming: its machine has answered without it, or doesn't answer.
                    let is_deleted = matches!(
                        opened_at,
                        Route::Thread(thread) if self.is_deleted(thread, cx)
                    );
                    let gave_up =
                        is_deleted || js_sys::Date::now() - asked_at > OPENED_THREAD_WAIT_MS;
                    if arrived && !gave_up {
                        history::OPENED_AT.with(|opened| {
                            *opened.borrow_mut() = Some(history::PendingRoute::Applying(opened_at));
                        });
                        cx.defer_in(window, move |this, window, cx| {
                            if history::take_applying(opened_at) {
                                this.show_route(opened_at, window, cx);
                                history::mark_ready();
                            }
                        });
                        return;
                    }
                    if !gave_up {
                        return;
                    }
                    history::OPENED_AT.with(|opened| opened.borrow_mut().take());
                    cx.defer_in(window, |this, window, cx| {
                        this.open_pending_draft(window, cx);
                    });
                }
            }
        }
        history::mark_ready();
        // Signed in without Remember me, the browser's history keeps no thread's title or
        // address: a public computer's next user could read them there (`browser_data.rs`).
        // Back and Forward then stay on the page.
        let remembered = crate::web_storage::is_remembered();
        let (path, title) = if remembered {
            (route.path(), self.route_title(route, cx))
        } else {
            ("/".to_string(), "agentZ".to_string())
        };
        let previous = history::SHOWN.with(|shown| shown.borrow().clone());
        history::show_title(&title);
        let replace_next = history::REPLACE_NEXT.with(|replace| replace.replace(false));
        if previous.as_deref() == Some(path.as_str()) {
            return;
        }
        // The page's first address is replaced, so Back leaves the app as it came.
        history::show(&path, previous.is_none() || replace_next || !remembered);
        history::SHOWN.with(|shown| *shown.borrow_mut() = Some(path));
    }
}

impl Shell {
    /// t3code's favicon badge in a browser: the count of threads waiting on the user, on the
    /// tab's icon, as the dock's badge shows it for the desktop app.
    pub(super) fn sync_badge(&self, cx: &gpui::App) {
        thread_local! {
            static SHOWN: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
        }
        let count = self.waiting_thread_count(cx);
        if SHOWN.with(|shown| shown.replace(Some(count))) == Some(count) {
            return;
        }
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        let Ok(Some(icon)) = document.query_selector("link[rel=icon]") else {
            return;
        };
        let href = if count == 0 {
            "/icon.svg".to_string()
        } else {
            // The page's own icon (`site/icon.svg`) with the count over its corner: a favicon
            // drawn from an SVG loads nothing else, so it's all in one.
            const ICON: &str = include_str!("../../../../site/icon.svg");
            let label = if count > 9 {
                "9+".to_string()
            } else {
                count.to_string()
            };
            let badge = format!(
                "<circle cx=\"760\" cy=\"264\" r=\"264\" fill=\"#e5484d\"/>\
                 <text x=\"760\" y=\"370\" font-family=\"sans-serif\" font-size=\"300\" \
                 font-weight=\"700\" fill=\"white\" text-anchor=\"middle\">{label}</text></svg>"
            );
            let svg = ICON.trim_end().trim_end_matches("</svg>").to_string() + &badge;
            let encoded =
                percent_encoding::utf8_percent_encode(&svg, percent_encoding::NON_ALPHANUMERIC);
            format!("data:image/svg+xml,{encoded}")
        };
        icon.set_attribute("href", &href).ok();
    }
}
