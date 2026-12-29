//! A browser's key events in GPUI's terms: which key was pressed, whatever character the
//! layout or Option made of it, and whether the key is the input method's.

use gpui::{Modifiers, OperatingSystem};

/// The `keyCode` browsers give a key the input method handles.
const INPUT_METHOD_KEY_CODE: u32 = 229;

/// What a DOM keyboard event says of its key.
#[derive(Clone, Copy)]
pub(crate) struct DomKey<'a> {
    /// `event.key`: the character typed, or a named key.
    pub(crate) key: &'a str,
    /// `event.code`: the key's place on the keyboard, named as on a US one.
    pub(crate) code: &'a str,
    /// `event.keyCode`: for a letter or digit, the layout's own one, or the Latin one of a
    /// layout without Latin letters.
    pub(crate) key_code: u32,
    /// Whether AltGr is held, by `getModifierState`.
    pub(crate) alt_graph: bool,
}

/// Whether a key event is the input method's: dispatched as well, the Enter that accepts a word
/// would send the message it's in.
///
/// Browsers on a Mac name the real key while composing, and Safari ends the composition before
/// the Enter that accepted it, which only `keyCode` then tells apart. A dead key has that
/// `keyCode` too, so with Ctrl or Cmd held it's no sign of an input method. A character with Cmd
/// held is a shortcut even while composing, as the native Mac app has it.
pub(crate) fn is_for_input_method(key: DomKey, is_composing: bool, modifiers: &Modifiers) -> bool {
    if is_composing {
        !(modifiers.platform && key.key.chars().count() == 1)
    } else {
        key.key_code == INPUT_METHOD_KEY_CODE && !modifiers.platform && !modifiers.control
    }
}

/// GPUI's name for the key.
pub(crate) fn gpui_key(key: DomKey, modifiers: &Modifiers, os: OperatingSystem) -> String {
    if let Some(unmodified) = key_under_the_character(key, modifiers, os) {
        return unmodified.to_string();
    }
    match key.key {
        "Enter" => "enter".to_string(),
        "Backspace" => "backspace".to_string(),
        "Tab" => "tab".to_string(),
        "Escape" => "escape".to_string(),
        "Delete" => "delete".to_string(),
        " " => "space".to_string(),
        // Option-Space on a Mac. With AltGr it's a character the layout types.
        "\u{a0}" if !types_with_alt_graph(key, modifiers, os) => "space".to_string(),
        "ArrowLeft" => "left".to_string(),
        "ArrowRight" => "right".to_string(),
        "ArrowUp" => "up".to_string(),
        "ArrowDown" => "down".to_string(),
        "Home" => "home".to_string(),
        "End" => "end".to_string(),
        "PageUp" => "pageup".to_string(),
        "PageDown" => "pagedown".to_string(),
        "Insert" => "insert".to_string(),
        "Control" => "control".to_string(),
        "Alt" => "alt".to_string(),
        "Shift" => "shift".to_string(),
        "Meta" => "platform".to_string(),
        "CapsLock" => "capslock".to_string(),
        other => {
            if let Some(rest) = other.strip_prefix('F') {
                if let Ok(number) = rest.parse::<u8>() {
                    if (1..=35).contains(&number) {
                        return format!("f{number}");
                    }
                }
            }
            other.to_lowercase()
        }
    }
}

/// iPadOS keyboards type characters with Option as a Mac's do.
fn is_apple(os: OperatingSystem) -> bool {
    matches!(os, OperatingSystem::Mac | OperatingSystem::Ios)
}

/// Whether AltGr makes the character, which is then text and no shortcut. Windows reports it as
/// Ctrl and Alt. Firefox on a Mac reports Option as AltGr, which is no such thing.
fn types_with_alt_graph(key: DomKey, modifiers: &Modifiers, os: OperatingSystem) -> bool {
    !is_apple(os) && (key.alt_graph || (modifiers.control && modifiers.alt))
}

