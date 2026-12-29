//! The search box at the top of the sidebar and its results, which take the place of the
//! thread list while there's a query (t3code's sidebar search). Focused and empty, it shows
//! the recent searches there instead (`recent_searches.rs`).

use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, App, Context, Focusable as _, ScrollStrategy, Window, uniform_list};
use projects::Thread;
use ui::{Tooltip, WithScrollbar as _, prelude::*, right_click_menu, utils::has_touch_sizes};

use super::details::render_details_popover;
use super::parts::format_relative_time;
use super::search_field::{render_new_thread_button, render_search_field, search_toolbar};
use super::{SEARCH_KEY_CONTEXT, Sidebar, SidebarEvent, thread_element_id};
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::status_marks::render_status_icon;
use search_folding::{SearchText as _, fold_search_text};

impl Sidebar {
    pub(super) fn search_query(&self, cx: &App) -> String {
        fold_search_text(self.search.read(cx).text().trim())
    }

    /// t3code's search results: every matching thread, active, then shells, then Workspaces
    /// threads, then archived, in one list.
    pub(super) fn search_results(&self, cx: &App) -> Rc<Vec<(MachineId, Thread)>> {
        let query = self.search_query(cx);
        if let Some((revision, cached_query, results)) = &*self.search_results_cache.borrow()
            && *revision == self.threads_data_revision
            && *cached_query == query
        {
            return results.clone();
        }
        // A result being renamed stays, whatever its title is by now: its field is in the row.
        let renaming = self.renaming_thread;
        let is_renaming = |machine: MachineId, thread: &Thread| {
            renaming.is_some_and(|key| key.machine == machine && key.thread == thread.id)
        };
        let machines = self.machines.read(cx);
        let results: Rc<Vec<(MachineId, Thread)>> = Rc::new(
            machines
                .active_threads(cx)
                .into_iter()
                .chain(machines.shell_threads(cx))
                .chain(machines.workspaces_threads(cx))
                .chain(machines.archived_threads(cx))
                .filter(|(machine, thread)| {
                    matches_query(thread, &query) || is_renaming(*machine, thread)
                })
                .collect(),
        );
        *self.search_results_cache.borrow_mut() =
            Some((self.threads_data_revision, query, results.clone()));
        results
    }

    fn move_search_highlight(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.search_query(cx).is_empty() {
            self.move_recent_highlight(forward, cx);
            return;
        }
        let count = self.search_results(cx).len();
        if count == 0 {
            return;
        }
        self.search_index = if forward {
            (self.search_index + 1) % count
        } else {
            self.search_index.checked_sub(1).unwrap_or(count - 1)
        };
        self.search_scroll
            .scroll_to_item(self.search_index, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Opening a result ends the search, as in t3code, and remembers it.
    pub(super) fn open_search_result(&mut self, thread_id: ThreadKey, cx: &mut Context<Self>) {
        // A phone's list is a page Back returns to, with its results still there.
        if has_touch_sizes(cx) {
            self.remember_search(cx);
        } else {
            self.clear_search(cx);
        }
        cx.emit(SidebarEvent::OpenThread(thread_id));
    }

    /// Enter in the search field, here or on the phone: the highlighted result opens, or with
    /// nothing typed the recent search picked is filled in.
    pub(super) fn confirm_search(&mut self, cx: &mut Context<Self>) {
        if self.search_query(cx).is_empty() {
            self.pick_highlighted_recent_search(cx);
            return;
        }
        let result = self
            .search_results(cx)
            .get(self.search_index)
            .map(|(machine, thread)| ThreadKey {
                machine: *machine,
                thread: thread.id,
            });
        match result {
            Some(thread) => self.open_search_result(thread, cx),
            // t3code keeps a search that found nothing once Enter is pressed on it.
            None => self.remember_search(cx),
        }
    }

    /// Escape clears the search, or leaves the field when it's empty.
    pub(super) fn cancel_search(&mut self, cx: &mut Context<Self>) {
        if self.search_query(cx).is_empty() {
            cx.emit(SidebarEvent::FocusMain);
        } else {
            self.clear_search(cx);
        }
    }

    /// Whether a phone's list is given over to its search: it's typed in, or shows results.
    pub(crate) fn is_searching_on_phone(&self, window: &Window, cx: &App) -> bool {
        self.search.focus_handle(cx).is_focused(window) || !self.search_query(cx).is_empty()
    }

    /// Back from a phone's search to its list.
    pub(crate) fn leave_phone_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_search(cx);
        window.dismiss_virtual_keyboard();
        cx.emit(SidebarEvent::FocusMain);
        cx.notify();
    }

    pub(super) fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.remember_search(cx);
        self.search.update(cx, |search, cx| search.set_text("", cx));
    }

