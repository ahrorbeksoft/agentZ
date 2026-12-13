//! Settings › Appearance: the theme, the text size, reduced motion, and the window's
//! background and picture.

use gpui::{AnyElement, Context, FontWeight, Window};
use theme::Appearance;
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};
use util::ResultExt as _;

use super::defaults::reset_app_setting;
use super::rows::{
    StepperButton, render_row, render_row_with_reset, render_section, render_stepper,
};
use super::{SettingsPage, skills};
use crate::app_settings::{AppSettings, ThemeMode, WindowBackground};
use crate::settings_page::rows::SettingsSelect as _;
use crate::slider::Slider;
use crate::text_size;
use crate::theme_colors::{
    AccentColor, CURATED_SURFACES, DEFAULT_CURATED_DARK_THEME, DEFAULT_CURATED_LIGHT_THEME,
    SurfaceSwatch, parse_hex,
};
use crate::window_background;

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
        let dark_cards = h_flex().gap_2p5().flex_wrap().children(
            CURATED_SURFACES
                .iter()
                .filter(|s| s.appearance == Appearance::Dark)
                .map(|swatch| render_surface_card(swatch, swatch.name == active_dark)),
        );
        let light_cards = h_flex().gap_2p5().flex_wrap().children(
            CURATED_SURFACES
                .iter()
                .filter(|s| s.appearance == Appearance::Light)
                .map(|swatch| render_surface_card(swatch, swatch.name == active_light)),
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
                render_row_with_reset(
                    "Accent color",
                    "Personalize active indicators and buttons without changing surface contrast.",
                    accent_pills.into_any_element(),
                    reset_app_setting!(self, cx, accent_color),
                    cx,
                ),
            ],
            cx,
        );
        let mut sections = vec![
            theme_section,
            render_section("Text", vec![self.render_text_size_row(cx)], cx),
            self.render_window_section(window, cx),
        ];
        sections.extend(
            self.picture_error
                .clone()
                .map(|error| skills::render_error(error, "picture-error")),
        );
        sections.push(render_section(
            "Motion",
            vec![self.render_reduce_motion_row(cx)],
            cx,
        ));
        sections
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

    /// What's behind the window (`design/appearance`, topic 4): solid, or a picture of the
    /// user's under the theme's colors, softened or not, with how much of it shows.
    fn render_window_section(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.app_settings.read(cx).settings().clone();
        let app_settings = self.app_settings.clone();
        let current = settings.window_background;
        let background_menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for background in WindowBackground::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    background.label(),
                    background == current,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.window_background = background, cx)
                        })
                    },
                );
            }
            menu
        });
        let mut rows = vec![render_row_with_reset(
            "Background",
            "What shows behind the window.",
            DropdownMenu::new("window-background", current.label(), background_menu)
                .settings_select()
                .into_any_element(),
            reset_app_setting!(self, cx, window_background),
            cx,
        )];
        if current == WindowBackground::Picture {
            rows.push(render_row(
                "Picture",
                "Shown behind the window, covering it.",
                self.render_picture_control(&settings, cx),
                cx,
            ));
            let app_settings = self.app_settings.clone();
            rows.push(render_row_with_reset(
                "Soften picture",
                "Blur it, so it reads as color rather than detail.",
                Switch::new(
                    "soften-background-picture",
                    settings.soften_background_picture.into(),
                )
                .on_click(move |state, _, cx| {
                    let soften = *state == ToggleState::Selected;
                    app_settings.update(cx, |store, cx| {
                        // The copy no longer shown would stay in memory.
                        if let Some(name) = &store.settings().background_picture {
                            window_background::forget_picture(name, !soften, cx);
                        }
                        store.update(|settings| settings.soften_background_picture = soften, cx)
                    })
                })
                .into_any_element(),
                reset_app_setting!(self, cx, soften_background_picture),
                cx,
            ));
            let app_settings = self.app_settings.clone();
            rows.push(render_row_with_reset(
                "Shows through",
                "How much of the picture shows through the theme's colors.",
                h_flex()
                    .gap_2()
                    .child(
                        Label::new("Solid")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        div()
                            .debug_selector(|| "background-picture-opacity".to_string())
                            .child(
                                Slider::new(
                                    "background-picture-opacity",
                                    (1. - settings.background_picture_opacity)
                                        / window_background::MAX_SHOWS_THROUGH,
                                )
                                .on_release(
                                    move |position, _, cx| {
                                        app_settings.update(cx, |store, cx| {
                                            store.update(
                                                |settings| {
                                                    settings.background_picture_opacity = 1.
                                                        - position
                                                            * window_background::MAX_SHOWS_THROUGH
                                                },
                                                cx,
                                            )
                                        });
                                    },
                                ),
                            ),
                    )
                    .child(
                        Label::new(format!(
                            "{:.0}%",
                            window_background::MAX_SHOWS_THROUGH * 100.
                        ))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    )
                    .into_any_element(),
                reset_app_setting!(self, cx, background_picture_opacity),
                cx,
            ));
        }
        render_section("Window", rows, cx)
    }

    /// The picture's thumbnail beside Choose…, which waits while a new one is copied.
    fn render_picture_control(&self, settings: &AppSettings, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().colors().border;
        // The copy the window shows, so Settings doesn't load the other one too.
        let thumbnail = settings.background_picture.as_deref().map(|name| {
            gpui::img(window_background::picture_source(
                name,
                settings.soften_background_picture,
            ))
            .w(px(54.))
            .h(px(34.))
            .rounded_sm()
            .border_1()
            .border_color(border)
            .object_fit(gpui::ObjectFit::Cover)
        });
        let is_choosing = self.choosing_picture.is_some();
        h_flex()
            .gap_2()
            .children(thumbnail)
            .child(
                Button::new(
                    "choose-background-picture",
                    if is_choosing {
                        "Copying…"
                    } else {
                        "Choose…"
                    },
                )
                .style(ButtonStyle::Outlined)
                .disabled(is_choosing)
                .on_click(cx.listener(|this, _, _, cx| this.choose_background_picture(cx))),
            )
            .into_any_element()
    }

    /// Picks a picture on the browser's device, which its first machine copies, and shows it
    /// behind the window.
    #[cfg(target_family = "wasm")]
    fn choose_background_picture(&mut self, cx: &mut Context<Self>) {
        if self.choosing_picture.is_some() {
            return;
        }
        let picked = crate::browser_files::pick(crate::browser_files::PickOptions {
            accept: Some("image/*"),
            ..Default::default()
        });
        self.picture_error = None;
        self.choosing_picture = Some(cx.spawn(async move |this, cx| {
            let chosen = match picked.await {
                Ok(Some(mut files)) if !files.is_empty() => {
                    let bytes = files.swap_remove(0).bytes;
                    cx.update(|cx| window_background::choose_picture(bytes, cx))
                        .await
                }
                Ok(_) => Ok(()),
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                this.choosing_picture = None;
                if let Err(error) = chosen {
                    this.picture_error =
                        Some(format!("Couldn't use that picture: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// Picks a picture on this Mac and shows it behind the window.
    #[cfg(not(target_family = "wasm"))]
    fn choose_background_picture(&mut self, cx: &mut Context<Self>) {
        if self.choosing_picture.is_some() {
            return;
        }
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use as Background".into()),
        });
        self.picture_error = None;
        self.choosing_picture = Some(cx.spawn(async move |this, cx| {
            let source = match paths.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    log::error!("failed to pick a background picture: {error:#}");
                    None
                }
            };
            let chosen = match source {
                Some(source) => {
                    cx.update(|cx| window_background::choose_picture(source, cx))
                        .await
                }
                None => Ok(()),
            };
            this.update(cx, |this, cx| {
                this.choosing_picture = None;
                if let Err(error) = chosen {
                    this.picture_error =
                        Some(format!("Couldn't use that picture: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }
}
