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
fn expand(cx: &mut VisualTestContext) {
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
    expand(cx);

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

/// Speed is named by what it can be, Standard or Fast.
#[gpui::test]
fn speed_is_standard_or_fast(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    let client = install_picker_agents(&view, cx);
    offer_models(&view, mock_models("opus", true), cx);
    phone_size(cx);
    expand(cx);
    click_on("phone-model-chip", cx);
    view.update(cx, |view, cx| {
        view.phone_sheet_scroll.scroll_to_bottom();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-sheet-speed-0").is_some());
    click_on("phone-sheet-speed-1", cx);
    assert!(sent(&client, cx).iter().any(|request| matches!(
        request,
        Request::SetConfigOption {
            config_id,
            value: acp::SessionConfigOptionValue::Boolean { value: true },
            ..
        } if &*config_id.0 == "fast"
    )));
}

fn open_thread_menu(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        view.open_phone_sheet(crate::agent_view::PhoneSheet::ThreadMenu, window, cx)
    });
    cx.run_until_parked();
    settle_motion(cx);
}

/// The thread's sheet reloads the agent and merges a fork back, as the desktop's header does;
/// a thread that's no fork has nothing to merge.
#[gpui::test]
fn the_thread_menu_reloads_and_merges_back(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    let mut fork = thread(6, Some("fork"));
    fork.forked_from = Some(projects::ForkPoint {
        thread: ThreadId(2),
        entries: 2,
        messages: 2,
    });
    snapshot.threads.push(fork);
    let (view, cx) = open_in(snapshot, 6, false, cx);
    finish_thread(&view, cx);
    phone_size(cx);
    let requests = record_requests(&view, cx);

    open_thread_menu(&view, cx);
    click_on("thread-menu-merge-back", cx);
    assert!(cx.debug_bounds("phone-sheet").is_none());
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::MergeBack(ThreadId(6))))
    );

    open_thread_menu(&view, cx);
    click_on("thread-menu-reload-agent", cx);
    assert!(
        requests
            .borrow()
            .iter()
            .any(|request| matches!(request, Request::Reload(_)))
    );
}

/// A chat has no folder, so its sheet offers no changes to review and starts with its own rows.
#[gpui::test]
fn a_chats_thread_menu_has_no_changes(cx: &mut TestAppContext) {
    let mut snapshot = snapshot(Some("Fix the login"));
    let mut chat = thread(6, Some("chat-session"));
    chat.project_id = ProjectId::CHATS;
    chat.workspace = Some("/tmp/chats/chat-session".into());
    snapshot.threads.push(chat);
    let (view, cx) = open_in(snapshot, 6, false, cx);
    finish_thread(&view, cx);
    phone_size(cx);
    open_thread_menu(&view, cx);
    assert!(cx.debug_bounds("thread-menu-rename").is_some());
    assert!(cx.debug_bounds("thread-menu-review-changes").is_none());
    assert!(cx.debug_bounds("thread-menu-merge-back").is_none());
}

#[gpui::test]
fn the_scrim_closes_and_escape_too(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish_thread(&view, cx);
    install_picker_agents(&view, cx);
    offer_models(&view, mock_models("opus", true), cx);
    phone_size(cx);
    expand(cx);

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
