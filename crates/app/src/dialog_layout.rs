//! How every dialog fits its window (`design/mobile-view`, topic 13 A): one helper for every
//! dialog's width, so none is ever wider than its window, and the sheets they become under
//! the phone breakpoint — a bottom sheet when short, a full-height sheet with the action in
//! its header when long, a card at the top for pickers.
//!
//! And what a dialog is made of, the same for every one (`design/consistency`, topic 12):
//! [`dialog_surface`] in [`DialogFrame::Card`] around a [`dialog_body`], with its
//! [`dialog_heading`] and [`dialog_field`]s, and a [`dialog_footer`] of [`footer_button`]s.
//! The pickers (Go To, New Thread, the command palette) keep Zed's frame, and are one window:
//! [`PICKER_WIDTH`] wide, a [`picker_search_row`] over a list up to [`PICKER_LIST_HEIGHT`] tall.

use gpui::{
    AbsoluteLength, AnyElement, AnyView, App, BoxShadow, ClickEvent, Entity, Focusable as _,
    FontWeight, Pixels, Rems, SharedString, Window, div, px, rems,
};
use text_input::TextInput;
use ui::prelude::*;

use crate::controls::{
    ActionButton, ActionSize, ActionStyle, CONTROL_TEXT_SIZE, TOUCH_RADIUS, card_frame_style,
    error_line, field_label, text_field,
};
use crate::responsive::SafeAreaInsets;

/// The tallest a picker is, its list's own limit aside.
const PICKER_HEIGHT: Rems = rems(34.);
/// The gap a dialog keeps from the window's edges when the window is narrower than it.
pub(crate) const DIALOG_MARGIN: Pixels = px(12.);
/// The dimmed app left showing above a sheet.
pub(crate) const SHEET_TOP_GAP: Pixels = px(24.);
pub(crate) const SHEET_CORNER_RADIUS: Pixels = px(18.);
/// How much the app dims under a dialog, and under a phone's sheet.
pub(crate) const DIALOG_DIM: f32 = 0.25;
pub(crate) const PHONE_SHEET_DIM: f32 = 0.45;
/// The grabber's block: 7 px above, a 5 px bar, 2 px below.
pub(crate) const GRABBER_HEIGHT: Pixels = px(14.);
/// A dialog's title, in pixels at the default text size.
const DIALOG_TITLE_SIZE: f32 = 15.;
/// A sheet's title size, larger than a dialog's desktop title.
pub(crate) const SHEET_TITLE_SIZE: Pixels = px(17.);

/// A dialog's width when the window is `viewport_width` wide: its preferred width, clamped
/// to the window less `DIALOG_MARGIN` on each side.
pub(crate) fn fit_dialog_width(preferred: Pixels, viewport_width: Pixels) -> Pixels {
    preferred
        .min(viewport_width - DIALOG_MARGIN * 2.)
        .max(px(0.))
}

/// `preferred` fitted to the window's width. Every dialog's fixed width goes through this,
/// so a narrow window of any class fits its dialogs, not only phones.
pub(crate) fn dialog_width(preferred: impl Into<AbsoluteLength>, window: &Window) -> Pixels {
    let preferred: AbsoluteLength = preferred.into();
    fit_dialog_width(
        preferred.to_pixels(window.rem_size()),
        window.viewport_size().width,
    )
}

/// The tallest a dialog is, in the middle of the window: past it, its body scrolls over its
/// foot.
pub(crate) fn dialog_max_height(window: &Window) -> Pixels {
    (window.viewport_size().height - DIALOG_MARGIN * 2.).max(px(0.))
}

/// How far below the window's top the shell shows a picker, near it as Zed's.
pub(crate) const PICKER_TOP: Pixels = px(96.);

/// A picker's height: at most `preferred`, and never past the bottom of a short window, less
/// `DIALOG_MARGIN`. Its list then gets what the rest of the picker leaves it, so it scrolls to
/// its last row: the list's non-scrolling wrapper is a `v_flex` that may shrink (`min_h_0`),
/// and so may the list.
pub(crate) fn picker_max_height(preferred: impl Into<AbsoluteLength>, window: &Window) -> Pixels {
    let preferred: AbsoluteLength = preferred.into();
    let room = window.viewport_size().height - PICKER_TOP - DIALOG_MARGIN;
    preferred.to_pixels(window.rem_size()).min(room).max(px(0.))
}

/// How a dialog shows under the phone breakpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhoneDialog {
    /// Docked at the bottom, full width, as tall as its content.
    BottomSheet,
    /// Full width and full height under `SHEET_TOP_GAP`, its action in the sheet's header.
    FullSheet,
    /// A card the window's width less margins, at the top: the pickers.
    Card,
}

