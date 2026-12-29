//! A text the browser itself draws over the page, for a phone to select part of (`design/phone`):
//! its handles, its magnifier and its Copy are the phone's own, which GPUI's text has none of.
//! It lies in the place a sheet leaves for it, and goes when it's dropped.

use gpui::{Bounds, Hsla, Pixels, Rgba};
use wasm_bindgen::JsCast as _;
use web_sys::HtmlElement;

/// How the text looks, the theme's and the text size's.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub color: Hsla,
    pub background: Hsla,
    pub size: Pixels,
}

pub struct SelectableText {
    element: HtmlElement,
    placed: Option<(Bounds<Pixels>, Look)>,
}

impl SelectableText {
    /// `None` without a page to put it on.
    pub fn new(text: &str) -> Option<Self> {
        let document = web_sys::window()?.document()?;
        let element: HtmlElement = document.create_element("div").ok()?.dyn_into().ok()?;
        element.set_text_content(Some(text));
        for (name, value) in [
            ("position", "fixed"),
            ("box-sizing", "border-box"),
            ("padding", "4px 16px 24px"),
            ("overflow-y", "auto"),
            ("overscroll-behavior", "contain"),
            ("white-space", "pre-wrap"),
            ("overflow-wrap", "anywhere"),
            ("line-height", "1.45"),
            ("font-family", "system-ui, sans-serif"),
            ("touch-action", "pan-y"),
            ("user-select", "text"),
            ("-webkit-user-select", "text"),
            ("-webkit-touch-callout", "default"),
            ("z-index", "10"),
        ] {
            element.style().set_property(name, value).ok()?;
        }
        document.body()?.append_child(&element).ok()?;
        Some(Self {
            element,
            placed: None,
        })
    }

    /// Lays it over `bounds` of the window.
    pub fn place(&mut self, bounds: Bounds<Pixels>, look: Look) {
        if self.placed.replace((bounds, look)) == Some((bounds, look)) {
            return;
        }
        let pixels = |value: Pixels| format!("{}px", f32::from(value));
        for (name, value) in [
            ("left", pixels(bounds.left())),
            ("top", pixels(bounds.top())),
            ("width", pixels(bounds.size.width)),
            ("height", pixels(bounds.size.height)),
            ("font-size", pixels(look.size)),
            ("color", css(look.color)),
            ("background", css(look.background)),
        ] {
            if self.element.style().set_property(name, &value).is_err() {
                log::warn!("couldn't lay out the text to select: {name}");
            }
        }
    }
}

impl Drop for SelectableText {
    fn drop(&mut self) {
        self.element.remove();
    }
}

fn css(color: Hsla) -> String {
    let Rgba { r, g, b, a } = color.into();
    let [r, g, b] = [r, g, b].map(|part| (part * 255.).round() as u8);
    format!("rgba({r}, {g}, {b}, {a})")
}
