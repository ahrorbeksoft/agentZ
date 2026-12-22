//! Colors for a whole file's code, as Zed gives them: tree-sitter parses it, Zed's queries name
//! its parts, and the theme's syntax styles color each part by its name. What a file holds in
//! another language (a page's script, a Markdown file's code) is parsed in that one.
//!
//! Highlighting takes long for a big file, so it's for a background thread. The result knows
//! only the parts' names; [`Highlights::styles`] puts a theme's styles to them, quickly, so a
//! theme change parses nothing again.
//!
//! Only opened files are colored. Code blocks in messages stay in one color (the user's word
//! of December 15, 2026), so `markdown` doesn't use this.

mod languages;

use std::cmp::Reverse;
use std::ops::{ControlFlow, Range};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use collections::HashMap;
use gpui::HighlightStyle;
use smallvec::SmallVec;
use syntax_theme::SyntaxTheme;
use tree_sitter::StreamingIterator as _;

use languages::{Definition, LANGUAGES};

/// Bigger files are shown in one color: a parsed file takes many times its size in memory.
pub const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
/// How long one file may take. What isn't parsed by then stays in one color.
const MAX_TIME: Duration = Duration::from_secs(10);
/// How deep languages nest: a Markdown file's page's script's template.
const MAX_DEPTH: usize = 4;

/// A language files are colored in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language(usize);

impl Language {
    /// By the file's name, or else by the program its first line runs it with.
    pub fn for_file(path: &Path, first_line: &str) -> Option<Self> {
        languages::for_file(path, first_line).map(Self)
    }

    pub fn name(&self) -> &'static str {
        LANGUAGES[self.0].name
    }

    fn compiled(&self) -> Option<&'static Compiled> {
        static COMPILED: [OnceLock<Option<Compiled>>; LANGUAGES.len()] =
            [const { OnceLock::new() }; LANGUAGES.len()];
        COMPILED[self.0]
            .get_or_init(|| {
                let definition = &LANGUAGES[self.0];
                Compiled::new(definition)
                    .inspect_err(|error| {
                        log::error!("highlighting {} files: {error:#}", definition.name)
                    })
                    .ok()
            })
            .as_ref()
    }
}

/// A grammar with its queries, compiled the first time a file needs them.
struct Compiled {
    grammar: tree_sitter::Language,
    highlights: tree_sitter::Query,
    injections: Option<Injections>,
}

struct Injections {
    query: tree_sitter::Query,
    content: u32,
    /// The capture whose text names the language, where the query doesn't.
    language: Option<u32>,
}

impl Compiled {
    fn new(definition: &Definition) -> anyhow::Result<Self> {
        let grammar = (definition.grammar)();
        let highlights = tree_sitter::Query::new(&grammar, definition.highlights)
            .context("loading the highlight query")?;
        let injections = match definition.injections {
            Some(injections) => {
                let query = tree_sitter::Query::new(&grammar, injections)
                    .context("loading the injection query")?;
                let content = query
                    .capture_index_for_name("injection.content")
                    .context("the injection query captures no content")?;
                Some(Injections {
                    content,
                    language: query.capture_index_for_name("injection.language"),
                    query,
                })
            }
            None => None,
        };
        Ok(Self {
            grammar,
            highlights,
            injections,
        })
    }
}

/// A file's colored parts, in order, none overlapping.
#[derive(Clone, Debug, Default)]
pub struct Highlights {
    /// Each part's place in the text, and its names' place in `names`.
    parts: Vec<(Range<u32>, u32)>,
    /// What a part is, from the outermost to the innermost: a theme colors it by the innermost
    /// name it has a style for.
    names: Vec<Names>,
}

type Names = SmallVec<[&'static str; 4]>;

/// A theme's styles for a file's parts ([`Highlights::styles`]).
#[derive(Clone, Debug, Default)]
pub struct Styles(Vec<Option<HighlightStyle>>);

impl Highlights {
    pub fn styles(&self, theme: &SyntaxTheme) -> Styles {
        Styles(
            self.names
                .iter()
                .map(|names| {
                    names.iter().rev().find_map(|name| {
                        let id = theme.highlight_id(name)?;
                        theme.get(id as usize).copied()
                    })
                })
                .collect(),
        )
    }

    /// The styled parts of the text in `range`, clipped to it and counted from its start.
    pub fn in_range<'a>(
        &'a self,
        range: Range<usize>,
        styles: &'a Styles,
    ) -> impl Iterator<Item = (Range<usize>, HighlightStyle)> + 'a {
        let first = self
            .parts
            .partition_point(|(part, _)| part.end as usize <= range.start);
        self.parts[first..]
            .iter()
            .take_while({
                let end = range.end;
                move |(part, _)| (part.start as usize) < end
            })
            .filter_map(move |(part, names)| {
                let style = (*styles.0.get(*names as usize)?)?;
                let start = (part.start as usize).max(range.start) - range.start;
                let end = (part.end as usize).min(range.end) - range.start;
                Some((start..end, style))
            })
    }
}

