//! Where a thread, or a thread's terminal, carried out of the sidebar can go
//! (`design/small-and-wide`, topics 21, 28, 29 and 31): the places that take it ([`Shell::thread_places`], the one list of them), how they
//! show, the room that opens beside the thread while it's held at the right, and what letting
//! it go in one does.

use std::cell::Cell;
use std::rc::Rc;
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, Context, DragMoveEvent, Entity, Pixels, Point, Window, canvas,
};
use ui::prelude::*;

use super::panel_sizes::{Fitted, SetWidths};
use super::{MainView, Shell, ThreadView};
use crate::agent_view::AgentView;
use crate::layout_mode::LayoutMode;
use crate::machines::ThreadKey;
use crate::sidebar::{CarriedThread, DraggedThread, SidebarLine, thread_agent_icon};
use crate::slide_drag::eased_progress;
use crate::spaces_view::PaneTarget;
use crate::tabbed_panel::PanelTab;
use crate::thread_place::{PlaceLook, render_place};

/// The right side's outline while nothing is open there, and the space around it.
const SIDE_OUTLINE_WIDTH: Pixels = px(80.);
const SIDE_OUTLINE_MARGIN: Pixels = px(8.);
const ROOM_MARGIN: Pixels = px(10.);
const PLACE_RADIUS: Pixels = px(12.);

/// A place that takes a thread held from the sidebar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ThreadPlace {
    /// The message box of a thread, which mentions the held one.
    MessageBox(ThreadKey),
    /// The right side, which opens it beside the thread.
    Side,
    /// In Workspace, a pane, one of its edges or the tab bar (`spaces_view/places.rs`).
    Pane {
        target: PaneTarget,
        does: &'static str,
    },
}

impl ThreadPlace {
    /// What letting go there does, as the held label and the place's outline say.
    pub(super) fn does(self) -> &'static str {
        match self {
            Self::MessageBox(_) => "Mention",
            Self::Side => "Open in Side",
            Self::Pane { does, .. } => does,
        }
    }
}

/// The empty column where a thread would open beside, opening or closing.
struct SideRoom {
    thread: ThreadKey,
    is_open: bool,
    /// How open it was as it last turned, and when.
    turned: (f32, Instant),
}

impl SideRoom {
    fn shown(&self, now: Instant, cx: &App) -> f32 {
        let end = if self.is_open { 1. } else { 0. };
        if cx.reduce_motion() {
            return end;
        }
        let (from, turned) = self.turned;
        from + (end - from) * eased_progress(turned, now)
    }

    fn turn(&mut self, is_open: bool, now: Instant, cx: &App) {
        if is_open != self.is_open {
            self.turned = (self.shown(now, cx), now);
            self.is_open = is_open;
        }
    }
}

/// The places as the last frame drew them.
#[derive(Default)]
pub(super) struct ThreadPlaces {
    /// The sidebar, the thread and what's beside it, in the window.
    area: Rc<Cell<Option<Bounds<Pixels>>>>,
    offered: Vec<ThreadPlace>,
    over: Option<ThreadPlace>,
    thread: Option<ThreadKey>,
    /// When the thread left the sidebar, and the places came up.
    came_up: Option<Instant>,
    room: Option<SideRoom>,
}