/// The raised frame a dialog has when it isn't a sheet.
#[derive(Clone, Copy)]
pub(crate) enum DialogFrame {
    /// Zed's picker surface, `.elevation_3(cx)`: what has a list to pick from.
    Picker,
    /// `controls::dialog_frame`'s look (rounded 12, `border`, soft shadow): every other one.
    Card,
}

/// Whether dialogs show as sheets/cards the shell draws.
pub(crate) fn in_sheet(window: &Window) -> bool {
    crate::responsive::is_phone(window)
}

/// Every dialog's root, in place of `v_flex().w(..).elevation_3(cx).overflow_hidden()` or
/// `dialog_frame(cx).w(..)`. On desktop this is exactly the frame it replaces; in a sheet it
/// is bare — the shell's container draws the sheet's surface around it.
pub(crate) fn dialog_surface(
    frame: DialogFrame,
    preferred: impl Into<AbsoluteLength>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    if in_sheet(window) {
        v_flex().w_full().overflow_hidden()
    } else {
        let surface = v_flex()
            .w(dialog_width(preferred, window))
            // Longer than the window, its body scrolls and its foot stays in reach.
            .max_h(window.viewport_size().height - DIALOG_MARGIN * 2.)
            .overflow_hidden();
        match frame {
            DialogFrame::Picker => surface
                .max_h(picker_max_height(PICKER_HEIGHT, window))
                .elevation_3(cx),
            DialogFrame::Card => card_frame_style(surface, cx).max_h(dialog_max_height(window)),
        }
    }
}

/// The sheet's frame: rounded top over the dimmed app, safe-area padding below. The grabber
/// is separate so a sheet can put its own content first.
pub(crate) fn sheet_frame(full_height: bool, cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    v_flex()
        .debug_selector(|| "modal-sheet".into())
        .w_full()
        .map(|this| {
            if full_height {
                this.h_full()
            } else {
                this.max_h_full()
            }
        })
        .bg(colors.elevated_surface_background)
        .rounded_t(SHEET_CORNER_RADIUS)
        .border_t_1()
        .border_color(colors.border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(-12.), gpui::black().opacity(0.45)).blur_radius(px(40.)),
        ])
        .overflow_hidden()
        .pb(SafeAreaInsets::current().bottom)
}

/// The grabber at a sheet's top, by which it's dragged down to close (`sheet_drag.rs`).
pub(crate) fn sheet_grabber(cx: &App) -> gpui::Div {
    div()
        .debug_selector(|| "sheet-grabber".into())
        .h(GRABBER_HEIGHT)
        .flex()
        .items_center()
        .justify_center()
        .child(
            div().w(px(36.)).h(px(5.)).rounded(px(3.)).bg(cx
                .theme()
                .colors()
                .text_muted
                .opacity(0.4)),
        )
}

/// A sheet header's title: 17 px semibold, in one line beside its buttons.
pub(crate) fn sheet_title(title: impl Into<SharedString>, cx: &App) -> gpui::Div {
    title_text(title, SHEET_TITLE_SIZE.into(), cx).truncate()
}

fn title_text(title: impl Into<SharedString>, size: AbsoluteLength, cx: &App) -> gpui::Div {
    div()
        .min_w_0()
        .text_size(size)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().colors().text)
        .child(title.into())
}

/// The 44 px frame a sheet's text inputs share (iOS zooms on focus under 16 px, so the text
/// is 16): the search field of the pickers and `dialog_field`'s input box.
pub(crate) fn sheet_input_frame(cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    div()
        .h(px(44.))
        .px_3()
        .rounded(TOUCH_RADIUS)
        .text_size(px(16.))
        .flex()
        .items_center()
        .overflow_hidden()
        .border_1()
        .border_color(colors.border)
        .bg(colors.editor_background)
}

/// A picker sheet's search field: [`sheet_input_frame`] with its icon and the input filling
/// the rest.
pub(crate) fn sheet_search_field(
    icon: Option<IconName>,
    input: impl IntoElement,
    cx: &App,
) -> gpui::Div {
    sheet_input_frame(cx)
        .gap_2()
        .children(icon.map(|icon| {
            Icon::new(icon)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element()
        }))
        .child(div().flex_1().min_w_0().child(input))
}

/// How wide Go To, the command palette and New Thread are, one window for one job: type, pick,
/// Enter (`design/december-29`, topic 10.3).
pub(crate) const PICKER_WIDTH: Rems = rems(36.);
/// How tall their lists get before they scroll.
pub(crate) const PICKER_LIST_HEIGHT: Rems = rems(24.);

