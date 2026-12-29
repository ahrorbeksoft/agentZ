//! Files on the browser's own device, for the web app (design/network-access, decision 7 A):
//! where the desktop app opens the system's file picker and reads the files it gives, a browser
//! picks them with a file input and hands over their bytes, and where the desktop app saves a
//! file where the user picks, a browser downloads it.

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::{Context as _, Result, anyhow};
use futures::channel::oneshot;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::web_storage::js_error;

/// A file the user picked: its name, or its path inside the picked folder with `/` between
/// names, and its bytes.
pub struct PickedFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// What came of picking: the files, and why any others were left out, in a sentence each.
pub struct Picked {
    pub files: Vec<PickedFile>,
    pub refused: Vec<String>,
}

#[derive(Clone, Copy, Default)]
pub struct PickOptions {
    /// The kinds of file offered (`image/*`), or any.
    pub accept: Option<&'static str>,
    pub multiple: bool,
    /// A folder, whose files come with their paths inside it.
    pub folder: bool,
    /// The device's camera rather than its files (`capture="environment"`), for the phone's
    /// Camera tile: browsers ignore it on a desktop, which shows the picker as before.
    pub capture: bool,
    /// The most bytes a file has, or a folder's files together. Nothing larger is read, since
    /// the page's memory never shrinks again and a file it has no room for ends the app.
    pub max_size: Option<usize>,
}

/// A file's bytes, or why it can't be taken.
pub(crate) async fn read(file: &web_sys::File, max_size: Option<usize>) -> Result<Vec<u8>, String> {
    if let Some(max_size) = max_size
        && file.size() > max_size as f64
    {
        return Err(format!(
            "{} is larger than {} MB.",
            file.name(),
            max_size >> 20
        ));
    }
    match JsFuture::from(file.array_buffer()).await {
        Ok(buffer) => Ok(js_sys::Uint8Array::new(&buffer).to_vec()),
        Err(error) => {
            log::error!("couldn't read {}: {:#}", file.name(), js_error(error));
            Err(format!("Couldn't read {}.", file.name()))
        }
    }
}

/// Opens the browser's file picker. Call it while handling a click: browsers open it only for
/// what the user just did. `None` when the user closes it without picking.
pub fn pick(options: PickOptions) -> impl Future<Output = Result<Option<Picked>>> {
    let opened = open_picker(options);
    async move {
        let (input, picked, _listeners) = opened?;
        if !picked.await.unwrap_or(false) {
            return Ok(None);
        }
        let files = input.files().context("the browser gave no files")?;
        let mut picked = Picked {
            files: Vec::new(),
            refused: Vec::new(),
        };
        let mut folder_size = 0.;
        for index in 0..files.length() {
            let Some(file) = files.get(index) else {
                continue;
            };
            // web-sys doesn't bind `webkitRelativePath`, which every browser has.
            let path = js_sys::Reflect::get(&file, &"webkitRelativePath".into())
                .ok()
                .and_then(|path| path.as_string())
                .unwrap_or_default();
            let path = match path.split_once('/') {
                // A folder's files are named from the folder itself: the skill wants them
                // inside it.
                Some((_, inside)) if options.folder => inside.to_string(),
                _ => file.name(),
            };
            // A clone's `.git` and Finder's `.DS_Store` aren't part of a folder's work.
            if options.folder
                && path
                    .split('/')
                    .any(|name| name == ".git" || name == ".DS_Store")
            {
                continue;
            }
            if options.folder
                && let Some(max_size) = options.max_size
            {
                folder_size += file.size();
                if folder_size > max_size as f64 {
                    anyhow::bail!("The folder is larger than {} MB.", max_size >> 20);
                }
            }
            match read(&file, options.max_size).await {
                Ok(bytes) => picked.files.push(PickedFile { path, bytes }),
                // Half a folder is no use.
                Err(reason) if options.folder => return Err(anyhow!(reason)),
                Err(reason) => picked.refused.push(reason),
            }
        }
        Ok(Some(picked))
    }
}

/// The listeners the picker's input keeps until it answers.
type Listeners = (Closure<dyn FnMut()>, Closure<dyn FnMut()>);

