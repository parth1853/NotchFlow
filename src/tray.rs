// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, WM_APP, WM_LBUTTONDBLCLK,
    WM_RBUTTONUP,
};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;

pub const MENU_SETTINGS: usize = 1001;
pub const MENU_HIDE: usize = 1002;
pub const MENU_HIDE_FLYOUT: usize = 1003;
pub const MENU_STARTUP: usize = 1004;
pub const MENU_EXIT: usize = 1005;

pub enum TrayAction {
    OpenSettings,
    ToggleHide,
    ToggleHideVolumeFlyout,
    ToggleStartup,
    Exit,
}

pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Result<Self, String> {
        let icon = create_pill_icon();
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        nid.hIcon = icon;
        let tip: Vec<u16> = "Disland Rust".encode_utf16().collect();
        let n = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..n].copy_from_slice(&tip[..n]);

        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                if !icon.is_invalid() {
                    let _ = DestroyIcon(icon);
                }
                return Err("Shell_NotifyIconW NIM_ADD failed".into());
            }
        }
        Ok(Self { hwnd, icon })
    }

    pub fn handle_message(
        &self,
        lparam: usize,
        is_hidden: bool,
        hide_flyout: bool,
        startup_enabled: bool,
        toggle_hotkey: &str,
    ) -> Option<TrayAction> {
        let event = (lparam & 0xFFFF) as u32;
        match event {
            WM_LBUTTONDBLCLK => Some(TrayAction::OpenSettings),
            WM_RBUTTONUP => self.show_menu(is_hidden, hide_flyout, startup_enabled, toggle_hotkey),
            _ => None,
        }
    }

    fn show_menu(
        &self,
        is_hidden: bool,
        hide_flyout: bool,
        startup_enabled: bool,
        toggle_hotkey: &str,
    ) -> Option<TrayAction> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let hide_label = if toggle_hotkey.is_empty() {
                "Hide island".to_string()
            } else {
                format!("Hide island\t{toggle_hotkey}")
            };
            let hide_w: Vec<u16> = hide_label.encode_utf16().chain(std::iter::once(0)).collect();

            let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, w!("Settings…"));
            let _ = AppendMenuW(
                menu,
                MF_STRING | if is_hidden { MF_CHECKED } else { MF_UNCHECKED },
                MENU_HIDE,
                windows::core::PCWSTR(hide_w.as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(
                menu,
                MF_STRING | if hide_flyout { MF_CHECKED } else { MF_UNCHECKED },
                MENU_HIDE_FLYOUT,
                w!("Hide Windows volume flyout"),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING | if startup_enabled { MF_CHECKED } else { MF_UNCHECKED },
                MENU_STARTUP,
                w!("Start with Windows"),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
            let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit"));

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
                pt.x,
                pt.y,
                None,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            match cmd.0 as usize {
                MENU_SETTINGS => Some(TrayAction::OpenSettings),
                MENU_HIDE => Some(TrayAction::ToggleHide),
                MENU_HIDE_FLYOUT => Some(TrayAction::ToggleHideVolumeFlyout),
                MENU_STARTUP => Some(TrayAction::ToggleStartup),
                MENU_EXIT => Some(TrayAction::Exit),
                _ => None,
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if !self.icon.is_invalid() {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

/// Draws a distinct 32x32 tray icon (dark rounded pill with cyan-orange accent ring/dot for Disland Rust).
fn create_pill_icon() -> HICON {
    const W: i32 = 32;
    const H: i32 = 32;
    let mut pixels = vec![0u8; (W * H * 4) as usize];

    for y in 0..H {
        for x in 0..W {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            // Pill centered at (16, 16), width 28 (2..30), height 14 (9..23), radius 7
            let dx = (fx - 16.0).abs() - 7.0;
            let dx_clamped = dx.max(0.0);
            let dy = fy - 16.0;
            let dist = (dx_clamped * dx_clamped + dy * dy).sqrt() - 7.0;

            let idx = ((y * W + x) * 4) as usize;
            if dist <= 0.6 {
                let alpha = (0.6 - dist).clamp(0.0, 1.0);
                // Border at dist in [-1.4, 0.6]
                let border = if dist > -1.4 {
                    ((-1.4 - dist).abs() / 1.4).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                // Distinct orange/rust accent dot on left & cyan dot on right
                let d_dot = ((fx - 22.5).powi(2) + (fy - 16.0).powi(2)).sqrt();
                let d_rust = ((fx - 9.5).powi(2) + (fy - 16.0).powi(2)).sqrt();

                let (mut b, mut g, mut r) = (18.0f32, 18.0f32, 18.0f32);
                if border > 0.0 {
                    // Soft cyan-white rim
                    let k = border * 0.85;
                    b = b * (1.0 - k) + 245.0 * k;
                    g = g * (1.0 - k) + 215.0 * k;
                    r = r * (1.0 - k) + 120.0 * k;
                }
                if d_dot < 3.2 {
                    let k = (3.2 - d_dot).clamp(0.0, 1.0);
                    b = b * (1.0 - k) + 255.0 * k;
                    g = g * (1.0 - k) + 210.0 * k;
                    r = r * (1.0 - k) + 100.0 * k;
                }
                if d_rust < 2.6 {
                    let k = (2.6 - d_rust).clamp(0.0, 1.0);
                    b = b * (1.0 - k) + 55.0 * k;
                    g = g * (1.0 - k) + 135.0 * k;
                    r = r * (1.0 - k) + 255.0 * k;
                }

                pixels[idx] = (b * alpha) as u8;
                pixels[idx + 1] = (g * alpha) as u8;
                pixels[idx + 2] = (r * alpha) as u8;
                pixels[idx + 3] = (255.0 * alpha) as u8;
            }
        }
    }

    unsafe {
        let color_bmp = CreateBitmap(W, H, 1, 32, Some(pixels.as_ptr() as *const _));
        let mask_bmp = CreateBitmap(W, H, 1, 1, None);
        let info = ICONINFO {
            fIcon: windows::core::BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
        hicon
    }
}
