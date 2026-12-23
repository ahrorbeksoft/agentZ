//! What's held while a thread is dragged from the sidebar (`design/small-and-wide`, topics 27
//! and 31): the card, raised, in the list, which shrinks into a small label beside the pointer
//! as it leaves the sidebar, and grows back as it returns. The label names what letting go
//! would do there, and fades where it's let go.

use std::cell::Cell;
use std::rc::Rc;
use web_time::Instant;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, BoxShadow, ContentMask, Context, Point, Size, Window,
    canvas, deferred,
};
use ui::prelude::*;

use super::drag::{DragSection, DropVerb, ThreadDrag};
use super::parts::thread_agent_icon;
use super::{Shelf, Sidebar};
use crate::controls::AgentIcon;
use crate::machines::ThreadKey;
use crate::slide_drag::eased_progress;
use crate::thread_terminals::{ThreadTerminalKey, thread_terminal};

/// How opaque the held card's place in the list is while it's carried outside.
pub(super) const GHOST_OPACITY: f32 = 0.35;
/// The label is this far right of the pointer and below it.
const LABEL_OFFSET: Pixels = px(16.);
/// The nearest the label comes to the window's edges.
const LABEL_MARGIN: Pixels = px(8.);
const LABEL_HEIGHT: Pixels = px(34.);
const LABEL_RADIUS: Pixels = px(9.);
/// The widest the title gets before it's cut short.
const LABEL_TITLE_WIDTH: Pixels = px(220.);
const CARD_RADIUS: Pixels = px(6.);

/// What can be dragged out of the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarLine {
    /// A thread's card or row, or the line of a subthread or chat under one.
    Thread(ThreadKey),
    /// The line of a thread's terminal, which only a workspace's panes take.
    Terminal(ThreadTerminalKey),
}

impl SidebarLine {
    pub(crate) fn thread(self) -> Option<ThreadKey> {
        match self {
            Self::Thread(thread) => Some(thread),
            Self::Terminal(_) => None,
        }
    }
}

/// A thread card, archived row or line under a card being dragged. The sidebar draws it (`ThreadDrag`), so
/// nothing is drawn under the pointer by GPUI.
#[derive(Clone)]
pub(crate) struct DraggedThread {
    pub(crate) line: SidebarLine,
    /// Where the pointer last was over a place outside the sidebar that takes it.
    pub(super) over_place: Rc<Cell<Option<Point<Pixels>>>>,
}

impl DraggedThread {
    pub(super) fn new(line: SidebarLine) -> Self {
        Self {
            line,
            over_place: Rc::default(),
        }
    }

    /// The pointer is at `pointer`, over a place that takes the thread: there, near the
    /// sidebar's edge, the place has it, and the sidebar lets it go.
    pub(crate) fn held_over_place(&self, pointer: Point<Pixels>) {
        self.over_place.set(Some(pointer));
    }
}

impl Render for DraggedThread {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// What's held, as it turns from the card into the label and back.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct HeldShape {
    is_label: bool,
    /// How much of a label it was as it last turned, and when.
    turned: Option<(f32, Instant)>,
}

impl HeldShape {
    pub(super) fn turn(&mut self, is_label: bool, now: Instant) {
        if is_label != self.is_label {
            self.turned = Some((self.label_at(now), now));
            self.is_label = is_label;
        }
    }

    fn label_at(&self, now: Instant) -> f32 {
        let end = if self.is_label { 1. } else { 0. };
        self.turned.map_or(end, |(from, turned)| {
            from + (end - from) * eased_progress(turned, now)
        })
    }

    /// How much of a label it is at `now`: 0 the card, 1 the label. With reduced motion it's
    /// one or the other.
    pub(super) fn label(&self, now: Instant, cx: &App) -> f32 {
        if cx.reduce_motion() {
            return if self.is_label { 1. } else { 0. };
        }
        self.label_at(now)
    }
}

