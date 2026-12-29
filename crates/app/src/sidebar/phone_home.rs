//! The sidebar drawn as the phone's home screen (`design/mobile-view`, topic 4 C; the mock is
//! `thread-list-C`): the same threads the desktop's cards show, as flat rows in Needs you,
//! Working and Recent, then its Terminals and Workspaces shelves, behind the phone's own search
//! field. Rows are a wrapper and their content as separate elements, so the row swipe can slide
//! the content sideways while a revealed action stays put underneath.

use std::rc::Rc;

use gpui::{
    Animation, AnimationExt as _, App, Context, FontWeight, ScrollSource, SharedString, TouchPhase,
    Window, ease_out_quint,
};
use projects::Thread;
use ui::prelude::*;
use ui::rems_from_px;

use super::parts::{format_relative_time, thread_agent_icon};
use super::{SEARCH_KEY_CONTEXT, Sidebar, SidebarEvent, thread_element_id};
use crate::NewThread;
use crate::fixed_rows::fixed_rows;
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::responsive::{SafeAreaInsets, TOUCH_TARGET_MIN};
use crate::status_marks::{CornerMark, render_status_icon};
use crate::touch_pan::long_press_layer;

/// Every row's height, which lets only those in view be made.
const ROW_HEIGHT: Pixels = px(68.);

/// What a row needs beyond the thread itself, gathered once so the row draws the same whether
/// it sits in a section or in the search results.
#[derive(Clone)]
pub(super) struct PhoneRow {
    pub(super) key: ThreadKey,
    pub(super) thread: Thread,
    pub(super) status: Option<ThreadStatus>,
    pub(super) typed_draft: bool,
}

impl Sidebar {
    pub(super) fn render_phone_home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let insets = SafeAreaInsets::current();
        let query = self.search_query(cx);
        let has_query = !query.is_empty();

