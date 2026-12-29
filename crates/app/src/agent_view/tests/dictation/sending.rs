//! Send and Enter while dictating: the message goes once the last words are in.

use std::sync::{Arc, Mutex};

use speech::Update;

use super::*;
use crate::dictation::models::{Recognition, Recognizer};
use crate::dictation::session::SHORTCUT_HOLD;

/// A recognizer whose final words come when the test says them, so a test acts while they're
/// surely still coming.
#[derive(Clone, Default)]
struct HeldRecognizer {
    on_update: Arc<Mutex<Option<Box<dyn Fn(Update) + Send + Sync>>>>,
}

struct HeldRecognition;

impl Recognizer for HeldRecognizer {
    fn start(
        &self,
        _: &[String],
        on_update: Box<dyn Fn(Update) + Send + Sync>,
    ) -> anyhow::Result<Box<dyn Recognition>> {
        *self.on_update.lock().expect("no test panicked with it") = Some(on_update);
        Ok(Box::new(HeldRecognition))
    }
}

impl Recognition for HeldRecognition {
    fn push(&self, _: &[f32]) {}

    fn stop(&self) {}
}

impl HeldRecognizer {
    /// The final words of the last dictation come.
    fn finish(&self, text: &str) {
        let on_update = self.on_update.lock().expect("no test panicked with it");
        on_update.as_ref().expect("it dictated")(Update::Done {
            text: text.into(),
            language: "en".into(),
        });
    }
}

/// A thread's composer holding `draft`, focused, whose dictations hear what the test says.
fn open_dictating<'a>(
    directory: &Path,
    draft: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<AgentView>, HeldRecognizer, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| client.hold_unanswered_for_test());
    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text(draft, cx));
    let focus = composer.read_with(cx, |composer, cx| composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    set_up_dictation(directory, cx);
    let recognizer = HeldRecognizer::default();
    cx.update(|_, cx| set_recognizer_for_test(Arc::new(recognizer.clone()), cx));
    (view, recognizer, cx)
}

fn listen(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| assert!(view.start_dictation(cx)));
    run_until(view, cx, "listened", is(DictationPhase::Listening));
    // The recognizer starts beside the microphone.
    cx.run_until_parked();
}

fn is(phase: DictationPhase) -> impl Fn(&AgentView, &App) -> bool {
    move |_, cx| DictationSession::global(cx).read(cx).phase() == &phase
}

/// What was sent or queued, oldest first.
fn messages(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Vec<Vec<PromptPart>> {
    let client = view.read_with(cx, |view, _| view.client.clone());
    sent(&client, cx)
        .into_iter()
        .filter_map(|request| match request {
            Request::Prompt { prompt, .. } | Request::QueueMessage { prompt, .. } => Some(prompt),
            _ => None,
        })
        .collect()
}

/// Enter while it listens stops the dictation, and the message goes with its last words once
/// they're in, as it does right after 🌐 is let go.
#[gpui::test]
fn enter_while_dictating_sends_once_the_last_words_are_in(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, recognizer, cx) = open_dictating(directory.path(), "Fix ", cx);

    listen(&view, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Finishing);
    assert!(messages(&view, cx).is_empty(), "the last words are coming");
    recognizer.finish("the login.");
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    assert_eq!(messages(&view, cx), [PromptPart::text("Fix the login.")]);
    assert_eq!(composer_text(&view, cx), "");

    // Held to talk, letting go only stops it; Enter before the words are in sends them.
    cx.simulate_modifiers_change(gpui::Modifiers::function());
    cx.executor().advance_clock(SHORTCUT_HOLD);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    cx.run_until_parked();
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Finishing);
    cx.simulate_keystrokes("enter");
    recognizer.finish("Then the docs.");
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    assert_eq!(
        messages(&view, cx),
        [
            PromptPart::text("Fix the login."),
            PromptPart::text("Then the docs.")
        ]
    );
}

