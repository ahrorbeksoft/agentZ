//! A line of boxed tabs with a few buttons at its end (`design/small-and-wide`, topic 5 B;
//! `design/december-29`, topic 8 A): the tabbed panel's bar.
//!
//! Every tab has its icon, its state's mark at the icon's corner, its title and room for a ×,
//! which a middle click does too (but the one of the panel's own thread). In a bar too narrow
//! for them all the longest titles give way first, down to as wide as the next one, so a short
//! title is cut only once every other is as short, and none below what a few words need.
//! Narrower than that the bar scrolls, its ends fading where there's more, and a button lists
//! all its tabs. What's drawn first knows the bar's width, so a tab just selected is in view at
//! once ([`render_strip`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Background, BoxShadow, ClickEvent, Div, Entity, Hsla, Interactivity,
    ScrollHandle, Stateful, TextRun, Window, container_query, linear_color_stop, linear_gradient,
    point,
};
use ui::{ContextMenu, Tooltip, prelude::*, right_click_menu};

use crate::followed_tab::Follow;
use crate::project_store::ThreadStatus;
use crate::slide_drag::raised_shadow_opacity;
use crate::status_marks::CornerMark;
use crate::subthread_state::{SubthreadMark, SubthreadState};
use crate::top_row::holds_press;

/// As tall as the thread's header beside it.
pub(crate) const TAB_LINE_HEIGHT: Pixels = px(40.);
/// A tab's right border.
const BORDER: Pixels = px(1.);
/// The button that lists the tabs, and what's between two buttons.
pub(crate) const LIST_BUTTON_WIDTH: f32 = 22.;
const BUTTON_GAP: Pixels = px(2.);

/// A tab's measures, which follow the text size.
struct Sizes {
    /// Before the icon, and after a title that has no × after it.
    side: Pixels,
    icon: Pixels,
    /// Between the icon and the title.
    gap: Pixels,
    /// Before the ×, the × and after it.
    close_gap: Pixels,
    close: Pixels,
    close_side: Pixels,
    /// The least a tab gets with a long title, and the most.
    least: Pixels,
    most: Pixels,
    /// The same for the thread's own.
    own_least: Pixels,
    own_most: Pixels,
    /// What's left of the bar beside the selected one.
    beside_selected: Pixels,
    /// How much of the next tab shows beside the selected one.
    peek: Pixels,
    /// The fade at an end of the bar, and the one over a cut title's end, under its ×.
    fade: Pixels,
    title_fade: Pixels,
    list_button: Pixels,
}

impl Sizes {
    fn of(window: &Window) -> Self {
        let size = |size: f32| rems_from_px(size).to_pixels(window.rem_size());
        Self {
            side: size(12.),
            icon: size(14.),
            gap: size(10.),
            close_gap: size(7.),
            close: size(16.),
            close_side: size(8.),
            least: size(128.),
            most: size(220.),
            own_least: size(240.),
            own_most: size(360.),
            beside_selected: size(32.),
            peek: size(30.),
            fade: size(28.),
            title_fade: size(52.),
            list_button: size(LIST_BUTTON_WIDTH) + BUTTON_GAP,
        }
    }

    /// What a tab that closes keeps after its title.
    fn close_room(&self) -> Pixels {
        self.close_gap + self.close + self.close_side
    }
}

type MenuBuilder = Box<dyn Fn(&mut Window, &mut App) -> Entity<ContextMenu>>;
type CloseHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One tab of a [`TabLine`]. Clicks, drags and tooltips go on it as on any element.
#[derive(IntoElement)]
pub(crate) struct LineTab {
    id: ElementId,
    /// Names its parts for tests: `<name>`, `<name>-icon` and `<name>-close`.
    name: SharedString,
    body: Stateful<Div>,
    icon: Icon,
    /// The mark at its icon's corner.
    state: Option<ThreadStatus>,
    /// How a subthread stands: its icon has that mark, in place of the state's.
    subthread: Option<SubthreadState>,
    title: SharedString,
    is_selected: bool,
    /// How far from its place it's drawn, while it slides over for a dragged one.
    offset: Pixels,
    /// Its place in the bar, kept empty while it's held above it.
    is_held: bool,
    /// Its width while it's held above the bar.
    raised: Option<Pixels>,
    /// Its width in the bar, once that's known.
    width: Pixels,
    on_close: Option<CloseHandler>,
    menu: Option<MenuBuilder>,
}

