//! The parts of Zed's language highlighting the renderer needs: tree-sitter grammars for the
//! common fence names, their highlight queries mapped onto the theme's syntax colors, and a
//! registry shared by every markdown entity. Grammars compile and parse on the markdown
//! parser's background thread, never while a frame is drawn.

mod highlighting;
mod languages;

use std::fmt;
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use anyhow::{Context as _, anyhow};
use collections::HashMap;
use gpui::{App, SharedString, Subscription};
use parking_lot::RwLock;
use theme::{ActiveTheme as _, SyntaxTheme};

pub(crate) use highlighting::ResolvedHighlights;
pub use rope::OffsetUtf16;
pub use sum_tree::Bias;

use highlighting::{TextHighlightCache, build_highlight_map, highlight_text};
use languages::{LANGUAGES, LanguageDefinition};

pub struct Language {
    inner: Arc<LanguageInner>,
}

impl fmt::Debug for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Language")
            .field("name", &self.inner.name)
            .finish_non_exhaustive()
    }
}

pub(crate) struct LanguageInner {
    name: LanguageName,
    ts_language: tree_sitter::Language,
    query: tree_sitter::Query,
    highlight_map: RwLock<highlighting::HighlightMap>,
    parser_pool: parking_lot::Mutex<Vec<tree_sitter::Parser>>,
    text_highlight_cache: TextHighlightCache,
    syntax_theme_version: AtomicUsize,
}

// tree-sitter's parsers and languages aren't `Send` on wasm, where its allocator isn't
// thread-safe. A build without atomics has a single thread, so nothing is ever sent.
#[cfg(all(target_family = "wasm", not(target_feature = "atomics")))]
// SAFETY: there are no other threads to send it to.
unsafe impl Send for LanguageInner {}
#[cfg(all(target_family = "wasm", not(target_feature = "atomics")))]
// SAFETY: there are no other threads to share it with.
unsafe impl Sync for LanguageInner {}

impl LanguageInner {
    fn highlight_map(&self) -> highlighting::HighlightMap {
        self.highlight_map.read().clone()
    }

    fn highlight_map_matches(&self, highlight_map: &highlighting::HighlightMap) -> bool {
        self.highlight_map.read().same(highlight_map)
    }
}

impl Language {
    fn new(
        definition: LanguageDefinition,
        theme: &Arc<SyntaxTheme>,
        syntax_theme_version: usize,
    ) -> anyhow::Result<Self> {
        let ts_language = (definition.grammar)();
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&ts_language)
            .with_context(|| format!("loading the {} grammar", definition.name))?;
        let query = tree_sitter::Query::new(&ts_language, definition.highlights)
            .with_context(|| format!("loading the {} highlight query", definition.name))?;
        let highlight_map = build_highlight_map(query.capture_names(), theme);
        Ok(Self {
            inner: Arc::new(LanguageInner {
                name: LanguageName(SharedString::from(definition.name)),
                ts_language,
                query,
                highlight_map: RwLock::new(highlight_map),
                parser_pool: parking_lot::Mutex::new(vec![parser]),
                text_highlight_cache: TextHighlightCache::default(),
                syntax_theme_version: AtomicUsize::new(syntax_theme_version),
            }),
        })
    }

    pub fn highlight_text_resolved(
        &self,
        text: &(impl AsRef<str> + ?Sized),
        range: Range<usize>,
    ) -> ResolvedHighlights {
        let text = text.as_ref();
        let highlights = highlight_text(&self.inner, text);
        if range.start == 0 && range.end >= text.len() {
            return highlights;
        }
        ResolvedHighlights {
            sources: highlights.sources,
            runs: highlights
                .runs
                .iter()
                .filter_map(|(run_range, highlight_id)| {
                    (run_range.start < range.end && run_range.end > range.start).then(|| {
                        (
                            run_range.start.max(range.start) - range.start
                                ..run_range.end.min(range.end) - range.start,
                            *highlight_id,
                        )
                    })
                })
                .collect(),
        }
    }

    pub fn default_scope(self: &Arc<Self>) -> LanguageScope {
        LanguageScope {
            language: self.clone(),
        }
    }

    fn set_syntax_theme(&self, theme: &Arc<SyntaxTheme>, version: usize) {
        if self.inner.syntax_theme_version.load(Ordering::Acquire) > version {
            return;
        }
        *self.inner.highlight_map.write() =
            build_highlight_map(self.inner.query.capture_names(), theme);
        self.inner
            .syntax_theme_version
            .store(version, Ordering::Release);
    }
}

pub struct LanguageScope {
    #[allow(dead_code)]
    language: Arc<Language>,
}

struct LanguageEntry {
    definition: LanguageDefinition,
    language: OnceLock<Result<Arc<Language>, String>>,
}

pub struct LanguageRegistry {
    entries: Vec<LanguageEntry>,
    keys: HashMap<&'static str, usize>,
    syntax_theme: RwLock<Arc<SyntaxTheme>>,
    syntax_theme_version: AtomicUsize,
}

