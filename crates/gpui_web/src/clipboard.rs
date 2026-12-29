//! Writing to the browser's clipboard. Browsers take a write only in the handler of what the
//! user did, Safari strictly so: text that's still to come is handed over as a promise there.

use anyhow::Result;
use gpui::{ClipboardEntry, ClipboardItem, ImageFormat};
use wasm_bindgen::prelude::*;

use crate::platform::js_error_message;

// Each runs up to its write before it returns, so the write is still the user's.
#[wasm_bindgen(inline_js = r#"
function clipboard() {
  // Undefined on a page that isn't secure.
  if (!navigator.clipboard) throw new Error("this page has no clipboard");
  return navigator.clipboard;
}

export async function write_text(text) {
  await clipboard().writeText(text);
}

export async function write_png(bytes) {
  // Copied out of the module's memory, which a Blob may not take when it's shared.
  const blob = new Blob([bytes.slice()], { type: "image/png" });
  await clipboard().write([new ClipboardItem({ "image/png": blob })]);
}

export async function write_promised_text(text) {
  const target = clipboard();
  if (typeof ClipboardItem === "undefined" || !target.write) {
    await target.writeText(await text);
    return;
  }
  const blob = text.then((text) => new Blob([text], { type: "text/plain" }));
  // A write refused at once never reads it.
  blob.catch(() => {});
  await target.write([new ClipboardItem({ "text/plain": blob })]);
}
"#)]
extern "C" {
    fn write_text(text: &str) -> js_sys::Promise;
    fn write_png(bytes: &[u8]) -> js_sys::Promise;
    fn write_promised_text(text: &js_sys::Promise) -> js_sys::Promise;
}

/// Writes the item's text, or its picture when it has none. Browsers take only PNG.
pub(crate) fn write(item: &ClipboardItem) {
    if let Some(text) = item.text() {
        log_refusal(write_text(&text));
        return;
    }
    let png = item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::Image(image) if image.format == ImageFormat::Png => Some(image),
        _ => None,
    });
    match png {
        Some(image) => log_refusal(write_png(&image.bytes)),
        None => log::warn!("nothing the browser's clipboard takes was copied"),
    }
}

/// Copies text that's still to come, a machine's answer. Call it while handling the click or
/// key that copies. With no text, or an error in its place, the clipboard keeps what it had.
pub fn write_text_when_ready(text: impl Future<Output = Result<String>> + 'static) {
    let mut text = Some(text);
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        // Called once, before `new` returns.
        let Some(text) = text.take() else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let settled = match text.await {
                Ok(text) if !text.is_empty() => {
                    resolve.call1(&JsValue::NULL, &JsValue::from_str(&text))
                }
                Ok(_) => reject.call1(&JsValue::NULL, &JsValue::from_str("there's no text")),
                Err(error) => {
                    reject.call1(&JsValue::NULL, &JsValue::from_str(&format!("{error:#}")))
                }
            };
            if let Err(error) = settled {
                log::warn!(
                    "failed to hand over copied text: {}",
                    js_error_message(&error)
                );
            }
        });
    });
    log_refusal(write_promised_text(&promise));
}

fn log_refusal(written: js_sys::Promise) {
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = wasm_bindgen_futures::JsFuture::from(written).await {
            log::warn!("the browser didn't copy: {}", js_error_message(&error));
        }
    });
}
