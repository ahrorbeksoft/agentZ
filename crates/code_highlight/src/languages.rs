//! The languages files are colored in: their tree-sitter grammars, Zed's highlight queries
//! (`queries`, whose `LICENSES.md` says where each is from) and the file names each is for, as
//! Zed's own `config.toml`s name them.

use std::path::Path;

use tree_sitter::Language as Grammar;

pub(crate) struct Definition {
    pub(crate) name: &'static str,
    /// What an injection or a Markdown fence calls it.
    keys: &'static [&'static str],
    /// A file's whole name, or its end after a dot.
    suffixes: &'static [&'static str],
    /// A program its first line runs it with.
    interpreters: &'static [&'static str],
    pub(crate) grammar: fn() -> Grammar,
    pub(crate) highlights: &'static str,
    pub(crate) injections: Option<&'static str>,
}

// TOML's grammar is vendored in `grammars/toml`: its Rust binding still uses the pre-0.25
// tree-sitter crate, while the generated parser itself is ABI-compatible with the current one.
unsafe extern "C" {
    fn tree_sitter_toml() -> *const ();
}

fn toml_grammar() -> Grammar {
    // SAFETY: it's the function the vendored grammar's generated parser gives its language by.
    unsafe { tree_sitter_language::LanguageFn::from_raw(tree_sitter_toml) }.into()
}

/// The language a file is in, by its name, or else by the program its first line names.
pub(crate) fn for_file(path: &Path, first_line: &str) -> Option<usize> {
    let name = path.file_name()?.to_str()?;
    by_name(name)
        // `README.MD`, `INDEX.HTML`.
        .or_else(|| by_name(&name.to_lowercase()))
        .or_else(|| by_interpreter(first_line))
}

/// The longest suffix wins, as in Zed: `tsconfig.json` is JSON with comments, not JSON.
fn by_name(name: &str) -> Option<usize> {
    LANGUAGES
        .iter()
        .enumerate()
        .flat_map(|(index, language)| {
            language
                .suffixes
                .iter()
                .filter(|suffix| {
                    name.strip_suffix(**suffix)
                        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
                })
                .map(move |suffix| (suffix.len(), index))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, index)| index)
}

/// `#!/usr/bin/env python3`, `#!/bin/bash -e`.
fn by_interpreter(first_line: &str) -> Option<usize> {
    let command = first_line.strip_prefix("#!")?;
    let mut words = command
        .split_whitespace()
        .map(|word| word.rsplit('/').next().unwrap_or(word));
    let mut program = words.next()?;
    if program == "env" {
        program = words.find(|word| !word.starts_with('-') && !word.contains('='))?;
    }
    let program =
        program.trim_end_matches(|character: char| character.is_ascii_digit() || character == '.');
    LANGUAGES
        .iter()
        .position(|language| language.interpreters.contains(&program))
}

/// What an injection's query or a Markdown fence names.
pub(crate) fn for_key(key: &str) -> Option<usize> {
    let key = key.trim().to_ascii_lowercase();
    LANGUAGES
        .iter()
        .position(|language| language.keys.contains(&key.as_str()))
}

macro_rules! query {
    ($file:literal) => {
        include_str!(concat!("../queries/", $file, ".scm"))
    };
}

