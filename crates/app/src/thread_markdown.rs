//! Copy as Markdown and Open as Markdown, in a thread's title menu and its card's
//! (`design/next-ideas`, topic 8 A; Zed's Open Thread as Markdown): the thread's
//! conversation in Zed's format, read by its machine's server
//! ([`Request::ThreadMarkdown`]), copied, or written to a file named after the thread and
//! opened in the editor the panel's Open in names.

#[cfg(not(target_family = "wasm"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_family = "wasm"))]
use std::time::Duration;

use agentz_protocol::{Request, Response};
#[cfg(not(target_family = "wasm"))]
use anyhow::Context as _;
use anyhow::{Result, bail};
#[cfg(not(target_family = "wasm"))]
use gpui::ClipboardItem;
use gpui::{App, AsyncWindowContext, Entity, PromptLevel};
use projects::ThreadId;
use ui::{ContextMenu, ContextMenuEntry, prelude::*};
#[cfg(not(target_family = "wasm"))]
use util::ResultExt as _;

#[cfg(not(target_family = "wasm"))]
use crate::machines::Machines;
#[cfg(not(target_family = "wasm"))]
use crate::open_in_editor::{self, Choices};
use crate::server_client::ServerClient;

/// Adds Copy as Markdown and Open as Markdown to a thread's menu.
pub(crate) fn with_markdown_items(
    menu: ContextMenu,
    client: &Entity<ServerClient>,
    thread: ThreadId,
    title: SharedString,
) -> ContextMenu {
    let copy = {
        let client = client.clone();
        move |window: &mut Window, cx: &mut App| copy_as_markdown(&client, thread, window, cx)
    };
    let open = {
        let client = client.clone();
        move |window: &mut Window, cx: &mut App| {
            open_as_markdown(&client, thread, title.clone(), window, cx)
        }
    };
    menu.item(
        ContextMenuEntry::new("Copy as Markdown")
            .icon(IconName::Copy)
            .icon_color(Color::Muted)
            .handler(copy),
    )
    .item(
        ContextMenuEntry::new("Open as Markdown")
            .icon(IconName::FileMarkdown)
            .icon_color(Color::Muted)
            .handler(open),
    )
}

/// The thread's conversation as Markdown, from its machine's server.
fn read_markdown(
    client: &Entity<ServerClient>,
    thread: ThreadId,
    cx: &App,
) -> impl Future<Output = Result<String>> + use<> {
    let response = client.read(cx).request(Request::ThreadMarkdown(thread));
    async move {
        match response.await? {
            Response::ThreadMarkdown(markdown) => Ok(markdown),
            response => bail!("expected the thread's Markdown, got {response:?}"),
        }
    }
}

/// Set as a thread is copied, for the shell to say so on a phone (`design/phone`), where the
/// menu that copied it is gone and nothing else changes.
pub(crate) struct CopiedThread;

impl gpui::Global for CopiedThread {}

pub(crate) fn copy_as_markdown(
    client: &Entity<ServerClient>,
    thread: ThreadId,
    window: &mut Window,
    cx: &mut App,
) {
    let markdown = read_markdown(client, thread, cx);
    // Safari takes a copy only as its click is handled, before the server's answer.
    #[cfg(target_family = "wasm")]
    let copied = {
        let (failed, failure) = futures::channel::oneshot::channel();
        gpui_web::write_text_when_ready(async move {
            let markdown = markdown.await;
            if let Err(error) = &markdown {
                failed.send(format!("{error:#}")).ok();
            }
            markdown
        });
        async move {
            match failure.await {
                Ok(reason) => Err(anyhow::anyhow!(reason)),
                Err(_) => Ok(()),
            }
        }
    };
    window
        .spawn(cx, async move |cx| {
            #[cfg(target_family = "wasm")]
            let copied = copied.await;
            #[cfg(not(target_family = "wasm"))]
            let copied = async {
                let markdown = markdown.await?;
                cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(markdown)))
            }
            .await;
            if copied.is_ok() {
                cx.update(|_, cx| cx.set_global(CopiedThread)).ok();
            }
            say_if_failed("Couldn't copy the thread", copied, cx);
        })
        .detach();
}

/// Writes the thread's Markdown to a file named after it on this Mac and opens it in the
/// editor the panel's Open in would (the last one used, else the first found), or with the
/// system's app for Markdown when none is found.
pub(crate) fn open_as_markdown(
    client: &Entity<ServerClient>,
    thread: ThreadId,
    title: SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    let client = client.clone();
    window
        .spawn(cx, async move |cx| {
            let opened = write_and_open(&client, thread, title, cx).await;
            say_if_failed("Couldn't open the thread", opened, cx);
        })
        .detach();
}

