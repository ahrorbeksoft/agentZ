//! Settings › Dictation (`design/dictation-2`, topic 5 A): one page after Permissions, with
//! Languages first ([`languages`]), then Dictation (the shortcut and its mode, holding 🌐 on a
//! Mac (`fn_key`), what finishing does, the tones and the microphone), the Vocabulary
//! ([`vocabulary`]), Clean-up ([`cleanup`]), and the microphone's permission. What other apps need (a push-to-talk key, Accessibility) is Ovoz's.

pub(in crate::settings_page) mod cleanup;
#[cfg(target_os = "macos")]
mod fn_key;
mod languages;
pub(in crate::settings_page) mod vocabulary;

pub(super) use cleanup::CleanupTry;
pub(super) use vocabulary::TermRow;

use gpui::{AnyElement, Context, Keystroke, Window, px};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{SettingsSelect as _, render_row, render_row_with_reset, render_section};
use crate::app_settings::{DictationFinish, DictationSettings, DictationShortcutMode};
use crate::dictation::{self, Inventory, PermissionStatus};

fn microphone_settings_url() -> &'static str {
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
}

/// A keystroke in the keymap's spelling, as the shortcut is kept.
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

/// Whether a key can be the shortcut: with a modifier, or a function key, so it never takes
/// a letter from what's typed.
pub(super) fn can_be_shortcut(keystroke: &Keystroke) -> bool {
    let modifiers = keystroke.modifiers;
    let function_key = keystroke
        .key
        .strip_prefix('f')
        .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()));
    modifiers.control || modifiers.alt || modifiers.platform || function_key
}

/// The key caps for `keystroke`, as macOS writes them on a Mac and as words elsewhere.
fn key_caps(keystroke: &Keystroke, mac: bool) -> Vec<String> {
    let modifiers = keystroke.modifiers;
    let mut caps = Vec::new();
    let mut add = |held: bool, symbol: &str, word: &str| {
        if held {
            caps.push(if mac { symbol } else { word }.to_string());
        }
    };
    add(modifiers.control, "⌃", "Ctrl");
    add(modifiers.alt, "⌥", "Alt");
    add(modifiers.shift, "⇧", "Shift");
    add(modifiers.platform, "⌘", "Super");
    add(modifiers.function, "fn", "Fn");
    caps.push(if keystroke.key.chars().count() == 1 {
        keystroke.key.to_uppercase()
    } else {
        let mut key = keystroke.key.clone();
        if let Some(first) = key.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        key
    });
    caps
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
        Some(uid) => match (microphone_name(inventory, uid), &settings.microphone_name) {
            (Some(name), _) => name.to_string().into(),
            // Not asked yet which there are.
            (None, Some(name))
                if inventory.microphones.is_empty()
                    && inventory.microphone_permission == PermissionStatus::Unknown =>
            {
                name.clone().into()
            }
            (None, Some(name)) => format!("{name} · not connected").into(),
            (None, None) => "Not connected".into(),
        },
        None => inventory
            .automatic_microphone
            .as_deref()
            .and_then(|uid| microphone_name(inventory, uid))
            .map(|name| format!("Automatic · {name}").into())
            .unwrap_or_else(|| "Automatic".into()),
    }
}

