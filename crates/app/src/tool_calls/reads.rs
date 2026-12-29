//! What a read got, as its file's lines with their numbers, the same for every agent: from what
//! the agent sent of it, or, when it sent nothing of the file (Devin's "280 lines"), from the
//! file itself at the lines the call asked for.

use agentz_protocol::thread::ToolCall;
use gpui::SharedString;

use super::{commands, raw_input};

/// A file's lines in a row, `first` being the first one's number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileLines {
    pub first: u32,
    pub lines: Vec<SharedString>,
}

impl FileLines {
    fn new<'a>(first: u32, lines: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            first,
            lines: lines
                .into_iter()
                .map(|line| SharedString::from(line.to_string()))
                .collect(),
        }
    }
}

/// The lines the agent sent of a read, or `None` when it sent none of the file. Agents number
/// them each their own way ("845→text", `cat -n`'s tab, Antigravity's "1: text" under a
/// heading); bare text is numbered on from the line the read started at.
pub fn sent_lines(tool_call: &ToolCall) -> Option<FileLines> {
    let text = tool_call
        .text
        .iter()
        .map(|text| commands::output(text))
        .filter(|text| !text.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() || is_count(&text) {
        return None;
    }
    if let Some(numbered) = numbered_lines(&text) {
        return Some(numbered);
    }
    let (start, _) = asked_range(tool_call);
    Some(FileLines::new(start, text.lines()))
}

/// The lines the call asked for, from the file's text.
pub fn lines_of_file(tool_call: &ToolCall, text: &str) -> FileLines {
    let (start, count) = asked_range(tool_call);
    let skipped = usize::try_from(start.saturating_sub(1)).unwrap_or(usize::MAX);
    let count = count.map_or(usize::MAX, |count| {
        usize::try_from(count).unwrap_or(usize::MAX)
    });
    FileLines::new(start, text.lines().skip(skipped).take(count))
}

/// Only how much was read, as Devin says: "280 lines".
fn is_count(text: &str) -> bool {
    let Some((count, unit)) = text.trim().split_once(' ') else {
        return false;
    };
    count.chars().all(|digit| digit.is_ascii_digit())
        && matches!(unit.trim_end_matches('.'), "line" | "lines" | "lines read")
}

fn numbered_lines(text: &str) -> Option<FileLines> {
    let lines: Vec<&str> = text.lines().collect();
    // Antigravity says which lines they are first; only under that is "1: text" a number.
    let heading = lines
        .iter()
        .take(12)
        .rposition(|line| line.to_lowercase().starts_with("showing lines"));
    let start = heading.map_or(0, |heading| heading + 1);
    let start = start
        + lines[start..]
            .iter()
            .position(|line| numbered_line(line, heading.is_some()).is_some())?;
    // Text that comes before its numbers is the file's own.
    if heading.is_none() && lines[..start].iter().any(|line| !line.trim().is_empty()) {
        return None;
    }
    let (first, _) = numbered_line(lines[start], heading.is_some())?;
    let run: Vec<&str> = lines[start..]
        .iter()
        .zip(first..)
        .map_while(|(line, expected)| {
            let (number, line) = numbered_line(line, heading.is_some())?;
            (number == expected).then_some(line)
        })
        .collect();
    // What agents add after the lines ("<system-reminder>", "(File has more lines…)") isn't
    // the file's. Anything else means the numbers were the file's own text, as in a table.
    let after = lines[start + run.len()..]
        .iter()
        .find(|line| !line.trim().is_empty());
    let is_note = after
        .is_none_or(|line| heading.is_some() || line.trim_start().starts_with(['<', '(', '[']));
    is_note.then(|| FileLines::new(first, run))
}

/// A line an agent numbered: its number, what separates them, then the line.
fn numbered_line(line: &str, takes_colon: bool) -> Option<(u32, &str)> {
    let trimmed = line.trim_start();
    let digits = trimmed.len()
        - trimmed
            .trim_start_matches(|character: char| character.is_ascii_digit())
            .len();
    let number = trimmed[..digits].parse().ok()?;
    let rest = &trimmed[digits..];
    let line = rest
        .strip_prefix('→')
        .or_else(|| rest.strip_prefix('\t'))
        .or_else(|| {
            let rest = rest.strip_prefix(':').filter(|_| takes_colon)?;
            Some(rest.strip_prefix(' ').unwrap_or(rest))
        })?;
    Some((number, line))
}

/// The first line a read asked for, and how many when it said: from its input, Devin's title
/// ("Read lines 20-45 in …"), its place, or Claude Agent's title ("(40 - 120)").
fn asked_range(tool_call: &ToolCall) -> (u32, Option<u32>) {
    let input = raw_input(tool_call);
    let number = |keys: &[&str]| {
        let input = input.as_ref()?;
        keys.iter()
            .find_map(|key| input.get(*key)?.as_u64())
            .and_then(|number| u32::try_from(number).ok())
            .filter(|number| *number > 0)
    };
    let titled = titled_range(&tool_call.title);
    let start = number(&["offset", "StartLine", "start_line", "startLine"])
        .or(titled.map(|(start, _)| start))
        .or_else(|| tool_call.location_lines.first().copied().flatten())
        .filter(|start| *start > 0)
        .unwrap_or(1);
    let count = number(&["limit"]).or_else(|| {
        let end = number(&["EndLine", "end_line", "endLine"]).or(titled.and_then(|(_, end)| end))?;
        Some(end.saturating_sub(start) + 1)
    });
    (start, count)
}

/// The lines a read asked for, in the words after its row's path: "lines 40–120", or "from
/// line 40". Nothing for a whole file.
pub(super) fn asked_lines(tool_call: &ToolCall) -> Option<String> {
    match asked_range(tool_call) {
        (start, Some(count)) => Some(format!(
            "lines {start}–{}",
            start.saturating_add(count.saturating_sub(1))
        )),
        (1, None) => None,
        (start, None) => Some(format!("from line {start}")),
    }
}

/// The path a read's title names, without the lines it says.
pub(super) fn titled_path(title: &str) -> Option<&str> {
    let title = title.trim();
    if let Some(rest) = title.strip_prefix("Read lines ") {
        return rest.split_once(" in ").map(|(_, path)| path.trim());
    }
    let rest = title.strip_prefix("Read ")?;
    // A file can be named "notes (1).md" or "notes (1)".
    let path = match rest.rsplit_once(" (") {
        Some((path, _)) if titled_range(title).is_some() => path,
        _ => rest,
    };
    Some(path.trim())
}

fn titled_range(title: &str) -> Option<(u32, Option<u32>)> {
    let title = title.trim();
    let range = match title.strip_prefix("Read lines ") {
        Some(rest) => rest.split_once(" in ")?.0,
        None => title.strip_suffix(')')?.rsplit_once(" (")?.1,
    };
    if let Some(start) = range.strip_prefix("from line ") {
        return Some((start.trim().parse().ok()?, None));
    }
    let (start, end) = range.split_once('-')?;
    Some((start.trim().parse().ok()?, end.trim().parse().ok()))
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema as acp;

    use super::*;

    fn read(title: &str, input: Option<serde_json::Value>, text: Option<&str>) -> ToolCall {
        let mut call = ToolCall::new(
            acp::ToolCallId::new("read"),
            title.to_string(),
            acp::ToolKind::Read,
            acp::ToolCallStatus::Completed,
        );
        call.raw_input = input.map(|input| input.to_string());
        call.text = text.map(str::to_string).into_iter().collect();
        call
    }

    fn lines(first: u32, lines: &[&str]) -> Option<FileLines> {
        Some(FileLines::new(first, lines.iter().copied()))
    }

    /// Each agent's own numbers move out of the text, with what it adds around the lines.
    #[test]
    fn the_agents_own_numbers_become_the_lines_numbers() {
        let claude = read(
            "Read src/cart.rs",
            None,
            Some(
                "```\n   845\tfn total() {\n   846\t\n   847\t}\n\n<system-reminder>\nMind it.\n</system-reminder>\n```",
            ),
        );
        assert_eq!(sent_lines(&claude), lines(845, &["fn total() {", "", "}"]));
        let arrow = read(
            "Read src/cart.rs",
            None,
            Some("9→let a = 1;\n10→let b = 2;"),
        );
        assert_eq!(sent_lines(&arrow), lines(9, &["let a = 1;", "let b = 2;"]));
        let antigravity = read(
            "Read cart.rs",
            None,
            Some(
                "File Path: `file:///tmp/cart.rs`\nTotal Lines: 43\nShowing lines 7-8 of 43\nThe following code has been modified to include a line number.\n7: a: 1\n8:\nThe above content does NOT show the entire file.",
            ),
        );
        assert_eq!(sent_lines(&antigravity), lines(7, &["a: 1", ""]));
    }

    /// Numbers that are the file's own stay in it.
    #[test]
    fn numbers_in_the_file_are_its_text() {
        let table = read("Read ids.tsv", None, Some("3\tthree\n7\tseven"));
        assert_eq!(sent_lines(&table), lines(1, &["3\tthree", "7\tseven"]));
        let yaml = read("Read a.yml", None, Some("1: one\n2: two"));
        assert_eq!(sent_lines(&yaml), lines(1, &["1: one", "2: two"]));
    }

    /// Bare text is numbered on from where the read started.
    #[test]
    fn bare_text_is_numbered_from_where_the_read_started() {
        let input = serde_json::json!({"file_path": "a.rs", "offset": 70, "limit": 35});
        let first = |call: &ToolCall| sent_lines(call).map(|lines| lines.first);
        assert_eq!(first(&read("Read", Some(input), Some("a"))), Some(70));
        assert_eq!(
            first(&read("Read a.rs (from line 12)", None, Some("a"))),
            Some(12)
        );
        assert_eq!(first(&read("Read a.rs (5 - 9)", None, Some("a"))), Some(5));
        let mut placed = read("Read a.rs", None, Some("a"));
        placed.location_lines = vec![Some(40)];
        assert_eq!(first(&placed), Some(40));
        assert_eq!(first(&read("Read a.rs", None, Some("a"))), Some(1));
    }

    /// An agent that says only how much it read sent none of the file, whose lines then come
    /// from the file, at the ones asked for.
    #[test]
    fn a_read_without_its_lines_takes_them_from_the_file() {
        let file = "one\ntwo\nthree\nfour\n";
        assert_eq!(
            sent_lines(&read("Read a.rs", None, Some("280 lines"))),
            None
        );
        assert_eq!(sent_lines(&read("Read a.rs", None, None)), None);
        let devin = read("Read lines 2-3 in a.rs", None, None);
        assert_eq!(
            Some(lines_of_file(&devin, file)),
            lines(2, &["two", "three"])
        );
        let input = serde_json::json!({"StartLine": 3, "EndLine": 9});
        let antigravity = read("Read a.rs", Some(input), None);
        assert_eq!(
            Some(lines_of_file(&antigravity, file)),
            lines(3, &["three", "four"])
        );
        let whole = read("Read a.rs", None, None);
        assert_eq!(
            Some(lines_of_file(&whole, file)),
            lines(1, &["one", "two", "three", "four"])
        );
    }
}
