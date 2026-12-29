//! Where a thread's attached images and uploaded files are kept: `attachments/<thread id>/` in
//! the server's data directory. Images are named by their [`AttachmentId`]; files keep their
//! names, in a folder named by their hash, since the agent reads them by path.

use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use agentz_protocol::attachments::{AttachmentId, MAX_ATTACHMENT_SIZE, content_hash};
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use projects::ThreadId;
use util::ResultExt as _;

#[derive(Clone, Debug)]
pub struct Attachments {
    directory: PathBuf,
    writer: Option<AttachmentWriterHandle>,
}

impl Attachments {
    pub fn for_thread(data_dir: &Path, thread_id: ThreadId) -> Self {
        Self {
            directory: data_dir.join("attachments").join(thread_id.0.to_string()),
            writer: None,
        }
    }

    /// Writes and removes through the server's attachment writer rather than the caller.
    pub fn with_writer(mut self, writer: AttachmentWriterHandle) -> Self {
        self.writer = Some(writer);
        self
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The threads that have attachments kept, by their folders in `data_dir`.
    pub fn threads_with_attachments(data_dir: &Path) -> Vec<ThreadId> {
        let Ok(entries) = std::fs::read_dir(data_dir.join("attachments")) else {
            return Vec::new();
        };
        entries
            .filter_map(|entry| {
                let id = entry.ok()?.file_name().to_str()?.parse().ok()?;
                Some(ThreadId(id))
            })
            .collect()
    }

    /// Keeps an image, once for the same bytes.
    pub fn add(&self, mime_type: &str, bytes: &[u8]) -> Result<AttachmentId> {
        let id = image_id(mime_type, bytes)?;
        let path = self.path(&id);
        if let Some(writer) = &self.writer {
            // The writer checks whether it's there already off the caller's thread.
            writer.write(path, bytes)?;
        } else if !path.exists() {
            write_new(&path, bytes)?;
        }
        Ok(id)
    }

    pub fn add_base64(&self, mime_type: &str, data: &str) -> Result<AttachmentId> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .context("decoding the image")?;
        self.add(mime_type, &bytes)
    }

    /// [`Self::add_base64`] written before it returns, for a caller already off the server's
    /// task whose answer means the image is kept.
    pub fn add_base64_synchronously(&self, mime_type: &str, data: &str) -> Result<AttachmentId> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(data)
            .context("decoding the image")?;
        self.add_synchronously(mime_type, &bytes)
    }

    /// [`Self::add`] written before it returns ([`Self::add_base64_synchronously`]).
    pub fn add_synchronously(&self, mime_type: &str, bytes: &[u8]) -> Result<AttachmentId> {
        let id = image_id(mime_type, bytes)?;
        let path = self.path(&id);
        if !path.exists() {
            write_new(&path, bytes)?;
        }
        Ok(id)
    }

    /// Keeps a file under its own name, and gives where.
    pub fn add_file(&self, name: &str, bytes: &[u8]) -> Result<PathBuf> {
        anyhow::ensure!(
            bytes.len() <= MAX_ATTACHMENT_SIZE,
            "{name} is over {} MB",
            MAX_ATTACHMENT_SIZE / 1024 / 1024
        );
        // Only its last component, so a name can't reach outside the folder.
        let name = Path::new(name)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .ok_or_else(|| anyhow!("not a file name: {name}"))?;
        let hash = content_hash(bytes);
        let path = self.directory.join("files").join(&hash[..16]).join(name);
        if !path.exists() {
            write_new(&path, bytes)?;
        }
        Ok(path)
    }

    /// The bytes of a file kept with [`Self::add_file`], by where it said. `None` for any other
    /// path, such as one of the user's own files.
    pub fn read_file(&self, path: &Path) -> Result<Option<Vec<u8>>> {
        let Ok(kept) = path.strip_prefix(self.directory.join("files")) else {
            return Ok(None);
        };
        let mut components = kept.components();
        let is_kept = matches!(
            (components.next(), components.next(), components.next()),
            (Some(Component::Normal(_)), Some(Component::Normal(_)), None)
        );
        if !is_kept {
            return Ok(None);
        }
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(Some(bytes))
    }

    pub fn path(&self, id: &AttachmentId) -> PathBuf {
        self.directory.join(id.as_str())
    }

    /// The PNG thumbnail of the image, once made and kept.
    pub fn thumbnail(&self, id: &AttachmentId) -> Option<Vec<u8>> {
        self.flush_writes();
        std::fs::read(self.thumbnail_path(id)).ok()
    }

    pub fn keep_thumbnail(&self, id: &AttachmentId, png: &[u8]) -> Result<()> {
        let path = self.thumbnail_path(id);
        if let Some(writer) = &self.writer {
            writer.write(path, png)
        } else {
            write_new(&path, png)
        }
    }

    fn thumbnail_path(&self, id: &AttachmentId) -> PathBuf {
        self.directory
            .join("thumbnails")
            .join(format!("{}.png", id.as_str()))
    }

    pub fn read(&self, id: &AttachmentId) -> Result<Vec<u8>> {
        self.flush_writes();
        let path = self.path(id);
        std::fs::read(&path).with_context(|| format!("reading {}", path.display()))
    }

    pub fn read_base64(&self, id: &AttachmentId) -> Result<String> {
        Ok(base64::engine::general_purpose::STANDARD.encode(self.read(id)?))
    }

    /// Forgets every attachment, with the thread.
    pub fn remove_all(&self) -> Result<()> {
        if let Some(writer) = &self.writer {
            return writer.remove_dir_all(self.directory.clone());
        }
        match std::fs::remove_dir_all(&self.directory) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => {
                Err(error).with_context(|| format!("removing {}", self.directory.display()))
            }
        }
    }

    /// Waits until the images and thumbnails queued before now are on disk.
    pub fn flush_writes(&self) {
        if let Some(writer) = &self.writer {
            writer.flush();
        }
    }
}

