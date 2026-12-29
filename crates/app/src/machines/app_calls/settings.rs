//! The app settings a server's `GetSetting`/`SetSetting` call reads and writes: only the
//! whitelisted [`AppSettings`] fields, each by its exact name — never the whole settings,
//! `machines`' SSH targets or `shared`'s raw values, which `SharedCall` covers.

use anyhow::{Context as _, Result, anyhow, bail};
use gpui::App;
use serde_json::{Value, json};

use crate::app_settings::{
    AppSettings, AppSettingsStore, ReduceMotion, SnoozeOption, check_snooze_options,
};
use crate::text_size::{MAX_TEXT_SIZE, MIN_TEXT_SIZE};

/// Reads one whitelisted `AppSettings` key, answering `{key: value}`.
pub(super) fn get_setting(key: &str, cx: &App) -> Result<Value> {
    let settings = AppSettingsStore::global(cx).read(cx).settings();
    let value = read_setting(settings, key)?;
    Ok(json!({key: value}))
}

/// The value a call means. `reduce_motion` was a switch once: asked for as one it's On or Off,
/// where a saved file's off was only the default (`app_settings/reduce_motion.rs`).
fn meant_value(key: &str, value: Value) -> Value {
    match (key, &value) {
        ("reduce_motion", Value::Bool(true)) => json!(ReduceMotion::On),
        ("reduce_motion", Value::Bool(false)) => json!(ReduceMotion::Off),
        _ => value,
    }
}

/// Writes one whitelisted key; `Machines`' settings subscription pushes what servers follow
/// as it does for the Settings page.
pub(super) fn set_setting(key: &str, value: Value, cx: &mut App) -> Result<Value> {
    let value = meant_value(key, value);
    check_setting_range(key, &value)?;
    let store = AppSettingsStore::global(cx);
    let mut outcome = None;
    store.update(cx, |store, cx| {
        store.update(
            |settings| outcome = Some(write_setting(settings, key, value.clone())),
            cx,
        )
    });
    outcome.context("the setting wasn't written")??;
    Ok(json!({"key": key, "value": value}))
}

/// The AppSettings keys a catalog call may read and write — each an exact field name; never
/// `machines` (SSH targets) or `shared` (raw shared values, which `SharedCall` covers).
macro_rules! setting_keys {
    ($($name:literal => $field:ident),* $(,)?) => {
        /// The field's value — reads go through the same whitelist, never the whole
        /// settings serialized.
        fn read_setting(settings: &AppSettings, key: &str) -> Result<Value> {
            match key {
                $($name => serde_json::to_value(&settings.$field).context("reading it"),)*
                _ => Err(anyhow!("there's no app setting {key}")),
            }
        }

        /// Sets the field.
        fn write_setting(settings: &mut AppSettings, key: &str, value: Value) -> Result<()> {
            match key {
                $($name => {
                    settings.$field = serde_json::from_value(value)
                        .with_context(|| format!("{key}'s value doesn't fit the setting"))?;
                    Ok(())
                })*
                _ => Err(anyhow!("there's no app setting {key}")),
            }
        }
    };
}

setting_keys! {
    "theme_mode" => theme_mode,
    "light_theme" => light_theme,
    "dark_theme" => dark_theme,
    "accent_color" => accent_color,
    "text_size" => text_size,
    "reduce_motion" => reduce_motion,
    "sound_volume" => sound_volume,
    "play_sound_when_finished" => play_sound_when_finished,
    "play_sound_when_input_needed" => play_sound_when_input_needed,
    "notify_when_unfocused" => notify_when_unfocused,
    "notify_only_when_needed" => notify_only_when_needed,
    "download_updates" => download_updates,
    "project_grouping" => project_grouping,
    "last_combined_grouping" => last_combined_grouping,
    "project_grouping_overrides" => project_grouping_overrides,
    "show_repository_owner" => show_repository_owner,
    "scope" => scope,
    "use_modifier_to_send" => use_modifier_to_send,
    "show_thinking" => show_thinking,
    "working_group" => working_group,
    "snooze_options" => snooze_options,
    "keep_snoozed" => keep_snoozed,
    "chats" => chats,
    "artifact_auto_open" => artifact_auto_open,
    "usage_window" => usage_window,
    "is_sidebar_hidden" => is_sidebar_hidden,
    "last_editor" => last_editor,
    "favorite_models" => favorite_models,
    "usage_filters" => usage_filters,
    "stats_filters" => stats_filters,
    "thread_panel_order" => thread_panel_order,
    "thread_panel_items" => thread_panel_items,
    "thread_panel_parts" => thread_panel_parts,
}

