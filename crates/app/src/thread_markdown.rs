//! Copy as Markdown and Open as Markdown, in a thread's title menu and its card's
//! (`design/next-ideas`, topic 8 A; Zed's Open Thread as Markdown): the thread's
//! conversation in Zed's format, read by its machine's server
//! ([`Request::ThreadMarkdown`]), copied, or written to a file named after the thread and
//! opened in the editor the panel's Open in names.

use std::path::{Path, PathBuf};

use agentz_protocol::{Request, Response};
#[cfg(not(target_family = "wasm"))]
use anyhow::Context as _;
use anyhow::{Result, bail};
#[cfg(not(target_family = "wasm"))]
use gpui::ClipboardItem;
use gpui::{App, Entity};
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
        move |_: &mut Window, cx: &mut App| copy_as_markdown(&client, thread, cx)
    };
    let open = {
        let client = client.clone();
        move |_: &mut Window, cx: &mut App| open_as_markdown(&client, thread, title.clone(), cx)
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

pub(crate) fn copy_as_markdown(client: &Entity<ServerClient>, thread: ThreadId, cx: &mut App) {
    let markdown = read_markdown(client, thread, cx);
    // Safari takes a copy only as its click is handled, before the server's answer.
    #[cfg(target_family = "wasm")]
    gpui_web::write_text_when_ready(markdown);
    #[cfg(not(target_family = "wasm"))]
    cx.spawn(async move |cx| {
        let markdown = markdown.await?;
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(markdown)));
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

/// Writes the thread's Markdown to a file named after it on this Mac and opens it in the
/// editor the panel's Open in would (the last one used, else the first found), or with the
/// system's app for Markdown when none is found.
pub(crate) fn open_as_markdown(
    client: &Entity<ServerClient>,
    thread: ThreadId,
    title: SharedString,
    cx: &mut App,
) {
    let markdown = read_markdown(client, thread, cx);
    // A browser has no files of its own: it shows the Markdown in a tab.
    #[cfg(target_family = "wasm")]
    {
        cx.spawn(async move |_| {
            let markdown = markdown.await?;
            let path = markdown_path(Path::new(""), &title, thread);
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            crate::browser_files::show(&name, markdown.as_bytes())
        })
        .detach_and_log_err(cx);
    }
    #[cfg(not(target_family = "wasm"))]
    cx.spawn(async move |cx| {
        let markdown = markdown.await?;
        let path = markdown_path(&std::env::temp_dir(), &title, thread);
        let write_path = path.clone();
        cx.background_spawn(async move {
            if let Some(folder) = write_path.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("creating {}", folder.display()))?;
            }
            std::fs::write(&write_path, markdown)
                .with_context(|| format!("writing {}", write_path.display()))
        })
        .await?;
        let open = cx.update(|cx| {
            let machine = Machines::local(cx).read(cx).machine();
            match Choices::of(machine, cx).preferred() {
                Some(editor) => Some(open_in_editor::open(machine, &path, editor, None, cx)),
                None => {
                    cx.open_with_system(&path);
                    None
                }
            }
        });
        if let Some(open) = open {
            open.await.log_err();
        }
        anyhow::Ok(())
    })
    .detach_and_log_err(cx);
}

/// Where a thread's Markdown is written: `agentZ/<title>.md` in the temporary folder, its
/// title made a safe file name, or the thread's number for a thread without one.
pub(crate) fn markdown_path(temp_dir: &Path, title: &str, thread: ThreadId) -> PathBuf {
    let name: String = title
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '\0' => '-',
            character if character.is_control() => ' ',
            character => character,
        })
        .collect();
    let name = name.trim().trim_start_matches('.');
    let name = if name.is_empty() {
        format!("Thread {}", thread.0)
    } else {
        name.chars().take(120).collect()
    };
    temp_dir.join("agentZ").join(format!("{name}.md"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_named_after_the_thread() {
        let temp = Path::new("/tmp");
        assert_eq!(
            markdown_path(temp, "Fix the login", ThreadId(3)),
            Path::new("/tmp/agentZ/Fix the login.md")
        );
        assert_eq!(
            markdown_path(temp, "src/main.rs: tidy", ThreadId(3)),
            Path::new("/tmp/agentZ/src-main.rs- tidy.md")
        );
        assert_eq!(
            markdown_path(temp, "  ", ThreadId(3)),
            Path::new("/tmp/agentZ/Thread 3.md")
        );
        assert_eq!(
            markdown_path(temp, "..hidden", ThreadId(3)),
            Path::new("/tmp/agentZ/hidden.md")
        );
    }
}
