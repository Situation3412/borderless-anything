//! Global hotkeys (RegisterHotKey via the `global-hotkey` crate). The manager
//! lives on the UI thread, whose message loop delivers the presses.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use borderless_core::settings::{Action, Binding, Hotkey};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

pub fn code(key: &str) -> Option<Code> {
    use Code::*;
    const LETTERS: [Code; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ,
        KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [Code; 10] =
        [Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9];
    const NUMPAD: [Code; 10] =
        [Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9];
    const FKEYS: [Code; 24] = [
        F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15, F16, F17, F18, F19, F20, F21, F22,
        F23, F24,
    ];
    let b = key.as_bytes();
    Some(match key {
        _ if b.len() == 1 && b[0].is_ascii_uppercase() => LETTERS[(b[0] - b'A') as usize],
        _ if b.len() == 1 && b[0].is_ascii_digit() => DIGITS[(b[0] - b'0') as usize],
        _ if key.starts_with("Num") && key.len() == 4 => NUMPAD[key[3..].parse::<usize>().ok()?],
        _ if key.starts_with('F') && key.len() > 1 => {
            *FKEYS.get(key[1..].parse::<usize>().ok()?.checked_sub(1)?)?
        }
        "NumAdd" => NumpadAdd,
        "NumSubtract" => NumpadSubtract,
        "NumMultiply" => NumpadMultiply,
        "NumDivide" => NumpadDivide,
        "NumDecimal" => NumpadDecimal,
        "-" => Minus,
        "=" => Equal,
        "[" => BracketLeft,
        "]" => BracketRight,
        "\\" => Backslash,
        ";" => Semicolon,
        "'" => Quote,
        "`" => Backquote,
        "," => Comma,
        "." => Period,
        "/" => Slash,
        "Up" => ArrowUp,
        "Down" => ArrowDown,
        "Left" => ArrowLeft,
        "Right" => ArrowRight,
        "Home" => Home,
        "End" => End,
        "PageUp" => PageUp,
        "PageDown" => PageDown,
        "Insert" => Insert,
        "Delete" => Delete,
        "Space" => Space,
        "Enter" => Enter,
        "Tab" => Tab,
        "Backspace" => Backspace,
        "Pause" => Pause,
        "ScrollLock" => ScrollLock,
        _ => return None,
    })
}

pub fn to_hotkey(h: &Hotkey) -> Option<HotKey> {
    let mut m = Modifiers::empty();
    m.set(Modifiers::CONTROL, h.ctrl);
    m.set(Modifiers::ALT, h.alt);
    m.set(Modifiers::SHIFT, h.shift);
    m.set(Modifiers::META, h.win);
    Some(HotKey::new((!m.is_empty()).then_some(m), code(&h.key)?))
}

pub struct Hotkeys {
    manager: GlobalHotKeyManager,
    registered: Vec<HotKey>,
    map: Arc<Mutex<HashMap<u32, Action>>>,
    disabled: bool,
}

impl Hotkeys {
    /// `on_action` runs on the UI thread when a bound hotkey is pressed.
    pub fn new(on_action: impl Fn(Action) + Send + Sync + 'static) -> anyhow::Result<Self> {
        let manager = GlobalHotKeyManager::new()?;
        let map: Arc<Mutex<HashMap<u32, Action>>> = Arc::default();
        let lookup = map.clone();
        let last: Mutex<HashMap<u32, Instant>> = Mutex::default();
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state != HotKeyState::Pressed {
                return;
            }
            // Ignore key repeat while held.
            let now = Instant::now();
            if let Some(t) = last.lock().unwrap().insert(e.id, now)
                && now.duration_since(t).as_millis() < 250
            {
                return;
            }
            let action = lookup.lock().unwrap().get(&e.id).copied();
            if let Some(a) = action {
                on_action(a);
            }
        }));
        let disabled = std::env::var_os("BORDERLESS_NO_HOTKEYS").is_some();
        Ok(Self { manager, registered: Vec::new(), map, disabled })
    }

    /// Register the bindings, replacing the previous ones. Returns the indices
    /// of bindings Windows refused (another app holds the combination).
    pub fn apply(&mut self, bindings: &[Binding]) -> Vec<usize> {
        self.suspend();
        if self.disabled {
            return Vec::new();
        }
        let mut failed = Vec::new();
        let mut map = self.map.lock().unwrap();
        for (i, b) in bindings.iter().enumerate() {
            let Some(hk) = to_hotkey(&b.hotkey) else {
                failed.push(i);
                continue;
            };
            if map.contains_key(&hk.id()) {
                continue; // duplicate; the UI already flags it
            }
            match self.manager.register(hk) {
                Ok(()) => {
                    map.insert(hk.id(), b.action);
                    self.registered.push(hk);
                }
                Err(e) => {
                    tracing::warn!(hotkey = %b.hotkey, error = %e, "couldn't register hotkey");
                    failed.push(i);
                }
            }
        }
        failed
    }

    /// Unregister everything (while a hotkey field is listening).
    pub fn suspend(&mut self) {
        if !self.registered.is_empty() {
            let _ = self.manager.unregister_all(&self.registered);
        }
        self.registered.clear();
        self.map.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use borderless_core::settings::KEY_NAMES;

    #[test]
    fn every_supported_key_has_a_code() {
        for k in KEY_NAMES {
            assert!(code(k).is_some(), "{k}");
        }
        assert_eq!(code("F"), Some(Code::KeyF));
        assert_eq!(code("F1"), Some(Code::F1));
        assert_eq!(code("F24"), Some(Code::F24));
        assert_eq!(code("Num7"), Some(Code::Numpad7));
        assert_eq!(code("7"), Some(Code::Digit7));
        assert_eq!(code("F0"), None);
        assert_eq!(code("F25"), None);
        assert_eq!(code("Nope"), None);
    }

    #[test]
    fn modifiers_map() {
        let hk = to_hotkey(&"Ctrl+Alt+Shift+Win+F".parse().unwrap()).unwrap();
        assert_eq!(
            hk,
            HotKey::new(
                Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::META),
                Code::KeyF
            )
        );
        let plain = to_hotkey(&Hotkey::new(false, false, false, false, "F9")).unwrap();
        assert_eq!(plain, HotKey::new(None, Code::F9));
    }
}
