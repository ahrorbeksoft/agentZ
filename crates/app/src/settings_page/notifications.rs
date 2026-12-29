//! Settings › Notifications: the sound each kind of event plays, and their volume, and when
//! system notifications show.

use gpui::{AnyElement, Context, Window};
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};

use super::SettingsPage;
use super::defaults::reset_app_setting;
use super::rows::{render_row_with_reset, render_section};
use super::search::wrap_row;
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
        let (when_finished, when_input_needed, volume, notify, only_when_needed) = (
            settings.play_sound_when_finished,
            settings.play_sound_when_input_needed,
            settings.sound_volume,
            settings.notify_when_unfocused,
            settings.notify_only_when_needed,
        );
        let app_settings = self.app_settings.clone();
        #[cfg(target_family = "wasm")]
        let page = cx.weak_entity();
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
                    self.render_finished_sound_row(when_finished, only_when_needed, window, cx),
                    self.render_sound_row(
                        "Sound when input is needed",
                        "When to play a sound as an agent asks for a permission or an answer.",
                        Sound::NeedsInput,
                        true,
                        when_input_needed,
                        false,
                        window,
                        cx,
                    ),
                ],
                cx,
            ),
            render_section(
                "System notifications",
                vec![
                    render_row_with_reset(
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
                                    let page = page.clone();
                                    cx.spawn(async move |cx| {
                                        // A refusal is this browser's alone: the setting is
                                        // synced, and would turn off the user's other devices'.
                                        if asked.await {
                                            app_settings.update(cx, |store, cx| {
                                                store.update(
                                                    |settings| {
                                                        settings.notify_when_unfocused = true
                                                    },
                                                    cx,
                                                )
                                            });
                                        }
                                        // The row tells a refused permission from one not asked.
                                        page.update(cx, |_, cx| cx.notify()).ok();
                                    })
                                    .detach();
                                    return;
                                }
                                app_settings.update(cx, |store, cx| {
                                    store.update(
                                        |settings| settings.notify_when_unfocused = enabled,
                                        cx,
                                    )
                                })
                            })
                            .into_any_element(),
                        reset_app_setting!(self, cx, notify_when_unfocused),
                        cx,
                    ),
                    self.render_only_when_needed_row(only_when_needed, cx),
                ],
                cx,
            ),
        ]
    }

    /// The finished sound's row, dimmed while Only when a thread needs you keeps finished
    /// turns quiet whatever it says.
    fn render_finished_sound_row(
        &self,
        when_finished: PlaySound,
        only_when_needed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = self.render_sound_row(
            "Sound when finished",
            if only_when_needed {
                "Off while Only when a thread needs you is on."
            } else {
                "When to play a sound as an agent finishes its turn, and a soft click as it waits on background work."
            },
            Sound::Finished,
            false,
            when_finished,
            only_when_needed,
            window,
            cx,
        );
        if !only_when_needed {
            return row;
        }
        wrap_row(row, |row| div().opacity(0.5).child(row).into_any_element())
    }

    /// t3code's "Only when a thread needs you": approvals, questions and failed turns still
    /// notify and sound, and finished turns don't.
    fn render_only_when_needed_row(
        &self,
        only_when_needed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let app_settings = self.app_settings.clone();
        render_row_with_reset(
            "Only when a thread needs you",
            "Approvals, questions and failed turns. Finished turns stay quiet.",
            div()
                .debug_selector(|| "notify-only-when-needed".to_string())
                .child(
                    Switch::new("notify-only-when-needed", only_when_needed.into()).on_click(
                        move |state, _, cx| {
                            let enabled = *state == ToggleState::Selected;
                            app_settings.update(cx, |store, cx| {
                                store.update(
                                    |settings| settings.notify_only_when_needed = enabled,
                                    cx,
                                )
                            })
                        },
                    ),
                )
                .into_any_element(),
            reset_app_setting!(self, cx, notify_only_when_needed),
            cx,
        )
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
        input_needed: bool,
        current: PlaySound,
        disabled: bool,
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
                                |settings| {
                                    if input_needed {
                                        settings.play_sound_when_input_needed = value;
                                    } else {
                                        settings.play_sound_when_finished = value;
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
        let id = if input_needed {
            "sound-when-input-needed"
        } else {
            "sound-when-finished"
        };
        let reset = if input_needed {
            reset_app_setting!(self, cx, play_sound_when_input_needed)
        } else {
            reset_app_setting!(self, cx, play_sound_when_finished)
        };
        render_row_with_reset(
            title,
            description,
            div()
                .debug_selector(|| id.to_string())
                .child(
                    DropdownMenu::new(id, current.label(), menu)
                        .settings_select()
                        .disabled(disabled),
                )
                .into_any_element(),
            reset,
            cx,
        )
    }
}
