//! A file's code in the theme's colors, as Zed gives them (`code_highlight`), worked out off
//! the main thread. The web app has no grammars, so its files stay in one color.

use std::ops::Range;
use std::path::PathBuf;
#[cfg(not(target_family = "wasm"))]
use std::sync::Arc;

use gpui::{App, HighlightStyle};
#[cfg(not(target_family = "wasm"))]
use theme::SyntaxTheme;
#[cfg(not(target_family = "wasm"))]
use ui::ActiveTheme as _;

use super::text::FileText;

/// A file's colored parts, and the styles the theme gives them.
#[cfg(not(target_family = "wasm"))]
pub(super) struct Colors {
    highlights: code_highlight::Highlights,
    styles: Option<(Arc<SyntaxTheme>, code_highlight::Styles)>,
}

#[cfg(not(target_family = "wasm"))]
impl Colors {
    /// Takes long for a big file.
    pub(super) fn of(path: PathBuf, text: FileText) -> Self {
        let highlights = code_highlight::Language::for_file(&path, text.line(0))
            .map(|language| code_highlight::highlight(text.text(), language))
            .unwrap_or_default();
        Self {
            highlights,
            styles: None,
        }
    }

    /// Takes the theme's styles, again once it changes.
    pub(super) fn follow_theme(&mut self, cx: &App) {
        let theme = cx.theme().syntax();
        if self
            .styles
            .as_ref()
            .is_none_or(|(followed, _)| !Arc::ptr_eq(followed, theme))
        {
            self.styles = Some((theme.clone(), self.highlights.styles(theme)));
        }
    }

    /// The colors of a part of the text, counted from its start.
    pub(super) fn in_range(&self, range: Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        match &self.styles {
            Some((_, styles)) => self.highlights.in_range(range, styles).collect(),
            None => Vec::new(),
        }
    }
}

#[cfg(target_family = "wasm")]
pub(super) struct Colors;

#[cfg(target_family = "wasm")]
impl Colors {
    pub(super) fn of(_: PathBuf, _: FileText) -> Self {
        Self
    }

    pub(super) fn follow_theme(&mut self, _: &App) {}

    pub(super) fn in_range(&self, _: Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        Vec::new()
    }
}
