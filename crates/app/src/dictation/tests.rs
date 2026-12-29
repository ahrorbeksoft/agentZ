use std::time::Duration;

use futures::StreamExt as _;

use super::helper::{HelperEvent, decode_audio, listen_arguments, run_helper};
use super::insertion::{self, DraftChanged, Edit, Placement};
use super::{ErrorCode, InputDeviceInfo, PermissionStatus};

/// Makes `edit` in `text`, as the composer's input does.
fn apply(text: &str, edit: &Edit) -> String {
    format!(
        "{}{}{}",
        &text[..edit.range.start],
        edit.text,
        &text[edit.range.end..]
    )
}

/// Shows each transcript in turn, as the composer does, and returns the text after each.
fn dictate(text: &str, selection: std::ops::Range<usize>, transcripts: &[&str]) -> Vec<String> {
    let mut placement = Placement::new(text, selection);
    let mut text = text.to_string();
    let mut shown = Vec::new();
    for transcript in transcripts {
        if let Some(edit) = placement
            .show(&text, transcript, "en-US")
            .expect("no edits")
        {
            text = apply(&text, &edit);
            placement.applied(&text, edit.range.start, &edit);
        }
        shown.push(text.clone());
    }
    shown
}

#[test]
fn parses_the_helpers_events() {
    assert_eq!(
        HelperEvent::parse(
            r#"{"event":"available","devices":[{"uid":"built-in","name":"MacBook Pro Microphone"}],"automatic_microphone":"built-in","microphone":"not-determined"}"#
        )
        .ok(),
        Some(HelperEvent::Available {
            devices: vec![InputDeviceInfo {
                uid: "built-in".into(),
                name: "MacBook Pro Microphone".into(),
            }],
            automatic_microphone: Some("built-in".into()),
            microphone: PermissionStatus::NotDetermined,
        })
    );
    assert_eq!(
        HelperEvent::parse(r#"{"event":"languages","languages":["ru-RU","en-US"]}"#).ok(),
        Some(HelperEvent::Languages {
            languages: vec!["ru-RU".into(), "en-US".into()],
        })
    );
    assert_eq!(
        HelperEvent::parse(r#"{"event":"recording"}"#).ok(),
        Some(HelperEvent::Recording)
    );
    assert_eq!(
        HelperEvent::parse(r#"{"event":"level","level":0.25}"#).ok(),
        Some(HelperEvent::Level { level: 0.25 })
    );
    assert_eq!(
        HelperEvent::parse(r#"{"event":"stopped"}"#).ok(),
        Some(HelperEvent::Stopped)
    );
    assert_eq!(
        HelperEvent::parse(r#"{"code":"microphone-blocked","event":"error","message":"Off."}"#)
            .ok(),
        Some(HelperEvent::Error {
            code: ErrorCode::MicrophoneBlocked,
            message: "Off.".into(),
        })
    );
    // A code this build doesn't know is still an error.
    assert_eq!(
        HelperEvent::parse(r#"{"event":"error","code":"brand-new","message":"?"}"#).ok(),
        Some(HelperEvent::Error {
            code: ErrorCode::Failed,
            message: "?".into(),
        })
    );
    assert!(HelperEvent::parse("not json").is_err());
    assert!(HelperEvent::parse(r#"{"event":"unknown"}"#).is_err());
    assert_eq!(insertion::transcript("Hello.", " how "), "Hello. how");
    assert_eq!(insertion::transcript("", "how"), "how");
    assert_eq!(insertion::transcript("Say (", "hello"), "Say (hello");
    assert_eq!(insertion::transcript("Hello", ","), "Hello,");
}

#[test]
fn reads_the_helpers_audio() {
    // 0.5 and -1.0 as 32-bit little-endian floats.
    let samples = "AAAAPwAAgL8=";
    assert_eq!(decode_audio(samples).ok(), Some(vec![0.5, -1.0]));
    assert!(decode_audio("not base64!").is_err());
}

#[test]
fn asks_the_helper_to_listen() {
    assert_eq!(
        listen_arguments(Some("built-in")),
        ["listen", "--microphone", "built-in"]
    );
    assert_eq!(listen_arguments(None), ["listen"]);
}

#[test]
fn partial_words_are_replaced_by_the_final_ones_at_the_cursor() {
    // The cursor after "Fix ", before "please".
    assert_eq!(
        dictate(
            "Fix please",
            4..4,
            &["the", "the bug", "the bug in", "The bug in the parser."]
        ),
        [
            "Fix the please",
            "Fix the bug please",
            "Fix the bug in please",
            "Fix The bug in the parser. please",
        ]
    );
}

#[test]
fn marks_the_guess_still_changing() {
    let mut placement = Placement::new("Fix ", 4..4);
    let shown = placement
        .show_parts("Fix ", "Now do", "check", "en-US")
        .expect("the draft is unchanged");
    let edit = shown.edit.expect("the words go in");
    assert_eq!(edit.text, "Now do check");
    // After the settled words and their space, in the replacement.
    assert_eq!(shown.volatile, Some(7..12));

    // The same words need no edit, but the guess is still the range to dim; once final, none is.
    let mut text = apply("Fix ", &edit);
    placement.applied(&text, edit.range.start, &edit);
    let shown = placement
        .show_parts(&text, "Now do", "check", "en-US")
        .expect("the draft is unchanged");
    assert_eq!(shown.edit, None);
    assert_eq!(shown.volatile, Some(7..12));
    let shown = placement
        .show_parts(&text, "Now do check.", "", "en-US")
        .expect("the draft is unchanged");
    assert_eq!(shown.volatile, None);
    let edit = shown.edit.expect("the final words go in");
    text = apply(&text, &edit);
    assert_eq!(text, "Fix Now do check.");
}

#[test]
fn the_guesses_range_follows_spacing_selections_and_language() {
    // After a word the leading space is outside the guess; before one the trailing space is.
    let mut placement = Placement::new("Fix", 3..3);
    let shown = placement
        .show_parts("Fix", "", "hello", "en-US")
        .expect("the draft is unchanged");
    assert_eq!(
        (shown.edit.expect("an edit").text, shown.volatile),
        (" hello".to_string(), Some(1..6))
    );
    let mut placement = Placement::new("world", 0..0);
    let shown = placement
        .show_parts("world", "", "Hello", "en-US")
        .expect("the draft is unchanged");
    assert_eq!(
        (shown.edit.expect("an edit").text, shown.volatile),
        ("Hello ".to_string(), Some(0..5))
    );

    // A selection keeps the spaces around it, so the guess starts with the replacement.
    let mut placement = Placement::new("Fix the bug now", 4..11);
    let shown = placement
        .show_parts("Fix the bug now", "it", "now", "en-US")
        .expect("the draft is unchanged");
    assert_eq!(
        (shown.edit.expect("an edit").text, shown.volatile),
        ("it now".to_string(), Some(3..6))
    );

    // Punctuation joins as Dictator joins it, and a spaceless language adds no outer space.
    let mut placement = Placement::new("", 0..0);
    let shown = placement
        .show_parts("", "Say (", "hello", "en-US")
        .expect("the draft is unchanged");
    assert_eq!(
        (shown.edit.expect("an edit").text, shown.volatile),
        ("Say (hello".to_string(), Some(5..10))
    );
    let mut placement = Placement::new("今日", 6..6);
    let shown = placement
        .show_parts("今日", "", "は", "ja-JP")
        .expect("the draft is unchanged");
    assert_eq!(
        (shown.edit.expect("an edit").text, shown.volatile),
        ("は".to_string(), Some(0..3))
    );
}

#[test]
fn spaces_the_words_from_the_text_around_them() {
    // At the end of a word: a space before.
    assert_eq!(dictate("Hello", 5..5, &["world"]), ["Hello world"]);
    // Before a word: a space after.
    assert_eq!(dictate("world", 0..0, &["Hello"]), ["Hello world"]);
    // Inside a word, or in an empty message: none.
    assert_eq!(dictate("abcd", 2..2, &["x"]), ["abxcd"]);
    assert_eq!(dictate("", 0..0, &["Hi"]), ["Hi"]);
    // After a mark that ends a word, but not one that begins or belongs to it.
    for (before, joined) in [
        ("100%", "100% of"),
        ("5€", "5€ of"),
        ("20°", "20° of"),
        ("so…", "so… of"),
        ("“done”", "“done” of"),
        ("nice 👍", "nice 👍 of"),
        ("love ❤\u{fe0f}", "love ❤\u{fe0f} of"),
        ("echo 5 $", "echo 5 $of"),
        ("€", "€of"),
        ("%", "%of"),
    ] {
        assert_eq!(
            dictate(before, before.len()..before.len(), &["of"]),
            [joined]
        );
    }
    assert_eq!(dictate("100%", 4..4, &[", yes"]), ["100%, yes"]);
    // Japanese has no spaces between words.
    let mut placement = Placement::new("今日", 6..6);
    let edit = placement.show("今日", "は", "ja-JP").ok().flatten();
    assert_eq!(edit.map(|edit| edit.text), Some("は".to_string()));
}

#[test]
fn replaces_the_selection_and_puts_it_back_when_no_words_come() {
    assert_eq!(
        dictate("Fix the bug now", 4..11, &["it", "", "the issue"]),
        ["Fix it now", "Fix the bug now", "Fix the issue now"]
    );
    let mut placement = Placement::new("Fix the bug now", 4..11);
    let mut text = "Fix the bug now".to_string();
    let edit = placement
        .show(&text, "it", "en")
        .ok()
        .flatten()
        .expect("edit");
    text = apply(&text, &edit);
    placement.applied(&text, edit.range.start, &edit);
    let edit = placement.restore(&text).ok().flatten().expect("edit");
    assert_eq!(apply(&text, &edit), "Fix the bug now");
}

#[test]
fn follows_typing_elsewhere_and_stops_at_an_edit_of_its_words() {
    let mut placement = Placement::new("Hi ", 3..3);
    let mut text = "Hi ".to_string();
    let edit = placement
        .show(&text, "there", "en")
        .ok()
        .flatten()
        .expect("edit");
    text = apply(&text, &edit);
    placement.applied(&text, edit.range.start, &edit);
    assert_eq!(text, "Hi there");

    // Typed before the words: they move along.
    text = format!("Oh! {text}");
    let edit = placement
        .show(&text, "there you", "en")
        .ok()
        .flatten()
        .expect("edit");
    text = apply(&text, &edit);
    placement.applied(&text, edit.range.start, &edit);
    assert_eq!(text, "Oh! Hi there you");

    // Typed after them: they stay.
    text.push_str(" — ok");
    let edit = placement
        .show(&text, "there you are", "en")
        .ok()
        .flatten()
        .expect("edit");
    text = apply(&text, &edit);
    placement.applied(&text, edit.range.start, &edit);
    assert_eq!(text, "Oh! Hi there you are — ok");

    // Edited inside them: the dictation stops there.
    let edited = text.replace("you are", "we are");
    assert_eq!(
        placement.show(&edited, "there you are now", "en"),
        Err(DraftChanged)
    );
}

/// Clean-up finds the words where typing before them moved them, and gives up once they were
/// edited.
#[test]
fn clean_up_finds_the_words_until_they_are_edited() {
    let mut placement = Placement::new("Hi ", 3..3);
    let edit = placement
        .show("Hi ", "um there", "en")
        .ok()
        .flatten()
        .expect("edit");
    let text = apply("Hi ", &edit);
    placement.applied(&text, edit.range.start, &edit);
    assert_eq!(placement.words(&text), Ok(3..11));
    let typed_before = format!("Oh! {text}");
    assert_eq!(placement.words(&typed_before), Ok(7..15));
    let edited = typed_before.replace("um", "uh");
    assert_eq!(placement.words(&edited), Err(DraftChanged));
}

/// A shell script that speaks the helper's protocol, as the real one does on a Mac with a
/// microphone, which a test can't have.
fn fake_helper(directory: &std::path::Path) -> std::path::PathBuf {
    let path = directory.join("agentz-dictation");
    let script = r#"#!/bin/sh
echo '{"event":"languages","languages":["en-US"]}'
echo '{"event":"recording"}'
echo '{"event":"level","level":0.5}'
echo 'garbage'
read command
if [ "$command" = "stop" ]; then
  echo '{"event":"audio","samples":"AAAAPwAAgL8="}'
  echo '{"event":"stopped"}'
fi
"#;
    std::fs::write(&path, script).expect("writing the fake helper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("making it executable");
    }
    path
}

#[allow(clippy::disallowed_methods, reason = "a timer outside GPUI's executor")]
fn sleep(duration: Duration) -> impl Future<Output = ()> + Send {
    async move {
        smol::Timer::after(duration).await;
    }
}

#[test]
fn runs_a_dictation_with_a_helper() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let helper = fake_helper(directory.path());
    let (sender, mut events) = futures::channel::mpsc::unbounded();
    let (mut input, pump) =
        run_helper(&helper, &listen_arguments(None), sender, sleep).expect("starting the helper");
    let pumping = smol::spawn(pump);
    smol::block_on(async {
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push(events.next().await.expect("an event"));
        }
        assert_eq!(
            seen,
            [
                HelperEvent::Languages {
                    languages: vec!["en-US".into()],
                },
                HelperEvent::Recording,
                HelperEvent::Level { level: 0.5 },
            ]
        );
        input.send("stop").expect("its input").await;
        assert!(input.send("stop").is_none(), "the input is closed");
        let mut rest = Vec::new();
        while let Some(event) = events.next().await {
            rest.push(event);
        }
        assert_eq!(
            rest,
            [
                HelperEvent::Audio {
                    samples: "AAAAPwAAgL8=".into(),
                },
                HelperEvent::Stopped,
            ]
        );
        pumping.await;
    });
}

#[test]
fn a_helper_that_stops_without_a_word_is_an_error() {
    let (sender, mut events) = futures::channel::mpsc::unbounded();
    let (_input, pump) = run_helper(
        std::path::Path::new("/bin/sh"),
        &[
            "-c".into(),
            "echo '{\"event\":\"recording\"}'; exit 6".into(),
        ],
        sender,
        sleep,
    )
    .expect("starting it");
    smol::block_on(async {
        pump.await;
        let mut seen = Vec::new();
        while let Some(event) = events.next().await {
            seen.push(event);
        }
        assert!(matches!(
            seen.as_slice(),
            [
                HelperEvent::Recording { .. },
                HelperEvent::Error {
                    code: ErrorCode::StartFailed,
                    ..
                }
            ]
        ));
    });
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_microphone_is_resampled_to_16_khz_across_blocks() {
    use super::microphone::Resampler;

    // 48 kHz takes every third sample, wherever the blocks split.
    let ramp: Vec<f32> = (0..96).map(|sample| sample as f32).collect();
    let mut resampler = Resampler::new(48_000.);
    let mut output = resampler.push(&ramp[..50]);
    output.extend(resampler.push(&ramp[50..]));
    let expected: Vec<f32> = (0..32).map(|sample| (sample * 3) as f32 - 1.).collect();
    assert_eq!(output[1..], expected[1..]);
    assert_eq!(output.len(), 32);

    // 44.1 kHz interpolates between samples, at 16,000 of them a second.
    let mut resampler = Resampler::new(44_100.);
    let second = vec![0.5; 44_100];
    let total: usize = second
        .chunks(441)
        .map(|block| resampler.push(block).len())
        .sum();
    // 44,100 / 16,000 isn't exact in binary, so the last sample may fall either side.
    assert!((15_999..=16_001).contains(&total), "{total}");
    assert!(resampler.push(&[]).is_empty());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_microphones_level_fills_with_speech() {
    use super::microphone::level;

    assert_eq!(level(&[]), 0.);
    assert_eq!(level(&[0.; 160]), 0.);
    assert_eq!(level(&[1.; 160]), 1.);
    let quiet = level(&[0.01; 160]);
    assert!((quiet - 0.16).abs() < 0.001, "{quiet}");
}
