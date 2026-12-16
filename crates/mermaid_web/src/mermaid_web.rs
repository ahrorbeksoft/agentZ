//! The web app's Mermaid renderer, a module of its own: the page loads it the first time a
//! diagram shows (`mermaid_render`'s `web.rs`), so the app's module, which every visit
//! downloads, doesn't carry merman. The app hands it a diagram, its style as JSON and a
//! function that measures a label with the app's own fonts, and gets the SVG back.

#[cfg(target_family = "wasm")]
mod web {
    use std::cell::RefCell;
    use std::sync::Arc;

    use mermaid_svg::{DiagramStyle, TextFont};
    use wasm_bindgen::prelude::*;

    thread_local! {
        /// The app's measuring function, while a diagram renders. merman wants a measurer it
        /// can share between threads, which a JavaScript function isn't, so the measurer it
        /// gets reads this one; a page runs this module on its one thread.
        static MEASURE: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
    }

    /// Renders `source` in `style` (a `DiagramStyle` as JSON), measuring labels with
    /// `measure(text, family, size, weight, style)`, which answers a width in pixels.
    #[wasm_bindgen]
    pub fn render(source: &str, style: &str, measure: js_sys::Function) -> Result<String, JsError> {
        let style: DiagramStyle =
            serde_json::from_str(style).map_err(|error| JsError::new(&error.to_string()))?;
        MEASURE.with(|current| current.replace(Some(measure)));
        let svg = mermaid_svg::render(source, &style, Arc::new(measure_label));
        MEASURE.with(|current| current.replace(None));
        svg.map_err(|error| JsError::new(&format!("{error:#}")))
    }

    fn measure_label(text: &str, font: &TextFont<'_>) -> Result<f32, String> {
        MEASURE.with(|current| {
            let current = current.borrow();
            let measure = current
                .as_ref()
                .ok_or_else(|| "nothing measures the labels".to_string())?;
            let arguments = js_sys::Array::new();
            arguments.push(&JsValue::from_str(text));
            arguments.push(&JsValue::from_str(font.family));
            arguments.push(&JsValue::from_f64(f64::from(font.size)));
            arguments.push(&JsValue::from_str(font.weight));
            arguments.push(&JsValue::from_str(font.style));
            let width = measure
                .apply(&JsValue::NULL, &arguments)
                .map_err(|error| format!("{error:?}"))?;
            width
                .as_f64()
                .filter(|width| width.is_finite())
                .map(|width| width as f32)
                .ok_or_else(|| "a label couldn't be measured".to_string())
        })
    }
}
