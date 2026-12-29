//! The keyboard's way through dialogs and Settings, and what never leaves it without a place:
//! questions that open by themselves, a press beside what's typed, and focus that was lost.

use agentz_protocol::Request;
use agentz_protocol::thread::ConnectionStatus;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point};
use projects::ThreadId;

use super::full_place::tests::{click, is_shown, open_five, press, view};
use super::modal_tests::init_places;
use super::*;
use crate::agent_view::AgentViewEvent;
use crate::confirm_dialog::ConfirmRequest;
use crate::form_fields::press_focused;
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;
use crate::user_account_modal::UserAccountModalMode;

fn open_shell(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    init_places(cx);
    cx.update(|cx| {
        crate::settings_page::init(cx);
        crate::confirm_dialog::init(cx);
        crate::ui_prompt::init_for_test(cx);
        crate::new_thread_modal::init(cx);
        crate::user_account_modal::init(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    shell.update_in(cx, |shell, window, cx| shell.focus_main(window, cx));
    cx.run_until_parked();
    (shell, cx)
}

fn local(cx: &mut VisualTestContext) -> Entity<ServerClient> {
    cx.update(|_, cx| Machines::local(cx))
}

fn press_beside(cx: &mut VisualTestContext) {
    cx.simulate_click(point(px(20.), px(300.)), Modifiers::none());
    cx.run_until_parked();
}

/// A question that comes up while the user types elsewhere isn't answered by their Enter, only
/// by its button, and shows over the dialog that was open, which it gives back.
#[gpui::test]
fn enter_does_not_answer_a_question_that_opened_by_itself(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    let client = local(cx);
    let restarts = |cx: &mut VisualTestContext| {
        client.read_with(cx, |client, _| {
            client.sent_for_test().contains(&Request::Shutdown)
        })
    };
    shell.update_in(cx, |shell, window, cx| {
        shell.open_new_thread_modal(window, cx);
        let client = client.clone();
        let request =
            ConfirmRequest::restart_after_failed_handoff("It runs.", "No", move |_, cx| {
                client.read(cx).restart_server(cx)
            });
        shell.open_confirm_dialog(request, window, cx);
    });
    cx.run_until_parked();
    assert!(is_shown("confirm-dialog", cx));
    cx.simulate_keystrokes("enter");
    assert!(is_shown("confirm-dialog", cx) && !restarts(cx));

    click("confirm-dialog-cancel", cx);
    assert!(!restarts(cx));
    shell.update_in(cx, |shell, window, cx| {
        assert_eq!(shell.overlay_kind(), Some(OverlayKind::NewThread));
        let modal = shell.shown_modal(cx).expect("New Thread is back");
        assert!(modal.focus_handle.is_focused(window));
    });
}

/// A question the user asked for: Enter is its main answer, the arrows go to the others, and
/// Enter there gives those.
#[gpui::test]
fn enter_presses_the_answer_the_arrows_reach(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    let agreed = Rc::new(Cell::new(0));
    let ask = |cx: &mut VisualTestContext| {
        let agreed = agreed.clone();
        shell.update_in(cx, |shell, window, cx| {
            let request =
                ConfirmRequest::account_logout("Mock", move |_, _| agreed.set(agreed.get() + 1));
            shell.open_confirm_dialog(request, window, cx);
        });
        cx.run_until_parked();
    };
    for (keys, expected) in [("left", 0), ("tab", 0), ("left right", 1)] {
        ask(cx);
        cx.simulate_keystrokes(keys);
        press_focused(cx);
        assert!(!is_shown("confirm-dialog", cx), "{keys}");
        assert_eq!(agreed.get(), expected, "{keys}");
    }
}

/// A stray press beside a dialog leaves what's typed in it; with nothing typed it closes, as a
/// picker does under it too.
#[gpui::test]
fn a_press_beside_a_dialog_keeps_what_is_typed(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    let sign_in = |cx: &mut VisualTestContext| {
        shell.update_in(cx, |shell, window, cx| {
            shell.open_user_account_modal(UserAccountModalMode::SignIn, window, cx)
        });
        cx.run_until_parked();
    };
    sign_in(cx);
    press_beside(cx);
    assert!(!is_shown("user-account-modal", cx));

    sign_in(cx);
    cx.simulate_input("sam");
    press_beside(cx);
    assert!(is_shown("user-account-modal", cx));
    // It still has the keys.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_shown("user-account-modal", cx));

    shell.update_in(cx, |shell, window, cx| {
        shell.open_new_thread_modal(window, cx)
    });
    cx.run_until_parked();
    let (picker, window) = (
        cx.debug_bounds("modal-container").expect("the picker"),
        cx.update(|window, _| window.viewport_size()),
    );
    cx.simulate_click(
        point(picker.center().x, window.height - px(10.)),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(shell.read_with(cx, |shell, _| shell.overlay_kind()), None);
}

/// After a question from a menu, or once the sidebar hides with its search focused, the keys
/// still reach the app.
#[gpui::test]
fn lost_focus_comes_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    let hears_keys = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("secondary-p");
        cx.run_until_parked();
        let is_open = shell.read_with(cx, |shell, _| {
            shell.overlay_kind() == Some(OverlayKind::GoTo)
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        is_open
    };
    // The prompt gives the focus back to a menu that's gone.
    let gone = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| window.focus(&gone, cx));
    let answer = cx.update(|window, cx| {
        window.prompt(
            gpui::PromptLevel::Warning,
            "Delete?",
            None,
            &["Delete", "Cancel"],
            cx,
        )
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    drop(answer);
    assert!(hears_keys(cx));

    click("sidebar-search", cx);
    press(crate::ToggleSidebar, cx);
    assert!(hears_keys(cx));
}

/// Settings by the keyboard: the arrows in its search go through the pages, Enter goes into
/// the page, Tab reaches its controls, which Space presses, and Escape clears the search
/// before it closes.
#[gpui::test]
fn settings_are_reached_with_the_keyboard(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    press(OpenSettings, cx);
    let page = shell.read_with(cx, |shell, _| {
        shell.settings_page.as_ref().expect("Settings").0.clone()
    });
    let title = |cx: &mut VisualTestContext| {
        page.read_with(cx, |page, cx| page.shown_page_title(cx).to_string())
    };
    let first = title(cx);
    cx.simulate_keystrokes("down down");
    assert_ne!(title(cx), first);
    cx.simulate_keystrokes("up up up");
    assert_eq!(title(cx), first, "it stops at the first");

    let search_has_keys = |cx: &mut VisualTestContext| {
        page.update_in(cx, |page, window, cx| {
            page.search_focus_handle(cx).is_focused(window)
        })
    };
    cx.simulate_keystrokes("enter");
    assert!(!search_has_keys(cx));
    // Round the whole page, past what was in view, and back to the search.
    let mut stops = 0;
    while !search_has_keys(cx) {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        stops += 1;
        assert!(stops < 200, "Tab never comes round");
    }
    assert!(stops > 3, "{stops}");

    cx.simulate_input("skill");
    cx.run_until_parked();
    assert_eq!(title(cx), "Skills");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(is_shown("settings-sheet", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_shown("settings-sheet", cx));
}

/// Browse Files over what has the thread's place puts the keys in the files' search.
#[gpui::test]
fn browse_files_keeps_the_keys_from_changes(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    press(crate::ToggleDiff, cx);
    press(crate::BrowseFiles, cx);
    assert!(is_shown("file-explorer", cx));
    let view = view(&shell, cx);
    view.update_in(cx, |view, window, cx| {
        assert!(!view.focus_handle(cx).is_focused(window));
    });
}

/// A thread's login shows in the shell's modal layer while its thread is on screen. A press
/// beside it leaves a login the user is in the browser for, and it ends with its thread.
#[gpui::test]
fn a_login_stays_with_its_thread(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    let client = local(cx);
    let key = shell.read_with(cx, |shell, _| shell.active_thread.expect("a thread"));
    let thread = cx.update(|_, cx| AgentThread::shared(&client, key.thread, cx));
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.status = ConnectionStatus::AuthRequired, cx)
    });
    let agent = view(&shell, cx);
    let dialog = cx.update(|_, cx| cx.new(|cx| LoginDialog::new(thread.clone(), None, None, cx)));
    agent.update(cx, |_, cx| {
        cx.emit(AgentViewEvent::OpenLogin(dialog.clone()))
    });
    cx.run_until_parked();
    assert!(is_shown("login-dialog", cx));
    press_beside(cx);
    assert!(!is_shown("login-dialog", cx), "nothing is under way");

    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.authenticating = Some("login".into()), cx)
    });
    agent.update(cx, |_, cx| cx.emit(AgentViewEvent::OpenLogin(dialog)));
    cx.run_until_parked();
    press_beside(cx);
    assert!(is_shown("login-dialog", cx), "the browser is part of it");

    let cancelled = |cx: &mut VisualTestContext| {
        client.read_with(cx, |client, _| {
            client
                .sent_for_test()
                .iter()
                .any(|request| matches!(request, Request::CancelAuthentication { .. }))
        })
    };
    let other = ThreadKey {
        thread: ThreadId(6),
        ..key
    };
    shell.update_in(cx, |shell, window, cx| shell.open_thread(other, window, cx));
    cx.run_until_parked();
    assert!(!is_shown("login-dialog", cx) && !cancelled(cx));
    shell.update_in(cx, |shell, window, cx| shell.open_thread(key, window, cx));
    cx.run_until_parked();
    assert!(is_shown("login-dialog", cx));
    shell.update_in(cx, |shell, window, cx| {
        let login = shell.shown_modal(cx).expect("the login");
        assert!(login.focus_handle.is_focused(window), "it has the keys");
    });

    client
        .read_with(cx, |client, _| client.projects().clone())
        .update(cx, |store, cx| store.delete_thread(key.thread, cx));
    cx.run_until_parked();
    assert!(!is_shown("login-dialog", cx) && cancelled(cx));
}

