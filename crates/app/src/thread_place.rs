//! How a place that takes a thread held from the sidebar looks (`design/small-and-wide`, topic
//! 28 B): a thin dashed outline with the place's name, faint, and filled in with the thread
//! over it. The shell lists the places (`shell/thread_places.rs`).

use gpui::{App, Div, Hsla};
use ui::prelude::*;

/// A place as it's drawn while a thread is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlaceLook {
    /// The thread is over it.
    pub(crate) is_over: bool,
    /// How far its outline has come up, from 0 to 1.
    pub(crate) shown: f32,
}

/// The outline over a place, for its owner to position and round. `ground` is the color
/// behind it, which keeps the name readable: under the name alone, or, for a place that lies
/// over something else (`washes`), over all of it.
pub(crate) fn render_place(
    name: &'static str,
    look: PlaceLook,
    ground: Hsla,
    washes: bool,
    cx: &App,
) -> Div {
    let accent = cx.theme().colors().border_focused;
    let place = div()
        .flex()
        .items_center()
        .justify_center()
        .border(px(1.5))
        .opacity(look.shown);
    if look.is_over {
        return place
            .border_color(accent.opacity(0.75))
            .when(washes, |place| place.bg(ground.opacity(0.82)))
            .child(div().absolute().inset_0().bg(accent.opacity(0.1)))
            .when(washes, |place| {
                place.child(Label::new(name).size(LabelSize::Small).color(Color::Accent))
            });
    }
    place
        .border_dashed()
        .border_color(accent.opacity(0.4))
        .when(washes, |place| place.bg(ground.opacity(0.82)))
        .child(
            div()
                .px_2()
                .rounded_sm()
                .text_center()
                .when(!washes, |label| label.bg(ground))
                .child(Label::new(name).size(LabelSize::Small).color(Color::Muted)),
        )
}