fn permission_control(status: PermissionStatus) -> AnyElement {
    if status == PermissionStatus::Authorized {
        return h_flex()
            .debug_selector(|| "dictation-microphone-granted".into())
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
    if cfg!(target_family = "wasm") {
        // A browser asks by itself, and is changed in its site settings.
        let label = if status.is_blocked() {
            "Blocked in the browser"
        } else {
            "Asked when you start"
        };
        return Label::new(label)
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element();
    }
    div()
        .debug_selector(|| "dictation-microphone-open-settings".into())
        .child(
            Button::new("microphone", "Open System Settings")
                .style(ButtonStyle::Outlined)
                .label_size(LabelSize::Small)
                .on_click(move |_, _, cx| cx.open_url(microphone_settings_url())),
        )
        .into_any_element()
}

impl SettingsPage {
    /// Reads the microphones and the permission again; it doesn't ask for the permission.
    /// On a Mac, also what macOS does with 🌐.
    pub(super) fn probe_dictation(&self, cx: &mut Context<Self>) {
        dictation::probe_again(cx);
        #[cfg(target_os = "macos")]
        dictation::fn_key::read_again(cx);
    }

    /// While the shortcut is recording, the next keystroke with a modifier becomes it. Escape
    /// is bound, so it's [`super::SettingsPage::escape`] that stops recording.
    pub(super) fn capture_dictation_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // A key for a field the user went to instead passes through here too.
        if !self.dictation_key_capture || !self.focus_handle.is_focused(window) {
            return;
        }
        cx.stop_propagation();
        if !can_be_shortcut(&event.keystroke) {
            return;
        }
        self.dictation_key_capture = false;
        let shortcut = keystroke_value(&event.keystroke);
        self.app_settings.update(cx, |store, cx| {
            store.update(|settings| settings.dictation.shortcut = shortcut, cx)
        });
        cx.notify();
    }

    pub(super) fn render_dictation(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let settings = self.app_settings.read(cx).settings().dictation.clone();
        let inventory = dictation::inventory(cx);
        let mut sections = self.render_dictation_languages(&settings, window, cx);
        let mut rows = vec![
            self.render_shortcut_row(&settings, cx),
            self.render_shortcut_mode_row(&settings, window, cx),
        ];
        #[cfg(target_os = "macos")]
        rows.push(self.render_fn_key_row(&settings, cx));
        rows.extend([
            self.render_finish_row(&settings, window, cx),
            self.render_sounds_row(&settings, cx),
            self.render_microphone_row(&settings, &inventory, window, cx),
        ]);
        sections.push(render_section("Dictation", rows, cx));
        sections.push(self.render_dictation_vocabulary(&settings.vocabulary, window, cx));
        sections.push(self.render_dictation_cleanup(&settings, window, cx));
        // Linux doesn't ask apps for the microphone, and Windows' switch has no answer to read.
        if !cfg!(any(target_os = "macos", target_family = "wasm")) {
            return sections;
        }
        sections.push(render_section(
            "Permission",
            vec![render_row(
                "Microphone",
                if cfg!(target_family = "wasm") {
                    "Needed to hear you. The browser asks the first time voice input starts."
                } else {
                    "Needed to hear you. macOS asks the first time voice input starts."
                },
                permission_control(inventory.microphone_permission),
                cx,
            )],
            cx,
        ));
        sections
    }

    /// The shortcut's key caps; a click records a new one (topic 8 B, Ovoz's recorder).
    fn render_shortcut_row(
        &self,
        settings: &DictationSettings,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let capturing = self.dictation_key_capture;
        let mac = cx.platform_info().is_mac();
        let caps = Keystroke::parse_with_os(&settings.shortcut, cx.platform_info().os)
            .map(|keystroke| key_caps(&keystroke, mac))
            .unwrap_or_else(|_| vec![settings.shortcut.clone()]);
        let border = if capturing {
            colors.border_focused
        } else {
            colors.border
        };
        let caps = caps.into_iter().map(|cap| {
            div()
                .h(px(20.))
                .min_w(px(20.))
                .px_1()
                .rounded_xs()
                .border_1()
                .border_color(colors.border)
                .bg(colors.elevated_surface_background)
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new(cap).size(LabelSize::XSmall))
        });
        let recorder = h_flex()
            .id("dictation-shortcut")
            .debug_selector(|| "dictation-shortcut".into())
            .gap_1()
            .p_1()
            .rounded_md()
            .border_1()
            .border_color(border)
            .cursor_pointer()
            .hover(|style| style.bg(colors.element_hover))
            .on_click(cx.listener(|this, _, window, cx| {
                this.dictation_key_capture = !this.dictation_key_capture;
                window.focus(&this.focus_handle, cx);
                cx.notify();
            }))
            .when(capturing, |recorder| {
                recorder.child(
                    Label::new("Press the new shortcut…")
                        .size(LabelSize::Small)
                        .color(Color::Accent),
                )
            })
            .when(!capturing, |recorder| recorder.children(caps));
        render_row_with_reset(
            "Shortcut",
            "Starts and stops voice input while a message box has focus. Click it and press the new keys.",
            recorder.into_any_element(),
            reset_app_setting!(self, cx, dictation.shortcut),
            cx,
        )
    }

    fn render_shortcut_mode_row(
        &self,
        settings: &DictationSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = settings.shortcut_mode;
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in DictationShortcutMode::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.dictation.shortcut_mode = value, cx)
                        })
                    },
                );
            }
            menu
        });
        render_row_with_reset(
            "Shortcut mode",
            current.description(),
            div()
                .debug_selector(|| "dictation-shortcut-mode".to_string())
                .child(
                    DropdownMenu::new("dictation-shortcut-mode", current.label(), menu)
                        .settings_select(),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, dictation.shortcut_mode),
            cx,
        )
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
            "Tones",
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
                let (uid, name) = (device.uid.clone(), device.name.clone());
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
                                |settings| {
                                    settings.dictation.microphone = Some(uid.clone());
                                    settings.dictation.microphone_name = Some(name.clone());
                                },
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
            if cfg!(target_family = "wasm") {
                "Automatic uses the browser's default input."
            } else if cfg!(target_os = "macos") {
                "Automatic follows the system input, avoiding a Bluetooth microphone when another input is there."
            } else {
                "Automatic uses the system's default input."
            },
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
}
