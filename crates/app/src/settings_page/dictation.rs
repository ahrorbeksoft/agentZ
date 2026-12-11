//! Settings › Dictation (`design/dictation`, topic 8 A): what finishing does, its sounds, the
//! languages and microphone or their automatic choices, the push-to-talk key and mode, and the
//! privacy permissions with Open System Settings.

use gpui::{AnyElement, App, Context, Keystroke, Window, px};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};
use util::ResultExt as _;

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{SettingsSelect as _, render_row, render_row_with_reset, render_section};
use crate::app_settings::{
    DictationFinish, DictationPushKey, DictationPushMode, DictationSettings,
};
use crate::dictation::{self, Inventory, PermissionStatus};

fn speech_settings_url() -> &'static str {
    "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition"
}

fn microphone_settings_url() -> &'static str {
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
}

fn accessibility_settings_url() -> &'static str {
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
}

/// A keystroke in the keymap's spelling, which the push-to-talk listener reads back.
fn keystroke_value(keystroke: &Keystroke) -> String {
    let mut parts = Vec::new();
    if keystroke.modifiers.control {
        parts.push("ctrl");
    }
    if keystroke.modifiers.alt {
        parts.push("alt");
    }
    if keystroke.modifiers.shift {
        parts.push("shift");
    }
    if keystroke.modifiers.platform {
        parts.push("cmd");
    }
    if keystroke.modifiers.function {
        parts.push("fn");
    }
    parts.push(&keystroke.key);
    parts.join("-")
}

/// The language part of a locale, which is what the recognizer races: choosing English uses
/// its supported regional model, rather than making the user choose one.
fn language_code(identifier: &str) -> String {
    identifier
        .split(['-', '_'])
        .next()
        .unwrap_or(identifier)
        .to_lowercase()
}

/// Each language once, however many regional locales the recognizer supports for it.
fn language_choices(locales: &[String]) -> Vec<String> {
    let mut choices = Vec::new();
    for locale in locales {
        let language = language_code(locale);
        if !choices.contains(&language) {
            choices.push(language);
        }
    }
    choices
}

fn language_names(languages: &[String]) -> String {
    languages
        .iter()
        .map(|language| dictation::language_name(language))
        .collect::<Vec<_>>()
        .join(", ")
}

fn languages_label(settings: &DictationSettings, inventory: &Inventory) -> SharedString {
    if settings.languages.is_empty() {
        let automatic = language_names(&inventory.automatic_languages);
        if automatic.is_empty() {
            "Automatic".into()
        } else {
            format!("Automatic: {automatic}").into()
        }
    } else {
        language_names(&settings.languages).into()
    }
}

fn microphone_name<'a>(inventory: &'a Inventory, uid: &str) -> Option<&'a str> {
    inventory
        .microphones
        .iter()
        .find(|device| device.uid == uid)
        .map(|device| device.name.as_str())
}

fn microphone_label(settings: &DictationSettings, inventory: &Inventory) -> SharedString {
    match &settings.microphone {
        Some(uid) => microphone_name(inventory, uid).unwrap_or(uid).into(),
        None => inventory
            .automatic_microphone
            .as_deref()
            .and_then(|uid| microphone_name(inventory, uid))
            .map(|name| format!("Automatic · {name}").into())
            .unwrap_or_else(|| "Automatic".into()),
    }
}

/// The composer shortcut, as the mock's key caps show it; ⌘⇧D always works beside the
/// optional key.
fn shortcut_control(cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let border = colors.border;
    let background = colors.elevated_surface_background;
    let cap = move |key: &'static str| {
        div()
            .h(px(18.))
            .min_w(px(18.))
            .px_1()
            .rounded_xs()
            .border_1()
            .border_color(border)
            .bg(background)
            .flex()
            .items_center()
            .justify_center()
            .child(Label::new(key).size(LabelSize::XSmall).color(Color::Muted))
    };
    h_flex()
        .gap_1()
        .child(cap("⌘"))
        .child(cap("⇧"))
        .child(cap("D"))
        .into_any_element()
}

fn permission_control(
    permission: &'static str,
    status: PermissionStatus,
    url: &'static str,
) -> AnyElement {
    if status == PermissionStatus::Authorized {
        return h_flex()
            .debug_selector(move || format!("dictation-{permission}-granted"))
            .gap_1()
            .child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Success),
            )
            .child(
                Label::new("Granted")
                    .size(LabelSize::Small)
                    .color(Color::Success),
            )
            .into_any_element();
    }
    div()
        .debug_selector(move || format!("dictation-{permission}-open-settings"))
        .child(
            Button::new(permission, "Open System Settings")
                .style(ButtonStyle::Outlined)
                .label_size(LabelSize::Small)
                .on_click(move |_, _, cx| cx.open_url(url)),
        )
        .into_any_element()
}

