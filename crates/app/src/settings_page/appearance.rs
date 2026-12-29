//! Settings › Appearance: the theme, the panels (`panels.rs`), the text size, reduced motion, and the window's
//! background and picture.

use gpui::{AnyElement, Context, FontWeight, Hsla, PathBuilder, Window, canvas, point};
use theme::{Appearance, Theme, ThemeRegistry};
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};
use util::ResultExt as _;

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{
    StepperButton, render_row_with_reset, render_section, render_stacked_row, render_stepper,
};
use super::search::also_found_by;
use crate::app_settings::{ReduceMotion, ThemeMode};
use crate::settings_page::rows::SettingsSelect as _;
use crate::text_size;
use crate::theme_colors::{
    AccentColor, DARK_SURFACES, LIGHT_SURFACES, surface_or_default, surfaces,
};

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
        "The size of all text, code and terminals too. {larger} and {smaller} change it, {reset} resets it."
    )
}

/// The most surfaces a row holds, the least a card takes, and the space around it.
const SURFACE_COLUMNS: usize = 5;
const SURFACE_MIN_WIDTH: Rems = rems(7.25);
const SURFACE_GAP: Pixels = px(8.);
const ACCENT_DOT: Pixels = px(11.);

/// "Theme's own" as a wheel of the other accents: which one it is comes with the surface.
fn render_accent_wheel(surface: &Theme) -> AnyElement {
    let accents: Vec<Hsla> = AccentColor::ALL
        .into_iter()
        .filter(|accent| *accent != AccentColor::Theme)
        .map(|accent| accent.on(surface))
        .collect();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            /// How many straight lines a wedge's arc is drawn with.
            const ARC_STEPS: usize = 6;
            let center = bounds.center();
            let radius = bounds.size.width / 2.;
            let steps = accents.len() * ARC_STEPS;
            let on_circle = |step: usize| {
                let angle = std::f32::consts::TAU * step as f32 / steps as f32;
                point(
                    center.x + radius * angle.sin(),
                    center.y - radius * angle.cos(),
                )
            };
            for (index, accent) in accents.iter().enumerate() {
                let mut wedge = PathBuilder::fill();
                wedge.move_to(center);
                for step in 0..=ARC_STEPS {
                    wedge.line_to(on_circle(index * ARC_STEPS + step));
                }
                wedge.close();
                if let Some(path) = wedge.build().log_err() {
                    window.paint_path(path, *accent);
                }
            }
        },
    )
    .size(ACCENT_DOT)
    .flex_none()
    .into_any_element()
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
        let accent = settings.accent_color;
        let dark_surfaces = self.render_surfaces(Appearance::Dark, &settings.dark_theme, cx);
        let light_surfaces = self.render_surfaces(Appearance::Light, &settings.light_theme, cx);
        let accents = self.render_accents(accent, cx);
        let theme_section = render_section(
            "Theme",
            vec![
                render_row_with_reset(
                    "Mode",
                    if cx.platform_info().is_mac() {
                        "Light, dark, or the same as macOS."
                    } else {
                        "Light, dark, or the same as your system."
                    },
                    DropdownMenu::new("theme-mode", mode_label, mode_menu)
                        .settings_select()
                        .into_any_element(),
                    reset_app_setting!(self, cx, theme_mode),
                    cx,
                ),
                render_stacked_row(
                    "Dark surface",
                    "What the app looks like when it's dark.",
                    &DARK_SURFACES.join(" "),
                    dark_surfaces,
                    reset_app_setting!(self, cx, dark_theme),
                    cx,
                ),
                render_stacked_row(
                    "Light surface",
                    "What the app looks like when it's light.",
                    &LIGHT_SURFACES.join(" "),
                    light_surfaces,
                    reset_app_setting!(self, cx, light_theme),
                    cx,
                ),
                render_stacked_row(
                    "Accent color",
                    "The color of buttons, links and what is selected.",
                    &AccentColor::ALL.map(AccentColor::label).join(" "),
                    accents,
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
            render_section(
                "Motion",
                vec![self.render_reduce_motion_row(window, cx)],
                cx,
            ),
        ]
    }

    /// The surfaces of an appearance as cards, up to five to a row, each in its own colors and
    /// with the accent it would have.
    fn render_surfaces(&self, appearance: Appearance, saved: &str, cx: &App) -> AnyElement {
        let picked = surface_or_default(saved, appearance);
        let registry = ThemeRegistry::global(cx);
        let accent = self.app_settings.read(cx).settings().accent_color;
        let cards = surfaces(appearance).iter().filter_map(|name| {
            let surface = registry.get(name).log_err()?;
            let is_picked = *name == picked;
            Some(self.render_surface_card(&surface, accent.on(&surface), is_picked, appearance))
        });
        // They keep the last row's cards as wide as the others'. They have no height, and the
        // cards bring their own space, so a row of them alone takes no room.
        let fillers = (1..SURFACE_COLUMNS)
            .map(|_| div().flex_1().min_w(SURFACE_MIN_WIDTH).into_any_element());
        h_flex()
            .w_full()
            .flex_wrap()
            .gap_x(SURFACE_GAP)
            .mb(-SURFACE_GAP)
            .children(cards.chain(fillers))
            .into_any_element()
    }

    fn render_surface_card(
        &self,
        surface: &Theme,
        accent: Hsla,
        is_picked: bool,
        appearance: Appearance,
    ) -> AnyElement {
        let colors = surface.colors();
        let name = surface.name.clone();
        let text = colors.text;
        let app_settings = self.app_settings.clone();
        let id = SharedString::from(format!("surface-{}", name.to_lowercase().replace(' ', "-")));
        let swatch = |color: Hsla| {
            div()
                .size(rems_from_px(14_f32))
                .flex_none()
                .rounded_sm()
                .bg(color)
                .border_1()
                .border_color(text.opacity(0.18))
        };
        let card = v_flex()
            .id(id.clone())
            .debug_selector(move || id.to_string())
            .px(px(8.))
            .py(px(10.))
            .gap_2()
            .rounded_lg()
            .bg(colors.editor_background)
            .border_2()
            .border_color(if is_picked { accent } else { colors.border })
            .cursor_pointer()
            .when(!is_picked, |card| {
                // A control's edge, in the card's own text, which shows on its color.
                card.hover(|card| card.border_color(text.opacity(0.45)))
            })
            .on_click({
                let name = name.clone();
                move |_, _, cx| {
                    app_settings.update(cx, |store, cx| {
                        store.update(
                            |settings| match appearance {
                                Appearance::Dark => settings.dark_theme = name.to_string(),
                                Appearance::Light => settings.light_theme = name.to_string(),
                            },
                            cx,
                        )
                    });
                }
            })
            .child(
                h_flex()
                    .gap_1p5()
                    .child(swatch(colors.panel_background))
                    .child(swatch(colors.elevated_surface_background))
                    .child(
                        div()
                            .size(rems_from_px(14_f32))
                            .flex_none()
                            .rounded_sm()
                            .bg(accent),
                    )
                    .child(div().flex_1())
                    .when(is_picked, |row| {
                        row.child(
                            Icon::new(IconName::Check)
                                .size(IconSize::XSmall)
                                .color(Color::Custom(accent)),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(rems_from_px(12.5_f32))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(text)
                    // The longest name just fits a card of the narrowest five.
                    .whitespace_nowrap()
                    .child(name),
            );
        div()
            .flex_1()
            .min_w(SURFACE_MIN_WIDTH)
            .mb(SURFACE_GAP)
            .child(card)
            .into_any_element()
    }

    /// The accents as pills, in the shade they have on the surface that shows now.
    fn render_accents(&self, picked: AccentColor, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        // The theme on the screen has the picked accent, so its own comes from the bundled one.
        let surface = ThemeRegistry::global(cx)
            .get(&cx.theme().name)
            .unwrap_or_else(|_| cx.theme().clone());
        h_flex()
            .gap_2()
            .flex_wrap()
            .children(AccentColor::ALL.map(|option| {
                let is_picked = option == picked;
                let accent = option.on(&surface);
                let dot = match option {
                    AccentColor::Theme => render_accent_wheel(&surface),
                    _ => div()
                        .size(ACCENT_DOT)
                        .rounded_full()
                        .bg(accent)
                        .into_any_element(),
                };
                let app_settings = self.app_settings.clone();
                let id = SharedString::from(format!(
                    "accent-{}",
                    option.label().to_lowercase().replace(' ', "-")
                ));
                h_flex()
                    .id(id.clone())
                    .debug_selector(move || id.to_string())
                    .px_3()
                    .py_1p5()
                    .gap_2()
                    .rounded_full()
                    .border_1()
                    .border_color(if is_picked { accent } else { colors.border })
                    .bg(if is_picked {
                        accent.opacity(0.16)
                    } else {
                        colors.surface_background
                    })
                    .cursor_pointer()
                    .hover(|pill| pill.bg(colors.ghost_element_hover))
                    .on_click(move |_, _, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.accent_color = option, cx)
                        });
                    })
                    .child(dot)
                    .child(
                        Label::new(option.label())
                            .size(LabelSize::Small)
                            .weight(if is_picked {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            }),
                    )
            }))
            .into_any_element()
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

    /// Zed's "Reduce Motion", with the system's own setting to follow.
    fn render_reduce_motion_row(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.app_settings.read(cx).settings().reduce_motion;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in ReduceMotion::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.reduce_motion = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Reduce motion",
            "Keeps spinners and other moving parts still.",
            div()
                .debug_selector(|| "reduce-motion".to_string())
                .child(DropdownMenu::new("reduce-motion", current.label(), menu).settings_select())
                .into_any_element(),
            reset_app_setting!(self, cx, reduce_motion),
            cx,
        )
    }
}
