//! Where something held can go in the workspace (`design/small-and-wide`, topic 21 A): a
//! thread from the sidebar, a pane held by its header, or a tab. Over a pane's middle it opens
//! there, in place of what's there, near an edge it splits there, and the tab bar takes it as
//! a tab. The label in the hand says which, and the half it would take lights up.

use agentz_protocol::layout::{NavDirection, PaneId};
use agentz_protocol::spaces::{PanePlace, SpaceRequest};
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DragMoveEvent, Pixels, Point, ScrollHandle,
    Window, canvas,
};
use ui::prelude::*;

use super::items::PaneItem;
use super::requests::running_program;
use super::{PaneKey, SpaceKey, SpacesView};
use crate::agent_view::TOOLBAR_HEIGHT;
use crate::sidebar::{SidebarLine, render_carried_label, render_held_label};

/// How near a pane's edge something held splits it there, as a share of the pane.
const EDGE_SHARE: f32 = 0.25;
/// The least a split leaves of a pane, across and down.
const MIN_PANE_WIDTH: Pixels = px(320.);
const MIN_PANE_HEIGHT: Pixels = px(160.);

/// A pane held by its header or its tab. The view draws the label at the pointer
/// (`HeldPane`), so GPUI draws nothing for it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct DraggedPane(pub(super) PaneKey);

impl Render for DraggedPane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// The pane held, and where the pointer has it.
#[derive(Clone, Copy)]
pub(super) struct HeldPane {
    pub(super) pane: PaneKey,
    pub(super) pointer: Point<Pixels>,
}

/// Where a pane was last drawn, and how many tabs it has when they're its own.
pub(super) struct PaneBounds {
    pub(super) bounds: Bounds<Pixels>,
    /// Its tabs' scroll and count.
    tabs: Option<(ScrollHandle, usize)>,
    pane: PaneId,
}

/// Where something held would go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PaneTarget {
    /// Among the tabs at the top, a tab of its own.
    Bar(usize),
    /// Beside a pane, on that side.
    Split(PaneId, NavDirection),
    /// In a pane, in place of what it shows, or the two swap.
    Middle(PaneId),
    /// Among a pane's own tabs.
    With(PaneId, usize),
    /// With no workspace, in one made for it.
    NewSpace,
}

/// A place that takes what's held, and what letting go there does.
pub(crate) struct PanePlaceOffer {
    pub(crate) target: PaneTarget,
    pub(crate) does: &'static str,
    pub(crate) bounds: Bounds<Pixels>,
}

/// What's held.
#[derive(Clone)]
enum Held {
    /// Something without a pane here.
    Item(PaneItem),
    Pane(PaneKey),
}

/// The side of a pane `position` is nearest, or none in its middle: herdr's thirds, which the
/// tabbed panel's tabs go by.
pub(crate) fn pane_drop_edge(
    bounds: Bounds<Pixels>,
    position: Point<Pixels>,
) -> Option<NavDirection> {
    let x = (position.x - bounds.left()) / bounds.size.width;
    let y = (position.y - bounds.top()) / bounds.size.height;
    if y < 1. / 3. {
        Some(NavDirection::Up)
    } else if y >= 2. / 3. {
        Some(NavDirection::Down)
    } else if x < 1. / 3. {
        Some(NavDirection::Left)
    } else if x >= 2. / 3. {
        Some(NavDirection::Right)
    } else {
        None
    }
}

/// The strip of a pane along that side.
fn part(bounds: Bounds<Pixels>, edge: NavDirection, share: f32) -> Bounds<Pixels> {
    let (mut origin, mut size) = (bounds.origin, bounds.size);
    match edge {
        NavDirection::Left => size.width = bounds.size.width * share,
        NavDirection::Right => {
            size.width = bounds.size.width * share;
            origin.x = bounds.right() - size.width;
        }
        NavDirection::Up => size.height = bounds.size.height * share,
        NavDirection::Down => {
            size.height = bounds.size.height * share;
            origin.y = bounds.bottom() - size.height;
        }
    }
    Bounds { origin, size }
}