        let body = if has_query {
            self.render_phone_search_results(cx)
        } else {
            self.render_phone_sections(cx)
        };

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
            .child(self.render_phone_search_row(cx))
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
                            .pb(insets.bottom)
                            .children(notices),
                    )
                },
            ))
            .children(self.render_card_menu())
            .children(self.render_phone_thread_menu(window, cx))
            .into_any_element()
    }

    /// The search field (`top-nav-B`): 16 px text so iOS doesn't zoom into it, the sidebar's
    /// own input, so the query, its keyboard keys and the results are the desktop's.
    fn render_phone_search_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let has_query = !self.search_query(cx).is_empty();
        h_flex()
            .key_context(SEARCH_KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.confirm_search(cx)))
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.cancel_search(cx)))
            .w_full()
            .flex_none()
            .px_4()
            .py_2()
            .child(
                h_flex()
                    .id("phone-search-field")
                    .debug_selector(|| "phone-search".into())
                    .flex_1()
                    .min_w_0()
                    .h(px(38.))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .rounded(px(10.))
                    .bg(colors.editor_background)
                    .child(
                        Icon::new(IconName::MagnifyingGlass)
                            .size(IconSize::Small)
                            .color(Color::Placeholder),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(16.))
                            .child(self.search.clone()),
                    )
                    .when(has_query, |field| {
                        field.child(
                            div()
                                .id("phone-search-clear")
                                .size(TOUCH_TARGET_MIN)
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx)))
                                .child(
                                    Icon::new(IconName::Close)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                ),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The search results as one flat list of phone rows, as t3code's flat results are.
    fn render_phone_search_results(&self, cx: &mut Context<Self>) -> AnyElement {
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
        div()
            .id("phone-home-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.phone_home_scroll)
            .child(
                v_flex()
                    .w_full()
                    .on_scroll(cx.listener(Self::phone_list_pan))
                    .child(self.render_phone_rows(rows, cx)),
            )
            .into_any_element()
    }

    /// Rows one under the other, of which only those in view are made: a letter in the search
    /// finds most of the archive, and all of it was laid out on every step of a scroll.
    fn render_phone_rows(
        &self,
        rows: Vec<PhoneRow>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows: Vec<Rc<PhoneRow>> = rows.into_iter().map(Rc::new).collect();
        let count = rows.len();
        fixed_rows(
            count,
            ROW_HEIGHT,
            cx.processor(
                move |this, index: usize, window, cx| match rows.get(index) {
                    Some(row) => this.render_phone_row(row, window, cx),
                    None => gpui::Empty.into_any_element(),
                },
            ),
        )
    }

    /// The three sections (`thread-list-C`), each only while it has rows.
    fn render_phone_sections(&self, cx: &mut Context<Self>) -> AnyElement {
        let insets = SafeAreaInsets::current();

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
        for (store, thread) in self.shown_cards(cx) {
            let machine = store.read(cx).machine();
            if let Some(row) = self.phone_row(machine, thread, cx) {
                match row.status {
                    Some(ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput) => {
                        needs_you.push(row)
                    }
                    Some(ThreadStatus::Working | ThreadStatus::Waiting) => working.push(row),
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

        if [&needs_you, &working, &recent_rows, &shells, &workspaces]
            .iter()
            .all(|rows| rows.is_empty())
        {
            // The machine filter leaves out every thread there'd be, as the desktop's list says.
            let hides_machines = machines.hides_machines(cx);
            let (words, button) = if hides_machines {
                (
                    "No threads on the selected machines",
                    ui::Button::new("phone-show-all-machines", "Show All Machines")
                        .on_click(|_, _, cx| Machines::show_all_machines(cx)),
                )
            } else {
                (
                    "No threads yet",
                    ui::Button::new("phone-new-thread-empty", "New Thread")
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
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    Label::new(words)
                        .size(LabelSize::Custom(rems_from_px(15_f32)))
                        .color(Color::Muted),
                )
                .child(button.style(ui::ButtonStyle::Outlined))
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

        let mut list = v_flex()
            .w_full()
            .pb(px(24.) + insets.bottom)
            .on_scroll(cx.listener(Self::phone_list_pan));
        if !needs_you.is_empty() {
            list = list.child(heading(
                format!("Needs you · {}", needs_you.len()).into(),
                warning,
                "phone-section-needs-you",
            ));
            list = list.child(self.render_phone_rows(needs_you, cx));
        }
        if !working.is_empty() {
            list = list.child(heading(
                format!("{} · {}", ThreadStatus::Working.label(), working.len()).into(),
                colors.text_placeholder,
                "phone-section-working",
            ));
            list = list.child(self.render_phone_rows(working, cx));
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
                .child(self.render_phone_rows(rows, cx));
        }

        div()
            .id("phone-home-scroll")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.phone_home_scroll)
            .child(list)
            .into_any_element()
    }

    /// What a row needs, beside the thread: its status, its draft note, and its key.
    fn phone_row(&self, machine: MachineId, thread: Thread, cx: &App) -> Option<PhoneRow> {
        let store = self.store(machine, cx)?;
        let status = store.read(cx).thread_status(thread.id);
        let typed_draft = thread.is_draft && thread.unsent_text.is_some();
        Some(PhoneRow {
            key: ThreadKey {
                machine,
                thread: thread.id,
            },
            thread,
            status,
            typed_draft,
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
            .h(ROW_HEIGHT)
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

        let tile = {
            let icon = thread_agent_icon(machine, thread, Color::Default, cx)
                .size(ui::IconSize::Custom(rems_from_px(17_f32)));
            let mark = row
                .status
                .map(|status| CornerMark::of_thread(status, background));
            div()
                .relative()
                .flex_none()
                .child(
                    div()
                        .size(px(28.))
                        .rounded(px(5.))
                        .bg(colors.element_background)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon),
                )
                .children(mark)
        };

        // The right end of the title line says what the thread needs; a thread at rest shows
        // when it last did something.
        let right = match row.status {
            Some(status) => {
                let words = status.label();
                h_flex()
                    .debug_selector(move || format!("phone-row-status-{}-{words}", key.thread.0))
                    .flex_none()
                    .gap_1()
                    .child(render_status_icon(status))
                    .child(
                        Label::new(words)
                            .size(LabelSize::Custom(rems_from_px(11_f32)))
                            .color(status.color()),
                    )
                    .into_any_element()
            }
            None if row.typed_draft => Label::new("draft")
                .size(LabelSize::Custom(rems_from_px(11_f32)))
                .color(Color::Muted)
                .into_any_element(),
            None => Label::new(
                thread
                    .last_activity_at
                    .map(|time| format_relative_time(time, crate::clock::now()))
                    .unwrap_or_default(),
            )
            .size(LabelSize::Custom(rems_from_px(11_f32)))
            .color(Color::Placeholder)
            .into_any_element(),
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
                        Label::new(thread.title.clone())
                            .size(LabelSize::Custom(rems_from_px(15_f32)))
                            .weight(if row.status == Some(ThreadStatus::Completed) {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .truncate(),
                    ),
                )
                .children(pin)
                .child(right)
                .into_any_element()
        };

        let detail = phone_detail_line(machines.read(cx), machine, thread, cx);

        let content = h_flex()
            .id(thread_element_id("phone-row-content", key))
            .size_full()
            .px_4()
            .gap_3()
            .items_center()
            .bg(background)
            .when(!raised, |this| {
                this.border_b_1().border_color(colors.border)
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if raised {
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
                    .child(
                        h_flex()
                            .w_full()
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
                                    .size(LabelSize::Custom(rems_from_px(12_f32)))
                                    .color(Color::Muted)
                                    .truncate(),
                            ),
                    ),
            );

        content.into_any_element()
    }
}

/// "<project> · <machine>" for a row's second line; a chat's project is Chat, and the machine
/// always names itself.
fn phone_detail_line(
    machines: &Machines,
    machine: MachineId,
    thread: &Thread,
    cx: &App,
) -> SharedString {
    let machine_label = machines.label(machine, cx);
    if thread.is_chat() {
        return format!("Chat · {machine_label}").into();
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
        Some(project) => format!("{project} · {machine_label}").into(),
        None => machine_label,
    }
}
