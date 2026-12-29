//! How every dialog fits its window (`design/mobile-view`, topic 13 A): one helper for every
//! dialog's width, so none is ever wider than its window, and the sheets they become under
//! the phone breakpoint — a bottom sheet when short, a full-height sheet with the action in
//! its header when long, a card at the top for pickers.
//!
//! And what a dialog is made of, the same for every one (`design/consistency`, topic 12):
//! [`dialog_surface`] in [`DialogFrame::Card`] around a [`dialog_body`], with its
//! [`dialog_heading`] and [`dialog_field`]s, and a [`dialog_footer`] of [`footer_button`]s.
//! The pickers (Go To, New Thread, the command palette) keep Zed's frame.

use gpui::{
    AbsoluteLength, AnyElement, AnyView, App, BoxShadow, ClickEvent, Entity, FontWeight, Pixels,
    SharedString, Window, div, px,
};
use text_input::TextInput;
use ui::prelude::*;

use crate::controls::{
    ActionButton, ActionSize, ActionStyle, CARD_CORNER_RADIUS, CONTROL_TEXT_SIZE, card_frame_style,
    field_label, text_field,
};
use crate::responsive::SafeAreaInsets;
use crate::theme_colors::dialog_footer_fill;

/// The gap a dialog keeps from the window's edges when the window is narrower than it.
pub(crate) const DIALOG_MARGIN: Pixels = px(12.);
/// The dimmed app left showing above a sheet.
pub(crate) const SHEET_TOP_GAP: Pixels = px(24.);
pub(crate) const SHEET_CORNER_RADIUS: Pixels = px(18.);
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
            DialogFrame::Picker => surface.elevation_3(cx),
            DialogFrame::Card => card_frame_style(surface, cx),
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

/// The grabber a sheet shows at its top (decorative; sheets don't drag).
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
        .rounded(px(10.))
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
        PhoneDialog::Card => {
            let colors = cx.theme().colors();
            v_flex()
                .debug_selector(|| "modal-card".into())
                .w_full()
                .rounded(px(12.))
                .border_1()
                .border_color(colors.border)
                .bg(colors.elevated_surface_background)
                .shadow(vec![
                    BoxShadow::new(px(0.), px(24.), gpui::black().opacity(0.45))
                        .blur_radius(px(64.)),
                ])
                .overflow_hidden()
                .child(
                    div()
                        .id("modal-card-scroll")
                        .max_h(viewport_height - insets.top - insets.bottom - DIALOG_MARGIN * 2.)
                        .overflow_y_scroll()
                        .child(modal),
                )
                .into_any_element()
        }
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
/// its buttons at the right, on a faint fill under a line. In a sheet the note goes over the
/// buttons, which share the row.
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
            .bg(dialog_footer_fill(cx))
            // The frame clips to a square: unrounded, the fill showed past its corners.
            .rounded_b(CARD_CORNER_RADIUS - px(1.))
            .child(div().flex_1().min_w_0().children(note))
            .children(buttons)
    };
    foot.debug_selector(|| "dialog-foot".into())
}

/// A foot's note: what the dialog's main button does or needs, or in red why it failed.
pub(crate) fn footer_note(note: impl Into<SharedString>, color: Color) -> AnyElement {
    Label::new(note)
        .size(LabelSize::Small)
        .color(color)
        .into_any_element()
}

/// What a button in a dialog's foot does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FooterRole {
    /// Leaves without doing it, as Cancel and Back do: plain, or outlined in a sheet.
    Cancel,
    /// What the dialog is for, in the accent's tint.
    Primary,
    /// As [`Self::Primary`], in red where it deletes or stops something.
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
