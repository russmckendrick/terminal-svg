//! Named keys to the bytes a terminal sends for them.

use anyhow::Result;

/// Encode one key name, e.g. `Enter`, `Down`, `Ctrl+C`, `Alt+b`, `F5`, or a
/// single character. `app_cursor` is the terminal's application cursor mode,
/// which full-screen programs switch on and which changes the arrow keys.
pub fn encode(name: &str, app_cursor: bool) -> Result<Vec<u8>> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Ok(c.to_string().into_bytes());
    }

    let lower = name.trim().to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("ctrl+")
        .or_else(|| lower.strip_prefix("ctrl-"))
        .or_else(|| lower.strip_prefix("c-"))
    {
        return control(rest)
            .or_else(|| special(rest, modifier(false, false, true), app_cursor))
            .ok_or_else(|| unknown(name));
    }
    if lower.starts_with("alt+") || lower.starts_with("alt-") {
        // Alt keeps the case of its letter: Alt+B and Alt+b differ.
        let mut bytes = vec![0x1b];
        bytes.extend(encode(&name.trim()[4..], app_cursor)?);
        return Ok(bytes);
    }

    let (modifier, key) = match lower.strip_prefix("shift+") {
        Some(key) => (Some(2), key),
        None => (None, lower.as_str()),
    };
    if (modifier, key) == (Some(2), "tab") || key == "backtab" {
        return Ok(b"\x1b[Z".to_vec());
    }
    special(key, modifier, app_cursor).ok_or_else(|| unknown(name))
}

/// Shift, Alt and Ctrl held with a key that isn't a character, in the form
/// xterm sends: 1 plus 1, 2 and 4 for each. None when none is held.
pub fn modifier(shift: bool, alt: bool, control: bool) -> Option<u8> {
    let sum = shift as u8 + 2 * alt as u8 + 4 * control as u8;
    (sum > 0).then_some(1 + sum)
}

/// Encode a key that isn't a character, by its lowercase name.
pub fn special(key: &str, modifier: Option<u8>, app_cursor: bool) -> Option<Vec<u8>> {
    let cursor = |c: char| match modifier {
        Some(m) => format!("\x1b[1;{m}{c}"),
        None if app_cursor => format!("\x1bO{c}"),
        None => format!("\x1b[{c}"),
    };
    let numbered = |n: u8| match modifier {
        Some(m) => format!("\x1b[{n};{m}~"),
        None => format!("\x1b[{n}~"),
    };
    let function = |c: char| match modifier {
        Some(m) => format!("\x1b[1;{m}{c}"),
        None => format!("\x1bO{c}"),
    };
    Some(
        match key {
            "enter" | "return" => "\r".to_string(),
            "tab" => "\t".into(),
            "escape" | "esc" => "\x1b".into(),
            "space" => " ".into(),
            "backspace" => "\x7f".into(),
            "insert" => numbered(2),
            "delete" => numbered(3),
            "pageup" => numbered(5),
            "pagedown" => numbered(6),
            "up" => cursor('A'),
            "down" => cursor('B'),
            "right" => cursor('C'),
            "left" => cursor('D'),
            "home" => cursor('H'),
            "end" => cursor('F'),
            "f1" => function('P'),
            "f2" => function('Q'),
            "f3" => function('R'),
            "f4" => function('S'),
            "f5" => numbered(15),
            "f6" => numbered(17),
            "f7" => numbered(18),
            "f8" => numbered(19),
            "f9" => numbered(20),
            "f10" => numbered(21),
            "f11" => numbered(23),
            "f12" => numbered(24),
            _ => return None,
        }
        .into_bytes(),
    )
}

/// The control character for a key, by its lowercase name.
pub fn control(key: &str) -> Option<Vec<u8>> {
    let mut chars = key.chars();
    let byte = match (key, chars.next(), chars.next()) {
        ("space" | "@", ..) => 0,
        (_, Some(c @ 'a'..='z'), None) => c as u8 - b'a' + 1,
        (_, Some('['), None) => 0x1b,
        (_, Some('\\'), None) => 0x1c,
        (_, Some(']'), None) => 0x1d,
        (_, Some('^'), None) => 0x1e,
        (_, Some('_'), None) => 0x1f,
        _ => return None,
    };
    Some(vec![byte])
}

fn unknown(name: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "unknown key {name:?} (use a single character, Enter, Tab, Escape, Space, Backspace, \
         Delete, Up, Down, Left, Right, Home, End, PageUp, PageDown, F1-F12, Ctrl+X or Alt+X)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Vec<u8> {
        encode(name, false).unwrap()
    }

    #[test]
    fn named_keys_encode() {
        assert_eq!(key("Enter"), b"\r");
        assert_eq!(key("escape"), b"\x1b");
        assert_eq!(key("Shift+Tab"), b"\x1b[Z");
        assert_eq!(key("F5"), b"\x1b[15~");
        assert_eq!(key("q"), b"q");
        assert_eq!(key("é"), "é".as_bytes());
    }

    #[test]
    fn modifiers_encode() {
        assert_eq!(key("Ctrl+C"), [3]);
        assert_eq!(key("ctrl-d"), [4]);
        assert_eq!(key("Ctrl+Space"), [0]);
        assert_eq!(key("Alt+b"), b"\x1bb");
        assert_eq!(key("Alt+B"), b"\x1bB");
    }

    #[test]
    fn arrows_follow_application_mode() {
        assert_eq!(encode("Up", false).unwrap(), b"\x1b[A");
        assert_eq!(encode("Up", true).unwrap(), b"\x1bOA");
    }

    #[test]
    fn modified_cursor_keys_use_xterm_numbers() {
        assert_eq!(key("Shift+Up"), b"\x1b[1;2A");
        assert_eq!(key("Ctrl+Right"), b"\x1b[1;5C");
        assert_eq!(key("Shift+F5"), b"\x1b[15;2~");
        assert_eq!(modifier(true, true, false), Some(4));
        // A modifier always uses the long form, whatever the cursor mode.
        assert_eq!(encode("Shift+Up", true).unwrap(), b"\x1b[1;2A");
    }

    #[test]
    fn unknown_keys_explain_themselves() {
        let err = encode("Hyper+Q", false).unwrap_err().to_string();
        assert!(err.contains("Hyper+Q") && err.contains("PageDown"), "{err}");
        assert!(encode("Ctrl+Nope", false).is_err());
    }
}
