//! Screen Recording and Accessibility for the commands agents run (Settings › Permissions).
//!
//! macOS decides both by the process tree's responsible identity, which every terminal and
//! agent the server starts shares with the server. On the user's Mac the grant is recorded for
//! the app's bundle id (`dev.agentz.agentZ`), and a command run in a server's terminal gets
//! exactly that one, so the server's own answer is the one that matters, whichever process
//! started it. Asking is t3code's (`DesktopSnapShot.ts`): Screen Recording's request adds the
//! identity to its list, and Accessibility's check with its prompt option does the same.

use agentz_protocol::mac_permissions::{MacPermission, MacPermissions};
use anyhow::Result;

#[cfg(target_os = "macos")]
pub(crate) fn read(ask: Option<MacPermission>) -> Result<MacPermissions> {
    match ask {
        Some(MacPermission::ScreenRecording) => {
            // Returns at once; macOS shows its own prompt the first time.
            macos::request_screen_capture();
        }
        Some(MacPermission::Accessibility) => {
            macos::accessibility_trusted(true);
        }
        None => {}
    }
    Ok(MacPermissions {
        screen_recording: macos::screen_capture_allowed(),
        accessibility: macos::accessibility_trusted(false),
    })
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn read(_ask: Option<MacPermission>) -> Result<MacPermissions> {
    anyhow::bail!("macOS permissions exist only on macOS")
}

#[cfg(target_os = "macos")]
mod macos {
    use core_foundation::base::TCFType as _;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
    use core_foundation::string::{CFString, CFStringRef};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
        static kAXTrustedCheckOptionPrompt: CFStringRef;
    }

    pub(super) fn screen_capture_allowed() -> bool {
        // SAFETY: takes nothing and only reads this process's grant.
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    pub(super) fn request_screen_capture() {
        // SAFETY: takes nothing; macOS asks the user asynchronously. Whether it was granted
        // is read afterwards with the preflight check, like every other time.
        let granted = unsafe { CGRequestScreenCaptureAccess() };
        log::info!("asked macOS for Screen Recording (granted: {granted})");
    }

    /// Whether the process is trusted for Accessibility; with `prompt`, macOS adds it to the
    /// list and asks the user to allow it if it isn't.
    pub(super) fn accessibility_trusted(prompt: bool) -> bool {
        // SAFETY: the key is a constant CFString that ApplicationServices exports.
        let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
        let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::from(prompt))]);
        // SAFETY: `options` is a valid dictionary that outlives the call.
        unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Reading without asking never prompts, so it runs on any Mac.
    #[test]
    fn reads_both_without_asking() {
        read(None).expect("reading the permissions");
    }
}
