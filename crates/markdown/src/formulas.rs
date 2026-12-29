//! Finds the formulas an agent writes in a reply, `$…$`, `$$…$$`, `\(…\)` and `\[…\]`, before
//! the Markdown is parsed. The parser's own rule takes prices and shell names for formulas
//! ("**$5** to **$10**" is one, and swallows the bold marks), so it only gets to see the signs
//! that were paired here.

use std::ops::Range;

/// What can stand in for a `$` that isn't a formula's in the copy that's parsed: the first the
/// text doesn't have. Punctuation, as `$` is, so the bold marks beside it are read alike, that
/// means nothing to the parser. The last is for a text that has all the others: no text has it,
/// but a link's address can't hold it.
const STAND_INS: [u8; 7] = *b"%@;?,^\x01";

/// What Markdown reads as one of [`STAND_INS`] where the text doesn't have it.
const STAND_IN_ENTITIES: [&str; 7] = [
    "&#", "&percnt;", "&commat;", "&semi;", "&quest;", "&comma;", "&Hat;",
];

/// What's parsed in place of a text with formulas. Byte for byte as long as the text, so every
/// range in it fits the text too.
pub(crate) struct ParsedCopy {
    pub(crate) text: String,
    stand_in: u8,
}

impl ParsedCopy {
    /// Gives a string parsed from the copy its signs back.
    pub(crate) fn with_signs(&self, parsed: &str) -> String {
        parsed.replace(self.stand_in as char, "$")
    }
}

/// A formula in the text: the signs around it, two bytes each but for a single `$`, are part of
/// the range.
struct Formula {
    range: Range<usize>,
    sign_length: usize,
}

/// The text as it's parsed for formulas: only a formula's signs are left as `$`, and what's
/// between them is blotted out, as a line of it that starts with "+" would begin a list. `None`
/// for a text that has no formula.
pub(crate) fn copy_for_parsing(text: &str) -> Option<ParsedCopy> {
    let bytes = text.as_bytes();
    let has_sign = bytes.contains(&b'$') || text.contains("\\(") || text.contains("\\[");
    if !has_sign {
        return None;
    }
    let formulas = find_formulas(text);
    if formulas.is_empty() {
        return None;
    }
    let mut copy = bytes.to_vec();
    let mut stand_in = b'$';
    let formula_signs: usize = formulas
        .iter()
        .map(|formula| {
            let source = &bytes[formula.range.clone()];
            source.iter().filter(|byte| **byte == b'$').count()
        })
        .sum();
    // A text whose signs are all formulas' needs none.
    if bytes.iter().filter(|byte| **byte == b'$').count() > formula_signs {
        let mut used = [false; 256];
        for byte in bytes {
            used[usize::from(*byte)] = true;
        }
        if STAND_IN_ENTITIES.iter().any(|entity| text.contains(entity)) {
            for byte in STAND_INS.iter().filter(|byte| byte.is_ascii_punctuation()) {
                used[usize::from(*byte)] = true;
            }
        }
        stand_in = STAND_INS
            .into_iter()
            .find(|byte| !used[usize::from(*byte)])?;
        for byte in &mut copy {
            if *byte == b'$' {
                *byte = stand_in;
            }
        }
    }
    for formula in formulas {
        let Range { start, end } = formula.range;
        let content = start + formula.sign_length..end - formula.sign_length;
        let is_in_table = is_table_row(line_at(bytes, start));
        let mut is_line_start = false;
        for index in content.clone() {
            let byte = bytes[index];
            match byte {
                b'\n' => is_line_start = true,
                b' ' | b'\t' | b'\r' => {}
                // What puts a further line in the same quote.
                b'>' if is_line_start => {}
                // A cell ends at a "|" with no "\" before it, in a formula too.
                b'|' if is_in_table => {}
                b'\\' if is_in_table && bytes.get(index + 1) == Some(&b'|') => {}
                _ => {
                    is_line_start = false;
                    copy[index] = b'x';
                }
            }
        }
        copy[start..content.start].fill(b'$');
        copy[content.end..end].fill(b'$');
    }
    // Every character was kept whole or replaced whole.
    let text = String::from_utf8(copy).ok()?;
    Some(ParsedCopy { text, stand_in })
}

