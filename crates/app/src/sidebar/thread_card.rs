//! t3code's thread card and draft row, the sidebar's largest pieces: what a card shows (project,
//! status, title, machine, agent, checkout, lineage) and how clicking, hovering and its buttons
//! act on it.

use gpui::{AnyElement, App, ClickEvent, Context, Entity, FontWeight, Hsla, Stateful, Window, svg};
use projects::{GitHead, Project, Thread, WorkspaceKind};
use ui::{Tooltip, prelude::*, right_click_menu};

use super::card_menus::{ButtonPlace, CardMenuKind};
use super::details::{describe_folder, render_details_popover};
use super::drag::DropVerb;
use super::emphasis::{render_card_title, should_recede};
use super::held_thread::{DraggedThread, render_drop_badge};
use super::parts::{
    folder_name, format_relative_time, render_chat_icon, render_folder_icon, render_status_pill,
    subthread_states, subthreads_tooltip, thread_agent_icon,
};
use super::switching::render_jump_hint;
use super::{CARD_HEIGHT, Sidebar, SidebarEvent, ThreadCheckout, thread_element_id};
use crate::machines::{MachineId, Scope, ThreadKey, project_at};
use crate::markdown_text::markdown_text;
use crate::project_info::{render_project_icon, workspace_icon};
use crate::project_store::{ProjectStore, ThreadStatus};

