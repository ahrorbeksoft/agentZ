//! System notifications through the browser's Notification API, as t3code's web app posts them
//! (`threadNotifications.ts`): shown only once the page has the user's permission, replaced by
//! tag, and a click brings the page's tab forward and reports the notification's tag. Asking
//! for the permission is the app's to do, from a click (`request_permission`): browsers refuse
//! a request the user didn't make.
//!
//! Chrome on Android has the API but refuses a notification the page makes itself: there the
//! page's service worker shows it, and hears its click (`site/web/sw.js`).

use gpui::{SharedString, SystemNotification, SystemNotificationResponse};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
};
use wasm_bindgen::prelude::*;

// The worker's notifications are shown and closed one after another, so one dismissed right
// after it's shown doesn't stay.
#[wasm_bindgen(inline_js = r#"
let last = Promise.resolve();

function inTurn(step) {
  const next = last.then(async () => {
    // Not `ready`, which waits for ever on a page whose worker didn't register.
    const registration = await navigator.serviceWorker?.getRegistration();
    if (!registration?.active) throw new Error("the page's service worker isn't running");
    await step(registration);
  });
  last = next.catch(() => {});
  return next;
}

export function show_by_worker(title, body, tag) {
  // Android draws no SVG.
  return inTurn((worker) =>
    worker.showNotification(title, { body, tag, icon: "/icon-192.png" }),
  );
}

export function close_by_worker(tag) {
  return inTurn(async (worker) => {
    for (const shown of await worker.getNotifications({ tag })) shown.close();
  });
}

export function on_worker_click(callback) {
  navigator.serviceWorker?.addEventListener("message", ({ data }) => {
    if (data?.type === "NOTIFICATION_CLICKED" && typeof data.tag === "string") {
      callback(data.tag);
    }
  });
}
"#)]
extern "C" {
    fn show_by_worker(title: &str, body: &str, tag: &str) -> js_sys::Promise;
    fn close_by_worker(tag: &str) -> js_sys::Promise;
    fn on_worker_click(callback: &Closure<dyn FnMut(String)>);
}

type ResponseCallback = Box<dyn FnMut(SystemNotificationResponse)>;
type ResponseSlot = RefCell<Option<ResponseCallback>>;

#[derive(Default)]
pub(crate) struct WebNotifications {
    /// The shown notifications by tag, each with its click handler.
    shown: Rc<RefCell<HashMap<SharedString, (web_sys::Notification, Closure<dyn FnMut()>)>>>,
    /// The tags of those the service worker shows.
    shown_by_worker: Rc<RefCell<HashSet<SharedString>>>,
    on_response: Rc<ResponseSlot>,
    /// Hears the clicks on the service worker's notifications.
    on_worker_click: RefCell<Option<Closure<dyn FnMut(String)>>>,
}

/// Whether the browser lets the page show notifications.
pub fn permission_granted() -> bool {
    is_supported()
        && web_sys::Notification::permission() == web_sys::NotificationPermission::Granted
}

/// Whether the user refused the page notifications: the browser won't ask again, so only its
/// site settings can allow them.
pub fn permission_denied() -> bool {
    is_supported() && web_sys::Notification::permission() == web_sys::NotificationPermission::Denied
}

/// Whether the browser has notifications for this page: it must be a secure one.
pub fn is_supported() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    window.is_secure_context()
        && js_sys::Reflect::has(&window, &"Notification".into()).unwrap_or(false)
}

/// Asks the user to let the page show notifications. Call it while handling a click. Resolves
/// to whether they're allowed.
pub fn request_permission() -> impl Future<Output = bool> {
    let request = is_supported()
        .then(web_sys::Notification::request_permission)
        .and_then(Result::ok);
    async move {
        let Some(request) = request else {
            return false;
        };
        let answer = wasm_bindgen_futures::JsFuture::from(request).await;
        answer.ok().and_then(|answer| answer.as_string()).as_deref() == Some("granted")
    }
}

impl WebNotifications {
    pub(crate) fn show(&self, notification: SystemNotification) {
        if !permission_granted() {
            return;
        }
        self.dismiss(&notification.tag);
        let options = web_sys::NotificationOptions::new();
        options.set_body(&notification.body);
        options.set_tag(&notification.tag);
        options.set_icon("/icon.svg");
        let shown = match web_sys::Notification::new_with_options(&notification.title, &options) {
            Ok(shown) => shown,
            Err(_) => {
                let shown =
                    show_by_worker(&notification.title, &notification.body, &notification.tag);
                self.shown_by_worker.borrow_mut().insert(notification.tag);
                log_failure("show", shown);
                return;
            }
        };
        let on_click = {
            let tag = notification.tag.clone();
            let shown_by_tag = Rc::downgrade(&self.shown);
            let on_response = Rc::downgrade(&self.on_response);
            Closure::<dyn FnMut()>::new(move || {
                if let Some(window) = web_sys::window() {
                    window.focus().ok();
                }
                // Taken out of the map before it's closed, so the handler isn't dropped while
                // it runs.
                let entry = shown_by_tag
                    .upgrade()
                    .and_then(|shown| shown.borrow_mut().remove(&tag));
                if let Some((notification, on_click)) = entry {
                    notification.close();
                    // Freed once this call returns.
                    wasm_bindgen_futures::spawn_local(async move { drop(on_click) });
                }
                respond(&on_response, tag.clone());
            })
        };
        shown.set_onclick(Some(on_click.as_ref().unchecked_ref()));
        self.shown
            .borrow_mut()
            .insert(notification.tag, (shown, on_click));
    }

    pub(crate) fn dismiss(&self, tag: &str) {
        let removed = self.shown.borrow_mut().remove(tag);
        if let Some((notification, _)) = removed {
            notification.set_onclick(None);
            notification.close();
        }
        if self.shown_by_worker.borrow_mut().remove(tag) {
            log_failure("close", close_by_worker(tag));
        }
    }

    pub(crate) fn on_response(&self, callback: ResponseCallback) {
        *self.on_response.borrow_mut() = Some(callback);
        self.on_worker_click.borrow_mut().get_or_insert_with(|| {
            let on_response = Rc::downgrade(&self.on_response);
            let shown_by_worker = Rc::downgrade(&self.shown_by_worker);
            let on_click = Closure::<dyn FnMut(String)>::new(move |tag: String| {
                let tag = SharedString::from(tag);
                if let Some(shown) = shown_by_worker.upgrade() {
                    shown.borrow_mut().remove(&tag);
                }
                respond(&on_response, tag);
            });
            on_worker_click(&on_click);
            on_click
        });
    }
}

/// Reports a click on the notification with `tag`.
fn respond(on_response: &Weak<ResponseSlot>, tag: SharedString) {
    let Some(on_response) = on_response.upgrade() else {
        return;
    };
    let callback = on_response.borrow_mut().take();
    if let Some(mut callback) = callback {
        callback(SystemNotificationResponse {
            tag,
            action_id: None,
        });
        let mut slot = on_response.borrow_mut();
        if slot.is_none() {
            *slot = Some(callback);
        }
    }
}

fn log_failure(action: &'static str, done: js_sys::Promise) {
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = wasm_bindgen_futures::JsFuture::from(done).await {
            log::warn!(
                "the browser didn't {action} the notification: {}",
                crate::platform::js_error_message(&error)
            );
        }
    });
}
