//! The vocabulary in a dictation (`design/upstream-features`, topic 9 B): a term's spelling
//! heard is written its way as the words come and once they're final, and clean-up is told to
//! spell it, its answer written the same way.

use super::*;
use crate::app_settings::DictationTerm;

#[gpui::test]
fn dictation_spells_the_vocabulary_s_terms(cx: &mut TestAppContext) {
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
        settings.vocabulary = vec![DictationTerm {
            written: "Jello".into(),
            heard: vec!["hello".into()],
        }];
    });

    // The fake recognizer hears "hello" while listening, then "Hello um world.".
    tap_dictation(cx);
    run_until(&view, cx, "heard the first word", |view, cx| {
        view.composer.read(cx).text() == "Jello"
    });
    tap_dictation(cx);
    run_until(&view, cx, "finished", |view, cx| {
        view.composer.read(cx).text() == "Jello um world."
    });
    assert_eq!(phase(cx), DictationPhase::Idle);

    // Clean-up gets the words as written, is told to spell the term, and its answer is
    // written the same way.
    composer.update(cx, |composer, cx| composer.set_text("", cx));
    change_dictation_settings(cx, |settings| settings.cleanup.enabled = true);
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, String)>::new()));
    client.update(cx, |client, _| {
        let asked = asked.clone();
        client.answer_for_test(move |request| match request {
            Request::CleanUpDictation {
                text, instructions, ..
            } => {
                asked
                    .borrow_mut()
                    .push((text.clone(), instructions.clone()));
                Some(Response::CleanedUp("jello world.".into()))
            }
            _ => None,
        });
    });
    tap_dictation(cx);
    run_until(&view, cx, "listened", |_, cx| {
        DictationSession::global(cx).read(cx).phase() == &DictationPhase::Listening
    });
    tap_dictation(cx);
    run_until(&view, cx, "cleaned up", |view, cx| {
        view.composer.read(cx).text() == "Jello world."
    });
    let asked = asked.borrow();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "Jello um world.");
    assert!(
        asked[0].1.ends_with(
            "\nSpell these terms exactly like this when the transcript has a word that sounds \
             like one of them: \"Jello\"."
        ),
        "{}",
        asked[0].1
    );
}
