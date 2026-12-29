//! Tests of the agent's prediction of the next prompt in the empty composer
//! (`design/prompt-suggestions`): its placeholder and key, Tab, →, a click, and Esc.

use super::*;

fn composer_text(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.composer.read(cx).plain_text())
}

fn placeholder(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> (String, bool) {
    view.read_with(cx, |view, cx| {
        let composer = view.composer.read(cx);
        (
            composer.placeholder().to_string(),
            composer.placeholder_hint().is_some(),
        )
    })
}

/// A thread whose agent suggested "Run the tests", with the switch at `enabled`, and the
/// composer focused.
fn suggesting(
    enabled: bool,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_prompt_suggestions_for_test(enabled, cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Fix the login".into())], cx);
        thread.update_state_for_test(
            |state| state.prompt_suggestion = Some("Run the tests".into()),
            cx,
        );
    });
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    (view, cx)
}

/// The suggestion is the placeholder, with its key, while the composer is empty; Tab and →
/// put it in the composer, and typing brings the ordinary placeholder back.
#[gpui::test]
fn tab_and_right_take_the_suggestion(cx: &mut TestAppContext) {
    let (view, cx) = suggesting(true, cx);
    assert_eq!(placeholder(&view, cx), ("Run the tests".into(), true));

    cx.simulate_keystrokes("tab");
    assert_eq!(composer_text(&view, cx), "Run the tests");
    cx.run_until_parked();
    assert!(!placeholder(&view, cx).1);

    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("right");
    assert_eq!(composer_text(&view, cx), "Run the tests");
}

/// A click on the suggestion's words takes it too.
#[gpui::test]
fn a_click_on_the_suggestion_takes_it(cx: &mut TestAppContext) {
    let (view, cx) = suggesting(true, cx);
    let composer = cx.debug_bounds("composer").expect("the composer");
    cx.simulate_click(
        composer.origin + gpui::point(px(6.), px(14.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(composer_text(&view, cx), "Run the tests");
}

/// Esc hides the suggestion until a turn brings another, and stops no turn; Tab then takes
/// nothing.
#[gpui::test]
fn escape_dismisses_the_suggestion(cx: &mut TestAppContext) {
    let (view, cx) = suggesting(true, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(placeholder(&view, cx), (COMPOSER_PLACEHOLDER.into(), false));
    cx.simulate_keystrokes("tab");
    assert!(!composer_text(&view, cx).contains("Run the tests"));

    // The harness types the Tab nothing took.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.update_state_for_test(
            |state| state.prompt_suggestion = Some("Commit it".into()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(placeholder(&view, cx), ("Commit it".into(), true));
}

/// Off (the default), a suggestion an agent still sends isn't offered, and while the agent
/// works none is.
#[gpui::test]
fn no_suggestion_while_off_or_working(cx: &mut TestAppContext) {
    let (view, cx) = suggesting(false, cx);
    assert_eq!(placeholder(&view, cx), (COMPOSER_PLACEHOLDER.into(), false));
    cx.simulate_keystrokes("tab");
    assert!(!composer_text(&view, cx).contains("Run the tests"));

    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, cx| {
        client.set_prompt_suggestions_for_test(true, cx)
    });
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    assert_eq!(placeholder(&view, cx), (COMPOSER_PLACEHOLDER.into(), false));
}

/// The words Esc hid are offered again once a later turn ends with them: agents suggest
/// "Run the tests" after many a turn.
#[gpui::test]
fn a_later_turn_suggests_the_same_words_again(cx: &mut TestAppContext) {
    let (view, cx) = suggesting(true, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    let end_turn = |ended_at: u64, cx: &mut VisualTestContext| {
        thread.update(cx, |thread, cx| {
            thread.update_state_for_test(
                |state| {
                    state.finished_turns.push(TurnTime {
                        entries_start: 1,
                        entries_end: 1,
                        duration: Duration::from_secs(5),
                        agent: None,
                        model: None,
                        effort: None,
                        model_changes: Vec::new(),
                        outcome: TurnOutcome::Completed,
                        ended_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(ended_at)),
                        failure: None,
                    })
                },
                cx,
            )
        });
        cx.run_until_parked();
    };
    end_turn(100, cx);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(placeholder(&view, cx), (COMPOSER_PLACEHOLDER.into(), false));
    end_turn(200, cx);
    assert_eq!(placeholder(&view, cx), ("Run the tests".into(), true));
}
