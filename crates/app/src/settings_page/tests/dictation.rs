//! Tests of Settings › Dictation's rows: every control writes the app's setting, adding a
//! language downloads its pack, the shortcut recorder takes the next keys, and clean-up's Try
//! It asks the machine's server.

use super::*;
use crate::app_settings::{CleanupInstructions, DictationFinish, DictationShortcutMode};
use crate::dictation::models::{DictationModels, PackStatus};
use crate::dictation::{self, InputDeviceInfo, Inventory, PermissionStatus, Support};

fn open_dictation<'a>(
    models: &std::path::Path,
    cx: &'a mut TestAppContext,
) -> (Entity<SettingsPage>, &'a mut gpui::VisualTestContext) {
    open_dictation_with(models, |_| {}, cx)
}

fn open_dictation_with<'a>(
    models: &std::path::Path,
    set_up: impl FnOnce(&mut ServerClient),
    cx: &'a mut TestAppContext,
) -> (Entity<SettingsPage>, &'a mut gpui::VisualTestContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        client.update(cx, |client, _| set_up(client));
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
    // Tall enough for every language's row and the sections after them.
    cx.simulate_resize(gpui::size(px(1100.), px(9000.)));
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
    // Every app can record, so the nav lists Dictation everywhere; only the Mac's and the
    // browser's ask for the microphone.
    assert!(cx.debug_bounds("settings-nav-dictation").is_some());
    assert_eq!(
        cx.debug_bounds("dictation-microphone-granted").is_some(),
        cfg!(target_os = "macos")
    );
    // Only a Mac's keyboard reports 🌐.
    assert_eq!(
        cx.debug_bounds("dictation-fn-key").is_some(),
        cfg!(target_os = "macos")
    );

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

    click_dropdown_item("dictation-shortcut-mode", "Hold", cx);
    assert_eq!(
        dictation_settings(&page, cx).shortcut_mode,
        DictationShortcutMode::Hold
    );

    let auto_detect = cx
        .debug_bounds("dictation-auto-detect")
        .expect("the Auto-Detect switch is shown");
    cx.simulate_click(auto_detect.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!dictation_settings(&page, cx).auto_detect);
}

