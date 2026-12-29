//! Tests of dictating into the composer, with a fake helper that speaks the real one's
//! protocol and a fake recognizer: no test can hear a microphone or load a model. Clean-up's
//! answers come from the test client, never a real CLI.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::dictation::models::{FakeRecognizer, set_recognizer_for_test};
use crate::dictation::{self, PermissionStatus, Support};

use super::*;
use crate::dictation::session::{DictationPhase, DictationSession};

mod fn_key;
mod handover;
mod sending;
mod vocabulary;

/// A helper that records some audio, in which the fake recognizer hears "hello", and on `stop`
/// the rest, after which it hears "Hello world."; with `fail`, its microphone fails instead.
fn fake_helper(directory: &Path, fail: bool) -> PathBuf {
    let path = directory.join(if fail { "failing" } else { "hearing" });
    let ending = if fail {
        r#"echo '{"event":"error","code":"microphone-failed","message":"The microphone stopped."}'"#
    } else {
        r#"echo '{"event":"audio","samples":"AAAAPwAAgL8="}'
echo '{"event":"stopped"}'"#
    };
    let script = format!(
        r#"#!/bin/sh
echo '{{"event":"languages","languages":["en-US"]}}'
echo '{{"event":"recording"}}'
echo '{{"event":"level","level":0.5}}'
echo '{{"event":"audio","samples":"AAAAPwAAgL8="}}'
read command
[ "$command" = "stop" ] || exit 0
{ending}
"#
    );
    std::fs::write(&path, script).expect("writing the fake helper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("making it executable");
    }
    path
}

/// Runs the view until `done`, as the helper is a real process.
fn run_until(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
    what: &str,
    done: impl Fn(&AgentView, &App) -> bool,
) {
    for _ in 0..500 {
        cx.run_until_parked();
        if view.read_with(cx, |view, cx| done(view, cx)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never {what}");
}

/// The default shortcut, ⌘⇧D (Ctrl+Shift+D off a Mac).
const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "cmd-shift-d"
} else {
    "ctrl-shift-d"
};

/// The shortcut down and up, as a tap; GPUI's `simulate_keystrokes` sends only the key-down.
fn tap_dictation(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(SHORTCUT);
    release_dictation(cx);
}

fn release_dictation(cx: &mut VisualTestContext) {
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(SHORTCUT).expect("the dictation keystroke parses"),
    });
}

fn phase(cx: &mut VisualTestContext) -> DictationPhase {
    cx.update(|_, cx| DictationSession::global(cx).read(cx).phase().clone())
}

fn set_up_dictation(directory: &Path, cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        dictation::set_support_for_test(
            Support::Available,
            Some(fake_helper(directory, false)),
            cx,
        );
        set_recognizer_for_test(std::sync::Arc::new(FakeRecognizer), cx);
    });
}

fn change_dictation_settings(
    cx: &mut VisualTestContext,
    change: impl FnOnce(&mut crate::app_settings::DictationSettings),
) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| change(&mut settings.dictation), cx)
        })
    });
    cx.run_until_parked();
}

fn composer_text(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
}