impl Shell {
    /// Notes where the window's threads are drawn, for the places' bounds.
    pub(super) fn measure_thread_area(&self) -> impl IntoElement {
        let area = self.thread_places.area.clone();
        canvas(move |bounds, _, _| area.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .size_full()
    }

    /// Every place that takes `held`, and where, the one on top first. The open thread is never
    /// offered to itself, and a terminal goes only to a pane.
    fn thread_places(
        &self,
        held: SidebarLine,
        window: &Window,
        cx: &App,
    ) -> Vec<(ThreadPlace, Bounds<Pixels>)> {
        let mut places = Vec::new();
        // The sidebar as a drawer dims and covers what's under it.
        if self.has_sheet()
            || self.tablet_drawer_open
            || crate::responsive::has_phone_chrome(window)
        {
            return places;
        }
        if self.view(cx) == MainView::Workspaces {
            let spaces_view = self.spaces_view.read(cx);
            if let Some(held) = held.thread() {
                places.extend(
                    spaces_view
                        .drawn_threads(cx)
                        .into_iter()
                        .filter_map(|key| self.message_box(key, held, cx)),
                );
            }
            places.extend(
                spaces_view
                    .places_for_line(held, cx)
                    .into_iter()
                    .map(|offer| {
                        let place = ThreadPlace::Pane {
                            target: offer.target,
                            does: offer.does,
                        };
                        (place, offer.bounds)
                    }),
            );
            return places;
        }
        let Some(held) = held.thread() else {
            return places;
        };
        let side = self
            .side_width(held, window, cx)
            .zip(self.thread_places.area.get())
            .map(|(width, area)| {
                Bounds::from_corners(
                    gpui::point(area.right() - width, area.top()),
                    area.bottom_right(),
                )
            });
        places.extend(side.map(|side| (ThreadPlace::Side, side)));

        let panel = self.side_panel(cx);
        let fills = panel.as_ref().is_some_and(|(_, tabs)| {
            tabs.is_full_screen || !self.set_widths(window, cx).panel_fits_beside()
        });
        // A panel that takes the thread covers the message boxes in its tabs.
        let tabs = panel
            .filter(|_| side.is_none())
            .map(|(_, tabs)| tabs.shown_tabs().into_iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        // So does what has the thread's place in Full Screen.
        let is_covered = fills || self.thing_in_place(cx).is_some();
        let boxes = self
            .active_thread
            .filter(|_| !is_covered)
            .into_iter()
            .chain(tabs.iter().filter_map(PanelTab::thread_key));
        places.extend(boxes.filter_map(|key| self.message_box(key, held, cx)));
        places
    }

    /// The message box of `key`'s view, if it takes `held`.
    fn message_box(
        &self,
        key: ThreadKey,
        held: ThreadKey,
        cx: &App,
    ) -> Option<(ThreadPlace, Bounds<Pixels>)> {
        let view = self.drawn_agent_view(key, cx)?;
        let view = view.read(cx);
        let bounds = view.composer_bounds()?;
        view.takes_dropped_thread(held, cx)
            .then_some((ThreadPlace::MessageBox(key), bounds))
    }

    /// How wide the right side takes `held`: as wide as the panel open there, the room open
    /// for it, or its outline at the window's edge. Full Screen has nothing beside the thread:
    /// only the message box takes one there.
    fn side_width(&self, held: ThreadKey, window: &Window, cx: &App) -> Option<Pixels> {
        if self.mode(cx) != LayoutMode::Side || !self.opens_beside(held, cx) {
            return None;
        }
        let widths = self.set_widths(window, cx);
        if let Some((_, tabs)) = self.shown_panel(cx) {
            let fitted = widths.fit();
            return Some(if tabs.is_full_screen || !widths.panel_fits_beside() {
                widths.window - fitted.sidebar
            } else {
                fitted.changes
            });
        }
        // Beside a terminal there's no panel.
        let key = self.active_thread?;
        if !matches!(self.open_threads.get(&key)?.view, ThreadView::Agent(_)) {
            return None;
        }
        let outline = SIDE_OUTLINE_WIDTH + SIDE_OUTLINE_MARGIN;
        let room = self
            .with_side_room(window, cx)
            .filter(|_| self.is_side_room_open())
            .map(|widths| widths.fit().changes);
        // Wider once it's open, and wholly so from the start: the pointer that opened it is
        // well inside, so nothing goes back and forth at its edge.
        Some(room.unwrap_or(outline).max(outline))
    }

    /// The window's widths with the panel open beside the thread, if there's room for it.
    fn with_side_room(&self, window: &Window, cx: &App) -> Option<SetWidths> {
        Some(self.set_widths_with(true, window, cx)).filter(|widths| widths.panel_fits_beside())
    }

    fn is_side_room_open(&self) -> bool {
        self.thread_places
            .room
            .as_ref()
            .is_some_and(|room| room.is_open)
    }

    /// Whether the room opening for a held thread leaves the docked thread panel none, as the
    /// panel there will: it goes as the room opens, so letting go moves nothing.
    pub(super) fn side_room_undocks_agent_panel(&self, window: &Window, cx: &App) -> bool {
        self.is_side_room_open()
            && self
                .with_side_room(window, cx)
                .is_some_and(|widths| widths.is_agent_panel_undocked)
    }

    fn drawn_agent_view(&self, key: ThreadKey, cx: &App) -> Option<Entity<AgentView>> {
        if self.view(cx) == MainView::Workspaces {
            return self.pane_view(key, cx);
        }
        let open = if self.active_thread == Some(key) {
            self.open_threads.get(&key)
        } else {
            self.panel_views.get(&key)
        };
        match &open?.view {
            ThreadView::Agent(view) => Some(view.clone()),
            ThreadView::Terminal(_) => None,
        }
    }

    fn place_at(
        &self,
        held: SidebarLine,
        pointer: Point<Pixels>,
        window: &Window,
        cx: &App,
    ) -> Option<ThreadPlace> {
        self.thread_places(held, window, cx)
            .into_iter()
            .find(|(_, bounds)| bounds.contains(&pointer))
            .map(|(place, _)| place)
    }

    /// Near the sidebar's edge, a place under the pointer has the thread rather than the
    /// sidebar, which hears it after this.
    pub(super) fn held_thread_moved(
        &mut self,
        event: &DragMoveEvent<DraggedThread>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pointer = event.event.position;
        let dragged = event.drag(cx);
        if self.place_at(dragged.line, pointer, window, cx).is_some() {
            dragged.held_over_place(pointer);
        }
    }

    /// Before drawing: which places are offered, the one the thread is over, and the widths
    /// with the room that opens for it at the right.
    pub(super) fn prepare_thread_places(
        &mut self,
        widths: SetWidths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Fitted {
        let now = cx.background_executor().now();
        let shows_sidebar = self.shows_inline_sidebar(window, cx) || self.tablet_drawer_open;
        let carried = self
            .sidebar
            .read(cx)
            .carried_thread(cx)
            .filter(|_| shows_sidebar && !self.has_sheet());
        let places = carried
            .map(|carried| self.thread_places(carried.line, window, cx))
            .unwrap_or_default();
        let over = carried.and_then(|carried| {
            places
                .iter()
                .find(|(_, bounds)| bounds.contains(&carried.pointer))
                .map(|(place, _)| *place)
        });
        let has_panel = self.side_panel(cx).is_some();
        let with_room = (!has_panel)
            .then(|| self.with_side_room(window, cx))
            .flatten();
        let opens_room = over == Some(ThreadPlace::Side) && with_room.is_some();

        let target = |place: Option<ThreadPlace>| match place {
            Some(ThreadPlace::Pane { target, .. }) => Some(target),
            _ => None,
        };
        let was_over_panes = target(self.thread_places.over).is_some();
        if was_over_panes || target(over).is_some() {
            self.spaces_view
                .update(cx, |view, cx| view.set_target(target(over), cx));
        }

        let state = &mut self.thread_places;
        state.over = over;
        state.offered = places.iter().map(|(place, _)| *place).collect();
        state.thread = carried.and_then(|carried| carried.line.thread());
        state.came_up = carried.and(state.came_up.or(Some(now)));
        if has_panel {
            state.room = None;
        } else if let Some(room) = &mut state.room {
            room.turn(opens_room, now, cx);
            if let Some(thread) = state.thread {
                room.thread = thread;
            }
        } else if let (true, Some(thread)) = (opens_room, state.thread) {
            state.room = Some(SideRoom {
                thread,
                is_open: true,
                turned: (0., now),
            });
        }
        let room = state
            .room
            .as_ref()
            .map(|room| (room.is_open, room.shown(now, cx)));
        if let Some((is_open, shown)) = room
            && (!is_open || shown < 1.)
        {
            // Once more after it closed, too: the message box under the pointer is where it's
            // drawn only by then.
            window.request_animation_frame();
            if !is_open && shown <= 0. {
                state.room = None;
            }
        }
        if self.places_shown(cx) < 1. && carried.is_some() {
            window.request_animation_frame();
        }

        self.sidebar.update(cx, |sidebar, _| {
            sidebar.set_carried_place(over.map(ThreadPlace::does))
        });
        for (key, open) in self.open_threads.iter().chain(&self.panel_views) {
            if let ThreadView::Agent(view) = &open.view {
                let look = self.place_look(ThreadPlace::MessageBox(*key), cx);
                view.update(cx, |view, _| view.set_thread_place(look));
            }
        }
        let in_panes: Vec<_> = self
            .spaces_view
            .read(cx)
            .agent_views()
            .map(|(_, key, view)| (key, view.clone()))
            .collect();
        for (key, view) in in_panes {
            let look = self.place_look(ThreadPlace::MessageBox(key), cx);
            view.update(cx, |view, _| view.set_thread_place(look));
        }

        let fitted = widths.fit();
        match (with_room, room) {
            (Some(with_room), Some((_, shown))) => {
                let open = with_room.fit();
                Fitted {
                    sidebar: fitted.sidebar + (open.sidebar - fitted.sidebar) * shown,
                    changes: open.changes,
                }
            }
            _ => fitted,
        }
    }

    fn places_shown(&self, cx: &App) -> f32 {
        match self.thread_places.came_up {
            Some(came_up) if !cx.reduce_motion() => {
                eased_progress(came_up, cx.background_executor().now())
            }
            _ => 1.,
        }
    }

    fn place_look(&self, place: ThreadPlace, cx: &App) -> Option<PlaceLook> {
        self.thread_places
            .offered
            .contains(&place)
            .then(|| PlaceLook {
                is_over: self.thread_places.over == Some(place),
                shown: self.places_shown(cx),
            })
    }

    /// With nothing open beside the thread, the right side's outline while a thread is
    /// carried, and the room open there for one held over it.
    pub(super) fn render_closed_side(&self, width: Pixels, cx: &App) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let room = self.thread_places.room.as_ref();
        let shown = room.map_or(0., |room| room.shown(cx.background_executor().now(), cx));
        let room = room.map(|room| {
            div()
                .debug_selector(|| "side-room".into())
                .relative()
                .flex_none()
                .h_full()
                .w(width * shown)
                .overflow_hidden()
                .bg(colors.editor_background)
                // As wide as it will be all along, so nothing in it moves as it opens.
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .h_full()
                        .w(width)
                        .p(ROOM_MARGIN)
                        .border_l_1()
                        .border_color(colors.border)
                        .child(self.render_landing(room.thread, cx)),
                )
                .into_any_element()
        });
        let outline = self
            .place_look(ThreadPlace::Side, cx)
            .filter(|_| shown < 1.)
            .map(|look| {
                // The room takes over from it.
                let look = PlaceLook {
                    is_over: look.is_over && room.is_none(),
                    shown: look.shown * (1. - shown),
                };
                render_place(
                    ThreadPlace::Side.does(),
                    look,
                    colors.editor_background,
                    true,
                    cx,
                )
                .debug_selector(|| "side-drop".into())
                .absolute()
                .top(SIDE_OUTLINE_MARGIN)
                .bottom(SIDE_OUTLINE_MARGIN)
                .right(SIDE_OUTLINE_MARGIN)
                .w(SIDE_OUTLINE_WIDTH)
                .rounded(PLACE_RADIUS)
                .into_any_element()
            });
        room.into_iter().chain(outline).collect()
    }

    /// The open panel as a place: its outline, or with the thread over it, what lands there.
    pub(super) fn render_panel_place(&self, cx: &App) -> Option<AnyElement> {
        let look = self.place_look(ThreadPlace::Side, cx)?;
        let ground = cx.theme().colors().editor_background;
        let thread = self.thread_places.thread.filter(|_| look.is_over);
        let place = div()
            .debug_selector(|| "panel-thread-drop".into())
            .absolute()
            .inset_0()
            .p(SIDE_OUTLINE_MARGIN);
        Some(match thread {
            Some(thread) => place
                .bg(ground.opacity(0.82))
                .child(self.render_landing(thread, cx))
                .into_any_element(),
            None => place
                .child(
                    render_place(ThreadPlace::Side.does(), look, ground, false, cx)
                        .size_full()
                        .rounded(PLACE_RADIUS),
                )
                .into_any_element(),
        })
    }

    /// Where a thread will be once it's let go: its name, and what letting go does.
    fn render_landing(&self, key: ThreadKey, cx: &App) -> impl IntoElement {
        let accent = cx.theme().colors().text_accent;
        let thread = self.thread(key, cx);
        let name = thread.map(|thread| {
            h_flex()
                .min_w_0()
                .max_w_full()
                .px_3()
                .gap_2()
                .child(
                    div().flex_none().child(
                        thread_agent_icon(key.machine, &thread, Color::Default, cx)
                            .size(IconSize::Small),
                    ),
                )
                .child(
                    div().min_w_0().child(
                        Label::new(thread.title.clone())
                            .size(LabelSize::Custom(rems_from_px(13_f32)))
                            .truncate(),
                    ),
                )
        });
        v_flex()
            .debug_selector(|| "side-landing".into())
            .size_full()
            .items_center()
            .justify_center()
            .gap_1()
            .rounded(PLACE_RADIUS)
            .border(px(1.5))
            .border_color(accent.opacity(0.6))
            .bg(accent.opacity(0.08))
            .children(name)
            .child(
                Label::new(ThreadPlace::Side.does())
                    .size(LabelSize::Small)
                    .color(Color::Accent),
            )
    }

    /// A thread or terminal let go of out of the sidebar goes where the place under it says, if one is.
    pub(super) fn drop_carried_thread(
        &mut self,
        carried: CarriedThread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let place = self.place_at(carried.line, carried.pointer, window, cx);
        match (place, carried.line) {
            (Some(ThreadPlace::MessageBox(key)), SidebarLine::Thread(thread)) => {
                if let Some(view) = self.drawn_agent_view(key, cx) {
                    view.update(cx, |view, cx| view.take_dropped_thread(thread, window, cx));
                }
            }
            (Some(ThreadPlace::Side), SidebarLine::Thread(thread)) => {
                self.open_in_panel(PanelTab::thread(thread), window, cx)
            }
            (Some(ThreadPlace::Pane { target, .. }), line) => self
                .spaces_view
                .update(cx, |view, cx| view.drop_line(line, target, window, cx)),
            // No other place takes a terminal.
            (_, SidebarLine::Terminal(_)) | (None, _) => {}
        }
    }
}
