//! Tests of Settings › Dictation's rows: every control writes the app's setting, and the
//! custom push-to-talk key listens for the next key.

use super::*;
use crate::app_settings::{DictationFinish, DictationPushKey, DictationPushMode};
use crate::dictation::{self, InputDeviceInfo, Inventory, PermissionStatus, Permissions, Support};

fn open_dictation(cx: &mut TestAppContext) -> (Entity<SettingsPage>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        crate::machines::init_for_test(vec![client], cx);
        dictation::set_support_for_test(Support::Available, None, cx);
        dictation::set_inventory_for_test(
            Inventory {
                locales: vec!["en-US".into(), "ru-RU".into()],
                automatic_languages: vec!["en-US".into(), "ru-RU".into()],
                microphones: vec![
                    InputDeviceInfo {
                        uid: "built-in".into(),
                        name: "MacBook Pro Microphone".into(),
                    },
                    InputDeviceInfo {
                        uid: "usb".into(),
                        name: "USB Microphone".into(),
                    },
                ],
                automatic_microphone: Some("built-in".into()),
                permissions: Permissions {
                    speech: PermissionStatus::Authorized,
                    microphone: PermissionStatus::Authorized,
                },
            },
            cx,
        );
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    cx.simulate_resize(gpui::size(px(1100.), px(3000.)));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Dictation, window, cx)
    });
    cx.run_until_parked();
    (page, cx)
}

fn click_dropdown_item(dropdown: &'static str, item: &str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx
        .debug_bounds(dropdown)
        .unwrap_or_else(|| panic!("{dropdown} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let item_selector = format!("MENU_ITEM-{item}");
    let bounds = cx
        .debug_bounds(item_selector.leak())
        .unwrap_or_else(|| panic!("{item} is in the menu"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn dictation_settings(
    page: &Entity<SettingsPage>,
    cx: &mut gpui::VisualTestContext,
) -> crate::app_settings::DictationSettings {
    page.read_with(cx, |page, cx| {
        page.app_settings.read(cx).settings().dictation.clone()
    })
}

#[gpui::test]
fn dictation_rows_write_their_settings(cx: &mut TestAppContext) {
    let (page, cx) = open_dictation(cx);
    assert!(cx.debug_bounds("settings-nav-dictation").is_some());
    assert!(cx.debug_bounds("dictation-speech-granted").is_some());
    assert!(cx.debug_bounds("dictation-microphone-granted").is_some());

    click_dropdown_item("dictation-finish", "Send it", cx);
    assert_eq!(dictation_settings(&page, cx).finish, DictationFinish::Send);

    let sounds = cx
        .debug_bounds("dictation-sounds")
        .expect("the sounds switch is shown");
    cx.simulate_click(sounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!dictation_settings(&page, cx).sounds);

    let english = dictation::language_name("en-US");
    click_dropdown_item("dictation-languages", &english, cx);
    assert_eq!(
        dictation_settings(&page, cx).languages,
        vec!["en".to_string()]
    );

    click_dropdown_item("dictation-microphone", "USB Microphone", cx);
    assert_eq!(
        dictation_settings(&page, cx).microphone,
        Some("usb".to_string())
    );

    click_dropdown_item("dictation-push-key", "Right ⌥", cx);
    assert_eq!(
        dictation_settings(&page, cx).push_to_talk_key,
        DictationPushKey::RightOption
    );
    click_dropdown_item("dictation-push-mode", "Tap", cx);
    assert_eq!(
        dictation_settings(&page, cx).push_to_talk_mode,
        DictationPushMode::Tap
    );
}

#[gpui::test]
fn a_pressed_key_becomes_the_custom_push_to_talk_key(cx: &mut TestAppContext) {
    let (page, cx) = open_dictation(cx);
    click_dropdown_item("dictation-push-key", "Press a key…", cx);
    cx.simulate_keystrokes("ctrl-alt-v");
    cx.run_until_parked();
    assert_eq!(
        dictation_settings(&page, cx).push_to_talk_key,
        DictationPushKey::Custom("ctrl-alt-v".into())
    );
}
