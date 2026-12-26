//! Turning a key press captured by the settings window into a [`Hotkey`].

use borderless_core::settings::{Hotkey, canonical_key};

/// Slint reports special keys as private-use characters (see Slint's key codes).
fn special_key(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{0009}' => "Tab",
        '\u{000a}' => "Enter",
        '\u{007f}' => "Delete",
        '\u{0020}' => "Space",
        '\u{F700}' => "Up",
        '\u{F701}' => "Down",
        '\u{F702}' => "Left",
        '\u{F703}' => "Right",
        '\u{F727}' => "Insert",
        '\u{F729}' => "Home",
        '\u{F72B}' => "End",
        '\u{F72C}' => "PageUp",
        '\u{F72D}' => "PageDown",
        '\u{F72F}' => "ScrollLock",
        '\u{F730}' => "Pause",
        c @ '\u{F704}'..='\u{F71B}' => {
            const F: [&str; 24] = [
                "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14",
                "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
            ];
            F[(c as u32 - 0xF704) as usize]
        }
        _ => return None,
    })
}

/// On a US layout, Shift turns digits into symbols; map them back.
fn unshift_digit(c: char) -> Option<char> {
    let i = ")!@#$%^&*(".find(c)?;
    char::from_digit(i as u32, 10)
}

/// Punctuation keys, with what Shift turns them into on a US layout.
fn punctuation(c: char) -> Option<&'static str> {
    const KEYS: [(&str, char); 11] = [
        ("-", '_'),
        ("=", '+'),
        ("[", '{'),
        ("]", '}'),
        ("\\", '|'),
        (";", ':'),
        ("'", '"'),
        ("`", '~'),
        (",", '<'),
        (".", '>'),
        ("/", '?'),
    ];
    KEYS.iter().find(|(k, shifted)| k.starts_with(c) || *shifted == c).map(|(k, _)| *k)
}

/// The key name for a captured key, if it's one a hotkey can use.
pub fn key_name(text: &str) -> Option<&'static str> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    if let Some(name) = special_key(c) {
        return Some(name);
    }
    if let Some(name) = punctuation(c) {
        return Some(name);
    }
    let c = unshift_digit(c).unwrap_or(c);
    if c.is_ascii_alphanumeric() {
        return canonical_key(&c.to_ascii_uppercase().to_string());
    }
    None
}

/// Build a hotkey from a captured key press.
pub fn from_capture(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Hotkey> {
    key_name(text).map(|k| Hotkey::new(ctrl, alt, shift, win, k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_shifted_digits() {
        assert_eq!(key_name("f"), Some("F"));
        assert_eq!(key_name("F"), Some("F"));
        assert_eq!(key_name("7"), Some("7"));
        assert_eq!(key_name("&"), Some("7"));
        assert_eq!(key_name(")"), Some("0"));
        assert_eq!(key_name("!"), Some("1"));
        assert_eq!(key_name("("), Some("9"));
    }

    #[test]
    fn special_keys() {
        assert_eq!(key_name("\u{F704}"), Some("F1"));
        assert_eq!(key_name("\u{F70F}"), Some("F12"));
        assert_eq!(key_name("\u{F71B}"), Some("F24"));
        assert_eq!(key_name("\u{F700}"), Some("Up"));
        assert_eq!(key_name("\u{F701}"), Some("Down"));
        assert_eq!(key_name("\u{F702}"), Some("Left"));
        assert_eq!(key_name("\u{F703}"), Some("Right"));
        assert_eq!(key_name("\u{F727}"), Some("Insert"));
        assert_eq!(key_name("\u{F729}"), Some("Home"));
        assert_eq!(key_name("\u{F72B}"), Some("End"));
        assert_eq!(key_name("\u{F72C}"), Some("PageUp"));
        assert_eq!(key_name("\u{F72D}"), Some("PageDown"));
        assert_eq!(key_name("\u{F72F}"), Some("ScrollLock"));
        assert_eq!(key_name("\u{F730}"), Some("Pause"));
        assert_eq!(key_name("\t"), Some("Tab"));
        assert_eq!(key_name("\n"), Some("Enter"));
        assert_eq!(key_name("\u{007f}"), Some("Delete"));
        assert_eq!(key_name(" "), Some("Space"));
    }

    #[test]
    fn punctuation_keys() {
        for (plain, shifted) in "-=[]\\;'`,./".chars().zip("_+{}|:\"~<>?".chars()) {
            assert_eq!(key_name(&plain.to_string()), Some(plain.to_string().as_str()));
            assert_eq!(key_name(&shifted.to_string()), Some(plain.to_string().as_str()));
        }
    }

    #[test]
    fn unusable_keys() {
        assert_eq!(key_name(""), None);
        assert_eq!(key_name("ab"), None);
        assert_eq!(key_name("é"), None);
        assert_eq!(key_name("\u{F735}"), None, "Menu key");
        assert_eq!(key_name("\u{F71C}"), None, "F25 isn't supported");
    }

    #[test]
    fn capture_builds_a_hotkey() {
        let hk = from_capture("f", true, true, false, false).unwrap();
        assert_eq!(hk.to_string(), "Ctrl+Alt+F");
        let hk = from_capture("\u{F708}", false, false, true, true).unwrap();
        assert_eq!(hk.to_string(), "Shift+Win+F5");
        assert_eq!(from_capture("é", true, false, false, false), None);
    }
}
