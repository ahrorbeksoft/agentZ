//! Reset to Default for the settings agentZ keeps in its own settings file, whose defaults are
//! `AppSettings::default()`: offered while a setting differs from it, as Zed's
//! `render_settings_item_layout` offers it.

/// Reset to Default for the app setting at the field path given, or `None` while it's at its
/// default: `reset_app_setting!(self, cx, show_thinking)`.
macro_rules! reset_app_setting {
    ($page:expr, $cx:expr, $($field:ident).+) => {{
        let current = &$page.app_settings.read($cx).settings().$($field).+;
        (*current != crate::app_settings::AppSettings::default().$($field).+).then(|| {
            let app_settings = $page.app_settings.clone();
            Box::new(move |_: &mut gpui::Window, cx: &mut gpui::App| {
                app_settings.update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            settings.$($field).+ =
                                crate::app_settings::AppSettings::default().$($field).+
                        },
                        cx,
                    )
                })
            }) as crate::settings_page::rows::ResetToDefault
        })
    }};
}

/// The switch of a setting that's on or off in agentZ's own settings file, by its field.
macro_rules! app_setting_switch {
    ($page:expr, $cx:expr, $id:literal, $($field:ident).+) => {{
        let enabled = $page.app_settings.read($cx).settings().$($field).+;
        let app_settings = $page.app_settings.clone();
        ui::Switch::new($id, enabled.into())
            .on_click(move |state, _, cx| {
                let enabled = *state == ui::ToggleState::Selected;
                app_settings.update(cx, |store, cx| {
                    store.update(|settings| settings.$($field).+ = enabled, cx)
                })
            })
            .into_any_element()
    }};
}

pub(super) use app_setting_switch;
pub(super) use reset_app_setting;
