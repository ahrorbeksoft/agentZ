use std::hash::{Hash, Hasher as _};
use std::iter;
use std::num::NonZeroU32;
use std::ops::Range;
use std::sync::{Arc, Weak};

use collections::FxHasher;
use lru::LruCache;
use parking_lot::Mutex;
use smallvec::SmallVec;
use theme::SyntaxTheme;
use tree_sitter::StreamingIterator as _;

use super::LanguageInner;

/// The largest block kept in a language's highlight cache. Bigger blocks are
/// highlighted without being remembered.
pub(crate) const MAX_TEXT_HIGHLIGHT_ENTRY_BYTES: usize = MAX_TEXT_HIGHLIGHT_CACHE_BYTES / 8;

const MAX_TEXT_HIGHLIGHT_CACHE_BYTES: usize = 4 * 1024 * 1024;
const APPROXIMATE_LRU_NODE_BYTES: usize = 4 * size_of::<usize>();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HighlightId(NonZeroU32);

impl HighlightId {
    pub fn new(capture_id: u32) -> Self {
        Self(NonZeroU32::new(capture_id + 1).unwrap_or(NonZeroU32::MAX))
    }
}

impl From<HighlightId> for usize {
    fn from(id: HighlightId) -> Self {
        id.0.get() as usize - 1
    }
}

#[derive(Clone, Debug)]
pub(crate) struct HighlightMap(Arc<[Option<HighlightId>]>);

