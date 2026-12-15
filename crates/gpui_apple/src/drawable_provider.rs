//! agentZ's own, not Zed's: fetches a `CAMetalLayer`'s drawables on a helper thread, so frames
//! never block the main thread in `nextDrawable`.
//!
//! A window that fills its display is scanned out directly, and the display then holds each
//! drawable for a whole frame. Presenting on every refresh, as the working shimmer or a
//! spinner does, exhausts the three-drawable pool, and each `nextDrawable` waited out most of
//! a frame with the main thread stuck inside it, so scrolling lagged (zed-industries/zed#7940).
//! It lagged less while the screen was recorded, since capture turns direct scan-out off.
//! The helper absorbs that wait; a frame that finds no drawable ready skips its present and
//! the window retries it on its next display tick (`MacWindowState::present_skipped`).
//!
//! Zed waits on the main thread, so syncing `metal_renderer.rs` from Zed dropped this once
//! (14e0b567 dropped 7b0dc9bf). Keep `MetalRenderer`'s calls into this module when updating it.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread;

use gpui_util::ResultExt as _;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use parking_lot::{Condvar, Mutex};

pub(crate) type Drawable = Retained<ProtocolObject<dyn CAMetalDrawable>>;

/// The layer, sent to the helper thread. `CAMetalLayer`'s `nextDrawable` and `drawableSize`
/// may be called from any thread (Apple's "Managing your game window for Metal in macOS" has
/// a render thread do both), which objc2's types don't know.
struct SendLayer(Retained<CAMetalLayer>);
// SAFETY: see above; the helper only calls `nextDrawable` and `drawableSize`.
unsafe impl Send for SendLayer {}

/// A drawable fetched ahead. A drawable is handed from the thread that fetched it to the one
/// that renders into it and presents it, as Metal's own render-thread samples do.
struct SendDrawable(Drawable);
// SAFETY: a drawable is used by one thread at a time: the helper fetches it, then the main
// thread takes it, renders and presents it.
unsafe impl Send for SendDrawable {}

pub(crate) struct DrawableProvider {
    shared: Arc<Shared>,
}

struct Shared {
    slot: Mutex<Option<SendDrawable>>,
    /// Signalled when the slot empties, the layer is resized, or `stop` is set.
    emptied: Condvar,
    /// Set while holding `slot`, so the helper can't check it just before the signal and
    /// then wait forever.
    stop: AtomicBool,
}

impl DrawableProvider {
    /// Starts the helper thread for `layer`, or `None` if it couldn't spawn, when frames wait
    /// on the main thread as Zed's do.
    pub(crate) fn start(layer: &Retained<CAMetalLayer>) -> Option<Self> {
        let shared = Arc::new(Shared {
            slot: Mutex::new(None),
            emptied: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let layer = SendLayer(layer.clone());
        thread::Builder::new()
            .name("drawable provider".into())
            .spawn({
                let shared = shared.clone();
                move || run(layer, &shared)
            })
            .log_err()
            .map(|_| Self { shared })
    }

    /// The drawable fetched ahead, if one is ready. Wakes the helper to fetch the next.
    pub(crate) fn take(&self) -> Option<Drawable> {
        let drawable = self.shared.slot.lock().take();
        if drawable.is_some() {
            self.shared.emptied.notify_all();
        }
        drawable.map(|drawable| drawable.0)
    }

    /// Drops a drawable fetched before a resize, whose texture has the old size. Also wakes
    /// the helper out of its wait for the layer's first size.
    pub(crate) fn discard(&self) {
        *self.shared.slot.lock() = None;
        self.shared.emptied.notify_all();
    }
}

fn run(layer: SendLayer, shared: &Shared) {
    let layer = layer.0;
    let mut slot = shared.slot.lock();
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        // The layer has no usable size until the window's first layout.
        let size = layer.drawableSize();
        if slot.is_none() && size.width > 0. && size.height > 0. {
            drop(slot);
            // The wait for a free drawable happens here, off the main thread. `None` is the
            // layer's one-second timeout (`allowsNextDrawableTimeout`, on by default): try
            // again. This thread has no autorelease pool of its own.
            let drawable = objc2::rc::autoreleasepool(|_| layer.nextDrawable());
            slot = shared.slot.lock();
            if let Some(drawable) = drawable {
                *slot = Some(SendDrawable(drawable));
            }
        } else {
            // At most one drawable fetched ahead, at the layer's current size: a second would
            // shrink the pool frames draw from.
            shared.emptied.wait(&mut slot);
        }
    }
}

impl Drop for DrawableProvider {
    fn drop(&mut self) {
        {
            let mut slot = self.shared.slot.lock();
            self.shared.stop.store(true, Ordering::SeqCst);
            *slot = None;
        }
        self.shared.emptied.notify_all();
        // The thread can be inside `nextDrawable`; the layer's one-second timeout bounds that
        // wait, so it exits by itself instead of blocking whoever drops the renderer.
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use objc2_core_foundation::CGSize;
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLPixelFormat, MTLTexture as _};

    use super::*;

    fn test_layer() -> Option<Retained<CAMetalLayer>> {
        let device = MTLCreateSystemDefaultDevice()?;
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&device));
        layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        layer.setOpaque(true);
        layer.setMaximumDrawableCount(3);
        layer.setDrawableSize(CGSize::new(64., 64.));
        Some(layer)
    }

    fn take_within(provider: &DrawableProvider, timeout: Duration) -> Drawable {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(drawable) = provider.take() {
                return drawable;
            }
            assert!(Instant::now() < deadline, "no drawable arrived");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn drawables_are_fetched_ahead_and_resizes_drop_stale_ones() {
        // A machine without a Metal device (a CI runner's VM) has nothing to fetch.
        let Some(layer) = test_layer() else {
            return;
        };
        let provider = DrawableProvider::start(&layer).expect("the helper thread");
        let drawable = take_within(&provider, Duration::from_secs(5));
        assert_eq!(drawable.texture().width(), 64);
        drop(drawable);

        // After a resize, the next drawable has the new size.
        layer.setDrawableSize(CGSize::new(32., 32.));
        provider.discard();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let drawable = take_within(&provider, Duration::from_secs(5));
            if drawable.texture().width() == 32 {
                break;
            }
            assert!(Instant::now() < deadline, "no drawable at the new size");
        }
        drop(provider);
    }
}
