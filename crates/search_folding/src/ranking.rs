//! How closely a text matches what's typed, one way for every picker and list: the closest
//! first, and those that only have the typed letters scattered in them after every one that
//! holds it. Files are ranked by their names before their folders.

use std::cmp::Ordering;

use super::{fold_search_text, for_each_folded};

/// How a text matches what's typed, the closest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchRank {
    /// The text is what's typed. Everything is with nothing typed, so nothing moves then.
    Equal,
    Start,
    WordStart,
    Inside,
    /// Only the letters are there, in order: how far the last is from the first, in bytes.
    Letters(usize),
    /// Nothing in the text: what it belongs to matches ([`SearchQuery::rank_or`]).
    Elsewhere,
}

impl MatchRank {
    /// Whether the text holds what's typed as a whole.
    pub fn is_whole(self) -> bool {
        self <= Self::Inside
    }
}

/// What's typed, folded once to be matched against many texts.
pub struct SearchQuery {
    folded: String,
    characters: Vec<char>,
}

impl SearchQuery {
    pub fn new(query: &str) -> Self {
        let folded = fold_search_text(query);
        Self {
            characters: folded.chars().collect(),
            folded,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.characters.is_empty()
    }

    /// Whether `text` holds it as a whole.
    pub fn is_in(&self, text: &str) -> bool {
        fold_search_text(text).contains(&self.folded)
    }

    /// How `text` matches, with the byte positions of its characters that did: the whole of
    /// what's typed where it appears, at a word's start before elsewhere, or else its letters
    /// in order.
    pub fn rank(&self, text: &str) -> Option<(MatchRank, Vec<usize>)> {
        let mut positions = Vec::new();
        let rank = self.find(text, &mut positions)?;
        Some((rank, positions))
    }

    /// As [`Self::rank`], or without a match in `text`, whether what it belongs to matches: a
    /// thread's project, a project's folder. That has nothing in `text` to light up.
    pub fn rank_or(
        &self,
        text: &str,
        elsewhere: impl FnOnce(&Self) -> bool,
    ) -> Option<(MatchRank, Vec<usize>)> {
        self.rank(text)
            .or_else(|| elsewhere(self).then(|| (MatchRank::Elsewhere, Vec::new())))
    }

    /// The `items` whose `text` matches, the closest first and equals in the order given.
    pub fn closest<T>(
        &self,
        items: impl IntoIterator<Item = T>,
        text: impl Fn(&T) -> &str,
    ) -> Vec<T> {
        let mut positions = Vec::new();
        let mut found: Vec<(MatchRank, T)> = items
            .into_iter()
            .filter_map(|item| Some((self.find(text(&item), &mut positions)?, item)))
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found.into_iter().map(|(_, item)| item).collect()
    }

    /// [`Self::rank`] into a buffer, which matching thousands of files uses again.
    fn find(&self, text: &str, positions: &mut Vec<usize>) -> Option<MatchRank> {
        positions.clear();
        if self.is_empty() {
            return Some(MatchRank::Equal);
        }
        if text.is_ascii() {
            let bytes = text.as_bytes();
            return find_characters(
                &self.characters,
                bytes.len(),
                |index| char::from(bytes[index].to_ascii_lowercase()),
                |index| index,
                positions,
            );
        }
        let mut folded = Vec::with_capacity(text.len());
        for_each_folded(text, |position, character| {
            folded.push((position, character));
            true
        });
        find_characters(
            &self.characters,
            folded.len(),
            |index| folded[index].1,
            |index| folded[index].0,
            positions,
        )
    }
}

/// `query`, which isn't empty, in a folded text of `length` characters, each from
/// `position_at` in the text as written.
fn find_characters(
    query: &[char],
    length: usize,
    character_at: impl Fn(usize) -> char,
    position_at: impl Fn(usize) -> usize,
    positions: &mut Vec<usize>,
) -> Option<MatchRank> {
    let add = |index: usize, positions: &mut Vec<usize>| {
        let position = position_at(index);
        // One character can fold to several ("ß" to "ss").
        if positions.last() != Some(&position) {
            positions.push(position);
        }
    };
    // The letters in order first: a text without them, as most are, can't hold the whole.
    let mut first = 0;
    let mut matched = 0;
    for index in 0..length {
        if query.get(matched) == Some(&character_at(index)) {
            if matched == 0 {
                first = index;
            }
            matched += 1;
            add(index, positions);
            if matched == query.len() {
                break;
            }
        }
    }
    if matched < query.len() {
        return None;
    }
    let starts_word = |start: usize| start == 0 || !character_at(start - 1).is_alphanumeric();
    let mut whole = None;
    for start in first..=length - query.len() {
        let is_here = query
            .iter()
            .enumerate()
            .all(|(offset, character)| character_at(start + offset) == *character);
        if is_here {
            if starts_word(start) {
                whole = Some(start);
                break;
            }
            whole = whole.or(Some(start));
        }
    }
    let Some(start) = whole else {
        return Some(MatchRank::Letters(span(positions)));
    };
    positions.clear();
    for index in start..start + query.len() {
        add(index, positions);
    }
    Some(if start == 0 && length == query.len() {
        MatchRank::Equal
    } else if start == 0 {
        MatchRank::Start
    } else if starts_word(start) {
        MatchRank::WordStart
    } else {
        MatchRank::Inside
    })
}

fn span(positions: &[usize]) -> usize {
    match (positions.first(), positions.last()) {
        (Some(first), Some(last)) => last - first,
        _ => 0,
    }
}

/// A file [`rank_files`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct RankedFile {
    /// Which of the paths given it is.
    pub index: usize,
    /// The byte positions in its path of the characters that matched.
    pub positions: Vec<usize>,
    is_whole: bool,
}

