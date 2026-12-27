//! The look of the panel's rows, as t3code's thread details draws them
//! (`threadDetailsPanelStyles.ts`, PR #24865 with #25251): 32 px rows, 13 px medium text at
//! 80% of the text's color, one muted 16 px icon in front, a quiet fill on hover with 8 px
//! corners, and faint hairlines between sections.

use gpui::{App, FontWeight, Hsla, Pixels, Stateful, px};
use ui::prelude::*;

use crate::controls::fold_arrow;

/// t3code's `h-8`.
pub(crate) const ROW_HEIGHT: Pixels = px(32.);
/// t3code's `px-2.5` and `gap-2.5`, between a row's edge, its icon and its label.
pub(crate) const ROW_PADDING: Pixels = px(10.);
/// t3code's `text-[13px]`.
const ROW_TEXT_SIZE: f32 = 13.;
/// t3code's `text-foreground/80`.
const ROW_TEXT_SHARE: f32 = 0.8;
/// t3code's `dark:hover:bg-white/[0.08]`, as the theme's text, which is light on a dark theme.
const DARK_HOVER_SHARE: f32 = 0.08;
/// t3code's `hover:bg-black/[0.035]` on a light theme.
const LIGHT_HOVER_ALPHA: f32 = 0.035;
/// t3code's `border-border/65`.
const HAIRLINE_SHARE: f32 = 0.65;
/// t3code's meters' `h-[3px]`: the foot's usage and machine load bars.
pub(crate) const BAR_HEIGHT: Pixels = px(3.);
/// t3code's track, `dark:bg-muted-foreground/20`.
const DARK_TRACK_SHARE: f32 = 0.2;
/// t3code's track on a light theme, `bg-muted-foreground/30`.
const LIGHT_TRACK_SHARE: f32 = 0.3;
/// t3code's tick, `bg-foreground/75`.
const TICK_SHARE: f32 = 0.75;

/// A row's fill while hovered, pressed, or while its menu is open.
pub(crate) fn row_hover(cx: &App) -> Hsla {
    let theme = cx.theme();
    if theme.appearance().is_light() {
        gpui::black().opacity(LIGHT_HOVER_ALPHA)
    } else {
        theme.colors().text.opacity(DARK_HOVER_SHARE)
    }
}

/// A row's text color.
pub(crate) fn row_text(cx: &App) -> Hsla {
    cx.theme().colors().text.opacity(ROW_TEXT_SHARE)
}

/// A bar's track, in the muted text's color so it shows on every theme: `element.background`
/// can match the panel (One Dark's #2e343e on #2f343e), which left a bar a floating stub.
pub(crate) fn bar_track(cx: &App) -> Hsla {
    let theme = cx.theme();
    let share = if theme.appearance().is_light() {
        LIGHT_TRACK_SHARE
    } else {
        DARK_TRACK_SHARE
    };
    theme.colors().text_muted.opacity(share)
}

/// A bar's tick, where even spending would be.
pub(crate) fn bar_tick(cx: &App) -> Hsla {
    cx.theme().colors().text.opacity(TICK_SHARE)
}

/// The line between the panel's sections, and a split row's divider.
pub(crate) fn hairline(cx: &App) -> Hsla {
    cx.theme().colors().border.opacity(HAIRLINE_SHARE)
}

/// A row's label.
pub(crate) fn row_label(text: impl Into<SharedString>, cx: &App) -> Label {
    Label::new(text)
        .size(LabelSize::Custom(rems_from_px(ROW_TEXT_SIZE)))
        .weight(FontWeight::MEDIUM)
        .color(Color::Custom(row_text(cx)))
}

/// A row's leading icon, muted.
pub(crate) fn row_icon(icon: IconName) -> Icon {
    Icon::new(icon).size(IconSize::Medium).color(Color::Muted)
}

/// A row's chevron, muted as its icon.
pub(crate) fn row_chevron(icon: IconName) -> Icon {
    Icon::new(icon).size(IconSize::Medium).color(Color::Muted)
}

/// The arrow of a row that opens in place, in the column of the others' chevrons.
pub(crate) fn fold_chevron(is_open: bool) -> impl IntoElement {
    h_flex()
        .w(IconSize::Medium.rems())
        .flex_none()
        .justify_center()
        .child(fold_arrow(is_open))
}

/// A row, without its hover: a split row's halves and rows that don't click have none.
pub(crate) fn row_frame(id: impl Into<ElementId>) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(ROW_HEIGHT)
        .flex_none()
        .min_w_0()
        .px(ROW_PADDING)
        .gap(ROW_PADDING)
        .rounded_lg()
}

/// A row's label, truncated, for rows built where the theme isn't at hand: it takes its color
/// as it's drawn.
#[derive(IntoElement)]
pub(crate) struct RowLabel(pub SharedString);

impl RenderOnce for RowLabel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        row_label(self.0, cx).truncate()
    }
}