/// Where a tab goes in among a bar's tabs, by the halves of those there.
fn gaps(tabs: &ScrollHandle, count: usize, bar: Bounds<Pixels>) -> Vec<(usize, Bounds<Pixels>)> {
    let offset = tabs.offset().x;
    let mut left = bar.left();
    let mut gaps = Vec::new();
    for index in 0..count {
        let Some(tab) = tabs.bounds_for_item(index) else {
            continue;
        };
        let middle = (tab.center().x + offset).clamp(left, bar.right());
        gaps.push((
            index,
            Bounds::from_corners(
                gpui::point(left, bar.top()),
                gpui::point(middle, bar.bottom()),
            ),
        ));
        left = middle;
    }
    gaps.push((
        count,
        Bounds::from_corners(gpui::point(left, bar.top()), bar.bottom_right()),
    ));
    gaps
}

impl SpacesView {
    /// Notes where a pane is drawn, for what's dropped on it.
    pub(super) fn measure_pane(
        &self,
        place: PaneId,
        pane: PaneId,
        tabs: Option<(ScrollHandle, usize)>,
    ) -> impl IntoElement {
        let panes = self.pane_bounds.clone();
        canvas(
            move |bounds, _, _| {
                panes
                    .borrow_mut()
                    .insert(place, PaneBounds { bounds, tabs, pane });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// Every place here that takes a thread or terminal held from the sidebar, the one on top
    /// first. One that has a pane already moves with it.
    pub(crate) fn places_for_line(&self, line: SidebarLine, cx: &App) -> Vec<PanePlaceOffer> {
        self.places_for(&self.held_line(line, cx), cx)
    }

    fn held_line(&self, line: SidebarLine, cx: &App) -> Held {
        let machine = self.active_space.map(|space| space.machine);
        let item = match line {
            SidebarLine::Thread(thread) => PaneItem::Thread(thread),
            SidebarLine::Terminal(terminal) => PaneItem::ThreadTerminal(terminal),
        };
        self.pane_with(&item, cx)
            // Another machine's workspace keeps its pane: panes don't go between servers.
            .filter(|pane| Some(pane.machine) == machine)
            .map_or(Held::Item(item), Held::Pane)
    }

    fn places_for(&self, held: &Held, cx: &App) -> Vec<PanePlaceOffer> {
        let mut places = Vec::new();
        let Some((_, space, tab_key)) = self.visible_tab(cx) else {
            if let Some(bounds) = self.bar_bounds.get() {
                places.push(PanePlaceOffer {
                    target: PaneTarget::NewSpace,
                    does: "Open Here",
                    bounds,
                });
            }
            return places;
        };
        let held_pane = match held {
            Held::Pane(pane) => Some(*pane),
            Held::Item(_) => None,
        };
        let held_tab = held_pane
            .and_then(|pane| self.find_pane(pane, cx))
            .map(|(_, tab, _)| tab);
        // A pane alone in its tab is a tab already.
        let is_alone = held_tab
            .and_then(|tab| space.tabs.iter().find(|other| other.id == tab))
            .is_some_and(|tab| tab.panes.len() == 1);
        if let Some(bar) = self.bar_bounds.get().filter(|_| !is_alone) {
            places.extend(
                gaps(&self.tab_scroll, space.tabs.len(), bar)
                    .into_iter()
                    .map(|(index, bounds)| PanePlaceOffer {
                        target: PaneTarget::Bar(index),
                        does: "New Tab",
                        bounds,
                    }),
            );
        }
        for pane in self.pane_bounds.borrow().values() {
            let key = PaneKey {
                machine: tab_key.machine,
                pane: pane.pane,
            };
            let is_held = held_pane == Some(key);
            let count = pane.tabs.as_ref().map_or(1, |(_, count)| *count);
            // Nothing is offered to itself alone in its pane.
            if is_held && count == 1 {
                continue;
            }
            if let Some((tabs, count)) = &pane.tabs {
                let mut bar = pane.bounds;
                bar.size.height = TOOLBAR_HEIGHT;
                places.extend(gaps(tabs, *count, bar).into_iter().map(|(index, bounds)| {
                    PanePlaceOffer {
                        target: PaneTarget::With(pane.pane, index),
                        does: if held_pane.is_some() {
                            "Move Tab"
                        } else {
                            "New Tab"
                        },
                        bounds,
                    }
                }));
            }
            let size = pane.bounds.size;
            let edges = [
                (NavDirection::Left, "Split Left"),
                (NavDirection::Right, "Split Right"),
                (NavDirection::Up, "Split Up"),
                (NavDirection::Down, "Split Down"),
            ];
            for (edge, does) in edges {
                let fits = match edge {
                    NavDirection::Left | NavDirection::Right => size.width >= MIN_PANE_WIDTH * 2.,
                    NavDirection::Up | NavDirection::Down => size.height >= MIN_PANE_HEIGHT * 2.,
                };
                if fits {
                    places.push(PanePlaceOffer {
                        target: PaneTarget::Split(pane.pane, edge),
                        does,
                        bounds: part(pane.bounds, edge, EDGE_SHARE),
                    });
                }
            }
            if is_held {
                continue;
            }
            let (target, does) = match &pane.tabs {
                Some((_, count)) => (
                    PaneTarget::With(pane.pane, *count),
                    if held_pane.is_some() {
                        "Move Here"
                    } else {
                        "New Tab"
                    },
                ),
                None if held_tab == Some(tab_key.tab) => (PaneTarget::Middle(pane.pane), "Swap"),
                None => (PaneTarget::Middle(pane.pane), "Open Here"),
            };
            places.push(PanePlaceOffer {
                target,
                does,
                bounds: pane.bounds,
            });
        }
        places
    }

    /// Lights up where what's held would go.
    pub(crate) fn set_target(&mut self, target: Option<PaneTarget>, cx: &mut Context<Self>) {
        if self.target != target {
            self.target = target;
            cx.notify();
        }
    }

    /// The pointer moved with a pane held by its header or its tab.
    pub(super) fn held_pane_moved(
        &mut self,
        event: &DragMoveEvent<DraggedPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
        self.held_pane = Some(HeldPane {
            pane: event.drag(cx).0,
            pointer: event.event.position,
        });
        self.aim_held_pane(cx);
    }

    pub(super) fn aim_held_pane(&mut self, cx: &mut Context<Self>) {
        self.target = self.held_offer(cx).map(|offer| offer.target);
        cx.notify();
    }

    fn held_offer(&self, cx: &App) -> Option<PanePlaceOffer> {
        let held = self.held_pane?;
        self.places_for(&Held::Pane(held.pane), cx)
            .into_iter()
            .find(|offer| offer.bounds.contains(&held.pointer))
    }

    pub(super) fn drop_held_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.held_offer(cx).map(|offer| offer.target);
        self.target = None;
        if let Some((held, target)) = self.held_pane.take().zip(target) {
            self.let_go(Held::Pane(held.pane), target, window, cx);
        }
        cx.notify();
    }

    /// Escape puts back what's held: letting go of the mouse then does nothing.
    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        self.held_pane = None;
        self.tab_drag = None;
        self.target = None;
        // A border goes back too, unless it was let go already.
        self.split_override = self
            .split_override
            .take()
            .filter(|split| split.dropped.is_some());
        cx.notify();
    }

    /// A thread or terminal held from the sidebar goes where it was let go.
    pub(crate) fn drop_line(
        &mut self,
        line: SidebarLine,
        target: PaneTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.target = None;
        self.let_go(self.held_line(line, cx), target, window, cx);
    }

    fn let_go(
        &mut self,
        held: Held,
        target: PaneTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(SpaceKey { machine, space }) = self.active_space else {
            if let Held::Item(item) = held {
                self.open_item(item, window, cx);
            }
            return;
        };
        let at = match target {
            PaneTarget::NewSpace => return,
            PaneTarget::Bar(index) => PanePlace::Tab {
                space,
                index: Some(index),
            },
            PaneTarget::Split(target, edge) => PanePlace::Beside { target, edge },
            PaneTarget::With(target, index) => PanePlace::With {
                target,
                index: Some(self.index_without(&held, target, index, cx)),
            },
            PaneTarget::Middle(target) => {
                let target_key = PaneKey {
                    machine,
                    pane: target,
                };
                let Some((_, target_tab, pane)) = self.find_pane(target_key, cx) else {
                    return;
                };
                if let Held::Pane(held) = &held
                    && self.find_pane(*held, cx).map(|(_, tab, _)| tab) == Some(target_tab)
                {
                    self.send(machine, SpaceRequest::SwapPanes(held.pane, target), cx);
                    self.focus_pane(*held, window, cx);
                    return;
                }
                // What it takes the place of ends, so a program there is asked about, as
                // closing its pane does.
                if let Some(program) = running_program(&pane) {
                    self.confirm_close(
                        format!("Close “{program}”?"),
                        "It's still running, and opening something in its place ends it."
                            .to_string(),
                        move |this, window, cx| {
                            this.put_held(
                                held.clone(),
                                machine,
                                PanePlace::InPlaceOf(target),
                                window,
                                cx,
                            )
                        },
                        window,
                        cx,
                    );
                    return;
                }
                PanePlace::InPlaceOf(target)
            }
        };
        self.put_held(held, machine, at, window, cx);
    }

    fn put_held(
        &mut self,
        held: Held,
        machine: crate::machines::MachineId,
        at: PanePlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match held {
            Held::Item(item) => self.open_at(machine, &item, at, window, cx),
            Held::Pane(pane) => self.request(
                machine,
                SpaceRequest::MovePane {
                    pane: pane.pane,
                    to: at,
                },
                window,
                cx,
            ),
        }
    }

    /// The tabs' order the server puts a held one into is without it.
    fn index_without(&self, held: &Held, target: PaneId, index: usize, cx: &App) -> usize {
        let Held::Pane(held) = held else {
            return index;
        };
        let own = self
            .find_pane(
                PaneKey {
                    machine: held.machine,
                    pane: target,
                },
                cx,
            )
            .and_then(|(space, tab, pane)| {
                let tab = space.tabs.iter().find(|other| other.id == tab)?;
                tab.sharing(pane.place())
                    .position(|sharing| sharing.id == held.pane)
            });
        if own.is_some_and(|own| own < index) {
            index - 1
        } else {
            index
        }
    }

    /// The part of a pane that lights up while something's held over it.
    pub(super) fn render_target(&self, pane: PaneId, cx: &App) -> Option<AnyElement> {
        let accent = cx.theme().colors().text_accent;
        let light = div()
            .debug_selector(|| "pane-target".into())
            .absolute()
            .bg(accent.opacity(0.14))
            .border(px(1.5))
            .border_color(accent.opacity(0.75));
        let light = match self.target? {
            PaneTarget::Split(target, edge) if target == pane => match edge {
                NavDirection::Left => light.top_0().bottom_0().left_0().w_1_2(),
                NavDirection::Right => light.top_0().bottom_0().right_0().w_1_2(),
                NavDirection::Up => light.top_0().left_0().right_0().h_1_2(),
                NavDirection::Down => light.bottom_0().left_0().right_0().h_1_2(),
            },
            PaneTarget::Middle(target) if target == pane => light.inset_0(),
            // Among its tabs, a line says where; past the last, it's the pane that takes it.
            PaneTarget::With(target, index)
                if target == pane
                    && self.pane_bounds.borrow().values().any(|drawn| {
                        drawn.pane == pane
                            && drawn
                                .tabs
                                .as_ref()
                                .is_some_and(|(_, count)| *count == index)
                    }) =>
            {
                light.inset_0()
            }
            _ => return None,
        };
        Some(light.into_any_element())
    }

    /// What's held by a header or a tab: a label beside the pointer, as a sidebar's thread is.
    pub(super) fn render_held_label(
        &self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let held = self.held_pane?;
        let (_, _, pane) = self.find_pane(held.pane, cx)?;
        let title = self.pane_title(held.pane, &pane, Color::Default, cx);
        let does = self.held_offer(cx).map(|offer| offer.does);
        let label = render_held_label(title.icon, title.title, does, 1., cx);
        Some(render_carried_label(label, held.pointer, cx))
    }
}