    pub(super) fn render_header(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_query = !self.search_query(cx).is_empty();
        let field = render_search_field("sidebar-search-field", &self.search, window, cx);
        search_toolbar(cx)
            .debug_selector(|| "sidebar-search".into())
            .key_context(SEARCH_KEY_CONTEXT)
            .on_action(
                cx.listener(|this, _: &menu::SelectNext, _, cx| {
                    this.move_search_highlight(true, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| {
                this.move_search_highlight(false, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.confirm_search(cx)))
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.cancel_search(cx)))
            .child(field)
            .when(has_query, |this| {
                this.child(
                    IconButton::new("clear-search", IconName::Close)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text("Clear Search"))
                        .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx))),
                )
            })
            .child(render_new_thread_button(cx))
    }

    /// t3code's search result row: the project's icon, the title, how the thread
    /// stands and the time, highlighted
    /// under the keyboard or mouse.
    fn render_search_result(
        &self,
        index: usize,
        machine: MachineId,
        thread: Thread,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let selected_background = colors.ghost_element_selected;
        let hover_background = colors.ghost_element_hover;
        let thread_id = ThreadKey {
            machine,
            thread: thread.id,
        };
        let project = self.row_project(machine, &thread, cx);
        let icon = self.render_row_icon(machine, &thread, project.as_ref(), cx);
        let details = (self.details_thread == Some(thread_id))
            .then(|| self.thread_details(machine, &thread, project.as_ref(), cx));
        // Only the row under the keyboard or mouse, as t3code's: the open thread marked too
        // read as a second highlight.
        let is_highlighted = index == self.search_index;
        let time = thread
            .last_activity_at
            .map(|time| format_relative_time(time, crate::clock::now()));
        let list = if thread.archived_at.is_some() {
            Some("Archived")
        } else if thread.in_workspaces_section() {
            Some("Workspaces")
        } else {
            None
        };
        // The card's icon, or for a terminal with something running, its row's.
        let status = self.store(machine, cx).and_then(|store| {
            let store = store.read(cx);
            // An agent CLI's own status says whether it works; only its being open is a command.
            let runs_command = store.terminal_agent(thread.id).is_none()
                && store.terminal_command(thread.id).is_some();
            store
                .thread_status(thread.id)
                .or(runs_command.then_some(ThreadStatus::Working))
        });
        let is_renaming = self.renaming_thread == Some(thread_id);
        let is_menu_open = self.is_row_menu_open(thread_id);
        let menu = self.thread_menu(thread_id, thread.terminal.is_some(), cx);
        let row =
            div()
                .relative()
                .w_full()
                .child(
                    h_flex()
                        .id(thread_element_id("search-result", thread_id))
                        .debug_selector(|| format!("search-result-{}", thread_id.thread.0))
                        .min_h(px(36.))
                        .px_2p5()
                        .py_1()
                        .gap_2p5()
                        .rounded_md()
                        .cursor_pointer()
                        .when(is_highlighted, |row| row.bg(selected_background))
                        .when(!is_highlighted, |row| {
                            row.when(is_menu_open, |row| row.bg(hover_background))
                                .hover(|row| row.bg(hover_background))
                        })
                        .child(icon)
                        .child(if is_renaming {
                            self.render_rename_input(cx)
                        } else {
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    Label::new(thread.title)
                                        .truncate()
                                        .when(!is_highlighted, |label| label.color(Color::Muted)),
                                )
                                .into_any_element()
                        })
                        .children(list.map(|list| {
                            div()
                                .debug_selector(|| {
                                    format!("search-list-{list}-{}", thread_id.thread.0)
                                })
                                .child(
                                    Label::new(list)
                                        .size(LabelSize::Small)
                                        .color(Color::Placeholder),
                                )
                        }))
                        .children(status.map(|status| {
                            div()
                                .id(thread_element_id("search-status", thread_id))
                                .debug_selector(|| format!("search-status-{}", thread_id.thread.0))
                                .flex_none()
                                .tooltip(Tooltip::text(status.label()))
                                .child(render_status_icon(status))
                        }))
                        .children(time.map(|time| {
                            Label::new(time).size(LabelSize::Small).color(Color::Muted)
                        }))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            if this.search_index != index {
                                this.search_index = index;
                                cx.notify();
                            }
                        }))
                        .on_hover(cx.listener(move |this, hovered, window, cx| {
                            this.thread_hovered(thread_id, *hovered, window, cx)
                        }))
                        .on_any_mouse_down(cx.listener(|this, _, _, cx| this.hide_details(cx)))
                        .when(!is_renaming, |row| {
                            row.on_click(cx.listener(move |this, _, _, cx| {
                                this.open_search_result(thread_id, cx)
                            }))
                        }),
                )
                .when_some(details, |row, details| {
                    row.child(render_details_popover(details, cx))
                });
        right_click_menu(thread_element_id("search-result-menu", thread_id))
            .trigger(move |_, _, _| row)
            .menu(menu)
            .into_any_element()
    }

    pub(super) fn render_search_results(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let results = self.search_results(cx);
        let rows = if results.is_empty() {
            div()
                .size_full()
                .child(
                    h_flex().justify_center().py_6().child(
                        Label::new(crate::controls::NO_MATCHES)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
                .into_any_element()
        } else {
            let render_rows = cx.processor({
                let results = results.clone();
                move |this, range: Range<usize>, _, cx| {
                    range
                        .filter_map(|index| {
                            let (machine, thread) = results.get(index)?.clone();
                            // A row is laid out as its own root, so without the list's width
                            // it grows to its title's and the title is never cut.
                            Some(
                                v_flex()
                                    .w_full()
                                    .child(this.render_search_result(index, machine, thread, cx))
                                    .child(div().h_px())
                                    .into_any_element(),
                            )
                        })
                        .collect::<Vec<_>>()
                }
            });
            uniform_list("sidebar-search-results", results.len(), render_rows)
                .size_full()
                .px_1()
                .pt_1()
                .pb_2()
                .track_scroll(&self.search_scroll)
                .into_any_element()
        };
        div()
            .id("sidebar-search-results-scroll")
            .flex_1()
            .min_h_0()
            .child(rows)
            .vertical_scrollbar_for(&self.search_scroll, window, cx)
            .into_any_element()
    }
}

fn matches_query(thread: &Thread, query: &str) -> bool {
    query.is_empty() || thread.title.search_contains(query)
}
