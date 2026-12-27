//! The shelves of one-line rows under the cards (Snoozed, Shells, Workspaces and Archived):
//! their headers, t3code's slim row, and the pages of Show more.

use gpui::{AnyElement, App, Context, Entity, FontWeight, Hsla};
use projects::Thread;
use ui::{Tooltip, prelude::*, right_click_menu};

use super::details::render_details_popover;
use super::drag::DropVerb;
use super::held_thread::{DraggedThread, SidebarLine, render_drop_badge};
use super::parts::{
    folder_branch_label, format_relative_time, is_listed_in_sidebar, render_folder_icon,
};
use super::thread_card::render_checkout_marker;
use super::{
    ARCHIVED_PAGE_COUNT, ARCHIVED_ROW_HEIGHT, Shelf, Sidebar, ThreadCheckout, thread_element_id,
};
use crate::machines::{ThreadKey, project_at};
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::snooze;
use crate::status_marks::render_status_icon;

impl Sidebar {
    /// t3code's shelf header (`CollapsibleSectionHeader` with `SidebarSectionHeader`'s
    /// count): the label, its count and a chevron, the same open or closed (t3code#25251).
    /// The rule stays out of the way of the count, so it doesn't read as a leader.
    pub(super) fn render_shelf_header(
        id: &'static str,
        label: &'static str,
        count: usize,
        is_expanded: bool,
        tone: HeaderTone,
        on_toggle: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (color, _) = tone.colors(cx);
        // Virtual list items aren't stretched by a parent v_flex, so wrap the
        // horizontal row in a full-width block div; otherwise Working/Snoozed/
        // Shells/Workspaces shrink to their label + count width.
        div()
            .w_full()
            .child(
                h_flex()
                    .id(id)
                    .debug_selector(|| id.into())
                    .h_8()
                    .mx_0p5()
                    .px_2()
                    .gap_2()
                    .cursor_pointer()
                    .child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .weight(FontWeight::MEDIUM)
                            .color(color)
                            .truncate(),
                    )
                    .child(div().flex_1().min_w_2())
                    .child(
                        div()
                            .debug_selector(move || format!("{id}-count-{count}"))
                            .child(
                                Label::new(count.to_string())
                                    .size(LabelSize::Small)
                                    .color(color),
                            ),
                    )
                    .child(
                        Icon::new(if is_expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(IconSize::XSmall)
                        .color(color),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| on_toggle(this, cx))),
            )
            .into_any_element()
    }

    /// t3code's slim row for parked threads: the project's icon, dimmed until hovered, and for
    /// an archived thread a way back on hover. A shell's row adds where it works, and shows
    /// what runs in it in place of its last activity. A Workspaces thread's is one line, like
    /// an archived one's, with the icon of the project its folder is in. `raised` is an
    /// archived row's copy held above the list while it's dragged, as a card's.
    pub(super) fn render_slim_row(
        &self,
        store: &Entity<ProjectStore>,
        thread: Thread,
        shelf: Shelf,
        raised: Option<Option<DropVerb>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_archived = shelf == Shelf::Archived;
        let is_snoozed = shelf == Shelf::Snoozed;
        let is_shell = shelf == Shelf::Shells;
        let colors = cx.theme().colors();
        let hover_background = colors.ghost_element_hover;
        let selected_background = colors.ghost_element_selected;
        let machine = store.read(cx).machine();
        let thread_id = ThreadKey {
            machine,
            thread: thread.id,
        };
        let is_active = self.active_thread == Some(thread_id);
        let is_renaming = raised.is_none() && self.renaming_thread == Some(thread_id);
        let is_dragging = self.thread_drag.is_some();
        let drop_verb = raised.flatten();
        let is_offline = self.machines.read(cx).shows_offline(machine, cx);
        let project = self.row_project(machine, &thread, cx);
        // Where a shell is now, once its server has said.
        let folder = is_shell
            .then(|| store.read(cx).terminal_folder(thread.id).cloned())
            .flatten();
        let project_icon = match &folder {
            // The project the shell is in, or a plain folder outside every project.
            Some(folder) => match project_at(store.read(cx).projects(), &folder.path) {
                Some(project) => self.render_project_icon(machine, Some(project), cx),
                None => render_folder_icon(),
            },
            None => self.render_row_icon(machine, &thread, project.as_ref(), cx),
        };
        let now = crate::clock::now();
        // A snoozed row says when it comes back rather than when it was last active.
        let time = if is_snoozed {
            thread
                .snoozed_until
                .map(|until| snooze::time_left(until, now))
        } else if is_archived {
            thread
                .archived_at
                .map(|time| format_relative_time(time, now))
        } else {
            thread
                .last_activity_at
                .or(thread.created_at)
                .map(|time| format_relative_time(time, now))
        };
        let has_hover_action = is_archived || is_snoozed;
        let prefix = match shelf {
            Shelf::Snoozed => "snoozed",
            Shelf::Shells => "shell",
            Shelf::Workspaces => "workspaces",
            Shelf::Archived => "archived",
        };
        let machine_icon = Icon::new(self.machines.read(cx).machine_icon(machine, cx));
        let running = is_shell
            .then(|| {
                store
                    .read(cx)
                    .terminal_command(thread.id)
                    .map(SharedString::from)
            })
            .flatten();
        let faint_text = colors.text_muted.opacity(0.4);
        let checkout = is_shell
            .then(|| self.thread_checkout(machine, &thread, cx))
            .flatten();
        // The branch where the shell is, and the worktree or pasture marker while it's in its
        // own. Before its server says where it is, the checkout it started in.
        let (branch, checkout) = match &folder {
            Some(folder) => (
                folder_branch_label(folder, Some(&thread.title)),
                checkout.filter(|checkout| folder.path.starts_with(&checkout.folder)),
            ),
            None => (checkout.as_ref().and_then(ThreadCheckout::branch), checkout),
        };
        let detail_line =
            is_shell.then(|| {
                // Under the title, past the icon and the gap.
                h_flex()
                    .pl(px(26.))
                    .min_w_0()
                    .gap_1()
                    .children(checkout.as_ref().and_then(|checkout| {
                        render_checkout_marker(thread_id, checkout, faint_text)
                    }))
                    .children(branch.map(|branch| {
                        Label::new(branch)
                            .size(LabelSize::Small)
                            .color(Color::Custom(faint_text))
                            .truncate_middle()
                    }))
                    .child(div().flex_1())
                    .children(running.clone().map(|command| {
                        div().flex_none().max_w(px(100.)).child(
                            Label::new(command)
                                .size(LabelSize::Small)
                                .color(Color::Custom(faint_text))
                                .truncate(),
                        )
                    }))
                    .child(
                        div()
                            .flex_none()
                            .opacity(0.6)
                            .child(machine_icon.size(IconSize::Small).color(Color::Muted)),
                    )
            });
        let group_name =
            SharedString::from(format!("{prefix}-row-{}-{}", machine.slug(), thread.id.0));
        let title = SharedString::from(thread.title.clone());
        let store = store.clone();

        let time_color = if is_snoozed {
            Color::Accent
        } else {
            Color::Muted
        };
        // An archived row's way back, or a snoozed one's Wake Now, in place of its time.
        let hover_action = (has_hover_action && !is_renaming && !is_dragging).then(|| {
            let (name, icon, tooltip) = if is_snoozed {
                ("wake-thread", IconName::AlarmClockOff, "Wake Now")
            } else {
                ("unarchive-thread", IconName::Undo, "Unarchive Thread")
            };
            div()
                .absolute()
                .right_1()
                .debug_selector(move || format!("{name}-{}", thread_id.thread.0))
                .visible_on_hover(group_name.clone())
                .child(
                    IconButton::new(thread_element_id(name, thread_id), icon)
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text(tooltip))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            store.update(cx, |store, cx| {
                                if is_snoozed {
                                    store.wake_thread(thread_id.thread, cx)
                                } else {
                                    store.unarchive_thread(thread_id.thread, cx)
                                }
                            });
                        }),
                )
        });

        let main_line = h_flex()
            .relative()
            .when(!is_shell, |line| line.h_full())
            .when(is_shell, |line| line.h_6())
            .gap_2p5()
            // The project's icon is its identity, so it keeps its colors at rest
            // (t3code#25251).
            .child(div().flex_none().child(project_icon))
            .child(if is_renaming {
                self.render_rename_input(cx)
            } else {
                // t3code's slim title: secondary until hovered, full text while open.
                let title_color = if is_active {
                    colors.text
                } else {
                    colors.text_muted
                };
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_ui(cx)
                    .text_color(title_color)
                    .group_hover(group_name.clone(), |this| this.text_color(colors.text))
                    .child(title.clone())
                    .into_any_element()
            })
            // The icon and color of a thread at work; only the word is a shell's own.
            .when(running.is_some() && !is_renaming, |row| {
                row.child(
                    h_flex()
                        .flex_none()
                        .gap_1()
                        .child(render_status_icon(ThreadStatus::Working))
                        .child(
                            Label::new("Running")
                                .size(LabelSize::Small)
                                .weight(FontWeight::MEDIUM)
                                .color(ThreadStatus::Working.color()),
                        ),
                )
            })
            .when_some(
                time.filter(|_| !is_renaming && running.is_none() && drop_verb.is_none()),
                |row, time| {
                    row.child(
                        div()
                            .flex_none()
                            .when(has_hover_action && !is_dragging, |this| {
                                this.group_hover(group_name.clone(), |this| this.invisible())
                            })
                            .child(
                                h_flex()
                                    .gap_1()
                                    // t3code's alarm clock tells a wake time from an age.
                                    .when(is_snoozed, |this| {
                                        this.debug_selector(|| {
                                            format!("wake-time-{}", thread_id.thread.0)
                                        })
                                        .child(
                                            Icon::new(IconName::AlarmClock)
                                                .size(IconSize::XSmall)
                                                .color(time_color),
                                        )
                                    })
                                    .child(
                                        Label::new(time).size(LabelSize::Small).color(time_color),
                                    ),
                            ),
                    )
                },
            )
            .children(drop_verb.map(|verb| render_drop_badge(verb, cx)))
            .children(hover_action);
        let row = v_flex()
            .id(thread_element_id(&format!("{prefix}-thread"), thread_id))
            .debug_selector(|| format!("{prefix}-row-{}", thread_id.thread.0))
            .group(group_name)
            .when(raised.is_none(), |row| {
                row.on_hover(cx.listener(move |this, hovered, _, cx| {
                    this.thread_hovered(thread_id, *hovered, cx)
                }))
                .on_any_mouse_down(cx.listener(|this, _, _, cx| this.hide_details(cx)))
            })
            .relative()
            .when(!is_shell, |row| row.h(ARCHIVED_ROW_HEIGHT))
            .when(is_shell, |row| row.py_1p5())
            .w_full()
            .px_2p5()
            .rounded_md()
            .when(is_active, |row| row.bg(selected_background))
            .when(!is_renaming && raised.is_none(), |row| {
                row.cursor_pointer()
                    .when(!is_dragging, |row| {
                        row.hover(|row| row.bg(hover_background))
                    })
                    .on_click(self.thread_click_handler(thread_id, title.clone(), cx))
            })
            // An archived thread comes back by dragging it up among the cards.
            .when(
                is_archived && !is_renaming && raised.is_none() && thread.can_arrange(),
                |row| {
                    row.on_drag(DraggedThread::new(SidebarLine::Thread(thread_id)), {
                        let this = cx.entity().downgrade();
                        move |dragged, grab: gpui::Point<Pixels>, window, cx| {
                            let pointer = window.mouse_position();
                            let rem = window.rem_size();
                            this.update(cx, |this, cx| {
                                this.start_thread_drag(dragged, pointer, Some(grab.y), rem, cx)
                            })
                            .ok();
                            cx.new(|_| dragged.clone())
                        }
                    })
                },
            )
            .when(is_offline, |row| row.opacity(0.5))
            .child(main_line)
            .children(detail_line);
        if raised.is_some() {
            return row.into_any_element();
        }

        // The details popover stays hidden while the thread's menu is open, and its details
        // are only gathered while the row's popover is open.
        let details_popover = (self.details_thread == Some(thread_id) && !is_dragging).then(|| {
            let details = self.thread_details(machine, &thread, project.as_ref(), cx);
            render_details_popover(details, cx)
        });
        let menu = self.thread_menu(thread_id, is_archived, is_shell, cx);
        right_click_menu(thread_element_id(
            &format!("{prefix}-thread-menu"),
            thread_id,
        ))
        .trigger(move |is_menu_open, _, _| {
            div()
                .relative()
                .child(row)
                .when(!is_menu_open, |this| this.children(details_popover))
        })
        .menu(menu)
        .into_any_element()
    }

    /// t3code's Snoozed shelf entries: the snoozed threads in the list, the soonest to wake
    /// first. Returns the total count and the rows currently shown (all while expanded, or
    /// only the active thread while folded).
    pub(super) fn snoozed_shelf_entries(
        &self,
        cx: &App,
    ) -> (usize, Vec<(Entity<ProjectStore>, Thread)>) {
        let mut snoozed = self.machines.read(cx).snoozed_threads(cx);
        snoozed.retain(|(_, thread)| is_listed_in_sidebar(thread));
        let count = snoozed.len();
        if count == 0 {
            return (0, Vec::new());
        }
        let mut shown = Vec::new();
        for (machine, thread) in snoozed {
            let is_active = self.active_thread
                == Some(ThreadKey {
                    machine,
                    thread: thread.id,
                });
            if (self.snoozed_expanded || is_active)
                && let Some(store) = self.store(machine, cx)
            {
                shown.push((store, thread));
            }
        }
        (count, shown)
    }

    pub(super) fn render_show_more_archived(
        &self,
        hidden_count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.render_show_more(
            "show-more-archived",
            hidden_count,
            |this| this.archived_shown += ARCHIVED_PAGE_COUNT,
            cx,
        )
    }

    fn render_show_more(
        &self,
        id: &'static str,
        hidden_count: usize,
        show_more: impl Fn(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .debug_selector(move || id.into())
            .h(ARCHIVED_ROW_HEIGHT)
            .px_2p5()
            .gap_2p5()
            .rounded_md()
            .cursor_pointer()
            .hover(|row| row.bg(cx.theme().colors().ghost_element_hover))
            .child(
                Icon::new(IconName::Plus)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                Label::new(format!(
                    "Show {} more",
                    hidden_count.min(ARCHIVED_PAGE_COUNT)
                ))
                .color(Color::Muted),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                show_more(this);
                cx.notify();
            }))
            .into_any_element()
    }
}

/// How a shelf header or a drag label reads: muted, at full strength while a thread is
/// dragged, or in the accent where it would land (t3code's header tones).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum HeaderTone {
    Muted,
    Emphasized,
    Accent,
}

impl HeaderTone {
    /// The label's color and the rule's.
    pub(super) fn colors(self, cx: &App) -> (Color, Hsla) {
        let colors = cx.theme().colors();
        match self {
            Self::Muted => (Color::Muted, colors.border),
            Self::Emphasized => (
                Color::Custom(colors.text.opacity(0.8)),
                colors.text.opacity(0.25),
            ),
            Self::Accent => (Color::Accent, Color::Accent.color(cx).opacity(0.5)),
        }
    }
}
