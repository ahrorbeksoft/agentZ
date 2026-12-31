//! The sidebar drawn as the phone's home screen (`design/phone`): the same threads the desktop's
//! cards show, as flat rows in Needs you, Working and Recent, then its shelves, Terminals,
//! Workspaces, Snoozed and Archived, the last two folded with a count. The search field scrolls
//! away with the list. Rows are a wrapper and their content as separate elements, so the row
//! swipe can slide the content sideways while a revealed action stays put underneath.

use std::rc::Rc;

use gpui::{
    Animation, AnimationExt as _, App, Context, FontWeight, ScrollSource, SharedString, TouchPhase,
    Window, ease_out_quint,
};
use projects::Thread;
use ui::prelude::*;
use ui::rems_from_px;

use super::parts::{format_relative_time, subthread_states, thread_agent_icon};
use super::thread_card::shown_title;
use super::{ARCHIVED_PAGE_COUNT, SEARCH_KEY_CONTEXT, Sidebar, SidebarEvent, thread_element_id};
use crate::NewThread;
use crate::controls::fold_arrow;
use crate::fixed_rows::{KnownRow, known_row};
use crate::machines::{MachineId, Machines, Scope, ThreadKey};
use crate::project_info::render_project_icon;
use crate::project_store::ThreadStatus;
use crate::responsive::{SafeAreaInsets, TOUCH_TARGET_MIN};
use crate::show_more::show_more_parts;
use crate::status_marks::render_status_icon;
use crate::times::format_time_left;
use crate::touch_controls::{phone_search_field, touch_button};
use crate::touch_pan::long_press_layer;

/// What the New Thread button over the list's end takes, with its margins.
const NEW_BUTTON_ROOM: gpui::Pixels = px(88.);
/// A row in the sections, and one on the Snoozed and Archived shelves: 68 and 52 px, and more
/// with larger text.
const ROW_HEIGHT: Rems = rems(4.25);
const SHELF_ROW_HEIGHT: Rems = rems(3.25);

/// The corners of the row a long press raises.
pub(super) const RAISED_ROW_RADIUS: gpui::Pixels = px(12.);

/// What a row needs beyond the thread itself, gathered once so the row draws the same whether
/// it sits in a section or in the search results.
#[derive(Clone)]
pub(super) struct PhoneRow {
    pub(super) key: ThreadKey,
    pub(super) thread: Thread,
    pub(super) status: Option<ThreadStatus>,
    pub(super) is_snoozed: bool,
    /// What it's called here, where `thread.title` is what a rename starts from.
    pub(super) title: SharedString,
}

impl PhoneRow {
    /// Out of the way on a shelf, where one line says enough.
    fn is_shelved(&self) -> bool {
        self.is_snoozed || self.thread.archived_at.is_some()
    }

    fn height(&self) -> Rems {
        if self.is_shelved() {
            SHELF_ROW_HEIGHT
        } else {
            ROW_HEIGHT
        }
    }
}

/// Under this width in the text's size, a row's status goes to its second line.
const TIGHT_ROW_REMS: f32 = 20.;

impl Sidebar {
    pub(super) fn render_phone_home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.phone_rows_are_tight =
            window.viewport_size().width < window.rem_size() * TIGHT_ROW_REMS;
        let insets = SafeAreaInsets::current();
        let query = self.search_query(cx);
        let has_query = !query.is_empty();