/// The settings that are a number or a size, checked before they're set.
fn check_setting_range(key: &str, value: &Value) -> Result<()> {
    if key == "snooze_options" {
        let options: Vec<SnoozeOption> =
            serde_json::from_value(value.clone()).context("reading the snooze options")?;
        return check_snooze_options(&options).map_err(|error| anyhow!(error));
    }
    let range = match key {
        "text_size" => Some((f64::from(MIN_TEXT_SIZE), f64::from(MAX_TEXT_SIZE))),
        "sound_volume" => Some((0.0, 1.0)),
        _ => None,
    };
    if let Some((low, high)) = range {
        let number = value
            .as_f64()
            .ok_or_else(|| anyhow!("{key} must be a number"))?;
        if !(low..=high).contains(&number) {
            bail!("{key} must be between {low} and {high}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the whitelisted fields write — never `machines`' SSH targets or `shared`'s raw
    /// values.
    #[test]
    fn only_the_whitelisted_settings_write() {
        let mut settings = AppSettings::default();
        assert!(write_setting(&mut settings, "sound_volume", json!(0.25)).is_ok());
        assert_eq!(settings.sound_volume, 0.25);
        assert!(write_setting(&mut settings, "show_thinking", json!(true)).is_ok());
        assert!(settings.show_thinking);

        for key in [
            "machines",
            "shared",
            "accounts",
            "text_size_suffix",
            "not_a_setting",
        ] {
            assert!(
                write_setting(&mut settings, key, json!(true)).is_err(),
                "{key}"
            );
            assert!(read_setting(&settings, key).is_err(), "{key}");
        }

        // A value that doesn't fit the field writes nothing.
        assert!(write_setting(&mut settings, "text_size", json!("huge")).is_err());
    }

    /// `read_setting` answers the field's own serialized value, so a key the whitelist
    /// accepts reads back without the whole settings object leaving the app.
    #[test]
    fn the_whitelist_reads_back() {
        let settings = AppSettings::default();
        for key in ["text_size", "theme_mode", "favorite_models"] {
            let value = read_setting(&settings, key);
            assert!(value.is_ok(), "{key} isn't readable");
            let field = serde_json::to_value(&settings)
                .ok()
                .and_then(|settings| settings.get(key).cloned());
            assert_eq!(value.ok(), field, "{key} isn't the field's value");
        }
    }

    #[test]
    fn reduced_motion_asked_for_as_a_switch_is_on_or_off() {
        let mut settings = AppSettings::default();
        for (asked, set) in [
            (json!(true), ReduceMotion::On),
            (json!(false), ReduceMotion::Off),
            (json!("system"), ReduceMotion::System),
        ] {
            let value = meant_value("reduce_motion", asked);
            assert!(write_setting(&mut settings, "reduce_motion", value).is_ok());
            assert_eq!(settings.reduce_motion, set);
        }
    }

    /// Numbers keep their bounds.
    #[test]
    fn ranges_hold() {
        assert!(check_setting_range("sound_volume", &json!(0.5)).is_ok());
        assert!(check_setting_range("sound_volume", &json!(1.5)).is_err());
        assert!(check_setting_range("sound_volume", &json!(-0.1)).is_err());
        let after = |minutes: u32| json!({"kind": "after", "minutes": minutes});
        assert!(check_setting_range("snooze_options", &json!([after(90)])).is_ok());
        assert!(check_setting_range("snooze_options", &json!([after(0)])).is_err());
        let nine: Vec<Value> = (1..=9).map(after).collect();
        assert!(check_setting_range("snooze_options", &json!(nine)).is_err());
        let at = |time: &str| json!([{"kind": "at", "day": "friday", "time": time}]);
        assert!(check_setting_range("snooze_options", &at("18:30")).is_ok());
        assert!(check_setting_range("snooze_options", &at("24:00")).is_err());
        assert!(check_setting_range("sound_volume", &json!("loud")).is_err());
        assert!(check_setting_range("text_size", &json!(12.0)).is_ok());
        assert!(check_setting_range("text_size", &json!(2.0)).is_err());
        // Past what the app shows.
        assert!(check_setting_range("text_size", &json!(40.0)).is_err());
    }
}
