//! Drawing again after the browser took the graphics context away.
//!
//! Phones do that to a page in the background, iOS to nearly every one it keeps for long, and
//! the page is then left with a canvas nothing can draw into. The document's scripts and state
//! are all still there, so the window makes a new context on the same canvas and draws its
//! whole frame again, rather than ask the user to reload.
//!
//! WebGPU reports a loss on the device, and the canvas takes another device at any time. A
//! WebGL canvas keeps its one context: the browser restores it, if the page prevented the
//! loss's default, and it's usable from `webglcontextrestored` on. WebKit sometimes never
//! restores one lost in the background, so a page still without graphics a while after it's
//! shown again reloads itself, which draws from its local copy.

use std::rc::Rc;

use gpui::{FrameRequestSource, RequestFrameOptions};
use gpui_wgpu::{PreparedWebGraphics, WebBackendPreference, WgpuBackend, WgpuContext};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::prelude::*;

use crate::events::EventListenerHandle;
use crate::window::WebWindowInner;

/// How long a visible page waits for its graphics before it reloads.
const RELOAD_AFTER_MS: i32 = 4000;
const RETRY_AFTER_MS: i32 = 500;
/// A page that loses its graphics again this soon after reloading for them stays as it is,
/// rather than reload over and over.
const RELOAD_AT_MOST_EVERY_MS: f64 = 60_000.;
const RELOADED_AT_KEY: &str = "gpui-graphics-reloaded-at";

impl WebWindowInner {
    pub(crate) fn register_graphics_loss(self: &Rc<Self>) -> Vec<EventListenerHandle> {
        self.watch_device();
        let lost = {
            let this = Rc::clone(self);
            EventListenerHandle::add(self.canvas.as_ref(), "webglcontextlost", move |event| {
                let event: web_sys::Event = event.unchecked_into();
                // Without this the browser never restores the context.
                event.prevent_default();
                this.graphics_lost();
            })
        };
        let restored = {
            let this = Rc::clone(self);
            EventListenerHandle::add(self.canvas.as_ref(), "webglcontextrestored", move |_| {
                this.recover_graphics();
            })
        };
        vec![lost, restored]
    }

    /// WebGPU's loss. A WebGL one is reported by the canvas's own events.
    fn watch_device(self: &Rc<Self>) {
        let Some(lost) = self
            .wgpu_context
            .borrow()
            .as_ref()
            .filter(|context| context.backend() == WgpuBackend::BrowserWebGpu)
            .map(|context| context.errors().when_lost())
        else {
            return;
        };
        let this = Rc::downgrade(self);
        wasm_bindgen_futures::spawn_local(async move {
            if lost.await.is_ok()
                && let Some(this) = this.upgrade()
            {
                this.graphics_lost();
                this.recover_graphics();
            }
        });
    }

    fn graphics_lost(self: &Rc<Self>) {
        if self.graphics_are_lost.replace(true) {
            return;
        }
        log::warn!("the browser took the graphics context away");
        self.reload_without_graphics_later();
    }

    /// Makes a new context on the canvas and draws the whole window with it.
    fn recover_graphics(self: &Rc<Self>) {
        if !self.graphics_are_lost.get() || self.recovering_graphics.replace(true) {
            return;
        }
        let this = Rc::downgrade(self);
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let Some(window) = this.upgrade() else {
                    return;
                };
                match window.renew_graphics().await {
                    Ok(()) => {
                        window.graphics_are_lost.set(false);
                        window.recovering_graphics.set(false);
                        window.watch_device();
                        window.draw_whole_window();
                        log::info!("the window draws again");
                        return;
                    }
                    Err(error) => log::warn!("no graphics yet: {error:#}"),
                }
                let browser_window = window.browser_window.clone();
                // Not held while waiting, so a closed window goes.
                drop(window);
                sleep(&browser_window, RETRY_AFTER_MS).await;
            }
        });
    }

    async fn renew_graphics(&self) -> anyhow::Result<()> {
        let backend = self
            .wgpu_context
            .borrow()
            .as_ref()
            .map(|context| context.backend());
        // The canvas has a context of one kind for good.
        let preference = match backend {
            Some(WgpuBackend::BrowserWebGpu) => WebBackendPreference::WebGpu,
            _ => WebBackendPreference::WebGl,
        };
        let PreparedWebGraphics { context, surface } =
            WgpuContext::new_web(&self.canvas, preference).await?;
        self.state
            .borrow_mut()
            .renderer
            .recover_with(&context, surface)?;
        *self.wgpu_context.borrow_mut() = Some(context);
        Ok(())
    }

    fn draw_whole_window(&self) {
        self.with_callback(
            |callbacks| &mut callbacks.request_frame,
            |callback| {
                callback(RequestFrameOptions {
                    require_presentation: true,
                    force_render: true,
                    signal_at: None,
                    signal_source: FrameRequestSource::NativeCallback,
                })
            },
        );
        // Frames asked for while there was nothing to draw them with.
        self.wake_frame_loop();
    }

    /// Reloads the page if it's visible and still has no graphics after a while.
    fn reload_without_graphics_later(self: &Rc<Self>) {
        let this = Rc::downgrade(self);
        let browser_window = self.browser_window.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let mut visible_for_ms = 0;
            while visible_for_ms < RELOAD_AFTER_MS {
                sleep(&browser_window, RETRY_AFTER_MS).await;
                let Some(window) = this.upgrade() else {
                    return;
                };
                if !window.graphics_are_lost.get() {
                    return;
                }
                // Hidden, it's not missed, and some browsers give graphics back only to a
                // page that shows.
                visible_for_ms = if window.state.borrow().visibility.is_visible() {
                    visible_for_ms + RETRY_AFTER_MS
                } else {
                    0
                };
            }
            if may_reload(&browser_window) {
                log::warn!("reloading for graphics");
                if let Err(error) = browser_window.location().reload() {
                    log::error!("couldn't reload the page: {error:?}");
                }
            }
        });
    }
}

/// Whether the page may reload for its graphics now, noting that it did.
fn may_reload(browser_window: &web_sys::Window) -> bool {
    // Without storage there'd be no telling a first reload from a loop of them.
    let Ok(Some(storage)) = browser_window.session_storage() else {
        return false;
    };
    let now = js_sys::Date::now();
    let reloaded_at = storage
        .get_item(RELOADED_AT_KEY)
        .ok()
        .flatten()
        .and_then(|at| at.parse::<f64>().ok());
    if reloaded_at.is_some_and(|at| now - at < RELOAD_AT_MOST_EVERY_MS) {
        return false;
    }
    storage.set_item(RELOADED_AT_KEY, &now.to_string()).is_ok()
}

async fn sleep(browser_window: &web_sys::Window, milliseconds: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Err(error) = browser_window
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, milliseconds)
        {
            log::warn!("couldn't wait: {error:?}");
            resolve.call0(&JsValue::NULL).ok();
        }
    });
    wasm_bindgen_futures::JsFuture::from(promise).await.ok();
}
