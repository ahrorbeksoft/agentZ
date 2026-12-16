//! Holding 🌐 (fn) to dictate in the composer, and its double-tap going hands-free. GPUI
//! reports 🌐 as a modifiers change, so the tests send those as macOS does.

use gpui::Modifiers;

use super::*;
use crate::dictation::session::SHORTCUT_HOLD;

/// A thread's composer, focused, with the fake helper and recognizer.
fn open_composer<'a>(
    directory: &Path,
    cx: &'a mut TestAppContext,
) -> (Entity<AgentView>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let (view, cx) = open(2, false, cx);
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    let focus = composer.read_with(cx, |composer, cx| composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    set_up_dictation(directory, cx);
    (view, cx)
}

fn fn_down(cx: &mut VisualTestContext) {
    cx.simulate_modifiers_change(Modifiers::function());
}

fn fn_up(cx: &mut VisualTestContext) {
    cx.simulate_modifiers_change(Modifiers::none());
}

/// Past the hold threshold, as the key stays down.
fn hold(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(SHORTCUT_HOLD);
    cx.run_until_parked();
}

fn is(phase: DictationPhase) -> impl Fn(&AgentView, &App) -> bool {
    move |_, cx| DictationSession::global(cx).read(cx).phase() == &phase
}

/// 🌐 held alone starts once it has been down for the hold threshold, not before, and letting
/// go finishes with the words in the composer.
#[gpui::test]
fn holding_fn_dictates_until_it_is_let_go(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open_composer(directory.path(), cx);

    fn_down(cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
    hold(cx);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    fn_up(cx);
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    assert_eq!(composer_text(&view, cx), "Hello um world.");
}

/// 🌐 with another key is a shortcut (🌐⌫, 🌐F1), and 🌐 with ⇧ isn't 🌐 alone: neither
/// dictates, however long it's held.
#[gpui::test]
fn fn_with_another_key_does_not_dictate(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (_view, cx) = open_composer(directory.path(), cx);

    fn_down(cx);
    cx.simulate_keystrokes("fn-f1");
    hold(cx);
    assert_eq!(phase(cx), DictationPhase::Idle);
    fn_up(cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);

    fn_down(cx);
    cx.simulate_modifiers_change(Modifiers {
        function: true,
        shift: true,
        ..Modifiers::none()
    });
    fn_down(cx);
    hold(cx);
    assert_eq!(phase(cx), DictationPhase::Idle);
    fn_up(cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);

    // A quick tap then a key isn't the double-tap's first half.
    fn_down(cx);
    fn_up(cx);
    cx.simulate_keystrokes("a");
    fn_down(cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
    fn_up(cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
}

/// A double-tap starts hands-free, which letting go leaves on; the next tap of 🌐 stops it. A
/// tap with a key in it (🌐⌫ while it listens) doesn't.
#[gpui::test]
fn a_double_tap_is_hands_free_until_the_next_tap(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open_composer(directory.path(), cx);

    fn_down(cx);
    fn_up(cx);
    fn_down(cx);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    fn_up(cx);
    hold(cx);
    assert_eq!(phase(cx), DictationPhase::Listening);

    fn_down(cx);
    cx.simulate_keystrokes("fn-f1");
    fn_up(cx);
    hold(cx);
    assert_eq!(phase(cx), DictationPhase::Listening);

    fn_down(cx);
    fn_up(cx);
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    assert_eq!(composer_text(&view, cx), "Hello um world.");
}

/// Settings › Dictation's switch off, 🌐 is only a modifier: neither a hold nor a double-tap
/// dictates.
#[gpui::test]
fn the_switch_off_leaves_fn_alone(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (_view, cx) = open_composer(directory.path(), cx);
    change_dictation_settings(cx, |settings| settings.fn_key = false);

    fn_down(cx);
    hold(cx);
    assert_eq!(phase(cx), DictationPhase::Idle);
    fn_up(cx);
    fn_down(cx);
    fn_up(cx);
    fn_down(cx);
    hold(cx);
    assert_eq!(phase(cx), DictationPhase::Idle);
    fn_up(cx);
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
}

/// 🌐 works wherever focus is in the thread, not only in the composer: held with find's
/// query focused, it dictates into the composer.
#[gpui::test]
fn holding_fn_dictates_with_focus_elsewhere_in_the_thread(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, cx) = open_composer(directory.path(), cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the checkout page".into()),
                Entry::AgentMessage("Fixed the checkout total.".into()),
            ],
            cx,
        )
    });
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| {
        view.find_in_thread(&crate::agent_view::FindInThread, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("thread-find").is_some());
    let composer_focused = view.update_in(cx, |view, window, cx| {
        view.composer.focus_handle(cx).is_focused(window)
    });
    assert!(!composer_focused, "find's query has focus");

    fn_down(cx);
    hold(cx);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    fn_up(cx);
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    assert_eq!(composer_text(&view, cx), "Hello um world.");
}
