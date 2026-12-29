//! Settings › Appearance: the theme, the panels (`panels.rs`), the text size, reduced motion, and the window's
//! background and picture.

use gpui::{AnyElement, Context, FontWeight, Window};
use theme::Appearance;
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};

use super::SettingsPage;
use super::defaults::{app_setting_switch, reset_app_setting};
use super::rows::{
    StepperButton, render_row_with_reset, render_section, render_stacked_row, render_stepper,
};
use super::search::also_found_by;
use crate::app_settings::ThemeMode;
use crate::settings_page::rows::SettingsSelect as _;
use crate::text_size;
use crate::theme_colors::{
    AccentColor, CURATED_SURFACES, DEFAULT_CURATED_DARK_THEME, DEFAULT_CURATED_LIGHT_THEME,
    SurfaceSwatch, parse_hex,
};

/// From this wide a window, a page has room for four surfaces' cards beside each other.
const FOUR_CARDS_FROM: Pixels = px(900.);

/// A key with the platform's main modifier, in a sentence: "⌘Z", or "Ctrl+Z" elsewhere. The
/// host, not the build, decides `is_mac` (`cx.platform_info()`): one web build serves both.
pub(crate) fn shortcut_text(key: &str, is_mac: bool) -> String {
    if is_mac {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

/// Text size's description, with its shortcuts written as the app's key bindings show them:
/// ⌘ and the key on a Mac (`ui::KeyBinding`'s label style), Ctrl and the key elsewhere. The
/// host, not the build, decides: one web build serves Macs and PCs.
pub(super) fn text_size_description(is_mac: bool) -> String {
    let [larger, smaller, reset] = if is_mac {
        ["+", "−", "0"]
    } else {
        ["Plus", "Minus", "0"]
    }
    .map(|key| shortcut_text(key, is_mac));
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
                .min_w_0()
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
                    // As high with the check as without it.
                    h_flex()
                        .h(rems_from_px(14_f32))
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
                        .text_size(rems_from_px(13_f32))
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
        // Both rows have the same columns, so their cards are as wide.
        let columns = if window.viewport_size().width < FOUR_CARDS_FROM {
            2
        } else {
            4
        };
        let cards = |surfaces: &[&SurfaceSwatch], active: &str| {
            div().grid().grid_cols(columns).gap_2p5().children(
                surfaces
                    .iter()
                    .map(|swatch| render_surface_card(swatch, swatch.name == active)),
            )
        };
        let dark_cards = cards(&dark_surfaces, active_dark);
        let light_cards = cards(&light_surfaces, active_light);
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
        let [dark_names, light_names] = [&dark_surfaces, &light_surfaces].map(|surfaces| {
            surfaces
                .iter()
                .map(|surface| surface.name)
                .collect::<Vec<_>>()
        });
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
                also_found_by(
                    render_stacked_row(
                        "Dark surface",
                        "The look agentZ has while it's dark.",
                        dark_cards.into_any_element(),
                        reset_app_setting!(self, cx, dark_theme),
                        cx,
                    ),
                    &dark_names,
                    cx,
                ),
                also_found_by(
                    render_stacked_row(
                        "Light surface",
                        "The look agentZ has while it's light.",
                        light_cards.into_any_element(),
                        reset_app_setting!(self, cx, light_theme),
                        cx,
                    ),
                    &light_names,
                    cx,
                ),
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
        also_found_by(
            render_row_with_reset(
                "Text size",
                text_size_description(cx.platform_info().is_mac()),
                stepper,
                reset_app_setting!(self, cx, text_size),
                cx,
            ),
            &["Font zoom"],
            cx,
        )
    }

    /// Zed's "Reduce Motion", in its words, as a switch.
    fn render_reduce_motion_row(&self, cx: &mut Context<Self>) -> AnyElement {
        render_row_with_reset(
            "Reduce motion",
            "Whether to reduce non-essential motion, such as loading spinners, by rendering \
             them in a static state.",
            app_setting_switch!(self, cx, "reduce-motion", reduce_motion),
            reset_app_setting!(self, cx, reduce_motion),
            cx,
        )
    }
}
