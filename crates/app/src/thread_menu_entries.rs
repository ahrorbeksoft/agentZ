//! The entries a thread's two menus share, a right click's in the sidebar and its title's: in
//! one order, Pin, Rename, Regenerate Title and the Markdown entries first, then what each
//! menu adds, Archive, and Delete… alone below a line. Those that change the thread are off
//! while its machine is offline.

use std::rc::Rc;

use gpui::{App, Entity, SharedString, Window};
use projects::ThreadId;
use ui::{ContextMenu, ContextMenuEntry, prelude::*};

use crate::server_client::ServerClient;
use crate::sidebar::with_regenerate_title;
use crate::thread_markdown::with_markdown_items;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The first entries of a thread's menu, and what they do.
pub(crate) struct FirstEntries {
    /// Whether it's pinned, and `None` for a thread that can't be.
    pub(crate) is_pinned: Option<bool>,
    pub(crate) toggle_pinned: Handler,
    pub(crate) rename: Handler,
    /// For a thread with a conversation to title and copy: its machine and its title.
    pub(crate) conversation: Option<(Entity<ServerClient>, ThreadId, SharedString)>,
    pub(crate) is_offline: bool,
}

pub(crate) fn with_first_entries(
    menu: ContextMenu,
    first: FirstEntries,
    cx: &mut App,
) -> ContextMenu {
    let FirstEntries {
        is_pinned,
        toggle_pinned,
        rename,
        conversation,
        is_offline,
    } = first;
    let menu = menu
        .when_some(is_pinned, |menu, is_pinned| {
            let (label, icon) = if is_pinned {
                ("Unpin", IconName::Unpin)
            } else {
                ("Pin", IconName::Pin)
            };
            menu.item(change_entry(label, icon, is_offline, move |window, cx| {
                toggle_pinned(window, cx)
            }))
        })
        .item(change_entry(
            "Rename",
            IconName::Pencil,
            is_offline,
            move |window, cx| rename(window, cx),
        ));
    match conversation {
        Some((client, thread, title)) => with_markdown_items(
            with_regenerate_title(menu, &client, thread, cx),
            &client,
            thread,
            title,
        ),
        None => menu,
    }
}

pub(crate) fn archive_entry(
    is_archived: bool,
    is_offline: bool,
    handler: impl Fn(&mut Window, &mut App) + 'static,
) -> ContextMenuEntry {
    let (label, icon) = if is_archived {
        ("Unarchive", IconName::Undo)
    } else {
        ("Archive", IconName::Archive)
    };
    change_entry(label, icon, is_offline, handler)
}

/// Move to Another Machine…, which waits for the agent's turn to end.
pub(crate) fn move_entry(
    can_move: bool,
    handler: impl Fn(&mut Window, &mut App) + 'static,
) -> ContextMenuEntry {
    change_entry(
        "Move to Another Machine…",
        IconName::ArrowRightLeft,
        !can_move,
        handler,
    )
}

/// Delete…, below a line.
pub(crate) fn with_delete_entry(
    menu: ContextMenu,
    is_offline: bool,
    handler: impl Fn(&mut Window, &mut App) + 'static,
) -> ContextMenu {
    menu.separator().item(change_entry(
        "Delete…",
        IconName::Trash,
        is_offline,
        handler,
    ))
}

/// An entry that changes something on the thread's machine, which it can't while it's offline.
pub(crate) fn change_entry(
    label: impl Into<SharedString>,
    icon: IconName,
    is_offline: bool,
    handler: impl Fn(&mut Window, &mut App) + 'static,
) -> ContextMenuEntry {
    ContextMenuEntry::new(label)
        .icon(icon)
        .icon_color(Color::Muted)
        .disabled(is_offline)
        .handler(handler)
}