impl LineTab {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        icon: Icon,
        title: impl Into<SharedString>,
    ) -> Self {
        let id = id.into();
        Self {
            body: div().id(id.clone()),
            id,
            name: name.into(),
            icon,
            state: None,
            subthread: None,
            title: title.into(),
            is_selected: false,
            offset: px(0.),
            is_held: false,
            raised: None,
            width: px(0.),
            on_close: None,
            menu: None,
        }
    }

    pub(crate) fn state(mut self, state: Option<ThreadStatus>) -> Self {
        self.state = state;
        self
    }

    pub(crate) fn subthread(mut self, state: Option<SubthreadState>) -> Self {
        self.subthread = state;
        self
    }

    pub(crate) fn offset(mut self, offset: Pixels) -> Self {
        self.offset = offset;
        self
    }

    pub(crate) fn held(mut self) -> Self {
        self.is_held = true;
        self
    }

    /// As it's drawn above the bar while dragged.
    pub(crate) fn raised(mut self, width: Pixels) -> Self {
        self.raised = Some(width);
        self
    }

    pub(crate) fn on_close(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Its right-click menu.
    pub(crate) fn menu(
        mut self,
        menu: impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static,
    ) -> Self {
        self.menu = Some(Box::new(menu));
        self
    }
}

impl InteractiveElement for LineTab {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.body.interactivity()
    }
}

impl StatefulInteractiveElement for LineTab {}

impl Toggleable for LineTab {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.is_selected = selected;
        self
    }
}

