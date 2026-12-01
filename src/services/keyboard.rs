// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::services::hotkey::Modifiers;
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, VK_CAPITAL, VK_CONTROL, VK_INSERT, VK_LWIN, VK_MENU,
    VK_NUMLOCK, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEKEYBOARD,
};

const RI_KEY_BREAK: u16 = 1;
const RI_KEY_E0: u16 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockKey {
    CapsLock,
    NumLock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardEvent {
    LockToggled(LockKey, bool),
    PasteShortcut,
    ShortcutPressed,
}

pub struct KeyboardWatcher {
    hwnd: Option<HWND>,
    registered: bool,
    paste_key_down: bool,
    shortcut_key_down: bool,
    pub lock_keys_enabled: bool,
    pub paste_enabled: bool,
    pub shortcut: Option<(Modifiers, u32)>,
    modifiers_held: HashMap<u32, Instant>,
}

impl KeyboardWatcher {
    pub fn new() -> Self {
        Self {
            hwnd: None,
            registered: false,
            paste_key_down: false,
            shortcut_key_down: false,
            lock_keys_enabled: false,
            paste_enabled: false,
            shortcut: None,
            modifiers_held: HashMap::new(),
        }
    }

    pub fn attach(&mut self, hwnd: HWND) {
        self.hwnd = Some(hwnd);
        self.update();
    }

    pub fn update(&mut self) {
        let want = self.lock_keys_enabled || self.paste_enabled || self.shortcut.is_some();
        let Some(hwnd) = self.hwnd else {
            return;
        };
        if want == self.registered {
            return;
        }
        let device = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x06,
            dwFlags: if want { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if want { hwnd } else { HWND::default() },
        };
        if unsafe {
            RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32)
        }
        .is_ok()
        {
            self.registered = want;
        }
    }

    pub fn handle_wm_input(&mut self, lparam: isize) -> Vec<KeyboardEvent> {
        let mut events = Vec::new();
        if !self.registered {
            return events;
        }
        let mut raw = RAWINPUT::default();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let copied = unsafe {
            GetRawInputData(
                HRAWINPUT(lparam as *mut _),
                RID_INPUT,
                Some(&mut raw as *mut RAWINPUT as *mut _),
                &mut size,
                std::mem::size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if copied == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
            return events;
        }

        let kb = unsafe { raw.data.keyboard };
        let vk = kb.VKey as u32;
        let released = (kb.Flags & RI_KEY_BREAK) != 0;
        self.track_modifier(vk, kb.Flags, kb.MakeCode, released);

        if let Some((mods, target_vk)) = self.shortcut {
            if vk == target_vk {
                let fire = if released {
                    let f = !self.shortcut_key_down;
                    self.shortcut_key_down = false;
                    f
                } else if !self.shortcut_key_down {
                    self.shortcut_key_down = true;
                    true
                } else {
                    false
                };
                if fire && self.modifiers_down() == mods {
                    events.push(KeyboardEvent::ShortcutPressed);
                }
            }
        }

        if self.lock_keys_enabled && released && (vk == VK_CAPITAL.0 as u32 || vk == VK_NUMLOCK.0 as u32) {
            let key = if vk == VK_CAPITAL.0 as u32 {
                LockKey::CapsLock
            } else {
                LockKey::NumLock
            };
            let on = unsafe { (GetKeyState(vk as i32) & 1) != 0 };
            events.push(KeyboardEvent::LockToggled(key, on));
        } else if self.paste_enabled && (vk == VK_V.0 as u32 || vk == VK_INSERT.0 as u32) {
            if released {
                self.paste_key_down = false;
            } else if !self.paste_key_down {
                self.paste_key_down = true;
                let down = |k: i32| unsafe { GetAsyncKeyState(k) < 0 };
                let paste = if vk == VK_V.0 as u32 {
                    down(VK_CONTROL.0 as i32)
                        && !down(VK_MENU.0 as i32)
                        && !down(VK_SHIFT.0 as i32)
                } else {
                    down(VK_SHIFT.0 as i32)
                        && !down(VK_CONTROL.0 as i32)
                        && !down(VK_MENU.0 as i32)
                };
                if paste {
                    events.push(KeyboardEvent::PasteShortcut);
                }
            }
        }

        events
    }

    fn track_modifier(&mut self, vk: u32, flags: u16, make_code: u16, released: bool) {
        if vk != VK_CONTROL.0 as u32
            && vk != VK_MENU.0 as u32
            && vk != VK_SHIFT.0 as u32
            && vk != VK_LWIN.0 as u32
            && vk != VK_RWIN.0 as u32
        {
            return;
        }
        let e0 = if (flags & RI_KEY_E0) != 0 { 1u32 << 8 } else { 0 };
        let id = (vk << 16) | e0 | (make_code as u32);
        if released {
            self.modifiers_held.remove(&id);
        } else {
            self.modifiers_held.entry(id).or_insert_with(Instant::now);
        }
    }

    fn modifiers_down(&self) -> Modifiers {
        let now = Instant::now();
        let mut m = Modifiers::default();
        for (&id, &pressed) in &self.modifiers_held {
            let vk = (id >> 16) as i32;
            if now.duration_since(pressed).as_millis() > 500
                && unsafe { GetAsyncKeyState(vk) >= 0 }
            {
                continue;
            }
            if vk == VK_CONTROL.0 as i32 {
                m.ctrl = true;
            } else if vk == VK_MENU.0 as i32 {
                m.alt = true;
            } else if vk == VK_SHIFT.0 as i32 {
                m.shift = true;
            } else {
                m.win = true;
            }
        }
        m
    }
}

impl Drop for KeyboardWatcher {
    fn drop(&mut self) {
        self.lock_keys_enabled = false;
        self.paste_enabled = false;
        self.shortcut = None;
        self.update();
    }
}
