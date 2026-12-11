//! Putting words dictated outside agentZ into the app that has focus.

use anyhow::{Context as _, Result};
use gpui::{AppContext as _, TaskExt as _};

/// Accessibility is only read here. Nothing calls macOS's prompt-for-permission API: the user
/// grants it in System Settings, and the next push-to-talk key press works.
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

/// Types the text after the transcript is final. Unicode key events avoid touching the user's
/// clipboard, as Dictator's direct typing does; short chunks keep one event from carrying the
/// whole message.
#[cfg(target_os = "macos")]
fn type_text(text: &str) -> Result<()> {
    use core_graphics::event::{CGEvent, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| anyhow::anyhow!("creating the keyboard event source"))?;
    for chunk in text.chars().collect::<Vec<_>>().chunks(20) {
        let chunk: String = chunk.iter().collect();
        let key_down = CGEvent::new_keyboard_event(source.clone(), 0, true)
            .map_err(|_| anyhow::anyhow!("creating a keyboard event"))?;
        key_down.set_string(&chunk);
        key_down.post(CGEventTapLocation::Session);
        let key_up = CGEvent::new_keyboard_event(source.clone(), 0, false)
            .map_err(|_| anyhow::anyhow!("creating a keyboard event"))?;
        key_up.post(CGEventTapLocation::Session);
        std::thread::sleep(std::time::Duration::from_millis(4));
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