/// One test for both, as the composers share the one microphone.
#[gpui::test]
fn dictated_words_go_to_the_cursor_and_a_failure_takes_them_back(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open(2, false, cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("Fix ", cx));
    let focus = composer.read_with(cx, |composer, cx| composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));

    // Where this Mac can't dictate, there's no microphone.
    cx.update(|_, cx| dictation::set_support_for_test(Support::Unavailable, None, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-listening").is_none());

    let helper = fake_helper(directory.path(), false);
    cx.update(|_, cx| dictation::set_support_for_test(Support::Available, Some(helper), cx));

    // Until a language is downloaded, the mic is greyed and says where to pick one.
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-blocked").is_some());
    tap_dictation(cx);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            DictationSession::global(cx).read(cx).phase(),
            &DictationPhase::Idle
        );
        set_recognizer_for_test(std::sync::Arc::new(FakeRecognizer), cx);
    });

    // When macOS has refused the microphone, the mic stays but is greyed, and the shortcut
    // doesn't start. (Not yet asked is different: starting is what asks.)
    cx.update(|_, cx| dictation::set_microphone_permission_for_test(PermissionStatus::Denied, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("dictation-blocked").is_some());
    tap_dictation(cx);
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            DictationSession::global(cx).read(cx).phase(),
            &DictationPhase::Idle
        );
        dictation::set_microphone_permission_for_test(PermissionStatus::Authorized, cx)
    });
    cx.run_until_parked();

    // t3code's shortcut starts it, and the words heard appear at the cursor.
    tap_dictation(cx);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    assert_eq!(
        cx.update(|_, cx| crate::sound::take_played_for_test(cx)),
        [crate::sound::Sound::DictationStart]
    );
    run_until(&view, cx, "showed what it heard", |view, cx| {
        view.composer.read(cx).text() == "Fix hello"
    });
    assert_eq!(
        composer.read_with(cx, |composer, _| composer.dimmed_range()),
        Some(4..9)
    );
    assert!(cx.debug_bounds("dictation-listening").is_some());
    cx.update(|_, cx| {
        assert_eq!(DictationSession::global(cx).read(cx).level(), 0.5);
        assert_eq!(DictationSession::global(cx).read(cx).language(), Some("en"));
    });

    // Stopping puts the final words in place of the partial ones.
    tap_dictation(cx);
    run_until(&view, cx, "finished", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });
    assert_eq!(composer_text(&view, cx), "Fix Hello um world.");
    assert_eq!(
        cx.update(|_, cx| crate::sound::take_played_for_test(cx)),
        [crate::sound::Sound::DictationStop]
    );
    assert_eq!(
        composer.read_with(cx, |composer, _| composer.dimmed_range()),
        None
    );

    // A dictation that fails takes its words back out and says why.
    let failing = fake_helper(directory.path(), true);
    cx.update(|_, cx| dictation::set_support_for_test(Support::Available, Some(failing), cx));
    view.update(cx, |view, cx| view.start_dictation(cx));
    run_until(&view, cx, "showed what it heard", |view, cx| {
        view.composer.read(cx).text() == "Fix Hello um world. hello"
    });
    view.update(cx, |view, cx| view.finish_dictation(cx));
    run_until(&view, cx, "failed", |_, cx| {
        matches!(
            DictationSession::global(cx).read(cx).phase(),
            DictationPhase::Error { .. }
        )
    });
    assert_eq!(composer_text(&view, cx), "Fix Hello um world.");
    assert_eq!(
        cx.update(|_, cx| crate::sound::take_played_for_test(cx)),
        [crate::sound::Sound::DictationStart]
    );
    assert_eq!(
        composer.read_with(cx, |composer, _| composer.dimmed_range()),
        None
    );
    assert!(cx.debug_bounds("dictation-error").is_some());
    // Escape dismisses the notice.
    cx.simulate_keystrokes("escape");
    assert_eq!(
        cx.update(|_, cx| DictationSession::global(cx).read(cx).phase().clone()),
        DictationPhase::Idle
    );

    // The microphone failed in the middle, so what it heard is kept: Retry hears it again.
    view.update(cx, |view, cx| view.start_dictation(cx));
    run_until(&view, cx, "showed what it heard", |view, cx| {
        view.composer.read(cx).text() == "Fix Hello um world. hello"
    });
    view.update(cx, |view, cx| view.finish_dictation(cx));
    run_until(&view, cx, "failed", |_, cx| {
        matches!(
            DictationSession::global(cx).read(cx).phase(),
            DictationPhase::Error { .. }
        )
    });
    // While its language is downloaded again, Retry waits rather than lose it.
    let recognizer = cx.update(|_, cx| crate::dictation::models::take_recognizer_for_test(cx));
    click("dictation-retry", cx);
    assert!(cx.update(|_, cx| DictationSession::global(cx).read(cx).can_retry()));
    cx.update(|_, cx| set_recognizer_for_test(recognizer, cx));
    click("dictation-retry", cx);
    run_until(&view, cx, "heard it again", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });
    assert_eq!(
        composer_text(&view, cx),
        "Fix Hello um world. Hello um world."
    );
}