/// The label of what was let go, fading where it was.
pub(super) struct FadingLabel {
    line: SidebarLine,
    pointer: Point<Pixels>,
    does: Option<&'static str>,
    started: Instant,
}

fn between(from: Pixels, to: Pixels, progress: f32) -> Pixels {
    from + (to - from) * progress
}

/// Beside the pointer, and all of it in the window.
fn label_origin(
    pointer: Point<Pixels>,
    label: Size<Pixels>,
    window: Size<Pixels>,
) -> Point<Pixels> {
    let fit = |start: Pixels, length: Pixels, room: Pixels| {
        (start + LABEL_OFFSET)
            .min(room - LABEL_MARGIN - length)
            .max(LABEL_MARGIN)
    };
    gpui::point(
        fit(pointer.x, label.width, window.width),
        fit(pointer.y, label.height, window.height),
    )
}

/// What's held is raised: opaque in the selected row's color, outlined, with a shadow.
fn render_raised_surface(radius: Pixels, opacity: f32, cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    // Lighter on a light theme, as the ui crate's elevations are.
    let shadow = if cx.theme().appearance().is_light() {
        0.16
    } else {
        0.45
    };
    div()
        .debug_selector(|| "held-thread".into())
        .size_full()
        .opacity(opacity)
        .rounded(radius)
        .bg(colors.panel_background)
        .shadow(vec![
            BoxShadow::new(px(0.), px(10.), gpui::black().opacity(shadow)).blur_radius(px(26.)),
        ])
        .child(
            div()
                .size_full()
                .rounded(radius)
                .border_1()
                .border_color(colors.border)
                .bg(colors.ghost_element_selected),
        )
}

impl Sidebar {
    /// What letting go of the thread carried outside does there, which its label says, or
    /// nothing where no place takes it. The shell tells it before the sidebar draws.
    pub(crate) fn set_carried_place(&mut self, does: Option<&'static str>) {
        self.carried_place = does;
    }

    pub(super) fn fade_label(&mut self, line: SidebarLine, pointer: Point<Pixels>, now: Instant) {
        self.fading_label = Some(FadingLabel {
            line,
            pointer,
            does: self.carried_place.take(),
            started: now,
        });
    }

    /// How opaque a card or row in the list is: one just carried outside comes back from
    /// faint as its label fades.
    pub(super) fn returning_opacity(&self, key: ThreadKey, cx: &App) -> f32 {
        self.fading_label
            .as_ref()
            .filter(|label| label.line == SidebarLine::Thread(key) && !cx.reduce_motion())
            .map_or(1., |label| {
                let faded = eased_progress(label.started, cx.background_executor().now());
                GHOST_OPACITY + (1. - GHOST_OPACITY) * faded
            })
    }

    /// The held thread's agent and title, or the terminal's name, and what letting go would do.
    fn render_held_label(
        &self,
        line: SidebarLine,
        does: Option<&'static str>,
        opacity: f32,
        cx: &App,
    ) -> Option<AnyElement> {
        let key = match line {
            SidebarLine::Thread(key) => key,
            SidebarLine::Terminal(ThreadTerminalKey { thread, number }) => {
                let store = self.store(thread.machine, cx)?;
                let name = thread_terminal(store.read(cx), thread.thread, number).name();
                let icon = Icon::new(IconName::Terminal).color(Color::Muted).into();
                return Some(render_held_label(icon, name, does, opacity, cx));
            }
        };
        let store = self.store(key.machine, cx)?;
        let store = store.read(cx);
        let thread = store.thread(key.thread)?;
        // As its card names it.
        let title = store
            .terminal_agent(key.thread)
            .filter(|_| !thread.has_custom_title)
            .map(SharedString::from)
            .unwrap_or_else(|| thread.title.clone().into());
        let icon = thread_agent_icon(key.machine, thread, Color::Default, cx);
        Some(render_held_label(icon, title, does, opacity, cx))
    }

