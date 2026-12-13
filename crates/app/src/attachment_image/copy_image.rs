//! ⌘C (Ctrl+C on Linux and Windows) in the image viewer: the image it shows, to the clipboard
//! as an image. The viewer has its decoded pixels, whatever the image came from (a kept
//! attachment, a file on the thread's machine or the web), so they're copied as a PNG.

use std::io::Cursor;

use anyhow::Context as _;
use gpui::{ClipboardItem, Context, ImageFormat, RenderImage, Window};

use super::image_viewer::ImageViewer;
use super::{CopyImage, load_image};

impl ImageViewer {
    pub(super) fn copy_image(
        &mut self,
        _: &CopyImage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.shown_source() else {
            return;
        };
        // Still loading, or it failed to: there's nothing to copy yet.
        let Some(Ok(image)) = load_image(&source, window, cx) else {
            return;
        };
        match png_bytes(&image) {
            Ok(bytes) => cx.write_to_clipboard(ClipboardItem::new_image(&gpui::Image::from_bytes(
                ImageFormat::Png,
                bytes,
            ))),
            Err(error) => log::error!("failed to copy the image: {error:#}"),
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
