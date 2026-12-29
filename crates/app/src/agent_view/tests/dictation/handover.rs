//! A dictation goes on in the thread made in its own's place, where its words belong.

use agentz_protocol::PromptPart;

use super::sending::open_dictating;
use super::*;

/// A draft that starts and ends with a file, whose name reads differently on another machine,
/// with the cursor between them.
fn draft_around_the_cursor(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let gap = view.update(cx, |view, cx| {
        let file = || PromptPart::Path("/tmp/demo/src/main.rs".into());
        view.restore_prompt(&[file(), PromptPart::Text(" as  in ".into()), file()], cx);
        view.composer.read(cx).text().find("  in").expect("a gap") + 1
    });
    while view.read_with(cx, |view, cx| view.composer.read(cx).cursor_offset()) > gap {
        cx.simulate_keystrokes("left");
    }
}

/// Carries the draft over as for a thread on another machine, into the same view.
fn carry_over(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    let before = composer_text(view, cx);
    view.update(cx, |view, cx| {
        let draft = view.carried_draft(MachineId::Remote(1), &Default::default(), cx);
        view.set_composer_draft(draft, cx);
    });
    assert_ne!(
        composer_text(view, cx),
        before,
        "the files read differently"
    );
}

/// The words heard so far are replaced by the final ones, not added to, wherever the draft's
/// mentions put them.
#[gpui::test]
fn the_last_words_take_the_place_of_the_guess_carried_over(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, recognizer, cx) = open_dictating(directory.path(), "", cx);
    for guessed_first in [true, false] {
        draft_around_the_cursor(&view, cx);
        tap_dictation(cx);
        run_until(&view, cx, "listened", |_, cx| {
            DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
        });
        if guessed_first {
            recognizer.guess("hello");
            run_until(&view, cx, "showed its guess", |view, cx| {
                view.composer.read(cx).text().contains("as hello in")
            });
        }
        carry_over(&view, cx);
        assert_eq!(phase(cx), DictationPhase::Listening);
        tap_dictation(cx);
        recognizer.finish("Hello world.");
        run_until(&view, cx, "finished", |_, cx| {
            DictationSession::global(cx).read(cx).phase() == &DictationPhase::Idle
        });
        let text = composer_text(&view, cx);
        assert!(text.contains("as Hello world. in"), "{text}");
    }
}
