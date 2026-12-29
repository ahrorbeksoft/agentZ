//! Markdown as the text it stands for, for one-line previews of a message: t3code's
//! `markdownText` (`client-runtime/src/state/subagentDisplay.ts`, pingdotgg/t3code#51946), so
//! a preview reads "Goal" and "Task", not "## Goal" and "**Task**". Its regular expressions
//! look around their matches, which the `regex` crate can't, so they're scanned by hand here,
//! matching as they do, left to right.

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory as _};

/// t3code's `markdownText`: links and images as their text, no bullets or heading marks, code
/// spans as their code, and bold and italics as their words, lines kept. Delimiters must hug
/// words, which leaves globs, products and snake_case alone.
pub(crate) fn markdown_text(markdown: &str) -> String {
    let text = without_links(&markdown.chars().collect::<Vec<_>>());
    // Headings and bullets are read per line, so this runs before anything joins the lines.
    let text: Vec<char> = text
        .split('\n')
        .map(|line| without_heading(without_bullet(line)))
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .collect();
    let mut result = String::with_capacity(text.len());
    let mut plain = Vec::new();
    let mut index = 0;
    while index < text.len() {
        if let Some(end) = code_span_end(&text, index) {
            result.extend(emphasis_words(&plain));
            plain.clear();
            result.extend(&text[index + 1..end]);
            index = end + 1;
        } else {
            if text[index] != '`' {
                plain.push(text[index]);
            }
            index += 1;
        }
    }
    result.extend(emphasis_words(&plain));
    result
}

/// The text of its first line that has any. The lines before it are all that's read, as a row
/// drawn every frame can preview a log hundreds of kilobytes long.
pub(crate) fn first_line(markdown: &str) -> Option<String> {
    markdown.lines().find_map(line_text)
}

/// The text of its last line that has any.
pub(crate) fn last_line(markdown: &str) -> Option<String> {
    markdown.lines().rev().find_map(line_text)
}