/// What's between a formula's signs, with no space around it, as a code span is read.
pub(crate) fn content_range(text: &str, formula: Range<usize>) -> Range<usize> {
    let source = &text[formula.clone()];
    let sign_length = if source.starts_with("$$") || source.starts_with('\\') {
        2
    } else {
        1
    };
    let content = formula.start + sign_length..formula.end - sign_length;
    let inside = &text[content.clone()];
    let start = content.start + inside.len() - inside.trim_start().len();
    start..start + inside.trim().len()
}

/// Whether the signs are those of a formula that stands by itself (`$$…$$` and `\[…\]`).
pub(crate) fn is_display(text: &str, formula: &Range<usize>) -> bool {
    let source = &text[formula.clone()];
    source.starts_with("$$") || source.starts_with("\\[")
}

/// The lines of a formula that stands by itself, without what puts them in the quote or the
/// list item the formula is in. Lines with nothing between them are one range.
pub(crate) fn content_lines(text: &str, formula: Range<usize>) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let content = formula.start + 2..formula.end - 2;
    let line_start = line_start(bytes, formula.start);
    let before = &bytes[line_start..formula.start];
    let quotes = before.iter().filter(|byte| **byte == b'>').count();
    let indent = match before.iter().rposition(|byte| *byte == b'>') {
        Some(quote) => (before.len() - quote - 1).saturating_sub(1),
        None => before.len(),
    };
    let is_space = |index: usize| matches!(bytes[index], b' ' | b'\t');
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut start = content.start;
    while start < content.end {
        let end = bytes[start..content.end]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(content.end, |length| start + length + 1);
        let mut line = start..end;
        if start == content.start {
            while line.start < line.end && is_space(line.start) {
                line.start += 1;
            }
        } else {
            for _ in 0..quotes {
                let mut quote = line.start;
                while quote < line.end && is_space(quote) {
                    quote += 1;
                }
                if quote < line.end && bytes[quote] == b'>' {
                    line.start = quote + 1;
                    if line.start < line.end && is_space(line.start) {
                        line.start += 1;
                    }
                }
            }
            for _ in 0..indent {
                if line.start < line.end && is_space(line.start) {
                    line.start += 1;
                }
            }
        }
        let is_blank = bytes[line.clone()].iter().all(u8::is_ascii_whitespace);
        if !(is_blank && lines.is_empty()) {
            lines.push(line);
        }
        start = end;
    }
    while let Some(last) = lines.last_mut() {
        last.end = last.start + bytes[last.clone()].trim_ascii_end().len();
        if last.start < last.end {
            break;
        }
        lines.pop();
    }
    let mut joined: Vec<Range<usize>> = Vec::new();
    for line in lines {
        match joined.last_mut() {
            Some(last) if last.end == line.start => last.end = line.end,
            _ => joined.push(line),
        }
    }
    joined
}

fn find_formulas(text: &str) -> Vec<Formula> {
    let bytes = text.as_bytes();
    let mut formulas = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if index == 0 || bytes[index - 1] == b'\n' {
            if is_link_definition(line_at(bytes, index)) {
                index += line_at(bytes, index).len() + 1;
                continue;
            }
            if let Some(end) = fenced_block_end(bytes, index) {
                index = end;
                continue;
            }
        }
        if let Some(end) = passed_over(bytes, index) {
            index = end;
            continue;
        }
        let formula = match bytes[index] {
            b'\\' => bracketed_formula(bytes, index),
            b'$' => signed_formula(text, index),
            _ => None,
        };
        match formula {
            Some(formula) => {
                index = formula.range.end;
                formulas.push(formula);
            }
            None => {
                index += match bytes[index] {
                    b'$' => run_length(bytes, index),
                    // What a "\" stands before is only itself, a "$" too.
                    b'\\' if bytes.get(index + 1).is_some_and(u8::is_ascii_punctuation) => 2,
                    _ => 1,
                }
            }
        }
    }
    formulas
}

