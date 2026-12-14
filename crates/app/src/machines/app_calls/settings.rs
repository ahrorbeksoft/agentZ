//! The app settings a server's `GetSetting`/`SetSetting` call reads and writes: only the
//! whitelisted [`AppSettings`] fields, each by its exact name — never the whole settings,
//! `machines`' SSH targets or `shared`'s raw values, which `SharedCall` covers.

use anyhow::{Context as _, Result, anyhow, bail};
use gpui::App;
use serde_json::{Value, json};

use crate::app_settings::{AppSettings, AppSettingsStore};

/// Reads one whitelisted `AppSettings` key, answering `{key: value}`.
pub(super) fn get_setting(key: &str, cx: &App) -> Result<Value> {
    let settings = AppSettingsStore::global(cx).read(cx).settings();
    let value = read_setting(settings, key)?;
    Ok(json!({key: value}))
}

/// Writes one whitelisted key, refusing when `expected` says the setting no longer holds
/// what the caller undid from. Answers the previous value for the log's undo, and
/// `Machines`' settings subscription pushes what servers follow as it does for the
/// Settings page.
pub(super) fn set_setting(
    key: &str,
    value: Value,
    expected: Option<Value>,
    cx: &mut App,
) -> Result<Value> {
    check_setting_range(key, &value)?;
    let store = AppSettingsStore::global(cx);
    let mut outcome = None;
    store.update(cx, |store, cx| {
        store.update(
            |settings| {
                outcome = Some((|| {
                    if let Some(expected) = &expected
                        && read_setting(settings, key)? != *expected
                    {
                        bail!("{key} changed since; refusing to undo over it");
                    }
                    write_setting(settings, key, value.clone())
                })());
            },
            cx,
        )
    });
    let previous = outcome.context("the setting wasn't written")??;
    Ok(json!({"key": key, "value": value, "previous": previous}))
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

        /// Sets the field, answering the previous value for the undo to keep.
        fn write_setting(settings: &mut AppSettings, key: &str, value: Value) -> Result<Value> {
            match key {
                $($name => {
                    let new = serde_json::from_value(value)
                        .with_context(|| format!("{key}'s value doesn't fit the setting"))?;
                    let previous = std::mem::replace(&mut settings.$field, new);
                    serde_json::to_value(&previous).context("reading it back")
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
    "window_background" => window_background,
    "background_picture" => background_picture,
    "soften_background_picture" => soften_background_picture,
    "background_picture_opacity" => background_picture_opacity,
    "text_size" => text_size,
    "reduce_motion" => reduce_motion,
    "sound_volume" => sound_volume,
    "play_sound_when_finished" => play_sound_when_finished,
    "play_sound_when_input_needed" => play_sound_when_input_needed,
    "notify_when_unfocused" => notify_when_unfocused,
    "download_updates" => download_updates,
    "project_grouping" => project_grouping,
    "last_combined_grouping" => last_combined_grouping,
    "project_grouping_overrides" => project_grouping_overrides,
    "show_repository_owner" => show_repository_owner,
    "scope" => scope,
    "use_modifier_to_send" => use_modifier_to_send,
    "show_thinking" => show_thinking,
    "working_group" => working_group,
    "chats" => chats,
    "auto_archive" => auto_archive,
    "native_subagents" => native_subagents,
    "subthread_open_target" => subthread_open_target,
    "subthread_limit" => subthread_limit,
    "prompt_suggestions" => prompt_suggestions,
    "continue_after_restarts" => continue_after_restarts,
    "artifact_auto_open" => artifact_auto_open,
    "usage_window" => usage_window,
    "design_defaults" => design_defaults,
    "project_design_defaults" => project_design_defaults,
    "saved_layouts" => saved_layouts,
    "is_sidebar_hidden" => is_sidebar_hidden,
    "last_editor" => last_editor,
    "favorite_models" => favorite_models,
    "model_preferences" => model_preferences,
    "usage_filters" => usage_filters,
    "stats_filters" => stats_filters,
    "thread_panel_order" => thread_panel_order,
    "thread_panel_items" => thread_panel_items,
    "thread_panel_parts" => thread_panel_parts,
}

/// The settings that are a number or a size, checked before they're set.
fn check_setting_range(key: &str, value: &Value) -> Result<()> {
    let range = match key {
        "text_size" => Some((4.0, 64.0)),
        "sound_volume" | "background_picture_opacity" => Some((0.0, 1.0)),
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
    if key == "subthread_limit" && !value.is_null() {
        let limit = value
            .as_u64()
            .ok_or_else(|| anyhow!("subthread_limit must be a whole number"))?;
        if limit == 0 {
            bail!("subthread_limit must be at least 1, or null for no limit");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the whitelisted fields write — never `machines`' SSH targets or `shared`'s raw
    /// values — and a written setting answers the value it had, for the log's undo.
    #[test]
    fn only_the_whitelisted_settings_write() {
        let mut settings = AppSettings::default();
        let previous = write_setting(&mut settings, "sound_volume", json!(0.25)).ok();
        assert_eq!(previous, Some(json!(1.0)));
        assert_eq!(settings.sound_volume, 0.25);
        let previous = write_setting(&mut settings, "show_thinking", json!(true)).ok();
        assert_eq!(previous, Some(json!(false)));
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
        for key in ["text_size", "theme_mode", "saved_layouts"] {
            let value = read_setting(&settings, key);
            assert!(value.is_ok(), "{key} isn't readable");
            let field = serde_json::to_value(&settings)
                .ok()
                .and_then(|settings| settings.get(key).cloned());
            assert_eq!(value.ok(), field, "{key} isn't the field's value");
        }
    }

    /// Numbers keep their bounds; `subthread_limit` is a count or null.
    #[test]
    fn ranges_hold() {
        assert!(check_setting_range("sound_volume", &json!(0.5)).is_ok());
        assert!(check_setting_range("sound_volume", &json!(1.5)).is_err());
        assert!(check_setting_range("sound_volume", &json!(-0.1)).is_err());
        assert!(check_setting_range("sound_volume", &json!("loud")).is_err());
        assert!(check_setting_range("text_size", &json!(12.0)).is_ok());
        assert!(check_setting_range("text_size", &json!(2.0)).is_err());
        assert!(check_setting_range("subthread_limit", &json!(null)).is_ok());
        assert!(check_setting_range("subthread_limit", &json!(3)).is_ok());
        assert!(check_setting_range("subthread_limit", &json!(0)).is_err());
    }
}