fn image_id(mime_type: &str, bytes: &[u8]) -> Result<AttachmentId> {
    anyhow::ensure!(
        bytes.len() <= MAX_ATTACHMENT_SIZE,
        "the image is over {} MB",
        MAX_ATTACHMENT_SIZE / 1024 / 1024
    );
    AttachmentId::for_image(bytes, mime_type)
        .ok_or_else(|| anyhow!("agentZ doesn't keep images of type {mime_type}"))
}

/// Attachment writes on one thread, in the order they were made: an agent's update can name
/// an image by its hash without the server task waiting on the image's `fsync`s. Reads flush
/// first, so they never look for one still queued.
pub struct AttachmentWriter {
    sender: Option<mpsc::Sender<AttachmentWriteMessage>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// A shareable end of the writer, for each thread's [`Attachments`].
#[derive(Clone, Debug)]
pub struct AttachmentWriterHandle {
    sender: mpsc::Sender<AttachmentWriteMessage>,
}

enum AttachmentWriteMessage {
    Write { path: PathBuf, bytes: Vec<u8> },
    RemoveDir(PathBuf),
    Flush(mpsc::Sender<()>),
    Discard,
}

impl AttachmentWriter {
    pub fn start() -> Self {
        let (sender, receiver) = mpsc::channel::<AttachmentWriteMessage>();
        let thread = std::thread::Builder::new()
            .name("attachments-writer".into())
            .spawn(move || run_writer(receiver))
            .log_err();
        Self {
            sender: thread.is_some().then_some(sender),
            thread,
        }
    }

    pub fn handle(&self) -> Option<AttachmentWriterHandle> {
        Some(AttachmentWriterHandle {
            sender: self.sender.clone()?,
        })
    }

    /// Waits until every queued write and removal has landed.
    pub fn flush(&self) {
        let Some(sender) = &self.sender else {
            return;
        };
        let (done, written) = mpsc::channel();
        if sender
            .send(AttachmentWriteMessage::Flush(done))
            .log_err()
            .is_some()
        {
            written.recv().log_err();
        }
    }

    /// Stops writing, dropping what's pending: another server owns the files now.
    pub fn stop_writing(&mut self) {
        if let Some(sender) = self.sender.take() {
            sender.send(AttachmentWriteMessage::Discard).log_err();
        }
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the attachments writer panicked");
        }
    }
}

impl Drop for AttachmentWriter {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the attachments writer panicked");
        }
    }
}

impl AttachmentWriterHandle {
    fn write(&self, path: PathBuf, bytes: &[u8]) -> Result<()> {
        self.sender
            .send(AttachmentWriteMessage::Write {
                path,
                bytes: bytes.to_vec(),
            })
            .context("the attachments writer stopped")
    }