/// How wide the whole title is, on one line.
fn title_width(title: &SharedString, size: Rems, window: &Window) -> Pixels {
    let style = window.text_style();
    let size = size.to_pixels(window.rem_size());
    // A title is one line, whatever a thread's says.
    let title: SharedString = if title.contains('\n') {
        title.replace('\n', " ").into()
    } else {
        title.clone()
    };
    let run = TextRun {
        len: title.len(),
        font: style.font(),
        color: style.color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(title, size, &[run], None)
        .width()
}

fn title_size() -> Rems {
    rems_from_px(13_f32)
}

/// An icon with its state's mark at the corner, as a tab has it: for a subthread the mark of how
/// it stands. The mark is cut out of the icon in `background`.
pub(crate) fn render_tab_icon(
    icon: Icon,
    state: Option<ThreadStatus>,
    subthread: Option<SubthreadState>,
    background: Hsla,
    name: &str,
) -> Div {
    let slot = div()
        .relative()
        .flex_none()
        .size(rems_from_px(14_f32))
        .flex()
        .items_center()
        .justify_center();
    match subthread {
        Some(state) => slot.child(SubthreadMark::new(state, icon, background).small()),
        None => slot
            .child(icon.size(IconSize::Small).color(Color::Muted))
            .children(state.map(|status| {
                CornerMark::of_thread(status, background).selector(format!("{name}-state"))
            })),
    }
}

impl LineTab {
    /// How wide it is with its whole title. Room for the × always counts, so nothing moves as
    /// the tab is selected or pointed at. Rounded up, with a pixel over: a title laid out in
    /// just its width can lose its end to rounding.
    fn whole_width(&self, sizes: &Sizes, window: &Window) -> Pixels {
        let title = title_width(&self.title, title_size(), window).ceil() + px(1.);
        let end = if self.on_close.is_some() {
            sizes.close_room()
        } else {
            sizes.side
        };
        sizes.side + sizes.icon + sizes.gap + title + end + BORDER
    }

    /// The least and the most it gets in a bar `room` wide.
    fn bounds(&self, sizes: &Sizes, room: Pixels, window: &Window) -> (Pixels, Pixels) {
        let whole = self.whole_width(sizes, window);
        let is_own = self.on_close.is_none();
        let (least, most) = match (is_own, self.is_selected) {
            (true, _) => (sizes.own_least, sizes.own_most),
            (false, true) => (sizes.most, sizes.most),
            (false, false) => (sizes.least, sizes.most),
        };
        let mut least = least.min(whole);
        if self.is_selected {
            // Its icon and × fit however narrow the bar is.
            let parts = sizes.side + sizes.icon + sizes.gap + sizes.close_room() + BORDER;
            least = least.min((room - sizes.beside_selected).max(parts));
        }
        (least, most.min(whole).max(least))
    }
}

/// Shares the room out: every tab starts at its least and they grow alike, each until its most,
/// so what's left over goes on to the longer ones.
fn share_room(bounds: &[(Pixels, Pixels)], room: Pixels) -> Vec<Pixels> {
    let mut widths: Vec<Pixels> = bounds.iter().map(|(least, _)| *least).collect();
    let mut left = room - total(&widths);
    while left > px(0.1) {
        let growing: Vec<usize> = (0..widths.len())
            .filter(|index| widths[*index] < bounds[*index].1)
            .collect();
        if growing.is_empty() {
            break;
        }
        let each = left / growing.len() as f32;
        for index in growing {
            let by = each.min(bounds[index].1 - widths[index]);
            widths[index] += by;
            left -= by;
        }
    }
    widths
}

fn total(widths: &[Pixels]) -> Pixels {
    widths.iter().fold(px(0.), |total, width| total + *width)
}

/// How far a bar is scrolled so its selected tab, from `start` to `end`, is in view with `peek`
/// of what's beside it, moving no further than that takes.
fn scrolled_to(
    scrolled: Pixels,
    (start, end): (Pixels, Pixels),
    peek: Pixels,
    content: Pixels,
    room: Pixels,
) -> Pixels {
    let most = (content - room).max(px(0.));
    scrolled
        .min(start - peek)
        .max(end + peek - room)
        .min(start)
        .clamp(px(0.), most)
}

impl RenderOnce for LineTab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let sizes = Sizes::of(window);
        let is_raised = self.raised.is_some();
        let closes = self.on_close.is_some();
        let is_cut = self.width + px(0.5) < self.whole_width(&sizes, window);
        let is_selected = self.is_selected;
        let (background, text) = if is_selected || is_raised {
            (colors.tab_active_background, colors.text)
        } else {
            (colors.tab_inactive_background, colors.text_muted)
        };
        // A cut title has the ×'s room too, until the tab is pointed at.
        let end = if closes && (is_selected || !is_cut) {
            sizes.close_room()
        } else {
            sizes.side
        };
        let group = SharedString::from(format!("{}-tab", self.name));
        let name = self.name;
        let on_close = self.on_close;
        let close = on_close.clone().map(|on_close| {
            let name = name.clone();
            // Over the tab's end, so it doesn't change its width under the pointer.
            h_flex()
                .absolute()
                .top_0()
                .right_0()
                .h_full()
                .justify_end()
                .pr(sizes.close_side)
                .when(!is_selected, |this| this.visible_on_hover(group.clone()))
                .when(!is_selected && is_cut, |this| {
                    this.w(sizes.title_fade).bg(linear_gradient(
                        90.,
                        linear_color_stop(background.opacity(0.), 0.),
                        linear_color_stop(background, 0.4),
                    ))
                })
                .child(
                    div().debug_selector(move || format!("{name}-close")).child(
                        IconButton::new("close", IconName::Close)
                            .shape(ui::IconButtonShape::Square)
                            .size(ui::ButtonSize::None)
                            .width(sizes.close)
                            .icon_size(IconSize::XSmall)
                            .icon_color(Color::Custom(colors.icon_muted))
                            .tooltip(Tooltip::text("Close Tab"))
                            .on_click(move |event, window, cx| on_close(event, window, cx)),
                    ),
                )
        });
        let icon = render_tab_icon(self.icon, self.state, self.subthread, background, &name)
            .debug_selector({
                let name = name.clone();
                move || format!("{name}-icon")
            });
        let body = self
            .body
            .group(group.clone())
            .relative()
            .w_full()
            .h(TAB_LINE_HEIGHT)
            .flex()
            .items_center()
            .gap(sizes.gap)
            .pl(sizes.side)
            .pr(end)
            .bg(background)
            .border_color(colors.border)
            .map(|this| {
                if is_raised {
                    this.border_1()
                } else if is_selected {
                    // Open onto what it shows, its title as high as the others'.
                    this.border_r_1().pb(BORDER)
                } else {
                    this.border_r_1().border_b_1()
                }
            })
            .cursor_pointer()
            // A tab is dragged itself, not the window by it.
            .map(holds_press)
            .when_some(on_close, |this, on_close| {
                this.on_aux_click(move |event, window, cx| {
                    if event.is_middle_click() {
                        on_close(event, window, cx);
                    }
                })
            })
            .child(icon)
            .child(
                div()
                    .debug_selector({
                        let name = name.clone();
                        move || format!("{name}-title")
                    })
                    // Kept by its id, the hover is known as the text takes its color.
                    .id("title")
                    .flex_1()
                    .min_w_0()
                    .text_size(title_size())
                    .text_color(text)
                    .group_hover(group, move |title| title.text_color(colors.text))
                    .truncate()
                    .child(self.title),
            )
            .children(close);
        let body = match self.menu {
            Some(menu) => right_click_menu((self.id, "menu"))
                .trigger(move |_, _, _| body)
                .menu(menu)
                .into_any_element(),
            None => body.into_any_element(),
        };
        div()
            .debug_selector(move || name.to_string())
            .flex_none()
            .h(TAB_LINE_HEIGHT)
            .map(|this| match self.raised {
                Some(width) => this.w(width).shadow(vec![
                    BoxShadow::new(
                        px(0.),
                        px(4.),
                        gpui::black().opacity(raised_shadow_opacity(cx)),
                    )
                    .blur_radius(px(14.)),
                ]),
                None => this.w(self.width),
            })
            .when(self.offset != px(0.), |this| {
                this.relative().left(self.offset)
            })
            .when(self.is_held, |this| this.invisible())
            .child(body)
    }
}