/// Settings › Dictation's Send it sends the transcript as soon as its final words are in.
#[gpui::test]
fn finishing_dictation_can_send_the_transcript(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |settings| settings.dictation.finish = crate::app_settings::DictationFinish::Send,
                cx,
            )
        });
        dictation::set_support_for_test(
            Support::Available,
            Some(fake_helper(directory.path(), false)),
            cx,
        );
        set_recognizer_for_test(std::sync::Arc::new(FakeRecognizer), cx);
    });

    view.update(cx, |view, cx| view.start_dictation(cx));
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    view.update(cx, |view, cx| view.finish_dictation(cx));
    run_until(&view, cx, "finished", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });

    assert_eq!(composer_text(&view, cx), "");
    let requests = sent(&client, cx);
    assert!(
        requests.iter().any(
            |request| matches!(request, Request::Prompt { prompt, .. } if *prompt == PromptPart::text("Hello um world."))
        ),
        "{requests:?}"
    );
}

/// Settings › Dictation's switch mutes the start and finish cues.
#[gpui::test]
fn dictation_cues_follow_their_setting(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open(2, false, cx);
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.dictation.sounds = false, cx)
        });
        dictation::set_support_for_test(
            Support::Available,
            Some(fake_helper(directory.path(), false)),
            cx,
        );
        set_recognizer_for_test(std::sync::Arc::new(FakeRecognizer), cx);
    });

    view.update(cx, |view, cx| view.start_dictation(cx));
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    view.update(cx, |view, cx| view.finish_dictation(cx));
    run_until(&view, cx, "finished", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });
    assert_eq!(
        cx.update(|_, cx| crate::sound::take_played_for_test(cx)),
        []
    );
}

/// In Auto mode, holding the shortcut for 300 ms or more is push-to-talk: its key repeat doesn't stop it, and letting
/// go finishes. A quicker tap is the toggle the long test above uses.
#[gpui::test]
fn holding_the_dictation_shortcut_finishes_on_release(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open(2, false, cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    let focus = composer.read_with(cx, |composer, cx| composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.update(|_, cx| {
        dictation::set_support_for_test(
            Support::Available,
            Some(fake_helper(directory.path(), false)),
            cx,
        );
        set_recognizer_for_test(std::sync::Arc::new(FakeRecognizer), cx);
    });

    cx.simulate_keystrokes(SHORTCUT);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    // The letter's repeat while the chord stays down is not a second tap.
    cx.simulate_keystrokes(SHORTCUT);
    assert_eq!(
        cx.update(|_, cx| DictationSession::global(cx).read(cx).phase().clone()),
        DictationPhase::Listening
    );
    cx.executor()
        .advance_clock(crate::dictation::session::SHORTCUT_HOLD);
    release_dictation(cx);
    run_until(&view, cx, "finished", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });
    assert_eq!(composer_text(&view, cx), "Hello um world.");
}

/// Toggle mode ignores a hold: letting go keeps listening, and the next press finishes. A
/// rebound shortcut replaces ⌘⇧D in the composer.
#[gpui::test]
fn toggle_mode_and_a_rebound_shortcut(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open(2, false, cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    let focus = composer.read_with(cx, |composer, cx| composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    set_up_dictation(directory.path(), cx);
    change_dictation_settings(cx, |settings| {
        settings.shortcut_mode = crate::app_settings::DictationShortcutMode::Toggle;
        settings.shortcut = "ctrl-alt-v".into();
    });

    // The old shortcut does nothing now.
    tap_dictation(cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);

    cx.simulate_keystrokes("ctrl-alt-v");
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    cx.executor()
        .advance_clock(crate::dictation::session::SHORTCUT_HOLD);
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("ctrl-alt-v").expect("the keystroke parses"),
    });
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Listening);
    cx.simulate_keystrokes("ctrl-alt-v");
    run_until(&view, cx, "finished", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
    });
    assert_eq!(composer_text(&view, cx), "Hello um world.");
}

