//! The text size a phone's system is set to, for the web app: the app's own size is as large as
//! that makes a native app's text. The computer's browsers zoom the page for it instead.

use std::cell::Cell;

use gpui::App;
use wasm_bindgen::JsCast as _;

/// Text is still laid out in a phone's width at these.
const SMALLEST: f32 = 0.85;
const LARGEST: f32 = 1.5;
/// The body text of iOS and the web's medium text, at the systems' usual sizes.
const IOS_BODY: f32 = 17.;
const MEDIUM: f32 = 16.;

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.) };
}

pub(super) fn get() -> f32 {
    SCALE.get()
}

/// Reads it as the app starts, and again as the page shows, which it does after a visit to
/// the system's settings.
pub(super) fn watch(cx: &mut App) {
    SCALE.set(measure().unwrap_or(1.));
    cx.on_system_wake(|cx| {
        let scale = measure().unwrap_or(1.);
        if SCALE.replace(scale) != scale {
            cx.refresh_windows();
        }
    })
    .detach();
}

/// How large the browser draws text of the system's own size. `index.html` asks Android's for
/// it with `<meta name="text-scale">`; Safari has it only in the system's text styles.
fn measure() -> Option<f32> {
    let window = web_sys::window()?;
    if !window.match_media("(pointer: coarse)").ok()??.matches() {
        return None;
    }
    let document = window.document()?;
    let probe: web_sys::HtmlElement = document.create_element("div").ok()?.dyn_into().ok()?;
    let style = probe.style();
    style.set_property("position", "fixed").ok()?;
    style.set_property("visibility", "hidden").ok()?;
    style.set_property("font-size", "medium").ok()?;
    // Browsers that don't know the style keep the size above.
    style.set_property("font", "-apple-system-body").ok()?;
    let usual = if style.get_property_value("font").ok()?.contains("apple") {
        IOS_BODY
    } else {
        MEDIUM
    };
    document.body()?.append_child(&probe).ok()?;
    let size = window
        .get_computed_style(&probe)
        .ok()
        .flatten()
        .and_then(|style| style.get_property_value("font-size").ok())
        .and_then(|size| size.trim_end_matches("px").parse::<f32>().ok());
    probe.remove();
    Some((size? / usual).clamp(SMALLEST, LARGEST))
}
