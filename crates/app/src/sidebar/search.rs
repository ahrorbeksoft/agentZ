//! The search box at the top of the sidebar and its results, which take the place of the
//! thread list while there's a query (t3code's sidebar search). Focused and empty, it shows
//! the recent searches there instead (`recent_searches.rs`).

use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, App, Context, Focusable as _, ScrollStrategy, Window, uniform_list};
use projects::Thread;
use ui::{Tooltip, WithScrollbar as _, prelude::*};

use super::details::render_details_popover;
use super::parts::format_relative_time;
use super::{SEARCH_KEY_CONTEXT, Sidebar, SidebarEvent, thread_element_id};
use crate::NewThread;
use crate::agent_view::TOOLBAR_HEIGHT;
use crate::machines::{MachineId, ThreadKey};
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
        let machines = self.machines.read(cx);
        let results: Rc<Vec<(MachineId, Thread)>> = Rc::new(
            machines
                .active_threads(cx)
                .into_iter()
                .chain(machines.shell_threads(cx))
                .chain(machines.workspaces_threads(cx))
                .chain(machines.archived_threads(cx))
                .filter(|(_, thread)| matches_query(thread, &query))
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
        self.remember_search(cx);
        self.search.update(cx, |search, cx| search.set_text("", cx));
        cx.emit(SidebarEvent::OpenThread(thread_id));
    }

    pub(super) fn render_header(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_query = !self.search_query(cx).is_empty();
        let is_focused = self.search.focus_handle(cx).is_focused(window);
        let colors = cx.theme().colors();
        let border = colors.border;
        // t3code's search field: the row's hover fill, and while it has the keyboard its
        // focus ring (`focus-within:ring-1 ring-inset ring-ring/70`, t3code#25251). The
        // border is always there, so focus doesn't move the field.
        let field_background = colors.ghost_element_hover;
        let ring = if is_focused {
            colors.border_focused.opacity(0.7)
        } else {
            gpui::transparent_black()
        };
        let field = h_flex()
            .id("sidebar-search-field")
            .debug_selector(move || {
                if is_focused {
                    "sidebar-search-ring".into()
                } else {
                    "sidebar-search-field".into()
                }
            })
            .flex_1()
            .min_w_0()
            .h_7()
            .px_1p5()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(ring)
            .when(is_focused, |this| this.bg(field_background))
            .hover(|this| this.bg(field_background))
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(div().flex_1().min_w_0().child(self.search.clone()));
        let new_title = if self.machines.read(cx).scope(cx) == crate::machines::Scope::Chats {
            "New Chat"
        } else {
            "New Thread"
        };
        h_flex()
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
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| {
                if this.search_query(cx).is_empty() {
                    this.pick_highlighted_recent_search(cx);
                    return;
                }
                let result =
                    this.search_results(cx)
                        .get(this.search_index)
                        .map(|(machine, thread)| ThreadKey {
                            machine: *machine,
                            thread: thread.id,
                        });
                match result {
                    Some(thread) => this.open_search_result(thread, cx),
                    // t3code keeps a search that found nothing once Enter is pressed on it.
                    None => this.remember_search(cx),
                }
            }))
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| {
                // Empty, Escape leaves the field, as the Workspaces search's does.
                if this.search_query(cx).is_empty() {
                    cx.emit(SidebarEvent::FocusMain);
                } else {
                    this.remember_search(cx);
                    this.search.update(cx, |search, cx| search.set_text("", cx));
                }
            }))
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            // The field's own padding and border keep the glass where it was.
            .pl(px(5.))
            .pr_2()
            .gap_1()
            .border_b_1()
            .border_color(border)
            .child(field)
            .when(has_query, |this| {
                this.child(
                    IconButton::new("clear-search", IconName::Close)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text("Clear Search"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.remember_search(cx);
                            this.search.update(cx, |search, cx| search.set_text("", cx));
                        })),
                )
            })
            .child(
                IconButton::new("sidebar-new-thread", IconName::Plus)
                    .icon_size(IconSize::Small)
                    .tooltip(move |_, cx| Tooltip::for_action(new_title, &NewThread, cx))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(NewThread), cx)),
            )
    }

    /// t3code's search result row: the project's icon, the title, and the time, highlighted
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
        } else if thread.in_workspaces() {
            Some("Workspaces")
        } else {
            None
        };
        let faint_text = colors.text_muted.opacity(0.4);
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
                        row.hover(|row| row.bg(hover_background))
                    })
                    .child(icon)
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(thread.title)
                                .truncate()
                                .when(!is_highlighted, |label| label.color(Color::Muted)),
                        ),
                    )
                    .children(list.map(|list| {
                        div()
                            .debug_selector(|| format!("search-list-{list}-{}", thread_id.thread.0))
                            .child(
                                Label::new(list)
                                    .size(LabelSize::Small)
                                    .color(Color::Custom(faint_text)),
                            )
                    }))
                    .children(
                        time.map(|time| {
                            Label::new(time).size(LabelSize::Small).color(Color::Muted)
                        }),
                    )
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.search_index != index {
                            this.search_index = index;
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(move |this, hovered, _, cx| {
                        this.thread_hovered(thread_id, *hovered, cx)
                    }))
                    .on_any_mouse_down(cx.listener(|this, _, _, cx| this.hide_details(cx)))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.open_search_result(thread_id, cx)),
                    ),
            )
            .when_some(details, |row, details| {
                row.child(render_details_popover(details, cx))
            })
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
                        Label::new("No threads found")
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
