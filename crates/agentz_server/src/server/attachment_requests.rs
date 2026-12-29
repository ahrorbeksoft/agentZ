//! Images attached to threads' messages ([`agentz_protocol::attachments`]), image files their
//! agents name, and files uploaded for agents on another machine than the app.

use std::path::Path;

use agent_thread::Attachments;
use agentz_protocol::attachments::{self, AttachmentData, AttachmentId, MAX_ATTACHMENT_SIZE};
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use util::ResultExt as _;

use super::{ClientId, Server};
use crate::thumbnails;

impl Server {
    /// Keeps or reads an attachment off the server's task, since they may be large. An answer
    /// for an image comes once it's written: clients send the message with it once they have it.
    pub(super) fn attachment_request(
        &mut self,
        client: ClientId,
        request_id: u64,
        request: Request,
    ) {
        let thread_id = match &request {
            Request::AddAttachment { thread_id, .. }
            | Request::CopyAttachment { thread_id, .. }
            | Request::Attachment { thread_id, .. }
            | Request::ImageFile { thread_id, .. }
            | Request::UploadFile { thread_id, .. }
            | Request::ReadUploadedFile { thread_id, .. } => *thread_id,
            _ => {
                return self.respond(
                    client,
                    request_id,
                    Err(anyhow!("not an attachment request")),
                );
            }
        };
        if let Err(error) = self.existing_thread(thread_id) {
            return self.respond(client, request_id, Err(error));
        }
        if matches!(
            request,
            Request::AddAttachment { .. }
                | Request::CopyAttachment { .. }
                | Request::UploadFile { .. }
        ) {
            self.attachment_kept_for_draft(thread_id);
        }
        let attachments = self.attachments_for_thread(thread_id);
        let copied_from = match &request {
            Request::CopyAttachment { from, .. } => Some(self.attachments_for_thread(*from)),
            _ => None,
        };
        let thread_folder = self.projects.thread_folder(thread_id);
        let work = move || match request {
            Request::AddAttachment {
                mime_type, data, ..
            } => attachments
                .add_base64_synchronously(&mime_type, &data)
                .map(Response::Attachment),
            Request::CopyAttachment { id, .. } => copied_from
                .context("no thread to copy from")
                .and_then(|from| from.read(&id))
                .and_then(|bytes| attachments.add_synchronously(id.mime_type(), &bytes))
                .map(Response::Attachment),
            Request::Attachment { id, thumbnail, .. } => {
                read_attachment(&attachments, &id, thumbnail).map(Response::AttachmentData)
            }
            Request::ImageFile {
                path, thumbnail, ..
            } => read_image_file(&path, thread_folder.as_deref(), thumbnail)
                .map(Response::AttachmentData),
            Request::UploadFile { name, data, .. } => {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .context("decoding the file")?;
                attachments
                    .add_file(&name, &bytes)
                    .map(Response::UploadedFile)
            }
            Request::ReadUploadedFile { path, .. } => {
                let bytes = attachments.read_file(&path)?;
                Ok(Response::UploadedFileData(bytes.map(|bytes| {
                    base64::engine::general_purpose::STANDARD.encode(bytes)
                })))
            }
            _ => Err(anyhow!("not an attachment request")),
        };
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(work)
                    .await
                    .context("reading the attachment")?
            },
            move |server, result| server.respond(client, request_id, result),
        );
    }
}

/// The image, or a thumbnail of it, made once. A small image is its own thumbnail, as is one
/// that can't be scaled here (an SVG).
fn read_attachment(
    attachments: &Attachments,
    id: &AttachmentId,
    thumbnail: bool,
) -> Result<AttachmentData> {
    let base64 = &base64::engine::general_purpose::STANDARD;
    if thumbnail && let Some(png) = attachments.thumbnail(id) {
        return Ok(AttachmentData {
            mime_type: "image/png".to_string(),
            data: base64.encode(png),
        });
    }
    let original = attachments.read(id)?;
    if thumbnail && id.mime_type() != "image/svg+xml" {
        match thumbnails::fitted(&original) {
            Ok(Some(png)) => {
                attachments.keep_thumbnail(id, &png).log_err();
                return Ok(AttachmentData {
                    mime_type: "image/png".to_string(),
                    data: base64.encode(png),
                });
            }
            Ok(None) => {}
            Err(error) => log::warn!("failed to make a thumbnail of {}: {error:#}", id.as_str()),
        }
    }
    Ok(AttachmentData {
        mime_type: id.mime_type().to_string(),
        data: base64.encode(original),
    })
}

