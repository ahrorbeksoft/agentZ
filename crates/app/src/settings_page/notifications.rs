//! Settings › Notifications: the sound each kind of event plays, and their volume.

use gpui::{AnyElement, Context, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{render_row_with_reset, render_section};
use crate::app_settings::PlaySound;
use crate::settings_page::rows::SettingsSelect as _;
use crate::slider::Slider;
use crate::sound::{self, Sound};

impl SettingsPage {
    pub(super) fn render_notifications(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let settings = self.app_settings.read(cx).settings();
        let (when_finished, when_input_needed, volume, notify) = (
            settings.play_sound_when_finished,
            settings.play_sound_when_input_needed,
            settings.sound_volume,
            settings.notify_when_unfocused,
        );
        let app_settings = self.app_settings.clone();
        // A browser shows them only once the user allows it, as t3code's web app asks: the
        // switch is on only then, and turning it on asks.
        #[cfg(target_family = "wasm")]
        let (notify, notify_description, notify_disabled) = {
            use gpui_web::notifications;
            if !notifications::is_supported() {
                (
                    false,
                    "Notifications need a browser that has them, on a secure page.",
                    true,
                )
            } else if notifications::permission_denied() {
                // t3code's words for a refused permission.
                (
                    false,
                    "Allow notifications for this site in your browser or system settings, then \
                     turn this on again.",
                    false,
                )
            } else {
                (
                    notify && notifications::permission_granted(),
                    "Shows a notification when an agent finishes or needs input while another \
                     tab or app is in front. The browser asks first.",
                    false,
                )
            }
        };
        #[cfg(not(target_family = "wasm"))]
        let (notify_description, notify_disabled) = (
            "Shows a system notification when an agent finishes or needs input while \
             another app is in front.",
            false,
        );
        vec![
            render_section(
                "Sounds",
                vec![
                    self.render_volume_row(volume, cx),
                    self.render_sound_row(
                        "Sound when finished",
                        "When to play a sound as an agent finishes its turn, and a soft click as it waits on background work.",
                        Sound::Finished,
                        when_finished,
                        window,
                        cx,
                    ),
                    self.render_sound_row(
                        "Sound when input is needed",
                        "When to play a sound as an agent asks for a permission or an answer.",
                        Sound::NeedsInput,
                        when_input_needed,
                        window,
                        cx,
                    ),
                ],
                cx,
            ),
            render_section(
                "System notifications",
                vec![render_row_with_reset(
                    "Notify when agentZ isn't focused",
                    notify_description,
                    Switch::new("notify-when-unfocused", notify.into())
                        .disabled(notify_disabled)
                        .on_click(move |state, _, cx| {
                            let enabled = *state == ToggleState::Selected;
                            #[cfg(target_family = "wasm")]
                            if enabled && !gpui_web::notifications::permission_granted() {
                                let asked = gpui_web::notifications::request_permission();
                                let app_settings = app_settings.clone();
                                cx.spawn(async move |cx| {
                                    let granted = asked.await;
                                    app_settings.update(cx, |store, cx| {
                                        store.update(
                                            |settings| settings.notify_when_unfocused = granted,
                                            cx,
                                        )
                                    });
                                })
                                .detach();
                                return;
                            }
                            app_settings.update(cx, |store, cx| {
                                store
                                    .update(|settings| settings.notify_when_unfocused = enabled, cx)
                            })
                        })
                        .into_any_element(),
                    reset_app_setting!(self, cx, notify_when_unfocused),
                    cx,
                )],
                cx,
            ),
        ]
    }

    /// Both sounds' volume, as macOS's Alert volume: letting go of the slider plays the
    /// finished sound at the new level.
    fn render_volume_row(&self, volume: f32, cx: &mut Context<Self>) -> AnyElement {
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Volume",
            "How loud agentZ's sounds play. Letting go plays the finished sound.",
            h_flex()
                .gap_2()
                .child(
                    Icon::new(IconName::AudioOff)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(div().debug_selector(|| "sound-volume".to_string()).child(
                    Slider::new("sound-volume", volume).on_release(move |volume, _, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(|settings| settings.sound_volume = volume, cx)
                        });
                        sound::play(Sound::Finished, cx);
                    }),
                ))
                .child(
                    Icon::new(IconName::AudioOn)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, sound_volume),
            cx,
        )
    }

    /// Zed's "Play sound when agent done" dropdown, for one sound. Picking a value that plays
    /// it plays it once, as picking an alert sound in macOS's Sound settings does.
    fn render_sound_row(
        &self,
        title: &'static str,
        description: &'static str,
        sound: Sound,
        current: PlaySound,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for value in PlaySound::ALL {
                let app_settings = app_settings.clone();
                menu = menu.toggleable_entry(
                    value.label(),
                    current == value,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(
                                |settings| match sound {
                                    Sound::Finished | Sound::Waiting => {
                                        settings.play_sound_when_finished = value
                                    }
                                    Sound::NeedsInput => {
                                        settings.play_sound_when_input_needed = value
                                    }
                                },
                                cx,
                            )
                        });
                        if value != PlaySound::Never {
                            sound::play(sound, cx);
                        }
                    },
                );
            }
            menu
        });
        let id = match sound {
            Sound::Finished | Sound::Waiting => "sound-when-finished",
            Sound::NeedsInput => "sound-when-input-needed",
        };
        let reset = match sound {
            Sound::Finished | Sound::Waiting => {
                reset_app_setting!(self, cx, play_sound_when_finished)
            }
            Sound::NeedsInput => reset_app_setting!(self, cx, play_sound_when_input_needed),
        };
        render_row_with_reset(
            title,
            description,
            div()
                .debug_selector(|| id.to_string())
                .child(DropdownMenu::new(id, current.label(), menu).settings_select())
                .into_any_element(),
            reset,
            cx,
        )
    }
}