impl Sidebar {
    /// Clicking opens the thread; double-clicking renames it, as in t3code. With ⌘ or ⇧ held,
    /// a card is selected instead (`selection.rs`).
    pub(super) fn thread_click_handler(
        &self,
        thread_id: ThreadKey,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, event: &ClickEvent, window, cx| {
            if this.select_card_on_click(thread_id, event.modifiers(), cx) {
                return;
            }
            this.clear_card_selection(cx);
            if event.click_count() >= 2 {
                this.start_renaming(thread_id, window, cx);
            } else {
                cx.emit(SidebarEvent::OpenThread(thread_id));
            }
        })
    }

    pub(super) fn render_project_icon(
        &self,
        machine: MachineId,
        project: Option<&Project>,
        cx: &App,
    ) -> AnyElement {
        match project {
            Some(project) => render_project_icon(machine, project, px(16.), cx),
            None => div().size_4().flex_none().into_any_element(),
        }
    }

    /// The project a thread's row shows: its own, or for a thread in no project the one its
    /// folder is in, if any.
    pub(super) fn row_project(
        &self,
        machine: MachineId,
        thread: &Thread,
        cx: &App,
    ) -> Option<Project> {
        let store = self.store(machine, cx)?;
        let store = store.read(cx);
        let project_id = if thread.in_workspaces() {
            store.thread_project(thread.id)?
        } else {
            thread.project_id
        };
        store.project(project_id).cloned()
    }

    /// The row's project icon, a folder's for a thread outside every project, or
    /// the chat icon.
    pub(super) fn render_row_icon(
        &self,
        machine: MachineId,
        thread: &Thread,
        project: Option<&Project>,
        cx: &App,
    ) -> AnyElement {
        if thread.is_chat() {
            return render_chat_icon();
        }
        if project.is_none() && thread.in_workspaces() {
            return render_folder_icon();
        }
        self.render_project_icon(machine, project, cx)
    }

    /// t3code's thread card: the project and status on top, then the title, then the machine
    /// with the agent's icon at the bottom right. `raised` is the copy held above the list while
    /// the card is dragged, which only shows, with what letting go would do.
    pub(super) fn render_thread_card(
        &self,
        store: &Entity<ProjectStore>,
        thread: Thread,
        project: Option<Project>,
        raised: Option<Option<DropVerb>>,
        precomputed_status: Option<Option<ThreadStatus>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let hover_background = colors.ghost_element_hover;
        let selected_background = colors.ghost_element_selected;
        let panel_background = colors.panel_background;
        let machine = store.read(cx).machine();
        let thread_id = ThreadKey {
            machine,
            thread: thread.id,
        };
        let is_active = self.active_thread == Some(thread_id);
        let is_selected = raised.is_none() && self.is_card_selected(thread_id);
        // Its key, while ⌘ is held, in place of the icons at its bottom right.
        let jump_hint = raised
            .is_none()
            .then(|| self.jump_hint(thread_id))
            .flatten();
        let is_renaming = raised.is_none() && self.renaming_thread == Some(thread_id);
        // Cards pass under the pointer while one is dragged.
        let is_dragging = self.thread_drag.is_some();
        let drop_verb = raised.flatten();
        // The open thread's composer shows its text already.
        let has_unsent_text = thread.unsent_text.is_some() && !is_active;
        let thread_status =
            precomputed_status.unwrap_or_else(|| store.read(cx).thread_status(thread.id));
        let has_woken = store
            .read(cx)
            .has_thread_woken(thread.id, crate::clock::now());
        let can_snooze = store
            .read(cx)
            .can_snooze_with_status(thread.id, thread_status);
        // Its hover buttons stay while the clock's menu is open, as t3code's do.
        let is_snooze_menu_open =
            raised.is_none() && self.is_card_menu_open(CardMenuKind::Snooze, thread_id);
        let is_menu_open = is_snooze_menu_open
            || raised.is_none()
                && (self.is_row_menu_open(thread_id)
                    || self.is_card_menu_open(CardMenuKind::Subthreads, thread_id));
        // The agent's icon is its identity, so it keeps its color at rest (t3code#25251).
        let icon = thread_agent_icon(machine, &thread, Color::Default, cx);
        // A terminal thread is described by where it is now, which may not be where it
        // started: that folder's project, or the folder itself outside every project.
        let folder = store.read(cx).terminal_folder(thread.id).cloned();
        let (project, folder_name) = match &folder {
            Some(folder) => match project_at(store.read(cx).projects(), &folder.path) {
                Some(project) => (Some(project.clone()), None),
                None => (None, Some(folder_name(&folder.path))),
            },
            None => (project, None),
        };
        let is_chat = thread.is_chat();
        let machines = self.machines.read(cx);
        // With one project or Chats selected, every card would repeat it, so the project line
        // goes and the status moves next to the title.
        let shows_all_projects = machines.scope(cx) == Scope::All;
        let is_offline = machines.shows_offline(machine, cx);
        // Which machine it runs on, leading the line under the title as t3code's environment
        // does: the only place a card names it.
        let machine_icon = Icon::new(machines.machine_mark(machine, cx));
        let machine_label = machines.label(machine, cx);
        let faint_text = cx.theme().colors().text_muted.opacity(0.4);
        let time = thread
            .last_activity_at
            .map(|time| format_relative_time(time, crate::clock::now()));
        let group_name =
            SharedString::from(format!("thread-card-{}-{}", machine.slug(), thread.id.0));
        let title = SharedString::from(thread.title.clone());
        // A terminal thread is a card while an agent CLI runs in it, named after the agent
        // unless the user renamed it.
        let display_title = store
            .read(cx)
            .terminal_agent(thread.id)
            .filter(|_| !thread.has_custom_title)
            .map(SharedString::from)
            .unwrap_or_else(|| title.clone());
        let subthreads = subthread_states(store.read(cx), thread.id);
        let live_subthreads = subthreads.iter().filter(|state| state.is_live()).count();
        let started_by = thread
            .created_by
            .map(|creator| format!("Started by {}", store.read(cx).describe_creator(creator)));

        let status = match (drop_verb, thread_status) {
            (Some(verb), _) => render_drop_badge(verb, cx),
            // Below what needs the user, above a finished turn, as in t3code.
            (None, None | Some(ThreadStatus::Completed)) if has_woken => {
                render_woke_mark(thread_id, "woke-mark", store.clone())
            }
            (None, Some(status)) => render_status_pill(status).into_any_element(),
            (None, None) => Label::new(time.unwrap_or_default())
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
        };
        let store = store.clone();
        // Like t3code's Settle button: muted text that brightens under the mouse, with no fill
        // of its own over the card's hover background.
        let muted_text = cx.theme().colors().text_muted;
        let bright_text = cx.theme().colors().text;
        let button_group =
            SharedString::from(format!("archive-button-{}-{}", machine.slug(), thread.id.0));
        let archive_button = h_flex()
            .id(thread_element_id("archive-thread", thread_id))
            .debug_selector(|| format!("archive-thread-{}", thread_id.thread.0))
            .group(button_group.clone())
            .h_full()
            .px_1p5()
            .gap_1()
            .cursor_pointer()
            .text_ui_sm(cx)
            .text_color(muted_text)
            .hover(|this| this.text_color(bright_text))
            .child(
                svg()
                    .path(IconName::Archive.path())
                    .size(IconSize::XSmall.rems())
                    .flex_none()
                    .text_color(muted_text)
                    .group_hover(button_group, |this| this.text_color(bright_text)),
            )
            .child("Archive")
            .on_hover(Self::hides_details_over(thread_id, cx))
            .on_click({
                let store = store.clone();
                move |_, _, cx| {
                    cx.stop_propagation();
                    store.update(cx, |store, cx| store.archive_thread(thread_id.thread, cx));
                }
            });
        let discard_button = has_unsent_text.then(|| {
            render_discard_draft_button(thread_id, store.clone(), cx)
                .on_hover(Self::hides_details_over(thread_id, cx))
        });

        // Terminals aren't archived: a shell or an agent CLI is deleted when done with.
        let is_archivable = thread.terminal.is_none();
        // Offline, there's no server to take what they do.
        let has_hover_buttons =
            !is_renaming && !is_dragging && !is_offline && (is_archivable || has_unsent_text);
        // Before Archive, as t3code's clock: an alarm clock, as the plain one is Waiting's. A
        // thread waiting for the user isn't snoozed.
        let snooze_button = (can_snooze && has_hover_buttons).then(|| {
            let place = ButtonPlace::default();
            render_card_button(
                "snooze-thread",
                thread_id,
                IconName::AlarmClock,
                if is_snooze_menu_open {
                    bright_text
                } else {
                    muted_text
                },
                cx,
            )
            .when(!is_snooze_menu_open, |this| {
                this.tooltip(Tooltip::text("Snooze Thread"))
            })
            .relative()
            .child(place.measure())
            .on_hover(Self::hides_details_over(thread_id, cx))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_snooze_menu(thread_id, place.menu_corner(event), window, cx);
            }))
        });
        // The Woke mark is a button too, so it stays among the hover buttons.
        let woke_button = (has_woken
            && has_hover_buttons
            && thread_status.is_none_or(|status| status == ThreadStatus::Completed))
        .then(|| {
            div()
                .h_full()
                .px_1()
                .flex()
                .items_center()
                .child(render_woke_mark(thread_id, "woke-button", store.clone()))
        });
        // t3code's pin, before the status: it unpins from the hover buttons, where it moves
        // over with them. A dragged card shows its badge instead, over another section.
        let pin = (thread.is_pinned() && drop_verb.is_none()).then(|| {
            div()
                .flex_none()
                .debug_selector(|| format!("pin-mark-{}", thread_id.thread.0))
                .when(has_hover_buttons, |this| {
                    this.group_hover(group_name.clone(), |this| this.invisible())
                })
                .when(is_snooze_menu_open, |this| this.invisible())
                .child(
                    Icon::new(IconName::Pin)
                        .size(IconSize::XSmall)
                        .color(Color::Custom(muted_text.opacity(0.65))),
                )
        });
        let unpin_button = (thread.is_pinned() && has_hover_buttons).then(|| {
            render_card_button(
                "unpin-thread",
                thread_id,
                IconName::Pin,
                muted_text.opacity(0.65),
                cx,
            )
            .tooltip(Tooltip::text("Unpin Thread"))
            .on_hover(Self::hides_details_over(thread_id, cx))
            .on_click({
                let store = store.clone();
                move |_, _, cx| {
                    cx.stop_propagation();
                    store.update(cx, |store, cx| store.unpin_thread(thread_id.thread, cx));
                }
            })
        });
        // The status yields to the Archive and Discard buttons on hover.
        let status_slot = div()
            .flex_none()
            .when(has_hover_buttons, |this| {
                this.group_hover(group_name.clone(), |this| this.invisible())
            })
            .when(is_snooze_menu_open, |this| this.invisible())
            .child(status);
        // Over the title, in the card's own fill.
        let cover = panel_background.blend(if is_selected {
            selection_fill(cx)
        } else if is_active {
            selected_background
        } else {
            hover_background
        });
        let hover_buttons = has_hover_buttons.then(|| {
            // Centered on its line, like t3code's Settle button.
            h_flex()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                // Archive's word ends where the state it replaces does, its padding past it.
                .when(is_archivable, |this| this.right(rems(-0.375)))
                .when(!is_snooze_menu_open, |this| {
                    this.visible_on_hover(group_name.clone())
                })
                .child(div().w_6().h_full().bg(gpui::linear_gradient(
                    90.,
                    gpui::linear_color_stop(cover.opacity(0.), 0.),
                    gpui::linear_color_stop(cover, 1.),
                )))
                .child(
                    h_flex()
                        .h_full()
                        .bg(cover)
                        .children(woke_button)
                        .children(discard_button)
                        .children(unpin_button)
                        .children(snooze_button)
                        .when(is_archivable, |this| this.child(archive_button)),
                )
        });
        // The same badge as the draft rows, so both kinds of unsent work read the same way.
        // Discard Draft takes its place on hover.
        let draft_badge = has_unsent_text.then(|| {
            render_draft_badge(cx)
                .debug_selector(|| format!("draft-badge-{}", thread_id.thread.0))
                .when(has_hover_buttons, |this| {
                    this.group_hover(group_name.clone(), |this| this.invisible())
                })
                .when(is_snooze_menu_open, |this| this.invisible())
        });
        let title_element = if is_renaming {
            self.render_rename_input(cx)
        } else {
            let recedes = should_recede(thread_status, has_woken, is_active, is_offline);
            render_card_title(display_title, recedes, group_name.clone(), thread_id)
        };
        let (project_line, title_line) = if shows_all_projects {
            let project_line = h_flex()
                .relative()
                .h_5()
                .min_w_0()
                .gap_1p5()
                .child(match &folder_name {
                    _ if is_chat => render_chat_icon(),
                    Some(_) => render_folder_icon(),
                    None => self.render_project_icon(machine, project.as_ref(), cx),
                })
                .child(
                    h_flex().flex_1().min_w_0().children(
                        project
                            .as_ref()
                            .map(|project| {
                                self.machines.read(cx).project_label(machine, project, cx)
                            })
                            .or(folder_name.clone())
                            .or(is_chat.then(|| SharedString::from("Chat")))
                            .map(|name| {
                                Label::new(name)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate()
                            }),
                    ),
                )
                .children(pin)
                .children(draft_badge)
                .child(status_slot)
                .children(hover_buttons);
            let title_line = h_flex().mt_1().min_w_0().child(title_element);
            (Some(project_line), title_line)
        } else {
            let title_line = h_flex()
                .relative()
                .min_w_0()
                .gap_1p5()
                .child(title_element)
                .children(pin)
                .children(draft_badge)
                .child(status_slot)
                .children(hover_buttons);
            (None, title_line)
        };

        let card = v_flex()
            .id(thread_element_id("thread-card", thread_id))
            .debug_selector(|| format!("thread-card-{}", thread_id.thread.0))
            .group(group_name)
            .when(raised.is_none(), |card| {
                card.on_hover(cx.listener(move |this, hovered, window, cx| {
                    this.thread_hovered(thread_id, *hovered, window, cx)
                }))
                .on_any_mouse_down(cx.listener(|this, _, _, cx| this.hide_details(cx)))
            })
            .relative()
            .w_full()
            .when(shows_all_projects, |card| card.h(CARD_HEIGHT))
            .px_2p5()
            .py_2()
            .rounded_md()
            .when(is_active, |card| card.bg(selected_background))
            // Lit while a menu of its own is open, wherever the pointer is.
            .when(is_menu_open && !is_active, |card| card.bg(hover_background))
            // The board's tint for a selected card: the accent, faint, with a ring.
            .when(is_selected, |card| {
                let accent = Color::Accent.color(cx);
                card.bg(selection_fill(cx)).child(
                    div()
                        .debug_selector(move || format!("card-selected-{}", thread_id.thread.0))
                        .absolute()
                        .inset_0()
                        .rounded_md()
                        .border_1()
                        .border_color(accent.opacity(0.35)),
                )
            })
            .when(!is_renaming && raised.is_none(), |card| {
                card.cursor_pointer()
                    // The open card keeps its own fill, which the hover's would weaken.
                    .when(!is_dragging && !is_selected && !is_active, |card| {
                        card.hover(|card| card.bg(hover_background))
                    })
                    .on_click(self.thread_click_handler(thread_id, cx))
                    .on_drag(DraggedThread::new(thread_id), {
                        let this = cx.entity().downgrade();
                        move |dragged, _, window, cx| {
                            let pointer = window.mouse_position();
                            let rem = window.rem_size();
                            this.update(cx, |this, cx| {
                                this.start_thread_drag(dragged, pointer, None, rem, cx)
                            })
                            .ok();
                            cx.new(|_| dragged.clone())
                        }
                    })
            })
            // Readable while its machine is unreachable, but plainly not live.
            .when(is_offline, |card| card.opacity(0.5))
            .children(project_line)
            .child(title_line)
            .child(
                h_flex()
                    .mt_0p5()
                    .min_w_0()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .when(is_offline, |this| {
                                        this.debug_selector(|| {
                                            format!("thread-card-offline-{}", thread_id.thread.0)
                                        })
                                    })
                                    .flex_none()
                                    .opacity(0.7)
                                    .child(machine_icon.size(IconSize::XSmall).color(Color::Muted)),
                            )
                            .child(
                                div()
                                    .debug_selector(|| {
                                        format!("thread-card-machine-{}", thread_id.thread.0)
                                    })
                                    .min_w_0()
                                    .child(
                                        Label::new(machine_label)
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .truncate(),
                                    ),
                            ),
                    )
                    // t3code's subagents badge: a bot and how many run, in the line's muted
                    // text. The open thread's card keeps its count once they're done, as the
                    // way into its lineage in the inspector.
                    .when(
                        jump_hint.is_none()
                            && (live_subthreads > 0 || (is_active && !subthreads.is_empty())),
                        |this| {
                            let is_menu_open =
                                self.is_card_menu_open(CardMenuKind::Subthreads, thread_id);
                            let count = if live_subthreads > 0 {
                                live_subthreads
                            } else {
                                subthreads.len()
                            };
                            let tooltip = subthreads_tooltip(&subthreads).unwrap_or_default();
                            let place = ButtonPlace::default();
                            this.child(
                                h_flex()
                                    .id(thread_element_id("subagents-badge", thread_id))
                                    .debug_selector(|| {
                                        format!("subagents-badge-{}", thread_id.thread.0)
                                    })
                                    .relative()
                                    .child(place.measure())
                                    .flex_none()
                                    .gap_0p5()
                                    .cursor_pointer()
                                    .when(!is_menu_open, |this| {
                                        this.tooltip(Tooltip::text(tooltip))
                                    })
                                    .on_click(cx.listener(
                                        move |this, event: &ClickEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.open_subthreads_menu(
                                                thread_id,
                                                place.menu_corner(event),
                                                window,
                                                cx,
                                            );
                                        },
                                    ))
                                    .child(
                                        Icon::new(IconName::Bot)
                                            .size(IconSize::XSmall)
                                            .color(Color::Custom(faint_text)),
                                    )
                                    .child(
                                        Label::new(count.to_string())
                                            .size(LabelSize::XSmall)
                                            .color(Color::Muted),
                                    ),
                            )
                        },
                    )
                    .when_some(
                        started_by.filter(|_| jump_hint.is_none()),
                        |this, started_by| {
                            this.child(
                                div()
                                    .id(thread_element_id("thread-started-by", thread_id))
                                    .flex_none()
                                    .tooltip(Tooltip::text(started_by))
                                    .child(
                                        Icon::new(IconName::Sparkle)
                                            .size(IconSize::XSmall)
                                            .color(Color::Custom(faint_text)),
                                    ),
                            )
                        },
                    )
                    .child(match jump_hint {
                        Some(place) => render_jump_hint(place, cx),
                        None => div()
                            .flex_none()
                            .child(icon.size(IconSize::Small))
                            .into_any_element(),
                    }),
            );
        if raised.is_some() {
            return card.into_any_element();
        }

        // The details popover stays hidden while the thread's menu is open, and its details
        // are only gathered while the card's popover is open.
        let details_popover = (self.details_thread == Some(thread_id) && !is_dragging).then(|| {
            let details = self.thread_details(machine, &thread, project.as_ref(), cx);
            render_details_popover(details, cx)
        });
        let menu = self.card_menu(thread_id, thread.terminal.is_some(), cx);
        right_click_menu(thread_element_id("thread-menu", thread_id))
            .trigger(move |is_menu_open, _, _| {
                div()
                    .relative()
                    .child(div().py_0p5().child(card))
                    .when(!is_menu_open, |this| this.children(details_popover))
            })
            .menu(menu)
            .into_any_element()
    }

    /// t3code's draft row: a new thread with something typed and nothing sent, as its project
    /// and the first line of the text, marked Draft as a card with unsent text is.
    pub(super) fn render_draft_row(
        &self,
        store: &Entity<ProjectStore>,
        thread: Thread,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machine = store.read(cx).machine();
        let thread_id = ThreadKey {
            machine,
            thread: thread.id,
        };
        let is_active = self.active_thread == Some(thread_id);
        let project = store.read(cx).project(thread.project_id).cloned();
        let machines = self.machines.read(cx);
        let is_offline = machines.shows_offline(machine, cx);
        let machine_label = (machine != MachineId::Local).then(|| {
            render_machine_tag(
                machines.machine_mark(machine, cx),
                machines.label(machine, cx),
            )
        });
        let preview = markdown_text(thread.unsent_text.as_deref().unwrap_or_default().trim())
            .lines()
            .next()
            .unwrap_or_default()
            .to_string();
        let selected_background = cx.theme().colors().ghost_element_selected;
        let hover_background = cx.theme().colors().ghost_element_hover;
        let is_menu_open = self.is_row_menu_open(thread_id);
        let group_name =
            SharedString::from(format!("draft-row-{}-{}", machine.slug(), thread.id.0));
        let row = v_flex()
            .id(thread_element_id("draft-row", thread_id))
            .debug_selector(|| format!("draft-row-{}", thread_id.thread.0))
            .group(group_name.clone())
            .w_full()
            .h(CARD_HEIGHT)
            .px_2p5()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .map(|row| {
                if is_active {
                    row.bg(selected_background)
                } else {
                    row.when(is_menu_open, |row| row.bg(hover_background))
                        .hover(|row| row.bg(hover_background))
                }
            })
            .when(is_offline, |row| row.opacity(0.5))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SidebarEvent::OpenThread(thread_id))))
            .child(
                h_flex()
                    .h_5()
                    .min_w_0()
                    .gap_1p5()
                    .child(self.render_project_icon(machine, project.as_ref(), cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .children(project.as_ref().map(|project| {
                                Label::new(
                                    self.machines.read(cx).project_label(machine, project, cx),
                                )
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate()
                            }))
                            .children(machine_label),
                    )
                    // Discard Draft takes the badge's place on hover, as on a card.
                    .child(
                        h_flex()
                            .relative()
                            .h_full()
                            .flex_none()
                            .child(
                                render_draft_badge(cx)
                                    .debug_selector(|| {
                                        format!("draft-badge-{}", thread_id.thread.0)
                                    })
                                    .when(!is_offline, |this| {
                                        this.group_hover(group_name.clone(), |this| {
                                            this.invisible()
                                        })
                                    }),
                            )
                            .when(!is_offline, |this| {
                                this.child(
                                    h_flex()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .right_0()
                                        .visible_on_hover(group_name)
                                        .child(render_discard_draft_button(
                                            thread_id,
                                            store.clone(),
                                            cx,
                                        )),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .mt_0p5()
                    .min_w_0()
                    .child(Label::new(preview).weight(FontWeight::MEDIUM).truncate()),
            );
        right_click_menu(thread_element_id("draft-menu", thread_id))
            .trigger(move |_, _, _| div().py_0p5().child(row))
            .menu(self.draft_menu(thread_id, cx))
            .into_any_element()
    }
}

/// A worktree's or pasture's icon before the card's branch, or the worktree icon when the
/// project's own folder is a linked worktree.
pub(super) fn render_checkout_marker(
    thread_id: ThreadKey,
    checkout: &ThreadCheckout,
    color: Hsla,
) -> Option<AnyElement> {
    let (icon, tooltip) = match (&checkout.workspace, &checkout.head) {
        (Some(workspace), _) => (
            workspace_icon(workspace.kind),
            describe_folder(workspace.kind, &checkout.folder),
        ),
        (
            None,
            Some(GitHead {
                worktree: Some(worktree),
                ..
            }),
        ) => (
            IconName::GitWorktree,
            describe_folder(WorkspaceKind::Worktree, worktree),
        ),
        _ => return None,
    };
    Some(
        div()
            .id(thread_element_id("thread-checkout", thread_id))
            .flex_none()
            .tooltip(Tooltip::text(tooltip))
            .child(
                Icon::new(icon)
                    .size(IconSize::XSmall)
                    .color(Color::Custom(color)),
            )
            .into_any_element(),
    )
}

/// The gray "Draft" badge on unsent work, picked in `design/draft-cards/` over t3code's
/// yellow pen, which read like Pending Approval.
fn render_draft_badge(cx: &App) -> Div {
    h_flex()
        .flex_none()
        .h_4()
        .px(px(5.))
        .rounded(px(4.))
        .bg(cx.theme().colors().text_muted.opacity(0.12))
        .child(
            Label::new("Draft")
                .size(LabelSize::XSmall)
                .weight(FontWeight::MEDIUM)
                .color(Color::Muted),
        )
}

/// t3code's Woke mark: an alarm clock and "Woke" in the warning color, until the thread is
/// opened. It's a button too, which ends the mark.
fn render_woke_mark(
    thread_id: ThreadKey,
    prefix: &'static str,
    store: Entity<ProjectStore>,
) -> AnyElement {
    let color = Color::Warning;
    h_flex()
        .id(thread_element_id(prefix, thread_id))
        .debug_selector(move || format!("{prefix}-{}", thread_id.thread.0))
        .flex_none()
        .gap_1()
        .cursor_pointer()
        .tooltip(Tooltip::text("Dismiss Woke Notification"))
        .child(
            Icon::new(IconName::AlarmClock)
                .size(IconSize::Small)
                .color(color),
        )
        .child(
            Label::new("Woke")
                .size(LabelSize::Small)
                .weight(FontWeight::MEDIUM)
                .color(color),
        )
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            store.update(cx, |store, cx| store.wake_thread(thread_id.thread, cx));
        })
        .into_any_element()
}

/// The fill of a selected card.
fn selection_fill(cx: &App) -> Hsla {
    Color::Accent.color(cx).opacity(0.16)
}

/// An icon among a card's hover buttons, as tall as its line, which brightens under the mouse.
fn render_card_button(
    name: &'static str,
    thread_id: ThreadKey,
    icon: IconName,
    color: Hsla,
    cx: &App,
) -> Stateful<Div> {
    let bright_text = cx.theme().colors().text;
    let group_name = SharedString::from(format!(
        "{name}-button-{}-{}",
        thread_id.machine.slug(),
        thread_id.thread.0
    ));
    h_flex()
        .id(thread_element_id(name, thread_id))
        .debug_selector(move || format!("{name}-{}", thread_id.thread.0))
        .group(group_name.clone())
        .h_full()
        .px_1()
        .cursor_pointer()
        .child(
            svg()
                .path(icon.path())
                .size(IconSize::XSmall.rems())
                .flex_none()
                .text_color(color)
                .group_hover(group_name, |this| this.text_color(bright_text)),
        )
}

/// t3code's Discard Draft button: a muted × that brightens under the mouse. Clearing the
/// text is all it takes; the server removes a draft left with none.
fn render_discard_draft_button(
    thread_id: ThreadKey,
    store: Entity<ProjectStore>,
    cx: &App,
) -> Stateful<Div> {
    let muted_text = cx.theme().colors().text_muted;
    render_card_button("discard-draft", thread_id, IconName::Close, muted_text, cx)
        .tooltip(Tooltip::text("Discard Draft"))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            store
                .read(cx)
                .set_unsent_text(thread_id.thread, None, Vec::new(), cx);
        })
}

/// Which machine a thread is on, after its project's name, when it isn't this Mac.
fn render_machine_tag(icon: IconName, label: SharedString) -> AnyElement {
    h_flex()
        .flex_none()
        .gap_0p5()
        .child(Icon::new(icon).size(IconSize::XSmall).color(Color::Muted))
        .child(
            Label::new(label)
                .size(LabelSize::XSmall)
                .color(Color::Muted)
                .truncate(),
        )
        .into_any_element()
}
