//! A line of boxed tabs with a few buttons at its end (`design/small-and-wide`, topic 5 B):
//! the tabbed panel's bar, and the workspace's, at its top and in its panes.
//!
//! Every tab has its icon, its state as a dot at the icon's corner, its title and a ×. In a bar
//! too narrow for them all the longest titles give way first, down to as wide as the next one,
//! so a short title is cut only once every other is as short. The icon and the × always fit;
//! narrower than that, the bar scrolls (`FollowedTab` keeps the selected one in view).

use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Div, Entity, Hsla, Interactivity, ScrollHandle,
    Stateful, TextRun, Window,
};
use ui::{ContextMenu, Tooltip, prelude::*, right_click_menu};

use crate::subthread_state::{SubthreadMark, SubthreadState};

/// As tall as the thread's header beside it.
pub(crate) const TAB_LINE_HEIGHT: Pixels = px(36.);
/// The widest a tab gets, however long its title.
const MAX_TAB_WIDTH: Pixels = px(220.);
/// Before the icon, and after the title of a tab whose × shows only on hover.
const SIDE_PADDING: Pixels = px(12.);
/// After the selected tab's ×.
const CLOSE_PADDING: Pixels = px(8.);
const GAP: Pixels = px(7.);
const ICON_SIZE: Pixels = px(14.);
/// A subthread's mark, which has the icon's place.
const MARK_SIZE: Pixels = px(22.);
const CLOSE_SIZE: Pixels = px(16.);
/// The field a tab is renamed in.
const RENAME_WIDTH: Pixels = px(140.);
/// A tab's right border.
const BORDER: Pixels = px(1.);
/// A tab with none of its title left: its icon, and beside it the × it has on hover.
const MIN_TAB_WIDTH: Pixels = px(52.);
/// The same for the selected tab, whose × always shows after its title: as much of its title
/// is left as of the others', which is how a short one stays whole for longest.
const MIN_SELECTED_WIDTH: Pixels = px(71.);

