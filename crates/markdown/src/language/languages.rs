//! The grammars and highlight queries available to fenced code blocks. Query files live in
//! `crates/markdown/queries`; their provenance and licences are in its `LICENSES.md`.

#[derive(Clone, Copy)]
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(super) struct LanguageDefinition {
    pub(super) name: &'static str,
    pub(super) keys: &'static [&'static str],
    pub(super) grammar: fn() -> tree_sitter::Language,
    pub(super) highlights: &'static str,
}

#[cfg(not(target_family = "wasm"))]
fn bash_language() -> tree_sitter::Language {
    tree_sitter_bash::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn c_language() -> tree_sitter::Language {
    tree_sitter_c::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn cpp_language() -> tree_sitter::Language {
    tree_sitter_cpp::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn css_language() -> tree_sitter::Language {
    tree_sitter_css::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn diff_language() -> tree_sitter::Language {
    tree_sitter_diff::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn go_language() -> tree_sitter::Language {
    tree_sitter_go::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn html_language() -> tree_sitter::Language {
    tree_sitter_html::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn json_language() -> tree_sitter::Language {
    tree_sitter_json::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn markdown_language() -> tree_sitter::Language {
    tree_sitter_md::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn python_language() -> tree_sitter::Language {
    tree_sitter_python::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn rust_language() -> tree_sitter::Language {
    tree_sitter_rust::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn sql_language() -> tree_sitter::Language {
    tree_sitter_sequel::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn swift_language() -> tree_sitter::Language {
    tree_sitter_swift::LANGUAGE.into()
}

#[cfg(not(target_family = "wasm"))]
fn tsx_language() -> tree_sitter::Language {
    tree_sitter_typescript::LANGUAGE_TSX.into()
}

#[cfg(not(target_family = "wasm"))]
fn typescript_language() -> tree_sitter::Language {
    tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
}

#[cfg(not(target_family = "wasm"))]
fn yaml_language() -> tree_sitter::Language {
    tree_sitter_yaml::LANGUAGE.into()
}

// TOML's grammar is vendored in `grammars/toml`: its Rust binding still uses the pre-0.25
// tree-sitter crate, while the generated parser itself is ABI-compatible with the current one.
#[cfg(not(target_family = "wasm"))]
unsafe extern "C" {
    fn tree_sitter_toml() -> *const ();
}

#[cfg(not(target_family = "wasm"))]
fn toml_language() -> tree_sitter::Language {
    let language_fn = unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_toml) };
    language_fn.into()
}

// The grammars are C, which wasm32-unknown-unknown has no libc for, so the web app's code
// blocks go unhighlighted for now.
#[cfg(target_family = "wasm")]
pub(super) const LANGUAGES: &[LanguageDefinition] = &[];

#[cfg(not(target_family = "wasm"))]
pub(super) const LANGUAGES: &[LanguageDefinition] = &[
    LanguageDefinition {
        name: "Rust",
        keys: &["rust", "rs"],
        grammar: rust_language,
        highlights: include_str!("../../queries/rust/highlights.scm"),
    },
    LanguageDefinition {
        name: "TypeScript",
        keys: &["typescript", "ts", "cts", "mts"],
        grammar: typescript_language,
        highlights: include_str!("../../queries/typescript/highlights.scm"),
    },
    LanguageDefinition {
        name: "TSX",
        keys: &["tsx"],
        grammar: tsx_language,
        highlights: include_str!("../../queries/tsx/highlights.scm"),
    },
    LanguageDefinition {
        name: "JavaScript",
        keys: &["javascript", "js", "jsx", "mjs", "cjs"],
        grammar: tsx_language,
        highlights: include_str!("../../queries/javascript/highlights.scm"),
    },
    LanguageDefinition {
        name: "Python",
        keys: &["python", "py", "pyi", "mpy"],
        grammar: python_language,
        highlights: include_str!("../../queries/python/highlights.scm"),
    },
    LanguageDefinition {
        name: "Go",
        keys: &["go", "golang"],
        grammar: go_language,
        highlights: include_str!("../../queries/go/highlights.scm"),
    },
    LanguageDefinition {
        name: "JSON",
        keys: &["json"],
        grammar: json_language,
        highlights: include_str!("../../queries/json/highlights.scm"),
    },
    LanguageDefinition {
        name: "TOML",
        keys: &["toml"],
        grammar: toml_language,
        highlights: include_str!("../../queries/toml/highlights.scm"),
    },
    LanguageDefinition {
        name: "YAML",
        keys: &["yaml", "yml"],
        grammar: yaml_language,
        highlights: include_str!("../../queries/yaml/highlights.scm"),
    },
    LanguageDefinition {
        name: "Shell Script",
        keys: &["bash", "sh", "shell", "shell-script", "zsh"],
        grammar: bash_language,
        highlights: include_str!("../../queries/bash/highlights.scm"),
    },
    LanguageDefinition {
        name: "CSS",
        keys: &["css", "postcss", "pcss"],
        grammar: css_language,
        highlights: include_str!("../../queries/css/highlights.scm"),
    },
    LanguageDefinition {
        name: "HTML",
        keys: &["html", "htm", "shtml"],
        grammar: html_language,
        highlights: include_str!("../../queries/html/highlights.scm"),
    },
    LanguageDefinition {
        name: "Markdown",
        keys: &["markdown", "md", "mdx", "mdwn", "mdc"],
        grammar: markdown_language,
        highlights: include_str!("../../queries/markdown/highlights.scm"),
    },
    LanguageDefinition {
        name: "Diff",
        keys: &["diff", "patch"],
        grammar: diff_language,
        highlights: include_str!("../../queries/diff/highlights.scm"),
    },
    LanguageDefinition {
        name: "SQL",
        keys: &["sql"],
        grammar: sql_language,
        highlights: include_str!("../../queries/sql/highlights.scm"),
    },
    LanguageDefinition {
        name: "Swift",
        keys: &["swift"],
        grammar: swift_language,
        highlights: include_str!("../../queries/swift/highlights.scm"),
    },
    LanguageDefinition {
        name: "C",
        keys: &["c"],
        grammar: c_language,
        highlights: include_str!("../../queries/c/highlights.scm"),
    },
    LanguageDefinition {
        name: "C++",
        keys: &[
            "c++", "cpp", "cxx", "cc", "ccm", "cppm", "cxxm", "h", "hh", "hpp", "hxx", "h++", "inl",
        ],
        grammar: cpp_language,
        highlights: include_str!("../../queries/cpp/highlights.scm"),
    },
];