/// A picker's search, over its list: a magnifying glass and the field, over a line.
pub(crate) fn picker_search_row(input: &Entity<TextInput>, cx: &App) -> gpui::Div {
    h_flex()
        .flex_none()
        .px_3()
        .py_2()
        .gap_2()
        .border_b_1()
        .border_color(cx.theme().colors().border)
        .child(
            Icon::new(IconName::MagnifyingGlass)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .child(input.clone())
}

/// A small icon in a list's row, centered in the room a project's icon takes there, so the
/// rows' names start at one place.
pub(crate) fn list_row_icon(icon: IconName) -> gpui::Div {
    h_flex()
        .size_4()
        .flex_none()
        .justify_center()
        .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
}

/// What the shell's modal container draws around `modal` under the phone breakpoint.
pub(crate) fn render_phone_dialog(
    kind: PhoneDialog,
    modal: AnyView,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let insets = SafeAreaInsets::current();
    let viewport_height = window.viewport_size().height;
    match kind {
        PhoneDialog::BottomSheet | PhoneDialog::FullSheet => {
            let full_height = kind == PhoneDialog::FullSheet;
            let content = if full_height {
                v_flex().flex_1().min_h_0().child(modal).into_any_element()
            } else {
                // `flex_1` inside an auto-height parent collapses to zero, so the sheet's
                // scroll space is a `max_h` instead.
                div()
                    .id("modal-sheet-scroll")
                    .max_h(
                        viewport_height
                            - SHEET_TOP_GAP
                            - insets.top
                            - insets.bottom
                            - GRABBER_HEIGHT,
                    )
                    .overflow_y_scroll()
                    .child(modal)
                    .into_any_element()
            };
            sheet_frame(full_height, cx)
                .child(sheet_grabber(cx))
                .child(content)
                .into_any_element()
        }
        PhoneDialog::Card => card_frame_style(v_flex(), cx)
            .debug_selector(|| "modal-card".into())
            .w_full()
            .overflow_hidden()
            .child(
                div()
                    .id("modal-card-scroll")
                    .max_h(viewport_height - insets.top - insets.bottom - DIALOG_MARGIN * 2.)
                    .overflow_y_scroll()
                    .child(modal),
            )
            .into_any_element(),
    }
}

/// A FullSheet's header: the title at the left, then Cancel and the dialog's action at the
/// right.
pub(crate) fn sheet_header(
    title: impl Into<SharedString>,
    on_cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    action: Option<AnyElement>,
    cx: &App,
) -> gpui::Div {
    h_flex()
        .debug_selector(|| "sheet-header".into())
        .h(px(52.))
        .px_4()
        .gap_2()
        .child(div().flex_1().min_w_0().child(sheet_title(title, cx)))
        .child(
            div()
                .debug_selector(|| "sheet-header-cancel".into())
                .flex_none()
                .child(
                    ActionButton::new("sheet-header-cancel", "Cancel")
                        .style(ActionStyle::Ghost)
                        .size(ActionSize::Touch)
                        .on_click(on_cancel),
                ),
        )
        .children(action)
}

/// The header's action: the sheet's primary button.
pub(crate) fn sheet_header_action(
    label: impl Into<SharedString>,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .debug_selector(|| "sheet-header-action".into())
        .flex_none()
        .child(
            ActionButton::new("sheet-header-action", label)
                .style(ActionStyle::Primary)
                .size(ActionSize::Touch)
                .disabled(disabled)
                .on_click(on_click),
        )
        .into_any_element()
}

/// A dialog's part over its foot, for its heading and what it says or asks. It scrolls when
/// the window is too low for it; a sheet scrolls whole.
pub(crate) fn dialog_body(window: &Window) -> gpui::Stateful<gpui::Div> {
    v_flex().id("dialog-body").gap_3().map(|body| {
        if in_sheet(window) {
            body.px_4().pt_3().pb_2()
        } else {
            body.p_5().min_h_0().overflow_y_scroll()
        }
    })
}

/// A dialog's title, larger in a sheet. It wraps, as a question's names what it deletes, up to
/// a few lines, so a thread's endless title can't push the buttons out of the window.
pub(crate) fn dialog_title(title: impl Into<SharedString>, window: &Window, cx: &App) -> gpui::Div {
    let size = if in_sheet(window) {
        SHEET_TITLE_SIZE.into()
    } else {
        rems_from_px(DIALOG_TITLE_SIZE).into()
    };
    title_text(title, size, cx).line_clamp(4)
}

/// A question's heading, in the confirms and the prompts alike: its icon on a tile of its
/// color, then the title, which wraps.
pub(crate) fn question_heading(
    icon: IconName,
    color: Color,
    title: impl Into<SharedString>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    h_flex()
        .gap_3()
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(color.color(cx).opacity(0.12))
                .child(Icon::new(icon).size(IconSize::Medium).color(color)),
        )
        .child(dialog_title(title, window, cx).flex_1())
}

/// What a question says under its heading.
pub(crate) fn question_line(line: impl Into<SharedString>) -> Label {
    Label::new(line)
        .size(LabelSize::Custom(rems_from_px(CONTROL_TEXT_SIZE)))
        .color(Color::Muted)
}

