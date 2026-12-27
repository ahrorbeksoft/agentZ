//! agentZ's own controls for the login, account and input-request surfaces, where `ui`'s
//! styles fall short: buttons with a solid accent or red fill, a field frame with a focus
//! ring, an account avatar, an agent's icon on its account's color, an icon tile, a one-time
//! code in boxes, a dialog's frame, and the Usage and Stats sheets' large figures.

use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, ElementId, Entity, Focusable as _, Font, FontWeight,
    Hsla, SharedString, TextAlign, TextRun, Window, canvas, div, linear_color_stop,
    linear_gradient, point,
};
use text_input::TextInput;
use ui::{CommonAnimationExt as _, prelude::*};
use util::ResultExt as _;

use crate::status_marks::render_failed_icon;

/// What a field's text, and a button's label, are set in.
pub(crate) const CONTROL_TEXT_SIZE: f32 = 13.;
pub(crate) const FIELD_HEIGHT: Pixels = px(28.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActionStyle {
    /// Filled with the accent color: the one thing to do next.
    Primary,
    /// Filled red: a confirmed destructive action.
    Danger,
    Outline,
    Ghost,
}

/// How big an [`ActionButton`] is: the desktop default, or a touch size for phone sheets
/// (`design/mobile-view`, topic 16 D's 44 px targets).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActionSize {
    /// Today's button: 28 px tall, 13 px text.
    Default,
    /// 40 px tall, 15 px text: a sheet header's action.
    Touch,
    /// 44 px tall, 15 px text, filling its row: a sheet's footer buttons.
    Sheet,
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A text button in one of [`ActionStyle`]'s styles.
#[derive(IntoElement)]
pub(crate) struct ActionButton {
    id: ElementId,
    label: SharedString,
    style: ActionStyle,
    size: ActionSize,
    end_icon: Option<Icon>,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl ActionButton {
    pub(crate) fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            style: ActionStyle::Outline,
            size: ActionSize::Default,
            end_icon: None,
            disabled: false,
            on_click: None,
        }
    }

    pub(crate) fn style(mut self, style: ActionStyle) -> Self {
        self.style = style;
        self
    }

    pub(crate) fn size(mut self, size: ActionSize) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn end_icon(mut self, icon: impl Into<Icon>) -> Self {
        self.end_icon = Some(icon.into());
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for ActionButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let transparent = gpui::transparent_black();
        // Zed's button styles (`design/theme-colors`, topic 3): the main action and a
        // destructive one tinted, as `ButtonStyle::Tinted`, an outlined one filled with the
        // element color, as `ButtonStyle::Filled`, and a ghost one plain.
        let (background, border, text) = match self.style {
            ActionStyle::Primary => (
                status.info_background,
                status.info_border,
                colors.text_accent,
            ),
            ActionStyle::Danger => (status.error_background, status.error_border, status.error),
            ActionStyle::Outline => (colors.element_background, transparent, colors.text),
            ActionStyle::Ghost => (transparent, transparent, colors.text),
        };
        let theme = cx.theme();
        let (hover, pressed) = match self.style {
            ActionStyle::Primary | ActionStyle::Danger => (
                theme.darken(background, 0.05, 0.2),
                theme.darken(background, 0.08, 0.25),
            ),
            ActionStyle::Outline => (colors.element_hover, colors.element_active),
            ActionStyle::Ghost => (colors.ghost_element_hover, colors.ghost_element_active),
        };
        let is_filled = matches!(self.style, ActionStyle::Primary | ActionStyle::Danger);
        let icon_color = if is_filled {
            Color::Custom(text)
        } else {
            Color::Muted
        };
        let (height, padding, radius, label_size) = match self.size {
            ActionSize::Default => (px(28.), px(11.), px(6.), CONTROL_TEXT_SIZE),
            ActionSize::Touch => (px(40.), px(14.), px(10.), 15.),
            ActionSize::Sheet => (px(44.), px(14.), px(10.), 15.),
        };
        h_flex()
            .id(self.id)
            .map(|this| match self.size {
                ActionSize::Sheet => this.w_full(),
                _ => this.flex_none(),
            })
            .h(height)
            .px(padding)
            .gap(px(6.))
            .justify_center()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(background)
            .text_size(rems_from_px(label_size))
            .font_weight(if is_filled {
                FontWeight::SEMIBOLD
            } else if self.size == ActionSize::Sheet {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(text)
            .whitespace_nowrap()
            .map(|this| match self.on_click {
                Some(on_click) if !self.disabled => this
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
                    .on_click(on_click),
                _ => this,
            })
            .when(self.disabled, |this| this.opacity(0.45))
            .child(self.label)
            .children(self.end_icon.map(|icon| icon.color(icon_color)))
    }
}

/// Text on an accent or red fill: dark on a dark theme's light fills, white on a light one's.
pub(crate) fn on_fill_color(cx: &App) -> Hsla {
    if cx.theme().appearance().is_light() {
        gpui::white()
    } else {
        gpui::hsla(220. / 360., 0.15, 0.1, 1.)
    }
}

/// The frame a text field sits in. A focused field has an accent ring, an invalid one a red
/// border.
pub(crate) fn field_frame(is_focused: bool, is_invalid: bool, cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    let status = cx.theme().status();
    let (border, ring) = if is_invalid {
        (status.error, status.error.opacity(0.18))
    } else {
        (colors.border_focused, colors.text_accent.opacity(0.16))
    };
    h_flex()
        .h(FIELD_HEIGHT)
        .min_w_0()
        .px(px(9.))
        .gap_1p5()
        .overflow_hidden()
        .rounded(px(6.))
        .border_1()
        .border_color(if is_focused || is_invalid {
            border
        } else {
            colors.border
        })
        .bg(colors.editor_background)
        .text_size(rems_from_px(CONTROL_TEXT_SIZE))
        .when(is_focused, |this| {
            this.shadow(vec![
                BoxShadow::new(px(0.), px(0.), ring).spread_radius(px(3.)),
            ])
        })
}

/// A text input in its frame, ringed while it has focus. One that wraps grows with its rows.
pub(crate) fn text_field(
    input: &Entity<TextInput>,
    is_invalid: bool,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let input_state = input.read(cx);
    let is_focused = input_state.focus_handle(cx).is_focused(window);
    field_frame(is_focused, is_invalid, cx)
        .when(input_state.wraps(), |frame| {
            frame.h_auto().min_h(FIELD_HEIGHT).py(px(2.))
        })
        .child(div().flex_1().min_w_0().child(input.clone()))
}

/// A field's label above it.
pub(crate) fn field_label(text: impl Into<SharedString>) -> Label {
    Label::new(text).size(LabelSize::Small).color(Color::Muted)
}

/// A square with rounded corners holding an icon: an agent's, or a login method's.
pub(crate) fn icon_tile(icon: Icon, size: Pixels, cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    let radius = if size >= px(48.) {
        px(12.)
    } else if size >= px(36.) {
        px(8.)
    } else {
        px(6.)
    };
    div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius)
        .border_1()
        .border_color(colors.border)
        .bg(colors.element_background)
        .child(icon.size(IconSize::Custom(rems_from_px(
            (f32::from(size) / 2.).round(),
        ))))
}

/// An agent's icon for a thread: as it is, or white on a rounded square in the thread's
/// account's color ([`account_fill_color`]) while its agent has more than one account, as the
/// accounts round's pick D draws it.
#[derive(Clone, IntoElement)]
pub(crate) struct AgentIcon {
    icon: Icon,
    size: IconSize,
    account_color: Option<Hsla>,
}

impl AgentIcon {
    pub(crate) fn new(icon: Icon, account_color: Option<Hsla>) -> Self {
        Self {
            icon,
            size: IconSize::default(),
            account_color,
        }
    }

    pub(crate) fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    /// The agent's icon alone, where there's no room for its account's color.
    pub(crate) fn into_icon(self) -> Icon {
        self.icon
    }

    /// The icon's color off the account's; on it, the icon is white.
    pub(crate) fn color(mut self, color: Color) -> Self {
        self.icon = self.icon.color(color);
        self
    }
}

impl From<Icon> for AgentIcon {
    fn from(icon: Icon) -> Self {
        Self::new(icon, None)
    }
}

impl RenderOnce for AgentIcon {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let Some(background) = self.account_color else {
            return self.icon.size(self.size).into_any_element();
        };
        // The square takes the bare icon's place, so nothing around it moves, and the icon
        // shrinks inside it, as in the design (a 10px icon on a 14px square).
        let side = self.size.rems();
        div()
            .size(side)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(side / 3.5_f32)
            .bg(background)
            .child(
                self.icon
                    .size(IconSize::Custom(side - rems_from_px(4_f32)))
                    .color(Color::Custom(gpui::white())),
            )
            .into_any_element()
    }
}

