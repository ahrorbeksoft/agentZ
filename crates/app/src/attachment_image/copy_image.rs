//! ⌘C (Ctrl+C on Linux and Windows) on a picture, in the image viewer or the file viewer: the
//! picture shown, to the clipboard as an image, and a note that says it's there. They have its
//! decoded pixels, whatever it came from (a kept attachment, a file on the thread's machine or
//! the web), so they're copied as a PNG.

use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use gpui::{
    AppContext as _, ClipboardItem, Context, Image, ImageFormat, RenderImage, Task, Window,
};
use util::ResultExt as _;

use super::CopyImage;
use super::image_viewer::ImageViewer;

/// How long a picture says it's copied, as a Copy button's check shows.
const NOTE_DURATION: Duration = Duration::from_secs(2);

/// What became of the last ⌘C, until its time is over.
pub(crate) struct CopyNote {
    pub words: &'static str,
    _clear: Task<()>,
}

/// Copies the picture, and has the view say so in its `note`. The view gives the picture it
/// drew: its source can only be asked for one while the window draws, and panics otherwise.
pub(crate) fn copy_image<V: 'static>(
    image: Arc<RenderImage>,
    note: fn(&mut V) -> &mut Option<CopyNote>,
    cx: &mut Context<V>,
) {
    // A large one takes a moment to write as a PNG.
    let png = cx.background_spawn(async move { png_bytes(&image) });
    // Detached: a viewer closed meanwhile has copied its picture all the same.
    cx.spawn(async move |this, cx| {
        let words = match png.await {
            Ok(bytes) => {
                let image = Image::from_bytes(ImageFormat::Png, bytes);
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_image(&image)));
                "Copied"
            }
            Err(error) => {
                log::error!("failed to copy the image: {error:#}");
                "Couldn’t copy"
            }
        };
        // It may be closed.
        this.update(cx, |view, cx| {
            let clear = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NOTE_DURATION).await;
                this.update(cx, |view, cx| {
                    *note(view) = None;
                    cx.notify();
                })
                .log_err();
            });
            *note(view) = Some(CopyNote {
                words,
                _clear: clear,
            });
            cx.notify();
        })
        .ok();
    })
    .detach();
}

impl ImageViewer {
    pub(super) fn copy_image(&mut self, _: &CopyImage, _: &mut Window, cx: &mut Context<Self>) {
        // Still loading, or it failed to: there's nothing to copy yet.
        if let Some(image) = self.shown_image.clone() {
            copy_image(image, |viewer| &mut viewer.copy_note, cx);
        }
    }
}

/// The image's first frame as a PNG. GPUI keeps decoded frames in BGRA.
fn png_bytes(image: &RenderImage) -> anyhow::Result<Vec<u8>> {
    let size = image.size(0);
    let mut pixels = image
        .as_bytes(0)
        .context("the image has no frames")?
        .to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let width = u32::try_from(size.width.0).context("the image's width")?;
    let height = u32::try_from(size.height.0).context("the image's height")?;
    let buffer = image::RgbaImage::from_raw(width, height, pixels)
        .context("the image's pixels don't fill its size")?;
    let mut bytes = Vec::new();
    buffer
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .context("encoding the image as a PNG")?;
    Ok(bytes)
}