/// The `$…$` or `$$…$$` that starts here.
fn signed_formula(text: &str, start: usize) -> Option<Formula> {
    let bytes = text.as_bytes();
    let sign_length = run_length(bytes, start);
    if sign_length > 2 {
        return None;
    }
    let is_single = sign_length == 1;
    let content_start = start + sign_length;
    let before = text[..start].chars().next_back();
    let after = text[content_start..].chars().next()?;
    if before.is_some_and(char::is_alphanumeric) || (is_single && after.is_whitespace()) {
        return None;
    }
    let line = line_at(bytes, start);
    let is_in_table = is_table_row(line);
    // `$$` with its line to itself goes on over lines that would start a list or a heading.
    // Within words it doesn't: "Cafe: $$" in one item and "Bar: $$" in the next are prices.
    let line_start = line_start(bytes, start);
    let has_its_line = !is_single
        && is_line_head(&bytes[line_start..start])
        && line[content_start - line_start..]
            .iter()
            .all(u8::is_ascii_whitespace);
    let mut index = content_start;
    while index < bytes.len() {
        if bytes[index] == b'\n' && ends_formula(bytes, index + 1, !has_its_line) {
            return None;
        }
        if let Some(end) = passed_over(bytes, index) {
            index = end;
            continue;
        }
        match bytes[index] {
            b'|' if is_in_table => return None,
            b'\\' if bytes.get(index + 1).is_some_and(u8::is_ascii_punctuation) => index += 2,
            b'$' => {
                let length = run_length(bytes, index);
                if length != sign_length {
                    index += length;
                    continue;
                }
                let content = &text[content_start..index];
                let end = index + length;
                let is_open = is_single && content.ends_with(char::is_whitespace);
                let goes_on = text[end..]
                    .chars()
                    .next()
                    .is_some_and(|next| next.is_alphanumeric() || matches!(next, '_' | '{' | '('));
                return (!content.trim().is_empty() && !is_open && !goes_on).then_some(Formula {
                    range: start..end,
                    sign_length,
                });
            }
            _ => index += 1,
        }
    }
    None
}

/// The `\(…\)` that starts here, or the `\[…\]` that has its lines to itself.
fn bracketed_formula(bytes: &[u8], start: usize) -> Option<Formula> {
    let open = *bytes.get(start + 1)?;
    let is_display = open == b'[';
    let close = match open {
        b'(' => b')',
        b'[' if is_line_head(&bytes[line_start(bytes, start)..start]) => b']',
        _ => return None,
    };
    let content_start = start + 2;
    let mut index = content_start;
    while index < bytes.len() {
        match bytes[index] {
            b'\n' if ends_formula(bytes, index + 1, !is_display) => return None,
            b'\\' => {
                let next = bytes.get(index + 1).copied();
                if next == Some(close) {
                    let end = index + 2;
                    let is_blank = bytes[content_start..index]
                        .iter()
                        .all(u8::is_ascii_whitespace);
                    let has_its_lines = bytes[end..]
                        .iter()
                        .take_while(|byte| **byte != b'\n')
                        .all(u8::is_ascii_whitespace);
                    return (!is_blank && (!is_display || has_its_lines)).then_some(Formula {
                        range: start..end,
                        sign_length: 2,
                    });
                }
                if next == Some(open) {
                    return None;
                }
                index += if next.is_some_and(|next| next.is_ascii_punctuation()) {
                    2
                } else {
                    1
                };
            }
            _ => index += 1,
        }
    }
    None
}

/// Where what starts here ends, for a code span, a link's address and a web address: a sign in
/// them is never a formula's.
fn passed_over(bytes: &[u8], start: usize) -> Option<usize> {
    match bytes[start] {
        b'`' => {
            let length = run_length(bytes, start);
            let mut index = start + length;
            while index < bytes.len() {
                match bytes[index] {
                    b'`' => {
                        let closing = run_length(bytes, index);
                        index += closing;
                        if closing == length {
                            return Some(index);
                        }
                    }
                    b'\n' if is_blank_line(bytes, index + 1) => break,
                    _ => index += 1,
                }
            }
            Some(start + length)
        }
        b']' if bytes.get(start + 1) == Some(&b'(') => {
            let mut depth = 0;
            for (offset, byte) in bytes[start + 1..].iter().enumerate() {
                match byte {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(start + 1 + offset + 1);
                        }
                    }
                    b'\n' => break,
                    _ => {}
                }
            }
            None
        }
        b':' if bytes[start..].starts_with(b"://") => Some(
            bytes[start..]
                .iter()
                .position(|byte| byte.is_ascii_whitespace() || b"<>()[]\"'`".contains(byte))
                .map_or(bytes.len(), |length| start + length),
        ),
        _ => None,
    }
}