/// Another agent picked for a new thread while dictating into it stops the dictation, and the
/// thread is made again once its last words are in, with them.
#[gpui::test]
fn another_agent_waits_for_the_last_words(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, recognizer, cx) = open_dictating(directory.path(), "Fix ", cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::CreateThread { .. })
                .then_some(Response::ThreadCreated(ThreadId(9)))
        })
    });
    let replaced: Rc<RefCell<Vec<ComposerDraft>>> = Rc::default();
    cx.update(|_, cx| {
        let replaced = replaced.clone();
        cx.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::Replaced { draft, .. } = event {
                replaced.borrow_mut().push(draft.clone());
            }
        })
        .detach();
    });

    listen(&view, cx);
    view.update(cx, |view, cx| {
        view.change_new_thread_agent_for_test(AgentId::new("other"), cx)
    });
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Finishing);
    assert!(replaced.borrow().is_empty(), "the last words are coming");
    recognizer.finish("the login.");
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    cx.run_until_parked();
    let drafts = replaced.borrow();
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].prompt, PromptPart::text("Fix the login."));
}

/// While dictating, the composer has Send though nothing is written yet, in place of a working
/// thread's Stop. With nothing heard it sends nothing, but what was typed goes.
#[gpui::test]
fn send_is_there_while_dictating_into_an_empty_composer(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, recognizer, cx) = open_dictating(directory.path(), "", cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| thread.set_working_for_test(true, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("stop-generation").is_some());

    listen(&view, cx);
    assert!(cx.debug_bounds("stop-generation").is_none());
    click("send-message", cx);
    assert_eq!(phase(cx), DictationPhase::Finishing, "Send was enabled");
    recognizer.finish("");
    let heard_nothing = |_: &AgentView, cx: &App| {
        matches!(
            DictationSession::global(cx).read(cx).phase(),
            DictationPhase::Error {
                code: dictation::ErrorCode::NoSpeech,
                ..
            }
        )
    };
    run_until(&view, cx, "heard nothing", heard_nothing);
    assert!(messages(&view, cx).is_empty());
    assert!(cx.debug_bounds("stop-generation").is_some());

    let composer = view.read_with(cx, |view, _| view.composer.clone());
    composer.update(cx, |composer, cx| composer.set_text("Fix the login", cx));
    listen(&view, cx);
    click("send-message", cx);
    recognizer.finish("");
    run_until(&view, cx, "heard nothing", heard_nothing);
    assert_eq!(messages(&view, cx), [PromptPart::text("Fix the login")]);
}

/// Send while dictating with clean-up on sends the words as they were cleaned up.
#[gpui::test]
fn send_while_dictating_waits_for_the_clean_up(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, recognizer, cx) = open_dictating(directory.path(), "", cx);
    change_dictation_settings(cx, |settings| settings.cleanup.enabled = true);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::CleanUpDictation { .. } => Some(Response::CleanedUp("Hello world.".into())),
            _ => None,
        })
    });

    listen(&view, cx);
    click("send-message", cx);
    recognizer.finish("Hello um world.");
    run_until(&view, cx, "sent", |view, cx| {
        is(DictationPhase::Idle)(view, cx) && view.composer.read(cx).text().is_empty()
    });
    assert_eq!(messages(&view, cx), [PromptPart::text("Hello world.")]);
}

/// Escape while the last words are still coming takes the Send back with the dictation.
#[gpui::test]
fn escape_after_send_cancels_the_dictation_and_the_message(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, recognizer, cx) = open_dictating(directory.path(), "Fix ", cx);

    listen(&view, cx);
    cx.simulate_keystrokes("enter escape");
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Idle);
    recognizer.finish("the login.");
    cx.run_until_parked();
    assert!(messages(&view, cx).is_empty());
    assert_eq!(composer_text(&view, cx), "Fix ");

    // Nor does the next dictation send its words, stopped as usual.
    listen(&view, cx);
    view.update(cx, |view, cx| view.finish_dictation(cx));
    recognizer.finish("the login.");
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    assert!(messages(&view, cx).is_empty());
    assert_eq!(composer_text(&view, cx), "Fix the login.");
}