fn line_text(line: &str) -> Option<String> {
    let text = markdown_text(line.trim());
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// `!?\[([^\]]+)\]\((?:\\.|[^\\()]|\((?:\\.|[^\\()])*\))*\)` as its label.
fn without_links(chars: &[char]) -> String {
    let mut result = String::with_capacity(chars.len());
    let mut index = 0;
    while index < chars.len() {
        let open = if chars[index] == '!' && chars.get(index + 1) == Some(&'[') {
            index + 1
        } else {
            index
        };
        if let Some((label, end)) = link_at(chars, open) {
            result.extend(label);
            index = end;
        } else {
            result.push(chars[index]);
            index += 1;
        }
    }
    result
}

/// The label of a link whose `[` is at `open`, and where the link ends.
fn link_at(chars: &[char], open: usize) -> Option<(&[char], usize)> {
    if chars.get(open) != Some(&'[') {
        return None;
    }
    let label_end = open + 1 + chars[open + 1..].iter().position(|char| *char == ']')?;
    if label_end == open + 1 || chars.get(label_end + 1) != Some(&'(') {
        return None;
    }
    // An escaped character, `\.`, which doesn't take a line break.
    let escaped = |at: usize| chars[at] == '\\' && chars.get(at + 1).is_some_and(|c| *c != '\n');
    let mut index = label_end + 2;
    loop {
        match chars.get(index)? {
            ')' => return Some((&chars[open + 1..label_end], index + 1)),
            '\\' if escaped(index) => index += 2,
            '\\' => return None,
            '(' => {
                index += 1;
                loop {
                    match chars.get(index)? {
                        ')' => break,
                        '\\' if escaped(index) => index += 2,
                        '\\' | '(' => return None,
                        _ => index += 1,
                    }
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
}

/// `^[ \t]*[-*][ \t]+`.
fn without_bullet(line: &str) -> &str {
    let rest = line.trim_start_matches([' ', '\t']);
    match rest.strip_prefix(['-', '*']) {
        Some(after) if after.starts_with([' ', '\t']) => after.trim_start_matches([' ', '\t']),
        _ => line,
    }
}

/// `^[ \t]{0,3}#{1,6}[ \t]+(?=\S)`.
fn without_heading(line: &str) -> &str {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    if indent > 3 {
        return line;
    }
    let rest = &line[indent..];
    let hashes = rest.len() - rest.trim_start_matches('#').len();
    if !(1..=6).contains(&hashes) {
        return line;
    }
    let after = &rest[hashes..];
    let words = after.trim_start_matches([' ', '\t']);
    if words.len() == after.len() || !words.starts_with(|char: char| !char.is_whitespace()) {
        return line;
    }
    words
}

/// Where the closing backtick of a code span (`` `[^`\n]+` ``) opening at `index` is.
fn code_span_end(chars: &[char], index: usize) -> Option<usize> {
    if chars[index] != '`' {
        return None;
    }
    let length = chars[index + 1..]
        .iter()
        .position(|char| *char == '`' || *char == '\n')?;
    (length > 0 && chars[index + 1 + length] == '`').then_some(index + 1 + length)
}

/// JavaScript's `\w`, which is ASCII's even with the `u` flag.
fn is_word(char: char) -> bool {
    char.is_ascii_alphanumeric() || char == '_'
}

/// Whether a delimiter at `index` follows nothing that keeps it from opening:
/// `(?<![\w*\\/])`.
fn may_open(chars: &[char], index: usize) -> bool {
    index == 0 || !matches!(chars[index - 1], '*' | '\\' | '/') && !is_word(chars[index - 1])
}

/// Whether what follows a closing delimiter lets it close: `(?![\w*/])`.
fn may_close(chars: &[char], after: usize) -> bool {
    chars
        .get(after)
        .is_none_or(|char| !is_word(*char) && !matches!(char, '*' | '/'))
}

/// Bold, then italics, as their words.
fn emphasis_words(chars: &[char]) -> Vec<char> {
    without_italics(&without_bold(chars))
}

/// `(?<![\w*\\/])(\*{2,3})(?=[^\s*/])([^\n]+?)(?<=[^\s*/])\1(?![\w*/])` as `$2`.
fn without_bold(chars: &[char]) -> Vec<char> {
    let hugs = |char: char| !char.is_whitespace() && !matches!(char, '*' | '/');
    let stars = |at: usize, run: usize| {
        chars
            .get(at..at + run)
            .is_some_and(|run| run.iter().all(|c| *c == '*'))
    };
    let mut result = Vec::with_capacity(chars.len());
    let mut index = 0;
    'scan: while index < chars.len() {
        if chars[index] == '*' && may_open(chars, index) {
            for run in [3, 2] {
                let start = index + run;
                if !stars(index, run) || !chars.get(start).is_some_and(|char| hugs(*char)) {
                    continue;
                }
                for end in start + 1..=chars.len() {
                    if chars[end - 1] == '\n' {
                        break;
                    }
                    if hugs(chars[end - 1]) && stars(end, run) && may_close(chars, end + run) {
                        result.extend_from_slice(&chars[start..end]);
                        index = end + run;
                        continue 'scan;
                    }
                }
            }
        }
        result.push(chars[index]);
        index += 1;
    }
    result
}

/// `(?<![\w*\\/])([*_])(?=[\p{L}\p{N}"'(])([^*_\n]+?)(?<=[^\s*_/])\1(?![\w*/])` as `$2`.
fn without_italics(chars: &[char]) -> Vec<char> {
    let starts_words = |char: char| {
        matches!(char, '"' | '\'' | '(')
            || matches!(
                char.general_category_group(),
                GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
            )
    };
    let mut result = Vec::with_capacity(chars.len());
    let mut index = 0;
    'scan: while index < chars.len() {
        let delimiter = chars[index];
        if matches!(delimiter, '*' | '_')
            && may_open(chars, index)
            && chars.get(index + 1).is_some_and(|char| starts_words(*char))
        {
            let start = index + 1;
            for end in start + 1..=chars.len() {
                let last = chars[end - 1];
                if matches!(last, '*' | '_' | '\n') {
                    break;
                }
                if !last.is_whitespace()
                    && last != '/'
                    && chars.get(end) == Some(&delimiter)
                    && may_close(chars, end + 1)
                {
                    result.extend_from_slice(&chars[start..end]);
                    index = end + 1;
                    continue 'scan;
                }
            }
        }
        result.push(chars[index]);
        index += 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_line(text: &str) -> String {
        markdown_text(text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// t3code's `subagentDisplay.test.ts`.
    #[test]
    fn a_preview_is_a_line_with_words() {
        let report = "\n```\n## **Done**\nMore\n- the `cart` total\n\n";
        assert_eq!(first_line(report).as_deref(), Some("Done"));
        assert_eq!(last_line(report).as_deref(), Some("the cart total"));
        assert_eq!(first_line(" \n"), None);
    }

    #[test]
    fn drops_markdown_syntax_and_keeps_the_words() {
        let result = "Summary.\n\n## Follow-up\n**Result:** fixed *all* of `snake_case`\n- see [docs](https://a.dev)";
        assert_eq!(
            one_line(result),
            "Summary. Follow-up Result: fixed all of snake_case see docs"
        );
        assert_eq!(one_line("_Reading_ files"), "Reading files");
        assert_eq!(markdown_text("## Goal\n**Task**"), "Goal\nTask");
        assert_eq!(
            markdown_text("![a chart](img (1).png) ***all***"),
            "a chart all"
        );
    }

    #[test]
    fn keeps_characters_that_are_not_markdown_syntax() {
        for literal in [
            "The parser treats # as a comment marker.",
            "Issue #12: 2 * 3 * 4 = 24 and a*b*c",
            "Matched src/**/*.ts and test/**/*.ts, then *.ts,*.js",
            "Renamed my_var_name in __init__.py and _private_ones",
            "#hashtag and [not a link] (here)",
        ] {
            assert_eq!(markdown_text(literal), literal);
        }
        assert_eq!(
            markdown_text("**Added** `__init__.py` under `src/**/*.ts`"),
            "Added __init__.py under src/**/*.ts"
        );
    }
}
