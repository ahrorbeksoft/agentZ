use std::{
    io::{ErrorKind, Write},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd},
};

use calloop::{LoopHandle, PostAction};
use filedescriptor::{FileDescriptor, Pipe};
use strum::IntoEnumIterator;
use wayland_client::{Connection, protocol::wl_data_offer::WlDataOffer};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1;

use crate::linux::platform::{PIPE_READ_TIMEOUT, clipboard_image, read_fd_with_timeout};
use gpui::{ClipboardEntry, ClipboardItem, Image, ImageFormat, hash};

/// Text mime types that we'll offer to other programs.
pub(crate) const TEXT_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const FILE_LIST_MIME_TYPE: &str = "text/uri-list";

/// Text mime types that we'll accept from other programs.
pub(crate) const ALLOWED_TEXT_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

pub(crate) struct Clipboard {
    connection: Connection,
    loop_handle: LoopHandle<'static, ()>,
    self_mime: String,

    // Internal clipboard
    contents: Option<ClipboardItem>,
    primary_contents: Option<ClipboardItem>,

    // External clipboard
    cached_read: Option<ClipboardItem>,
    current_offer: Option<DataOffer<WlDataOffer>>,
    cached_primary_read: Option<ClipboardItem>,
    current_primary_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
}

pub(crate) trait ReceiveData {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>);
}

impl ReceiveData for WlDataOffer {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

impl ReceiveData for ZwpPrimarySelectionOfferV1 {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

#[derive(Clone, Debug)]
/// Wrapper for `WlDataOffer` and `ZwpPrimarySelectionOfferV1`, used to help track mime types.
pub(crate) struct DataOffer<T: ReceiveData> {
    pub inner: T,
    mime_types: Vec<String>,
}

impl<T: ReceiveData> DataOffer<T> {
    pub fn new(offer: T) -> Self {
        Self {
            inner: offer,
            mime_types: Vec::new(),
        }
    }

    pub fn add_mime_type(&mut self, mime_type: String) {
        self.mime_types.push(mime_type)
    }

    fn has_mime_type(&self, mime_type: &str) -> bool {
        self.mime_types.iter().any(|t| t == mime_type)
    }

    fn read_bytes(&self, connection: &Connection, mime_type: &str) -> Option<Vec<u8>> {
        let pipe = Pipe::new().unwrap();
        self.inner.receive_data(mime_type.to_string(), unsafe {
            BorrowedFd::borrow_raw(pipe.write.as_raw_fd())
        });
        let fd = pipe.read;
        drop(pipe.write);

        connection.flush().unwrap();

        match read_fd_with_timeout(fd, PIPE_READ_TIMEOUT) {
            Ok(bytes) => Some(bytes),
            Err(err) => {
                log::error!("error reading clipboard pipe: {err:?}");
                None
            }
        }
    }

    fn read_text(&self, connection: &Connection) -> Option<ClipboardItem> {
        let mime_type = self.mime_types.iter().find(|&mime_type| {
            ALLOWED_TEXT_MIME_TYPES
                .iter()
                .any(|&allowed| allowed == mime_type)
        })?;
        let bytes = self.read_bytes(connection, mime_type)?;
        let text_content = match String::from_utf8(bytes) {
            Ok(content) => content,
            Err(e) => {
                log::error!("Failed to convert clipboard content to UTF-8: {}", e);
                return None;
            }
        };

        // Normalize the text to unix line endings, otherwise
        // copying from eg: firefox inserts a lot of blank
        // lines, and that is super annoying.
        let result = text_content.replace("\r\n", "\n");
        Some(ClipboardItem::new_string(result))
    }

    fn read_image(&self, connection: &Connection) -> Option<ClipboardItem> {
        for format in ImageFormat::iter() {
            let mime_type = format.mime_type();
            if !self.has_mime_type(mime_type) {
                continue;
            }

            if let Some(bytes) = self.read_bytes(connection, mime_type) {
                let id = hash(&bytes);
                return Some(ClipboardItem {
                    entries: vec![ClipboardEntry::Image(Image { format, bytes, id })],
                });
            }
        }
        None
    }
}

impl Clipboard {
    pub fn new(connection: Connection, loop_handle: LoopHandle<'static, ()>) -> Self {
        Self {
            connection,
            loop_handle,
            self_mime: format!("pid/{}", std::process::id()),

            contents: None,
            primary_contents: None,

            cached_read: None,
            current_offer: None,
            cached_primary_read: None,
            current_primary_offer: None,
        }
    }

    pub fn set(&mut self, item: ClipboardItem) {
        self.contents = Some(item);
    }

    pub fn set_primary(&mut self, item: ClipboardItem) {
        self.primary_contents = Some(item);
    }

    pub fn set_offer(&mut self, data_offer: Option<DataOffer<WlDataOffer>>) {
        self.cached_read = None;
        self.current_offer = data_offer;
    }

    pub fn set_primary_offer(&mut self, data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>) {
        self.cached_primary_read = None;
        self.current_primary_offer = data_offer;
    }

    pub fn self_mime(&self) -> String {
        self.self_mime.clone()
    }

    /// The mime types to offer for `item`: its image's, then text.
    pub fn mime_types(item: &ClipboardItem) -> Vec<String> {
        let mut types = Vec::new();
        if let Some(image) = clipboard_image(item) {
            types.push(image.format.mime_type().to_string());
        }
        if item.text().is_some() {
            types.extend(TEXT_MIME_TYPES.map(str::to_owned));
        }
        types
    }