/// The key a shortcut means where the event names another character: the one Option types on a
/// Mac (Option-B is `∫`, Option-N a dead key), or a letter of a layout with no Latin ones.
/// Native platforms fall back in the same way.
fn key_under_the_character(
    key: DomKey,
    modifiers: &Modifiers,
    os: OperatingSystem,
) -> Option<char> {
    let is_dead = key.key == "Dead";
    if !is_dead && key.key.chars().count() != 1 {
        return None;
    }
    // The space bar's; `gpui_key` names it.
    if matches!(key.key, " " | "\u{a0}") {
        return None;
    }
    let command = modifiers.platform || modifiers.control;
    let types_with_option = is_apple(os) && modifiers.alt;
    let is_shortcut = if types_with_option {
        // Bare Option on an iPad only types: its shortcuts are the ones of other systems, where
        // Alt-Shift-A allows a permission request, and Option-Shift-A is `Å`.
        command || os == OperatingSystem::Mac
    } else {
        (command || modifiers.alt) && !types_with_alt_graph(key, modifiers, os)
    };
    if !is_shortcut {
        return None;
    }

    let shift = modifiers.shift;
    let is_ascii = key.key.is_ascii() && !is_dead;
    match u8::try_from(key.key_code) {
        // Not `code`: Z on a German keyboard is where a US one has Y, and Cmd-Option-Z rejects
        // what Cmd-Option-Y always allows.
        Ok(letter @ b'A'..=b'Z') if !is_ascii || types_with_option => {
            return Some(char::from(letter.to_ascii_lowercase()));
        }
        Ok(digit @ b'0'..=b'9') if !is_ascii || types_with_option => {
            return us_key(char::from(digit), shift);
        }
        _ => {}
    }
    // A plain character is the layout's own.
    if is_ascii {
        return None;
    }
    if let Some(letter) = key.code.strip_prefix("Key") {
        let letter = letter.chars().next()?.to_ascii_lowercase();
        // With no `keyCode` to go by, a place says which letter it is only on a layout without
        // Latin ones. The letters that Latin layouts move aren't guessed for the others.
        let may_be_moved = is_dead || types_with_option;
        return (!may_be_moved || !matches!(letter, 'a' | 'm' | 'q' | 'w' | 'y' | 'z'))
            .then_some(letter);
    }
    let unshifted = match key.code {
        "Minus" => '-',
        "Equal" => '=',
        "BracketLeft" => '[',
        "BracketRight" => ']',
        "Backslash" => '\\',
        "Semicolon" => ';',
        "Quote" => '\'',
        "Backquote" => '`',
        "Comma" => ',',
        "Period" => '.',
        "Slash" => '/',
        code => code.strip_prefix("Digit")?.chars().next()?,
    };
    us_key(unshifted, shift)
}

