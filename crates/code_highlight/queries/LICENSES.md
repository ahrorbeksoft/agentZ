# Highlight query provenance and licenses

The `highlights.scm` and `injections.scm` files are copied unmodified, so files are colored by
the same captures as in Zed.

## Zed core languages

`bash`, `c`, `cpp`, `css`, `diff`, `go`, `javascript`, `json`, `markdown`, `python`, `rust`,
`tsx`, `typescript`, and `yaml` come from `references/zed/crates/grammars/src` in Zed commit
`9d8742092a526bc4ed23267ffca6d72cbbd701bf`. Zed's grammars crate is GPL-3.0-or-later, the same
license as this crate. `markdown-inline` and the `injections.scm` files come from Zed commit
`424843ec7fd80495be12ed3d7daaa4f4dbc4dacf`.

`html` comes from `references/zed/extensions/html/languages/html` in the same Zed commit. The
HTML extension is Apache-2.0; its license text is in `licenses/html-APACHE.txt`.

## Zed extension languages

`toml`, `sql`, and `swift` come from the current `languages/<language>/highlights.scm` files
of their Zed extension repositories:

- TOML: `https://github.com/zed-extensions/toml`, commit `8e18e5045841f0f265f9c8b89f138c7f7dd09e2e`,
  Apache-2.0 (`licenses/toml-APACHE.txt`). Its pinned grammar,
  `https://github.com/tree-sitter/tree-sitter-toml` commit
  `342d9be207c2dba869b9967124c679b5e6fd0ebe`, is MIT; the vendored generated parser in
  `../grammars/toml` has its license in `../grammars/toml/LICENSE`.
- SQL: `https://github.com/zed-extensions/sql`, commit `fdd2a42ab9c7f63c75becc80c9c47fb0b48fe5b8`,
  MIT (`licenses/sql-MIT.txt`). The Rust grammar dependency is the MIT-licensed
  `tree-sitter-sequel` crate from `https://github.com/DerekStride/tree-sitter-sql`.
- Swift: `https://github.com/zed-extensions/swift`, commit
  `302c7978f1bc3d512960531ce11000ca333d5268`, Apache-2.0 (`licenses/swift-APACHE.txt`). Its
  grammar is `https://github.com/alex-pinkus/tree-sitter-swift`, MIT.
