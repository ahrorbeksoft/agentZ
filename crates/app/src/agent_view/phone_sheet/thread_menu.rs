//! The phone's Thread sheet (`design/mobile-view`, topic 16 B/E): what the desktop's toolbar
//! buttons and title menu offer — Review Changes, the terminal drawer, then Pin, Rename,
//! Regenerate Title, Copy as Markdown, Archive and Delete as labelled rows, the actions
//! shared with the menu rather than copied.

use gpui::Context;
use ui::prelude::*;

use crate::agent_view::header::{
    archive_or_unarchive_thread, confirm_delete_thread, pin_or_unpin_thread,
};
use crate::agent_view::phone_sheet::{sheet_action, sheet_divider};
use crate::machines::{Machines, ThreadKey};
use crate::thread_markdown::copy_as_markdown;

use super::super::{AgentView, AgentViewEvent};

impl AgentView {
    /// The rows of the Thread sheet, in the title menu's order. A row closes the sheet,
    /// then acts.
    pub(super) fn render_thread_menu_sheet(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (client, thread_id) = self.header_thread(cx);
        let key = ThreadKey {
            machine: client.read(cx).machine(),
            thread: thread_id,
        };
        let store = client.read(cx).projects().clone();
        let thread = store.read(cx).thread(thread_id).cloned();
        let is_pinned = thread
            .as_ref()
            .filter(|thread| thread.can_pin())
            .map(projects::Thread::is_pinned);
        let is_archived = thread
            .as_ref()
            .is_some_and(|thread| thread.archived_at.is_some());
        let can_archive = thread
            .as_ref()
            .is_some_and(|thread| !thread.in_workspaces());
        let is_draft = self.is_draft(cx);
        // Its machine isn't there to take what these change.
        let is_offline = client.read(cx).shows_offline();
        let title = self.header_title(cx);
        let is_regenerating = client.read(cx).is_regenerating_title(thread_id);
        let can_regenerate = client.read(cx).can_regenerate_titles() && !is_draft;
        let is_terminal_open = self.is_drawer_open;

        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        rows.push(
            sheet_action(
                "thread-menu-review-changes",
                IconName::Diff,
                "Review Changes",
                false,
                cx,
            )
            .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                this.close_phone_sheet(cx);
                window.dispatch_action(Box::new(crate::ToggleDiff), cx);
            }))
            .into_any_element(),
        );
        if !self.is_chat(cx) {
            rows.push(
                sheet_action(
                    "thread-menu-terminal",
                    IconName::Terminal,
                    if is_terminal_open {
                        "Hide Terminal"
                    } else {
                        "Open Terminal"
                    },
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                    this.close_phone_sheet(cx);
                    this.toggle_terminal_drawer(window, cx);
                }))
                .into_any_element(),
            );
        }
        rows.push(sheet_divider(cx).into_any_element());
        if let Some(is_pinned) = is_pinned {
            rows.push(
                sheet_action(
                    "thread-menu-pin",
                    if is_pinned {
                        IconName::Unpin
                    } else {
                        IconName::Pin
                    },
                    if is_pinned { "Unpin" } else { "Pin" },
                    false,
                    cx,
                )
                .map(|row| {
                    if is_offline {
                        return row.opacity(0.5);
                    }
                    row.on_click(cx.listener({
                        let store = store.clone();
                        move |this, _: &gpui::ClickEvent, _, cx| {
                            this.close_phone_sheet(cx);
                            pin_or_unpin_thread(&store, thread_id, is_pinned, cx);
                        }
                    }))
                })
                .into_any_element(),
            );
        }
        rows.push(
            sheet_action("thread-menu-rename", IconName::Pencil, "Rename", false, cx)
                .map(|row| {
                    if is_offline {
                        return row.opacity(0.5);
                    }
                    row.on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                        this.close_phone_sheet(cx);
                        this.start_rename(window, cx);
                    }))
                })
                .into_any_element(),
        );
        if can_regenerate {
            rows.push(
                sheet_action(
                    "thread-menu-regenerate",
                    IconName::RefreshTitle,
                    if is_regenerating {
                        "Regenerating Title…"
                    } else {
                        "Regenerate Title"
                    },
                    false,
                    cx,
                )
                .opacity(if is_regenerating { 0.5 } else { 1.0 })
                .on_click(cx.listener({
                    let client = client.clone();
                    move |this, _: &gpui::ClickEvent, _, cx| {
                        this.close_phone_sheet(cx);
                        if is_regenerating {
                            return;
                        }
                        crate::sidebar::regenerate_title(&client, thread_id, cx);
                    }
                }))
                .into_any_element(),
            );
        }
        if !is_draft {
            rows.push(
                sheet_action(
                    "thread-menu-copy-markdown",
                    IconName::Copy,
                    "Copy as Markdown",
                    false,
                    cx,
                )
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.close_phone_sheet(cx);
                    copy_as_markdown(&client, thread_id, cx);
                }))
                .into_any_element(),
            );
        }
        if let Some(can_move) =
            Machines::try_global(cx).and_then(|machines| machines.read(cx).offers_move(key, cx))
        {
            rows.push(
                sheet_action(
                    "thread-menu-move",
                    IconName::ArrowRightLeft,
                    "Move to Another Machine…",
                    false,
                    cx,
                )
                .map(|row| {
                    if !can_move {
                        return row.opacity(0.5);
                    }
                    row.on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                        this.close_phone_sheet(cx);
                        cx.emit(AgentViewEvent::MoveToMachine { to: None });
                    }))
                })
                .into_any_element(),
            );
        }
        if can_archive {
            rows.push(
                sheet_action(
                    "thread-menu-archive",
                    if is_archived {
                        IconName::Undo
                    } else {
                        IconName::Archive
                    },
                    if is_archived { "Unarchive" } else { "Archive" },
                    false,
                    cx,
                )
                .map(|row| {
                    if is_offline {
                        return row.opacity(0.5);
                    }
                    row.on_click(cx.listener({
                        let store = store.clone();
                        move |this, _: &gpui::ClickEvent, _, cx| {
                            this.close_phone_sheet(cx);
                            archive_or_unarchive_thread(&store, thread_id, is_archived, cx);
                        }
                    }))
                })
                .into_any_element(),
            );
        }
        rows.push(sheet_divider(cx).into_any_element());
        rows.push(
            sheet_action("thread-menu-delete", IconName::Trash, "Delete…", true, cx)
                .map(|row| {
                    if is_offline {
                        return row.opacity(0.5);
                    }
                    row.on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                        this.close_phone_sheet(cx);
                        confirm_delete_thread(&store, thread_id, title.as_ref(), window, cx);
                    }))
                })
                .into_any_element(),
        );

        v_flex().w_full().children(rows)
    }
}
