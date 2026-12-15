//! The menu a right-click or a long press asks for over the text: the element reports
//! where and how through [`MarkdownElement::on_context_menu`], after capturing what was
//! under the pointer into [`Markdown::context_menu_selected_text`] and
//! [`Markdown::context_menu_link`], and the parent view answers with its menu. A long
//! press first selects the word under the finger, so the menu's Copy has it, and a drag
//! that continues the press extends the selection by whole words, as Android's text
//! selection does.

use std::rc::Rc;

use gpui::{
    App, Hitbox, LongPressEvent, MouseButton, MouseDownEvent, Pixels, Point, TouchPhase, Window,
};

use util::ResultExt as _;

use crate::{MarkdownElement, RenderedText, SelectMode, Selection};

/// Where a right-click or a long press asked for a menu over the text.
#[derive(Clone, Copy, Debug)]
pub struct ContextMenuRequest {
    pub position: Point<Pixels>,
    pub from_touch: bool,
}

pub(crate) type ContextMenuHandler =
    Rc<dyn Fn(ContextMenuRequest, &mut Window, &mut App) + 'static>;

impl MarkdownElement {
    /// Called on a right-click on the text, and when a long press on it ends; by then
    /// `Markdown::context_menu_selected_text` and `context_menu_link` hold what was under it.
    pub fn on_context_menu(
        mut self,
        handler: impl Fn(ContextMenuRequest, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_context_menu = Some(Rc::new(handler));
        self
    }

    /// The listeners [`crate::MarkdownElement::paint_mouse_listeners`] adds when a menu
    /// handler is set. Kept out of `markdown.rs`, a Zed copy, but for the one call.
    pub(crate) fn paint_context_menu_listeners(
        &self,
        hitbox: &Hitbox,
        rendered_text: &RenderedText,
        window: &mut Window,
        _cx: &mut App,
    ) {
        let Some(handler) = self.on_context_menu.clone() else {
            return;
        };

        // The capture-phase listener in `paint_mouse_listeners` has already run
        // `capture_for_context_menu` when this bubble one fires. Registered with the
        // window rather than through `on_mouse_event`: the handler reads what the
        // capture stored, which the entity update that helper borrows wouldn't allow.
        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let handler = handler.clone();
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && event.button == MouseButton::Right && hitbox.is_hovered(window)
                {
                    handler(
                        ContextMenuRequest {
                            position: event.position,
                            from_touch: false,
                        },
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                }
            }
        });

        window.on_mouse_event({
            let hitbox = hitbox.clone();
            let rendered_text = rendered_text.clone();
            let markdown_entity = self.markdown.clone();
            let markdown_weak = self.markdown.downgrade();
            move |event: &LongPressEvent, phase, window, cx| {
                if !phase.bubble() {
                    return;
                }
                // The press's work on the markdown runs inside its update; the handler
                // only after, since it reads what the capture stored.
                let mut request = None;
                markdown_weak
                    .update(cx, |markdown, cx| {
                        match event.phase {
                            TouchPhase::Started => {
                                if !hitbox.is_hovered(window) || window.default_prevented() {
                                    return;
                                }
                                // On text, not a gap: a press between blocks selects nothing.
                                let Ok(index) =
                                    rendered_text.source_index_for_position(event.start_position)
                                else {
                                    return;
                                };
                                let inside_selection = markdown.selection.start
                                    != markdown.selection.end
                                    && (markdown.selection.start..=markdown.selection.end)
                                        .contains(&index);
                                if !inside_selection {
                                    let range = rendered_text.surrounding_word_range(index);
                                    markdown.selection = Selection {
                                        start: range.start,
                                        end: range.end,
                                        reversed: false,
                                        pending: false,
                                        mode: SelectMode::Word(range),
                                    };
                                }
                                window.focus(&markdown.focus_handle, cx);
                                window.capture_long_press(&markdown_entity);
                                window.prevent_default();
                                cx.stop_propagation();
                                cx.notify();
                            }
                            TouchPhase::Moved => {
                                if !window.has_long_press_capture(&markdown_entity) {
                                    return;
                                }
                                let index =
                                    match rendered_text.source_index_for_position(event.position) {
                                        Ok(index) | Err(index) => index,
                                    };
                                markdown.selection.set_head(index, &rendered_text);
                                cx.stop_propagation();
                                cx.notify();
                            }
                            TouchPhase::Ended => {
                                if !window.has_long_press_capture(&markdown_entity) {
                                    return;
                                }
                                let link = rendered_text
                                    .source_index_for_position(event.start_position)
                                    .ok()
                                    .and_then(|index| rendered_text.link_for_source_index(index))
                                    .map(|link| link.destination_url.clone());
                                markdown.capture_for_context_menu(link, Some(&rendered_text));
                                cx.stop_propagation();
                                request = Some(ContextMenuRequest {
                                    position: event.position,
                                    from_touch: true,
                                });
                            }
                            TouchPhase::Cancelled => {}
                        }
                    })
                    .log_err();
                if let Some(request) = request {
                    handler(request, window, cx);
                }
            }
        });
    }
}
