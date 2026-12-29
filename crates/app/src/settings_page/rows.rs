//! The pieces every page is built of: sections with their headings, notes and actions, rows,
//! status rows, selects, steppers, and the list items the content list lays out a row at a time.
//!
//! Their text is on the app's own scale, a step per level (`design/settings-3` topic 1 A): a
//! section's title at 14 px semibold, a row's at 14 px regular as the sidebar's card titles at
//! rest, and descriptions at 12 px in the muted color.

use gpui::{AnyElement, App, ClickEvent, Context, ElementId, FontWeight, WeakEntity, Window};
use ui::{DropdownMenu, DropdownStyle, Tooltip, prelude::*};
use util::ResultExt as _;

use super::search::{is_kept, searchable, searched_section, section_rows, wrap_section};
use super::{CONTENT_WIDTH, SECTION_SPACING, SettingsPage};
use crate::controls::{ActionButton, FIELD_HEIGHT};
use crate::quick_loading::loading_line;
use crate::server_client::{MachineStatus, ServerClient};

/// The narrowest a row's words get beside its control.
const TEXT_MIN_WIDTH: Rems = rems(11.);

/// Zed's Reset to Default: puts a setting back, offered while it differs from its default.
pub(super) type ResetToDefault = Box<dyn Fn(&mut Window, &mut App)>;

/// A menu item's handler that acts on the settings page.
pub(super) fn on_page(
    page: &WeakEntity<SettingsPage>,
    action: impl Fn(&mut SettingsPage, &mut Window, &mut Context<SettingsPage>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let page = page.clone();
    move |window, cx| {
        page.update(cx, |page, cx| action(page, window, cx))
            .log_err();
    }
}

/// A row, or a page's place, while what it lists loads.
pub(super) fn render_loading_row(words: impl Into<SharedString>) -> AnyElement {
    div()
        .px_4()
        .py_3()
        .child(loading_line(words).label_size(LabelSize::Default))
        .into_any_element()
}

/// What a list with nothing in it says.
pub(super) fn render_empty_row(words: impl Into<SharedString>) -> AnyElement {
    div()
        .px_4()
        .py_3()
        .child(Label::new(words).size(LabelSize::Small).color(Color::Muted))
        .into_any_element()
}

/// In place of what a machine would tell, while it can't be asked.
pub(super) fn not_connected_line(client: &ServerClient, label: &str) -> AnyElement {
    match client.status() {
        MachineStatus::Connecting => loading_line(format!("Connecting to {label}…"))
            .label_size(LabelSize::Default)
            .into_any_element(),
        _ => Label::new(format!("{label} isn't connected."))
            .color(Color::Muted)
            .into_any_element(),
    }
}

/// The account card's first row: a status dot or what failed's icon, what it means and why, and
/// what to do about it.
pub(super) fn render_status_row(
    indicator: AnyElement,
    title: SharedString,
    subtitle: Option<(SharedString, Color)>,
    actions: Vec<AnyElement>,
) -> AnyElement {
    h_flex()
        .px_4()
        .py_3()
        .gap_3()
        .child(div().flex_none().child(indicator))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(Label::new(title))
                .children(subtitle.map(|(subtitle, color)| {
                    Label::new(subtitle).size(LabelSize::Small).color(color)
                })),
        )
        .children(actions)
        .into_any_element()
}

/// A section's title, 14 px semibold: a step under the page's, in the header.
pub(crate) fn render_section_title(title: impl Into<SharedString>) -> Label {
    Label::new(title).weight(FontWeight::SEMIBOLD)
}

/// A row's title, 14 px regular, as the sidebar's card titles at rest.
pub(crate) fn render_row_title(title: impl Into<SharedString>) -> Label {
    Label::new(title)
}

/// A row's description: one or two short sentences in everyday words that end with a period.
/// They say what the setting does, or what happens when it's on, and never "Whether to …"; no
/// code names, and no "surface", "render" or "vault". Zed's own wording isn't copied here.
///
/// Drawn as t3code's (`text-xs text-muted-foreground`). t3code wraps it
/// `text-pretty`, which GPUI's text has no equivalent of, so it wraps greedily.
pub(crate) fn render_row_description(description: impl Into<SharedString>) -> Label {
    Label::new(description)
        .size(LabelSize::Small)
        .color(Color::Muted)
}

/// The button at the end of a row, the same one on every page (`design/december-29`, topic
/// 6a): gray, with words alone. Its words are red ([`ActionButton::label_color`]) only where what
/// goes doesn't come back, and an icon stays only where it says where a click leads.
pub(super) fn row_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> ActionButton {
    ActionButton::new(id, label).touch_on_phone()
}