/// Two questions that open by themselves are asked one after the other.
#[gpui::test]
fn a_question_waits_for_the_one_before_it(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    let agreed = Rc::new(Cell::new(0));
    shell.update_in(cx, |shell, window, cx| {
        for answer in [1, 10] {
            let agreed = agreed.clone();
            let request =
                ConfirmRequest::restart_after_failed_handoff("It runs.", "No", move |_, _| {
                    agreed.set(agreed.get() + answer)
                });
            shell.ask_in_turn(request, window, cx);
        }
    });
    cx.run_until_parked();
    click("confirm-dialog-confirm", cx);
    assert_eq!(agreed.get(), 1);
    assert!(is_shown("confirm-dialog", cx));
    click("confirm-dialog-confirm", cx);
    assert_eq!(agreed.get(), 11);
    assert!(!is_shown("confirm-dialog", cx));
}

/// New Thread says why it couldn't make one.
#[gpui::test]
fn a_thread_that_cant_be_made_says_why(cx: &mut TestAppContext) {
    let (shell, cx) = open_five(cx);
    cx.update(|_, cx| crate::ui_prompt::init_for_test(cx));
    let project = shell.read_with(cx, |shell, _| shell.active_project.expect("a project"));
    // The test's client doesn't answer, so the request fails at once.
    cx.update(|_, cx| super::draft_tests::install_mock_agent(cx));
    shell.update_in(cx, |shell, window, cx| {
        shell.start_draft(project, window, cx)
    });
    cx.run_until_parked();
    assert!(is_shown("prompt", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!is_shown("prompt", cx));
}