    pub fn send(&self, mime_type: String, fd: OwnedFd) {
        let Some(contents) = self.contents.as_ref() else {
            return;
        };
        if let Some(bytes) = Self::bytes_for(contents, &mime_type) {
            self.send_bytes(fd, bytes);
        }
    }

    /// What `send` writes for a mime type: the image's bytes in its own type, text in a text
    /// type, nothing for another.
    fn bytes_for(item: &ClipboardItem, mime_type: &str) -> Option<Vec<u8>> {
        if let Some(image) = clipboard_image(item)
            && image.format.mime_type() == mime_type
        {
            Some(image.bytes.clone())
        } else if TEXT_MIME_TYPES.contains(&mime_type) {
            item.text().map(String::into_bytes)
        } else {
            None
        }
    }

    pub fn send_primary(&self, _mime_type: String, fd: OwnedFd) {
        if let Some(text) = self
            .primary_contents
            .as_ref()
            .and_then(|contents| contents.text())
        {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    pub fn read(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_offer.as_ref()?;
        if let Some(cached) = self.cached_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_read = Some(item.clone());
        Some(item)
    }

    pub fn read_primary(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_primary_offer.as_ref()?;
        if let Some(cached) = self.cached_primary_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.primary_contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_primary_read = Some(item.clone());
        Some(item)
    }

    pub fn send_bytes(&self, fd: OwnedFd, bytes: Vec<u8>) {
        // The receiver creates the pipe, usually in blocking mode. Writing more
        // than it holds would then stop the event loop until the receiver reads.
        let mut fd = FileDescriptor::new(fd);
        if let Err(err) = fd.set_non_blocking(true) {
            log::error!("error preparing clipboard pipe: {err:?}");
            return;
        }
        let mut written = 0;
        self.loop_handle
            .insert_source(
                calloop::generic::Generic::new(fd, calloop::Interest::WRITE, calloop::Mode::Level),
                move |_, fd, _| {
                    // SAFETY: The descriptor is only written to, not replaced or closed.
                    let fd = unsafe { fd.get_mut() };
                    loop {
                        match fd.write(&bytes[written..]) {
                            Ok(n) if written + n == bytes.len() => {
                                written += n;
                                break Ok(PostAction::Remove);
                            }
                            Ok(n) => written += n,
                            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                                break Ok(PostAction::Continue);
                            }
                            Err(_) => break Ok(PostAction::Remove),
                        }
                    }
                },
            )
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calloop::EventLoop;
    use std::{io::Read, os::unix::net::UnixStream, sync::mpsc, thread, time::Duration};

    #[test]
    fn an_image_is_offered_in_its_own_format_and_text_as_text() {
        let png = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
        let image = ClipboardItem::new_image(&png);
        assert_eq!(Clipboard::mime_types(&image), ["image/png"]);
        assert_eq!(
            Clipboard::bytes_for(&image, "image/png"),
            Some(vec![1, 2, 3])
        );
        assert_eq!(Clipboard::bytes_for(&image, "text/plain"), None);

        let text = ClipboardItem::new_string("hello".into());
        assert_eq!(Clipboard::mime_types(&text), TEXT_MIME_TYPES);
        assert_eq!(Clipboard::bytes_for(&text, "image/png"), None);

        let mixed = ClipboardItem {
            entries: vec![png.into(), "hello".to_owned().into()],
        };
        let mut offered = vec!["image/png"];
        offered.extend(TEXT_MIME_TYPES);
        assert_eq!(Clipboard::mime_types(&mixed), offered);
        for mime_type in TEXT_MIME_TYPES {
            assert_eq!(
                Clipboard::bytes_for(&mixed, mime_type),
                Some(b"hello".to_vec())
            );
        }
        assert_eq!(
            Clipboard::bytes_for(&mixed, "image/png"),
            Some(vec![1, 2, 3])
        );
    }

    #[test]
    fn sending_to_a_receiver_that_is_not_reading_does_not_block_the_event_loop() {
        let (client, _server) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        let mut event_loop = EventLoop::<()>::try_new().unwrap();
        let clipboard = Clipboard::new(connection, event_loop.handle());

        // More than a pipe holds.
        let bytes = (0..1u32 << 18)
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>();
        let (mut read, write) = std::io::pipe().unwrap();
        let (dispatched, wait_for_dispatch) = mpsc::channel();
        let receiver = thread::spawn(move || {
            // The timeout only ends a failing test, by unblocking the event loop.
            let event_loop_returned = wait_for_dispatch
                .recv_timeout(Duration::from_secs(10))
                .is_ok();
            let mut received = Vec::new();
            read.read_to_end(&mut received).unwrap();
            (event_loop_returned, received)
        });

        clipboard.send_bytes(write.into(), bytes.clone());
        event_loop.dispatch(Duration::ZERO, &mut ()).unwrap();
        dispatched.send(()).ok();
        while !receiver.is_finished() {
            event_loop
                .dispatch(Duration::from_millis(10), &mut ())
                .unwrap();
        }

        let (event_loop_returned, received) = receiver.join().unwrap();
        assert!(event_loop_returned, "the write blocked the event loop");
        assert!(received == bytes, "received {} bytes", received.len());
    }
}
