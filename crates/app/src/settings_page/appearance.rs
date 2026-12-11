//! Settings › Appearance: the theme, the text size, reduced motion, and the window's
//! background and picture.

use gpui::{AnyElement, App, Context, PathPromptOptions, Window};
use theme::{Appearance, ThemeRegistry};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};
use util::ResultExt as _;

use super::defaults::reset_app_setting;
use super::rows::{render_row, render_row_with_reset, render_section};
use super::{SettingsPage, skills};
use crate::app_settings::{AppSettings, ThemeMode, WindowBackground};
use crate::settings_page::rows::SettingsSelect as _;
use crate::slider::Slider;
use crate::text_size;
use crate::window_background;

/// Text size's description, with its shortcuts written as the app's key bindings show them:
/// ⌘ and the key on macOS (`ui::KeyBinding`'s label style), Ctrl and the key elsewhere.
pub(super) fn text_size_description() -> String {
    let [larger, smaller, reset] = if cfg!(target_os = "macos") {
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
        let themes = ThemeRegistry::global(cx).list();
        let theme_menu = |appearance: Appearance, window: &mut Window, cx: &mut App| {
            let current = match appearance {
                Appearance::Light => settings.light_theme.clone(),
                Appearance::Dark => settings.dark_theme.clone(),
            };
            let mut names: Vec<SharedString> = themes
                .iter()
                .filter(|theme| theme.appearance == appearance)
                .map(|theme| theme.name.clone())
                .collect();
            names.sort();
            let app_settings = self.app_settings.clone();
            let menu = ContextMenu::build(window, cx, {
                let current = current.clone();
                move |mut menu, _, _| {
                    for name in names {
                        let app_settings = app_settings.clone();
                        let is_current = *name == *current;
                        menu = menu.toggleable_entry(
                            name.clone(),
                            is_current,
                            IconPosition::End,
                            None,
                            move |_, cx| {
                                let name = name.to_string();
                                app_settings.update(cx, |store, cx| {
                                    store.update(
                                        |settings| match appearance {
                                            Appearance::Light => settings.light_theme = name,
                                            Appearance::Dark => settings.dark_theme = name,
                                        },
                                        cx,
                                    )
                                })
                            },
                        );
                    }
                    menu
                }
            });
            (current, menu)
        };
        let (light_theme, light_menu) = theme_menu(Appearance::Light, window, cx);
        let (dark_theme, dark_menu) = theme_menu(Appearance::Dark, window, cx);
        let theme_section = render_section(
            "Theme",
            vec![
                render_row_with_reset(
                    "Mode",
                    "Follow macOS, or always use the light or dark theme.",
                    DropdownMenu::new("theme-mode", mode_label, mode_menu)
                        .settings_select()
                        .into_any_element(),
                    reset_app_setting!(self, cx, theme_mode),
                    cx,
                ),
                render_row_with_reset(
                    "Light theme",
                    "Used when the appearance is light.",
                    DropdownMenu::new("light-theme", light_theme, light_menu)
                        .settings_select()
                        .into_any_element(),
                    reset_app_setting!(self, cx, light_theme),
                    cx,
                ),
                render_row_with_reset(
                    "Dark theme",
                    "Used when the appearance is dark.",
                    DropdownMenu::new("dark-theme", dark_theme, dark_menu)
                        .settings_select()
                        .into_any_element(),
                    reset_app_setting!(self, cx, dark_theme),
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
        let colors = cx.theme().colors().clone();
        let step = |selector: &'static str, icon: IconName, step: f32, disabled: bool| {
            div().debug_selector(move || selector.to_string()).child(
                IconButton::new(selector, icon)
                    .icon_size(IconSize::Small)
                    .disabled(disabled)
                    .on_click(move |_, _, cx| text_size::change(Some(step), cx)),
            )
        };
        let stepper = h_flex()
            .debug_selector(|| "text-size".to_string())
            .h(px(28.))
            .px_0p5()
            .gap_1()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .child(step(
                "smaller-text",
                IconName::Dash,
                -1.,
                size <= text_size::MIN_TEXT_SIZE,
            ))
            .child(
                div()
                    .debug_selector(|| "text-size-value".to_string())
                    .min_w(px(40.))
                    .flex()
                    .justify_center()
                    .child(Label::new(format!("{size} px"))),
            )
            .child(step(
                "larger-text",
                IconName::Plus,
                1.,
                size >= text_size::MAX_TEXT_SIZE,
            ));
        render_row_with_reset(
            "Text size",
            text_size_description(),
            stepper.into_any_element(),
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
                            window_background::forget_picture(
                                window_background::picture_path(name, !soften),
                                cx,
                            );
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
            gpui::img(window_background::picture_path(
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

    /// Picks a picture on this Mac and shows it behind the window.
    fn choose_background_picture(&mut self, cx: &mut Context<Self>) {
        if self.choosing_picture.is_some() {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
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
