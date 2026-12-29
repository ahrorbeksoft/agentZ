//! What a command printed as a terminal would leave it on the screen: agents send what it
//! wrote, colors and progress bars redrawn over themselves included, where a terminal shows
//! only each line as last drawn.

use std::iter::Peekable;
use std::str::Chars;

/// The text as a terminal leaves it, or `None` when it already is: with each line's redraws
/// (`\r`) over one another, and without colors and the other escapes. Looks at each byte once,
/// as a running command's output is read again with every piece that comes.
pub fn on_screen(text: &str) -> Option<String> {
    if !text
        .bytes()
        .any(|byte| byte.is_ascii_control() && !matches!(byte, b'\n' | b'\t'))
    {
        return None;
    }
    let mut screen = String::with_capacity(text.len());
    let mut line = Line::default();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\n' => {
                screen.extend(line.characters.drain(..));
                screen.push('\n');
                line.cursor = 0;
            }
            '\r' => line.cursor = 0,
            '\u{1b}' => line.escape(&mut characters),
            '\t' => line.write(character),
            _ if character.is_control() => {}
            _ => line.write(character),
        }
    }
    screen.extend(line.characters);
    Some(screen)
}

/// The line being written.
#[derive(Default)]
struct Line {
    characters: Vec<char>,
    /// Where the next character goes, over what's there.
    cursor: usize,
}

impl Line {
    fn write(&mut self, character: char) {
        if let Some(under) = self.characters.get_mut(self.cursor) {
            *under = character;
        } else {
            // Erased behind the cursor, the line is blank up to it.
            self.characters.resize(self.cursor, ' ');
            self.characters.push(character);
        }
        self.cursor += 1;
    }

    /// Takes in what follows an ESC. Only what redraws the line it's on does anything: going
    /// back over earlier lines isn't followed.
    fn escape(&mut self, characters: &mut Peekable<Chars>) {
        // The end of the text, or of a line cut in the middle of an escape, ends it.
        let Some(kind) = characters.next_if(|character| *character != '\n') else {
            return;
        };
        match kind {
            // A control sequence, such as a color: parameters, then a final byte.
            '[' => {
                let mut parameters = String::new();
                while let Some(character) =
                    characters.next_if(|character| ('\u{20}'..='\u{3f}').contains(character))
                {
                    parameters.push(character);
                }
                match characters.next_if(|character| ('\u{40}'..='\u{7e}').contains(character)) {
                    Some('K') => self.erase(&parameters),
                    // To a column, counted from 1, as progress lines go back to their start.
                    Some('G') => {
                        let column = parameters.parse().unwrap_or(1_usize);
                        // No farther than what's written, however far it says.
                        self.cursor = column.saturating_sub(1).min(self.characters.len());
                    }
                    _ => {}
                }
            }
            // An operating system command, such as a hyperlink: up to BEL or ESC \.
            ']' => {
                while let Some(character) = characters.next_if(|character| *character != '\n') {
                    if character == '\u{7}' {
                        break;
                    }
                    if character == '\u{1b}' && characters.next_if_eq(&'\\').is_some() {
                        break;
                    }
                }
            }
            // Character set selections and the like: intermediates, then a final byte.
            '\u{20}'..='\u{2f}' => {
                while let Some(character) = characters.next_if(|character| *character != '\n') {
                    if !('\u{20}'..='\u{2f}').contains(&character) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    /// `ESC[K`: from the cursor on, `1` up to it, or `2` the whole line. The cursor stays.
    fn erase(&mut self, parameters: &str) {
        match parameters {
            "" | "0" => self.characters.truncate(self.cursor),
            "1" => {
                for character in self.characters.iter_mut().take(self.cursor + 1) {
                    *character = ' ';
                }
            }
            "2" => self.characters.clear(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::on_screen;

    #[test]
    fn a_line_drawn_over_itself_shows_as_last_drawn() {
        let screen = |text: &str| on_screen(text).unwrap_or_else(|| text.to_string());
        assert_eq!(
            screen("Building 1/9\rBuilding 4/9\r\nDone\n"),
            "Building 4/9\nDone\n"
        );
        // A shorter one keeps the rest, unless it erased the line.
        assert_eq!(screen("100 of 200\r200"), "200 of 200");
        assert_eq!(screen("Linking app\r\u{1b}[KDone"), "Done");
        assert_eq!(screen("Linking app\u{1b}[2K\u{1b}[1GDone"), "Done");
        assert_eq!(screen("Linking app\rDone\u{1b}[K"), "Done");
        // A column far past the line makes no room up to it.
        assert_eq!(screen("a\u{1b}[4000000000Gb"), "ab");
    }

    #[test]
    fn colors_links_and_other_escapes_go() {
        let screen = |text: &str| on_screen(text);
        assert_eq!(
            screen("\u{1b}[1;32m✓\u{1b}[0m 12 tests\n\tok \u{1b}(Bnow").as_deref(),
            Some("✓ 12 tests\n\tok now")
        );
        assert_eq!(
            screen("\u{1b}]8;;https://zed.dev\u{1b}\\Zed\u{1b}]8;;\u{7}!").as_deref(),
            Some("Zed!")
        );
        // One cut off takes nothing of the next line.
        assert_eq!(
            screen("a\u{1b}]8;;https://z\nb\u{1b}[3\nc\u{1b}").as_deref(),
            Some("a\nb\nc")
        );
        assert_eq!(screen("plain ✓\n\ttext\n"), None);
    }
}
