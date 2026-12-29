//! Pasting into the composer and attaching to it: copied chips, images, files and large
//! pastes of text, their uploads to the thread's machine and what happens when one fails.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentz_protocol::attachments::{AttachmentId, MAX_ATTACHMENT_SIZE};
use agentz_protocol::{PromptPart, Request, Response};
use anyhow::Context as _;
#[cfg(target_family = "wasm")]
use gpui::Focusable as _;
use gpui::{ClipboardEntry, ClipboardItem, Context, ImageSource};
use projects::ThreadId;
use text_input::{ChipId, ChipPreview, CopiedChip};
use ui::prelude::*;
use util::ResultExt as _;

use crate::attachment_image::AttachmentImage;
use crate::machines::{MachineId, Machines};
use crate::mention_menu::{CopiedMention, Mention, MentionKind};
use crate::project_switcher::compact_path;

use super::drafts::copy_image;
use super::{AgentView, PasteRaw};

/// t3code's `PASTED_TEXT_ATTACHMENT_THRESHOLD_BYTES`: pasted text this long or longer is
/// attached as a file rather than typed, so it doesn't swamp the message.
pub(super) const PASTED_TEXT_ATTACHMENT_THRESHOLD: usize = 32 * 1024;

pub(super) fn encode_base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// The image formats agents take, by a file's extension.
pub(super) fn image_format(path: &Path) -> Option<gpui::ImageFormat> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    Some(match extension.as_str() {
        "png" => gpui::ImageFormat::Png,
        "jpg" | "jpeg" => gpui::ImageFormat::Jpeg,
        "gif" => gpui::ImageFormat::Gif,
        "webp" => gpui::ImageFormat::Webp,
        _ => return None,
    })
}

fn ensure_fits(size: u64) -> anyhow::Result<()> {
    anyhow::ensure!(
        size <= MAX_ATTACHMENT_SIZE as u64,
        "it's larger than {} MB",
        MAX_ATTACHMENT_SIZE >> 20
    );
    Ok(())
}

