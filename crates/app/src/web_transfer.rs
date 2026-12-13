//! Files dropped on the web app, or pasted into it, for the thread's composer, as t3code's
//! `workspaceFileDrop.ts` and `onComposerPaste` take them. Where the desktop app gets a dropped
//! file's path, a browser hands over only its bytes, so GPUI's web platform delivers no file
//! drop; the page's own `drop` and `paste` events are read here instead, and the files go to
//! the open thread, which keeps pictures as images and sends the rest to its machine, as it
//! does a file from this Mac for a thread on another machine. A pasted picture is GPUI's paste
//! already, so only other pasted files are taken here. A browser can't give a folder's files
//! by a drop, so a dropped folder is refused, as t3code's web app refuses one.

use anyhow::{Context as _, Result, anyhow};
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AsyncApp, WeakEntity};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::browser_files::PickedFile;
use crate::shell::Shell;

/// What the page handed over.
pub enum Transfer {
    Files(Vec<PickedFile>),
    /// A folder was dropped, by its name.
    Folder(String),
}

/// Listens to the page's drops and pastes for as long as it's open, handing the files to the
/// window's shell.
pub fn listen(shell: WeakEntity<Shell>, cx: &mut App) -> Result<()> {
    let (sender, mut transfers) = mpsc::unbounded::<Transfer>();
    let window = web_sys::window().context("no window")?;
    let on_drop = {
        let sender = sender.clone();
        Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
            let event: web_sys::DragEvent = event.unchecked_into();
            let Some(data) = event.data_transfer() else {
                return;
            };
            let (files, folders) = files_of(&data.items(), |_| true);
            for folder in folders {
                sender.unbounded_send(Transfer::Folder(folder)).ok();
            }
            send_when_read(files, sender.clone());
        })
    };
    let on_paste = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
        let event: web_sys::ClipboardEvent = event.unchecked_into();
        let Some(data) = event.clipboard_data() else {
            return;
        };
        // GPUI's paste takes the pictures.
        let (files, _) = files_of(&data.items(), |item| {
            gpui::ImageFormat::from_mime_type(&item.type_()).is_none()
        });
        send_when_read(files, sender.clone());
    });
    window
        .add_event_listener_with_callback("drop", on_drop.as_ref().unchecked_ref())
        .map_err(js_error)?;
    window
        .add_event_listener_with_callback("paste", on_paste.as_ref().unchecked_ref())
        .map_err(js_error)?;
    // Kept for as long as the page.
    on_drop.forget();
    on_paste.forget();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(transfer) = transfers.next().await {
            if let Err(error) = deliver(&shell, transfer, cx) {
                log::error!("couldn't take the dropped files: {error:#}");
                break;
            }
        }
    })
    .detach();
    Ok(())
}

/// The files among `items` that `wanted` takes, and the names of the folders. Taken while the
/// event is handled: the browser empties the list once it returns.
fn files_of(
    items: &web_sys::DataTransferItemList,
    wanted: impl Fn(&web_sys::DataTransferItem) -> bool,
) -> (Vec<web_sys::File>, Vec<String>) {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for index in 0..items.length() {
        let Some(item) = items.get(index) else {
            continue;
        };
        if item.kind() != "file" || !wanted(&item) {
            continue;
        }
        let Ok(Some(file)) = item.get_as_file() else {
            continue;
        };
        if is_folder(&item) {
            folders.push(file.name());
        } else {
            files.push(file);
        }
    }
    (files, folders)
}

/// web-sys doesn't bind `webkitGetAsEntry`, which every browser has.
fn is_folder(item: &web_sys::DataTransferItem) -> bool {
    let Ok(get_entry) = js_sys::Reflect::get(item, &"webkitGetAsEntry".into()) else {
        return false;
    };
    let Ok(get_entry) = get_entry.dyn_into::<js_sys::Function>() else {
        return false;
    };
    get_entry
        .call0(item)
        .ok()
        .and_then(|entry| js_sys::Reflect::get(&entry, &"isDirectory".into()).ok())
        .is_some_and(|is_directory| is_directory.is_truthy())
}

fn send_when_read(files: Vec<web_sys::File>, sender: mpsc::UnboundedSender<Transfer>) {
    if files.is_empty() {
        return;
    }
    wasm_bindgen_futures::spawn_local(async move {
        let mut read = Vec::new();
        for file in files {
            match JsFuture::from(file.array_buffer()).await {
                Ok(buffer) => read.push(PickedFile {
                    path: file.name(),
                    bytes: js_sys::Uint8Array::new(&buffer).to_vec(),
                }),
                Err(error) => log::error!("couldn't read {}: {:#}", file.name(), js_error(error)),
            }
        }
        if !read.is_empty() {
            sender.unbounded_send(Transfer::Files(read)).ok();
        }
    });
}

fn js_error(error: JsValue) -> anyhow::Error {
    anyhow!(
        "{}",
        error.as_string().unwrap_or_else(|| format!("{error:?}"))
    )
}

/// Hands the transfer to the shell, in its window.
fn deliver(shell: &WeakEntity<Shell>, transfer: Transfer, cx: &mut AsyncApp) -> Result<()> {
    let shell = shell.upgrade().context("the window closed")?;
    let window = cx
        .update(|cx| cx.windows().first().copied())
        .context("no window")?;
    window.update(cx, |_, window, cx| {
        shell.update(cx, |shell, cx| shell.take_transfer(transfer, window, cx))
    })
}