/// Every select and picker in Settings looks the same: framed in the theme's line color, with
/// t3code's chevron (`selectTriggerVariants` and `SETTINGS_PICKER_TRIGGER_CLASSNAME`, which
/// boxes its scope pickers like the selects beside them).
pub(super) trait SettingsSelect {
    fn settings_select(self) -> Self;
}

impl SettingsSelect for DropdownMenu {
    fn settings_select(self) -> Self {
        // Most stand at a row's right end, where a menu hung from the left edge would reach
        // out over the app behind Settings.
        self.style(DropdownStyle::Bordered)
            .trigger_icon(IconName::ChevronDown)
            .attach(gpui::Anchor::BottomRight)
    }
}

/// t3code's settings section: a heading over a bordered group of rows.
pub(super) fn render_section(
    title: impl Into<SharedString>,
    rows: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    render_section_with_actions(title, rows, gpui::Empty.into_any_element(), cx)
}

/// A section with buttons beside its title, as t3code's `headerAction`.
pub(super) fn render_section_with_actions(
    title: impl Into<SharedString>,
    rows: Vec<AnyElement>,
    actions: AnyElement,
    cx: &App,
) -> AnyElement {
    let title = title.into();
    let section = section_rows(&title, rows, cx).map(|rows| {
        v_flex()
            .gap_2p5()
            .child(
                h_flex()
                    .min_h(rems(1.25))
                    .justify_between()
                    .child(render_section_title(title))
                    .child(actions),
            )
            .child(render_rows(rows, cx))
            .into_any_element()
    });
    searched_section(section, cx)
}

/// A section's bordered group of rows, divided by lines.
pub(super) fn render_rows(rows: Vec<AnyElement>, cx: &App) -> AnyElement {
    let colors = cx.theme().colors().clone();
    let count = rows.len();
    v_flex()
        .rounded_lg()
        .border_1()
        .border_color(colors.border)
        .bg(colors.panel_background)
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            div()
                .when(index + 1 < count, |row| {
                    row.border_b_1().border_color(colors.border)
                })
                .child(row)
        }))
        .into_any_element()
}

/// A section with a note under its rows.
pub(super) fn render_section_with_note(
    title: &'static str,
    rows: Vec<AnyElement>,
    note: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let note = note.into();
    wrap_section(render_section(title, rows, cx), |section| {
        v_flex()
            .gap_2()
            .child(section)
            .child(render_row_description(note))
            .into_any_element()
    })
}

/// A stepper button's click.
type StepperClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One end of a stepper.
pub(super) struct StepperButton {
    id: SharedString,
    disabled: bool,
    on_click: StepperClick,
}

impl StepperButton {
    pub(super) fn new(
        id: impl Into<SharedString>,
        disabled: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            disabled,
            on_click: Box::new(on_click),
        }
    }
}

/// The numeric stepper every settings row uses: Dash, the value centered, then Plus, in the
/// same frame everywhere so a setting doesn't change the control's shape.
pub(super) fn render_stepper(
    id: impl Into<SharedString>,
    value: impl Into<SharedString>,
    decrease: StepperButton,
    increase: StepperButton,
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let value_id = format!("{id}-value");
    let colors = cx.theme().colors().clone();
    let button = |button: StepperButton, icon: IconName, tooltip: &'static str| {
        let StepperButton {
            id,
            disabled,
            on_click,
        } = button;
        let selector = id.clone();
        div()
            .debug_selector(move || selector.to_string())
            .child(
                IconButton::new(id, icon)
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text(tooltip))
                    .disabled(disabled)
                    .on_click(move |event, window, cx| on_click(event, window, cx)),
            )
            .into_any_element()
    };
    h_flex()
        .debug_selector(move || id.to_string())
        .h(FIELD_HEIGHT)
        .px_0p5()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.editor_background)
        .child(button(decrease, IconName::Dash, "Decrease"))
        .child(
            div()
                .debug_selector(move || value_id)
                .min_w(px(16.))
                .flex()
                .justify_center()
                .child(Label::new(value)),
        )
        .child(button(increase, IconName::Plus, "Increase"))
        .into_any_element()
}

/// A setting's title and description on the left, its control on the right.
pub(super) fn render_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    render_row_layout(
        title.into(),
        None,
        None,
        description.into(),
        "",
        None,
        Some(control),
        cx,
    )
}

/// A row with a line under its description saying how the setting stands, in `color`.
pub(super) fn render_row_with_status(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    status: Option<(SharedString, Color)>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    let status = status.map(|(text, color)| {
        Label::new(text)
            .size(LabelSize::Small)
            .color(color)
            .into_any_element()
    });
    render_row_layout(
        title.into(),
        None,
        None,
        description.into(),
        "",
        status,
        Some(control),
        cx,
    )
}