impl AgentView {
    /// Zed's paste: images become Image chips and copied files mentions, unless pasted as
    /// plain text.
    pub(super) fn paste_into_composer(
        &mut self,
        item: &ClipboardItem,
        plain: bool,
        cx: &mut Context<Self>,
    ) {
        let paths: Vec<PathBuf> = item
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                _ => None,
            })
            .flatten()
            .collect();
        let images: Vec<gpui::Image> = item
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(image.clone()),
                _ => None,
            })
            .collect();
        if !plain && let Some((text, chips)) = CopiedChip::from_clipboard(item) {
            self.paste_copied_chips(&text, &chips, cx);
            return;
        }
        if plain || (paths.is_empty() && images.is_empty()) {
            match item.text() {
                Some(text) if !plain && text.len() >= PASTED_TEXT_ATTACHMENT_THRESHOLD => {
                    self.attach_pasted_text(text, cx)
                }
                Some(text) => self
                    .composer
                    .update(cx, |composer, cx| composer.insert(&text, cx)),
                None => {}
            }
            return;
        }
        for path in paths {
            self.mention_path(path, cx);
        }
        if self.thread.read(cx).supports_images() {
            for image in images {
                self.insert_image(image.format, image.bytes, cx);
            }
        }
    }

    /// Zed's PasteRaw, Cmd-Shift-V: the clipboard's text typed in, however long, as Paste as
    /// Plain Text does.
    pub(super) fn paste_raw(&mut self, _: &PasteRaw, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste_into_composer(&item, true, cx);
            return;
        }
        #[cfg(target_family = "wasm")]
        {
            let read = cx.read_from_clipboard_async();
            cx.spawn(async move |this, cx| {
                let Ok(Some(item)) = read.await else {
                    return;
                };
                this.update(cx, |this, cx| this.paste_into_composer(&item, true, cx))
                    .ok();
            })
            .detach();
        }
    }

    /// t3code's large paste: the text goes to the thread's machine as a file, `pasted-text.txt`
    /// (`-2`, `-3`… beside others in the composer), which the message mentions.
    fn attach_pasted_text(&mut self, text: String, cx: &mut Context<Self>) {
        let names: Vec<String> = self
            .composer
            .read(cx)
            .chips()
            .iter()
            .map(|chip| chip.copy_text.trim_start_matches('@').to_lowercase())
            .collect();
        let label = std::iter::once("pasted-text.txt".to_string())
            .chain((2..).map(|sequence| format!("pasted-text-{sequence}.txt")))
            .find(|name| !names.contains(name))
            .unwrap_or_default();
        let preview = ChipPreview::Text(label.clone().into());
        self.upload(
            label,
            preview,
            "Couldn't attach the pasted text".to_string(),
            move || Ok(text.into_bytes()),
            cx,
        );
    }

    /// Pastes what a composer or a sent message copied: its text, and the mentions that were
    /// chips as chips again, where this thread can use them.
    fn paste_copied_chips(&mut self, text: &str, chips: &[CopiedChip], cx: &mut Context<Self>) {
        let mut index = 0;
        let mut after_chip = false;
        for chip in chips {
            self.paste_text(&text[index..chip.range.start], after_chip, cx);
            let copy_text = &text[chip.range.clone()];
            after_chip = self.paste_chip(copy_text, &chip.payload, cx);
            index = chip.range.end;
        }
        self.paste_text(&text[index..], after_chip, cx);
    }

    /// Types pasted text. A chip brings the space after it, which the text after it starts with.
    fn paste_text(&mut self, text: &str, after_chip: bool, cx: &mut Context<Self>) {
        let text = if after_chip {
            text.strip_prefix(' ').unwrap_or(text)
        } else {
            text
        };
        if !text.is_empty() {
            self.composer
                .update(cx, |composer, cx| composer.insert(text, cx));
        }
    }

    /// One mention of a copy as a chip, or as its text where this thread can't use it: a file
    /// or thread of another machine, or an image in a thread that takes none. Whether it's a chip.
    fn paste_chip(&mut self, copy_text: &str, payload: &str, cx: &mut Context<Self>) -> bool {
        let machine = self.client.read(cx).machine();
        let copied = serde_json::from_str::<CopiedMention>(payload)
            .context("a pasted mention")
            .log_err()
            .filter(|copied| match copied.part {
                PromptPart::Path(_) | PromptPart::Thread(_) | PromptPart::Secret { .. } => {
                    copied.machine == machine
                }
                PromptPart::Image(_) => self.thread.read(cx).supports_images(),
                PromptPart::Conversation { .. } | PromptPart::Text(_) => true,
            });
        let Some(copied) = copied else {
            self.composer
                .update(cx, |composer, cx| composer.insert(copy_text, cx));
            return false;
        };
        if let PromptPart::Image(id) = &copied.part
            && (copied.machine, copied.thread) != (machine, self.thread_id)
        {
            self.insert_image_from(copied.machine, copied.thread, id.clone(), cx);
            return true;
        }
        let Some((label, icon, preview, mention)) = self.mention_chip(&copied.part, cx) else {
            self.composer
                .update(cx, |composer, cx| composer.insert(copy_text, cx));
            return false;
        };
        self.insert_mention(None, &label, icon, preview, mention, cx);
        true
    }

    /// An image copied in another thread: the chip shows that thread's copy at once, and
    /// mentions this thread's once it's kept here.
    fn insert_image_from(
        &mut self,
        machine: MachineId,
        thread_id: ThreadId,
        id: AttachmentId,
        cx: &mut Context<Self>,
    ) {
        let image = AttachmentImage {
            machine,
            thread_id,
            id: id.clone(),
        };
        let preview = ChipPreview::Image(image.thumbnail());
        let chip = self.insert_pending_chip(None, "Image", IconName::Image, preview, cx);
        let source = Machines::global(cx).read(cx).client(machine, cx);
        let client = self.client.clone();
        let this_thread = self.thread_id;
        let upload = cx.spawn(async move |this, cx| {
            let result = async {
                let source = source.context("the machine it was copied on is gone")?;
                let id = copy_image(&source, thread_id, &client, this_thread, id, cx).await?;
                Ok(Mention::Image(id))
            }
            .await;
            this.update(cx, |this, cx| {
                this.upload_finished(chip, result, "Couldn't attach the image", cx)
            })
            .log_err();
        });
        self.uploads.insert(chip, upload);
    }

    /// A pasted or dropped file (one copied in Finder too): an image becomes an Image chip,
    /// anything else a mention of it. Another machine's thread can't see this Mac's files, so a
    /// file goes to that machine first. A folder can't, so it goes as its path.
    pub(super) fn mention_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(format) = image_format(&path)
            && self.thread.read(cx).supports_images()
        {
            let is_too_large =
                std::fs::metadata(&path).is_ok_and(|file| file.len() > MAX_ATTACHMENT_SIZE as u64);
            if is_too_large {
                self.image_too_large(cx);
                return;
            }
            match std::fs::read(&path) {
                Ok(bytes) => self.insert_image(format, bytes, cx),
                Err(error) => {
                    self.attachment_failed(format!("Couldn't read {}: {error}", path.display()), cx)
                }
            }
            return;
        }
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let is_dir = path.is_dir();
        if self.client.read(cx).machine() != MachineId::Local {
            if is_dir {
                let text = format!("{} ", path.display());
                self.composer
                    .update(cx, |composer, cx| composer.insert(&text, cx));
            } else {
                self.upload_file(path, label, cx);
            }
            return;
        }
        let icon = if is_dir {
            IconName::Folder
        } else {
            IconName::File
        };
        let preview = ChipPreview::Text(compact_path(&path).into());
        self.insert_mention(None, &label, icon, preview, Mention::Path(path), cx);
    }

    /// Files from a browser's device, dropped, pasted or picked: pictures as images where the
    /// agent takes them, the rest sent to the thread's machine, as a file from this Mac is for
    /// a thread on another machine.
    #[cfg(target_family = "wasm")]
    pub(crate) fn attach_browser_files(
        &mut self,
        files: Vec<crate::browser_files::PickedFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let supports_images = self.thread.read(cx).supports_images();
        for file in files {
            match image_format(Path::new(&file.path)) {
                Some(format) if supports_images => self.insert_image(format, file.bytes, cx),
                _ => {
                    let bytes = file.bytes;
                    self.upload(
                        file.path.clone(),
                        ChipPreview::Text(file.path.clone().into()),
                        format!("Couldn't send {} to the thread's machine", file.path),
                        move || Ok(bytes),
                        cx,
                    );
                }
            }
        }
        window.focus(&self.composer.focus_handle(cx), cx);
    }

    /// A pasted or dropped image, which the thread's server keeps for its messages. Its chip
    /// shows this Mac's copy at once, and mentions the server's once it's there.
    pub(super) fn insert_image(
        &mut self,
        format: gpui::ImageFormat,
        bytes: Vec<u8>,
        cx: &mut Context<Self>,
    ) {
        let mime_type = format.mime_type();
        if !agentz_protocol::attachments::is_image_type(mime_type) {
            self.attachment_failed(format!("{mime_type} images can't be attached."), cx);
            return;
        }
        if bytes.len() > MAX_ATTACHMENT_SIZE {
            self.image_too_large(cx);
            return;
        }
        let image = Arc::new(gpui::Image::from_bytes(format, bytes));
        let preview = ChipPreview::Image(ImageSource::Image(image.clone()));
        let chip = self.insert_pending_chip(None, "Image", IconName::Image, preview, cx);
        let client = self.client.clone();
        let thread_id = self.thread_id;
        let upload = cx.spawn(async move |this, cx| {
            let result = async {
                let data = cx
                    .background_spawn(async move { encode_base64(&image.bytes) })
                    .await;
                // Not `send`, which would write the whole request into its log line.
                let response = client
                    .read_with(cx, |client, _| {
                        client.request(Request::AddAttachment {
                            thread_id,
                            mime_type: mime_type.to_string(),
                            data,
                        })
                    })
                    .await?;
                match response {
                    Response::Attachment(id) => Ok(Mention::Image(id)),
                    response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
                }
            }
            .await;
            this.update(cx, |this, cx| {
                this.upload_finished(chip, result, "Couldn't attach the image", cx)
            })
            .log_err();
        });
        self.uploads.insert(chip, upload);
    }

    fn image_too_large(&mut self, cx: &mut Context<Self>) {
        self.attachment_failed(
            format!("The image is larger than {} MB.", MAX_ATTACHMENT_SIZE >> 20),
            cx,
        );
    }

    /// Sends a file of this Mac to the thread's machine, and mentions where it's kept there.
    fn upload_file(&mut self, path: PathBuf, label: String, cx: &mut Context<Self>) {
        let preview = ChipPreview::Text(compact_path(&path).into());
        let failure = format!("Couldn't send {} to the thread's machine", path.display());
        self.upload(
            label,
            preview,
            failure,
            move || {
                // Before it's all read.
                ensure_fits(std::fs::metadata(&path)?.len())?;
                Ok(std::fs::read(&path)?)
            },
            cx,
        );
    }

    /// Keeps the bytes `read` gives on the thread's machine as a file named `label`, and
    /// mentions where it's kept there.
    fn upload(
        &mut self,
        label: String,
        preview: ChipPreview,
        failure: String,
        read: impl FnOnce() -> anyhow::Result<Vec<u8>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let chip = self.insert_pending_chip(None, &label, IconName::File, preview, cx);
        let client = self.client.clone();
        let thread_id = self.thread_id;
        let upload = cx.spawn(async move |this, cx| {
            let result = async {
                let data = cx
                    .background_spawn(async move {
                        let bytes = read()?;
                        ensure_fits(bytes.len() as u64)?;
                        anyhow::Ok(encode_base64(&bytes))
                    })
                    .await?;
                let response = client
                    .read_with(cx, |client, _| {
                        client.request(Request::UploadFile {
                            thread_id,
                            name: label,
                            data,
                        })
                    })
                    .await?;
                match response {
                    Response::UploadedFile(path) => Ok(Mention::Path(path)),
                    response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
                }
            }
            .await;
            this.update(cx, |this, cx| {
                this.upload_finished(chip, result, &failure, cx)
            })
            .log_err();
        });
        self.uploads.insert(chip, upload);
    }

    /// A chip whose mention follows once what it mentions is uploaded, in place of `range` (or
    /// the selection).
    pub(super) fn insert_pending_chip(
        &mut self,
        range: Option<std::ops::Range<usize>>,
        label: &str,
        icon: IconName,
        preview: ChipPreview,
        cx: &mut Context<Self>,
    ) -> ChipId {
        let copy_text: SharedString = format!("@{label}").into();
        let chip = self.composer.update(cx, |composer, cx| {
            composer.insert_chip(range, label, icon.path().into(), preview, copy_text, cx)
        });
        self.mention_kind = MentionKind::Any;
        cx.notify();
        chip
    }

    pub(super) fn upload_finished(
        &mut self,
        chip: ChipId,
        result: anyhow::Result<Mention>,
        failure: &str,
        cx: &mut Context<Self>,
    ) {
        // Its chip was deleted meanwhile.
        if self.uploads.remove(&chip).is_none() {
            return;
        }
        match result {
            Ok(mention) => {
                self.set_mention(chip, mention, cx);
                self.save_unsent_text(cx);
                if self.send_after_uploads && self.uploads.is_empty() {
                    self.send_after_uploads = false;
                    self.send_message(cx);
                }
            }
            Err(error) => {
                self.send_after_uploads = false;
                self.composer
                    .update(cx, |composer, cx| composer.remove_chip(chip, cx));
                self.attachment_failed(format!("{failure}: {error:#}"), cx);
            }
        }
        cx.notify();
    }

    /// Why files the user gave were left out.
    #[cfg(target_family = "wasm")]
    pub(crate) fn attachments_refused(&mut self, reasons: &[String], cx: &mut Context<Self>) {
        if !reasons.is_empty() {
            self.attachment_failed(reasons.join(" "), cx);
        }
    }

    pub(crate) fn attachment_failed(&mut self, error: String, cx: &mut Context<Self>) {
        log::error!("{error}");
        let error = SharedString::from(error);
        // Dismissed before, it's news again: the user tried again.
        self.dismissed_errors.remove(&error);
        self.attachment_error = Some(error);
        cx.notify();
    }
}