type MenuBuilder = Box<dyn Fn(&mut Window, &mut App) -> Entity<ContextMenu>>;
type CloseHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One tab of a [`TabLine`]. Clicks, drags and tooltips go on it as on any element.
#[derive(IntoElement)]
pub(crate) struct LineTab {
    id: ElementId,
    /// Names its parts for tests: `<name>`, `<name>-icon` and `<name>-close`.
    name: SharedString,
    body: Stateful<Div>,
    icon: Icon,
    /// The dot at its icon's corner.
    state: Option<Hsla>,
    /// How a subthread stands: its icon is in the mark of it, in place of the dot.
    subthread: Option<SubthreadState>,
    title: SharedString,
    /// How many panes a workspace's tab has beside the one it's named after.
    others: usize,
    /// The field its name is typed in, in place of its title.
    rename: Option<AnyElement>,
    is_selected: bool,
    /// How far from its place it's drawn, while it slides over for a dragged one.
    offset: Pixels,
    /// Its place in the bar, kept empty while it's held above it.
    is_held: bool,
    /// Its width while it's held above the bar.
    raised: Option<Pixels>,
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
            others: 0,
            rename: None,
            is_selected: false,
            offset: px(0.),
            is_held: false,
            raised: None,
            on_close: None,
            menu: None,
        }
    }

    pub(crate) fn state(mut self, color: Option<Hsla>) -> Self {
        self.state = color;
        self
    }

    pub(crate) fn subthread(mut self, state: Option<SubthreadState>) -> Self {
        self.subthread = state;
        self
    }

    /// Says "+2" after its title, for a tab that holds more than what it's named after.
    pub(crate) fn others(mut self, others: usize) -> Self {
        self.others = others;
        self
    }

    pub(crate) fn rename(mut self, field: Option<AnyElement>) -> Self {
        self.rename = field;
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
        self.on_close = Some(Box::new(handler));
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

fn others_size() -> Rems {
    rems_from_px(12_f32)
}

impl RenderOnce for LineTab {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let is_raised = self.raised.is_some();
        let (background, text) = if self.is_selected || is_raised {
            (colors.tab_active_background, colors.text)
        } else {
            (colors.tab_inactive_background, colors.text_muted)
        };
        let end = if self.is_selected && !is_raised {
            GAP + CLOSE_SIZE + CLOSE_PADDING
        } else {
            SIDE_PADDING
        };
        let icon_size = if self.subthread.is_some() {
            MARK_SIZE
        } else {
            ICON_SIZE
        };
        let others = (self.others > 0 && self.rename.is_none())
            .then(|| SharedString::from(format!("+{}", self.others)));
        let others_width = others.as_ref().map_or(px(0.), |others| {
            GAP + title_width(others, others_size(), window).ceil() + px(1.)
        });
        let title_whole = if self.rename.is_some() {
            RENAME_WIDTH
        } else {
            title_width(&self.title, title_size(), window)
        };
        // Rounded up, with a pixel over: a title laid out in just its width can lose its end
        // to rounding.
        let whole = SIDE_PADDING
            + icon_size
            + GAP
            + title_whole.ceil()
            + px(1.)
            + others_width
            + end
            + BORDER;
        let min_width = if self.rename.is_some() {
            whole
        } else {
            let min_width = if self.is_selected {
                MIN_SELECTED_WIDTH
            } else {
                MIN_TAB_WIDTH
            };
            min_width + others_width + (icon_size - ICON_SIZE)
        };
        let group = SharedString::from(format!("{}-tab", self.name));
        let name = self.name;
        let close = self.on_close.filter(|_| !is_raised).map(|on_close| {
            let name = name.clone();
            // Over the title's end, so the tab doesn't change its width under the pointer.
            h_flex()
                .absolute()
                .top_0()
                .right_0()
                .h_full()
                .pr(if self.is_selected {
                    CLOSE_PADDING
                } else {
                    px(4.)
                })
                .pl(px(4.))
                .bg(background)
                .when(!self.is_selected, |this| {
                    this.visible_on_hover(group.clone())
                })
                .child(
                    div().debug_selector(move || format!("{name}-close")).child(
                        IconButton::new("close", IconName::Close)
                            .shape(ui::IconButtonShape::Square)
                            .size(ui::ButtonSize::None)
                            .width(CLOSE_SIZE)
                            .icon_size(IconSize::XSmall)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Close Tab"))
                            .on_click(on_close),
                    ),
                )
        });
        let icon = div()
            .debug_selector({
                let name = name.clone();
                move || format!("{name}-icon")
            })
            .relative()
            .flex_none()
            .size(icon_size)
            .flex()
            .items_center()
            .justify_center()
            .map(|slot| match self.subthread {
                Some(state) => slot.child(SubthreadMark::new(state, self.icon, background)),
                None => slot.child(self.icon.size(IconSize::Small).color(Color::Muted)),
            })
            .children(
                self.state
                    .filter(|_| self.subthread.is_none())
                    .map(|color| {
                        let name = name.clone();
                        div()
                            .debug_selector(move || format!("{name}-state"))
                            .absolute()
                            .right(px(-3.))
                            .bottom(px(-3.))
                            .size(px(8.))
                            .rounded_full()
                            .border(px(1.5))
                            .border_color(background)
                            .bg(color)
                    }),
            );
        let body = self
            .body
            .group(group)
            .relative()
            .w_full()
            .h(TAB_LINE_HEIGHT)
            .flex()
            .items_center()
            .gap(GAP)
            .pl(SIDE_PADDING)
            .pr(end)
            .bg(background)
            .text_color(text)
            .border_color(colors.border)
            .map(|this| {
                if is_raised {
                    this.border_1()
                } else {
                    this.border_r_1()
                        .when(!self.is_selected, |this| this.border_b_1())
                }
            })
            .cursor_pointer()
            .child(icon)
            .child(
                div()
                    .debug_selector({
                        let name = name.clone();
                        move || format!("{name}-title")
                    })
                    .flex_1()
                    .min_w_0()
                    .text_size(title_size())
                    .map(|title| match self.rename {
                        Some(field) => title.child(field),
                        None => title.truncate().child(self.title),
                    }),
            )
            .children(others.map(|others| {
                let name = name.clone();
                div()
                    .debug_selector(move || format!("{name}-others"))
                    .flex_none()
                    .text_size(others_size())
                    .text_color(colors.text_placeholder)
                    .child(others)
            }))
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
            .h(TAB_LINE_HEIGHT)
            .map(|this| match self.raised {
                Some(width) => this.w(width).shadow(vec![
                    BoxShadow::new(px(0.), px(4.), gpui::black().opacity(0.6)).blur_radius(px(14.)),
                ]),
                // Every tab starts at its icon and × and grows alike, until its title fits:
                // what's left over goes on to the longer ones.
                None => this
                    .flex_basis(min_width)
                    .flex_grow(1.)
                    .flex_shrink(0.)
                    .min_w(min_width)
                    .max_w(whole.min(MAX_TAB_WIDTH).max(min_width)),
            })
            .when(self.offset != px(0.), |this| {
                this.relative().left(self.offset)
            })
            .when(self.is_held, |this| this.invisible())
            .child(body)
    }
}

/// The line itself: its tabs, then its buttons at the right.
#[derive(IntoElement)]
pub(crate) struct TabLine {
    id: ElementId,
    scroll: ScrollHandle,
    start: Option<AnyElement>,
    tabs: Vec<LineTab>,
    end: Option<AnyElement>,
}

impl TabLine {
    /// `scroll` is kept by its owner: it says where each tab was last drawn, by its place.
    pub(crate) fn new(id: impl Into<ElementId>, scroll: &ScrollHandle, tabs: Vec<LineTab>) -> Self {
        Self {
            id: id.into(),
            scroll: scroll.clone(),
            start: None,
            tabs,
            end: None,
        }
    }

    /// What's before its tabs, and stays there as they scroll.
    pub(crate) fn start(mut self, start: Option<AnyElement>) -> Self {
        self.start = start;
        self
    }

    pub(crate) fn end(mut self, buttons: impl IntoElement) -> Self {
        self.end = Some(buttons.into_any_element());
        self
    }
}

impl RenderOnce for TabLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        h_flex()
            .id(self.id)
            .relative()
            .flex_none()
            .w_full()
            .h(TAB_LINE_HEIGHT)
            .bg(colors.tab_bar_background)
            // Under the tabs, so the selected one opens onto what it shows.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .border_b_1()
                    .border_color(colors.border),
            )
            .children(self.start.map(|start| {
                h_flex()
                    .relative()
                    .flex_none()
                    .h_full()
                    .border_r_1()
                    .border_color(colors.border)
                    .child(start)
            }))
            .child(
                h_flex()
                    .id("tabs")
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .track_scroll(&self.scroll)
                    .children(self.tabs),
            )
            .children(self.end.map(|end| {
                h_flex()
                    .relative()
                    .flex_none()
                    .gap(px(2.))
                    .pl(px(4.))
                    .pr(px(8.))
                    .child(end)
            }))
    }
}