/// Colors `text`. Takes a while for a big file: call it off the main thread.
pub fn highlight(text: &str, language: Language) -> Highlights {
    if text.len() > MAX_FILE_BYTES {
        return Highlights::default();
    }
    let mut captures = Captures {
        text,
        found: Vec::new(),
        deadline: Instant::now() + MAX_TIME,
    };
    captures.add_layer(language, None, 0);
    let mut found = captures.found;
    // Outer parts first, and of two of the same place, the one from the deeper language last,
    // so it's the innermost.
    found.sort_by_key(|capture| {
        (
            capture.range.start,
            Reverse(capture.range.end),
            capture.depth,
        )
    });
    flatten(found, text.len())
}

struct Capture {
    range: Range<usize>,
    depth: usize,
    name: &'static str,
}

struct Captures<'a> {
    text: &'a str,
    found: Vec<Capture>,
    deadline: Instant,
}

impl Captures<'_> {
    /// Parses the text, or one part of it, in `language`, and what it holds in others.
    fn add_layer(&mut self, language: Language, part: Option<tree_sitter::Range>, depth: usize) {
        if depth >= MAX_DEPTH || Instant::now() >= self.deadline {
            return;
        }
        let Some(compiled) = language.compiled() else {
            return;
        };
        let Some(tree) = self.parse(compiled, part) else {
            return;
        };
        let bytes = self.text.as_bytes();
        let mut cursor = tree_sitter::QueryCursor::new();
        let names = compiled.highlights.capture_names();
        let mut captures = cursor.captures(&compiled.highlights, tree.root_node(), bytes);
        while let Some((query_match, index)) = captures.next() {
            let capture = query_match.captures()[*index];
            let range = capture.node.byte_range();
            // A name that starts with _ is only for the query's own conditions.
            if let Some(name) = names.get(capture.index as usize).copied()
                && !name.starts_with('_')
                && !range.is_empty()
            {
                self.found.push(Capture { range, depth, name });
            }
        }

        let Some(injections) = &compiled.injections else {
            return;
        };
        let mut inner = Vec::new();
        let mut cursor = tree_sitter::QueryCursor::new();
        let mut matches = cursor.matches(&injections.query, tree.root_node(), bytes);
        while let Some(query_match) = matches.next() {
            let named = injections
                .query
                .property_settings(query_match.pattern_index)
                .iter()
                .find(|property| property.key.as_ref() == "injection.language")
                .and_then(|property| property.value.as_deref());
            let captured = || {
                let index = injections.language?;
                let capture = query_match
                    .captures()
                    .iter()
                    .find(|capture| capture.index == index)?;
                self.text.get(capture.node.byte_range())
            };
            let Some(language) = named.or_else(captured).and_then(languages::for_key) else {
                continue;
            };
            for capture in query_match.captures() {
                if capture.index == injections.content && !capture.node.byte_range().is_empty() {
                    inner.push((Language(language), capture.node.range()));
                }
            }
        }
        for (language, part) in inner {
            self.add_layer(language, Some(part), depth + 1);
        }
    }

    fn parse(
        &self,
        compiled: &Compiled,
        part: Option<tree_sitter::Range>,
    ) -> Option<tree_sitter::Tree> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&compiled.grammar)
            .inspect_err(|error| log::error!("highlighting a file: {error}"))
            .ok()?;
        if let Some(part) = part {
            parser
                .set_included_ranges(&[part])
                .inspect_err(|error| log::error!("highlighting a file: {error}"))
                .ok()?;
        }
        let bytes = self.text.as_bytes();
        let deadline = self.deadline;
        let mut check_time = move |_: &_| {
            if Instant::now() >= deadline {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        parser.parse_with_options(
            &mut |offset, _| bytes.get(offset..).unwrap_or_default(),
            None,
            Some(tree_sitter::ParseOptions {
                progress_callback: Some(&mut check_time),
            }),
        )
    }
}

