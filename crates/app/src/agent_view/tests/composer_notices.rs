//! Tests of the notices over the composer (`design/consistency`, topic 4): sections of its
//! card that come and go around the message being typed, and the card in its place.

use agentz_protocol::thread::SessionNotice;
use gpui::ListOffset;

use crate::server_client::MachineStatus;

use super::*;

const WARNING: acp::NoticeSeverity = acp::NoticeSeverity::Warning;

fn notice(id: u64, title: &str) -> SessionNotice {
    SessionNotice {
        id,
        severity: WARNING,
        title: title.into(),
        description: Some("This account's plan doesn't include it.".into()),
    }
}

/// The conversation of a finished thread, `turns` messages and replies long.
fn finish(view: &Entity<AgentView>, turns: usize, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(
            (0..turns)
                .flat_map(|turn| {
                    [
                        Entry::UserMessage(format!("Question {turn}")),
                        Entry::AgentMessage(format!("Answer {turn}")),
                    ]
                })
                .collect(),
            cx,
        );
        thread.set_status_for_test(ConnectionStatus::Ready, cx);
    });
    cx.run_until_parked();
}

fn show_notices(view: &Entity<AgentView>, notices: Vec<SessionNotice>, cx: &mut VisualTestContext) {
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(|state| state.notices = notices, cx)
    });
    cx.run_until_parked();
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"))
}

fn typed(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string())
}

