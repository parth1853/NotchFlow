// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, CountClipboardFormats, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_BITMAP, CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardKind {
    Text,
    Image,
    Files,
    Other,
}

#[derive(Debug, Clone)]
pub struct ClipboardEvent {
    pub kind: ClipboardKind,
    pub preview: Option<String>,
}

pub struct ClipboardWatcher {
    hwnd: Option<HWND>,
    listening: bool,
    exclude_format: u32,
    pending_read_at: Option<Instant>,
    pub enabled: bool,
    pub read_text: bool,
}

impl ClipboardWatcher {
    pub fn new() -> Self {
        let exclude_format =
            unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
        Self {
            hwnd: None,
            listening: false,
            exclude_format,
            pending_read_at: None,
            enabled: false,
            read_text: true,
        }
    }

    pub fn attach(&mut self, hwnd: HWND) {
        self.hwnd = Some(hwnd);
        self.update();
    }

    pub fn update(&mut self) {
        let Some(hwnd) = self.hwnd else {
            return;
        };
        if self.enabled == self.listening {
            return;
        }
        let ok = unsafe {
            if self.enabled {
                AddClipboardFormatListener(hwnd).is_ok()
            } else {
                RemoveClipboardFormatListener(hwnd).is_ok()
            }
        };
        if ok {
            self.listening = self.enabled;
        }
    }

    pub fn on_clipboard_update(&mut self) {
        if self.listening {
            self.pending_read_at = Some(Instant::now() + Duration::from_millis(120));
        }
    }

    pub fn poll_settled(&mut self, now: Instant) -> Option<ClipboardEvent> {
        let due = self.pending_read_at?;
        if now < due {
            return None;
        }
        self.pending_read_at = None;
        self.read_clipboard()
    }

    fn read_clipboard(&self) -> Option<ClipboardEvent> {
        unsafe {
            if self.exclude_format != 0 && IsClipboardFormatAvailable(self.exclude_format).is_ok() {
                return None;
            }
            if OpenClipboard(self.hwnd).is_err() {
                return None;
            }
            let evt = self.read_open_clipboard();
            let _ = CloseClipboard();
            evt
        }
    }

    unsafe fn read_open_clipboard(&self) -> Option<ClipboardEvent> {
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() {
            if let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) {
                let hdrop = HDROP(handle.0 as *mut _);
                let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                let preview = if count == 1 {
                    let len = DragQueryFileW(hdrop, 0, None);
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, 0, Some(&mut buf));
                    let path_str = String::from_utf16_lossy(&buf[..len as usize]);
                    let name = Path::new(path_str.trim_end_matches('\\'))
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&path_str)
                        .to_string();
                    Some(name)
                } else {
                    Some(format!("{count} items"))
                };
                return Some(ClipboardEvent {
                    kind: ClipboardKind::Files,
                    preview,
                });
            }
        }
        if IsClipboardFormatAvailable(CF_BITMAP.0 as u32).is_ok()
            || IsClipboardFormatAvailable(CF_DIB.0 as u32).is_ok()
        {
            return Some(ClipboardEvent {
                kind: ClipboardKind::Image,
                preview: None,
            });
        }
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() {
            let mut preview = None;
            if let Ok(handle) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
                let hglobal = windows::Win32::Foundation::HGLOBAL(handle.0);
                let ptr = GlobalLock(hglobal) as *const u16;
                if !ptr.is_null() {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 && len < 4096 {
                        len += 1;
                    }
                    let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                    let _ = GlobalUnlock(hglobal);
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        return None;
                    }
                    if self.read_text {
                        let first_line = trimmed.lines().next().unwrap_or("").trim();
                        let mut p: String = first_line.chars().take(60).collect();
                        if first_line.chars().count() > 60 {
                            p.push('…');
                        }
                        preview = Some(p);
                    }
                }
            }
            return Some(ClipboardEvent {
                kind: ClipboardKind::Text,
                preview,
            });
        }
        if CountClipboardFormats() > 0 {
            return Some(ClipboardEvent {
                kind: ClipboardKind::Other,
                preview: None,
            });
        }
        None
    }
}

impl Drop for ClipboardWatcher {
    fn drop(&mut self) {
        self.enabled = false;
        self.update();
    }
}

pub fn set_clipboard_text(hwnd: HWND, text: &str) -> bool {
    use windows::Win32::System::DataExchange::{EmptyClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GMEM_MOVEABLE};
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
            let _ = CloseClipboard();
            return false;
        };
        let dst = GlobalLock(hmem) as *mut u16;
        if !dst.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(hmem);
            let ok = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hmem.0))).is_ok();
            let _ = CloseClipboard();
            return ok;
        }
        let _ = CloseClipboard();
        false
    }
}