/// Nested parts as parts that don't overlap, each with all the names it's in, as Zed's syntax
/// map does.
fn flatten(captures: Vec<Capture>, length: usize) -> Highlights {
    let mut highlights = Highlights::default();
    let mut known: HashMap<Names, u32> = HashMap::default();
    let mut open: Vec<Capture> = Vec::new();
    let mut captures = captures.into_iter().peekable();
    let mut offset = 0;
    while offset < length {
        open.retain(|capture| capture.range.end > offset);
        while let Some(capture) = captures.next_if(|capture| capture.range.start <= offset) {
            if capture.range.end > offset {
                open.push(capture);
            }
        }
        let next = open
            .iter()
            .map(|capture| capture.range.end)
            .chain(captures.peek().map(|capture| capture.range.start))
            .min()
            .unwrap_or(length)
            .min(length);
        if !open.is_empty() {
            let names: Names = open.iter().map(|capture| capture.name).collect();
            let names = *known.entry(names).or_insert_with_key(|names| {
                highlights.names.push(names.clone());
                highlights.names.len() as u32 - 1
            });
            match highlights.parts.last_mut() {
                Some((last, last_names)) if *last_names == names && last.end as usize == offset => {
                    last.end = next as u32
                }
                _ => highlights.parts.push((offset as u32..next as u32, names)),
            }
        }
        offset = next;
    }
    highlights
}

#[cfg(test)]
mod tests {
    use gpui::{Hsla, rgb};

    use super::*;

    fn color(value: u32) -> Hsla {
        rgb(value).into()
    }

    /// Each colored piece of `text`, with the theme's name for its color.
    fn colored(path: &str, text: &str, names: &[&'static str]) -> Vec<(String, &'static str)> {
        let theme = SyntaxTheme::new_test(
            names
                .iter()
                .enumerate()
                .map(|(index, name)| (*name, color(index as u32 + 1))),
        );
        let language = Language::for_file(Path::new(path), "").expect("a language");
        let highlights = highlight(text, language);
        let styles = highlights.styles(&theme);
        highlights
            .in_range(0..text.len(), &styles)
            .map(|(range, style)| {
                let index = (0..names.len())
                    .find(|index| style.color == Some(color(*index as u32 + 1)))
                    .expect("a color of the theme");
                (text[range].to_string(), names[index])
            })
            .collect()
    }

    fn has(parts: &[(String, &'static str)], text: &str, name: &str) -> bool {
        parts
            .iter()
            .any(|(part, part_name)| part.trim() == text && *part_name == name)
    }

    #[test]
    fn every_language_loads() {
        for index in 0..LANGUAGES.len() {
            let language = Language(index);
            assert!(language.compiled().is_some(), "{}", language.name());
        }
    }

    #[test]
    fn a_file_is_colored_by_its_parts() {
        let parts = colored(
            "main.rs",
            "fn main() {\n    let a = \"hi\"; // why\n}\n",
            &["keyword", "string", "comment", "function"],
        );
        assert!(has(&parts, "fn", "keyword"), "{parts:?}");
        assert!(has(&parts, "main", "function"));
        assert!(has(&parts, "\"hi\"", "string"));
        assert!(has(&parts, "// why", "comment"));
    }

    /// A page's script is JavaScript, a Markdown file's words and code their own.
    #[test]
    fn what_a_file_holds_in_another_language_is_colored_in_it() {
        let names = ["keyword", "tag", "string", "emphasis.strong", "title"];
        let parts = colored(
            "index.html",
            "<body><script>const a = 1;</script></body>\n",
            &names,
        );
        assert!(has(&parts, "const", "keyword"), "{parts:?}");
        assert!(has(&parts, "body", "tag"));

        let parts = colored(
            "README.md",
            "# Title\n\nSome **bold** words.\n\n```rust\nfn main() {}\n```\n",
            &names,
        );
        assert!(has(&parts, "fn", "keyword"), "{parts:?}");
        assert!(has(&parts, "**bold**", "emphasis.strong"));
    }

    #[test]
    fn a_range_gets_its_own_part_of_the_colors() {
        let text = "let a = \"one two\";\n";
        let language = Language::for_file(Path::new("a.ts"), "").expect("TypeScript");
        let highlights = highlight(text, language);
        let styles = highlights.styles(&SyntaxTheme::new_test([("string", color(1))]));
        let start = text.find("one").expect("one");
        let parts: Vec<_> = highlights
            .in_range(start..start + 5, &styles)
            .map(|(range, _)| range)
            .collect();
        assert_eq!(parts, vec![0..5]);
    }

    #[test]
    fn nested_parts_are_flattened_innermost_last() {
        let capture = |range: Range<usize>, name| Capture {
            range,
            depth: 0,
            name,
        };
        let highlights = flatten(
            vec![
                capture(0..10, "a"),
                capture(2..4, "b"),
                capture(2..4, "c"),
                capture(6..8, "d"),
            ],
            12,
        );
        let parts: Vec<_> = highlights
            .parts
            .iter()
            .map(|(range, names)| (range.clone(), highlights.names[*names as usize].to_vec()))
            .collect();
        assert_eq!(
            parts,
            vec![
                (0..2, vec!["a"]),
                (2..4, vec!["a", "b", "c"]),
                (4..6, vec!["a"]),
                (6..8, vec!["a", "d"]),
                (8..10, vec!["a"]),
            ]
        );
    }
}
