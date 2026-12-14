//! Minimal language types retained for Zed's markdown renderer without tree-sitter syntax
//! highlighting: code blocks render as plain monospace text, avoiding C grammar compilation and
//! shrinking both native and WebAssembly builds.

use std::fmt;
use std::num::NonZeroU32;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use anyhow::anyhow;
use gpui::SharedString;

pub use rope::OffsetUtf16;
pub use sum_tree::Bias;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HighlightId(NonZeroU32);

impl From<HighlightId> for usize {
    fn from(id: HighlightId) -> Self {
        id.0.get() as usize - 1
    }
}

#[derive(Clone, Debug, Default)]
pub struct HighlightSources;

#[derive(Clone, Debug, Default)]
pub struct ResolvedHighlights {
    pub sources: HighlightSources,
    pub runs: Arc<[(Range<usize>, HighlightId)]>,
}

impl ResolvedHighlights {
    pub fn is_current(&self) -> bool {
        true
    }
}

#[derive(Debug)]
pub struct Language;

impl Language {
    pub fn highlight_text_resolved(
        &self,
        _text: &(impl AsRef<str> + ?Sized),
        _range: Range<usize>,
    ) -> ResolvedHighlights {
        ResolvedHighlights::default()
    }

    pub fn default_scope(self: &Arc<Self>) -> LanguageScope {
        LanguageScope
    }
}

pub struct LanguageScope;

#[derive(Default)]
pub struct LanguageRegistry;

impl LanguageRegistry {
    pub async fn language_for_name_or_extension(
        &self,
        name: &str,
    ) -> anyhow::Result<Arc<Language>> {
        Err(anyhow!("syntax highlighting is disabled: {name}"))
    }

    pub async fn language_for_name(&self, name: &str) -> anyhow::Result<Arc<Language>> {
        self.language_for_name_or_extension(name).await
    }

    pub async fn load_language_for_file_path(&self, path: &Path) -> anyhow::Result<Arc<Language>> {
        Err(anyhow!(
            "syntax highlighting is disabled: {}",
            path.display()
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LanguageName(pub SharedString);

impl AsRef<str> for LanguageName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LanguageName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CharKind {
    Whitespace,
    Punctuation,
    Word,
}

/// Classifies characters for double-click word selection.
pub struct CharClassifier;

impl CharClassifier {
    pub fn new(_scope: Option<LanguageScope>) -> Self {
        Self
    }

    pub fn kind(&self, character: char) -> CharKind {
        if character.is_alphanumeric() || character == '_' {
            CharKind::Word
        } else if character.is_whitespace() {
            CharKind::Whitespace
        } else {
            CharKind::Punctuation
        }
    }
}