impl HighlightMap {
    fn get(&self, capture_id: u32) -> Option<HighlightId> {
        self.0.get(capture_id as usize).copied().flatten()
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(crate) fn build_highlight_map(capture_names: &[&str], theme: &SyntaxTheme) -> HighlightMap {
    HighlightMap(
        capture_names
            .iter()
            .map(|capture_name| theme.highlight_id(capture_name).map(HighlightId::new))
            .collect(),
    )
}

/// Stands in for the grammars a highlight was resolved against.
#[derive(Clone, Debug, Default)]
pub struct HighlightSources {
    language: Option<(Weak<LanguageInner>, HighlightMap)>,
}

impl HighlightSources {
    pub(crate) fn new(language: &Arc<LanguageInner>, highlight_map: HighlightMap) -> Self {
        Self {
            language: Some((Arc::downgrade(language), highlight_map)),
        }
    }

    fn is_current(&self) -> bool {
        self.language
            .as_ref()
            .is_some_and(|(language, highlight_map)| {
                language
                    .upgrade()
                    .is_some_and(|language| language.highlight_map_matches(highlight_map))
            })
    }
}

#[derive(Clone, Debug, Default)]
pub struct ResolvedHighlights {
    pub sources: HighlightSources,
    pub runs: Arc<[(Range<usize>, HighlightId)]>,
}

impl ResolvedHighlights {
    pub fn is_current(&self) -> bool {
        self.sources.is_current()
    }

    fn cost_bytes(&self) -> usize {
        size_of::<HighlightSources>() + self.runs.len() * size_of::<(Range<usize>, HighlightId)>()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct TextHighlightKey {
    text_hash: u64,
    text_len: usize,
}

impl TextHighlightKey {
    fn new(text: &str) -> Self {
        let mut hasher = FxHasher::default();
        hasher.write(text.as_bytes());
        Self {
            text_hash: hasher.finish(),
            text_len: text.len(),
        }
    }
}

pub(crate) struct TextHighlightCache(Mutex<CostBudgetedLru<TextHighlightKey, TextHighlightEntry>>);

impl Default for TextHighlightCache {
    fn default() -> Self {
        Self(Mutex::new(CostBudgetedLru::new(
            MAX_TEXT_HIGHLIGHT_CACHE_BYTES,
            MAX_TEXT_HIGHLIGHT_ENTRY_BYTES,
        )))
    }
}

impl TextHighlightCache {
    fn get(&self, key: &TextHighlightKey, text: &str) -> Option<ResolvedHighlights> {
        let mut cache = self.0.lock();
        let entry = cache.get(key)?;
        if entry.text != text || !entry.highlights.is_current() {
            return None;
        }
        Some(entry.highlights.clone())
    }

    fn insert(
        &self,
        key: TextHighlightKey,
        text: &str,
        highlights: ResolvedHighlights,
    ) -> ResolvedHighlights {
        let cost = text.len() + highlights.cost_bytes();
        self.0.lock().insert(
            key,
            TextHighlightEntry {
                text: text.into(),
                highlights: highlights.clone(),
            },
            cost,
        );
        highlights
    }
}

struct TextHighlightEntry {
    text: String,
    highlights: ResolvedHighlights,
}

struct CostBudgetedLru<K: Hash + Eq, V> {
    entries: LruCache<K, (V, usize)>,
    total_cost: usize,
    max_total_cost: usize,
    max_entry_cost: usize,
}

impl<K: Hash + Eq, V> CostBudgetedLru<K, V> {
    const ENTRY_OVERHEAD_BYTES: usize =
        size_of::<K>() + size_of::<(V, usize)>() + APPROXIMATE_LRU_NODE_BYTES;

    fn new(max_total_cost: usize, max_entry_cost: usize) -> Self {
        Self {
            entries: LruCache::unbounded(),
            total_cost: 0,
            max_total_cost,
            max_entry_cost,
        }
    }

    fn get(&mut self, key: &K) -> Option<&V> {
        self.entries.get(key).map(|(value, _)| value)
    }

    fn insert(&mut self, key: K, value: V, cost: usize) {
        if cost > self.max_entry_cost {
            return;
        }
        let cost = cost + Self::ENTRY_OVERHEAD_BYTES;
        if let Some((_, old_cost)) = self.entries.put(key, (value, cost)) {
            self.total_cost -= old_cost;
        }
        self.total_cost += cost;
        while self.total_cost > self.max_total_cost {
            let Some((_, (_, evicted_cost))) = self.entries.pop_lru() else {
                break;
            };
            self.total_cost -= evicted_cost;
        }
    }
}

struct HighlightCaptureRegion {
    range: Range<usize>,
    stack: SmallVec<[u32; 4]>,
}

/// Flattens nested captures into disjoint regions, as Zed's syntax map does.
/// Query captures can overlap; the innermost capture at a byte wins.
fn flatten_capture_regions(
    range: Range<usize>,
    mut captures: impl Iterator<Item = (Range<usize>, u32)>,
) -> Vec<HighlightCaptureRegion> {
    let mut result = Vec::new();
    let mut stack = Vec::<(Range<usize>, u32)>::new();
    let mut offset = range.start;
    let mut next_capture = captures.next();
    loop {
        stack.retain(|(capture_range, _)| capture_range.end > offset);
        while let Some((capture_range, capture_id)) = next_capture.take() {
            if capture_range.start > offset {
                next_capture = Some((capture_range, capture_id));
                break;
            }
            if capture_range.end > offset {
                stack.push((capture_range, capture_id));
            }
            next_capture = captures.next();
        }
        let mut next_boundary = range.end;
        if let Some(min_end) = stack
            .iter()
            .map(|(capture_range, _)| capture_range.end)
            .min()
        {
            next_boundary = next_boundary.min(min_end);
        }
        if let Some((capture_range, _)) = &next_capture {
            next_boundary = next_boundary.min(capture_range.start);
        }
        if !stack.is_empty() && next_boundary > offset {
            result.push(HighlightCaptureRegion {
                range: offset..next_boundary,
                stack: stack.iter().map(|(_, capture_id)| *capture_id).collect(),
            });
        }
        if next_boundary >= range.end {
            break;
        }
        offset = next_boundary;
    }
    result
}

pub(crate) fn highlight_text(language: &Arc<LanguageInner>, text: &str) -> ResolvedHighlights {
    let query = &language.query;
    if text.len() <= MAX_TEXT_HIGHLIGHT_ENTRY_BYTES {
        let key = TextHighlightKey::new(text);
        if let Some(highlights) = language.text_highlight_cache.get(&key, text) {
            return highlights;
        }
        let highlights = compute_highlights(language, query, text);
        return language.text_highlight_cache.insert(key, text, highlights);
    }

    compute_highlights(language, query, text)
}

fn compute_highlights(
    language: &Arc<LanguageInner>,
    query: &tree_sitter::Query,
    text: &str,
) -> ResolvedHighlights {
    let highlight_map = language.highlight_map();
    let parser = language
        .parser_pool
        .lock()
        .pop()
        .or_else(|| new_parser(language));
    let Some(mut parser) = parser else {
        return ResolvedHighlights::default();
    };
    let tree = parser.parse(text, None);
    language.parser_pool.lock().push(parser);
    let Some(tree) = tree else {
        log::warn!(
            "highlighting {} text of {} bytes: parse failed",
            language.name,
            text.len()
        );
        return ResolvedHighlights::default();
    };

    let mut cursor = tree_sitter::QueryCursor::new();
    cursor.set_byte_range(0..text.len());
    let mut captures = cursor.captures(query, tree.root_node(), text.as_bytes());
    let capture_refs = iter::from_fn(move || {
        let (query_match, capture_index) = captures.next()?;
        let capture = query_match.captures()[*capture_index];
        Some((capture.node.byte_range(), capture.index))
    });
    let regions = flatten_capture_regions(0..text.len(), capture_refs);

    let mut runs = Vec::<(Range<usize>, HighlightId)>::new();
    for region in regions {
        let highlight_id = region
            .stack
            .iter()
            .rev()
            .find_map(|capture_id| highlight_map.get(*capture_id));
        let Some(highlight_id) = highlight_id else {
            continue;
        };
        match runs.last_mut() {
            Some((last_range, last_highlight_id))
                if *last_highlight_id == highlight_id && last_range.end == region.range.start =>
            {
                last_range.end = region.range.end;
            }
            _ => runs.push((region.range, highlight_id)),
        }
    }

    ResolvedHighlights {
        sources: HighlightSources::new(language, highlight_map),
        runs: runs.into(),
    }
}

fn new_parser(language: &Arc<LanguageInner>) -> Option<tree_sitter::Parser> {
    let mut parser = tree_sitter::Parser::new();
    if let Err(error) = parser.set_language(&language.ts_language) {
        log::warn!("highlighting {} text: {error}", language.name);
        return None;
    }
    Some(parser)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_nested_captures_innermost_first() {
        let regions = flatten_capture_regions(
            0..10,
            vec![(0..10, 1), (2..4, 2), (2..4, 3), (6..8, 4)].into_iter(),
        );
        let regions: Vec<_> = regions
            .iter()
            .map(|region| {
                (
                    region.range.clone(),
                    region.stack.iter().copied().collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            regions,
            vec![
                (0..2, vec![1]),
                (2..4, vec![1, 2, 3]),
                (4..6, vec![1]),
                (6..8, vec![1, 4]),
                (8..10, vec![1]),
            ]
        );
    }
}
