//! Settings › Appearance: the theme, the panels (`panels.rs`), the text size, reduced motion, and the window's
//! background and picture.

use gpui::{AnyElement, Context, FontWeight, Window};
use theme::Appearance;
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{
    StepperButton, render_row_with_reset, render_section, render_stacked_row, render_stepper,
};
use crate::app_settings::ThemeMode;
use crate::settings_page::rows::SettingsSelect as _;
use crate::text_size;
use crate::theme_colors::{
    AccentColor, CURATED_SURFACES, DEFAULT_CURATED_DARK_THEME, DEFAULT_CURATED_LIGHT_THEME,
    SurfaceSwatch, parse_hex,
};

/// Text size's description, with its shortcuts written as the app's key bindings show them:
/// ⌘ and the key on a Mac (`ui::KeyBinding`'s label style), Ctrl and the key elsewhere. The
/// host, not the build, decides: one web build serves Macs and PCs.
pub(super) fn text_size_description(is_mac: bool) -> String {
    let [larger, smaller, reset] = if is_mac {
        ["⌘+", "⌘−", "⌘0"]
    } else {
        ["Ctrl+Plus", "Ctrl+Minus", "Ctrl+0"]
    };
    format!(
        "The size of every text in agentZ, code and terminals in step. {larger} and {smaller} \
         change it too, and {reset} resets it."
    )
}