impl LanguageRegistry {
    /// Creates a registry without compiling any grammars. Each grammar and query compiles the
    /// first time a code fence asks for it, on the markdown parser's background thread.
    pub fn new(syntax_theme: Arc<SyntaxTheme>) -> Self {
        let mut entries = Vec::with_capacity(LANGUAGES.len());
        let mut keys = HashMap::default();
        for (index, definition) in LANGUAGES.iter().copied().enumerate() {
            for key in definition.keys {
                keys.insert(*key, index);
            }
            entries.push(LanguageEntry {
                definition,
                language: OnceLock::new(),
            });
        }
        Self {
            entries,
            keys,
            syntax_theme: RwLock::new(syntax_theme),
            syntax_theme_version: AtomicUsize::new(0),
        }
    }

    /// The registry shared by the app's markdown. It follows the active theme, as Zed's
    /// registry does, so cached highlights go stale instead of being recolored wrongly.
    pub fn global(cx: &mut App) -> Arc<Self> {
        if let Some(registry) = cx.try_global::<GlobalLanguageRegistry>() {
            return registry.registry.clone();
        }
        let registry = Arc::new(Self::new(cx.theme().syntax().clone()));
        let theme_subscription = cx.observe_global::<theme::GlobalTheme>({
            let registry = registry.clone();
            move |cx| {
                registry.set_syntax_theme(cx.theme().syntax().clone());
            }
        });
        cx.set_global(GlobalLanguageRegistry {
            registry: registry.clone(),
            _theme_subscription: theme_subscription,
        });
        registry
    }

    pub fn set_syntax_theme(&self, syntax_theme: Arc<SyntaxTheme>) {
        let version = self
            .syntax_theme_version
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        *self.syntax_theme.write() = syntax_theme.clone();
        for entry in &self.entries {
            if let Some(Ok(language)) = entry.language.get() {
                language.set_syntax_theme(&syntax_theme, version);
            }
        }
    }

    pub async fn language_for_name_or_extension(
        &self,
        name: &str,
    ) -> anyhow::Result<Arc<Language>> {
        let key = name.trim().to_ascii_lowercase();
        let Some(index) = self.keys.get(key.as_str()).copied() else {
            return Err(anyhow!("language not found: {name}"));
        };
        self.load_language(index)
    }

    pub async fn language_for_name(&self, name: &str) -> anyhow::Result<Arc<Language>> {
        self.language_for_name_or_extension(name).await
    }

    pub async fn load_language_for_file_path(&self, path: &Path) -> anyhow::Result<Arc<Language>> {
        let name = path
            .extension()
            .and_then(|extension| extension.to_str())
            .or_else(|| path.file_name().and_then(|name| name.to_str()))
            .unwrap_or_default();
        self.language_for_name_or_extension(name).await
    }

    fn load_language(&self, index: usize) -> anyhow::Result<Arc<Language>> {
        let entry = &self.entries[index];
        let syntax_theme = self.syntax_theme.read().clone();
        let version = self.syntax_theme_version.load(Ordering::Acquire);
        let language = entry
            .language
            .get_or_init(|| {
                Language::new(entry.definition, &syntax_theme, version)
                    .map(Arc::new)
                    .map_err(|error| format!("{error:#}"))
            })
            .clone()
            .map_err(|error| anyhow!(error))?;
        // A theme change can race the first compile: it cannot update a language whose
        // OnceLock has not been initialized yet. Re-check after initialization instead of
        // holding a lock that would make the theme change wait for tree-sitter.
        let current_version = self.syntax_theme_version.load(Ordering::Acquire);
        if language.inner.syntax_theme_version.load(Ordering::Acquire) != current_version {
            let syntax_theme = self.syntax_theme.read().clone();
            language.set_syntax_theme(&syntax_theme, current_version);
        }
        Ok(language)
    }
}

struct GlobalLanguageRegistry {
    registry: Arc<LanguageRegistry>,
    _theme_subscription: Subscription,
}

impl gpui::Global for GlobalLanguageRegistry {}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_theme() -> Arc<SyntaxTheme> {
        Arc::new(SyntaxTheme::new(
            Vec::<(String, gpui::HighlightStyle)>::new(),
        ))
    }

    #[test]
    fn every_language_query_compiles() {
        let registry = LanguageRegistry::new(empty_theme());
        for (index, entry) in registry.entries.iter().enumerate() {
            registry.load_language(index).unwrap_or_else(|error| {
                panic!("{} failed to load: {error}", entry.definition.name)
            });
        }
    }

    #[test]
    fn unchanged_text_reuses_resolved_highlights() {
        let theme = Arc::new(SyntaxTheme::new(vec![(
            "keyword".to_string(),
            gpui::HighlightStyle::default(),
        )]));
        let registry = LanguageRegistry::new(theme);
        let rust = registry
            .entries
            .iter()
            .position(|entry| entry.definition.name == "Rust")
            .expect("Rust language");
        let language = registry.load_language(rust).expect("Rust language loads");

        let first = language.highlight_text_resolved("fn main() {}", 0..12);
        let second = language.highlight_text_resolved("fn main() {}", 0..12);
        assert!(!first.runs.is_empty());
        assert!(Arc::ptr_eq(&first.runs, &second.runs));
    }
}
