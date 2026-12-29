//! Diagrams in the web app: merman is about a quarter of the app's code and most visits never
//! draw a diagram, so it's a module of its own (`crates/mermaid_web`), which the page loads the
//! first time one shows, from the URLs `index.html` names in `globalThis.agentzMermaid`. It
//! measures labels by calling back into the app, with the fonts the diagram is drawn in.

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::{Context as _, Result, anyhow};
use gpui::SvgRenderer;
use mermaid_svg::TextFont;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast as _, JsValue};

use crate::MermaidTheme;

#[wasm_bindgen(inline_js = r#"
// How long to wait before each further try, in milliseconds.
const RETRIES = [1000, 3000];
let loading = null;
let failedImports = 0;

async function load(urls) {
  for (let tries = 0; ; tries++) {
    try {
      // Browsers may keep a failed import for as long as the page lives, by its URL.
      const url = failedImports === 0 ? urls.js : `${urls.js}?retry=${failedImports}`;
      const module = await import(url).catch((error) => {
        failedImports += 1;
        throw error;
      });
      await module.default({ module_or_path: fetch(urls.wasm) });
      return module;
    } catch (error) {
      if (tries === RETRIES.length) throw error;
      await new Promise((resolve) => setTimeout(resolve, RETRIES[tries]));
    }
  }
}

export function load_mermaid() {
  if (loading === null) {
    const urls = globalThis.agentzMermaid;
    loading = urls
      ? load(urls)
      : Promise.reject(new Error("this page names no Mermaid module"));
    // Once every try failed, the next diagram starts over.
    loading.catch(() => {
      loading = null;
    });
  }
  return loading;
}
"#)]
extern "C" {
    fn load_mermaid() -> js_sys::Promise;
}

/// Renders `source` to SVG in the page's Mermaid module, loading it first if it isn't yet.
pub async fn render_in_browser(
    source: &str,
    theme: &MermaidTheme,
    svg_renderer: &SvgRenderer,
) -> Result<String> {
    let style = serde_json::to_string(&theme.style()?)?;
    let module = wasm_bindgen_futures::JsFuture::from(load_mermaid())
        .await
        .map_err(js_error)
        .context("loading the Mermaid module")
        // The diagram shows as its code, which says nothing of why.
        .inspect_err(|error| log::warn!("{error:#}"))?;
    let render = js_sys::Reflect::get(&module, &JsValue::from_str("render"))
        .map_err(js_error)?
        .dyn_into::<js_sys::Function>()
        .map_err(|_| anyhow!("the Mermaid module has no render"))?;

    // The first failure, which the module only hears of as a width it can't use.
    let failure = Rc::new(RefCell::new(None::<String>));
    let measure = Closure::<dyn Fn(String, String, f32, String, String) -> f64>::new({
        let svg_renderer = svg_renderer.clone();
        let failure = failure.clone();
        move |text: String, family: String, size: f32, weight: String, style: String| {
            let font = TextFont {
                family: &family,
                size,
                weight: &weight,
                style: &style,
            };
            match crate::render::measure(&svg_renderer, &text, &font) {
                Ok(width) => f64::from(width),
                Err(error) => {
                    failure.borrow_mut().get_or_insert(error);
                    f64::NAN
                }
            }
        }
    });
    let svg = render.call3(
        &JsValue::NULL,
        &JsValue::from_str(source),
        &JsValue::from_str(&style),
        measure.as_ref().unchecked_ref(),
    );
    if let Some(error) = failure.borrow_mut().take() {
        return Err(anyhow!("failed to measure mermaid text: {error}"));
    }
    svg.map_err(js_error)?
        .as_string()
        .context("the Mermaid module answered no SVG")
}

fn js_error(error: JsValue) -> anyhow::Error {
    if let Some(error) = error.dyn_ref::<js_sys::Error>() {
        return anyhow!("{}", String::from(error.message()));
    }
    anyhow!(
        "{}",
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    )
}
