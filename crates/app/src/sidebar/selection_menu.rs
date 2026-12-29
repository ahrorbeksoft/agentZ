//! The menu right-clicking a selected card opens, for every selected thread, as t3code's
//! `handleMultiSelectContextMenu`: Pin (3) (Unpin once they're all pinned), Snooze (3) ▸,
//! Archive (3), Mark Unread (2) and Delete (3)…, each counting the threads it acts on and
//! left out when there are none. Finishing one clears the selection.

use std::rc::Rc;

use gpui::{App, Context, Entity, PromptLevel, WeakEntity, Window};
use projects::ThreadId;
use ui::{ContextMenu, ContextMenuEntry, prelude::*};

use super::thread_menu::{count_below, threads_below};
use super::{Sidebar, SidebarEvent};
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::snooze;

/// The threads each entry of the selection's menu acts on.
#[derive(Debug, Default, PartialEq)]
pub(super) struct SelectionActions {
    pub(super) pin: Vec<ThreadKey>,
    pub(super) unpin: Vec<ThreadKey>,
    /// Every thread, when every one can be snoozed, as t3code's `canSnoozeSelection`.
    pub(super) snooze: Option<Vec<ThreadKey>>,
    pub(super) archive: Vec<ThreadKey>,
    pub(super) mark_unread: Vec<ThreadKey>,
    pub(super) delete: Vec<ThreadKey>,
    /// Every one is on an offline machine, where nothing takes these: the entries are off.
    pub(super) is_offline: bool,
}