impl SettingsPage {
    pub(super) fn render_appearance(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let settings = self.app_settings.read(cx).settings().clone();
        let app_settings = self.app_settings.clone();
        let mode_menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (mode, label) in [
                (ThemeMode::System, "System"),
                (ThemeMode::Light, "Light"),
                (ThemeMode::Dark, "Dark"),
            ] {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    label,
                    settings.theme_mode == mode,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.theme_mode = mode, cx)
                        })
                    },
                );
            }
            menu
        });
        let mode_label = match settings.theme_mode {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        };
        let active_dark = if CURATED_SURFACES
            .iter()
            .any(|s| s.appearance == Appearance::Dark && s.name == settings.dark_theme)
        {
            settings.dark_theme.as_str()
        } else {
            DEFAULT_CURATED_DARK_THEME
        };
        let active_light = if CURATED_SURFACES
            .iter()
            .any(|s| s.appearance == Appearance::Light && s.name == settings.light_theme)
        {
            settings.light_theme.as_str()
        } else {
            DEFAULT_CURATED_LIGHT_THEME
        };
        let accent = settings.accent_color;
        let current_appearance = cx.theme().appearance;
        let render_surface_card = |swatch: &SurfaceSwatch, is_selected: bool| {
            let app_settings = self.app_settings.clone();
            let name = swatch.name;
            let appearance = swatch.appearance;
            let accent_hsla = accent.accent_hsla(appearance);
            let border = if is_selected {
                accent_hsla
            } else {
                cx.theme().colors().border
            };
            let sidebar = parse_hex(swatch.sidebar);
            let canvas = parse_hex(swatch.canvas);
            let card = parse_hex(swatch.card);
            let text = parse_hex(swatch.text);
            let id =
                SharedString::from(format!("surface-{}", name.to_lowercase().replace(' ', "-")));
            v_flex()
                .id(id.clone())
                .debug_selector(move || id.to_string())
                .flex_1()
                .min_w(px(140.))
                .p_3()
                .gap_2()
                .rounded_lg()
                .bg(canvas)
                .border_2()
                .border_color(border)
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    app_settings.update(cx, |store, cx| {
                        store.update(
                            |settings| match appearance {
                                Appearance::Dark => settings.dark_theme = name.to_string(),
                                Appearance::Light => settings.light_theme = name.to_string(),
                            },
                            cx,
                        )
                    });
                })
                .child(
                    h_flex()
                        .gap_1p5()
                        .child(
                            div()
                                .size(px(14.))
                                .rounded_sm()
                                .bg(sidebar)
                                .border_1()
                                .border_color(text.opacity(0.18)),
                        )
                        .child(
                            div()
                                .size(px(14.))
                                .rounded_sm()
                                .bg(card)
                                .border_1()
                                .border_color(text.opacity(0.18)),
                        )
                        .child(div().size(px(14.)).rounded_sm().bg(accent_hsla))
                        .child(div().flex_1())
                        .when(is_selected, |row| {
                            row.child(
                                Icon::new(IconName::Check)
                                    .size(IconSize::XSmall)
                                    .color(Color::Accent),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(text)
                        .child(name),
                )
                .into_any_element()
        };
        let dark_surfaces: Vec<_> = CURATED_SURFACES
            .iter()
            .filter(|surface| surface.appearance == Appearance::Dark)
            .collect();
        let light_surfaces: Vec<_> = CURATED_SURFACES
            .iter()
            .filter(|surface| surface.appearance == Appearance::Light)
            .collect();
        // A bare placeholder freezes at its minimum width in the flex row; the card's
        // horizontal frame makes every column flex from the same basis.
        let placeholder = || {
            std::iter::repeat_with(|| {
                div()
                    .flex_1()
                    .min_w(px(140.))
                    .px_3()
                    .border_2()
                    .border_color(gpui::transparent_black())
                    .into_any_element()
            })
        };
        let dark_cards = h_flex().gap_2p5().flex_wrap().children(
            dark_surfaces
                .iter()
                .map(|swatch| render_surface_card(swatch, swatch.name == active_dark))
                .chain(
                    placeholder().take(light_surfaces.len().saturating_sub(dark_surfaces.len())),
                ),
        );
        let light_cards = h_flex().gap_2p5().flex_wrap().children(
            light_surfaces
                .iter()
                .map(|swatch| render_surface_card(swatch, swatch.name == active_light))
                .chain(
                    placeholder().take(dark_surfaces.len().saturating_sub(light_surfaces.len())),
                ),
        );
        let accent_pills = h_flex()
            .gap_2()
            .flex_wrap()
            .children(AccentColor::ALL.map(|option| {
                let selected = option == accent;
                let swatch = option.swatch(current_appearance);
                let app_settings = self.app_settings.clone();
                let id = SharedString::from(format!("accent-{}", option.label().to_lowercase()));
                h_flex()
                    .id(id.clone())
                    .debug_selector(move || id.to_string())
                    .px_3()
                    .py_1p5()
                    .gap_2()
                    .rounded_full()
                    .border_1()
                    .border_color(if selected {
                        swatch
                    } else {
                        cx.theme().colors().border
                    })
                    .bg(if selected {
                        swatch.opacity(0.16)
                    } else {
                        cx.theme().colors().surface_background
                    })
                    .cursor_pointer()
                    .hover(|pill| pill.bg(cx.theme().colors().ghost_element_hover))
                    .on_click(move |_, _, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.accent_color = option, cx)
                        });
                    })
                    .child(div().size(px(11.)).rounded_full().bg(swatch))
                    .child(
                        Label::new(option.label())
                            .size(LabelSize::Small)
                            .weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            }),
                    )
            }));
        let theme_section = render_section(
            "Theme",
            vec![
                render_row_with_reset(
                    "Mode",
                    if cx.platform_info().is_mac() {
                        "Follow macOS, or always use the light or dark surface."
                    } else {
                        "Follow the system, or always use the light or dark surface."
                    },
                    DropdownMenu::new("theme-mode", mode_label, mode_menu)
                        .settings_select()
                        .into_any_element(),
                    reset_app_setting!(self, cx, theme_mode),
                    cx,
                ),
                v_flex()
                    .px(px(14.))
                    .py_3()
                    .gap_2()
                    .child(
                        Label::new("Dark surface")
                            .size(LabelSize::Small)
                            .weight(FontWeight::MEDIUM),
                    )
                    .child(dark_cards)
                    .into_any_element(),
                v_flex()
                    .px(px(14.))
                    .py_3()
                    .gap_2()
                    .child(
                        Label::new("Light surface")
                            .size(LabelSize::Small)
                            .weight(FontWeight::MEDIUM),
                    )
                    .child(light_cards)
                    .into_any_element(),
                render_stacked_row(
                    "Accent color",
                    "Personalize active indicators and buttons without changing surface contrast.",
                    accent_pills.into_any_element(),
                    reset_app_setting!(self, cx, accent_color),
                    cx,
                ),
            ],
            cx,
        );
        vec![
            theme_section,
            render_section(
                "Panels",
                vec![
                    self.render_thread_panel_style_row(window, cx),
                    self.render_panel_widths_row(window, cx),
                    self.render_tabs_in_panes_row(cx),
                    self.render_reset_layout_row(cx),
                ],
                cx,
            ),
            render_section("Text", vec![self.render_text_size_row(cx)], cx),
            render_section("Motion", vec![self.render_reduce_motion_row(cx)], cx),
        ]
    }

    /// The app's text size (`design/composer-subthreads` topic 17), a pixel a step as
    /// ⌘+ and ⌘− change it.
    fn render_text_size_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let size = text_size::text_size(cx);
        let stepper = render_stepper(
            "text-size",
            format!("{size} px"),
            StepperButton::new(
                "smaller-text",
                size <= text_size::MIN_TEXT_SIZE,
                move |_, _, cx| text_size::change(Some(-1.), cx),
            ),
            StepperButton::new(
                "larger-text",
                size >= text_size::MAX_TEXT_SIZE,
                move |_, _, cx| text_size::change(Some(1.), cx),
            ),
            cx,
        );
        render_row_with_reset(
            "Text size",
            text_size_description(cx.platform_info().is_mac()),
            stepper,
            reset_app_setting!(self, cx, text_size),
            cx,
        )
    }

    /// `design/small-and-wide`, topic 23 B.
    fn render_tabs_in_panes_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().tabs_in_panes;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Tabs in panes",
            "In Workspace mode, each pane has tabs of its own instead of the workspace's at the \
             top.",
            Switch::new("tabs-in-panes", enabled.into())
                .on_click(move |state, _, cx| {
                    let enabled = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        store.update(|settings| settings.tabs_in_panes = enabled, cx)
                    })
                })
                .into_any_element(),
            reset_app_setting!(self, cx, tabs_in_panes),
            cx,
        )
    }

    /// Zed's "Reduce Motion", in its words, as a switch.
    fn render_reduce_motion_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let enabled = self.app_settings.read(cx).settings().reduce_motion;
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Reduce motion",
            "Whether to reduce non-essential motion, such as loading spinners, by rendering \
             them in a static state.",
            Switch::new("reduce-motion", enabled.into())
                .on_click(move |state, _, cx| {
                    let enabled = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        store.update(|settings| settings.reduce_motion = enabled, cx)
                    })
                })
                .into_any_element(),
            reset_app_setting!(self, cx, reduce_motion),
            cx,
        )
    }
}