/// A line's width, its tabs' and the selected one's place.
type Drawn = (Pixels, Vec<Pixels>, Option<usize>);

/// What a line keeps between its draws, beside how far it's scrolled.
#[derive(Clone, Default)]
pub(crate) struct LineFit {
    /// Its tabs didn't all fit, so it has the button that lists them.
    shows_list: Rc<Cell<bool>>,
    /// The selected tab is brought into view again only as this changes, not against the user's
    /// scrolling.
    drawn: Rc<RefCell<Option<Drawn>>>,
}

impl LineFit {
    pub(crate) fn shows_list(&self) -> bool {
        self.shows_list.get()
    }
}

/// The line itself: its tabs, then its buttons at the right.
#[derive(IntoElement)]
pub(crate) struct TabLine {
    id: ElementId,
    scroll: ScrollHandle,
    fit: LineFit,
    follow: Follow,
    tabs: Vec<LineTab>,
    tools: Option<AnyElement>,
    list: Option<AnyElement>,
    end: Option<AnyElement>,
}

impl TabLine {
    /// `scroll` is kept by its owner: it says where each tab was last drawn, by its place. So is
    /// `fit`.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        scroll: &ScrollHandle,
        fit: &LineFit,
        tabs: Vec<LineTab>,
    ) -> Self {
        Self {
            id: id.into(),
            scroll: scroll.clone(),
            fit: fit.clone(),
            follow: Follow::Not,
            tabs,
            tools: None,
            list: None,
            end: None,
        }
    }

    /// Whether the selected tab is kept in view.
    pub(crate) fn follow(mut self, follow: Follow) -> Self {
        self.follow = follow;
        self
    }

    /// What's first after the tabs.
    pub(crate) fn tools(mut self, tools: Option<AnyElement>) -> Self {
        self.tools = tools;
        self
    }

    /// The button that lists the tabs, [`LIST_BUTTON_WIDTH`] wide, while [`LineFit::shows_list`].
    pub(crate) fn list(mut self, list: Option<AnyElement>) -> Self {
        self.list = list;
        self
    }

    pub(crate) fn end(mut self, buttons: impl IntoElement) -> Self {
        self.end = Some(buttons.into_any_element());
        self
    }
}