impl SelectionActions {
    /// The menu's entries, in its order.
    pub(super) fn labels(&self) -> Vec<String> {
        let count = |label: &str, threads: &[ThreadKey]| {
            (!threads.is_empty()).then(|| format!("{label} ({})", threads.len()))
        };
        [
            count("Pin", &self.pin).or_else(|| count("Unpin", &self.unpin)),
            self.snooze
                .as_deref()
                .and_then(|threads| count("Snooze", threads)),
            count("Archive", &self.archive),
            count("Mark Unread", &self.mark_unread),
            (!self.delete.is_empty()).then(|| format!("Delete ({})…", self.delete.len())),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

impl Sidebar {
    /// What the selection's menu does for `threads`.
    pub(super) fn selection_actions(&self, threads: &[ThreadKey], cx: &App) -> SelectionActions {
        let machines = self.machines.read(cx);
        let is_offline = threads
            .iter()
            .all(|key| machines.shows_offline(key.machine, cx));
        let mut actions = SelectionActions {
            is_offline,
            snooze: Some(threads.to_vec()),
            ..Default::default()
        };
        for key in threads {
            let Some(store) = self.store(key.machine, cx) else {
                continue;
            };
            let store = store.read(cx);
            let Some(thread) = store.thread(key.thread) else {
                continue;
            };
            // Which threads were seen is this app's own to say. The open one is read again at
            // once.
            if self.active_thread != Some(*key) && store.can_mark_unread(key.thread) {
                actions.mark_unread.push(*key);
            }
            // Offline, there's no server to take the rest: it's for the others.
            if !is_offline && machines.shows_offline(key.machine, cx) {
                actions.snooze = None;
                continue;
            }
            actions.delete.push(*key);
            if thread.can_pin() {
                if thread.is_pinned() {
                    actions.unpin.push(*key);
                } else {
                    actions.pin.push(*key);
                }
            }
            if !store.can_snooze_thread(key.thread) {
                actions.snooze = None;
            }
            // Terminals aren't archived: a shell or an agent CLI is deleted when done with.
            if thread.terminal.is_none() {
                actions.archive.push(*key);
            }
        }
        actions
    }

    /// A card's right-click menu: the selection's when the card is selected, else its own.
    pub(super) fn card_menu(
        &self,
        key: ThreadKey,
        is_terminal: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let sidebar = cx.entity().downgrade();
        let single = self.thread_menu(key, is_terminal, cx);
        move |window, cx| {
            let selection = sidebar
                .read_with(cx, |sidebar, cx| sidebar.selection_for_menu(key, cx))
                .ok()
                .flatten()
                .filter(|threads| !threads.is_empty());
            match selection {
                Some(threads) => {
                    let menu = selection_menu(sidebar.clone(), threads, window, cx);
                    sidebar
                        .update(cx, |sidebar, cx| sidebar.row_menu_opened(key, &menu, cx))
                        .ok();
                    menu
                }
                None => single(window, cx),
            }
        }
    }

    /// Delete… for the selection: asks once for all of them.
    fn confirm_delete_threads(
        &mut self,
        threads: Vec<ThreadKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let removes_checkouts = threads.iter().any(|key| {
            self.store(key.machine, cx).is_some_and(|store| {
                store
                    .read(cx)
                    .workspace_removed_on_delete(key.thread, cx)
                    .is_some()
            })
        });
        // By machine, as each has its own threads.
        let (mut subchats, mut below) = (0, 0);
        let mut machines: Vec<MachineId> = threads.iter().map(|key| key.machine).collect();
        machines.sort();
        machines.dedup();
        for machine in machines {
            let Some(store) = self.store(machine, cx) else {
                continue;
            };
            let on_machine: Vec<ThreadId> = threads
                .iter()
                .filter(|key| key.machine == machine)
                .map(|key| key.thread)
                .collect();
            let counts = threads_below(store.read(cx), &on_machine);
            subchats += counts.0;
            below += counts.1;
        }
        let removed = match count_below(subchats, below) {
            Some(below) => {
                format!("The threads, their {below} and all their conversations will be removed.")
            }
            None => "The threads and their conversations will be removed.".to_string(),
        };
        let checkouts = if removes_checkouts {
            " Their worktrees and pastures go too, unless they have changes or another thread \
             uses them."
        } else {
            ""
        };
        let has_chat_folders = threads.iter().any(|key| {
            self.store(key.machine, cx).is_some_and(|store| {
                store
                    .read(cx)
                    .thread(key.thread)
                    .is_some_and(|thread| thread.is_chat() && thread.workspace.is_some())
            })
        });
        let folders = if has_chat_folders {
            " The chats' folders go too, with the files in them, unless another thread uses them."
        } else {
            ""
        };
        let detail = format!("{removed}{checkouts}{folders} This can't be undone.");
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Delete {} threads?", threads.len()),
            Some(&detail),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            this.update(cx, |this, cx| {
                for key in &threads {
                    if let Some(store) = this.store(key.machine, cx) {
                        store.update(cx, |store, cx| store.delete_thread(key.thread, cx));
                    }
                }
                this.clear_card_selection(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Runs one of the menu's entries on each of its threads, then clears the selection.
    fn act_on_selection(
        &mut self,
        threads: &[ThreadKey],
        action: SelectionAction,
        cx: &mut Context<Self>,
    ) {
        // Each pinned thread goes above the pinned ones, so the last goes first to keep their
        // order.
        if action == SelectionAction::Pin {
            for key in threads.iter().rev() {
                Machines::pin_thread(&self.machines, *key, cx);
            }
        } else {
            for key in threads {
                let Some(store) = self.store(key.machine, cx) else {
                    continue;
                };
                store.update(cx, |store, cx| match action {
                    SelectionAction::Pin => {}
                    SelectionAction::Unpin => store.unpin_thread(key.thread, cx),
                    SelectionAction::Archive => store.archive_thread(key.thread, cx),
                    SelectionAction::MarkUnread => store.mark_unread(key.thread, cx),
                });
            }
        }
        self.clear_card_selection(cx);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectionAction {
    Pin,
    Unpin,
    Archive,
    MarkUnread,
}

fn selection_menu(
    sidebar: WeakEntity<Sidebar>,
    threads: Vec<ThreadKey>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let actions = sidebar
        .read_with(cx, |sidebar, cx| sidebar.selection_actions(&threads, cx))
        .unwrap_or_default();
    let labels = actions.labels();
    let is_offline = actions.is_offline;
    ContextMenu::build(window, cx, move |menu, _, _| {
        let mut labels = labels.iter().cloned().map(SharedString::from);
        let entry = |label: Option<SharedString>,
                     icon: IconName,
                     threads: Vec<ThreadKey>,
                     action: SelectionAction| {
            let sidebar = sidebar.clone();
            ContextMenuEntry::new(label.unwrap_or_default())
                .icon(icon)
                .icon_color(Color::Muted)
                .disabled(is_offline && action != SelectionAction::MarkUnread)
                .handler(move |_, cx| {
                    sidebar
                        .update(cx, |sidebar, cx| {
                            sidebar.act_on_selection(&threads, action, cx)
                        })
                        .ok();
                })
        };
        let menu = if !actions.pin.is_empty() {
            menu.item(entry(
                labels.next(),
                IconName::Pin,
                actions.pin.clone(),
                SelectionAction::Pin,
            ))
        } else if !actions.unpin.is_empty() {
            menu.item(entry(
                labels.next(),
                IconName::Unpin,
                actions.unpin.clone(),
                SelectionAction::Unpin,
            ))
        } else {
            menu
        };
        let menu = match actions.snooze.clone() {
            Some(_) if is_offline => menu.item(
                ContextMenuEntry::new(labels.next().unwrap_or_default())
                    .icon(IconName::AlarmClock)
                    .icon_color(Color::Muted)
                    .disabled(true),
            ),
            Some(snoozed) => {
                let label = labels.next().unwrap_or_default();
                let sidebar = sidebar.clone();
                menu.submenu_with_colored_icon(
                    label,
                    IconName::AlarmClock,
                    Color::Muted,
                    move |menu, _, cx| {
                        let sidebar = sidebar.clone();
                        let custom = snoozed.clone();
                        // Snoozed, the threads leave the cards, and with them the selection.
                        snooze::snooze_menu(
                            menu,
                            Rc::from(snoozed.clone()),
                            None,
                            move |_, cx| {
                                let threads = custom.clone();
                                sidebar
                                    .update(cx, |sidebar, cx| {
                                        sidebar.clear_card_selection(cx);
                                        cx.emit(SidebarEvent::CustomSnooze(threads));
                                    })
                                    .ok();
                            },
                            cx,
                        )
                    },
                )
            }
            None => menu,
        };
        let menu = menu
            .when(!actions.archive.is_empty(), |menu| {
                menu.item(entry(
                    labels.next(),
                    IconName::Archive,
                    actions.archive.clone(),
                    SelectionAction::Archive,
                ))
            })
            .when(!actions.mark_unread.is_empty(), |menu| {
                menu.item(entry(
                    labels.next(),
                    IconName::Envelope,
                    actions.mark_unread.clone(),
                    SelectionAction::MarkUnread,
                ))
            });
        let sidebar = sidebar.clone();
        let deleted = actions.delete.clone();
        if deleted.is_empty() {
            return menu;
        }
        menu.separator().item(
            ContextMenuEntry::new(labels.next().unwrap_or_default())
                .icon(IconName::Trash)
                .icon_color(Color::Muted)
                .disabled(is_offline)
                .handler(move |window, cx| {
                    let threads = deleted.clone();
                    sidebar
                        .update(cx, |sidebar, cx| {
                            sidebar.confirm_delete_threads(threads, window, cx)
                        })
                        .ok();
                }),
        )
    })
}