/// With clean-up on, the words heard are dimmed while the machine's CLI cleans them up, then
/// replaced; one undo brings back the words as heard. A failed clean-up keeps them and says so.
#[gpui::test]
fn clean_up_replaces_the_words_and_undo_brings_them_back(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("Fix ", cx));
    let focus = composer.read_with(cx, |composer, cx| composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    set_up_dictation(directory.path(), cx);
    change_dictation_settings(cx, |settings| settings.cleanup.enabled = true);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    client.update(cx, |client, _| {
        client.hold_unanswered_for_test();
        let asked = asked.clone();
        client.answer_for_test(move |request| {
            if let Request::CleanUpDictation { text, .. } = request {
                asked.borrow_mut().push(text.clone());
            }
            None
        });
    });

    tap_dictation(cx);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    tap_dictation(cx);
    run_until(&view, cx, "cleaning up", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::CleaningUp
    });
    assert_eq!(composer_text(&view, cx), "Fix Hello um world.");
    assert_eq!(
        composer.read_with(cx, |composer, _| composer.dimmed_range()),
        Some(4..19)
    );
    assert!(cx.debug_bounds("dictation-cleaning-capsule").is_some());
    assert_eq!(*asked.borrow(), ["Hello um world."]);
    // Skip keeps the words as heard.
    click("dictation-skip", cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
    assert_eq!(composer_text(&view, cx), "Fix Hello um world.");
    assert_eq!(
        composer.read_with(cx, |composer, _| composer.dimmed_range()),
        None
    );

    // Answered, the cleaned text replaces them as its own undo step.
    composer.update(cx, |composer, cx| composer.set_text("Fix ", cx));
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::CleanUpDictation { .. } => Some(Response::CleanedUp("Hello world.".into())),
            _ => None,
        })
    });
    tap_dictation(cx);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    tap_dictation(cx);
    run_until(&view, cx, "cleaned up", |view, cx| {
        view.composer.read(cx).text() == "Fix Hello world."
    });
    assert_eq!(phase(cx), DictationPhase::Idle);
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    cx.simulate_keystrokes(undo);
    assert_eq!(composer_text(&view, cx), "Fix Hello um world.");

    // An answer that isn't the words cleaned up keeps them, and says so.
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::CleanUpDictation { .. } => Some(Response::CleanedUp(
                "Sure! Here is your cleaned up text, ready to paste anywhere.".into(),
            )),
            _ => None,
        })
    });
    tap_dictation(cx);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    tap_dictation(cx);
    run_until(&view, cx, "failed to clean up", |_, cx| {
        matches!(
            DictationSession::global(cx).read(cx).phase(),
            DictationPhase::CleanupFailed { .. }
        )
    });
    assert_eq!(composer_text(&view, cx), "Hello um world.");
    assert!(cx.debug_bounds("dictation-cleanup-failed").is_some());
}

/// Escape while a dictation that sends is being cleaned up keeps the words as heard, unsent,
/// and a new dictation then doesn't send them either; neither crashes, as both ask from the
/// view the clean-up would send from.
#[gpui::test]
fn escape_during_a_clean_up_that_sends_keeps_the_words(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cx.executor().allow_parking();
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    let focus = composer.read_with(cx, |composer, cx| composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    set_up_dictation(directory.path(), cx);
    change_dictation_settings(cx, |settings| {
        settings.cleanup.enabled = true;
        settings.finish = crate::app_settings::DictationFinish::Send;
    });
    client.update(cx, |client, _| {
        client.hold_unanswered_for_test();
        client.answer_for_test(|_| None);
    });

    tap_dictation(cx);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    tap_dictation(cx);
    run_until(&view, cx, "cleaning up", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::CleaningUp
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
    assert_eq!(composer_text(&view, cx), "Hello um world.");
    let requests = sent(&client, cx);
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request, Request::Prompt { .. })),
        "{requests:?}"
    );

    // Nor does one whose words the user corrects meanwhile, once the CLI answers.
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    tap_dictation(cx);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    tap_dictation(cx);
    run_until(&view, cx, "cleaning up", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::CleaningUp
    });
    composer.update(cx, |composer, cx| {
        composer.replace_text(6..8, "big", cx);
    });
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
    assert_eq!(composer_text(&view, cx), "Hello big world.");
}
