use gpui::{ForegroundExecutor, WindowAppearance};
use gpui_apple::process_info::ProcessInfoObserver;
use objc2::{msg_send, rc::Retained};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAccessibilityHighContrastAqua,
    NSAppearanceNameAccessibilityHighContrastDarkAqua,
    NSAppearanceNameAccessibilityHighContrastVibrantDark,
    NSAppearanceNameAccessibilityHighContrastVibrantLight, NSAppearanceNameAqua,
    NSAppearanceNameDarkAqua, NSAppearanceNameVibrantDark, NSAppearanceNameVibrantLight,
    NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_foundation::{NSArray, NSString};

/// System Settings › Accessibility › Display (or Motion) › Reduce motion.
pub(crate) fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

/// Calls `callback` when one of the accessibility display options changed, Reduce motion
/// among them; the notification doesn't say which.
pub(crate) fn observe_reduce_motion(
    executor: &ForegroundExecutor,
    callback: Box<dyn FnMut()>,
) -> ProcessInfoObserver {
    ProcessInfoObserver::observing(
        // Workspace notifications go to the workspace's own center, not the default one.
        NSWorkspace::sharedWorkspace().notificationCenter(),
        // SAFETY: AppKit's notification names are valid for the life of the process.
        unsafe { NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification },
        None,
        executor,
        callback,
    )
}

pub(crate) fn window_appearance_from_native(appearance: Option<&NSAppearance>) -> WindowAppearance {
    let Some(appearance) = appearance else {
        return WindowAppearance::Light;
    };
    // SAFETY: `name` is `NSAppearance`'s getter; it is read as optional because AppKit can answer nil.
    let name: Option<Retained<NSString>> = unsafe { msg_send![appearance, name] };
    let Some(name) = name else {
        return WindowAppearance::Light;
    };
    if let Some(known) = appearance_from_name(&name) {
        return known;
    }
    // A name we don't list (a custom or future appearance): AppKit says which of light and dark it resembles.
    // SAFETY: AppKit's appearance-name constants are valid for the life of the process.
    let candidates =
        unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
    appearance
        .bestMatchFromAppearancesWithNames(&candidates)
        .and_then(|best| appearance_from_name(&best))
        .unwrap_or(WindowAppearance::Light)
}

/// Increase Contrast swaps in the high-contrast names; each keeps its light or dark side.
fn appearance_from_name(name: &NSString) -> Option<WindowAppearance> {
    let is = |other: &NSString| name.isEqualToString(other);
    // SAFETY: AppKit's appearance-name constants are valid for the life of the process.
    unsafe {
        if is(NSAppearanceNameVibrantLight)
            || is(NSAppearanceNameAccessibilityHighContrastVibrantLight)
        {
            Some(WindowAppearance::VibrantLight)
        } else if is(NSAppearanceNameVibrantDark)
            || is(NSAppearanceNameAccessibilityHighContrastVibrantDark)
        {
            Some(WindowAppearance::VibrantDark)
        } else if is(NSAppearanceNameAqua) || is(NSAppearanceNameAccessibilityHighContrastAqua) {
            Some(WindowAppearance::Light)
        } else if is(NSAppearanceNameDarkAqua)
            || is(NSAppearanceNameAccessibilityHighContrastDarkAqua)
        {
            Some(WindowAppearance::Dark)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{WindowAppearance, window_appearance_from_native};
    use objc2::{AnyThread as _, DefinedClass as _, define_class, msg_send, rc::Retained};
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAccessibilityHighContrastAqua,
        NSAppearanceNameAccessibilityHighContrastDarkAqua,
        NSAppearanceNameAccessibilityHighContrastVibrantDark,
        NSAppearanceNameAccessibilityHighContrastVibrantLight, NSAppearanceNameAqua,
        NSAppearanceNameDarkAqua, NSAppearanceNameVibrantDark, NSAppearanceNameVibrantLight,
    };
    use objc2_foundation::{NSCopying as _, NSString};

    define_class!(
        // AppKit reports the high-contrast names only while Increase Contrast is on, so this stands in.
        #[unsafe(super(NSAppearance))]
        #[ivars = Option<Retained<NSString>>]
        struct Reporting;

        impl Reporting {
            #[unsafe(method_id(name))]
            fn reported_name(&self) -> Option<Retained<NSString>> {
                self.ivars().clone()
            }
        }
    );

    fn reporting(name: Option<&NSString>) -> Retained<Reporting> {
        let this = Reporting::alloc().set_ivars(name.map(|name| name.copy()));
        // SAFETY: `init` is `NSObject`'s initializer, and nothing but the overridden `name` is asked of it.
        unsafe { msg_send![super(this), init] }
    }

    #[test]
    fn high_contrast_appearances_keep_their_light_or_dark_side() {
        // SAFETY: AppKit's appearance-name constants are valid for the life of the process.
        let names = unsafe {
            [
                (
                    NSAppearanceNameAccessibilityHighContrastDarkAqua,
                    WindowAppearance::Dark,
                ),
                (
                    NSAppearanceNameAccessibilityHighContrastAqua,
                    WindowAppearance::Light,
                ),
                (
                    NSAppearanceNameAccessibilityHighContrastVibrantDark,
                    WindowAppearance::VibrantDark,
                ),
                (
                    NSAppearanceNameAccessibilityHighContrastVibrantLight,
                    WindowAppearance::VibrantLight,
                ),
                (NSAppearanceNameAqua, WindowAppearance::Light),
                (NSAppearanceNameDarkAqua, WindowAppearance::Dark),
                (NSAppearanceNameVibrantLight, WindowAppearance::VibrantLight),
                (NSAppearanceNameVibrantDark, WindowAppearance::VibrantDark),
            ]
        };
        for (name, expected) in names {
            let reported = reporting(Some(name));
            assert_eq!(
                window_appearance_from_native(Some(&reported)),
                expected,
                "{name} reported"
            );
            let native = NSAppearance::appearanceNamed(name);
            assert_eq!(
                window_appearance_from_native(native.as_deref()),
                expected,
                "appearanceNamed {name}"
            );
        }
        assert_eq!(
            window_appearance_from_native(Some(&reporting(None))),
            WindowAppearance::Light
        );
    }
}
