//! The language a terminal's programs are told, when the server was started without one: with
//! none they take text for ASCII, and measure an accented letter or an emoji wrongly.

use std::path::Path;

/// The variable to set and the UTF-8 locale to set it to, unless the environment `is_set` reads
/// names one already. A Mac's `.app` is started without one. So is a server in a container or
/// started by systemd or SSH, where only a locale that `is_installed` will do: with a missing
/// one, programs fall back to ASCII all the same, and Perl says so at every start.
pub(super) fn missing(
    is_set: impl Fn(&str) -> bool,
    is_installed: impl Fn(&Path) -> bool,
) -> Option<(&'static str, &'static str)> {
    if ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(is_set) {
        return None;
    }
    if cfg!(target_os = "macos") {
        return Some(("LANG", "en_US.UTF-8"));
    }
    if cfg!(windows) {
        return None;
    }
    // The letters alone, so messages stay in the language they were in.
    [("C.utf8", "C.UTF-8"), ("en_US.utf8", "en_US.UTF-8")]
        .into_iter()
        .find(|(folder, _)| is_installed(&Path::new("/usr/lib/locale").join(folder)))
        .map(|(_, locale)| ("LC_CTYPE", locale))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_locale_is_set_only_when_theres_none_and_its_installed() {
        let nothing_set = |_: &str| false;
        let installed = |folder: &'static str| move |path: &Path| path.ends_with(folder);
        assert_eq!(
            missing(nothing_set, installed("C.utf8")),
            Some(("LC_CTYPE", "C.UTF-8"))
        );
        assert_eq!(
            missing(nothing_set, installed("en_US.utf8")),
            Some(("LC_CTYPE", "en_US.UTF-8"))
        );
        assert_eq!(missing(nothing_set, |_: &Path| false), None);
        for variable in ["LC_ALL", "LC_CTYPE", "LANG"] {
            let is_set = |name: &str| name == variable;
            assert_eq!(missing(is_set, |_: &Path| true), None, "{variable}");
        }
    }
}