    /// The card or row held in the list, saying what letting go does there, and its bounds.
    fn render_held_card(
        &self,
        drag: &ThreadDrag,
        opacity: f32,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Bounds<Pixels>)> {
        let store = self.store(drag.thread.machine, cx)?;
        let thread = store.read(cx).thread(drag.thread.thread)?.clone();
        let verb: Option<DropVerb> = drag.verb();
        // A card sits in the space around it, and an archived row fills its own.
        let (content, inset) = if drag.from == DragSection::Archived {
            (
                self.render_slim_row(&store, thread, Shelf::Archived, Some(verb), cx),
                px(0.),
            )
        } else {
            let project = store.read(cx).project(thread.project_id).cloned();
            (
                self.render_thread_card(&store, thread, project, Some(verb), None, cx),
                px(2.),
            )
        };
        let now = cx.background_executor().now();
        let list = self.thread_list.viewport_bounds();
        let top = drag.raised_top(self.thread_list_offset(), list, now, cx);
        let bounds = Bounds::new(
            gpui::point(drag.left, top + inset),
            gpui::size(drag.width, drag.height - inset * 2.),
        );
        Some((
            div()
                .w(drag.width)
                .opacity(opacity)
                .child(content)
                .into_any_element(),
            bounds,
        ))
    }

    /// What's held, over everything: the raised card, the label, or one turning into the
    /// other. Let go outside, the label fades.
    pub(super) fn render_held_thread(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let now = cx.background_executor().now();
        if let Some(label) = &self.fading_label {
            let faded = eased_progress(label.started, now);
            if faded >= 1. || cx.reduce_motion() {
                self.fading_label = None;
            } else if self.thread_drag.is_none() && self.held_sub_row.is_none() {
                window.request_animation_frame();
                let (pointer, opacity) = (label.pointer, 1. - faded);
                let content = self.render_held_label(label.line, label.does, opacity, cx)?;
                return Some(render_held(None, Some(content), pointer, 1., opacity, cx));
            }
        }
        if let Some(held) = &self.held_sub_row {
            let does = self.carried_place.filter(|_| held.is_outside);
            let content = self.render_held_label(held.dragged.line, does, 1., cx)?;
            return Some(render_held(None, Some(content), held.pointer, 1., 1., cx));
        }
        let drag = self.thread_drag.as_ref()?;
        let pointer = drag.pointer;
        let label = drag.shape.label(now, cx);
        if drag.shape.is_label && label < 1. || !drag.shape.is_label && label > 0. {
            window.request_animation_frame();
        }
        // One gives way to the other halfway.
        let card = (label < 0.5)
            .then(|| self.render_held_card(drag, 1. - label * 2., cx))
            .flatten();
        let from = match &card {
            Some((_, bounds)) => Some(*bounds),
            None if label < 1. => self
                .render_held_card(drag, 0., cx)
                .map(|(_, bounds)| bounds),
            None => None,
        };
        let content = (label > 0.)
            .then(|| {
                self.render_held_label(
                    SidebarLine::Thread(drag.thread),
                    self.carried_place,
                    (label * 2. - 1.).max(0.),
                    cx,
                )
            })
            .flatten();
        Some(render_held(
            from.map(|bounds| (card.map(|(card, _)| card), bounds)),
            content,
            pointer,
            label,
            1.,
            cx,
        ))
    }
}

/// What's held, named, and what letting go of it would do.
pub(crate) fn render_held_label(
    icon: AgentIcon,
    title: SharedString,
    does: Option<&'static str>,
    opacity: f32,
    cx: &App,
) -> AnyElement {
    let text_size = LabelSize::Custom(rems_from_px(13_f32));
    h_flex()
        .debug_selector(|| "held-thread-label".into())
        .opacity(opacity)
        .h(LABEL_HEIGHT)
        .flex_none()
        .pl(px(10.))
        .pr(px(12.))
        .gap_2()
        .whitespace_nowrap()
        .child(div().flex_none().child(icon.size(IconSize::Small)))
        .child(
            div()
                .max_w(LABEL_TITLE_WIDTH)
                .child(Label::new(title).size(text_size).truncate()),
        )
        .when_some(does, |label, does| {
            label.child(
                div()
                    .debug_selector(move || format!("held-thread-does-{does}"))
                    .flex_none()
                    .pl_2()
                    .border_l_1()
                    .border_color(cx.theme().colors().border)
                    .child(Label::new(does).size(text_size).color(Color::Accent)),
            )
        })
        .into_any_element()
}