impl SettingsPage {
    /// Reads the helper's languages, microphones and permission state again. `available` only
    /// reads the privacy state; it doesn't ask macOS for either permission.
    pub(super) fn probe_dictation(&self, cx: &mut Context<Self>) {
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
        #[cfg(target_os = "macos")]
        {
            let Some(helper) = dictation::helper(cx) else {
                return;
            };
            let executor = cx.background_executor().clone();
            cx.spawn(async move |this, cx| {
                let probed = dictation::probe(&helper, executor).await;
                this.update(cx, |_, cx| match probed {
                    Ok(inventory) => dictation::probed(inventory, cx),
                    Err(error) => log::info!("probing dictation failed: {error:#}"),
                })
                .log_err();
            })
            .detach();
        }
    }

    /// While the key row is listening, the next keystroke becomes its custom key; Escape only
    /// stops listening.
    pub(super) fn capture_dictation_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        if !self.dictation_key_capture {
            return;
        }
        cx.stop_propagation();
        self.dictation_key_capture = false;
        if event.keystroke.key != "escape" {
            let key = keystroke_value(&event.keystroke);
            let app_settings = self.app_settings.clone();
            app_settings.update(cx, |store, cx| {
                store.update(
                    |settings| settings.dictation.push_to_talk_key = DictationPushKey::Custom(key),
                    cx,
                )
            });
        }
        cx.notify();
    }

    pub(super) fn render_dictation(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let settings = self.app_settings.read(cx).settings().dictation.clone();
        let inventory = dictation::inventory(cx);
        let permissions = inventory.permissions;
        vec![
            render_section(
                "Voice input",
                vec![
                    self.render_finish_row(&settings, window, cx),
                    self.render_sounds_row(&settings, cx),
                ],
                cx,
            ),
            render_section(
                "Recognition",
                vec![
                    self.render_languages_row(&settings, &inventory, window, cx),
                    self.render_microphone_row(&settings, &inventory, window, cx),
                ],
                cx,
            ),
            render_section(
                "Push to talk",
                vec![
                    render_row(
                        "Shortcut",
                        "Tap to toggle voice input, or hold it for 300 ms or more to talk until you let go.",
                        shortcut_control(cx),
                        cx,
                    ),
                    self.render_push_key_row(&settings, window, cx),
                    self.render_push_mode_row(&settings, window, cx),
                ],
                cx,
            ),
            render_section(
                "Permissions",
                vec![
                    render_row(
                        "Speech Recognition",
                        "Needed to transcribe what you say on this Mac.",
                        permission_control("speech", permissions.speech, speech_settings_url()),
                        cx,
                    ),
                    render_row(
                        "Microphone",
                        "Needed to hear you. macOS asks the first time voice input starts.",
                        permission_control(
                            "microphone",
                            permissions.microphone,
                            microphone_settings_url(),
                        ),
                        cx,
                    ),
                    render_row(
                        "Accessibility",
                        "Needed only for the push-to-talk key in other apps and typing their transcript there.",
                        permission_control(
                            "accessibility",
                            if crate::dictation::output::accessibility_trusted() {
                                PermissionStatus::Authorized
                            } else {
                                PermissionStatus::Unknown
                            },
                            accessibility_settings_url(),
                        ),
                        cx,
                    ),
                ],
                cx,
            ),
        ]
    }

    fn render_finish_row(
        &self,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = settings.finish;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in DictationFinish::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.dictation.finish = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "When I finish",
            "Keep the transcript in the composer to read and edit, or send it as soon as the final words are in.",
            div()
                .debug_selector(|| "dictation-finish".to_string())
                .child(
                    DropdownMenu::new("dictation-finish", current.label(), menu).settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.finish),
            cx,
        )
    }

    fn render_sounds_row(
        &self,
        settings: &DictationSettings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Sounds",
            "A soft rising tone when voice input starts listening and a falling one when it finishes; none when it is cancelled.",
            div()
                .debug_selector(|| "dictation-sounds".to_string())
                .child(
                    Switch::new("dictation-sounds", settings.sounds.into()).on_click(
                        move |state, _, cx| {
                            let enabled = *state == ToggleState::Selected;
                            app_settings.update(cx, |store, cx| {
                                store.update(|settings| settings.dictation.sounds = enabled, cx)
                            })
                        },
                    ),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.sounds),
            cx,
        )
    }

    fn render_languages_row(
        &self,
        settings: &DictationSettings,
        inventory: &Inventory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = settings.languages.clone();
        let locales = language_choices(&inventory.locales);
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            let inventory_locales = locales.clone();
            let app_settings_for_automatic = app_settings.clone();
            menu = menu.toggleable_entry(
                "Automatic",
                selected.is_empty(),
                IconPosition::End,
                None,
                move |_, cx| {
                    app_settings_for_automatic.update(cx, |store, cx| {
                        store.update(|settings| settings.dictation.languages.clear(), cx)
                    })
                },
            );
            if !inventory_locales.is_empty() {
                menu = menu.separator();
            }
            for locale in &inventory_locales {
                let locale = locale.clone();
                let checked = selected.contains(&locale);
                let selected = selected.clone();
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    dictation::language_name(&locale),
                    checked,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        let mut languages = selected.clone();
                        if let Some(position) = languages.iter().position(|item| item == &locale) {
                            languages.remove(position);
                        } else {
                            languages.push(locale.clone());
                        }
                        app_settings.update(cx, |store, cx| {
                            store.update(
                                |settings| settings.dictation.languages = languages.clone(),
                                cx,
                            )
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Languages",
            "Automatic races the languages of your Mac and keyboards, so you never pick one. Picking some races only those.",
            div()
                .debug_selector(|| "dictation-languages".to_string())
                .child(
                    DropdownMenu::new(
                        "dictation-languages",
                        languages_label(settings, inventory),
                        menu,
                    )
                    .settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.languages),
            cx,
        )
    }

    fn render_microphone_row(
        &self,
        settings: &DictationSettings,
        inventory: &Inventory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = settings.microphone.clone();
        let devices = inventory.microphones.clone();
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            let devices = devices.clone();
            let app_settings_for_automatic = app_settings.clone();
            menu = menu.toggleable_entry(
                "Automatic",
                current.is_none(),
                IconPosition::End,
                None,
                move |_, cx| {
                    app_settings_for_automatic.update(cx, |store, cx| {
                        store.update(|settings| settings.dictation.microphone = None, cx)
                    })
                },
            );
            if !devices.is_empty() {
                menu = menu.separator();
            }
            for device in &devices {
                let uid = device.uid.clone();
                let checked = current.as_ref() == Some(&uid);
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    device.name.clone(),
                    checked,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(
                                |settings| settings.dictation.microphone = Some(uid.clone()),
                                cx,
                            )
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Microphone",
            "Automatic follows the system input, avoiding a Bluetooth microphone when another input is there.",
            div()
                .debug_selector(|| "dictation-microphone".to_string())
                .child(
                    DropdownMenu::new(
                        "dictation-microphone",
                        microphone_label(settings, inventory),
                        menu,
                    )
                    .settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.microphone),
            cx,
        )
    }

    fn render_push_key_row(
        &self,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = settings.push_to_talk_key.clone();
        let menu_current = current.clone();
        let app_settings = self.app_settings.clone();
        let page = cx.entity().downgrade();
        let capturing = self.dictation_key_capture;
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            let current = menu_current.clone();
            for key in DictationPushKey::FIXED {
                let checked = current == key;
                let label = key.label();
                let app_settings = app_settings.clone();
                menu =
                    menu.toggleable_entry(label, checked, IconPosition::End, None, move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(
                                |settings| settings.dictation.push_to_talk_key = key.clone(),
                                cx,
                            )
                        })
                    });
            }
            menu = menu.separator();
            if let DictationPushKey::Custom(key) = &current {
                menu = menu.toggleable_entry(
                    format!("Custom: {key}"),
                    true,
                    IconPosition::End,
                    None,
                    |_, _| {},
                );
            }
            menu = menu.entry("Press a key…", None, move |window, cx| {
                page.update(cx, |page, cx| {
                    page.dictation_key_capture = true;
                    window.focus(&page.focus_handle, cx);
                    cx.notify();
                })
                .log_err();
            });
            menu
        });
        let label = if capturing {
            "Press a key…".into()
        } else {
            current.label()
        };
        render_row_with_reset(
            "Push-to-talk key",
            "An optional key that works in every app while agentZ runs, beside ⌘⇧D in the composer.",
            div()
                .debug_selector(|| "dictation-push-key".to_string())
                .child(DropdownMenu::new("dictation-push-key", label, menu).settings_select())
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.push_to_talk_key),
            cx,
        )
    }

    fn render_push_mode_row(
        &self,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = settings.push_to_talk_mode;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in DictationPushMode::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store
                                .update(|settings| settings.dictation.push_to_talk_mode = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Push-to-talk mode",
            "How the optional key starts and finishes voice input, as Dictator's modes do.",
            div()
                .debug_selector(|| "dictation-push-mode".to_string())
                .child(
                    DropdownMenu::new("dictation-push-mode", current.label(), menu)
                        .settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.push_to_talk_mode),
            cx,
        )
    }
}
