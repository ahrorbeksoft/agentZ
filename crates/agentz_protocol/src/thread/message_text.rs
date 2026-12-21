//! A user message's text as it's sent and recalled: trimmed, but keeping the indentation of
//! its first line when there's more than one (t3code's `trimMessageText`), so pasted code
//! keeps its shape.

/// The message's text trimmed as t3code's `trimMessageText`: blank lines and spaces around it
/// go, but a message of more than one line keeps its first line's indentation, unless it's a
/// command.
pub fn trim_message_text(text: &str) -> &str {
    let trimmed = without_leading_blank_lines(text).trim_end();
    trim_message_start(trimmed, trimmed.contains('\n'))
}

/// The start of a message whose end is trimmed apart, for a message in parts: its blank
/// lines go, and its first line's indentation too unless the message `is_multi_line` and
/// isn't a command.
pub fn trim_message_start(text: &str, is_multi_line: bool) -> &str {
    let text = without_leading_blank_lines(text);
    let body = text.trim_start();
    if is_multi_line && !is_slash_command(body) {
        text
    } else {
        body
    }
}

/// `text` from its first line with anything on it, as t3code's `/^\s*\n/`.
pub(super) fn without_leading_blank_lines(text: &str) -> &str {
    let blank = &text[..text.len() - text.trim_start().len()];
    match blank.rfind('\n') {
        Some(newline) => &text[newline + 1..],
        None => text,
    }
}

/// Whether `text` starts with a command, as t3code's `SLASH_COMMAND_PATTERN`
/// (`^/[^\s/]+(?:\s|$)`): a name without a second slash, so an absolute path
/// (`/Users/me/foo.rs fix this`) isn't one.
pub fn is_slash_command(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('/') else {
        return false;
    };
    let name_end = rest
        .find(|character: char| character.is_whitespace() || character == '/')
        .unwrap_or(rest.len());
    name_end > 0 && !rest[name_end..].starts_with('/')
}
