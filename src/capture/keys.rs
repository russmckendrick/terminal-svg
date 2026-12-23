//! Named keys to the bytes a terminal sends for them.

use anyhow::{Result, bail};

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
        return control(rest).ok_or_else(|| unknown(name));
    }
    if lower.starts_with("alt+") || lower.starts_with("alt-") {
        // Alt keeps the case of its letter: Alt+B and Alt+b differ.
        let mut bytes = vec![0x1b];
        bytes.extend(encode(&name.trim()[4..], app_cursor)?);
        return Ok(bytes);
    }

    let arrow = |c: char| format!("\x1b{}{c}", if app_cursor { 'O' } else { '[' });
    let text = match lower.as_str() {
        "enter" | "return" => "\r".to_string(),
        "tab" => "\t".into(),
        "shift+tab" | "backtab" => "\x1b[Z".into(),
        "escape" | "esc" => "\x1b".into(),
        "space" => " ".into(),
        "backspace" => "\x7f".into(),
        "delete" => "\x1b[3~".into(),
        "insert" => "\x1b[2~".into(),
        "up" => arrow('A'),
        "down" => arrow('B'),
        "right" => arrow('C'),
        "left" => arrow('D'),
        "home" => arrow('H'),
        "end" => arrow('F'),
        "pageup" => "\x1b[5~".into(),
        "pagedown" => "\x1b[6~".into(),
        "f1" => "\x1bOP".into(),
        "f2" => "\x1bOQ".into(),
        "f3" => "\x1bOR".into(),
        "f4" => "\x1bOS".into(),
        "f5" => "\x1b[15~".into(),
        "f6" => "\x1b[17~".into(),
        "f7" => "\x1b[18~".into(),
        "f8" => "\x1b[19~".into(),
        "f9" => "\x1b[20~".into(),
        "f10" => "\x1b[21~".into(),
        "f11" => "\x1b[23~".into(),
        "f12" => "\x1b[24~".into(),
        _ => bail!(unknown(name)),
    };
    Ok(text.into_bytes())
}

fn control(key: &str) -> Option<Vec<u8>> {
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
    fn unknown_keys_explain_themselves() {
        let err = encode("Hyper+Q", false).unwrap_err().to_string();
        assert!(err.contains("Hyper+Q") && err.contains("PageDown"), "{err}");
        assert!(encode("Ctrl+Enter", false).is_err());
    }
}