fn open_picker(
    options: PickOptions,
) -> Result<(
    web_sys::HtmlInputElement,
    oneshot::Receiver<bool>,
    Listeners,
)> {
    let input: web_sys::HtmlInputElement = document()?
        .create_element("input")
        .map_err(js_error)?
        .dyn_into()
        .map_err(|_| anyhow!("not an input"))?;
    input.set_type("file");
    input.set_multiple(options.multiple);
    if let Some(accept) = options.accept {
        input.set_accept(accept);
    }
    if options.folder {
        input.set_webkitdirectory(true);
    }
    if options.capture {
        input
            .set_attribute("capture", "environment")
            .map_err(js_error)?;
    }
    let (sender, receiver) = oneshot::channel();
    let sender = Rc::new(RefCell::new(Some(sender)));
    let answer = |picked: bool| {
        let sender = sender.clone();
        Closure::<dyn FnMut()>::new(move || {
            if let Some(sender) = sender.borrow_mut().take() {
                sender.send(picked).ok();
            }
        })
    };
    let (changed, cancelled) = (answer(true), answer(false));
    input.set_onchange(Some(changed.as_ref().unchecked_ref()));
    input
        .add_event_listener_with_callback("cancel", cancelled.as_ref().unchecked_ref())
        .map_err(js_error)?;
    input.click();
    Ok((input, receiver, (changed, cancelled)))
}

/// An address of the bytes for this page, let go once a tab or a download had a minute to read
/// them.
fn blob_url(bytes: &[u8], mime_type: &str) -> Result<String> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let properties = web_sys::BlobPropertyBag::new();
    properties.set_type(mime_type);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &properties)
        .map_err(js_error)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js_error)?;
    let revoke = Closure::once_into_js({
        let url = url.clone();
        move || {
            web_sys::Url::revoke_object_url(&url).ok();
        }
    });
    web_sys::window()
        .context("no window")?
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 60_000)
        .map_err(js_error)?;
    Ok(url)
}

/// Saves `bytes` as a download named `name`, as the desktop app saves a file where the user
/// picks.
pub fn download(name: &str, bytes: &[u8], mime_type: &str) -> Result<()> {
    let url = blob_url(bytes, mime_type)?;
    let anchor: web_sys::HtmlAnchorElement = document()?
        .create_element("a")
        .map_err(js_error)?
        .dyn_into()
        .map_err(|_| anyhow!("not a link"))?;
    anchor.set_href(&url);
    anchor.set_download(name);
    anchor.click();
    Ok(())
}

/// Shows a machine's file in a new tab, as the desktop app opens it in its default app: text,
/// pictures, PDFs and media as the browser shows them, anything else downloaded. A page or an
/// SVG shows as its text: a `blob:` URL is the app's own origin, so one run as a page could
/// read the app's storage, the machines' tokens among it.
pub fn show(name: &str, bytes: &[u8]) -> Result<()> {
    let Some(mime_type) = shown_type(name, bytes) else {
        return download(name, bytes, "application/octet-stream");
    };
    let url = blob_url(bytes, mime_type)?;
    let window = web_sys::window().context("no window")?;
    // Browsers open a tab only for what the user just did; the file came back within the
    // moment that counts as the click.
    let opened = window
        .open_with_url_and_target(&url, "_blank")
        .map_err(js_error)?;
    if opened.is_none() {
        return download(name, bytes, mime_type);
    }
    Ok(())
}

/// The type a browser shows the file as, or `None` to download it.
pub(crate) fn shown_type(name: &str, bytes: &[u8]) -> Option<&'static str> {
    let extension = std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    let by_extension = match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "avif" => Some("image/avif"),
        "pdf" => Some("application/pdf"),
        "mp4" | "m4v" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        "mov" => Some("video/quicktime"),
        "mp3" => Some("audio/mpeg"),
        "wav" => Some("audio/wav"),
        "ogg" => Some("audio/ogg"),
        "m4a" => Some("audio/mp4"),
        "flac" => Some("audio/flac"),
        _ => None,
    };
    if by_extension.is_some() {
        return by_extension;
    }
    // Anything else that's text, pages and SVGs included, shows as text.
    let is_text = !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok();
    is_text.then_some("text/plain;charset=utf-8")
}

fn document() -> Result<web_sys::Document> {
    web_sys::window()
        .context("no window")?
        .document()
        .context("no document")
}
