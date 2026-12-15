//! The languages tinyasr's packs have, by their English names, as Settings › Languages lists
//! them (Telegram's `SpeechSettingsActivity` lists them by name too).

use crate::packs::{PACKS, Pack};

static NAMES: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("ar", "Arabic"),
    ("as", "Assamese"),
    ("az", "Azerbaijani"),
    ("bg", "Bulgarian"),
    ("bn", "Bengali"),
    ("bs", "Bosnian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("de", "German"),
    ("en", "English"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("fa", "Persian"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("gu", "Gujarati"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("is", "Icelandic"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("kk", "Kazakh"),
    ("km", "Khmer"),
    ("kn", "Kannada"),
    ("ko", "Korean"),
    ("ky", "Kyrgyz"),
    ("lo", "Lao"),
    ("mk", "Macedonian"),
    ("ml", "Malayalam"),
    ("mr", "Marathi"),
    ("ms", "Malay"),
    ("my", "Burmese"),
    ("nl", "Dutch"),
    ("no", "Norwegian"),
    ("or", "Odia"),
    ("pa", "Punjabi"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sq", "Albanian"),
    ("sr", "Serbian"),
    ("sv", "Swedish"),
    ("ta", "Tamil"),
    ("te", "Telugu"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("uz", "Uzbek"),
    ("vi", "Vietnamese"),
    ("zh", "Chinese"),
];

/// `code`'s English name, or the code itself for one this table lacks.
pub fn name(code: &str) -> &str {
    NAMES
        .iter()
        .find(|(known, _)| *known == code)
        .map_or(code, |(_, name)| name)
}

/// Every language a pack has, once each, by name.
pub fn all() -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = Vec::new();
    for pack in &PACKS {
        for language in pack.languages {
            if !codes.contains(language) {
                codes.push(language);
            }
        }
    }
    codes.sort_by_key(|code| name(code));
    codes
}

/// The pack a language is downloaded with when no pack it's in is needed already: the first
/// with it.
pub fn first_pack(code: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|pack| pack.has(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_packs_language_has_a_name() {
        for code in all() {
            assert_ne!(name(code), code, "{code} has no name");
        }
        assert_eq!(all().first(), Some(&"af"));
        assert_eq!(name("uz"), "Uzbek");
    }
}
