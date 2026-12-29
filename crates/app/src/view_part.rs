//! Drawing only what changed. A window's frame renders its shell and the open thread's view
//! again whatever changed in it, the cursor's blink too; their big still parts (the sidebar,
//! the conversation, the thread's panel, the tabs beside it) are drawn from what they last
//! drew, as Zed's workspace draws its docks and panes, until something they show changes.
//!
//! What makes one draw itself again:
//! - it's notified, or anything it read while it drew: GPUI keeps the entities a view read, in
//!   its rows and menus too. So what a part shows must come from an entity that's notified as
//!   it changes: a time label's part needs a timer, a field set without `cx.notify()` isn't
//!   seen. What the shell notifies as it renders is drawn in the same frame.
//! - it's given other bounds, another text size, style or opacity, or another
//!   [`ViewPart`] input.
//! - the whole window is refreshed: another theme, setting, focus, window size, or active
//!   window, a drag, a menu or a tooltip opening.
//!
//! A part that stays doesn't use what it shows again, so what's kept by its last use has to ask
//! the window what shows (`image_assets.rs`).

use gpui::{AnyElement, App, Context, Entity, Render, StyleRefinement, WeakEntity, Window};
use ui::prelude::*;

/// `view`, filling the space it's in, drawn from what it last drew while nothing it showed
/// changed. Its own size has to be its space's (`size_full`): nothing stretches it.
pub(crate) fn still<V: Render>(view: &Entity<V>) -> AnyElement {
    #[cfg(test)]
    if !IS_ON.get() {
        return view.clone().into_any_element();
    }
    view.clone()
        .cached(StyleRefinement::default().size_full())
        .into_any_element()
}

#[cfg(test)]
thread_local! {
    /// Off, every frame draws everything, the rows out of view too, to compare with.
    pub(crate) static IS_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Draws a part of the view, with what the view says of it beyond its own fields. It fills the
/// space it's in.
pub(crate) type RenderPart<V, I> = fn(&mut V, &I, &mut Window, &mut Context<V>) -> AnyElement;

/// A part of a view's own drawing that stays as it was while the rest of the view changes, as
/// the conversation does over its composer. `I` is what it draws from that changes without the
/// view being notified, as its owner sets it for the frame.
pub(crate) struct ViewPart<V: 'static, I: 'static> {
    view: WeakEntity<V>,
    input: Option<I>,
    render: RenderPart<V, I>,
}

impl<V: 'static, I: Clone + PartialEq + 'static> ViewPart<V, I> {
    pub(crate) fn new(render: RenderPart<V, I>, cx: &mut Context<V>) -> Entity<Self> {
        let view = cx.weak_entity();
        cx.new(|_| Self {
            view,
            input: None,
            render,
        })
    }

    /// The part, for the space it's in to be filled with.
    pub(crate) fn draw(part: &Entity<Self>, input: I, cx: &mut App) -> AnyElement {
        let is_new = part.update(cx, |part, _| {
            let is_new = part.input.as_ref() != Some(&input);
            part.input = Some(input);
            is_new
        });
        // The frame being drawn is past what a notify would tell it, so another input is drawn
        // as any view is.
        if is_new {
            part.clone().into_any_element()
        } else {
            still(part)
        }
    }
}

impl<V: 'static, I: Clone + 'static> Render for ViewPart<V, I> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render = self.render;
        let view = self.view.upgrade();
        let content = match (view, self.input.clone()) {
            (Some(view), Some(input)) => {
                view.update(cx, |view, cx| render(view, &input, window, cx))
            }
            _ => gpui::Empty.into_any_element(),
        };
        // Drawn from its cache it's laid out by itself, where nothing stretches it.
        div().size_full().child(content)
    }
}
