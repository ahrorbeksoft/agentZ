//! The writing systems a language can be dictated in: the variant codes tinyasr's pinned packs
//! have for it (read from each file's header at [`crate::packs::TINYASR_COMMIT`]), named as
//! Telegram's `variantName` names them. Some are scripts (Uzbek, Serbian, Chinese, Japanese),
//! some written standards (Norwegian), some the full stop (Hindi, Marathi), some dialects
//! (Arabic). The first of each is what a dictation uses until the user picks another.

/// One way to write a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant {
    /// The pack's code for it, which tinyasr takes.
    pub code: &'static str,
    pub name: &'static str,
    /// A word or two written this way, for the menu.
    pub sample: &'static str,
}

const fn variant(code: &'static str, name: &'static str) -> Variant {
    Variant {
        code,
        name,
        sample: "",
    }
}

const fn sampled(code: &'static str, name: &'static str, sample: &'static str) -> Variant {
    Variant { code, name, sample }
}

static VARIANTS: &[(&str, &[Variant])] = &[
    (
        "uz",
        &[
            sampled("uz-Latn", "Latin", "Salom"),
            sampled("uz-Cyrl", "Cyrillic", "Салом"),
            variant("uz-Latin-Russian", "Mixed"),
        ],
    ),
    (
        "sr",
        &[
            sampled("sr", "Cyrillic", "Здраво"),
            sampled("sr_latn", "Latin", "Zdravo"),
        ],
    ),
    (
        "zh",
        &[
            sampled("zh-Hans", "Simplified", "说话"),
            sampled("zh-Hant", "Traditional", "說話"),
        ],
    ),
    (
        "ja",
        &[
            sampled("ja", "Standard", "日本語"),
            sampled("ja-Hira", "Hiragana", "にほんご"),
            sampled("ja-Kana", "Katakana", "ニホンゴ"),
        ],
    ),
    (
        "no",
        &[
            sampled("no-Bokmål", "Bokmål", "Jeg snakker"),
            sampled("no-Nynorsk", "Nynorsk", "Eg snakkar"),
        ],
    ),
    (
        "hi",
        &[
            sampled("hi", "Full stop", "नमस्ते."),
            sampled("hi-Deva", "Danda", "नमस्ते।"),
        ],
    ),
    (
        "mr",
        &[
            sampled("mr", "Full stop", "नमस्कार."),
            sampled("mr-Deva", "Danda", "नमस्कार।"),
        ],
    ),
    (
        "ar",
        &[
            variant("ar", "Standard"),
            variant("ar-EG", "Egyptian"),
            variant("ar-Levantine", "Levantine"),
            variant("ar-Gulf", "Gulf"),
            variant("ar-IQ", "Iraqi"),
            variant("ar-MA", "Moroccan"),
            variant("ar-DZ", "Algerian"),
            variant("ar-TN", "Tunisian"),
            variant("ar-LY", "Libyan"),
            variant("ar-SD", "Sudanese"),
            variant("ar-YE", "Yemeni"),
            variant("ar-MR", "Mauritanian"),
        ],
    ),
];

/// `language`'s writing systems, the default first; empty when it has one only.
pub fn variants(language: &str) -> &'static [Variant] {
    VARIANTS
        .iter()
        .find(|(base, _)| *base == language)
        .map_or(&[], |(_, variants)| *variants)
}

/// The writing system `language` is dictated in: `picked` if it's one of its own, else its
/// default.
pub fn current(language: &str, picked: Option<&str>) -> Option<Variant> {
    let variants = variants(language);
    picked
        .and_then(|picked| variants.iter().find(|variant| variant.code == picked))
        .or(variants.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::PACKS;
    use crate::text::base;

    #[test]
    fn every_variant_belongs_to_a_packs_language() {
        for (language, variants) in VARIANTS {
            assert!(PACKS.iter().any(|pack| pack.has(language)), "{language}");
            for variant in *variants {
                assert_eq!(base(variant.code), *language, "{}", variant.code);
            }
        }
    }

    #[test]
    fn the_pick_or_the_default() {
        assert_eq!(current("uz", None).map(|v| v.code), Some("uz-Latn"));
        assert_eq!(
            current("uz", Some("uz-Cyrl")).map(|v| v.code),
            Some("uz-Cyrl")
        );
        assert_eq!(
            current("uz", Some("sr_latn")).map(|v| v.code),
            Some("uz-Latn")
        );
        assert_eq!(current("en", None), None);
    }
}