/// Every language has a row; Download adds it, which downloads its pack (here from a server
/// that's down, so the download fails), and ⋯ › Remove lets it go.
#[gpui::test]
fn adding_a_language_downloads_its_pack(cx: &mut TestAppContext) {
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
    open_all_languages(cx);
    for code in ["en", "ru", "uz", "de"] {
        let selector = format!("dictation-add-{code}");
        assert!(
            cx.debug_bounds(selector.leak()).is_some(),
            "{code} has a row"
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

    let add = cx
        .debug_bounds("dictation-add-uz")
        .expect("Uzbek's Download");
    cx.simulate_click(add.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(dictation_settings(&page, cx).languages, ["uz"]);
    assert!(cx.debug_bounds("dictation-language-uz").is_some());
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

    click_dropdown_item("dictation-more-uz", "Remove", cx);
    assert!(dictation_settings(&page, cx).languages.is_empty());
    assert_eq!(status(cx), PackStatus::NotSelected);
}

#[gpui::test]
fn the_recorder_takes_the_next_shortcut(cx: &mut TestAppContext) {
    let models = tempfile::tempdir().expect("temporary directory");
    let (page, cx) = open_dictation(models.path(), cx);
    let recorder = cx
        .debug_bounds("dictation-shortcut")
        .expect("the shortcut recorder");
    cx.simulate_click(recorder.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    // A key without a modifier can't be the shortcut: it would type.
    cx.simulate_keystrokes("v");
    cx.run_until_parked();
    assert_eq!(
        dictation_settings(&page, cx).shortcut,
        crate::app_settings::DEFAULT_DICTATION_SHORTCUT
    );
    cx.simulate_keystrokes("ctrl-alt-v");
    cx.run_until_parked();
    assert_eq!(dictation_settings(&page, cx).shortcut, "ctrl-alt-v");
}

/// Clean-up's rows write its settings, and Try It sends the sample with the built-in
/// instructions to the machine's server, showing what came back.
#[gpui::test]
fn clean_up_rows_and_try_it(cx: &mut TestAppContext) {
    let models = tempfile::tempdir().expect("temporary directory");
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (page, cx) = open_dictation_with(
        models.path(),
        {
            let asked = asked.clone();
            move |client| {
                client.answer_for_test(move |request| match request {
                    Request::CleanUpDictation {
                        text, instructions, ..
                    } => {
                        asked
                            .borrow_mut()
                            .push((text.clone(), instructions.clone()));
                        Some(Response::CleanedUp(
                            "So I think we should meet tomorrow at the office.".into(),
                        ))
                    }
                    _ => None,
                })
            }
        },
        cx,
    );
    assert!(cx.debug_bounds("dictation-cleanup-provider").is_none());
    let switch = cx
        .debug_bounds("dictation-cleanup")
        .expect("the clean-up switch");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(dictation_settings(&page, cx).cleanup.enabled);
    assert!(cx.debug_bounds("dictation-cleanup-provider").is_some());

    click_dropdown_item("dictation-cleanup-instructions", "Custom", cx);
    assert_eq!(
        dictation_settings(&page, cx).cleanup.instructions,
        CleanupInstructions::Custom
    );
    assert!(cx.debug_bounds("dictation-cleanup-editor").is_some());
    click_dropdown_item("dictation-cleanup-instructions", "Built-in", cx);

    let try_it = cx
        .debug_bounds("dictation-cleanup-try-button")
        .expect("Try It is shown");
    cx.simulate_click(try_it.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *asked.borrow(),
        [(
            crate::dictation::cleanup::TRY_IT.to_string(),
            crate::dictation::cleanup::BUILT_IN.to_string()
        )]
    );
    page.read_with(cx, |page, _| {
        assert!(
            matches!(&page.cleanup_try, crate::settings_page::dictation::cleanup::CleanupTry::Done { text, .. } if text.starts_with("So I think")),
            "Try It shows the answer"
        );
    });
}

/// Holding 🌐 is a Mac's only, on by default; while macOS's own "Press 🌐 key to" isn't Do
/// Nothing, a line under the switch says so, with Keyboard settings beside it.
#[cfg(target_os = "macos")]
#[gpui::test]
fn the_fn_key_switch_and_its_macos_setting(cx: &mut TestAppContext) {
    use crate::dictation::fn_key::{FnUsage, set_usage_for_test};

    let models = tempfile::tempdir().expect("temporary directory");
    let (page, cx) = open_dictation(models.path(), cx);
    assert!(dictation_settings(&page, cx).fn_key);
    // Until it's read, nothing is said about it.
    assert!(cx.debug_bounds("dictation-fn-key-usage").is_none());
    cx.update(|_, cx| set_usage_for_test(Some(FnUsage::ShowEmoji), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-fn-key-usage").is_some());
    cx.update(|_, cx| set_usage_for_test(Some(FnUsage::DoNothing), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-fn-key-usage").is_none());

    cx.update(|_, cx| set_usage_for_test(Some(FnUsage::StartDictation), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-fn-key-usage").is_some());
    let switch = cx
        .debug_bounds("dictation-fn-key")
        .expect("the 🌐 switch is shown");
    cx.simulate_click(switch.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!dictation_settings(&page, cx).fn_key);
    // Off, macOS's setting no longer matters here.
    assert!(cx.debug_bounds("dictation-fn-key-usage").is_none());
}

fn click_selector(selector: &'static str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// Vocabulary's rows (`design/upstream-features`, topic 9 B): Add Term makes a row whose
/// Written field takes the keys, Sounds like takes several spellings, a spelling another term
/// has already is listed as not applied, and × removes its term.
#[gpui::test]
fn vocabulary_rows_write_the_terms(cx: &mut TestAppContext) {
    use crate::app_settings::DictationTerm;

    let models = tempfile::tempdir().expect("temporary directory");
    let (page, cx) = open_dictation(models.path(), cx);
    assert!(cx.debug_bounds("dictation-term-0").is_none());

    click_selector("dictation-vocabulary-add", cx);
    assert!(cx.debug_bounds("dictation-term-0").is_some());
    assert!(
        dictation_settings(&page, cx).vocabulary.is_empty(),
        "a row with no written word isn't a term yet"
    );
    cx.simulate_input("agentZ");
    cx.run_until_parked();
    assert_eq!(
        dictation_settings(&page, cx).vocabulary,
        [DictationTerm {
            written: "agentZ".into(),
            heard: Vec::new(),
        }]
    );
    page.update_in(cx, |page, window, cx| {
        let heard = page.vocabulary_rows[0].heard.focus_handle(cx);
        window.focus(&heard, cx);
    });
    cx.simulate_input("agent z,  agent zed ,");
    cx.run_until_parked();
    assert_eq!(
        dictation_settings(&page, cx).vocabulary[0].heard,
        ["agent z", "agent zed"]
    );
    assert!(cx.debug_bounds("dictation-vocabulary-rejected").is_none());

    click_selector("dictation-vocabulary-add", cx);
    cx.simulate_input("Agent Z");
    page.update_in(cx, |page, window, cx| {
        let heard = page.vocabulary_rows[1].heard.focus_handle(cx);
        window.focus(&heard, cx);
    });
    cx.simulate_input("Agent  z");
    cx.run_until_parked();
    assert_eq!(dictation_settings(&page, cx).vocabulary.len(), 2);
    assert!(cx.debug_bounds("dictation-vocabulary-rejected").is_some());

    click_selector("dictation-term-remove-1", cx);
    assert_eq!(dictation_settings(&page, cx).vocabulary.len(), 1);
    assert!(cx.debug_bounds("dictation-term-1").is_none());
    assert!(cx.debug_bounds("dictation-vocabulary-rejected").is_none());
}

/// With Auto-Detect off a dictation is in one of the ticked languages, so the last tick stays:
/// none ticked would hear every language while the page says otherwise.
#[test]
fn the_last_ticked_language_stays_ticked() {
    let mut settings = crate::app_settings::DictationSettings {
        languages: vec!["en".into(), "hu".into()],
        auto_detect: false,
        ..Default::default()
    };
    // As a file of before says it.
    assert_eq!(settings.ticked_languages(), ["en", "hu"]);
    settings.tick("hu", false);
    assert_eq!(settings.fixed_languages(), Some(vec!["en".to_string()]));
    settings.tick("en", false);
    assert_eq!(settings.fixed_languages(), Some(vec!["en".to_string()]));
    // Its language removed, what's left counts.
    settings.languages.retain(|language| language != "en");
    assert_eq!(settings.fixed_languages(), Some(vec!["hu".to_string()]));
}

/// Going to a field while the shortcut is recorded ends the recording, so its letters arrive.
#[gpui::test]
fn typing_elsewhere_ends_recording_the_shortcut(cx: &mut TestAppContext) {
    let models = tempfile::tempdir().expect("a models folder");
    let (page, cx) = open_dictation(models.path(), cx);
    page.update_in(cx, |page, window, cx| {
        page.dictation_key_capture = true;
        window.focus(&page.focus_handle, cx);
    });
    cx.run_until_parked();
    assert!(page.read_with(cx, |page, _| page.dictation_key_capture));
    page.update_in(cx, |page, window, cx| {
        window.focus(&page.search_focus_handle(cx), cx)
    });
    cx.simulate_input("abc");
    cx.run_until_parked();
    page.read_with(cx, |page, cx| {
        assert!(!page.dictation_key_capture);
        assert_eq!(page.search_input.read(cx).text(), "abc");
    });
}

fn open_all_languages(cx: &mut gpui::VisualTestContext) {
    let row = cx
        .debug_bounds("dictation-all-languages")
        .expect("All languages");
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

/// All languages is folded as the page opens, and a search looks into it all the same.
#[gpui::test]
fn languages_fold_away_and_a_search_finds_them(cx: &mut TestAppContext) {
    let models = tempfile::tempdir().expect("temporary directory");
    let (page, cx) = open_dictation(models.path(), cx);
    assert!(cx.debug_bounds("dictation-add-hu").is_none());

    open_all_languages(cx);
    assert!(cx.debug_bounds("dictation-add-hu").is_some());
    open_all_languages(cx);
    assert!(cx.debug_bounds("dictation-add-hu").is_none());

    page.update_in(cx, |page, window, cx| {
        window.focus(&page.search_focus_handle(cx), cx);
    });
    cx.simulate_input("hungarian");
    cx.run_until_parked();
    assert_eq!(shown_section(&page, cx), Section::Dictation);
    assert!(cx.debug_bounds("dictation-add-hu").is_some());
    assert!(cx.debug_bounds("dictation-add-de").is_none());
}
