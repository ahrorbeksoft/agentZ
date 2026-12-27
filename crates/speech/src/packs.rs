//! The model packs dictation offers, from tinyasr's repository at [`TINYASR_COMMIT`], and the files
//! every pack uses beside its own: Silero's voice activity detector, tinylid (which language
//! is spoken) and tinypar (paragraphs). Each file's size and SHA-256 are those of its gzip at
//! that commit, measured when it was pinned. Telegram offers the same packs, named by their
//! languages, and downloads one only once its language is picked.

/// The tinyasr commit the models (and `crates/tinyasr`) come from: upstream main of December
/// 23, 2026, just before 39021c5, which has a recognition take one language only, where
/// Telegram's routes start a dictation in several and let tinyasr pick among them. The model
/// files that changed since an earlier pin (tinylid's and Kazakh, Kyrgyz's since f50c63d4) kept
/// their names and format, so those already downloaded stay in use.
pub const TINYASR_COMMIT: &str = "b73ffea21edba35461d3d651cb6f12960325fe7a";

/// One gzipped model file in tinyasr's `models/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFile {
    pub name: &'static str,
    /// The gzip's size in bytes.
    pub size: u64,
    pub sha256: &'static str,
}

impl ModelFile {
    pub fn url(&self) -> String {
        format!(
            "https://raw.githubusercontent.com/dkaraush/tinyasr/{TINYASR_COMMIT}/models/{}",
            self.name
        )
    }

    /// Its name once unzipped.
    pub fn installed_name(&self) -> &'static str {
        self.name.strip_suffix(".gz").unwrap_or(self.name)
    }
}

/// A model pack: one file that recognizes its languages.
#[derive(Debug, PartialEq, Eq)]
pub struct Pack {
    /// Its file's name without its extension, which is also how settings keep it.
    pub id: &'static str,
    /// Its languages, as Settings names it.
    pub title: &'static str,
    /// Its languages' codes, as tinylid and the keyboard's languages give them.
    pub languages: &'static [&'static str],
    pub file: ModelFile,
}

impl Pack {
    pub fn has(&self, language: &str) -> bool {
        self.languages.contains(&language)
    }
}

pub fn pack(id: &str) -> Option<&'static Pack> {
    PACKS.iter().find(|pack| pack.id == id)
}

pub const VAD: ModelFile = ModelFile {
    name: "silero_vad.onnx.gz",
    size: 1936861,
    sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
};
pub const LID: ModelFile = ModelFile {
    name: "tinylid.bin.gz",
    size: 3878012,
    sha256: "3c5a84e8ef21c8245f07a9fe1f3ea2c0bf1366b2a2db7ecc26668d491ecf8e79",
};
pub const PARAGRAPHS: ModelFile = ModelFile {
    name: "tinypar.tpar.gz",
    size: 714848,
    sha256: "e8b35212b43fd673de7fd86ced813fe44a2b126132a52b1c394d227e04917f4c",
};

