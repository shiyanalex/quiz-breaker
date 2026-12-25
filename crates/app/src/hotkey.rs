use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui_kit::Global;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    MultipleKeys(String),
    MissingKey(String),
    UnsupportedKey(String),
    ManagerUnavailable,
    RegisterFailed { spec: String, reason: String },
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HotkeyError::MultipleKeys(spec) => write!(f, "Multiple keys in hotkey: {spec}"),
            HotkeyError::MissingKey(spec) => write!(f, "Missing key in hotkey: {spec}"),
            HotkeyError::UnsupportedKey(key) => write!(f, "Unsupported key: {key}"),
            HotkeyError::ManagerUnavailable => write!(f, "Global hotkey manager unavailable"),
            HotkeyError::RegisterFailed { spec, reason } => {
                write!(f, "Failed to register {spec}: {reason}")
            }
        }
    }
}

impl std::error::Error for HotkeyError {}

pub const PRESET_HOTKEYS: &[(&str, &str)] = &[
    ("Cmd+Shift+Space", "⌘⇧Space"),
    ("Opt+Space", "⌥Space"),
    ("F6", "F6"),
    ("F8", "F8"),
    ("Cmd+Shift+X", "⌘⇧X"),
];

pub fn parse_hotkey(spec: &str) -> Result<HotKey, HotkeyError> {
    let mut mods = Modifiers::empty();
    let mut code: Option<Code> = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "cmd" | "meta" | "super" | "command" => mods |= Modifiers::META,
            "shift" => mods |= Modifiers::SHIFT,
            "opt" | "alt" | "option" => mods |= Modifiers::ALT,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            other => {
                if code.is_some() {
                    return Err(HotkeyError::MultipleKeys(spec.to_string()));
                }
                code = Some(parse_key_code(other)?);
            }
        }
    }

    let key = code.ok_or_else(|| HotkeyError::MissingKey(spec.to_string()))?;
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Ok(HotKey::new(mods_opt, key))
}

fn parse_key_code(name: &str) -> Result<Code, HotkeyError> {
    let code = match name.to_ascii_lowercase().as_str() {
        "space" | " " => Code::Space,
        "enter" | "return" => Code::Enter,
        "tab" => Code::Tab,
        "f1" => Code::F1,
        "f2" => Code::F2,
        "f3" => Code::F3,
        "f4" => Code::F4,
        "f5" => Code::F5,
        "f6" => Code::F6,
        "f7" => Code::F7,
        "f8" => Code::F8,
        "f9" => Code::F9,
        "f10" => Code::F10,
        "f11" => Code::F11,
        "f12" => Code::F12,
        "a" => Code::KeyA,
        "b" => Code::KeyB,
        "c" => Code::KeyC,
        "d" => Code::KeyD,
        "e" => Code::KeyE,
        "f" => Code::KeyF,
        "g" => Code::KeyG,
        "h" => Code::KeyH,
        "i" => Code::KeyI,
        "j" => Code::KeyJ,
        "k" => Code::KeyK,
        "l" => Code::KeyL,
        "m" => Code::KeyM,
        "n" => Code::KeyN,
        "o" => Code::KeyO,
        "p" => Code::KeyP,
        "q" => Code::KeyQ,
        "r" => Code::KeyR,
        "s" => Code::KeyS,
        "t" => Code::KeyT,
        "u" => Code::KeyU,
        "v" => Code::KeyV,
        "w" => Code::KeyW,
        "x" => Code::KeyX,
        "y" => Code::KeyY,
        "z" => Code::KeyZ,
        "0" => Code::Digit0,
        "1" => Code::Digit1,
        "2" => Code::Digit2,
        "3" => Code::Digit3,
        "4" => Code::Digit4,
        "5" => Code::Digit5,
        "6" => Code::Digit6,
        "7" => Code::Digit7,
        "8" => Code::Digit8,
        "9" => Code::Digit9,
        other => return Err(HotkeyError::UnsupportedKey(other.to_string())),
    };
    Ok(code)
}

pub fn format_hotkey_display(spec: &str) -> String {
    let mut ctrl = false;
    let mut opt = false;
    let mut shift = false;
    let mut cmd = false;
    let mut key_part = String::new();

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "opt" | "alt" | "option" => opt = true,
            "shift" => shift = true,
            "cmd" | "meta" | "super" | "command" => cmd = true,
            other => {
                key_part = match other {
                    "space" | " " => "Space".to_string(),
                    "enter" | "return" => "↵".to_string(),
                    "tab" => "Tab".to_string(),
                    s if s.starts_with('f') && s[1..].chars().all(|c| c.is_ascii_digit()) => {
                        s.to_ascii_uppercase()
                    }
                    s => s.to_ascii_uppercase(),
                };
            }
        }
    }

    let mut out = String::new();
    if ctrl {
        out.push('⌃');
    }
    if opt {
        out.push('⌥');
    }
    if shift {
        out.push('⇧');
    }
    if cmd {
        out.push('⌘');
    }
    out.push_str(&key_part);
    if out.is_empty() {
        spec.to_string()
    } else {
        out
    }
}

pub struct HotkeyController {
    manager: Option<GlobalHotKeyManager>,
    current: Option<HotKey>,
    active_id: Arc<AtomicU32>,
}

impl Global for HotkeyController {}

impl HotkeyController {
    pub fn new(initial_spec: &str, tx: async_channel::Sender<()>) -> Self {
        let active_id = Arc::new(AtomicU32::new(0));
        let manager = GlobalHotKeyManager::new().ok();

        let id_for_thread = Arc::clone(&active_id);
        std::thread::spawn(move || {
            let receiver = GlobalHotKeyEvent::receiver();
            while let Ok(ev) = receiver.recv() {
                let expected = id_for_thread.load(Ordering::Relaxed);
                if expected != 0 && ev.id == expected && ev.state == HotKeyState::Pressed {
                    let _ = tx.try_send(());
                }
            }
        });

        let mut controller = Self {
            manager,
            current: None,
            active_id,
        };
        let _ = controller.rebind(initial_spec);
        controller
    }

    pub fn rebind(&mut self, spec: &str) -> Result<(), HotkeyError> {
        let new_hk = parse_hotkey(spec)?;
        let Some(mgr) = &self.manager else {
            return Err(HotkeyError::ManagerUnavailable);
        };
        if let Some(old) = self.current.take() {
            let _ = mgr.unregister(old);
        }
        mgr.register(new_hk).map_err(|e| HotkeyError::RegisterFailed {
            spec: spec.to_string(),
            reason: e.to_string(),
        })?;
        self.active_id.store(new_hk.id(), Ordering::Relaxed);
        self.current = Some(new_hk);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hotkeys() {
        assert!(parse_hotkey("Cmd+Shift+Space").is_ok());
        assert!(parse_hotkey("Opt+Space").is_ok());
        assert!(parse_hotkey("F6").is_ok());
        assert!(parse_hotkey("F8").is_ok());
        assert!(parse_hotkey("Ctrl+Shift+X").is_ok());
        assert!(parse_hotkey("Cmd+Shift").is_err());
        assert!(parse_hotkey("Cmd+UnknownKey").is_err());
    }

    #[test]
    fn formats_hotkeys_for_macos_ui() {
        assert_eq!(format_hotkey_display("Cmd+Shift+Space"), "⇧⌘Space");
        assert_eq!(format_hotkey_display("Opt+Space"), "⌥Space");
        assert_eq!(format_hotkey_display("F6"), "F6");
        assert_eq!(format_hotkey_display("F8"), "F8");
        assert_eq!(format_hotkey_display("Cmd+Shift+X"), "⇧⌘X");
    }
}