/// A row with a line of its own under the description, such as a link or an address.
pub(super) fn render_row_with_details(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    details: Option<AnyElement>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    render_row_layout(
        title.into(),
        None,
        None,
        description.into(),
        "",
        details,
        Some(control),
        cx,
    )
}

/// A row with Reset to Default after its title, given while the setting differs from its
/// default.
pub(super) fn render_row_with_reset(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: AnyElement,
    reset: Option<ResetToDefault>,
    cx: &App,
) -> AnyElement {
    render_row_layout(
        title.into(),
        None,
        reset,
        description.into(),
        "",
        None,
        Some(control),
        cx,
    )
}

/// A row with Reset to Default and a line of its own under the description.
#[cfg(target_os = "macos")]
pub(super) fn render_row_with_reset_and_details(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    details: Option<AnyElement>,
    control: AnyElement,
    reset: Option<ResetToDefault>,
    cx: &App,
) -> AnyElement {
    render_row_layout(
        title.into(),
        None,
        reset,
        description.into(),
        "",
        details,
        Some(control),
        cx,
    )
}

/// A row whose control is too wide to sit beside its words takes a line of its own under them.
/// The search finds it by the names of its `choices` too.
pub(super) fn render_stacked_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    choices: &str,
    control: AnyElement,
    reset: Option<ResetToDefault>,
    cx: &App,
) -> AnyElement {
    render_row_layout(
        title.into(),
        None,
        reset,
        description.into(),
        choices,
        Some(div().pt_1p5().child(control).into_any_element()),
        None,
        cx,
    )
}

/// A row with a note after its title, as Zed's rows say where a value was set.
pub(super) fn render_row_with_note(
    title: impl Into<SharedString>,
    note: Option<AnyElement>,
    description: impl Into<SharedString>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    render_row_layout(
        title.into(),
        note,
        None,
        description.into(),
        "",
        None,
        Some(control),
        cx,
    )
}

/// Zed's `render_settings_item_layout`: the title, then Reset to Default and the note, over the
/// description, with the control at the right. The search finds it by its title, its
/// description and its `choices`.
fn render_row_layout(
    title: SharedString,
    note: Option<AnyElement>,
    reset: Option<ResetToDefault>,
    description: SharedString,
    choices: &str,
    status: Option<AnyElement>,
    control: Option<AnyElement>,
    cx: &App,
) -> AnyElement {
    let reset = reset.map(|reset| {
        let id = SharedString::from(format!("reset-to-default-{title}"));
        div()
            .debug_selector({
                let id = id.clone();
                move || id.to_string()
            })
            // No taller than the title, so the row's control stays under the finger that
            // changed it.
            .h_5()
            .flex()
            .items_center()
            .child(
                IconButton::new(id, IconName::Undo)
                    .icon_size(IconSize::Small)
                    .tooltip(Tooltip::text("Reset to Default"))
                    .on_click(move |_, window, cx| reset(window, cx)),
            )
    });
    let row = h_flex()
        .flex_wrap()
        .px_4()
        .py_3()
        .gap_x_6()
        .gap_y_2()
        .justify_between()
        .child(
            v_flex()
                .flex_1()
                // Less than this and the control goes under the words, as the row wraps.
                .min_w(TEXT_MIN_WIDTH)
                .gap_0p5()
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_2()
                        .child(
                            h_flex()
                                .min_w_0()
                                .flex_shrink(1.)
                                .gap_1()
                                .child(div().min_w_0().child(render_row_title(title.clone())))
                                .children(reset),
                        )
                        .children(note),
                )
                .when(!description.is_empty(), |column| {
                    column.child(render_row_description(description.clone()))
                })
                .children(status),
        )
        .children(control.map(|control| div().max_w_full().child(control)))
        .into_any_element();
    searchable(&[&title, &description, choices], row, cx)
}

/// A row of a page's list, which is laid out on its own.
pub(super) struct ContentRow {
    element: AnyElement,
    /// The space between it and the row above it.
    space_above: Rems,
    height: Option<RowHeight>,
}

/// What a row's height comes from, for one whose content can't change it: rows of the same are
/// as tall as each other, so one stays as measured while it's out of view.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct RowHeight {
    kind: &'static str,
    is_first: bool,
    is_last: bool,
}

impl ContentRow {
    pub(super) fn new(element: AnyElement, space_above: Rems) -> Self {
        Self {
            element,
            space_above,
            height: None,
        }
    }

    /// One of a page's sections, spaced from the one above as sections are.
    pub(super) fn section(element: AnyElement) -> Self {
        Self::new(element, SECTION_SPACING)
    }

    /// Whether the page keeps the row under the search it renders under.
    pub(super) fn is_kept(&mut self, cx: &App) -> bool {
        is_kept(&mut self.element, cx)
    }