    fn remove_dir_all(&self, path: PathBuf) -> Result<()> {
        self.sender
            .send(AttachmentWriteMessage::RemoveDir(path))
            .context("the attachments writer stopped")
    }

    fn flush(&self) {
        let (done, written) = mpsc::channel();
        if self
            .sender
            .send(AttachmentWriteMessage::Flush(done))
            .log_err()
            .is_some()
        {
            written.recv().log_err();
        }
    }
}

fn run_writer(receiver: mpsc::Receiver<AttachmentWriteMessage>) {
    while let Ok(message) = receiver.recv() {
        match message {
            AttachmentWriteMessage::Write { path, bytes } => {
                if !path.exists() {
                    write_new(&path, &bytes).log_err();
                }
            }
            AttachmentWriteMessage::RemoveDir(path) => match std::fs::remove_dir_all(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => log::warn!("removing {}: {error}", path.display()),
            },
            AttachmentWriteMessage::Flush(done) => {
                done.send(()).ok();
            }
            AttachmentWriteMessage::Discard => return,
        }
    }
}

/// Writes beside the path first, so a reader never finds half a file.
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    static NEXT_WRITE: AtomicU64 = AtomicU64::new(0);
    let directory = path.parent().context("no folder")?;
    std::fs::create_dir_all(directory)
        .with_context(|| format!("creating {}", directory.display()))?;
    // Two writes of the same file may run at once, as when an image is pasted twice.
    let temporary = directory.join(format!(
        ".{}.{}.{}.tmp",
        path.file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default(),
        std::process::id(),
        NEXT_WRITE.fetch_add(1, Ordering::Relaxed)
    ));
    projects::write_durably(path, &temporary, |file| file.write_all(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_kept_once_by_their_hash() {
        let data_dir = tempfile::tempdir().expect("a temporary folder");
        let attachments = Attachments::for_thread(data_dir.path(), ThreadId(7));
        let id = attachments
            .add("image/png", b"not really a png")
            .expect("kept");
        assert_eq!(
            attachments.add("image/png", b"not really a png").ok(),
            Some(id.clone())
        );
        assert_eq!(
            attachments.read(&id).expect("read back"),
            b"not really a png"
        );
        assert!(attachments.add("text/plain", b"text").is_err());
        assert_eq!(
            Attachments::threads_with_attachments(data_dir.path()),
            vec![ThreadId(7)]
        );

        let file = attachments
            .add_file("../../notes.txt", b"notes")
            .expect("kept");
        assert!(file.starts_with(data_dir.path().join("attachments").join("7").join("files")));
        assert_eq!(
            file.file_name().and_then(|name| name.to_str()),
            Some("notes.txt")
        );
        // Read back by where it's kept, and nothing else is.
        assert_eq!(
            attachments.read_file(&file).expect("read back"),
            Some(b"notes".to_vec())
        );
        let beside = data_dir.path().join("notes.txt");
        std::fs::write(&beside, "the user's own").expect("written");
        assert_eq!(attachments.read_file(&beside).expect("not its file"), None);
        let outside = file.parent().expect("its folder").join("../../../7/x");
        assert_eq!(attachments.read_file(&outside).expect("not its file"), None);
        let other = Attachments::for_thread(data_dir.path(), ThreadId(8));
        assert_eq!(other.read_file(&file).expect("not its file"), None);

        attachments.remove_all().expect("removed");
        assert!(attachments.read(&id).is_err());
        assert!(Attachments::threads_with_attachments(data_dir.path()).is_empty());
    }

    #[test]
    fn the_writer_keeps_images_and_removes_them_in_order() {
        let data_dir = tempfile::tempdir().expect("a temporary folder");
        let writer = AttachmentWriter::start();
        let attachments = Attachments::for_thread(data_dir.path(), ThreadId(8))
            .with_writer(writer.handle().expect("the writer started"));
        let id = attachments
            .add("image/png", b"not really a png")
            .expect("kept");
        assert_eq!(
            attachments.read(&id).expect("read back"),
            b"not really a png"
        );
        attachments
            .keep_thumbnail(&id, b"thumbnail")
            .expect("thumbnail queued");
        assert_eq!(attachments.thumbnail(&id), Some(b"thumbnail".to_vec()));
        attachments.remove_all().expect("removal queued");
        writer.flush();
        assert!(Attachments::threads_with_attachments(data_dir.path()).is_empty());
    }
}
