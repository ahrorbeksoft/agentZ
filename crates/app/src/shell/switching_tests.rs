//! The sidebar's keys as the shell runs them: ⌘1–⌘9, ⌘⇧[ / ⌘⇧] and ⌃⇧Tab / ⌃Tab open cards
//! (and leave a terminal its ⌃Tab), holding ⌘ shows the cards' keys, and Escape clears
//! selected cards before anything else takes it.

use std::time::Duration;

use gpui::{Modifiers, TestAppContext};
use text_input::secondary;

use super::draft_tests::{active_thread, demo_snapshot, init_for_drafts, install_mock_agent};
use super::*;
use crate::sidebar::JUMP_HINT_DELAY;

/// The cards are 6 (api, the latest), 5 and 7 (demo); launching opens draft 9.
#[gpui::test]
fn number_keys_and_brackets_open_cards(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(9));

    cx.simulate_keystrokes(secondary!("2"));
    assert_eq!(active_thread(&shell, cx), Some(5));
    cx.simulate_keystrokes(secondary!("}"));
    assert_eq!(active_thread(&shell, cx), Some(7));
    // Past the last card, round to the first, and back.
    cx.simulate_keystrokes(secondary!("}"));
    assert_eq!(active_thread(&shell, cx), Some(6));
    cx.simulate_keystrokes(secondary!("{"));
    assert_eq!(active_thread(&shell, cx), Some(7));
    cx.simulate_keystrokes(secondary!("{"));
    cx.simulate_keystrokes(secondary!("{"));
    assert_eq!(active_thread(&shell, cx), Some(6));
    // A key with no card does nothing.
    cx.simulate_keystrokes(secondary!("9"));
    assert_eq!(active_thread(&shell, cx), Some(6));
}

/// ⌃Tab and ⌃⇧Tab step through the cards as ⌘⇧] and ⌘⇧[ do, round past either end; a
/// focused terminal keeps ⌃Tab.
#[gpui::test]
fn ctrl_tab_steps_through_the_cards_and_goes_round(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(9));

    // From the draft, which has no card, the first card.
    cx.simulate_keystrokes("ctrl-tab");
    assert_eq!(active_thread(&shell, cx), Some(6));
    cx.simulate_keystrokes("ctrl-tab ctrl-tab");
    assert_eq!(active_thread(&shell, cx), Some(7));
    cx.simulate_keystrokes("ctrl-tab");
    assert_eq!(active_thread(&shell, cx), Some(6));
    cx.simulate_keystrokes("ctrl-shift-tab");
    assert_eq!(active_thread(&shell, cx), Some(7));
    cx.simulate_keystrokes("ctrl-shift-tab");
    assert_eq!(active_thread(&shell, cx), Some(5));

    // In a terminal no binding takes ⌃Tab, so it reaches the terminal.
    cx.update(|_, cx| {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let shell_context = gpui::KeyContext::parse("Shell").expect("a context");
        let terminal_context = gpui::KeyContext::parse("Terminal").expect("a context");
        for keys in ["ctrl-tab", "ctrl-shift-tab"] {
            let keystroke = gpui::Keystroke::parse(keys).expect("a keystroke");
            let (in_shell, _) = keymap.bindings_for_input(
                std::slice::from_ref(&keystroke),
                std::slice::from_ref(&shell_context),
            );
            assert_eq!(in_shell.len(), 1, "{keys} switches threads");
            let (in_terminal, _) = keymap.bindings_for_input(
                &[keystroke],
                &[shell_context.clone(), terminal_context.clone()],
            );
            assert!(in_terminal.is_empty(), "{keys} stays the terminal's");
        }
    });
}

/// Holding ⌘ shows the cards' keys after 200 ms; not under a sheet, where they do nothing.
#[gpui::test]
fn holding_cmd_shows_the_cards_keys(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    // From the message box, whose own binding of the keys hid which they are.
    let in_composer = cx.update(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains(crate::agent_view::KEY_CONTEXT))
    });
    assert!(in_composer);

    cx.simulate_modifiers_change(secondary);
    cx.executor().advance_clock(JUMP_HINT_DELAY);
    cx.run_until_parked();
    let hint = cx.debug_bounds("jump-hint-1").expect("the card's key");
    assert!(hint.size.width > px(16.), "a key is in it: {hint:?}");
    assert!(cx.debug_bounds("jump-hint-3").is_some());
    assert!(cx.debug_bounds("jump-hint-4").is_none());
    cx.simulate_modifiers_change(Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("jump-hint-1").is_none());

    shell.update_in(cx, |shell, window, cx| {
        shell.open_settings(&OpenSettings, window, cx)
    });
    cx.simulate_modifiers_change(secondary);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(!shell.read_with(cx, |shell, cx| shell.sidebar.read(cx).shows_jump_hints()));
}

/// Escape clears the selected cards wherever the keys are, and does nothing else then.
#[gpui::test]
fn escape_clears_the_selected_cards(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(install_mock_agent);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    for id in [5, 7] {
        let card = cx
            .debug_bounds(format!("thread-card-{id}").leak())
            .expect("the card is drawn");
        cx.simulate_click(card.center(), secondary);
        cx.run_until_parked();
    }
    let has_selection = |cx: &mut gpui::VisualTestContext| {
        shell.read_with(cx, |shell, cx| shell.sidebar.read(cx).has_card_selection())
    };
    assert!(has_selection(cx));
    assert_eq!(active_thread(&shell, cx), Some(9));

    cx.simulate_keystrokes("escape");
    assert!(!has_selection(cx));
    assert!(cx.debug_bounds("card-selected-5").is_none());
}

/// With a dialog open, the keys do nothing to what's under it, and a thread opened by something
/// else opens under it without the focus. A picker gives way to the keys.
#[gpui::test]
fn the_keys_leave_what_is_under_a_dialog_alone(cx: &mut TestAppContext) {
    let (store, _) = init_for_drafts(cx);
    cx.update(|cx| {
        install_mock_agent(cx);
        crate::snooze::init(cx);
        crate::go_to_picker::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    store.update(cx, |store, cx| {
        store.set_snapshot(demo_snapshot(&[], &[]), cx)
    });
    cx.run_until_parked();
    let thread = |id: u64| ThreadKey {
        machine: MachineId::Local,
        thread: projects::ThreadId(id),
    };
    let overlay =
        |cx: &mut gpui::VisualTestContext| shell.read_with(cx, |shell, _| shell.overlay_kind());

    shell.update_in(cx, |shell, window, cx| {
        shell.open_custom_snooze(vec![thread(5)], window, cx)
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(secondary!("2"));
    cx.simulate_keystrokes(secondary!(","));
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(9));
    assert_eq!(overlay(cx), Some(OverlayKind::CustomSnooze));
    assert!(shell.read_with(cx, |shell, _| !shell.has_sheet()));

    shell.update_in(cx, |shell, window, cx| {
        shell.open_thread(thread(7), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(7));
    // The dialog has the keys still.
    cx.simulate_keystrokes("escape");
    assert_eq!(overlay(cx), None);

    cx.simulate_keystrokes(secondary!("p"));
    assert_eq!(overlay(cx), Some(OverlayKind::GoTo));
    cx.simulate_keystrokes(secondary!("2"));
    cx.run_until_parked();
    assert_eq!(overlay(cx), None);
    assert_eq!(active_thread(&shell, cx), Some(5));
}