/// Enter sends too while the key held to dictate is still down, whose modifiers make it another
/// keystroke; letting go then has nothing left to stop. Not held, the same keystroke is left to
/// what else it does.
#[gpui::test]
fn enter_sends_with_the_dictation_key_still_held(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, recognizer, cx) = open_dictating(directory.path(), "", cx);

    cx.simulate_modifiers_change(gpui::Modifiers::function());
    cx.executor().advance_clock(SHORTCUT_HOLD);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    cx.run_until_parked();
    cx.simulate_keystrokes("fn-enter");
    assert_eq!(phase(cx), DictationPhase::Finishing);
    recognizer.finish("Fix the login.");
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(messages(&view, cx), [PromptPart::text("Fix the login.")]);

    let enter = if cfg!(target_os = "macos") {
        "cmd-shift-enter"
    } else {
        "ctrl-shift-enter"
    };
    tap_dictation(cx);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    cx.run_until_parked();
    cx.simulate_keystrokes(enter);
    assert_eq!(phase(cx), DictationPhase::Listening, "nothing is held");
    cx.simulate_keystrokes("escape");

    cx.simulate_keystrokes(SHORTCUT);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    cx.run_until_parked();
    cx.simulate_keystrokes(enter);
    assert_eq!(phase(cx), DictationPhase::Finishing);
    recognizer.finish("Then the docs.");
    run_until(&view, cx, "finished", is(DictationPhase::Idle));
    release_dictation(cx);
    cx.run_until_parked();
    assert_eq!(
        messages(&view, cx),
        [
            PromptPart::text("Fix the login."),
            PromptPart::text("Then the docs.")
        ]
    );

    // Where only ⌘↵ (Ctrl-Enter) sends, Enter with the key held doesn't either.
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.use_modifier_to_send = true, cx)
        })
    });
    cx.simulate_modifiers_change(gpui::Modifiers::function());
    cx.executor().advance_clock(SHORTCUT_HOLD);
    run_until(&view, cx, "listened", is(DictationPhase::Listening));
    cx.simulate_keystrokes("fn-enter");
    assert_eq!(phase(cx), DictationPhase::Listening);
    cx.simulate_keystrokes("fn-secondary-enter");
    assert_eq!(phase(cx), DictationPhase::Finishing);
    // The microphone is the next test's.
    cx.simulate_modifiers_change(gpui::Modifiers::none());
    cx.simulate_keystrokes("escape");
    assert_eq!(phase(cx), DictationPhase::Idle);
}

/// Send before the microphone is on: the Mac's helper then ends without a word, which is a
/// dictation that heard nothing, not one that failed, so what was typed goes.
#[gpui::test]
fn send_before_the_microphone_is_on_sends_what_was_typed(cx: &mut TestAppContext) {
    let _microphone = dictation::microphone_test_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let directory = tempfile::tempdir().expect("temporary directory");
    let (view, _, cx) = open_dictating(directory.path(), "Fix the login", cx);
    let helper = directory.path().join("starting");
    std::fs::write(
        &helper,
        r#"#!/bin/sh
echo '{"event":"languages","languages":["en-US"]}'
read command
"#,
    )
    .expect("writing the fake helper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
            .expect("making it executable");
    }
    cx.update(|_, cx| dictation::set_support_for_test(Support::Available, Some(helper), cx));

    view.update(cx, |view, cx| assert!(view.start_dictation(cx)));
    cx.run_until_parked();
    assert_eq!(phase(cx), DictationPhase::Preparing);
    click("send-message", cx);
    run_until(&view, cx, "ended", |_, cx| {
        !DictationSession::global(cx).read(cx).is_active()
    });
    assert_eq!(messages(&view, cx), [PromptPart::text("Fix the login")]);
}
