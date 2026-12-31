//! agentZ's own controls, where `ui`'s styles fall short: buttons with a solid accent or red
//! fill, the switch between a few choices, fields with a focus ring, an error's line, an account
//! avatar, an agent's icon on its account's color, an icon tile, a one-time code in boxes, a
//! dialog's frame, the Usage and Stats sheets' large figures, and a page with nothing to show
//! yet (`controls/empty_page.rs`). And what the whole app draws
//! one way: the arrow of what opens in place, Stop, and a list with nothing in it.

mod empty_page;

use std::rc::Rc;

pub(crate) use empty_page::{EmptyPageButton, empty_page, focus_next_button};

use gpui::{
    AbsoluteLength, AnyElement, AnyView, App, BoxShadow, ClickEvent, ElementId, Entity,
    Focusable as _, Font, FontWeight, Hsla, MouseButton, SharedString, TextAlign, TextRun, Window,
    canvas, div, linear_color_stop, linear_gradient, point,
};
use text_input::TextInput;
use ui::{
    ToggleButtonGroup, ToggleButtonGroupSize, ToggleButtonGroupStyle, ToggleButtonSimple, Tooltip,
    prelude::*,
    utils::{TOUCH_HEIGHT, has_touch_sizes},
};
use util::ResultExt as _;

use crate::status_marks::render_failed_icon;
use crate::theme_colors::{ActionColors, danger_fill, dark_words, main_fill, words_on_tint};

