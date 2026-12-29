//! The phone's Thread sheet (`design/mobile-view`, topic 16 B/E): what the desktop's toolbar
//! buttons and title menu offer — Review Changes, the terminal drawer, then Pin, Rename,
//! Regenerate Title, Copy as Markdown, Reload Agent, Archive and Delete, and a fork's Merge
//! Back, as labelled rows, the actions shared with the menu rather than copied.

use agentz_protocol::thread::ConnectionStatus;
use gpui::Context;
use ui::prelude::*;

use crate::agent_view::header::{
    archive_or_unarchive_thread, confirm_delete_thread, pin_or_unpin_thread,
};
use crate::agent_view::phone_sheet::{PhoneSheet, sheet_action, sheet_divider};
use crate::machines::Machines;
use crate::thread_markdown::copy_as_markdown;

use super::super::{AgentView, AgentViewEvent};

impl AgentView {
    /// The rows of the Thread sheet, in the title menu's order. A row closes the sheet,
    /// then acts.
    pub(super) fn render_thread_menu_sheet(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (client, thread_id) = (self.client.clone(), self.thread_id);
        let store = self.store.clone();
        let thread = store.read(cx).thread(thread_id).cloned();
        let is_pinned = thread
            .as_ref()
            .filter(|thread| thread.can_pin() && self.parent(cx).is_none())
            .map(projects::Thread::is_pinned);
        let is_archived = thread
            .as_ref()
            .is_some_and(|thread| thread.archived_at.is_some());
        let can_archive = self.can_archive(cx);
        let can_delete = self.can_delete(cx);
        let is_draft = self.is_draft(cx);
        // Its machine isn't there to take what these change.
        let is_offline = client.read(cx).shows_offline();
        let title = self.header_title(cx);
        let is_regenerating = client.read(cx).is_regenerating_title(thread_id);
        let can_regenerate = client.read(cx).can_regenerate_titles() && !is_draft;
        let is_terminal_open = self.is_drawer_open;

        // In a subthread the rows are its parent's, whose agent and fork aren't at hand here.
        let is_subthread = self.header_parent(cx).is_some();
        let own_thread = self.thread.read(cx);
        let can_reload = !is_draft
            && !is_subthread
            && !is_archived
            && own_thread.status() != &ConnectionStatus::Connecting
            && !is_offline;
        let is_fork = !is_subthread
            && thread
                .as_ref()
                .and_then(|thread| thread.forked_from)
                .is_some_and(|fork_point| store.read(cx).thread(fork_point.thread).is_some());
        let can_merge = !is_offline && !own_thread.is_working() && self.merging.is_none();

        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        // A chat has no folder: no changes, nor a terminal.
        if !self.is_chat(cx) {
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
        if self.has_files(cx) {
            rows.push(
                sheet_action("thread-menu-files", IconName::Folder, "Files", false, cx)
                    .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                        this.open_phone_files(window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if self.has_own_panel() {
            rows.push(
                sheet_action(
                    "thread-menu-details",
                    IconName::SquareMenu,
                    "Thread Details",
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                    if let Some(inspector) = &this.inspector {
                        inspector.update(cx, |inspector, cx| inspector.reload_base_changes(cx));
                    }
                    this.open_phone_sheet(PhoneSheet::Details, window, cx);
                }))
                .into_any_element(),
            );
        }
        if !is_draft {
            rows.push(
                sheet_action(
                    "thread-menu-find",
                    IconName::MagnifyingGlass,
                    "Find in Thread",
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                    this.close_phone_sheet(cx);
                    this.find_in_thread(&crate::agent_view::FindInThread, window, cx);
                    window.request_virtual_keyboard();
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
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                    this.close_phone_sheet(cx);
                    copy_as_markdown(&client, thread_id, window, cx);
                }))
                .into_any_element(),
            );
        }
        if can_reload {
            rows.push(
                sheet_action(
                    "thread-menu-reload-agent",
                    IconName::RotateCw,
                    "Reload Agent",
                    false,
                    cx,
                )
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.close_phone_sheet(cx);
                    this.thread.update(cx, |thread, cx| thread.reload(cx));
                }))
                .into_any_element(),
            );
        }
        if is_fork {
            rows.push(
                sheet_action(
                    "thread-menu-merge-back",
                    IconName::GitMerge,
                    "Merge Back",
                    false,
                    cx,
                )
                .opacity(if can_merge { 1.0 } else { 0.5 })
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.close_phone_sheet(cx);
                    if can_merge {
                        this.merge_back(cx);
                    }
                }))
                .into_any_element(),
            );
        }
        if let Some(can_move) = Machines::try_global(cx)
            .and_then(|machines| machines.read(cx).offers_move(self.key(cx), cx))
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
        let snoozed = store
            .read(cx)
            .is_thread_snoozed(thread_id, crate::clock::now());
        if snoozed || store.read(cx).can_snooze_thread(thread_id) {
            rows.push(
                sheet_action(
                    "thread-menu-snooze",
                    if snoozed {
                        IconName::AlarmClockOff
                    } else {
                        IconName::AlarmClock
                    },
                    if snoozed { "Wake Now" } else { "Snooze…" },
                    false,
                    cx,
                )
                .map(|row| {
                    if is_offline {
                        return row.opacity(0.5);
                    }
                    row.on_click(cx.listener({
                        let store = store.clone();
                        move |this, _: &gpui::ClickEvent, window, cx| {
                            if snoozed {
                                this.close_phone_sheet(cx);
                                store.update(cx, |store, cx| store.wake_thread(thread_id, cx));
                            } else {
                                this.open_phone_sheet(PhoneSheet::Snooze, window, cx);
                            }
                        }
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
        if can_delete {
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
        }

        v_flex().w_full().children(rows)
    }
}
