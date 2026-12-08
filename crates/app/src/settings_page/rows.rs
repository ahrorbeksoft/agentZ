//! The pieces every page is built of: sections with their headings, notes and actions, rows,
//! status rows, and the list items the content list lays out a row at a time.

use gpui::{AnyElement, App, Context, WeakEntity, Window};
use ui::prelude::*;
use util::ResultExt as _;

use super::{CONTENT_WIDTH, SECTION_SPACING, SettingsPage};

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

/// The account card's first row: a status dot or spinner, what it means and why, and what to
/// do about it.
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
        .child(div().w(px(7.)).flex().justify_center().child(indicator))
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

/// t3code's settings section: a small heading over a bordered group of rows.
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
    v_flex()
        .gap_2()
        .child(
            h_flex()
                .justify_between()
                .child(Label::new(title).size(LabelSize::Small).color(Color::Muted))
                .child(actions),
        )
        .child(render_rows(rows, cx))
        .into_any_element()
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
    v_flex()
        .gap_2()
        .child(render_section(title, rows, cx))
        .child(
            Label::new(note.into())
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}

/// A setting's title and description on the left, its control on the right.
pub(super) fn render_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    render_row_with_note(title, None, description, control, cx)
}

/// A row with a note after its title, as Zed's rows say where a value was set.
pub(super) fn render_row_with_note(
    title: impl Into<SharedString>,
    note: Option<AnyElement>,
    description: impl Into<SharedString>,
    control: AnyElement,
    _cx: &App,
) -> AnyElement {
    let description = description.into();
    h_flex()
        .px_4()
        .py_3()
        .gap_6()
        .justify_between()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    h_flex()
                        .gap_2()
                        .child(Label::new(title.into()))
                        .children(note),
                )
                .when(!description.is_empty(), |column| {
                    column.child(
                        Label::new(description)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                }),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A row of a page's list, which is laid out on its own.
pub(super) struct ContentRow {
    element: AnyElement,
    /// The space between it and the row above it.
    space_above: Rems,
}

impl ContentRow {
    pub(super) fn new(element: AnyElement, space_above: Rems) -> Self {
        Self {
            element,
            space_above,
        }
    }

    /// One of a page's sections, spaced from the one above as sections are.
    pub(super) fn section(element: AnyElement) -> Self {
        Self::new(element, SECTION_SPACING)
    }
}

/// The page's header and rows as its list draws them: each in the page's centered column, with
/// the page's margin under the last one.
pub(super) fn content_list_items(
    header: AnyElement,
    rows: Vec<ContentRow>,
) -> Vec<Option<AnyElement>> {
    let count = rows.len() + 1;
    std::iter::once(ContentRow::section(header))
        .chain(rows)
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
                        .px_8()
                        .pt(row.space_above)
                        .when(index + 1 == count, |column| column.pb_6())
                        .child(row.element),
                )
                .into_any_element()
        })
        .map(Some)
        .collect()
}