        let search = self.render_phone_search_row(cx);
        let rows = if has_query {
            self.render_phone_search_results(window, cx)
        } else {
            self.render_phone_sections(window, cx)
        };
        // The field is in the list either way, so it keeps its focus as the results replace it.
        let body = div()
            .id("phone-home-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.phone_home_scroll)
            .child(
                v_flex()
                    .w_full()
                    .min_h_full()
                    .pb(NEW_BUTTON_ROOM + insets.bottom)
                    .on_scroll(cx.listener(Self::phone_list_pan))
                    .child(search)
                    .child(rows),
            );

        let notices: Vec<_> = self
            .render_refusal_notice(cx)
            .into_iter()
            .chain(self.render_undo_notice(cx, true))
            .collect();
        // Cloning the arc ends cx's borrow, which the mutable calls above needed.
        let theme = cx.theme().clone();
        let colors = theme.colors();
        v_flex()
            .id("mobile-home")
            .debug_selector(|| "mobile-home".into())
            .relative()
            .size_full()
            .bg(colors.panel_background)
            .children(self.render_phone_pull_band(cx))
            .child(div().flex_1().min_h_0().relative().child(body).when(
                !notices.is_empty(),
                |area| {
                    area.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            // Clear of the New Thread button.
                            .pb(insets.bottom + NEW_BUTTON_ROOM)
                            .children(notices),
                    )
                },
            ))
            .children(self.render_card_menu(window, cx))
            .children(self.render_phone_thread_menu(window, cx))
            .into_any_element()
    }

    /// The search field (`top-nav-B`): 16 px text so iOS doesn't zoom into it, the sidebar's
    /// own input, so the query, its keyboard keys and the results are the desktop's.
    fn render_phone_search_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let clear = (!self.search_query(cx).is_empty())
            .then(|| cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.clear_search(cx)));
        h_flex()
            .key_context(SEARCH_KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.confirm_search(cx)))
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.cancel_search(cx)))
            .w_full()
            .flex_none()
            .px_4()
            .py_2()
            .child(phone_search_field(
                "phone-search",
                self.search.clone(),
                clear,
                cx,
            ))
            .into_any_element()
    }

    /// The search results as one flat list of phone rows, as t3code's flat results are.
    fn render_phone_search_results(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let results = self.search_results(cx);
        if results.is_empty() {
            return div()
                .flex_1()
                .p_4()
                .child(
                    Label::new(crate::controls::NO_MATCHES)
                        .size(LabelSize::Custom(rems_from_px(14_f32)))
                        .color(Color::Muted),
                )
                .into_any_element();
        }
        let rows: Vec<PhoneRow> = results
            .iter()
            .filter_map(|(machine, thread)| self.phone_row(*machine, thread.clone(), cx))
            .collect();
        v_flex()
            .w_full()
            .children(self.render_phone_rows(rows, window, cx))
            .into_any_element()
    }

    /// Rows one under the other, each made only while it's in view: a letter in the search finds
    /// most of the archive, and all of it was laid out on every step of a scroll.
    fn render_phone_rows(
        &self,
        rows: Vec<PhoneRow>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<KnownRow> {
        let rem_size = window.rem_size();
        rows.into_iter()
            .map(|row| {
                let height = row.height().to_pixels(rem_size);
                let row = Rc::new(row);
                let sidebar = cx.weak_entity();
                known_row(
                    height,
                    move |window, cx| {
                        sidebar
                            .update(cx, |this, cx| this.render_phone_row(&row, window, cx))
                            .unwrap_or_else(|_| gpui::Empty.into_any_element())
                    },
                    |_, _| {},
                )
            })
            .collect()
    }

    /// The three sections (`thread-list-C`), each only while it has rows.
    fn render_phone_sections(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        // Drafts are the desktop list's too: typed ones first in Recent, then the cards' threads
        // bucketed by what they need.
        let mut needs_you: Vec<PhoneRow> = Vec::new();
        let mut working: Vec<PhoneRow> = Vec::new();
        let mut recent: Vec<PhoneRow> = Vec::new();
        let mut drafts: Vec<PhoneRow> = Vec::new();

        for (machine, _, thread) in self.shown_drafts(cx) {
            if let Some(row) = self.phone_row(machine, thread, cx) {
                drafts.push(row);
            }
        }
        let (cards, snoozed) = self.cards_and_snoozed(cx);
        for (store, thread) in cards {
            let machine = store.read(cx).machine();
            if let Some(row) = self.phone_row(machine, thread, cx) {
                match row.status {
                    Some(ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput) => {
                        needs_you.push(row)
                    }
                    Some(ThreadStatus::Working | ThreadStatus::Moving | ThreadStatus::Waiting) => {
                        working.push(row)
                    }
                    _ => recent.push(row),
                }
            }
        }
        // The pinned ones first and in their own order, as on the desktop.
        recent.sort_by_key(|row| {
            let latest = row.thread.last_activity_at.or(row.thread.created_at);
            (!row.thread.is_pinned()).then_some(std::cmp::Reverse(latest))
        });
        let mut recent_rows = drafts;
        recent_rows.append(&mut recent);
        // The sidebar's shelves, whose threads nothing else lists here.
        let shelf = |threads: Vec<(MachineId, Thread)>| {
            threads
                .into_iter()
                .filter_map(|(machine, thread)| self.phone_row(machine, thread, cx))
                .collect::<Vec<_>>()
        };
        let machines = self.machines.read(cx);
        let shells = shelf(machines.shell_threads(cx));
        let workspaces = shelf(machines.workspaces_threads(cx));
        let snoozed_count = snoozed.len();
        let snoozed: Vec<PhoneRow> = self
            .snoozed_shelf_entries(snoozed, cx)
            .into_iter()
            .filter_map(|(store, thread)| self.phone_row(store.read(cx).machine(), thread, cx))
            .collect();
        let (archived_count, archived) = machines.archived_page(
            if self.phone_archived_expanded {
                self.archived_shown
            } else {
                0
            },
            cx,
        );
        let archived: Vec<PhoneRow> = archived
            .into_iter()
            .filter_map(|(machine, thread)| self.phone_row(machine, thread, cx))
            .collect();
        let has_shelves = snoozed_count > 0 || archived_count > 0;

        let is_empty = [&needs_you, &working, &recent_rows, &shells, &workspaces]
            .iter()
            .all(|rows| rows.is_empty());
        if is_empty && !has_shelves {
            // The machine filter leaves out every thread there'd be, as the desktop's list says.
            let hides_machines = self.machines.read(cx).hides_machines(cx);
            let (words, button) = if hides_machines {
                (
                    "No threads on the selected machines",
                    touch_button("phone-show-all-machines", "Show All Machines", false, cx)
                        .on_click(|_, _, cx| Machines::show_all_machines(cx)),
                )
            } else {
                (
                    "No threads yet",
                    touch_button("phone-new-thread-empty", "New Thread", true, cx)
                        .on_click(|_, window, cx| window.dispatch_action(Box::new(NewThread), cx)),
                )
            };
            return v_flex()
                .debug_selector(move || {
                    let name = if hides_machines {
                        "machines-hidden"
                    } else {
                        "empty"
                    };
                    format!("phone-{name}")
                })
                .w_full()
                .pt(px(120.))
                .items_center()
                .gap_4()
                .child(
                    Label::new(words)
                        .size(LabelSize::Custom(rems_from_px(16_f32)))
                        .color(Color::Muted),
                )
                .child(button)
                .into_any_element();
        }

        let theme = cx.theme().clone();
        let colors = theme.colors();
        let warning = theme.status().warning;
        let heading = |text: SharedString, color: gpui::Hsla, selector: &'static str| {
            div()
                .debug_selector(move || selector.into())
                .w_full()
                .pt(px(18.))
                .px_4()
                .pb_1p5()
                .child(
                    Label::new(text.to_uppercase())
                        .size(LabelSize::Custom(rems_from_px(11_f32)))
                        .weight(FontWeight::SEMIBOLD)
                        .color(Color::Custom(color)),
                )
                .into_any_element()
        };

        let mut list = v_flex().w_full();
        if !needs_you.is_empty() {
            list = list.child(heading(
                format!("Needs you · {}", needs_you.len()).into(),
                warning,
                "phone-section-needs-you",
            ));
            list = list.children(self.render_phone_rows(needs_you, window, cx));
        }
        if !working.is_empty() {
            list = list.child(heading(
                format!("{} · {}", ThreadStatus::Working.label(), working.len()).into(),
                colors.text_placeholder,
                "phone-section-working",
            ));
            list = list.children(self.render_phone_rows(working, window, cx));
        }
        for (title, selector, rows) in [
            ("Recent", "phone-section-recent", recent_rows),
            ("Terminals", "phone-section-shells", shells),
            ("Workspaces", "phone-section-workspaces", workspaces),
        ] {
            if rows.is_empty() {
                continue;
            }
            list = list
                .child(heading(title.into(), colors.text_placeholder, selector))
                .children(self.render_phone_rows(rows, window, cx));
        }

        if has_shelves {
            list = list.child(div().h(px(18.)));
        }
        if snoozed_count > 0 {
            list = list.child(self.render_phone_shelf_header(
                "phone-shelf-snoozed",
                IconName::AlarmClock,
                "Snoozed",
                snoozed_count,
                self.snoozed_expanded,
                |this, _| this.snoozed_expanded = !this.snoozed_expanded,
                cx,
            ));
            list = list.children(self.render_phone_rows(snoozed, window, cx));
        }
        if archived_count > 0 {
            list = list.child(self.render_phone_shelf_header(
                "phone-shelf-archived",
                IconName::Archive,
                "Archived",
                archived_count,
                self.phone_archived_expanded,
                |this, _| this.phone_archived_expanded = !this.phone_archived_expanded,
                cx,
            ));
            list = list.children(self.render_phone_rows(archived, window, cx));
            let hidden = archived_count.saturating_sub(self.archived_shown);
            if self.phone_archived_expanded && hidden > 0 {
                list = list.child(
                    h_flex()
                        .id("phone-show-more-archived")
                        .debug_selector(|| "phone-show-more-archived".into())
                        .h(SHELF_ROW_HEIGHT)
                        .px_4()
                        .gap_3()
                        .cursor_pointer()
                        .children(show_more_parts(
                            hidden,
                            ARCHIVED_PAGE_COUNT,
                            IconSize::Small,
                            LabelSize::Custom(rems_from_px(15_f32)),
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.archived_shown += ARCHIVED_PAGE_COUNT;
                            cx.notify();
                        })),
                );
            }
        }
        list.into_any_element()
    }

    /// Snoozed's and Archived's one row while folded: its name, how many it has, and the arrow.
    fn render_phone_shelf_header(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        count: usize,
        is_expanded: bool,
        toggle: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id(id)
            .debug_selector(move || id.into())
            .w_full()
            .h(TOUCH_TARGET_MIN)
            .px_4()
            .gap_3()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(this, cx);
                cx.notify();
            }))
            .child(
                h_flex()
                    .w(px(28.))
                    .justify_center()
                    .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted)),
            )
            .child(
                Label::new(label)
                    .size(LabelSize::Custom(rems_from_px(15_f32)))
                    .color(Color::Muted),
            )
            .child(div().flex_1())
            .child(
                div()
                    .debug_selector(move || format!("{id}-count-{count}"))
                    .child(
                        Label::new(count.to_string())
                            .size(LabelSize::Custom(rems_from_px(13_f32)))
                            .color(Color::Muted),
                    ),
            )
            .child(fold_arrow(is_expanded).color(Color::Muted))
            .into_any_element()
    }

    /// What a row needs, beside the thread: its status, its draft note, and its key.
    fn phone_row(&self, machine: MachineId, thread: Thread, cx: &App) -> Option<PhoneRow> {
        let store = self.store(machine, cx)?;
        let status = store.read(cx).thread_status(thread.id);
        let is_snoozed = store
            .read(cx)
            .is_thread_snoozed(thread.id, crate::clock::now());
        let title = shown_title(store.read(cx), &thread);
        Some(PhoneRow {
            key: ThreadKey {
                machine,
                thread: thread.id,
            },
            thread,
            status,
            is_snoozed,
            title,
        })
    }

    /// A flat row (`thread-list-C`), wrapped so a horizontal finger pan can slide its content
    /// over the Snooze and Archive tiles while a long press hears the row.
    fn render_phone_row(
        &self,
        row: &Rc<PhoneRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = row.key;
        let width = window.viewport_size().width;
        let press_row = row.clone();
        let content = self.render_phone_row_content(row, false, cx);
        let swipe = self.phone_row_offset(key);
        let sidebar = cx.entity().downgrade();
        let row_element = div()
            .id(thread_element_id("phone-row", key))
            .debug_selector(move || format!("phone-row-{}-{}", key.machine.slug(), key.thread.0))
            .relative()
            .overflow_hidden()
            .h(row.height())
            .flex_none()
            .on_scroll(cx.listener(move |this, event: &gpui::ScrollEvent, _, _| {
                if event.source == ScrollSource::Touch && event.touch_phase == TouchPhase::Started {
                    this.phone_pan_row = Some(key);
                }
            }));

        let row_element = if let Some((offset, snap_from, generation)) = swipe {
            let positioned = div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(offset)
                .w(width)
                .child(content);
            let positioned = if let Some(from) = snap_from {
                let distance = offset - from;
                positioned
                    .with_animation(
                        ("phone-row-snap", generation),
                        Animation::new(super::phone_gestures::ROW_SWIPE_SNAP)
                            .with_easing(ease_out_quint()),
                        move |this, delta| this.left(from + distance * delta),
                    )
                    .into_any_element()
            } else {
                positioned.into_any_element()
            };
            row_element
                .child(self.render_phone_row_actions(key, cx))
                .child(positioned)
        } else {
            row_element.child(content)
        };

        row_element
            .child(long_press_layer(move |event, bounds, window, cx| {
                if event.phase != TouchPhase::Started {
                    return;
                }
                let can_open = sidebar
                    .read_with(cx, |this, _| {
                        this.renaming_thread != Some(key)
                            && this
                                .phone_row_swipe
                                .as_ref()
                                .is_none_or(|swipe| !swipe.open && swipe.offset == px(0.))
                    })
                    .unwrap_or(false);
                if !can_open {
                    return;
                }
                if let Some(entity) = sidebar.upgrade() {
                    window.capture_long_press(&entity);
                    window.prevent_default();
                }
                let row = press_row.clone();
                let sidebar = sidebar.clone();
                window.defer(cx, move |window, cx| {
                    let builder = sidebar
                        .update(cx, |this, cx| this.phone_thread_menu_builder(&row, cx))
                        .ok()
                        .flatten();
                    if let Some(builder) = builder {
                        let menu = builder(window, cx);
                        sidebar
                            .update(cx, |this, cx| {
                                let row = PhoneRow::clone(&row);
                                this.finish_phone_thread_menu(row, bounds, menu, window, cx)
                            })
                            .ok();
                    }
                });
            }))
            .into_any_element()
    }

    /// The row's content. Raised in the long-press menu it has no bottom line and doesn't open
    /// the thread when tapped.
    pub(super) fn render_phone_row_content(
        &self,
        row: &PhoneRow,
        raised: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let machines = Machines::global(cx);
        let key = row.key;
        let thread = &row.thread;
        let machine = key.machine;
        let is_renaming = self.renaming_thread == Some(key);
        let is_offline = machines.read(cx).shows_offline(machine, cx);
        // It's among the first of its section for it.
        let pin = thread.is_pinned().then(|| {
            div()
                .debug_selector(move || format!("phone-pin-{}", key.thread.0))
                .flex_none()
                .child(
                    Icon::new(IconName::Pin)
                        .size(IconSize::XSmall)
                        .color(Color::Custom(colors.text_muted.opacity(0.65))),
                )
        });
        let background = if raised {
            colors.elevated_surface_background
        } else {
            colors.panel_background
        };

        let pressed = colors.element_active;
        let is_shelved = row.is_shelved();
        // With all projects listed the project tells rows apart, its agent small at the end of
        // the second line, as on the desktop's cards; in one project the agent does.
        let shows_project = machines.read(cx).scope(cx) == Scope::All;
        let tile = div()
            .flex_none()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .map(|tile| {
                if shows_project {
                    let project = self.row_project(machine, thread, cx);
                    tile.child(self.render_phone_tile(machine, thread, project.as_ref(), cx))
                } else {
                    tile.child(
                        thread_agent_icon(machine, thread, Color::Default, cx)
                            .size(IconSize::Custom(rems_from_px(20_f32))),
                    )
                }
            })
            .when(is_shelved, |tile| tile.opacity(0.6));

        let words = |words: SharedString, color: Color| {
            Label::new(words)
                .size(LabelSize::Custom(rems_from_px(12_f32)))
                .color(color)
        };
        let now = crate::clock::now();
        let age: SharedString = thread
            .last_activity_at
            .map(|time| format_relative_time(time, now))
            .unwrap_or_default()
            .into();
        // The right end of the title line says what the thread needs; a thread at rest shows
        // when it last did something, and one on a shelf when it comes back or went there.
        let right = if row.is_snoozed {
            let wakes = thread
                .snoozed_until
                .map(|until| format_time_left(until, now))
                .unwrap_or_default();
            words(wakes.into(), Color::Accent).into_any_element()
        } else if let Some(archived_at) = thread.archived_at {
            words(
                format_relative_time(archived_at, now).into(),
                Color::Placeholder,
            )
            .into_any_element()
        } else {
            match row.status {
                Some(status) => {
                    let label = status.label();
                    let working_time = self
                        .store(machine, cx)
                        .and_then(|store| self.working_time(&store, thread.id, cx));
                    h_flex()
                        .debug_selector(move || {
                            format!("phone-row-status-{}-{label}", key.thread.0)
                        })
                        .flex_none()
                        .gap_1()
                        .child(render_status_icon(status))
                        .child(words(label.into(), status.color()))
                        .children(working_time.map(|time| words(time, status.color())))
                        .into_any_element()
                }
                None if thread.unsent_text.is_some() => {
                    words("Draft".into(), Color::Muted).into_any_element()
                }
                None => words(age.clone(), Color::Placeholder).into_any_element(),
            }
        };

        // In large text the title needs its line, and what it's doing goes before when it did.
        let status_is_below = self.phone_rows_are_tight && row.status.is_some();
        let (right, below) = if status_is_below {
            (None, Some(right))
        } else {
            (Some(right), None)
        };
        let title_line = if is_renaming {
            self.render_rename_input(cx)
        } else {
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .child(
                    div().flex_1().min_w_0().overflow_hidden().child(
                        Label::new(row.title.clone())
                            .size(LabelSize::Custom(rems_from_px(16_f32)))
                            .when(is_shelved, |title| title.color(Color::Muted))
                            .weight(if row.status == Some(ThreadStatus::Completed) {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .truncate(),
                    ),
                )
                .children(pin)
                .children(right)
                .into_any_element()
        };

        let detail = phone_detail_line(machines.read(cx), machine, thread, cx);
        let working_subthreads = self
            .store(machine, cx)
            .map(|store| {
                subthread_states(store.read(cx), thread.id)
                    .iter()
                    .filter(|state| state.is_live())
                    .count()
            })
            .unwrap_or_default();
        let detail_line = h_flex()
            .w_full()
            .gap_1p5()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .overflow_hidden()
                    .when(is_offline, |line| {
                        line.child(
                            div()
                                .debug_selector(move || {
                                    format!("phone-row-offline-{}", key.thread.0)
                                })
                                .flex_none()
                                .child(
                                    Icon::new(IconName::Disconnected)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                    .child(
                        Label::new(detail)
                            .size(LabelSize::Custom(rems_from_px(13_f32)))
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .when(working_subthreads > 0, |line| {
                line.child(
                    h_flex()
                        .debug_selector(move || format!("phone-row-subthreads-{}", key.thread.0))
                        .flex_none()
                        .gap_1()
                        .child(
                            Icon::new(IconName::Bot)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .child(words(working_subthreads.to_string().into(), Color::Muted)),
                )
            })
            .children(below)
            // Its status has the first line's end.
            .when(
                row.status.is_some() && !status_is_below && !age.is_empty(),
                |line| line.child(words(age, Color::Placeholder)),
            )
            .when(shows_project, |line| {
                line.child(div().flex_none().child(
                    thread_agent_icon(machine, thread, Color::Default, cx).size(IconSize::Small),
                ))
            });

        let content = h_flex()
            .id(thread_element_id("phone-row-content", key))
            .size_full()
            .relative()
            .px_4()
            .gap_3()
            .items_center()
            .bg(background)
            .when(raised, |this| this.rounded(RAISED_ROW_RADIUS))
            .when(!raised, |this| {
                this.border_b_1().border_color(colors.border)
            })
            .cursor_pointer()
            // Opaque, as the row slides over its tiles.
            .active(move |style| style.bg(background.blend(pressed)))
            .when(is_renaming && !raised, |row| {
                row.child(self.keep_renamed_row_in_view(cx))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if raised || is_renaming {
                    return;
                }
                if this
                    .phone_row_swipe
                    .as_ref()
                    .is_some_and(|swipe| swipe.key == key)
                {
                    this.phone_row_swipe = None;
                    cx.notify();
                } else {
                    // One of the search's results ends it, as Return on it does.
                    if this.search_query(cx).is_empty() {
                        cx.emit(SidebarEvent::OpenThread(key));
                    } else {
                        this.open_search_result(key, cx);
                    }
                }
            }))
            // Readable while its machine is unreachable, but plainly not live, as a card.
            .child(tile.when(is_offline, |tile| tile.opacity(0.5)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(is_offline, |lines| lines.opacity(0.5))
                    .gap(px(3.))
                    .child(title_line)
                    .when(!is_shelved, |lines| lines.child(detail_line)),
            );

        content.into_any_element()
    }

    /// In the row being renamed: scrolls the list up as the keyboard comes over it.
    fn keep_renamed_row_in_view(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let scroll = self.phone_home_scroll.clone();
        let sidebar = cx.entity().downgrade();
        gpui::canvas(
            move |row, window, cx| {
                let hidden = row.bottom() - scroll.bounds().bottom();
                if hidden > px(0.) {
                    let offset = scroll.offset();
                    scroll.set_offset(gpui::point(offset.x, offset.y - hidden));
                    window.defer(cx, move |_, cx| {
                        sidebar.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// The project's icon as large as the phone's tile, a folder's or a chat's in its place.
    fn render_phone_tile(
        &self,
        machine: MachineId,
        thread: &Thread,
        project: Option<&projects::Project>,
        cx: &App,
    ) -> AnyElement {
        match project {
            Some(project) if !thread.is_chat() => {
                render_project_icon(machine, project, px(26.), cx)
            }
            _ => self.render_row_icon(machine, thread, project, cx),
        }
    }
}

/// "<project> · <machine>" for a row's second line; a chat's project is Chat, and the machine is
/// named once there are several to tell apart.
fn phone_detail_line(
    machines: &Machines,
    machine: MachineId,
    thread: &Thread,
    cx: &App,
) -> SharedString {
    let machine_label = machines.label(machine, cx);
    let names_machine = machines.clients().len() > 1;
    let place = |project: SharedString| match names_machine {
        true => format!("{project} · {machine_label}").into(),
        false => project,
    };
    if thread.is_chat() {
        return place("Chat".into());
    }
    let project = machines
        .thread_project(machine, thread, cx)
        .and_then(|project_id| {
            machines
                .projects(machine, cx)
                .and_then(|store| store.read(cx).project(project_id))
                .map(|project| machines.project_label(machine, project, cx))
        });
    match project {
        Some(project) => place(project),
        None => machine_label,
    }
}