/// A round avatar with the account's initial, as t3code shows an account, in the account's
/// color or else the theme's accent.
pub(crate) fn avatar(name: &str, color: Option<Hsla>, size: Pixels, cx: &App) -> AnyElement {
    let accent = color.unwrap_or(cx.theme().colors().text_accent);
    let initial: SharedString = name
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().collect::<String>())
        .unwrap_or_default()
        .into();
    let text_size = rems_from_px((f32::from(size) * 13. / 32.).round().max(9.));
    let text_color = on_fill_color(cx);
    div()
        .size(size)
        .flex_none()
        .rounded_full()
        .bg(linear_gradient(
            135.,
            linear_color_stop(accent.blend(gpui::white().opacity(0.3)), 0.),
            linear_color_stop(accent.blend(gpui::black().opacity(0.15)), 1.),
        ))
        // Painted rather than laid out as text: a text element rounds its width up and
        // centers the font's whole line box, which left the letter off center in the circle.
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, cx| {
                    let font = Font {
                        weight: FontWeight::SEMIBOLD,
                        ..window.text_style().font()
                    };
                    let font_size = text_size.to_pixels(window.rem_size());
                    let line = window.text_system().shape_line(
                        initial.clone(),
                        font_size,
                        &[TextRun {
                            len: initial.len(),
                            font: font.clone(),
                            color: text_color,
                            ..TextRun::default()
                        }],
                        None,
                    );
                    let font_id = window.text_system().resolve_font(&font);
                    let cap_height = window.text_system().cap_height(font_id, font_size);
                    let baseline = bounds.center().y + cap_height / 2.;
                    let origin = point(bounds.center().x - line.width / 2., baseline - line.ascent);
                    line.paint(
                        origin,
                        line.ascent + line.descent,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                    .log_err();
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// The colors an account can be given, from t3code's project colors: Tailwind's 600 shade,
/// which an account keeps as `#rrggbb`, and the 400 shade dark themes show it in.
pub(crate) const ACCOUNT_COLORS: [(&str, u32, u32); 8] = [
    ("Red", 0xdc2626, 0xf87171),
    ("Orange", 0xea580c, 0xfb923c),
    ("Yellow", 0xca8a04, 0xfacc15),
    ("Green", 0x16a34a, 0x4ade80),
    ("Teal", 0x0d9488, 0x2dd4bf),
    ("Blue", 0x2563eb, 0x60a5fa),
    ("Purple", 0x9333ea, 0xc084fc),
    ("Pink", 0xdb2777, 0xf472b6),
];

/// How an account's color is kept.
pub(crate) fn color_hex(color: u32) -> String {
    format!("#{color:06x}")
}

/// How much of its saturation an account's color keeps as it's drawn: Tailwind's shades at
/// full strength glowed beside the theme's grays, behind agents' icons most of all.
const ACCOUNT_COLOR_SATURATION: f32 = 0.6;

fn softened(color: Hsla) -> Hsla {
    Hsla {
        s: color.s * ACCOUNT_COLOR_SATURATION,
        ..color
    }
}

/// An account's color in the current theme: one of [`ACCOUNT_COLORS`] in the theme's shade,
/// any other `#rrggbb` as it is, softened.
pub(crate) fn account_color(hex: &str, cx: &App) -> Option<Hsla> {
    let is_light = cx.theme().appearance().is_light();
    if let Some((_, light, dark)) = ACCOUNT_COLORS
        .iter()
        .find(|(_, light, _)| color_hex(*light).eq_ignore_ascii_case(hex))
    {
        return Some(softened(
            gpui::rgb(if is_light { *light } else { *dark }).into(),
        ));
    }
    gpui::Rgba::try_from(hex)
        .ok()
        .map(|color| softened(color.into()))
}

/// An account's color behind white, in every theme: as it's kept, which for
/// [`ACCOUNT_COLORS`] is the darker shade, softened.
pub(crate) fn account_fill_color(hex: &str) -> Option<Hsla> {
    gpui::Rgba::try_from(hex)
        .ok()
        .map(|color| softened(color.into()))
}

/// A round badge for an account the agent didn't name: a person with a check.
pub(crate) fn account_badge(size: Pixels, cx: &App) -> AnyElement {
    let status = cx.theme().status();
    div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(status.success_background)
        .child(
            Icon::new(IconName::UserCheck)
                .size(IconSize::Custom(rems_from_px(
                    (f32::from(size) * 0.45).round().max(10.),
                )))
                .color(Color::Success),
        )
        .into_any_element()
}

/// A one-time code, a character to a box, as device logins show it.
pub(crate) fn code_boxes(code: &str, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    h_flex()
        .gap(px(6.))
        .font_buffer(cx)
        .text_size(rems_from_px(18_f32))
        .children(code.chars().map(|character| {
            if character == '-' || character == ' ' {
                div()
                    .w(px(8.))
                    .h(px(2.))
                    .rounded_sm()
                    .bg(colors.text_muted)
                    .into_any_element()
            } else {
                div()
                    .w(px(30.))
                    .h(px(38.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor_background)
                    .child(character.to_string())
                    .into_any_element()
            }
        }))
        .into_any_element()
}

/// A key's symbol in a small outlined box, for hints such as "⏎ to submit".
pub(crate) fn key_hint(key: &'static str, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    div()
        .h(px(16.))
        .px(px(4.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(colors.border)
        .text_size(rems_from_px(10.5_f32))
        .text_color(colors.text_muted)
        .child(key)
        .into_any_element()
}

/// The card frame's style, shared by [`dialog_frame`] and dialog_layout's card surface so
/// both draw the same raised card.
pub(crate) fn card_frame_style(frame: gpui::Div, cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    frame
        .rounded(px(12.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.elevated_surface_background)
        .shadow(vec![
            BoxShadow::new(px(0.), px(24.), gpui::black().opacity(0.45)).blur_radius(px(64.)),
        ])
}

/// A dialog's frame, as Add Account's: a raised card with t3code's soft shadow.
pub(crate) fn dialog_frame(cx: &App) -> gpui::Div {
    card_frame_style(v_flex(), cx).overflow_hidden()
}

/// A dialog's title, over its body.
pub(crate) fn dialog_title(title: impl Into<SharedString>) -> gpui::Div {
    div()
        .mb_1()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(title.into())
}

/// A figure the Usage and Stats sheets set large: on the app's headline scale, so it grows
/// with the text size as the rest of the app does, and semibold as Settings' headings.
pub(crate) fn render_figure_text(
    text: impl Into<SharedString>,
    size: HeadlineSize,
    color: Color,
    cx: &App,
) -> gpui::Div {
    div()
        .text_size(size.rems())
        .line_height(size.line_height())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color.color(cx))
        .whitespace_nowrap()
        .child(text.into())
}

/// A small colored dot, for a status.
pub(crate) fn status_dot(color: Hsla) -> gpui::Div {
    div().size(px(7.)).flex_none().rounded_full().bg(color)
}

/// A status in a tinted badge with a dot, as beside an agent's name.
pub(crate) fn status_badge(label: impl Into<SharedString>, color: Hsla) -> AnyElement {
    marked_badge(div().size(px(6.)).rounded_full().bg(color), label, color)
}

/// The badge of what failed, with the mark that has everywhere in place of the dot.
pub(crate) fn failed_badge(label: impl Into<SharedString>, cx: &App) -> AnyElement {
    marked_badge(
        render_failed_icon().size(IconSize::XSmall),
        label,
        cx.theme().status().error,
    )
}

fn marked_badge(mark: impl IntoElement, label: impl Into<SharedString>, color: Hsla) -> AnyElement {
    h_flex()
        .h(px(18.))
        .px(px(6.))
        .gap(px(5.))
        .flex_none()
        .rounded(px(4.))
        .bg(color.opacity(0.1))
        .text_size(rems_from_px(11_f32))
        .text_color(color)
        .whitespace_nowrap()
        .child(mark)
        .child(label.into())
        .into_any_element()
}

/// A spinner, the icon Zed spins for work in progress.
pub(crate) fn spinner(color: Color) -> AnyElement {
    Icon::new(IconName::ArrowCircle)
        .size(IconSize::Small)
        .color(color)
        .with_rotate_animation(2)
        .into_any_element()
}

/// What the link's page is on, for "Open github.com".
pub(crate) fn link_host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_string())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use gpui::{TestAppContext, prelude::*, px, size};

    use super::{ACCOUNT_COLORS, Color, color_hex, spinner};

    struct Spinner {
        renders: Rc<Cell<usize>>,
    }

    impl gpui::Render for Spinner {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            spinner(Color::Muted)
        }
    }

    /// A spinner turns as the window presents its last frame again, with no render (Zed's timed
    /// transformations), where it once rendered its view 60 times a second, and the main thread
    /// with it.
    #[gpui::test]
    fn a_spinner_turns_without_rendering_its_view_again(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let renders = Rc::new(Cell::new(0));
        cx.open_window(size(px(100.), px(100.)), {
            let renders = renders.clone();
            move |_, _| Spinner { renders }
        });
        cx.run_until_parked();
        let before = renders.get();
        for _ in 0..100 {
            cx.executor().advance_clock(Duration::from_millis(10));
            cx.run_until_parked();
        }
        assert_eq!(
            renders.get() - before,
            0,
            "a spinner rendered its view again"
        );
    }

    /// The server gives accounts colors from the menu's, as kept.
    #[test]
    fn gives_accounts_the_colors_the_menu_lists() {
        let listed = ACCOUNT_COLORS.map(|(_, kept, _)| color_hex(kept));
        assert_eq!(listed, agentz_protocol::accounts::ACCOUNT_COLORS);
    }
}
