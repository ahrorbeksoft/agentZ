//! System notifications through the browser's Notification API, as t3code's web app posts them
//! (`threadNotifications.ts`): shown only once the page has the user's permission, replaced by
//! tag, and a click brings the page's tab forward and reports the notification's tag. Asking
//! for the permission is the app's to do, from a click (`request_permission`): browsers refuse
//! a request the user didn't make.

use gpui::{SharedString, SystemNotification, SystemNotificationResponse};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::prelude::*;

type ResponseCallback = Box<dyn FnMut(SystemNotificationResponse)>;

#[derive(Default)]
pub(crate) struct WebNotifications {
    /// The shown notifications by tag, each with its click handler.
    shown: Rc<RefCell<HashMap<SharedString, (web_sys::Notification, Closure<dyn FnMut()>)>>>,
    on_response: Rc<RefCell<Option<ResponseCallback>>>,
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
            Err(error) => {
                log::warn!("the browser didn't show the notification: {error:?}");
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
                let Some(on_response) = on_response.upgrade() else {
                    return;
                };
                let callback = on_response.borrow_mut().take();
                if let Some(mut callback) = callback {
                    callback(SystemNotificationResponse {
                        tag: tag.clone(),
                        action_id: None,
                    });
                    let mut slot = on_response.borrow_mut();
                    if slot.is_none() {
                        *slot = Some(callback);
                    }
                }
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
    }

    pub(crate) fn on_response(&self, callback: ResponseCallback) {
        *self.on_response.borrow_mut() = Some(callback);
    }
}
