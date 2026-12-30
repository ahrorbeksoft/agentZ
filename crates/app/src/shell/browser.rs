//! The shell in a browser: files dropped on or pasted into the page (`web_transfer`) go to the
//! open thread's composer, as a drop on the desktop app's composer does, and the address bar
//! and the browser's history follow what's shown (`web_routes`).

use std::time::Duration;

use gpui::{Context, Window};

use super::back_stack::{BackEntry, HistoryStep, next_step};
use super::browser_tab::TabMark;
use super::{Shell, ThreadView};
use crate::responsive::has_phone_chrome;
use crate::web_routes::Route;
use crate::web_transfer::Transfer;

impl Shell {
    /// Keeps what's typed and shown as the page goes to the background, where a phone may end
    /// it without a word.
    pub(crate) fn keep_all_when_hidden(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_visibility(window, |this, visibility, window, cx| {
            if visibility.is_visible() {
                return;
            }
            for open_thread in this.open_threads.values() {
                if let ThreadView::Agent(view) = &open_thread.view {
                    view.update(cx, |view, cx| view.save_unsent_text_now(cx));
                }
            }
            for client in this.machines.read(cx).clients().to_vec() {
                client.update(cx, |client, cx| client.write_local_copy_now(cx));
            }
            // What was about to be drawn won't be until the tab shows again.
            this.sync_tab(window, cx);
        })
        .detach();
    }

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

    use super::BackEntry;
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

    /// The browser's entries of a phone's page, which mirror what's shown there.
    #[derive(Default)]
    pub(super) struct PhoneEntries {
        pub(super) entries: Vec<BackEntry>,
        /// Going back was asked of the browser, which does it in its own time and tells of it
        /// with a `popstate` that isn't the user's; since when (`Date.now()`).
        pub(super) going_back_since: Option<f64>,
    }

    thread_local! {
        pub(super) static PHONE: RefCell<PhoneEntries> = RefCell::default();
    }

    /// The place in [`PhoneEntries::entries`] of the browser's current entry, kept with it so
    /// a `popstate` tells how far the user went.
    pub(super) fn phone_index() -> Option<usize> {
        let state = web_sys::window()?.history().ok()?.state().ok()?;
        state
            .as_f64()
            .filter(|index| *index >= 0. && *index < 100.)
            .map(|index| index as usize)
    }

    /// Puts a phone's entry in the history, named by its place alone: a public computer's
    /// history keeps nothing of the user's.
    pub(super) fn put_phone_entry(index: usize, path: &str, replace: bool) {
        let Some(history) = web_sys::window().and_then(|window| window.history().ok()) else {
            return;
        };
        let state = wasm_bindgen::JsValue::from_f64(index as f64);
        let put = if replace {
            history.replace_state_with_url(&state, "", Some(path))
        } else {
            history.push_state_with_url(&state, "", Some(path))
        };
        if let Err(error) = put {
            log::warn!("couldn't add to the browser's history: {error:?}");
        }
    }