/// The `limit` closest of `paths` (with `/` between names): files whose name matches before
/// those whose path does, the most compact matches first, then the shallowest and shortest.
/// A path as compilers and agents print it, `./src/main.rs:12:5`, finds its file, after one
/// that has such a name.
pub fn rank_files<'a>(
    query: &str,
    paths: impl Iterator<Item = &'a str> + Clone,
    limit: usize,
) -> Vec<RankedFile> {
    let found = rank_paths(&SearchQuery::new(query), paths.clone(), limit);
    let (file, _) = split_place(query);
    if file.is_empty() || file == query || found.iter().any(|file| file.is_whole) {
        return found;
    }
    let without_place = rank_paths(&SearchQuery::new(file), paths, limit);
    if without_place.is_empty() {
        found
    } else {
        without_place
    }
}

/// The line a path typed or pasted into a file search ends with.
pub fn typed_line(query: &str) -> Option<u32> {
    split_place(query).1
}

/// A path without its leading `./` and its `:12`, `:12:5` or `#L12`, and that line. A `:`
/// still without its number goes too, so the file stays found as the line is typed.
fn split_place(query: &str) -> (&str, Option<u32>) {
    let is_number = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    let line = |number: &str| number.parse().ok().filter(|line| *line > 0);
    let mut file = query;
    while let Some(rest) = file.strip_prefix("./") {
        file = rest;
    }
    if let Some((before, fragment)) = file.rsplit_once('#')
        && let Some(number) = fragment.strip_prefix(['L', 'l'])
        && !number.is_empty()
        && is_number(number)
    {
        return (before, line(number));
    }
    let Some((before, last)) = file.rsplit_once(':').filter(|(_, last)| is_number(last)) else {
        return (file, None);
    };
    match before.rsplit_once(':') {
        Some((before, number)) if !number.is_empty() && is_number(number) => (before, line(number)),
        _ => (before, line(last)),
    }
}

/// Whether only the path matched, how far apart the letters are, and how deep the file is;
/// then the path and which one it is.
type ScoredPath<'a> = ((bool, usize, usize), &'a str, usize);

fn rank_paths<'a>(
    query: &SearchQuery,
    paths: impl Iterator<Item = &'a str>,
    limit: usize,
) -> Vec<RankedFile> {
    let mut positions = Vec::new();
    let mut scored: Vec<ScoredPath<'a>> = paths
        .enumerate()
        .filter_map(|(index, path)| {
            let (is_path_only, _) = find_in_path(query, path, &mut positions)?;
            let depth = path.bytes().filter(|byte| *byte == b'/').count();
            Some(((is_path_only, span(&positions), depth), path, index))
        })
        .collect();
    // A letter or two matches nearly every file, and only the few kept need their order.
    if scored.len() > limit {
        scored.select_nth_unstable_by(limit, compare_paths);
        scored.truncate(limit);
    }
    scored.sort_unstable_by(compare_paths);
    scored
        .into_iter()
        .filter_map(|(_, path, index)| {
            let mut positions = Vec::new();
            let (_, rank) = find_in_path(query, path, &mut positions)?;
            Some(RankedFile {
                index,
                positions,
                is_whole: rank.is_whole(),
            })
        })
        .collect()
}