/// What a field's text, and a button's label, are set in.
pub(crate) const CONTROL_TEXT_SIZE: f32 = 13.;
pub(crate) const FIELD_HEIGHT: Rems = rems(1.75);
/// How round a button a thumb presses is.
pub(crate) const TOUCH_RADIUS: Pixels = px(10.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActionStyle {
    /// Filled with the accent color: the one thing to do next.
    Primary,
    /// Filled red: deletes something for good.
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
    /// 36 px tall, 14 px text, filling its row: the one thing a login's card asks for.
    Wide,
    /// 44 px tall, 16 px text, filling its row: a sheet's footer buttons.
    Sheet,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
type TooltipBuilder = Box<dyn Fn(&mut Window, &mut App) -> AnyView + 'static>;

/// A text button in one of [`ActionStyle`]'s styles.
#[derive(IntoElement)]
pub(crate) struct ActionButton {
    id: ElementId,
    label: SharedString,
    style: ActionStyle,
    size: ActionSize,
    start_icon: Option<Icon>,
    end_icon: Option<Icon>,
    key_binding: Option<ui::KeyBinding>,
    disabled: bool,
    label_color: Option<Color>,
    tooltip: Option<TooltipBuilder>,
    is_touch_on_phone: bool,
    on_click: Option<ClickHandler>,
}

impl ActionButton {
    pub(crate) fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            style: ActionStyle::Outline,
            size: ActionSize::Default,
            start_icon: None,
            end_icon: None,
            key_binding: None,
            disabled: false,
            label_color: None,
            tooltip: None,
            is_touch_on_phone: false,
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

    pub(crate) fn start_icon(mut self, icon: impl Into<Icon>) -> Self {
        self.start_icon = Some(icon.into());
        self
    }

    pub(crate) fn end_icon(mut self, icon: impl Into<Icon>) -> Self {
        self.end_icon = Some(icon.into());
        self
    }

    /// The key that does the same, small and dim after the label.
    pub(crate) fn key_binding(mut self, key_binding: Option<ui::KeyBinding>) -> Self {
        self.key_binding = key_binding.map(|key_binding| key_binding.size(rems_from_px(10_f32)));
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Red words on a gray button: what it takes away doesn't come back, though it asks first.
    pub(crate) fn label_color(mut self, color: Color) -> Self {
        self.label_color = Some(color);
        self
    }

    /// Shown while it's disabled too, when it can say why.
    pub(crate) fn tooltip(
        mut self,
        tooltip: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        self.tooltip = Some(Box::new(tooltip));
        self
    }

    /// [`ActionSize::Touch`] under the phone breakpoint, for one outside a sheet.
    pub(crate) fn touch_on_phone(mut self) -> Self {
        self.is_touch_on_phone = true;
        self
    }

    pub(crate) fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

/// An [`ActionStyle`]'s colors.
#[derive(Clone, Copy)]
pub(crate) struct ActionLook {
    pub background: Hsla,
    pub border: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    /// The label's, and a filled button's icon and key too.
    pub text: Hsla,
}

impl ActionStyle {
    /// Whether it's solid, the one thing to do next, with its label semibold.
    fn is_filled(self) -> bool {
        matches!(self, Self::Primary | Self::Danger)
    }

    /// Solid for what the dialog or card is for, a gray fill for what else there is to do, and
    /// plain for leaving (`design/december-29`, topic 2 A).
    pub(crate) fn look(self, cx: &App) -> ActionLook {
        let colors = cx.theme().colors();
        let transparent = gpui::transparent_black();
        let filled = |fill: ActionColors| ActionLook {
            background: fill.background,
            border: transparent,
            hover: fill.hover,
            pressed: fill.pressed,
            text: fill.foreground,
        };
        match self {
            Self::Primary => filled(main_fill(cx)),
            Self::Danger => filled(danger_fill(cx)),
            Self::Outline => ActionLook {
                background: colors.element_background,
                border: transparent,
                hover: colors.element_hover,
                pressed: colors.element_active,
                text: colors.text,
            },
            Self::Ghost => ActionLook {
                background: transparent,
                border: transparent,
                hover: colors.ghost_element_hover,
                pressed: colors.ghost_element_active,
                text: colors.text,
            },
        }
    }
}

impl RenderOnce for ActionButton {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_for_fingers =
            has_touch_sizes(cx) || (self.is_touch_on_phone && crate::responsive::is_phone(window));
        if self.size == ActionSize::Default && is_for_fingers {
            self.size = ActionSize::Touch;
        }
        let colors = cx.theme().colors();
        let mut look = self.style.look(cx);
        let mut accessory = if self.style.is_filled() {
            Color::Custom(look.text)
        } else {
            Color::Muted
        };
        if let Some(color) = self.label_color {
            look.text = color.color(cx);
        }
        if self.size == ActionSize::Sheet && self.style == ActionStyle::Outline {
            look.border = colors.border;
        }
        // One that can't be used yet is a gray box with words that still read, whatever it will
        // do. Its label keeps its weight, so it doesn't change width once it can.
        if self.disabled {
            look.background = colors.element_disabled;
            look.border = colors.border;
            look.text = colors.text_disabled;
            accessory = Color::Disabled;
        }
        let (height, padding, radius, label_size) = match self.size {
            ActionSize::Default => (
                AbsoluteLength::from(FIELD_HEIGHT),
                px(11.),
                px(6.),
                CONTROL_TEXT_SIZE,
            ),
            // As big as a thumb needs, whatever the text size.
            ActionSize::Touch => (px(40.).into(), px(14.), TOUCH_RADIUS, 15.),
            ActionSize::Wide => (px(36.).into(), px(14.), px(8.), 14.),
            ActionSize::Sheet => (px(44.).into(), px(14.), TOUCH_RADIUS, 16.),
        };
        let focus_ring = if self.style.is_filled() {
            ui::utils::focus_ring_on_fill(look.background, look.text)
        } else {
            ui::utils::focus_ring(cx)
        };
        h_flex()
            .id(self.id)
            .map(|this| match self.size {
                ActionSize::Wide | ActionSize::Sheet => this.w_full(),
                _ => this.flex_none(),
            })
            .h(height)
            .px(padding)
            .gap(px(6.))
            .justify_center()
            .rounded(radius)
            .border_1()
            .border_color(look.border)
            .bg(look.background)
            .text_size(rems_from_px(label_size))
            .font_weight(if self.style.is_filled() {
                FontWeight::SEMIBOLD
            } else if self.size == ActionSize::Sheet {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(look.text)
            .whitespace_nowrap()
            .map(|this| match self.on_click {
                Some(on_click) if !self.disabled => this
                    .cursor_pointer()
                    .hover(move |style| style.bg(look.hover))
                    .active(move |style| style.bg(look.pressed))
                    .tab_index(0)
                    .focus_visible(move |style| style.shadow(focus_ring))
                    // As Zed's buttons: a click leaves the keys where they were, or they'd be
                    // lost with a button that goes once it's pressed.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    // Enter presses the button that has the keys, not what it does around it.
                    .on_action({
                        let on_click = on_click.clone();
                        move |_: &menu::Confirm, window, cx| {
                            on_click(&ClickEvent::default(), window, cx)
                        }
                    })
                    .on_click(move |event, window, cx| {
                        // The row it stands in may do something on a click too.
                        cx.stop_propagation();
                        on_click(event, window, cx)
                    }),
                _ => this,
            })
            .when_some(self.tooltip, |this, tooltip| this.tooltip(tooltip))
            .children(self.start_icon.map(|icon| icon.color(accessory)))
            .child(self.label)
            .children(self.end_icon.map(|icon| icon.color(accessory)))
            .children(
                self.key_binding
                    .map(|key_binding| key_binding.color(accessory)),
            )
    }
}

/// Makes a line or a card that's clicked a button for the keys too: a stop of the Tab order
/// with the focus ring, which Enter and Space press. A click leaves the keys where they were.
pub(crate) fn pressable(
    element: gpui::Stateful<gpui::Div>,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let ring = ui::utils::focus_ring(cx);
    let on_press = Rc::new(on_press);
    element
        .cursor_pointer()
        .tab_index(0)
        .focus_visible(move |style| style.shadow(ring))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_action({
            let on_press = on_press.clone();
            move |_: &menu::Confirm, window, cx| on_press(window, cx)
        })
        .on_click(move |_, window, cx| on_press(window, cx))
}

/// One of a few to pick, side by side: every such switch in the app (`design/december-29`,
/// topic 2b), as tall as the buttons and fields beside it and as wide as its words.
pub(crate) fn choice_switch<const COUNT: usize>(
    id: impl Into<SharedString>,
    choices: [ToggleButtonSimple; COUNT],
    picked: usize,
) -> ToggleButtonGroup<ToggleButtonSimple, COUNT> {
    wide_choice_switch(id, choices, picked, false).auto_width()
}

/// [`choice_switch`] across the whole dialog, a touch tall in a sheet.
pub(crate) fn wide_choice_switch<const COUNT: usize>(
    id: impl Into<SharedString>,
    choices: [ToggleButtonSimple; COUNT],
    picked: usize,
    in_sheet: bool,
) -> ToggleButtonGroup<ToggleButtonSimple, COUNT> {
    // `FIELD_HEIGHT`, or a touch target's, less the group's 1 px frame around its buttons.
    let (button_height, label_size) = if in_sheet {
        (
            AbsoluteLength::from(px(42.)),
            LabelSize::Custom(rems_from_px(15_f32)),
        )
    } else {
        (rems_from_px(26_f32).into(), LabelSize::Small)
    };
    ToggleButtonGroup::single_row(id, choices)
        .style(ToggleButtonGroupStyle::Outlined)
        .size(ToggleButtonGroupSize::Custom(button_height))
        .label_size(label_size)
        .selected_index(picked)
}

/// What went wrong, with the mark of anything that failed: a field's own mistake under it, or a
/// dialog's over its foot. The mark tells it from what's red or orange as an accent.
pub(crate) fn error_line(error: impl Into<SharedString>) -> gpui::Div {
    h_flex()
        .items_start()
        .gap_1p5()
        // Down to the middle of the first line.
        .child(
            div()
                .mt(rems_from_px(3_f32))
                .flex_none()
                .child(render_failed_icon().size(IconSize::XSmall)),
        )
        .child(
            div()
                .min_w_0()
                .child(Label::new(error).size(LabelSize::Small).color(Color::Error)),
        )
}

/// How tall a text field is: a finger's target where fingers work the window.
fn field_height(cx: &App) -> AbsoluteLength {
    if has_touch_sizes(cx) {
        TOUCH_HEIGHT.into()
    } else {
        FIELD_HEIGHT.into()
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
        (colors.border_focused, colors.border_focused.opacity(0.16))
    };
    h_flex()
        .h(field_height(cx))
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
            frame.h_auto().min_h(field_height(cx)).py(px(2.))
        })
        .child(div().flex_1().min_w_0().child(input.clone()))
}

/// The eye in a masked field's frame that shows what's typed and hides it again: in `inputs`
/// together, as a new password's two fields. Tests find it by its id.
pub(crate) fn reveal_button(
    id: impl Into<SharedString>,
    inputs: &[Entity<TextInput>],
    cx: &App,
) -> AnyElement {
    let id = id.into();
    let is_masked = inputs
        .first()
        .is_some_and(|input| input.read(cx).is_masked());
    let inputs = inputs.to_vec();
    div()
        .debug_selector({
            let id = id.clone();
            move || id.to_string()
        })
        .child(
            IconButton::new(
                id,
                if is_masked {
                    IconName::Eye
                } else {
                    IconName::EyeOff
                },
            )
            .icon_size(IconSize::XSmall)
            .tooltip(Tooltip::text(if is_masked { "Show" } else { "Hide" }))
            .on_click(move |_, _, cx| {
                for input in &inputs {
                    input.update(cx, |input, cx| input.set_masked(!is_masked, cx));
                }
            }),
        )
        .into_any_element()
}

/// The field that narrows a list to what's typed: the glass, then the words.
pub(crate) fn search_field(input: &Entity<TextInput>, window: &Window, cx: &App) -> gpui::Div {
    let is_focused = input.read(cx).focus_handle(cx).is_focused(window);
    field_frame(is_focused, false, cx)
        .child(
            Icon::new(IconName::MagnifyingGlass)
                .size(IconSize::Small)
                .color(Color::Muted),
        )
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
    let accent = color.unwrap_or(cx.theme().colors().border_focused);
    let initial: SharedString = name
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().collect::<String>())
        .unwrap_or_default()
        .into();
    let text_size = rems_from_px((f32::from(size) * 13. / 32.).round().max(10.));
    let text_color = if cx.theme().appearance().is_light() {
        gpui::white()
    } else {
        dark_words()
    };
    // A light theme's letter is white, so the fill only darkens there: lit up as in a dark
    // theme, it left the letter at under 4:1.
    let (top, bottom) = if cx.theme().appearance().is_light() {
        (accent, accent.blend(gpui::black().opacity(0.25)))
    } else {
        (
            accent.blend(gpui::white().opacity(0.3)),
            accent.blend(gpui::black().opacity(0.15)),
        )
    };
    div()
        .size(size)
        .flex_none()
        .rounded_full()
        .bg(linear_gradient(
            135.,
            linear_color_stop(top, 0.),
            linear_color_stop(bottom, 1.),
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

/// How round the corners of [`card_frame_style`]'s card are, its 1 px outline included.
pub(crate) const CARD_CORNER_RADIUS: Pixels = px(12.);

/// The card frame's style, shared by [`dialog_frame`] and dialog_layout's card surface so
/// both draw the same raised card.
pub(crate) fn card_frame_style(frame: gpui::Div, cx: &App) -> gpui::Div {
    let colors = cx.theme().colors();
    frame
        .rounded(CARD_CORNER_RADIUS)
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
pub(crate) fn status_badge(label: impl Into<SharedString>, color: Hsla, cx: &App) -> AnyElement {
    marked_badge(
        div().size(px(6.)).rounded_full().bg(color),
        label,
        color,
        cx,
    )
}

/// The badge of what failed, with the mark that has everywhere in place of the dot.
pub(crate) fn failed_badge(label: impl Into<SharedString>, cx: &App) -> AnyElement {
    marked_badge(
        render_failed_icon().size(IconSize::XSmall),
        label,
        cx.theme().status().error,
        cx,
    )
}

fn marked_badge(
    mark: impl IntoElement,
    label: impl Into<SharedString>,
    color: Hsla,
    cx: &App,
) -> AnyElement {
    const TINT: f32 = 0.1;
    h_flex()
        .h(px(18.))
        .px(px(6.))
        .gap(px(5.))
        .flex_none()
        .rounded(px(4.))
        .bg(color.opacity(TINT))
        .text_size(rems_from_px(11_f32))
        .text_color(words_on_tint(color, TINT, cx))
        .whitespace_nowrap()
        .child(mark)
        .child(label.into())
        .into_any_element()
}

/// The arrow of what opens in place, wherever it does: › closed, ⌄ open (design/consistency,
/// topic 5). A ⌄ that doesn't change is a menu's.
pub(crate) fn fold_arrow(is_open: bool) -> Icon {
    Icon::new(if is_open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    })
    .size(IconSize::XSmall)
    .color(Color::Muted)
}

/// Stop, wherever its word fits (design/consistency, topic 10): a running command's, with the
/// red ■ of every Stop. While the work stops it says "Stopping…", dimmed.
pub(crate) fn stop_button(id: impl Into<ElementId>, is_stopping: bool) -> Button {
    Button::new(id, if is_stopping { "Stopping…" } else { "Stop" })
        .style(ButtonStyle::Filled)
        .size(ButtonSize::Compact)
        .label_size(LabelSize::Small)
        .start_icon(
            Icon::new(IconName::Stop)
                .size(IconSize::XSmall)
                .color(Color::Error),
        )
        .disabled(is_stopping)
}

/// [`stop_button`]'s ■ where only an icon fits: a subthread's row, a server's.
pub(crate) fn stop_icon_button(id: impl Into<ElementId>, is_stopping: bool) -> IconButton {
    IconButton::new(id, IconName::Stop)
        .icon_size(IconSize::XSmall)
        .icon_color(Color::Error)
        .disabled(is_stopping)
}

/// Room a scrolling list keeps at the right of its rows: the scrollbar is drawn over the 4 to
/// 10 px from the edge, where it covered what a row ended in, a button too.
pub(crate) const SCROLLBAR_SPACE: Pixels = px(14.);

/// What every list says when nothing in it matches what's typed.
pub(crate) const NO_MATCHES: &str = "No matches";

/// What a list with no rows says, wherever it is: that nothing matches what's typed, or with
/// nothing typed, what there isn't yet.
pub(crate) fn nothing_listed(query: &str, missing: &'static str) -> &'static str {
    if query.trim().is_empty() {
        missing
    } else {
        NO_MATCHES
    }
}

/// A picker's line in place of its rows ([`nothing_listed`]), at their inset.
pub(crate) fn picker_note(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .px_2()
        .py_1p5()
        .child(Label::new(text).color(Color::Muted))
}

/// What the link's page is on, for "Open github.com".
pub(crate) fn link_host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_string())
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, TestAppContext};

    use super::*;

    /// The server gives accounts colors from the menu's, as kept.
    #[test]
    fn gives_accounts_the_colors_the_menu_lists() {
        let listed = ACCOUNT_COLORS.map(|(_, kept, _)| color_hex(kept));
        assert_eq!(listed, agentz_protocol::accounts::ACCOUNT_COLORS);
    }

    struct Controls {
        field: Entity<TextInput>,
    }

    impl Render for Controls {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let choices = || ["One", "Two"].map(|name| ToggleButtonSimple::new(name, |_, _, _| {}));
            let named = |name: &'static str, control: AnyElement| {
                div().debug_selector(move || name.into()).child(control)
            };
            h_flex()
                .items_start()
                .child(named(
                    "switch",
                    choice_switch("switch", choices(), 0).into_any_element(),
                ))
                .child(named(
                    "button",
                    ActionButton::new("button", "Do It").into_any_element(),
                ))
                .child(named(
                    "field",
                    text_field(&self.field, false, window, cx).into_any_element(),
                ))
                .child(named(
                    "touch-switch",
                    wide_choice_switch("touch-switch", choices(), 0, true).into_any_element(),
                ))
                .child(named(
                    "touch-button",
                    ActionButton::new("touch-button", "Do It")
                        .size(ActionSize::Sheet)
                        .into_any_element(),
                ))
        }
    }

    /// A switch is as tall as the button and the field beside it, its frame included, and in a
    /// sheet as the buttons there, at any text size.
    #[gpui::test]
    fn controls_side_by_side_are_one_height(cx: &mut TestAppContext) {
        cx.update(crate::init_for_test);
        let (controls, cx) = cx.add_window_view(|_, cx| Controls {
            field: cx.new(|cx| TextInput::new("", cx)),
        });
        // The switch's 1 px frame doesn't grow with the text.
        let is_one = |a: Pixels, b: Pixels| (a - b).abs() <= px(1.);
        for rem_size in [px(16.), px(24.)] {
            cx.update(|window, _| window.set_rem_size(rem_size));
            controls.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            let mut height = |name| cx.debug_bounds(name).expect("the control").size.height;
            for name in ["switch", "button", "field"] {
                let height = height(name);
                assert!(
                    is_one(height, FIELD_HEIGHT.to_pixels(rem_size)),
                    "{name}: {height:?}"
                );
            }
            assert!(is_one(height("touch-switch"), height("touch-button")));
        }
    }
}