/// Notices come over the composer and go while the user types: the message keeps its text,
/// its focus and its place, and the conversation makes room by the notices' own height.
#[gpui::test]
fn notices_come_and_go_around_the_message_being_typed(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    finish(&view, 40, cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Hal");
    let message = bounds("composer", cx);
    let card = bounds("composer-card", cx);
    let conversation = bounds("agent-conversation", cx);
    let last_row = view.read_with(cx, |view, _| view.rows.len() - 1);
    let last_row: &'static str = format!("conversation-row-{last_row}").leak();
    let end = bounds(last_row, cx);

    show_notices(
        &view,
        vec![notice(3, "Fast mode is off"), notice(4, "Slow today")],
        cx,
    );
    cx.simulate_input("lo");
    assert_eq!(typed(&view, cx), "Hallo");
    assert_eq!(bounds("composer", cx), message, "the message stays put");
    let grown = bounds("composer-card", cx);
    let stack = bounds("composer-notices", cx);
    assert_eq!(grown.bottom(), card.bottom());
    assert_eq!(grown.size.height, card.size.height + stack.size.height);
    // Edge to edge inside the card's outline, on top of the message.
    assert_eq!(stack.left(), card.left() + px(1.));
    assert_eq!(stack.right(), card.right() - px(1.));
    assert_eq!(stack.top(), grown.top() + px(1.));
    assert!(bounds("session-notice-3", cx).bottom() <= bounds("session-notice-4", cx).top());
    // The conversation gives up what they take, no more, and still ends at its end.
    assert_eq!(
        bounds("agent-conversation", cx).size.height,
        conversation.size.height - stack.size.height
    );
    assert_eq!(
        bounds(last_row, cx).bottom(),
        end.bottom() - stack.size.height
    );

    // Closing one with the mouse leaves the focus in the message.
    click("dismiss-session-notice-3", cx);
    show_notices(&view, Vec::new(), cx);
    cx.simulate_input(" there");
    assert_eq!(typed(&view, cx), "Hallo there");
    assert_eq!(bounds("composer-card", cx), card);
    assert_eq!(bounds(last_row, cx), end);
}

/// Reading further up, what's read doesn't move as a notice comes.
#[gpui::test]
fn a_notice_leaves_what_is_read_in_place(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    finish(&view, 40, cx);
    view.update(cx, |view, cx| {
        view.list_state.scroll_to(ListOffset {
            item_ix: 20,
            offset_in_item: px(4.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    let read = bounds("conversation-row-22", cx);
    show_notices(&view, vec![notice(3, "Fast mode is off")], cx);
    assert_eq!(bounds("conversation-row-22", cx), read);
    show_notices(&view, Vec::new(), cx);
    assert_eq!(bounds("conversation-row-22", cx), read);
}

/// The buttons are on the title's line while they fit there, and under the title once they
/// don't, where × stays at its end.
#[gpui::test]
fn a_notices_buttons_go_under_a_title_they_dont_fit_beside(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    finish(&view, 1, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| {
                state.status = ConnectionStatus::AuthRequired;
                state.auth_methods = ["login", "key", "gateway"]
                    .into_iter()
                    .map(|id| {
                        acp::AuthMethod::Agent(acp::AuthMethodAgent::new(
                            id,
                            format!("With a {id}"),
                        ))
                    })
                    .collect();
            },
            cx,
        )
    });
    cx.simulate_resize(gpui::size(px(1200.), px(800.)));
    cx.run_until_parked();
    let wide = bounds("login-notice", cx);
    let button = bounds("login-notice-method-login", cx);
    assert!(wide.size.height < px(50.), "on one line: {wide:?}");
    assert!(wide.right() - button.right() < px(16.), "at its end");

    cx.simulate_resize(gpui::size(px(420.), px(800.)));
    cx.run_until_parked();
    let narrow = bounds("login-notice", cx);
    assert!(
        narrow.size.height > wide.size.height + button.size.height,
        "{narrow:?} and {wide:?}"
    );
    for selector in ["login-notice-method-login", "login-notice-method-key"] {
        let button = bounds(selector, cx);
        assert!(button.right() <= narrow.right(), "{selector}: {button:?}");
    }

    // An error's title can be longer than the card; its × is still at the first line's end.
    view.update(cx, |view, cx| {
        view.continue_error = Some("Couldn't switch to Codex, ".repeat(12).into());
        cx.notify();
    });
    cx.run_until_parked();
    let error = bounds("composer-error", cx);
    let close = bounds("dismiss-error", cx);
    assert!(error.size.height > px(80.), "four lines or more: {error:?}");
    assert!(
        close.bottom() < error.top() + px(40.),
        "{close:?} in {error:?}"
    );
    assert!(error.right() - close.right() < px(16.));
}

/// However many there are, the message under them stays in view: they scroll.
#[gpui::test]
fn many_notices_scroll_over_the_message(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    finish(&view, 3, cx);
    let notices = (0..12)
        .map(|id| notice(id, "MCP server unavailable"))
        .collect();
    show_notices(&view, notices, cx);
    cx.simulate_resize(gpui::size(px(700.), px(420.)));
    cx.run_until_parked();
    assert_eq!(bounds("composer-notices", cx).size.height, px(210.));
    let canvas = bounds("thread-canvas", cx);
    let card = bounds("composer-card", cx);
    assert!(card.bottom() <= canvas.bottom(), "{card:?} in {canvas:?}");
    assert!(card.top() >= canvas.top(), "{card:?} in {canvas:?}");
}

/// What takes the composer's place is where the composer was, as wide and as far from the
/// bottom, and has the notices on top as the composer has them.
#[gpui::test]
fn what_takes_the_composers_place_is_where_it_was(cx: &mut TestAppContext) {
    let (view, cx) = open(1, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    for size in [
        gpui::size(px(1200.), px(800.)),
        gpui::size(px(390.), px(844.)),
    ] {
        cx.simulate_window_resize(cx.window_handle(), size);
        view.update(cx, |view, cx| view.set_archived(false, cx));
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        finish(&view, 3, cx);
        show_notices(&view, vec![notice(3, "Fast mode is off")], cx);
        let is_phone = view.read_with(cx, |view, _| view.is_phone());
        let composer = bounds(
            if is_phone {
                "phone-composer-card"
            } else {
                "composer-card"
            },
            cx,
        );
        assert!(cx.debug_bounds("composer-place").is_none());
        let is_in_its_place = |bar: &'static str, cx: &mut VisualTestContext| {
            assert!(cx.debug_bounds("composer").is_none());
            let place = bounds("composer-place", cx);
            assert_eq!(place.left(), composer.left(), "{bar}");
            assert_eq!(place.right(), composer.right(), "{bar}");
            assert_eq!(place.bottom(), composer.bottom(), "{bar}");
            let notice = bounds("session-notice-3", cx);
            let bar = bounds(bar, cx);
            assert!(place.top() < notice.top() && notice.bottom() <= bar.top());
            assert!(bar.bottom() < place.bottom());
        };

        // An archived thread's stands over the message box, which stays.
        view.update(cx, |view, cx| view.set_archived(true, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("composer-place").is_none());
        assert!(bounds("archived-notice", cx).bottom() <= bounds("composer", cx).top());
        let unarchived = Rc::new(std::cell::Cell::new(false));
        let subscription = cx.update(|_, cx| {
            let unarchived = unarchived.clone();
            cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
                if matches!(event, AgentViewEvent::Unarchive) {
                    unarchived.set(true);
                }
            })
        });
        click("archived-notice-unarchive", cx);
        assert!(unarchived.get());
        drop(subscription);

        view.update(cx, |view, cx| view.set_archived(false, cx));
        client.update(cx, |client, cx| {
            client.set_status_for_test(MachineStatus::Reconnecting("Connection refused".into()), cx)
        });
        cx.run_until_parked();
        is_in_its_place("offline-bar", cx);
    }
}

/// A phone's thread opens to read: its message box has no focus, which would bring up the
/// keyboard, until it's tapped, and scrolling the conversation takes the focus from it again.
#[gpui::test]
fn a_phones_thread_opens_and_scrolls_without_the_keyboard(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(844.)));
    finish(&view, 3, cx);
    let opens_typing = |cx: &mut VisualTestContext| {
        let composer = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
        view.read_with(cx, |view, cx| view.focus_handle(cx)) == composer
    };
    let is_typing = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.composer.focus_handle(cx).is_focused(window)
        })
    };
    assert!(!opens_typing(cx));

    click("phone-composer-pill", cx);
    assert!(is_typing(cx));
    assert!(opens_typing(cx), "left for a moment, it's typed in again");
    let scroll = |source, cx: &mut VisualTestContext| {
        let position = bounds("agent-conversation", cx).center();
        cx.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(12.))),
            touch_phase: gpui::TouchPhase::Started,
            source,
            modifiers: gpui::Modifiers::none(),
        });
        cx.run_until_parked();
    };
    scroll(gpui::ScrollSource::Pointer, cx);
    assert!(is_typing(cx), "a wheel leaves it");
    scroll(gpui::ScrollSource::Touch, cx);
    assert!(!is_typing(cx));

    // A tap on what was said does too, though its text takes the focus first, to select it.
    click("phone-composer-pill", cx);
    assert!(cx.debug_bounds("phone-composer-pill").is_none());
    let markdown = view.read_with(cx, |view, _| view.focus_handle.clone());
    view.update_in(cx, |view, window, cx| {
        window.focus(&markdown, cx);
        view.put_phone_keyboard_away(window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("phone-composer-pill").is_some());

    // Turned on its side, wide enough for the desktop's page, it still hears the app's keys.
    view.update(cx, |view, cx| {
        view.set_in_mobile_shell(false);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!is_typing(cx), "nor does the keyboard come up");
    assert!(cx.update(|window, _| !window.context_stack().is_empty()));
}

/// On a phone a notice opens the composer's card, as the pill has no room for it. Once the
/// message there is tapped, it keeps its focus when the notice goes.
#[gpui::test]
fn a_notice_that_goes_leaves_a_phones_message_open(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    cx.simulate_window_resize(cx.window_handle(), gpui::size(px(390.), px(844.)));
    finish(&view, 3, cx);
    assert!(cx.debug_bounds("phone-composer-pill").is_some());
    show_notices(&view, vec![notice(3, "Fast mode is off")], cx);
    assert!(cx.debug_bounds("phone-composer-pill").is_none());
    let card = bounds("phone-composer-card", cx);
    let section = bounds("session-notice-3", cx);
    assert!(card.contains(&section.center()));

    // Left alone, the composer is the pill again.
    show_notices(&view, Vec::new(), cx);
    assert!(cx.debug_bounds("phone-composer-pill").is_some());

    show_notices(&view, vec![notice(3, "Fast mode is off")], cx);
    click_on("composer", cx);
    show_notices(&view, Vec::new(), cx);
    assert!(cx.debug_bounds("phone-composer-card").is_some());
    cx.simulate_input("Go on");
    assert_eq!(typed(&view, cx), "Go on");
}