/// The tabs in the room there is for them.
fn render_strip(
    mut tabs: Vec<LineTab>,
    room: Pixels,
    has_list: bool,
    follow: Follow,
    scroll: ScrollHandle,
    fit: LineFit,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let sizes = Sizes::of(window);
    // Whether they'd fit without the list's button, which they do or don't with it alike: it
    // would come and go otherwise.
    let without_list = if has_list {
        room + sizes.list_button
    } else {
        room
    };
    let least: Vec<Pixels> = tabs
        .iter()
        .map(|tab| tab.bounds(&sizes, without_list, window).0)
        .collect();
    // A pixel of play for the button's own rounding.
    let overflows = total(&least) > without_list + px(if has_list { -1. } else { 0.5 });
    if overflows != has_list {
        fit.shows_list.set(overflows);
        window.defer(cx, |window, _| window.refresh());
    }

    let bounds: Vec<(Pixels, Pixels)> = tabs
        .iter()
        .map(|tab| tab.bounds(&sizes, room, window))
        .collect();
    let widths = share_room(&bounds, room);
    let content = total(&widths);
    let most = (content - room).max(px(0.));
    let selected = tabs.iter().position(|tab| tab.is_selected);
    let place = selected.map(|index| {
        let start = total(&widths[..index]);
        (start, start + widths[index])
    });
    let drawn = Some((room, widths.clone(), selected));
    let has_changed = *fit.drawn.borrow() != drawn;
    *fit.drawn.borrow_mut() = drawn;
    let mut scrolled = (-scroll.offset().x).clamp(px(0.), most);
    if let Some(place) = place
        && (follow == Follow::Anew || follow == Follow::Kept && has_changed)
    {
        scrolled = scrolled_to(scrolled, place, sizes.peek, content, room);
    }
    scroll.set_offset(point(-scrolled, scroll.offset().y));

    // Where the selected tab's × is, which nothing covers.
    let close = place
        .filter(|_| selected.is_some_and(|index| tabs[index].on_close.is_some()))
        .map(|(_, end)| {
            let end = end - scrolled - BORDER - sizes.close_side;
            (end - sizes.close, end)
        });
    let is_free = |from: Pixels, to: Pixels| {
        close.is_none_or(|(close_start, close_end)| close_end <= from || close_start >= to)
    };
    let fades_start = scrolled > px(0.5) && is_free(px(0.), sizes.fade);
    let fades_end = scrolled < most - px(0.5) && is_free(room - sizes.fade, room);
    let background = cx.theme().colors().tab_bar_background;
    let fade = |fill: Background| {
        div()
            .absolute()
            .top_0()
            .w(sizes.fade)
            .h(TAB_LINE_HEIGHT - BORDER)
            .bg(fill)
    };
    let gradient = |start: f32, end: f32| {
        linear_gradient(
            90.,
            linear_color_stop(background.opacity(start), 0.),
            linear_color_stop(background.opacity(end), 1.),
        )
    };

    for (tab, width) in tabs.iter_mut().zip(widths) {
        tab.width = width;
    }
    div()
        .relative()
        .size_full()
        .child(
            h_flex()
                .id("tabs")
                .size_full()
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .children(tabs),
        )
        .when(fades_start, |strip| {
            strip.child(
                fade(gradient(1., 0.))
                    .debug_selector(|| "tab-line-fade-start".into())
                    .left_0(),
            )
        })
        .when(fades_end, |strip| {
            strip.child(
                fade(gradient(0., 1.))
                    .debug_selector(|| "tab-line-fade-end".into())
                    .right_0(),
            )
        })
        .into_any_element()
}

impl RenderOnce for TabLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            id,
            scroll,
            fit,
            follow,
            tabs,
            tools,
            list,
            end,
        } = self;
        let has_list = list.is_some();
        h_flex()
            .id(id)
            .relative()
            .flex_none()
            .w_full()
            .h(TAB_LINE_HEIGHT)
            // Under the tabs, so the selected one opens onto what it shows.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .border_b_1()
                    .border_color(colors.border),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(container_query(move |size, window, cx| {
                        render_strip(tabs, size.width, has_list, follow, scroll, fit, window, cx)
                    })),
            )
            .child(
                h_flex()
                    .relative()
                    .flex_none()
                    .gap(BUTTON_GAP)
                    .pl(px(4.))
                    .pr(px(8.))
                    .children(tools)
                    .children(list)
                    .children(end),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tab brought into view shows a little of its neighbor, or the bar's end, and one in view
    /// already leaves the bar where it is.
    #[test]
    fn a_tab_comes_into_view_with_some_of_the_next() {
        let scrolled = |from: f32, start: f32, end: f32| {
            let tab = (px(start), px(end));
            f32::from(scrolled_to(px(from), tab, px(30.), px(1000.), px(300.)))
        };
        assert_eq!(scrolled(0., 400., 500.), 230.);
        assert_eq!(scrolled(600., 400., 500.), 370.);
        assert_eq!(scrolled(300., 400., 500.), 300.);
        assert_eq!(scrolled(0., 900., 1000.), 700.);
        assert_eq!(scrolled(500., 0., 100.), 0.);
        // With no room for both neighbors it's whole all the same.
        assert_eq!(scrolled(0., 400., 660.), 390.);
    }
}
