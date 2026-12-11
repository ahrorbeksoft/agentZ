//! Putting words dictated outside agentZ into the app that has focus.

use anyhow::{Context as _, Result};
use gpui::{AppContext as _, TaskExt as _};

/// Accessibility is only read here. Nothing calls macOS's prompt-for-permission API: the user
/// grants it in System Settings, and the next push-to-talk key press works. This is the app's own
/// permission, not the server's MacPermissions row: the event tap and typed key events live in
/// this process, and macOS trusts each process separately.
#[cfg(target_os = "macos")]
pub(crate) fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn accessibility_trusted() -> bool {
    false
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceFlagsState(
        state_id: core_graphics::event_source::CGEventSourceStateID,
    ) -> u64;
}

/// Waits out the push-to-talk chord before typing, as Dictator does; otherwise the final words
/// can arrive while Ctrl/Shift/Option/Command is still down and become a shortcut instead.
#[cfg(target_os = "macos")]
fn wait_for_modifiers() {
    use core_graphics::event_source::CGEventSourceStateID;

    const SHIFT: u64 = 0x0002_0000;
    const CONTROL: u64 = 0x0004_0000;
    const OPTION: u64 = 0x0008_0000;
    const COMMAND: u64 = 0x0010_0000;
    const MODIFIERS: u64 = SHIFT | CONTROL | OPTION | COMMAND;

    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
    loop {
        let held = unsafe {
            CGEventSourceFlagsState(CGEventSourceStateID::CombinedSessionState)
                | CGEventSourceFlagsState(CGEventSourceStateID::HIDSystemState)
        } & MODIFIERS;
        if held == 0 || std::time::Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}


#[cfg(target_os = "macos")]
#[derive(Debug, PartialEq, Eq)]
enum Stroke {
    Text(String),
    LineBreak,
}

/// Dictator's typing strokes: at most twenty UTF-16 units per Unicode key event, and a
/// shift-return for a line break so a return alone can't submit the message being typed.
#[cfg(target_os = "macos")]
fn typing_strokes(text: &str) -> Vec<Stroke> {
    let mut strokes = Vec::new();
    let mut chunk = String::new();
    let mut units = 0;
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        if char == '\r' || char == '\n' {
            if !chunk.is_empty() {
                strokes.push(Stroke::Text(std::mem::take(&mut chunk)));
                units = 0;
            }
            if char == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            strokes.push(Stroke::LineBreak);
            continue;
        }
        let length = char.len_utf16();
        if units + length > 20 && !chunk.is_empty() {
            strokes.push(Stroke::Text(std::mem::take(&mut chunk)));
            units = 0;
        }
        units += length;
        chunk.push(char);
    }
    if !chunk.is_empty() {
        strokes.push(Stroke::Text(chunk));
    }
    strokes
}

/// Types the text after the transcript is final. Unicode key events avoid touching the user's
/// clipboard, as Dictator's direct typing does; short chunks keep one event from carrying the
/// whole message.
#[cfg(target_os = "macos")]
fn type_text(text: &str) -> Result<()> {
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, EventField};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    let strokes = typing_strokes(text);

    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| anyhow::anyhow!("creating the keyboard event source"))?;
    let key = |key_code: u16, down: bool, shift: bool, string: Option<&str>| -> Result<CGEvent> {
        let event = CGEvent::new_keyboard_event(source.clone(), key_code, down)
            .map_err(|_| anyhow::anyhow!("creating a keyboard event"))?;
        if shift {
            event.set_flags(CGEventFlags::CGEventFlagShift);
        }
        if let Some(string) = string {
            event.set_string(string);
        }
        event.set_integer_value_field(
            EventField::EVENT_SOURCE_USER_DATA,
            crate::dictation::SYNTHETIC_EVENT_MARKER,
        );
        Ok(event)
    };
    let mut events = Vec::new();
    for stroke in strokes {
        match stroke {
            Stroke::Text(text) => {
                for down in [true, false] {
                    events.push(key(0, down, false, Some(&text))?);
                }
            }
            Stroke::LineBreak => {
                events.push(key(56, true, true, None)?);
                events.push(key(36, true, true, None)?);
                events.push(key(36, false, true, None)?);
                events.push(key(56, false, false, None)?);
            }
        }
    }
    wait_for_modifiers();
    for event in events {
        event.post(CGEventTapLocation::HID);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn type_text(_: &str) -> Result<()> {
    Ok(())
}

/// Runs the typing off GPUI's foreground thread. Errors are visible in the log rather than
/// silently dropped.
pub(crate) fn type_text_later(text: String, cx: &mut gpui::App) {
    cx.background_spawn(async move {
        if accessibility_trusted() {
            type_text(&text).context("typing the dictated words")
        } else {
            Err(anyhow::anyhow!("agentZ does not have Accessibility access"))
        }
    })
    .detach_and_log_err(cx);
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn typing_chunks_count_utf16_units() {
        assert_eq!(
            typing_strokes("abcdefghijklmnopqrstu"),
            vec![
                Stroke::Text("abcdefghijklmnopqrst".into()),
                Stroke::Text("u".into()),
            ]
        );
        assert_eq!(
            typing_strokes("😀😀😀😀😀😀😀😀😀😀😀"),
            vec![
                Stroke::Text("😀😀😀😀😀😀😀😀😀😀".into()),
                Stroke::Text("😀".into()),
            ]
        );
    }

    #[test]
    fn typing_turns_line_endings_into_one_line_break() {
        assert_eq!(
            typing_strokes("one\r\ntwo\nthree\rfour"),
            vec![
                Stroke::Text("one".into()),
                Stroke::LineBreak,
                Stroke::Text("two".into()),
                Stroke::LineBreak,
                Stroke::Text("three".into()),
                Stroke::LineBreak,
                Stroke::Text("four".into()),
            ]
        );
    }
}
