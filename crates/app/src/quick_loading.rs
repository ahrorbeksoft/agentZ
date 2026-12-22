//! What says that something loads, blank for its first moment: most of it is there within a
//! frame or two, and "Loading…" then only blinked before it.

use std::time::Duration;

use gpui::{Animation, AnimationExt as _, AnyElement, ElementId, IntoElement, div, prelude::*};

/// How long something loads before the app says so.
pub(crate) const LOADING_SHOWS_AFTER: Duration = Duration::from_millis(300);

/// `loading` in its place from the start, but drawn only once it has been there for
/// [`LOADING_SHOWS_AFTER`].
pub(crate) fn shown_once_slow(
    id: impl Into<ElementId>,
    selector: &'static str,
    loading: impl IntoElement,
) -> AnyElement {
    div()
        .child(loading)
        .with_animation(
            id,
            Animation::new(LOADING_SHOWS_AFTER),
            move |this, progress| {
                if progress < 1. {
                    this.invisible()
                } else {
                    this.debug_selector(move || selector.into())
                }
            },
        )
        .into_any_element()
}
