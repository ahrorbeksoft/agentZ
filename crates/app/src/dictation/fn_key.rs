//! What macOS does with 🌐 itself: System Settings › Keyboard › "Press 🌐 key to", kept as
//! `AppleFnUsageType` in `com.apple.HIToolbox`. Unless it's Do Nothing, holding 🌐 to dictate
//! in the composer also opens the emoji picker, switches the input source or starts Apple's
//! dictation. Ovoz writes the setting; agentZ only reads it, and Settings › Dictation says so
//! with a way to Keyboard settings. Read with `defaults`, as only the Mac app has it.

use anyhow::Context as _;
use gpui::{App, AppContext as _, Global};

/// Keyboard settings, where "Press 🌐 key to" is.
pub(crate) const KEYBOARD_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";

/// "Press 🌐 key to", as System Settings names its choices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FnUsage {
    DoNothing,
    ChangeInputSource,
    ShowEmoji,
    StartDictation,
    /// Never set, which macOS takes as its own default use; or a value this doesn't know.
    Default,
}

impl FnUsage {
    /// `defaults read`'s value; `None` when the key was never set.
    fn from_value(value: Option<i64>) -> Self {
        match value {
            Some(0) => Self::DoNothing,
            Some(1) => Self::ChangeInputSource,
            Some(2) => Self::ShowEmoji,
            Some(3) => Self::StartDictation,
            _ => Self::Default,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::DoNothing => "Do Nothing",
            Self::ChangeInputSource => "Change Input Source",
            Self::ShowEmoji => "Show Emoji & Symbols",
            Self::StartDictation => "Start Dictation",
            Self::Default => "macOS's default",
        }
    }
}

/// The setting as last read, `None` until it has been or when it couldn't be.
#[derive(Default)]
struct FnUsageState {
    usage: Option<FnUsage>,
    /// Keyboard settings was opened from Settings › Dictation, so coming back reads it again.
    recheck: bool,
}

impl Global for FnUsageState {}

pub(crate) fn usage(cx: &App) -> Option<FnUsage> {
    cx.try_global::<FnUsageState>()
        .and_then(|state| state.usage)
}

#[cfg(test)]
pub(crate) fn set_usage_for_test(usage: Option<FnUsage>, cx: &mut App) {
    cx.default_global::<FnUsageState>().usage = usage;
    cx.refresh_windows();
}

/// Opens Keyboard settings, and reads the setting again once agentZ is back in front.
pub(crate) fn open_keyboard_settings(cx: &mut App) {
    cx.default_global::<FnUsageState>().recheck = true;
    cx.open_url(KEYBOARD_SETTINGS_URL);
}

/// agentZ's window came to the front: back from Keyboard settings, read what was picked.
pub(crate) fn window_activated(cx: &mut App) {
    let state = cx.default_global::<FnUsageState>();
    if std::mem::take(&mut state.recheck) {
        read_again(cx);
    }
}

/// Reads the setting in the background, as Settings › Dictation opens.
pub(crate) fn read_again(cx: &mut App) {
    // Tests set it, and never read the Mac's own.
    if cfg!(test) {
        return;
    }
    let runtime = reqwest_client::runtime().handle().clone();
    let read = cx.background_spawn(async move {
        runtime
            .spawn(read_defaults())
            .await
            .context("reading the 🌐 key's setting ended")?
    });
    cx.spawn(async move |cx| match read.await {
        Ok(usage) => cx.update(|cx| {
            cx.default_global::<FnUsageState>().usage = Some(usage);
            cx.refresh_windows();
        }),
        Err(error) => log::info!("{error:#}"),
    })
    .detach();
}

async fn read_defaults() -> anyhow::Result<FnUsage> {
    let output = child_process::output(tokio::process::Command::new("/usr/bin/defaults").args([
        "read",
        "com.apple.HIToolbox",
        "AppleFnUsageType",
    ]))
    .await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        return Ok(FnUsage::from_value(stdout.trim().parse().ok()));
    }
    // Never set: older macOS says "does not exist", newer "Could not find key".
    if stderr.contains("does not exist") || stderr.contains("Could not find") {
        return Ok(FnUsage::from_value(None));
    }
    anyhow::bail!("defaults read AppleFnUsageType failed: {}", stderr.trim())
}

#[cfg(test)]
mod tests {
    use super::FnUsage;

    #[test]
    fn values_are_system_settings_choices() {
        assert_eq!(FnUsage::from_value(Some(0)), FnUsage::DoNothing);
        assert_eq!(FnUsage::from_value(Some(2)), FnUsage::ShowEmoji);
        assert_eq!(FnUsage::from_value(Some(3)), FnUsage::StartDictation);
        assert_eq!(FnUsage::from_value(None), FnUsage::Default);
        assert_eq!(FnUsage::from_value(Some(9)), FnUsage::Default);
    }
}
