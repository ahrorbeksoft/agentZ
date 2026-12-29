//! Smaller copies of pictures for where they show small, so a large one isn't sent whole: a
//! conversation's strips and hover previews (`server/attachment_requests.rs`), and the
//! artifacts page's cards (`server/artifact_requests.rs`).

use std::io::Cursor;

use anyhow::{Context as _, Result};
use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{AnimationDecoder as _, DynamicImage, ImageDecoder as _, ImageFormat, ImageReader};

/// A copy's width and height at most: hover previews are up to 320 by 240 points, and the
/// artifacts page's cards about as wide, on a Retina screen.
pub(crate) const SIZE: u32 = 640;

/// A PNG of the picture scaled to fit [`SIZE`] both ways, unless it fits already.
pub(crate) fn fitted(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let image = upright(bytes)?;
    if image.width() <= SIZE && image.height() <= SIZE {
        return Ok(None);
    }
    png(&image.thumbnail(SIZE, SIZE)).map(Some)
}

/// A PNG of the top of a page's picture, scaled to [`SIZE`] wide, unless it's that narrow
/// already. A card shows no more of it: its tallest tile is half its width and nine high for
/// each eight.
pub(crate) fn top_of_page(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let image = upright(bytes)?;
    if image.width() <= SIZE {
        return Ok(None);
    }
    let height = image.height().min(image.width() / 8 * 9);
    let top = image.crop_imm(0, 0, image.width(), height);
    // Bounded by its width alone.
    png(&top.thumbnail(SIZE, u32::MAX)).map(Some)
}

/// Whether the file is a GIF or WebP that moves.
pub(crate) fn is_animated(bytes: &[u8]) -> bool {
    match image::guess_format(bytes) {
        Ok(ImageFormat::Gif) => GifDecoder::new(Cursor::new(bytes))
            .is_ok_and(|decoder| decoder.into_frames().take(2).count() > 1),
        Ok(ImageFormat::WebP) => {
            WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|decoder| decoder.has_animation())
        }
        _ => false,
    }
}

/// The picture turned as its camera noted, which the copy no longer says.
fn upright(bytes: &[u8]) -> Result<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .context("reading the image")?
        .into_decoder()
        .context("reading the image")?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).context("decoding the image")?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn png(image: &DynamicImage) -> Result<Vec<u8>> {
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .context("encoding the thumbnail")?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use image::codecs::gif::GifEncoder;
    use image::{Frame, ImageEncoder as _, RgbImage, RgbaImage};

    use super::*;

    fn size(png: Option<Vec<u8>>) -> (u32, u32) {
        let image = image::load_from_memory(&png.expect("a copy")).expect("a picture");
        (image.width(), image.height())
    }

    fn picture(width: u32, height: u32) -> Vec<u8> {
        png(&DynamicImage::new_rgb8(width, height)).expect("a PNG")
    }

    #[test]
    fn a_card_gets_the_top_of_a_page() {
        assert_eq!(
            size(top_of_page(&picture(1600, 9000)).expect("scales")),
            (640, 720)
        );
        assert_eq!(
            size(top_of_page(&picture(1600, 900)).expect("scales")),
            (640, 360)
        );
        assert_eq!(top_of_page(&picture(640, 9000)).expect("reads"), None);
    }

    /// A phone's photo is stored lying down with a note of how it was held, which a PNG made
    /// of it doesn't carry.
    #[test]
    fn a_turned_photo_is_scaled_upright() {
        // An EXIF block that says the picture is turned a quarter, and nothing else.
        let exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let mut photo = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut photo);
        encoder.set_exif_metadata(exif.to_vec()).expect("a note");
        encoder
            .encode_image(&RgbImage::new(1600, 800))
            .expect("a JPEG");
        assert_eq!(size(fitted(&photo).expect("scales")), (320, 640));
    }

    #[test]
    fn only_a_picture_of_several_frames_moves() {
        let gif = |frames: usize| {
            let mut gif = Vec::new();
            let frames = std::iter::repeat_n(RgbaImage::new(8, 8), frames).map(Frame::new);
            GifEncoder::new(&mut gif)
                .encode_frames(frames)
                .expect("a GIF");
            gif
        };
        assert!(is_animated(&gif(2)));
        assert!(!is_animated(&gif(1)));
        assert!(!is_animated(&picture(8, 8)));
    }
}
