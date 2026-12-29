//! A check for tests that no view drawn from its cache shows something old. With
//! `GPUI_CHECK_CACHED_VIEWS=1`, each window that comes to rest is drawn once more with nothing
//! from a cache, and what that shows differently is printed as `STALE` with the test's name:
//! something changed without the `cx.notify()` its view needs. A window's root is cached too,
//! for a test of a view alone to check it as one that's kept. `STALE+` has an animation under
//! way, whose next frame may be all that's missing. With `GPUI_CHECK_CACHED_VIEWS=uncached`
//! nothing is ever cached, so it prints what differs by itself: compare the two. A test that
//! counts frames or renders fails under either, and one that measures its root by what's in it
//! under the first.

use std::sync::LazyLock;

use super::Window;
use crate::{
    AnyElement, AnyView, App, AppContext as _, GpuiMode, IntoElement, StyleRefinement, Styled as _,
};

#[derive(PartialEq)]
enum Check {
    Off,
    Cached,
    Uncached,
}

static CHECK: LazyLock<Check> =
    LazyLock::new(
        || match std::env::var("GPUI_CHECK_CACHED_VIEWS").as_deref() {
            Err(_) => Check::Off,
            Ok("uncached") => Check::Uncached,
            Ok(_) => Check::Cached,
        },
    );

pub(super) fn caches_nothing() -> bool {
    *CHECK == Check::Uncached
}

pub(super) fn root_element(root: AnyView) -> AnyElement {
    if *CHECK == Check::Cached {
        root.cached(StyleRefinement::default().size_full())
            .into_any_element()
    } else {
        root.into_any_element()
    }
}

/// Draws each window again that was drawn since this last did.
pub(crate) fn check_windows(cx: &mut App) {
    if *CHECK == Check::Off || !matches!(cx.mode, GpuiMode::Test { .. }) {
        return;
    }
    let drawn = cx.windows.values().filter_map(|window| {
        let window = window.as_deref()?;
        (window.checked_generation != window.rendered_frame.generation).then_some(window.handle)
    });
    for window in drawn.collect::<Vec<_>>() {
        cx.update_window(window, |_, window, cx| window.check_cached_views(cx))
            .expect("the window is open");
    }
}

impl Window {
    fn check_cached_views(&mut self, cx: &mut App) {
        let is_animating = !self.next_frame_callbacks.borrow().is_empty();
        let shown = self.painted_frame();
        let renders = self.view_renders.clone();
        let mut fresh = || {
            self.refreshing = true;
            self.draw(cx).clear(cx);
            self.painted_frame()
        };
        let frame = fresh();
        if shown != frame {
            // What fades by the computer's clock differs between any two frames.
            let later = fresh();
            let fades = |name: &str| {
                let mut frame = frame.iter();
                frame.any(|item| item.0 == name && !later.contains(item))
            };
            let differ = |one: &[(String, String)], other: &[(String, String)]| {
                let differing = one.iter().filter(|item| !other.contains(item));
                let differing = differing.filter(|item| !fades(&item.0));
                differing.take(8).cloned().collect::<Vec<_>>()
            };
            let (old, missing) = (differ(&shown, &frame), differ(&frame, &shown));
            if !old.is_empty() || !missing.is_empty() {
                eprintln!(
                    "STALE{} in {:?}: was {old:?} now {missing:?}",
                    if is_animating { "+" } else { "" },
                    std::thread::current().name().unwrap_or_default(),
                );
            }
        }
        self.view_renders = renders;
        self.checked_generation = self.rendered_frame.generation;
    }
}