/// What a digit's or sign's key types on a US keyboard. GPUI names such keys by the shifted
/// character.
fn us_key(unshifted: char, shift: bool) -> Option<char> {
    const UNSHIFTED: &str = "1234567890-=[]\\;'`,./";
    const SHIFTED: &str = "!@#$%^&*()_+{}|:\"~<>?";
    if !shift {
        return Some(unshifted);
    }
    UNSHIFTED
        .chars()
        .zip(SHIFTED.chars())
        .find_map(|(plain, shifted)| (plain == unshifted).then_some(shifted))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: Modifiers = Modifiers {
        control: false,
        alt: false,
        shift: false,
        platform: true,
        function: false,
    };
    const CTRL: Modifiers = Modifiers {
        control: true,
        platform: false,
        ..CMD
    };
    const ALT: Modifiers = Modifiers {
        alt: true,
        platform: false,
        ..CMD
    };
    const CMD_ALT: Modifiers = Modifiers { alt: true, ..CMD };
    const CTRL_ALT: Modifiers = Modifiers { alt: true, ..CTRL };

    fn dom_key<'a>(key: &'a str, code: &'a str, key_code: u32) -> DomKey<'a> {
        DomKey {
            key,
            code,
            key_code,
            alt_graph: false,
        }
    }

    fn shifted(modifiers: Modifiers) -> Modifiers {
        Modifiers {
            shift: true,
            ..modifiers
        }
    }

    #[test]
    fn option_shortcuts_name_the_key_on_a_mac() {
        let mac = OperatingSystem::Mac;
        for (key, code, key_code, name) in [
            ("∫", "KeyB", 66, "b"),
            ("Dead", "KeyN", 78, "n"),
            // Some browsers give a dead key the input method's code.
            ("Dead", "KeyN", 229, "n"),
            ("˜", "KeyN", 78, "n"),
            ("÷", "Slash", 191, "/"),
            ("¡", "Digit1", 49, "1"),
        ] {
            assert_eq!(gpui_key(dom_key(key, code, key_code), &CMD_ALT, mac), name);
        }
        assert_eq!(gpui_key(dom_key("∫", "KeyB", 66), &ALT, mac), "b");
        assert_eq!(gpui_key(dom_key("\u{a0}", "Space", 32), &ALT, mac), "space");
        assert_eq!(gpui_key(dom_key("ı", "KeyB", 66), &shifted(ALT), mac), "b");
        // Firefox on a Mac reports Option as AltGr.
        let firefox = DomKey {
            alt_graph: true,
            ..dom_key("∫", "KeyB", 66)
        };
        assert_eq!(gpui_key(firefox, &CMD_ALT, mac), "b");
    }

    #[test]
    fn reject_never_becomes_always_allow_on_other_latin_layouts() {
        let mac = OperatingSystem::Mac;
        // German: Z is where a US keyboard has Y, and the other way round.
        assert_eq!(gpui_key(dom_key("Ω", "KeyY", 90), &CMD_ALT, mac), "z");
        assert_eq!(gpui_key(dom_key("¥", "KeyZ", 89), &CMD_ALT, mac), "y");
        // French: Z is where a US keyboard has W.
        assert_eq!(gpui_key(dom_key("Â", "KeyW", 90), &CMD_ALT, mac), "z");
        // With no letter of the layout's own, the place isn't taken for one.
        assert_ne!(gpui_key(dom_key("Ω", "KeyY", 229), &CMD_ALT, mac), "y");
        assert_ne!(gpui_key(dom_key("Dead", "KeyY", 0), &CMD_ALT, mac), "y");
    }

    #[test]
    fn a_layout_without_latin_letters_keeps_its_shortcuts() {
        let linux = OperatingSystem::Linux;
        assert_eq!(gpui_key(dom_key("с", "KeyC", 67), &CTRL, linux), "c");
        assert_eq!(
            gpui_key(dom_key("С", "KeyC", 67), &shifted(CTRL), linux),
            "c"
        );
        assert_eq!(gpui_key(dom_key("и", "KeyB", 66), &ALT, linux), "b");
        assert_eq!(gpui_key(dom_key("н", "KeyY", 0), &CTRL, linux), "y");
        assert_eq!(gpui_key(dom_key("б", "Comma", 188), &CTRL, linux), ",");
        assert_eq!(
            gpui_key(dom_key("Б", "Comma", 188), &shifted(CTRL), linux),
            "<"
        );
        assert_eq!(
            gpui_key(dom_key("№", "Digit3", 51), &shifted(CTRL), linux),
            "#"
        );
        let mac = OperatingSystem::Mac;
        assert_eq!(gpui_key(dom_key("с", "KeyC", 67), &CMD, mac), "c");
    }

    #[test]
    fn typed_characters_keep_their_names() {
        let none = Modifiers::none();
        let linux = OperatingSystem::Linux;
        let windows = OperatingSystem::Windows;
        assert_eq!(gpui_key(dom_key("с", "KeyC", 67), &none, linux), "с");
        assert_eq!(gpui_key(dom_key("A", "KeyQ", 65), &CTRL, linux), "a");
        // AltGr, which Windows reports as Ctrl and Alt.
        assert_eq!(gpui_key(dom_key("€", "KeyE", 69), &CTRL_ALT, windows), "€");
        let alt_graph = DomKey {
            alt_graph: true,
            ..dom_key("ę", "KeyE", 69)
        };
        assert_eq!(gpui_key(alt_graph, &ALT, linux), "ę");
        // Bare Option on an iPad types, where Alt-Shift-A would allow a request.
        let ipad = OperatingSystem::Ios;
        assert_eq!(gpui_key(dom_key("Å", "KeyA", 65), &shifted(ALT), ipad), "å");
        assert_eq!(gpui_key(dom_key("∫", "KeyB", 66), &CMD_ALT, ipad), "b");
        // The layout's own plain character isn't second-guessed.
        assert_eq!(gpui_key(dom_key("/", "Digit7", 55), &CTRL, linux), "/");
        assert_eq!(gpui_key(dom_key("F5", "F5", 116), &CTRL, linux), "f5");
        assert_eq!(
            gpui_key(dom_key("Enter", "Enter", 13), &ALT, linux),
            "enter"
        );
    }

    #[test]
    fn keys_of_a_composition_are_the_input_methods() {
        let none = Modifiers::none();
        let enter = dom_key("Enter", "Enter", 13);
        assert!(!is_for_input_method(enter, false, &none));
        assert!(is_for_input_method(enter, true, &none));
        assert!(is_for_input_method(enter, true, &CMD));
        // Safari's Enter after the composition it ended.
        let accepting = dom_key("Enter", "Enter", 229);
        assert!(is_for_input_method(accepting, false, &none));
        let escape = dom_key("Escape", "Escape", 27);
        assert!(is_for_input_method(escape, true, &none));

        let dead = dom_key("Dead", "KeyN", 229);
        assert!(is_for_input_method(dead, false, &ALT));
        assert!(!is_for_input_method(dead, false, &CMD_ALT));
        assert!(!is_for_input_method(dom_key("b", "KeyB", 66), true, &CMD));
    }
}
