//! Tests of Settings › Dictation's rows: every control writes the app's setting, a language's
//! switch downloads its pack, and the custom push-to-talk key listens for the next key.

use super::*;
use crate::app_settings::{DictationFinish, DictationPushKey, DictationPushMode};
use crate::dictation::models::{DictationModels, PackStatus};
use crate::dictation::{self, InputDeviceInfo, Inventory, PermissionStatus, Support};

fn open_dictation<'a>(
    models: &std::path::Path,
    cx: &'a mut TestAppContext,
) -> (Entity<SettingsPage>, &'a mut gpui::VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        crate::machines::init_for_test(vec![client], cx);
        dictation::models::init_with_store(speech::ModelStore::new(models.to_path_buf()), cx);
        dictation::set_support_for_test(Support::Available, None, cx);
        dictation::set_inventory_for_test(
            Inventory {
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
                microphone_permission: PermissionStatus::Authorized,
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
    let models = tempfile::tempdir().expect("temporary directory");
    let (page, cx) = open_dictation(models.path(), cx);
    assert!(cx.debug_bounds("settings-nav-dictation").is_some());
    assert!(cx.debug_bounds("dictation-microphone-granted").is_some());

    click_dropdown_item("dictation-finish", "Send it", cx);
    assert_eq!(dictation_settings(&page, cx).finish, DictationFinish::Send);

    let sounds = cx
        .debug_bounds("dictation-sounds")
        .expect("the sounds switch is shown");
    cx.simulate_click(sounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!dictation_settings(&page, cx).sounds);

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

/// Every pack has a row; its switch picks it, which downloads it (here from a server that's
/// down, so the row says it failed), and turning it off lets it go.
#[gpui::test]
fn a_languages_switch_downloads_its_pack(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let requested = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let client = {
        let requested = requested.clone();
        http_client::FakeHttpClient::create(move |request| {
            requested
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(request.uri().to_string());
            async move {
                Ok(http_client::Response::builder()
                    .status(503)
                    .body(http_client::AsyncBody::empty())?)
            }
        })
    };
    cx.update(|cx| cx.set_http_client(client));
    let models = tempfile::tempdir().expect("temporary directory");
    let (page, cx) = open_dictation(models.path(), cx);
    for pack in &speech::PACKS {
        let selector = format!("dictation-pack-{}", pack.id);
        assert!(
            cx.debug_bounds(selector.leak()).is_some(),
            "{} has a row",
            pack.id
        );
    }
    let uzbek = speech::packs::pack("uz").expect("the Uzbek pack");
    let status = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| {
            DictationModels::global(cx)
                .expect("the packs")
                .read(cx)
                .status(uzbek)
        })
    };
    assert_eq!(status(cx), PackStatus::NotSelected);

    let switch = cx
        .debug_bounds("dictation-pack-uz")
        .expect("Uzbek's switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(dictation_settings(&page, cx).language_packs, ["uz"]);
    for _ in 0..500 {
        if matches!(status(cx), PackStatus::Failed(_)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
    let PackStatus::Failed(message) = status(cx) else {
        panic!("the download never failed: {:?}", status(cx));
    };
    assert!(message.contains("503"), "{message}");
    let requested = requested
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    // The pack's file and those every pack shares, from tinyasr's pinned commit.
    assert!(
        requested.iter().any(|url| url
            == &format!(
                "https://raw.githubusercontent.com/dkaraush/tinyasr/{}/models/uz.tzf.gz",
                speech::packs::TINYASR_COMMIT
            )),
        "{requested:?}"
    );
    assert!(
        requested
            .iter()
            .any(|url| url.ends_with("/models/silero_vad.onnx.gz")),
        "{requested:?}"
    );
    assert!(!cx.update(|_, cx| DictationModels::is_ready(cx)));

    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(dictation_settings(&page, cx).language_packs.is_empty());
    assert_eq!(status(cx), PackStatus::NotSelected);
}

#[gpui::test]
fn a_pressed_key_becomes_the_custom_push_to_talk_key(cx: &mut TestAppContext) {
    let models = tempfile::tempdir().expect("temporary directory");
    let (page, cx) = open_dictation(models.path(), cx);
    click_dropdown_item("dictation-push-key", "Press a key…", cx);
    cx.simulate_keystrokes("ctrl-alt-v");
    cx.run_until_parked();
    assert_eq!(
        dictation_settings(&page, cx).push_to_talk_key,
        DictationPushKey::Custom("ctrl-alt-v".into())
    );
}
