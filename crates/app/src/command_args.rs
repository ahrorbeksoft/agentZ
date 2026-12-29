//! A command's arguments as one line of text and back, for the forms that take them in one
//! field: an MCP server's and a custom agent's.
//!
//! Spaces separate, and '…' or "…" keep what has them together. A backslash is itself, as
//! Windows' paths need, but for `\"` inside "…". The rest of a shell's rules aren't there: no
//! shell runs these.

/// The arguments of `text`, or what's wrong with it.
pub(crate) fn split(text: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    // `Some` from an argument's first character, or its quote, since "" is an argument.
    let mut arg: Option<String> = None;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\'' | '"' => {
                let arg = arg.get_or_insert_default();
                loop {
                    match characters.next() {
                        Some('\\') if character == '"' && characters.peek() == Some(&'"') => {
                            characters.next();
                            arg.push('"');
                        }
                        Some(next) if next == character => break,
                        Some(next) => arg.push(next),
                        None => {
                            return Err(format!("A {character} in the arguments isn't closed."));
                        }
                    }
                }
            }
            character if character.is_whitespace() => args.extend(arg.take()),
            character => arg.get_or_insert_default().push(character),
        }
    }
    args.extend(arg);
    Ok(args)
}

/// The line [`split`] reads as `args`, with quotes only where one needs them.
pub(crate) fn join(args: &[String]) -> String {
    args.iter()
        .map(|arg| quoted(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

fn quoted(arg: &str) -> String {
    let needs_quotes = arg.is_empty()
        || arg.contains(|character: char| character.is_whitespace() || "'\"".contains(character));
    if !needs_quotes {
        return arg.to_string();
    }
    if !arg.contains('\'') {
        return format!("'{arg}'");
    }
    // Backslashes at the end go after the closing quote, which they'd otherwise escape.
    let inner = arg.trim_end_matches('\\');
    let end = &arg[inner.len()..];
    format!("\"{}\"{end}", inner.replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_come_back_as_they_were() {
        for args in [
            vec!["--flag", "value"],
            vec!["/home/me/My Agents/agent.py", ""],
            vec!["--header", "Authorization: Bearer abc"],
            vec![r"C:\Users\me\agent.js", r"C:\My Agents\"],
            vec![r#"{"a": "b c"}"#, r#"it's "quoted""#, r"it's C:\", "it's"],
        ] {
            let args: Vec<String> = args.into_iter().map(str::to_string).collect();
            assert_eq!(split(&join(&args)).as_ref(), Ok(&args), "{}", join(&args));
        }
    }

    #[test]
    fn quotes_keep_spaces_together_and_must_close() {
        assert_eq!(
            split(r#"  -c "a \"b\" c"  --name='x y' C:\a\b "#),
            Ok(vec![
                "-c".to_string(),
                r#"a "b" c"#.to_string(),
                "--name=x y".to_string(),
                r"C:\a\b".to_string(),
            ])
        );
        assert_eq!(
            join(&["--flag".to_string(), "value".to_string()]),
            "--flag value"
        );
        assert!(split("-c \"open").is_err());
    }
}