/// Says why it failed: nothing else would tell that nothing was copied or opened.
fn say_if_failed(title: &str, result: Result<()>, cx: &mut AsyncWindowContext) {
    let Err(error) = result else {
        return;
    };
    log::error!("{title}: {error:#}");
    let said = cx.update(|window, cx| {
        window.prompt(
            PromptLevel::Critical,
            title,
            Some(&format!("{error:#}")),
            &["OK"],
            cx,
        )
    });
    if said.is_err() {
        log::info!("the window closed before it could say so");
    }
}

/// A browser has no files of its own: it shows the Markdown in a tab.
#[cfg(target_family = "wasm")]
async fn write_and_open(
    client: &Entity<ServerClient>,
    thread: ThreadId,
    title: SharedString,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let markdown = cx
        .update(|_, cx| read_markdown(client, thread, cx))?
        .await?;
    crate::browser_files::show(&markdown_name(&title, thread), markdown.as_bytes())
}

#[cfg(not(target_family = "wasm"))]
async fn write_and_open(
    client: &Entity<ServerClient>,
    thread: ThreadId,
    title: SharedString,
    cx: &mut AsyncWindowContext,
) -> Result<()> {
    let markdown = cx
        .update(|_, cx| read_markdown(client, thread, cx))?
        .await?;
    let path = exports_dir().join(markdown_name(&title, thread));
    let write_path = path.clone();
    cx.background_spawn(async move { write_export(&write_path, &markdown) })
        .await?;
    let open = cx.update(|_, cx| {
        let machine = Machines::local(cx).read(cx).machine();
        match Choices::of(machine, cx).preferred() {
            Some(editor) => Some(open_in_editor::open(machine, &path, editor, None, cx)),
            None => {
                cx.open_with_system(&path);
                None
            }
        }
    })?;
    match open {
        Some(open) => open.await,
        None => Ok(()),
    }
}

/// Where threads' Markdown is written: in the data directory, as a temporary folder can be one
/// every account of the computer reads.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn exports_dir() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join("agentz-test-exports");
    }
    paths::data_dir().join("exports")
}

/// Writes one, and lets go of those a week old: the editor has the file open for a while.
#[cfg(not(target_family = "wasm"))]
fn write_export(path: &Path, markdown: &str) -> Result<()> {
    const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
    let folder = path.parent().context("the export has no folder")?;
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(folder)
        .with_context(|| format!("creating {}", folder.display()))?;
    for old in std::fs::read_dir(folder)?.flatten() {
        let is_old = old
            .metadata()
            .and_then(|file| file.modified())
            .is_ok_and(|written| written.elapsed().is_ok_and(|age| age > KEPT));
        if is_old {
            std::fs::remove_file(old.path()).log_err();
        }
    }
    std::fs::write(path, markdown).with_context(|| format!("writing {}", path.display()))
}

/// The most bytes of a name: a file's can have 255.
const MAX_NAME: usize = 200;

/// What a thread's Markdown is called: `<title>.md`, its title made a safe file name, or the
/// thread's number for a thread without one.
pub(crate) fn markdown_name(title: &str, thread: ThreadId) -> String {
    let name: String = title
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '\0' => '-',
            character if character.is_control() => ' ',
            character => character,
        })
        .collect();
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() {
        return format!("Thread {}.md", thread.0);
    }
    let short: String = name.chars().take(120).collect();
    format!("{}.md", &short[..short.floor_char_boundary(MAX_NAME)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_named_after_the_thread() {
        let name = |title: &str| markdown_name(title, ThreadId(3));
        assert_eq!(name("Fix the login"), "Fix the login.md");
        assert_eq!(name("src/main.rs: tidy"), "src-main.rs- tidy.md");
        assert_eq!(name("  "), "Thread 3.md");
        assert_eq!(name("..hidden"), "hidden.md");
        // A title in another script can be three bytes a character, and a name has 255.
        let long = name(&"漢".repeat(120));
        assert!(long.len() <= 255 && long.ends_with("漢.md"), "{long}");
    }

    /// Nobody else on the computer reads them, and an old one goes.
    #[cfg(unix)]
    #[test]
    fn exports_are_the_users_own() {
        use std::os::unix::fs::PermissionsExt as _;

        let data = tempfile::tempdir().expect("a folder");
        let folder = data.path().join("exports");
        write_export(&folder.join("old.md"), "Old").expect("written");
        std::fs::File::open(folder.join("old.md"))
            .and_then(|file| {
                file.set_modified(std::time::SystemTime::now() - Duration::from_secs(8 * 86_400))
            })
            .expect("made old");
        write_export(&folder.join("new.md"), "New").expect("written");
        assert!(!folder.join("old.md").exists());
        assert_eq!(
            std::fs::read_to_string(folder.join("new.md")).expect("read"),
            "New"
        );
        let mode = std::fs::metadata(&folder)
            .expect("a folder")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}