pub(crate) const LANGUAGES: &[Definition] = &[
    Definition {
        name: "Rust",
        keys: &["rust", "rs"],
        suffixes: &["rs"],
        interpreters: &[],
        grammar: || tree_sitter_rust::LANGUAGE.into(),
        highlights: query!("rust/highlights"),
        injections: Some(query!("rust/injections")),
    },
    Definition {
        name: "TypeScript",
        keys: &["typescript", "ts", "cts", "mts"],
        suffixes: &["ts", "cts", "mts"],
        interpreters: &["deno", "ts-node", "bun", "tsx"],
        grammar: || tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        highlights: query!("typescript/highlights"),
        injections: Some(query!("typescript/injections")),
    },
    Definition {
        name: "TSX",
        keys: &["tsx"],
        suffixes: &["tsx"],
        interpreters: &[],
        grammar: || tree_sitter_typescript::LANGUAGE_TSX.into(),
        highlights: query!("tsx/highlights"),
        injections: Some(query!("tsx/injections")),
    },
    Definition {
        name: "JavaScript",
        keys: &["javascript", "js", "jsx", "mjs", "cjs"],
        suffixes: &["js", "jsx", "mjs", "cjs"],
        interpreters: &["node"],
        grammar: || tree_sitter_typescript::LANGUAGE_TSX.into(),
        highlights: query!("javascript/highlights"),
        injections: Some(query!("javascript/injections")),
    },
    Definition {
        name: "Python",
        keys: &["python", "py", "pyi", "mpy"],
        suffixes: &["py", "pyi", "mpy"],
        interpreters: &["python", "uv"],
        grammar: || tree_sitter_python::LANGUAGE.into(),
        highlights: query!("python/highlights"),
        injections: None,
    },
    Definition {
        name: "Go",
        keys: &["go", "golang"],
        suffixes: &["go"],
        interpreters: &[],
        grammar: || tree_sitter_go::LANGUAGE.into(),
        highlights: query!("go/highlights"),
        injections: None,
    },
    Definition {
        // Its grammar takes comments too, so Zed's JSONC files are here as well.
        name: "JSON",
        keys: &["json", "jsonc", "json5"],
        suffixes: &[
            "json",
            "flake.lock",
            "geojson",
            "topojson",
            "prettierrc",
            "json.dist",
            "deno.lock",
            "jsonc",
            "bun.lock",
            "luaurc",
            "swcrc",
            "babelrc",
            "eslintrc",
            "stylelintrc",
            "jshintrc",
        ],
        interpreters: &[],
        grammar: || tree_sitter_json::LANGUAGE.into(),
        highlights: query!("json/highlights"),
        injections: None,
    },
    Definition {
        name: "TOML",
        keys: &["toml"],
        suffixes: &["toml", "Cargo.lock", "Pipfile", "uv.lock", "poetry.lock"],
        interpreters: &[],
        grammar: toml_grammar,
        highlights: query!("toml/highlights"),
        injections: None,
    },
    Definition {
        name: "YAML",
        keys: &["yaml", "yml"],
        suffixes: &["yml", "yaml", "pixi.lock", "clang-format", "clangd", "bst"],
        interpreters: &[],
        grammar: || tree_sitter_yaml::LANGUAGE.into(),
        highlights: query!("yaml/highlights"),
        injections: None,
    },
    Definition {
        name: "Shell Script",
        keys: &["bash", "sh", "shell", "shell-script", "zsh"],
        suffixes: &[
            "sh",
            "bash",
            "bashrc",
            "bash_profile",
            "bash_aliases",
            "bash_login",
            "bash_logout",
            "brushrc",
            "bats",
            "envrc",
            "profile",
            "zsh",
            "zshrc",
            "zshenv",
            "zsh_profile",
            "zsh_aliases",
            "zsh_histfile",
            "zlogin",
            "zprofile",
            "PKGBUILD",
            "APKBUILD",
            "ebuild",
        ],
        interpreters: &["sh", "bash", "zsh", "dash", "ash", "bats"],
        grammar: || tree_sitter_bash::LANGUAGE.into(),
        highlights: query!("bash/highlights"),
        injections: None,
    },
    Definition {
        name: "CSS",
        keys: &["css", "postcss", "pcss"],
        suffixes: &["css", "postcss", "pcss"],
        interpreters: &[],
        grammar: || tree_sitter_css::LANGUAGE.into(),
        highlights: query!("css/highlights"),
        injections: None,
    },
    Definition {
        name: "HTML",
        keys: &["html", "htm", "shtml"],
        suffixes: &["html", "htm", "shtml"],
        interpreters: &[],
        grammar: || tree_sitter_html::LANGUAGE.into(),
        highlights: query!("html/highlights"),
        injections: Some(query!("html/injections")),
    },
    Definition {
        name: "Markdown",
        keys: &["markdown", "md", "mdx", "mdwn", "mdc"],
        suffixes: &["md", "mdx", "mdwn", "mdc", "markdown"],
        interpreters: &[],
        grammar: || tree_sitter_md::LANGUAGE.into(),
        highlights: query!("markdown/highlights"),
        injections: Some(query!("markdown/injections")),
    },
    Definition {
        name: "Markdown Inline",
        keys: &["markdown-inline"],
        suffixes: &[],
        interpreters: &[],
        grammar: || tree_sitter_md::INLINE_LANGUAGE.into(),
        highlights: query!("markdown-inline/highlights"),
        injections: None,
    },
    Definition {
        name: "Diff",
        keys: &["diff", "patch"],
        suffixes: &["diff", "patch"],
        interpreters: &[],
        grammar: || tree_sitter_diff::LANGUAGE.into(),
        highlights: query!("diff/highlights"),
        injections: None,
    },
    Definition {
        name: "SQL",
        keys: &["sql"],
        suffixes: &["sql"],
        interpreters: &[],
        grammar: || tree_sitter_sequel::LANGUAGE.into(),
        highlights: query!("sql/highlights"),
        injections: None,
    },
    Definition {
        name: "Swift",
        keys: &["swift"],
        suffixes: &["swift"],
        interpreters: &["swift"],
        grammar: || tree_sitter_swift::LANGUAGE.into(),
        highlights: query!("swift/highlights"),
        injections: None,
    },
    Definition {
        name: "C",
        keys: &["c"],
        suffixes: &["c"],
        interpreters: &[],
        grammar: || tree_sitter_c::LANGUAGE.into(),
        highlights: query!("c/highlights"),
        injections: None,
    },
    Definition {
        name: "C++",
        keys: &["c++", "cpp", "cxx", "cc", "h", "hh", "hpp", "hxx"],
        suffixes: &[
            "cc", "ccm", "hh", "cpp", "cppm", "h", "hpp", "cxx", "cxxm", "hxx", "c++", "c++m",
            "h++", "hip", "ipp", "inl", "ino", "ixx", "cu", "cuh", "C", "H",
        ],
        interpreters: &[],
        grammar: || tree_sitter_cpp::LANGUAGE.into(),
        highlights: query!("cpp/highlights"),
        injections: None,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn name(path: &str, first_line: &str) -> Option<&'static str> {
        for_file(Path::new(path), first_line).map(|index| LANGUAGES[index].name)
    }

    #[test]
    fn a_files_name_or_first_line_says_its_language() {
        assert_eq!(name("/a/main.rs", ""), Some("Rust"));
        assert_eq!(name("/a/types.d.ts", ""), Some("TypeScript"));
        assert_eq!(name("/a/Cargo.lock", ""), Some("TOML"));
        assert_eq!(name("/a/.zshrc", ""), Some("Shell Script"));
        assert_eq!(name("/a/README.MD", ""), Some("Markdown"));
        assert_eq!(name("/a/mars", ""), None);
        assert_eq!(
            name("/a/run", "#!/usr/bin/env -S python3 -u"),
            Some("Python")
        );
        assert_eq!(name("/a/run", "#!/bin/bash -e"), Some("Shell Script"));
        assert_eq!(name("/a/run", "hello"), None);
    }
}
