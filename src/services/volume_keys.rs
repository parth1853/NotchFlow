// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK,
    KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_SYSKEYDOWN,
};

pub const WM_APP_VOLUME_KEY: u32 = WM_APP + 22;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

pub struct VolumeKeyHook {
    enabled: bool,
}

impl VolumeKeyHook {
    pub fn new(hwnd: HWND) -> Self {
        TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        Self { enabled: false }
    }

    pub fn set_enabled(&mut self, enable: bool) {
        if enable == self.enabled {
            return;
        }
        if enable {
            unsafe {
                let hmod = GetModuleHandleW(None).unwrap_or_default();
                if let Ok(hhook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_proc), Some(hmod.into()), 0)
                {
                    HOOK_HANDLE.store(hhook.0 as isize, Ordering::SeqCst);
                    self.enabled = true;
                }
            }
        } else {
            let h = HOOK_HANDLE.swap(0, Ordering::SeqCst);
            if h != 0 {
                unsafe {
                    let _ = UnhookWindowsHookEx(HHOOK(h as *mut _));
                }
            }
            self.enabled = false;
        }
    }
}

impl Drop for VolumeKeyHook {
    fn drop(&mut self) {
        self.set_enabled(false);
        TARGET_HWND.store(0, Ordering::SeqCst);
    }
}

unsafe extern "system" fn ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && !lparam.0 == 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode as u16;
        if vk == VK_VOLUME_MUTE.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_UP.0 {
            let msg = wparam.0 as u32;
            if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                let target = TARGET_HWND.load(Ordering::SeqCst);
                if target != 0 {
                    let _ = PostMessageW(
                        Some(HWND(target as *mut _)),
                        WM_APP_VOLUME_KEY,
                        WPARAM(vk as usize),
                        LPARAM(0),
                    );
                }
            }
            return LRESULT(1);
        }
    }
    let h = HOOK_HANDLE.load(Ordering::SeqCst);
    CallNextHookEx(Some(HHOOK(h as *mut _)), code, wparam, lparam)
}