/// A dialog's title with the line that says what it's for.
pub(crate) fn dialog_heading(
    title: impl Into<SharedString>,
    line: impl Into<SharedString>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    v_flex()
        .child(dialog_title(title, window, cx))
        .child(dialog_line(line))
}

/// The line under a dialog's title.
pub(crate) fn dialog_line(line: impl Into<SharedString>) -> Label {
    Label::new(line).size(LabelSize::Small).color(Color::Muted)
}

/// A dialog's foot, the confirms' for every dialog: its note at the left, if it has one, and
/// its buttons at the right, under a line. In a sheet the note goes over the buttons, which
/// share the row. What went wrong goes over it, in [`dialog_error`].
pub(crate) fn dialog_footer(
    note: Option<AnyElement>,
    buttons: Vec<AnyElement>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let foot = if in_sheet(window) {
        v_flex().px_4().pt_2().pb_4().gap_3().children(note).child(
            h_flex().gap_2().children(
                buttons
                    .into_iter()
                    .map(|button| div().flex_1().min_w_0().child(button).into_any_element()),
            ),
        )
    } else {
        h_flex()
            .flex_none()
            .px_5()
            .py_3()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .child(div().flex_1().min_w_0().children(note))
            .children(buttons)
    };
    foot.debug_selector(|| "dialog-foot".into())
}

/// A foot's note: what the dialog's main button does or needs.
pub(crate) fn footer_note(note: impl Into<SharedString>) -> AnyElement {
    Label::new(note)
        .size(LabelSize::Small)
        .color(Color::Muted)
        .into_any_element()
}

/// Why what the dialog was for didn't happen, over its foot, where a long reason has the
/// dialog's whole width.
pub(crate) fn dialog_error(error: impl Into<SharedString>, window: &Window) -> gpui::Div {
    error_line(error)
        .debug_selector(|| "dialog-error".into())
        .map(|line| {
            if in_sheet(window) {
                line.px_4().pb_2()
            } else {
                line.px_5().pb_3()
            }
        })
}

/// What a button in a dialog's foot does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FooterRole {
    /// Leaves without doing it, as Cancel and Back do: plain, or outlined in a sheet.
    Cancel,
    /// What the dialog is for, in the accent.
    Primary,
    /// As [`Self::Primary`], in red where it deletes something for good.
    Danger,
}

/// A button in a dialog's foot; in a sheet it's a touch tall and fills its share of the row.
/// Tests find it by its id.
pub(crate) fn footer_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    role: FooterRole,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &Window,
) -> AnyElement {
    let id = id.into();
    let sheet = in_sheet(window);
    let style = match role {
        FooterRole::Cancel if sheet => ActionStyle::Outline,
        FooterRole::Cancel => ActionStyle::Ghost,
        FooterRole::Primary => ActionStyle::Primary,
        FooterRole::Danger => ActionStyle::Danger,
    };
    div()
        .debug_selector(|| id.to_string())
        .child(
            ActionButton::new(id, label)
                .style(style)
                .when(sheet, |button| button.size(ActionSize::Sheet))
                .disabled(disabled)
                .on_click(on_click),
        )
        .into_any_element()
}

/// A labelled text field, with its description under it.
pub(crate) fn dialog_field(
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    input: Entity<TextInput>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    v_flex()
        .gap_1()
        .child(field_label(title).when(in_sheet(window), |label| label.size(LabelSize::Default)))
        .child(dialog_input(&input, false, window, cx))
        .children(description.map(dialog_line))
}

/// A dialog's text field, ringed while it's typed in, or red while what's in it won't do. In a
/// sheet the frame is a 44 px touch target with 16 px text (iOS zooms on focus under 16).
pub(crate) fn dialog_input(
    input: &Entity<TextInput>,
    is_invalid: bool,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    if in_sheet(window) {
        sheet_input_frame(cx)
            .when(input.focus_handle(cx).is_focused(window), |frame| {
                frame.border_color(cx.theme().colors().border_focused)
            })
            .when(is_invalid, |frame| {
                frame.border_color(cx.theme().status().error)
            })
            .child(div().flex_1().min_w_0().child(input.clone()))
    } else {
        text_field(input, is_invalid, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_dialog_width_clamps_to_the_window_less_margins() {
        assert_eq!(fit_dialog_width(px(512.), px(1200.)), px(512.));
        assert_eq!(fit_dialog_width(px(512.), px(480.)), px(456.));
        assert_eq!(fit_dialog_width(px(512.), px(600.)), px(512.));
        assert_eq!(fit_dialog_width(px(608.), px(600.)), px(576.));
        assert_eq!(fit_dialog_width(px(512.), px(10.)), px(0.));
    }
}