/// An image file a thread names, at `path` from the folder it works in, or a thumbnail of it.
/// Only images are read, and none larger than a client could be sent. What fits already, moves
/// or can't be scaled here (an SVG) is its own thumbnail.
fn read_image_file(
    path: &str,
    thread_folder: Option<&Path>,
    thumbnail: bool,
) -> Result<AttachmentData> {
    let path = crate::directories::expand_home(Path::new(path));
    let path = if path.is_absolute() {
        path
    } else {
        thread_folder
            .context("the thread has no folder")?
            .join(path)
    };
    let mime_type = attachments::image_type_of_path(&path)
        .with_context(|| format!("not an image: {}", path.display()))?;
    let size = std::fs::metadata(&path)
        .with_context(|| format!("reading {}", path.display()))?
        .len();
    if size > MAX_ATTACHMENT_SIZE as u64 {
        return Err(anyhow!(
            "{} is too large to show ({})",
            path.display(),
            size
        ));
    }
    let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let is_scaled = thumbnail && mime_type != "image/svg+xml" && !thumbnails::is_animated(&bytes);
    let scaled = is_scaled
        .then(|| {
            thumbnails::fitted(&bytes)
                .with_context(|| format!("making a thumbnail of {}", path.display()))
                .log_err()
        })
        .flatten()
        .flatten();
    let (mime_type, bytes) = match scaled {
        Some(png) => ("image/png", png),
        None => (mime_type, bytes),
    };
    Ok(AttachmentData {
        mime_type: mime_type.to_string(),
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]));
        let mut png = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encoded");
        png
    }

    /// A JPEG whose EXIF tag says to turn it a quarter to show it, as a phone keeps a photo.
    fn photo_on_its_side(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([200, 30, 30]));
        let mut jpeg = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .expect("encoded");
        let exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        jpeg.splice(2..2, exif.iter().copied());
        jpeg
    }

    #[test]
    fn a_photos_thumbnail_is_upright() {
        let thumbnail = thumbnails::fitted(&photo_on_its_side(1600, 800))
            .expect("made")
            .expect("smaller");
        let scaled = image::load_from_memory(&thumbnail).expect("a PNG");
        assert_eq!((scaled.width(), scaled.height()), (320, 640));
    }

    #[test]
    fn thumbnails_fit_hover_previews() {
        let data_dir = tempfile::tempdir().expect("a temporary folder");
        let attachments = Attachments::for_thread(data_dir.path(), projects::ThreadId(1));
        let large = attachments.add("image/png", &png(1600, 800)).expect("kept");
        let thumbnail = read_attachment(&attachments, &large, true).expect("a thumbnail");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(thumbnail.data)
            .expect("base64");
        let scaled = image::load_from_memory(&bytes).expect("a PNG");
        assert_eq!((scaled.width(), scaled.height()), (640, 320));
        assert!(attachments.thumbnail(&large).is_some());

        let original = read_attachment(&attachments, &large, false).expect("the original");
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(original.data)
                .expect("base64"),
            png(1600, 800)
        );

        let small = attachments.add("image/png", &png(20, 10)).expect("kept");
        let thumbnail = read_attachment(&attachments, &small, true).expect("a thumbnail");
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(thumbnail.data)
                .expect("base64"),
            png(20, 10)
        );
        assert!(attachments.thumbnail(&small).is_none());
    }

    #[test]
    fn image_files_are_read_from_the_threads_folder() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        std::fs::create_dir(folder.path().join("shots")).expect("a folder");
        std::fs::write(folder.path().join("shots/cart.png"), png(1600, 800)).expect("written");
        std::fs::write(folder.path().join("notes.txt"), "not an image").expect("written");
        let decode = |data: AttachmentData| {
            base64::engine::general_purpose::STANDARD
                .decode(data.data)
                .expect("base64")
        };

        let read = |path: &str, folder: Option<&Path>| read_image_file(path, folder, false);
        let relative = read("shots/cart.png", Some(folder.path())).expect("the image");
        assert_eq!(relative.mime_type, "image/png");
        assert_eq!(decode(relative), png(1600, 800));
        let absolute = folder.path().join("shots/cart.png");
        let absolute = read(&absolute.to_string_lossy(), None).expect("the image");
        assert_eq!(decode(absolute), png(1600, 800));

        assert!(read("notes.txt", Some(folder.path())).is_err());
        assert!(read("missing.png", Some(folder.path())).is_err());
        assert!(read("shots/cart.png", None).is_err());

        // A strip of screenshots gets small ones, and what can't be made smaller as it is.
        let small = read_image_file("shots/cart.png", Some(folder.path()), true);
        let small = image::load_from_memory(&decode(small.expect("a thumbnail")));
        assert_eq!(small.expect("a picture").width(), 640);
        std::fs::write(folder.path().join("broken.jpg"), "not a photo").expect("written");
        let broken = read_image_file("broken.jpg", Some(folder.path()), true).expect("the file");
        assert_eq!(broken.mime_type, "image/jpeg");
        assert_eq!(decode(broken), b"not a photo");
    }
}