    /// Whether the user has touched the page yet. Chrome skips an entry that a page left
    /// before that when going back, so none is added until then.
    pub(super) fn is_page_touched() -> bool {
        let activation = web_sys::window().and_then(|window| {
            js_sys::Reflect::get(window.navigator().as_ref(), &"userActivation".into()).ok()
        });
        activation
            .filter(|activation| activation.is_object())
            .and_then(|activation| js_sys::Reflect::get(&activation, &"hasBeenActive".into()).ok())
            .and_then(|active| active.as_bool())
            .unwrap_or(true)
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

/// How long the browser may take to go back where it was asked to, before it's asked again.
const GOING_BACK_MS: f64 = 3_000.;

impl Shell {
    /// Has the browser's history mirror what a phone shows (`back_stack.rs`). Called as the
    /// shell draws; it looks once the frame is there, whose focus says whether a menu is open.
    pub(super) fn sync_phone_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !has_phone_chrome(window) || history::has_pending_route() {
            return;
        }
        cx.defer_in(window, |this, window, cx| {
            let wanted = this.back_stack(window, cx);
            history::PHONE.with(|phone| {
                let mut phone = phone.borrow_mut();
                if phone
                    .going_back_since
                    .is_some_and(|since| js_sys::Date::now() - since < GOING_BACK_MS)
                {
                    return;
                }
                phone.going_back_since = None;
                if phone.entries.is_empty() {
                    // A reload keeps the entries of before, and the current one's place among
                    // them: what they were is as good as what's wanted there.
                    let index = history::phone_index().unwrap_or(0);
                    phone.entries = wanted.iter().copied().take(index + 1).collect();
                    let missing = index + 1 - phone.entries.len();
                    let top = *wanted.last().unwrap_or(&BackEntry::Page(Route::Home));
                    phone.entries.extend(std::iter::repeat_n(top, missing));
                    if history::phone_index().is_none() {
                        history::put_phone_entry(0, &history::location_path(), true);
                    }
                    if index == 0 && wanted.len() > 1 {
                        // Opened at a thread's address: the list goes under it.
                        phone.entries = vec![top];
                    }
                }
                while let Some(step) = next_step(&phone.entries, &wanted) {
                    match step {
                        HistoryStep::Back(count) => {
                            let Some(browser) =
                                web_sys::window().and_then(|window| window.history().ok())
                            else {
                                return;
                            };
                            phone.going_back_since = Some(js_sys::Date::now());
                            // The rest once the browser is there.
                            if let Err(error) = browser.go_with_delta(-(count as i32)) {
                                log::warn!("couldn't go back in the history: {error:?}");
                            }
                            return;
                        }
                        HistoryStep::Replace(entry) => {
                            if entry == BackEntry::Page(Route::Home) && !history::is_page_touched()
                            {
                                return;
                            }
                            phone.entries.pop();
                            phone.entries.push(entry);
                            let path = phone_path(&phone.entries);
                            history::put_phone_entry(phone.entries.len() - 1, &path, true);
                        }
                        HistoryStep::Push(entry) => {
                            if !history::is_page_touched() {
                                return;
                            }
                            phone.entries.push(entry);
                            let path = phone_path(&phone.entries);
                            history::put_phone_entry(phone.entries.len() - 1, &path, false);
                        }
                    }
                }
            });
        });
    }

    /// The browser moved through a phone's history: where the app sent it, or, going back, as
    /// the user's Back or swipe asked, which closes what's on top until it shows that entry.
    fn phone_history_moved(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let index = history::phone_index().unwrap_or(0);
        let (asked, before) = history::PHONE.with(|phone| {
            let mut phone = phone.borrow_mut();
            let before = phone.entries.len();
            phone.entries.truncate(index + 1);
            (phone.going_back_since.take().is_none(), before)
        });
        if asked {
            if index < before {
                for _ in index + 1..before {
                    if !self.go_back(window, cx) {
                        break;
                    }
                }
            } else {
                // Forward, to what was closed: a page opens again, and a dialog doesn't.
                history::PHONE.with(|phone| {
                    let mut phone = phone.borrow_mut();
                    let top = phone.entries.last().copied();
                    let top = top.unwrap_or(BackEntry::Page(Route::Home));
                    phone.entries.resize(index + 1, top);
                });
                self.show_route(Route::parse(path), window, cx);
            }
        }
        // The history is brought in step with what that left as the shell draws.
        cx.notify();
    }
}

/// The address of the top page among `entries`, or the app's own signed in without Remember
/// me, as [`Shell::sync_route`] has it.
fn phone_path(entries: &[BackEntry]) -> String {
    entries
        .iter()
        .rev()
        .find_map(|entry| match entry {
            BackEntry::Page(route) => Some(route.path()),
            BackEntry::Layer(_) => None,
        })
        .filter(|_| crate::web_storage::is_remembered())
        .unwrap_or_else(|| "/".to_string())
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
        // Entries wait for the page to be touched (`history::is_page_touched`), which it counts
        // as only once the touch has been handled: what the first one opened gets its then.
        let (sender, touched) = futures::channel::oneshot::channel::<()>();
        let mut sender = Some(sender);
        let on_touch = Closure::<dyn FnMut()>::new(move || {
            if let Some(sender) = sender.take() {
                sender.send(()).ok();
            }
        });
        if let Some(browser) = web_sys::window() {
            browser
                .add_event_listener_with_callback("touchend", on_touch.as_ref().unchecked_ref())
                .ok();
        }
        on_touch.forget();
        cx.spawn(async move |this, cx| {
            if touched.await.is_ok() {
                this.update(cx, |_, cx| cx.notify()).ok();
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(path) = popped.next().await {
                let applied = this.update_in(cx, |this, window, cx| {
                    // Whatever the page was opened at, the user goes elsewhere.
                    history::OPENED_AT.with(|opened| opened.borrow_mut().take());
                    if has_phone_chrome(window) {
                        this.phone_history_moved(&path, window, cx);
                        return;
                    }
                    history::SHOWN.with(|shown| *shown.borrow_mut() = Some(path.clone()));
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
        // Signed in without Remember me, the browser's history keeps no thread's address, nor
        // its title: a public computer's next user could read them there (`browser_data.rs`).
        // Back and Forward then stay on the page.
        let remembered = crate::web_storage::is_remembered();
        let path = if remembered {
            route.path()
        } else {
            "/".to_string()
        };
        if has_phone_chrome(window) {
            // `sync_phone_history` keeps the address with the rest of a phone's entries.
            history::SHOWN.with(|shown| *shown.borrow_mut() = Some(path));
            return;
        }
        // Turned on its side a phone is wide enough for the desktop's entries, which know no
        // place: upright again, it starts from the one it's at.
        history::PHONE.with(|phone| *phone.borrow_mut() = history::PhoneEntries::default());
        let previous = history::SHOWN.with(|shown| shown.borrow().clone());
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
    /// Shows what the threads do on the tab (`browser_tab.rs`). Called as the shell draws, and as
    /// threads change while the tab is in the background, where the browser draws nothing: that's
    /// when the tab is all the user sees.
    pub(super) fn sync_tab(&self, window: &Window, cx: &gpui::App) {
        thread_local! {
            static SHOWN: std::cell::Cell<Option<TabMark>> = const { std::cell::Cell::new(None) };
        }
        let counts = self.machines.read(cx).thread_counts(cx);
        if !history::has_pending_route() {
            // Signed in without Remember me, the browser's history keeps no thread's title, as
            // it keeps no address ([`Self::sync_route`]).
            let route = if crate::web_storage::is_remembered() {
                self.current_route(window)
            } else {
                Route::Home
            };
            history::show_title(&self.tab_title(route, counts, cx));
        }
        let mark = TabMark::of(counts);
        if SHOWN.with(|shown| shown.get()) == mark {
            return;
        }
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        let Ok(Some(icon)) = document.query_selector("link[rel=icon]") else {
            return;
        };
        let href = mark.map_or_else(
            || "/icon.svg".to_string(),
            |mark| {
                let svg = mark.icon();
                let encoded =
                    percent_encoding::utf8_percent_encode(&svg, percent_encoding::NON_ALPHANUMERIC);
                format!("data:image/svg+xml,{encoded}")
            },
        );
        if icon.set_attribute("href", &href).is_ok() {
            SHOWN.with(|shown| shown.set(mark));
        }
    }
}