pub static PACKS: [Pack; 25] = [
    Pack {
        id: "en-ru-uk",
        title: "English, Russian, Ukrainian",
        languages: &["en", "ru", "uk"],
        file: ModelFile {
            name: "en-ru-uk.tzf.gz",
            size: 33400935,
            sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
        },
    },
    Pack {
        id: "en-es-it-pt",
        title: "English, Spanish, Italian, Portuguese",
        languages: &["en", "es", "it", "pt"],
        file: ModelFile {
            name: "en-es-it-pt.tzf.gz",
            size: 32201841,
            sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
        },
    },
    Pack {
        id: "uz",
        title: "English, Uzbek",
        languages: &["en", "uz"],
        file: ModelFile {
            name: "uz.tzf.gz",
            size: 34192850,
            sha256: "525696fb30a35ca5adb5615faec55553f451b9c2aa5401b33fa15bec2ae833b6",
        },
    },
    Pack {
        id: "en-fa",
        title: "English, Persian",
        languages: &["en", "fa"],
        file: ModelFile {
            name: "en-fa.tzf.gz",
            size: 30111631,
            sha256: "026ec5da9f9eede7619f2c18e1fe2766a389dd6368f998572d2edc7cb9e36411",
        },
    },
    Pack {
        id: "en-km",
        title: "English, Khmer",
        languages: &["en", "km"],
        file: ModelFile {
            name: "en-km.tzf.gz",
            size: 30127841,
            sha256: "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590",
        },
    },
    Pack {
        id: "ar",
        title: "Arabic",
        languages: &["ar"],
        file: ModelFile {
            name: "ar.tzf.gz",
            size: 31288207,
            sha256: "5fe1ead077de58c3ad899b9ca8f25bf64797872ca8f8a380d41a8ed927e8cbb4",
        },
    },
    Pack {
        id: "id-ms",
        title: "Indonesian, Malay",
        languages: &["id", "ms"],
        file: ModelFile {
            name: "id-ms.tzf.gz",
            size: 31307751,
            sha256: "6182c427226c7ac59e92690fb86cde8414eba8ecb41af1d048bfb19d0e552756",
        },
    },
    Pack {
        id: "fr-de",
        title: "French, German",
        languages: &["fr", "de"],
        file: ModelFile {
            name: "fr-de.tzf.gz",
            size: 32274593,
            sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226",
        },
    },
    Pack {
        id: "zh",
        title: "Chinese",
        languages: &["zh"],
        file: ModelFile {
            name: "zh.tzf.gz",
            size: 37248441,
            sha256: "5c381dab6ed388ac485c957835e3fe0d67edaebf00c98163b0666dabab478eea",
        },
    },
    Pack {
        id: "tr-az",
        title: "Turkish, Azerbaijani",
        languages: &["tr", "az"],
        file: ModelFile {
            name: "tr-az.tzf.gz",
            size: 31313514,
            sha256: "84120b4649fa4d0d44888ef149d03cac9e4cdfd895d3dd17739f07cc63c85f67",
        },
    },
    Pack {
        id: "hi-mr-ur",
        title: "Hindi, Marathi, Urdu",
        languages: &["hi", "mr", "ur"],
        file: ModelFile {
            name: "hi-mr-ur.tzf.gz",
            size: 31845599,
            sha256: "5f537351717b1770462a9d5b5c073e02a8f861b7610afcf517f7b7127cff3840",
        },
    },
    Pack {
        id: "pl-cs-sk",
        title: "Polish, Czech, Slovak",
        languages: &["pl", "cs", "sk"],
        file: ModelFile {
            name: "pl-cs-sk.tzf.gz",
            size: 31813790,
            sha256: "571550b959e5214de3d8426db75cf108eda63bb532795200c32f0838fbb91849",
        },
    },
    Pack {
        id: "bg-sr-hr-bs-sl-mk",
        title: "Bulgarian, Serbian, Croatian, Bosnian, Slovenian, Macedonian",
        languages: &["bg", "sr", "hr", "bs", "sl", "mk"],
        file: ModelFile {
            name: "bg-sr-hr-bs-sl-mk.tzf.gz",
            size: 36792926,
            sha256: "633afa5ce0d5f8395bf340c40d74135e8c688e9039d7a29b2f3793ceb1fe55a9",
        },
    },
    Pack {
        id: "ko",
        title: "Korean",
        languages: &["ko"],
        file: ModelFile {
            name: "ko.tzf.gz",
            size: 37771646,
            sha256: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0",
        },
    },
    Pack {
        id: "vi",
        title: "Vietnamese",
        languages: &["vi"],
        file: ModelFile {
            name: "vi.tzf.gz",
            size: 36794081,
            sha256: "3181dd5e2382c447fb09e204b90dd43f5cf93d44dab32ee20bb2b162cee139bb",
        },
    },
    Pack {
        id: "nl-sv-no-da-is-af",
        title: "Dutch, Swedish, Norwegian, Danish, Icelandic, Afrikaans",
        languages: &["nl", "sv", "no", "da", "is", "af"],
        file: ModelFile {
            name: "nl-sv-no-da-is-af.tzf.gz",
            size: 38278216,
            sha256: "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234",
        },
    },
    Pack {
        id: "ja",
        title: "Japanese",
        languages: &["ja"],
        file: ModelFile {
            name: "ja.tzf.gz",
            size: 38764152,
            sha256: "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7",
        },
    },
    Pack {
        id: "he",
        title: "Hebrew",
        languages: &["he"],
        file: ModelFile {
            name: "he.tzf.gz",
            size: 37799563,
            sha256: "dcda824d137c690816796803af6dfccaab82beb3a1d9387e446803b12aa2d365",
        },
    },
    Pack {
        id: "kk-ky",
        title: "Kazakh, Kyrgyz",
        languages: &["kk", "ky"],
        file: ModelFile {
            name: "kk-ky.tzf.gz",
            size: 37766871,
            sha256: "8cebf29c2f128fbbeed46a93681f47303dc80d0418a723671ba56fe2c2da1f06",
        },
    },
    Pack {
        id: "th-lo",
        title: "Thai, Lao",
        languages: &["th", "lo"],
        file: ModelFile {
            name: "th-lo.tzf.gz",
            size: 36804890,
            sha256: "eb8454822468b5d6b84846cd51ad92b1714278d435cefb818f8b43de68916e5c",
        },
    },
    Pack {
        id: "my",
        title: "Burmese",
        languages: &["my"],
        file: ModelFile {
            name: "my.tzf.gz",
            size: 35838550,
            sha256: "d0deec7b8c745e5f66424c3b98e745d300b0c5f881372a040216dfcbdffda7ce",
        },
    },
    Pack {
        id: "gu-bn-pa-si-or-as",
        title: "Gujarati, Bengali, Punjabi, Sinhala, Odia, Assamese",
        languages: &["gu", "bn", "pa", "si", "or", "as"],
        file: ModelFile {
            name: "gu-bn-pa-si-or-as.tzf.gz",
            size: 38290793,
            sha256: "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d",
        },
    },
    Pack {
        id: "ta-te-kn-ml",
        title: "Tamil, Telugu, Kannada, Malayalam",
        languages: &["ta", "te", "kn", "ml"],
        file: ModelFile {
            name: "ta-te-kn-ml.tzf.gz",
            size: 38749394,
            sha256: "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853",
        },
    },
    Pack {
        id: "hu-fi-et",
        title: "Hungarian, Finnish, Estonian",
        languages: &["hu", "fi", "et"],
        file: ModelFile {
            name: "hu-fi-et.tzf.gz",
            size: 37774766,
            sha256: "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353",
        },
    },
    Pack {
        id: "ro-sq",
        title: "Romanian, Albanian",
        languages: &["ro", "sq"],
        file: ModelFile {
            name: "ro-sq.tzf.gz",
            size: 36809390,
            sha256: "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91",
        },
    },
];
