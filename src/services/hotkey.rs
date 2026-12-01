// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

impl Modifiers {
    pub fn any(self) -> bool {
        self.ctrl || self.alt || self.shift || self.win
    }

    pub fn to_native(self) -> HOT_KEY_MODIFIERS {
        let mut m = HOT_KEY_MODIFIERS(0);
        if self.alt {
            m |= MOD_ALT;
        }
        if self.ctrl {
            m |= MOD_CONTROL;
        }
        if self.shift {
            m |= MOD_SHIFT;
        }
        if self.win {
            m |= MOD_WIN;
        }
        m
    }
}

pub struct Hotkey {
    id: i32,
    hwnd: Option<HWND>,
    registered: bool,
    pub taken_by_another_app: bool,
}

impl Hotkey {
    pub fn new(id: i32) -> Self {
        Self {
            id,
            hwnd: None,
            registered: false,
            taken_by_another_app: false,
        }
    }

    pub fn attach(&mut self, hwnd: HWND) {
        self.hwnd = Some(hwnd);
    }

    pub fn set(&mut self, text: &str) -> Option<String> {
        self.unregister();
        self.taken_by_another_app = false;
        let hwnd = self.hwnd?;
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let Some((mods, vk)) = parse_hotkey(trimmed) else {
            return Some(format!("\"{trimmed}\" isn't a valid shortcut."));
        };
        let ok = unsafe {
            RegisterHotKey(Some(hwnd), self.id, mods.to_native() | MOD_NOREPEAT, vk).is_ok()
        };
        self.registered = ok;
        self.taken_by_another_app = !ok;
        if ok {
            None
        } else {
            Some(format!(
                "{trimmed} is already used by another app. Pick another shortcut."
            ))
        }
    }

    pub fn unregister(&mut self) {
        if self.registered {
            if let Some(hwnd) = self.hwnd {
                unsafe {
                    let _ = UnregisterHotKey(Some(hwnd), self.id);
                }
            }
            self.registered = false;
        }
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        self.unregister();
    }
}

pub fn format_hotkey(mods: Modifiers, vk: u32) -> String {
    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl".to_string());
    }
    if mods.alt {
        parts.push("Alt".to_string());
    }
    if mods.shift {
        parts.push("Shift".to_string());
    }
    if mods.win {
        parts.push("Win".to_string());
    }
    parts.push(vk_to_name(vk));
    parts.join("+")
}

pub fn parse_hotkey(text: &str) -> Option<(Modifiers, u32)> {
    let mut mods = Modifiers::default();
    let mut vk: Option<u32> = None;
    for raw in text.split('+') {
        let part = raw.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods.ctrl = true,
            "alt" => mods.alt = true,
            "shift" => mods.shift = true,
            "win" | "windows" => mods.win = true,
            _ => {
                vk = name_to_vk(part);
            }
        }
    }
    let key = vk?;
    if !mods.any() {
        return None;
    }
    Some((mods, key))
}

pub fn vk_to_name(vk: u32) -> String {
    match vk {
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0x20 => "Space".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        _ => format!("Key({vk})"),
    }
}

fn name_to_vk(name: &str) -> Option<u32> {
    if name.len() == 1 {
        let c = name.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() {
            return Some(c as u32);
        }
    }
    let upper = name.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=24).contains(&n) {
                return Some(0x6F + n);
            }
        }
    }
    match upper.as_str() {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESC" | "ESCAPE" => Some(0x1B),
        "INS" | "INSERT" => Some(0x2D),
        "DEL" | "DELETE" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PGUP" | "PAGEUP" => Some(0x21),
        "PGDN" | "PAGEDOWN" => Some(0x22),
        "LEFT" => Some(0x25),
        "UP" => Some(0x26),
        "RIGHT" => Some(0x27),
        "DOWN" => Some(0x28),
        _ => None,
    }
}