/// Where a fenced code block that starts on this line ends, one with no end at the text's.
fn fenced_block_end(bytes: &[u8], start: usize) -> Option<usize> {
    let line = line_at(bytes, start);
    let head = line
        .iter()
        .position(|byte| matches!(byte, b'`' | b'~'))
        .filter(|head| is_line_head(&line[..*head]))?;
    let fence = line[head];
    let length = run_length(line, head);
    if length < 3 || (fence == b'`' && line[head + length..].contains(&b'`')) {
        return None;
    }
    let mut next = start + line.len();
    while next < bytes.len() {
        // The line's end.
        next += 1;
        let line = line_at(bytes, next);
        next += line.len();
        let inside = line
            .iter()
            .position(|byte| !matches!(byte, b' ' | b'\t' | b'>'))
            .map_or(&line[line.len()..], |inside| &line[inside..]);
        if inside.first() == Some(&fence)
            && run_length(inside, 0) >= length
            && inside[run_length(inside, 0)..]
                .iter()
                .all(u8::is_ascii_whitespace)
        {
            break;
        }
    }
    Some(next)
}

/// Whether the text before a line's own words only says which quote or list item it's in.
fn is_line_head(before: &[u8]) -> bool {
    before.iter().all(|byte| {
        matches!(byte, b' ' | b'\t' | b'>' | b'-' | b'*' | b'+' | b'.' | b')')
            || byte.is_ascii_digit()
    })
}

/// Whether a formula can't go on over the line that starts here: a paragraph's end for any, and
/// for one within a sentence also what starts something else.
fn ends_formula(bytes: &[u8], line_start: usize, is_in_sentence: bool) -> bool {
    let line = line_at(bytes, line_start).trim_ascii_start();
    if is_blank_line(bytes, line_start) || line.starts_with(b"```") || line.starts_with(b"~~~") {
        return true;
    }
    if !is_in_sentence {
        return false;
    }
    let digits = line.iter().take_while(|byte| byte.is_ascii_digit()).count();
    match line.first() {
        Some(b'#' | b'|' | b'>') => true,
        Some(b'-' | b'*' | b'+') => line.get(1).is_none_or(u8::is_ascii_whitespace),
        Some(b'0'..=b'9') => matches!(line.get(digits), Some(b'.' | b')')),
        _ => is_link_definition(line),
    }
}

/// Whether the line says where a link leads (`[id]: address`), where a sign is the address's.
fn is_link_definition(line: &[u8]) -> bool {
    let line = line.trim_ascii_start();
    line.first() == Some(&b'[') && line.windows(2).any(|pair| pair == b"]:")
}

fn is_blank_line(bytes: &[u8], line_start: usize) -> bool {
    line_at(bytes, line_start)
        .iter()
        .all(|byte| byte.is_ascii_whitespace() || *byte == b'>')
}

fn is_table_row(line: &[u8]) -> bool {
    line.trim_ascii_start().first() == Some(&b'|')
}

fn line_start(bytes: &[u8], index: usize) -> usize {
    bytes[..index]
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |end| end + 1)
}

/// The line that holds the byte, without its end.
fn line_at(bytes: &[u8], index: usize) -> &[u8] {
    let start = line_start(bytes, index);
    let length = bytes[start..]
        .iter()
        .position(|byte| *byte == b'\n')
        .unwrap_or(bytes.len() - start);
    &bytes[start..start + length]
}

fn run_length(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .take_while(|byte| **byte == bytes[start])
        .count()
}