/// A held thing's label beside the pointer, over everything: a workspace's panes and tabs are
/// held as a thread is.
pub(crate) fn render_carried_label(
    label: AnyElement,
    pointer: Point<Pixels>,
    cx: &App,
) -> AnyElement {
    render_held(None, Some(label), pointer, 1., 1., cx)
}

/// Draws the card at its bounds, the label beside the pointer, or, `progress` of the way from
/// one to the other, a surface between them with what there is of each.
fn render_held(
    card: Option<(Option<AnyElement>, Bounds<Pixels>)>,
    label: Option<AnyElement>,
    pointer: Point<Pixels>,
    progress: f32,
    opacity: f32,
    cx: &App,
) -> AnyElement {
    let radius = between(CARD_RADIUS, LABEL_RADIUS, progress);
    let mut surface = render_raised_surface(radius, opacity, cx).into_any_element();
    let (mut card, card_bounds) = match card {
        Some((card, bounds)) => (card, Some(bounds)),
        None => (None, None),
    };
    let mut label = label;
    deferred(
        canvas(
            move |_, window, cx| {
                let label_bounds = label.as_mut().map(|label| {
                    let size = label.layout_as_root(AvailableSpace::min_size(), window, cx);
                    Bounds::new(label_origin(pointer, size, window.viewport_size()), size)
                });
                let bounds = match (card_bounds, label_bounds) {
                    (Some(card), Some(label)) => Bounds::new(
                        gpui::point(
                            between(card.left(), label.left(), progress),
                            between(card.top(), label.top(), progress),
                        ),
                        gpui::size(
                            between(card.size.width, label.size.width, progress),
                            between(card.size.height, label.size.height, progress),
                        ),
                    ),
                    (Some(bounds), None) | (None, Some(bounds)) => bounds,
                    (None, None) => Bounds::default(),
                };
                surface.prepaint_as_root(
                    bounds.origin,
                    bounds.size.map(AvailableSpace::Definite),
                    window,
                    cx,
                );
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    if let Some(card) = card.as_mut() {
                        card.prepaint_as_root(
                            bounds.origin,
                            AvailableSpace::min_size(),
                            window,
                            cx,
                        );
                    }
                    if let Some(label) = label.as_mut() {
                        label.prepaint_at(bounds.origin, window, cx);
                    }
                });
                (surface, card, label, bounds)
            },
            |_, (mut surface, card, label, bounds), window, cx| {
                surface.paint(window, cx);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for mut content in card.into_iter().chain(label) {
                        content.paint(window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_0(),
    )
    .with_priority(2)
    .into_any_element()
}

/// What letting go of a dragged thread does, in the accent, in place of its time or state.
pub(super) fn render_drop_badge(verb: DropVerb, cx: &App) -> AnyElement {
    let accent = Color::Accent.color(cx);
    h_flex()
        .debug_selector(move || format!("drop-badge-{}", verb.label()))
        .flex_none()
        .h_5()
        .px_1p5()
        .gap_1()
        .rounded_sm()
        .border_1()
        .border_color(accent.opacity(0.4))
        .bg(accent.opacity(0.1))
        .child(
            Icon::new(verb.icon())
                .size(IconSize::XSmall)
                .color(Color::Accent),
        )
        .child(
            Label::new(verb.label())
                .size(LabelSize::Small)
                .weight(gpui::FontWeight::MEDIUM)
                .color(Color::Accent),
        )
        .into_any_element()
}