fn compare_paths(a: &ScoredPath<'_>, b: &ScoredPath<'_>) -> Ordering {
    let ((a_score, a_path, a_index), (b_score, b_path, b_index)) = (a, b);
    a_score
        .cmp(b_score)
        .then_with(|| a_path.len().cmp(&b_path.len()))
        .then_with(|| a_path.cmp(b_path))
        .then_with(|| a_index.cmp(b_index))
}

/// Matches a path's name, or else the whole path, and says whether it took that.
fn find_in_path(
    query: &SearchQuery,
    path: &str,
    positions: &mut Vec<usize>,
) -> Option<(bool, MatchRank)> {
    let name_start = path.rfind('/').map_or(0, |slash| slash + 1);
    if let Some(rank) = query.find(&path[name_start..], positions) {
        for position in positions.iter_mut() {
            *position += name_start;
        }
        return Some((false, rank));
    }
    query.find(path, positions).map(|rank| (true, rank))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closest<'a>(query: &str, texts: &[&'a str]) -> Vec<&'a str> {
        SearchQuery::new(query).closest(texts.iter().copied(), |text| text)
    }

    #[test]
    fn what_holds_the_query_comes_before_scattered_letters() {
        assert_eq!(
            closest(
                "fix",
                &[
                    "Find an index",
                    "Suffix trees",
                    "Try a fix",
                    "File an index",
                    "Fix the login",
                    "Nothing here",
                    "Fix",
                ],
            ),
            [
                "Fix",
                "Fix the login",
                "Try a fix",
                "Suffix trees",
                "Find an index",
                "File an index",
            ]
        );
        // With nothing typed, nothing moves.
        assert_eq!(closest("", &["b", "a b", "a"]), ["b", "a b", "a"]);
    }

    #[test]
    fn a_match_only_elsewhere_is_last() {
        let query = SearchQuery::new("shop");
        let rank = |text: &str, project: &str| {
            query
                .rank_or(text, |query| query.is_in(project))
                .map(|(rank, _)| rank)
        };
        assert_eq!(rank("Login", "storefront"), None);
        assert!(rank("Login", "My Shop") > rank("Short loops", "My Shop"));
    }

    fn files<'a>(query: &str, paths: &[&'a str], limit: usize) -> Vec<&'a str> {
        rank_files(query, paths.iter().copied(), limit)
            .into_iter()
            .map(|file| paths[file.index])
            .collect()
    }

    #[test]
    fn files_rank_by_name_then_path_and_only_the_closest_are_kept() {
        let paths = [
            "apps/blog/og-image.png",
            "packages/logo/readme.md",
            "deep/in/assets/logo.png",
            "assets/logo.png",
            "l-o-g-o.png",
        ];
        assert_eq!(
            files("logo", &paths, 10),
            [
                "assets/logo.png",
                "deep/in/assets/logo.png",
                "l-o-g-o.png",
                "packages/logo/readme.md",
                "apps/blog/og-image.png",
            ]
        );
        assert_eq!(
            files("logo", &paths, 2),
            ["assets/logo.png", "deep/in/assets/logo.png"]
        );
        let found = rank_files("logo", paths.iter().copied(), 1);
        assert_eq!(found[0].positions, [7, 8, 9, 10]);
    }

    #[test]
    fn a_path_as_tools_print_it_finds_its_file() {
        let paths = [".github/src/main.rs", "src/main.rs", "src/main_test.rs"];
        for query in [
            "src/main.rs",
            "./src/main.rs",
            "src/main.rs:",
            "src/main.rs:12",
            "./src/main.rs:12:5",
            "src/main.rs#L12",
        ] {
            assert_eq!(files(query, &paths, 1), ["src/main.rs"], "{query}");
        }
        // A file with such a name is the one meant.
        let paths = ["notes", "notes:12"];
        assert_eq!(files("notes:12", &paths, 5), ["notes:12"]);
        assert!(files(":12", &["src/main.rs"], 5).is_empty());

        assert_eq!(typed_line("src/main.rs:12"), Some(12));
        assert_eq!(typed_line("src/main.rs:12:5"), Some(12));
        assert_eq!(typed_line("src/main.rs#L12"), Some(12));
        assert_eq!(typed_line("src/main.rs"), None);
        assert_eq!(typed_line("src/main.rs:"), None);
    }
}