    /// One of a section the search went through itself.
    pub(super) fn searched(self, cx: &App) -> Self {
        Self {
            element: searched_section(Some(self.element), cx),
            ..self
        }
    }

    pub(super) fn height(&self) -> Option<RowHeight> {
        self.height
    }
}

/// A row of a card whose rows are each one of the page's list.
pub(super) struct CardRow {
    element: AnyElement,
    /// Rows of one kind are all as tall.
    kind: Option<&'static str>,
}

impl From<AnyElement> for CardRow {
    fn from(element: AnyElement) -> Self {
        Self {
            element,
            kind: None,
        }
    }
}

impl CardRow {
    /// A row made only as the page's list lays it out, for a card that can have hundreds, all
    /// those of its `kind` as tall as each other; one of no kind has a height of its own.
    pub(super) fn lazy(
        kind: Option<&'static str>,
        cx: &Context<SettingsPage>,
        render: impl FnOnce(&SettingsPage, &mut Context<SettingsPage>) -> AnyElement + 'static,
    ) -> Self {
        let page = cx.weak_entity();
        let element = LazyElement {
            render: Box::new(move |cx| {
                page.update(cx, |page, cx| render(page, cx))
                    .unwrap_or_else(|_| gpui::Empty.into_any_element())
            }),
        };
        Self {
            element: element.into_any_element(),
            kind,
        }
    }

    /// With a line under it.
    fn divided(self, line: gpui::Hsla) -> Self {
        Self {
            element: div()
                .border_b_1()
                .border_color(line)
                .child(self.element)
                .into_any_element(),
            ..self
        }
    }
}

#[derive(IntoElement)]
struct LazyElement {
    render: Box<dyn FnOnce(&mut App) -> AnyElement>,
}

impl RenderOnce for LazyElement {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        #[cfg(test)]
        LAZY_ROWS_MADE.set(LAZY_ROWS_MADE.get() + 1);
        (self.render)(cx)
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static LAZY_ROWS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A card's rows, each a row of the page's list, so a long card lays out only those in view:
/// its border and corners are drawn around them all.
pub(super) fn framed_rows<Row: Into<CardRow>>(
    rows: Vec<Row>,
    space_above: Rems,
    cx: &App,
) -> impl Iterator<Item = ContentRow> + use<Row> {
    let colors = cx.theme().colors().clone();
    let count = rows.len();
    rows.into_iter().enumerate().map(move |(index, row)| {
        let row: CardRow = row.into();
        let (is_first, is_last) = (index == 0, index + 1 == count);
        let element = div()
            .border_x_1()
            .border_color(colors.border)
            .bg(colors.panel_background)
            .when(is_first, |card| card.border_t_1().rounded_t_lg())
            .when(is_last, |card| card.border_b_1().rounded_b_lg())
            .child(row.element)
            .into_any_element();
        ContentRow {
            element,
            space_above: if is_first { space_above } else { rems(0.) },
            height: row.kind.map(|kind| RowHeight {
                kind,
                is_first,
                is_last,
            }),
        }
    })
}

/// [`framed_rows`] with a line between each two.
pub(super) fn divided_rows(
    rows: Vec<CardRow>,
    space_above: Rems,
    cx: &App,
) -> impl Iterator<Item = ContentRow> + use<> {
    let line = cx.theme().colors().border;
    let last = rows.len().saturating_sub(1);
    let rows: Vec<CardRow> = rows
        .into_iter()
        .enumerate()
        .map(
            |(index, row)| {
                if index < last { row.divided(line) } else { row }
            },
        )
        .collect();
    framed_rows(rows, space_above, cx)
}

/// The page's rows as its list draws them: each in the page's centered column, with the page's
/// margin under the last one.
pub(super) fn content_list_items(rows: Vec<ContentRow>, cx: &App) -> Vec<Option<AnyElement>> {
    let count = rows.len();
    let is_touch = ui::utils::has_touch_sizes(cx);
    // The page runs under a phone's home bar, its last row over it.
    let bottom = crate::responsive::SafeAreaInsets::current().bottom;
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            // Blocks rather than flex columns: taffy measures a flex column's children twice,
            // and once more for each column around it.
            div()
                .w_full()
                .child(
                    div()
                        .max_w(CONTENT_WIDTH)
                        .mx_auto()
                        // A phone's rows need the width more than the page needs margins.
                        .map(|column| {
                            if is_touch {
                                column.px_4()
                            } else {
                                column.px_8()
                            }
                        })
                        .pt(row.space_above)
                        .when(index + 1 == count, |column| column.pb(px(24.) + bottom))
                        .child(row.element),
                )
                .into_any_element()
        })
        .map(Some)
        .collect()
}
