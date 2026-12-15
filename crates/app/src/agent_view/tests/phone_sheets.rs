//! Tests of the phone sheets (`design/mobile-view`, topic 9, mock pickers-A): Thread settings
//! lists the agents, models, thinking levels and modes and sets them on a tap; the Add sheet
//! shows its tiles; the scrim and Done close.

use super::models::{config_values_sent, install_picker_agents, mock_models, offer_models};
use super::*;

fn phone_size(cx: &mut VisualTestContext) {
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(844.)));
    cx.run_until_parked();
}

/// A sent message, so the thread shows its conversation and bottom composer rather than the
/// centered new-thread screen an empty thread gets, connected as a finished turn leaves it.
fn finish_thread(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            vec![
                Entry::UserMessage("Fix the login".into()),
                Entry::AgentMessage("Fixed.".into()),
            ],
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
}

/// Opens the expanded composer, where the model chip is.
fn expand(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let _ = view;
    click_on("phone-composer-pill", cx);
    assert!(cx.debug_bounds("phone-composer-card").is_some());
}

#[gpui::test]
fn thread_settings_lists_and_sets_model_and_mode(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    install_picker_agents(&view, cx);
    offer_models(&view, mock_models("opus", true), cx);
    phone_size(cx);
    expand(&view, cx);

    click_on("phone-model-chip", cx);
    assert!(cx.debug_bounds("phone-sheet").is_some());
    assert!(cx.debug_bounds("phone-sheet-agent-0").is_some());
    assert!(cx.debug_bounds("phone-sheet-mode-0").is_some());

    // A model tap sends the config option for the session, as the desktop's picker does.
    let client = view.read_with(cx, |view, _| view.client.clone());
    click_on("phone-sheet-model-1", cx);
    assert_eq!(
        config_values_sent(&client, "model", cx),
        vec!["sonnet".to_string()]
    );

    // A mode tap too.
    click_on("phone-sheet-mode-1", cx);
    assert_eq!(
        config_values_sent(&client, "mode", cx),
        vec!["plan".to_string()]
    );

    // Done closes.
    click_on("phone-sheet-done", cx);
    assert!(cx.debug_bounds("phone-sheet").is_none());
}

#[gpui::test]
fn the_scrim_closes_and_escape_too(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    install_picker_agents(&view, cx);
    offer_models(&view, mock_models("opus", true), cx);
    phone_size(cx);
    expand(&view, cx);

    click_on("phone-model-chip", cx);
    assert!(cx.debug_bounds("phone-sheet").is_some());
    // A tap of the dimmed scrim over the conversation, above the sheet.
    cx.simulate_click(gpui::point(px(195.), px(40.)), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-sheet").is_none());

    click_on("phone-model-chip", cx);
    assert!(cx.debug_bounds("phone-sheet").is_some());
    cx.dispatch_action(menu::Cancel);
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-sheet").is_none());
}

#[gpui::test]
fn the_add_sheet_shows_its_tiles_and_closes(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    phone_size(cx);
    click_on("phone-composer-pill", cx);

    click_on("phone-add", cx);
    assert!(cx.debug_bounds("phone-sheet").is_some());
    for tile in ["phone-sheet-add-photos", "phone-sheet-add-files"] {
        let bounds = cx
            .debug_bounds(tile)
            .unwrap_or_else(|| panic!("{tile} is shown"));
        assert_eq!(bounds.size.height, px(84.), "{tile} is 84 px high");
    }
    assert!(cx.debug_bounds("phone-sheet-add-file").is_some());
    assert!(cx.debug_bounds("phone-sheet-add-thread").is_some());

    // "File in …" closes the sheet and starts a file mention.
    click_on("phone-sheet-add-file", cx);
    assert!(cx.debug_bounds("phone-sheet").is_none());
    assert!(view.read_with(cx, |view, _| view.mention_query.is_some()));
}
