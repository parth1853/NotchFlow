// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::Rgb;
use crate::services::clipboard;
use crate::ui::d2d::{d2d_color, solid_brush, D2dShared, TextAlign, TextWeight};
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_METRICS,
};
use windows_numerics::Vector2;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_TAB, VK_UP, VK_DOWN,
};

#[derive(Debug, Clone)]
pub struct TextInput {
    pub text: String,
    pub cursor: usize, // byte index on char boundary
    pub anchor: usize, // byte index for selection
    pub multiline: bool,
    pub max_chars: usize,
    pub scroll_y: f32,
    pub focused: bool,
    pub last_blink: Instant,
    undo_stack: Vec<String>,
}

impl TextInput {
    pub fn new(multiline: bool, max_chars: usize) -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            anchor: 0,
            multiline,
            max_chars,
            scroll_y: 0.0,
            focused: false,
            last_blink: Instant::now(),
            undo_stack: Vec::new(),
        }
    }

    pub fn set_text(&mut self, text: String) {
        self.text = text;
        self.cursor = self.text.len();
        self.anchor = self.cursor;
        self.scroll_y = 0.0;
    }

    pub fn clear(&mut self) {
        self.push_undo();
        self.text.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.scroll_y = 0.0;
    }

    fn push_undo(&mut self) {
        if self.undo_stack.last().is_some_and(|s| s == &self.text) {
            return;
        }
        self.undo_stack.push(self.text.clone());
        if self.undo_stack.len() > 40 {
            self.undo_stack.remove(0);
        }
    }

    fn selection_range(&self) -> Option<(usize, usize)> {
        if self.cursor == self.anchor {
            None
        } else {
            Some((self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
        }
    }

    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection_range() else {
            return false;
        };
        self.push_undo();
        self.text.replace_range(a..b, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn insert_str(&mut self, s: &str) {
        self.delete_selection();
        let avail = self.max_chars.saturating_sub(self.text.chars().count());
        if avail == 0 {
            return;
        }
        let clipped: String = s.chars().take(avail).collect();
        if clipped.is_empty() {
            return;
        }
        self.push_undo();
        self.text.insert_str(self.cursor, &clipped);
        self.cursor += clipped.len();
        self.anchor = self.cursor;
        self.last_blink = Instant::now();
    }

    /// Returns `true` if text changed, `Some(true)` on Enter in single-line mode.
    pub fn handle_char(&mut self, ch: char) -> bool {
        if !self.focused {
            return false;
        }
        if ch == '\r' || ch == '\n' {
            if self.multiline {
                self.insert_str("\n");
                return true;
            }
            return false;
        }
        if ch == '\t' {
            if self.multiline {
                self.insert_str("    ");
                return true;
            }
            return false;
        }
        if ch.is_control() {
            return false;
        }
        let mut buf = [0u8; 4];
        self.insert_str(ch.encode_utf8(&mut buf));
        true
    }

    /// Returns `(text_changed, submit_enter)`.
    pub fn handle_keydown(&mut self, vk: u16, hwnd: HWND) -> (bool, bool) {
        if !self.focused {
            return (false, false);
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        self.last_blink = Instant::now();

        if ctrl {
            match vk as u8 {
                b'A' => {
                    self.anchor = 0;
                    self.cursor = self.text.len();
                    return (false, false);
                }
                b'C' => {
                    if let Some((a, b)) = self.selection_range() {
                        clipboard::set_clipboard_text(hwnd, &self.text[a..b]);
                    }
                    return (false, false);
                }
                b'X' => {
                    if let Some((a, b)) = self.selection_range() {
                        clipboard::set_clipboard_text(hwnd, &self.text[a..b]);
                        self.delete_selection();
                        return (true, false);
                    }
                    return (false, false);
                }
                b'V' => {
                    if let Some(pasted) = read_clipboard_text(hwnd) {
                        let clean = if self.multiline {
                            pasted.replace("\r\n", "\n")
                        } else {
                            pasted.replace(['\r', '\n'], " ")
                        };
                        self.insert_str(&clean);
                        return (true, false);
                    }
                    return (false, false);
                }
                b'Z' => {
                    if let Some(prev) = self.undo_stack.pop() {
                        self.text = prev;
                        self.cursor = self.text.len();
                        self.anchor = self.cursor;
                        return (true, false);
                    }
                    return (false, false);
                }
                _ => {}
            }
        }

        if vk == VK_RETURN.0 && !self.multiline {
            return (false, true);
        }
        if vk == VK_TAB.0 && self.multiline {
            self.insert_str("    ");
            return (true, false);
        }

        if vk == VK_BACK.0 {
            if self.delete_selection() {
                return (true, false);
            }
            if self.cursor > 0 {
                let prev = prev_char_boundary(&self.text, self.cursor);
                self.push_undo();
                self.text.replace_range(prev..self.cursor, "");
                self.cursor = prev;
                self.anchor = prev;
                return (true, false);
            }
            return (false, false);
        }

        if vk == VK_DELETE.0 {
            if self.delete_selection() {
                return (true, false);
            }
            if self.cursor < self.text.len() {
                let next = next_char_boundary(&self.text, self.cursor);
                self.push_undo();
                self.text.replace_range(self.cursor..next, "");
                return (true, false);
            }
            return (false, false);
        }

        if vk == VK_LEFT.0 {
            self.cursor = if !shift && self.selection_range().is_some() {
                self.selection_range().unwrap().0
            } else {
                prev_char_boundary(&self.text, self.cursor)
            };
            if !shift {
                self.anchor = self.cursor;
            }
            return (false, false);
        }
        if vk == VK_RIGHT.0 {
            self.cursor = if !shift && self.selection_range().is_some() {
                self.selection_range().unwrap().1
            } else {
                next_char_boundary(&self.text, self.cursor)
            };
            if !shift {
                self.anchor = self.cursor;
            }
            return (false, false);
        }
        if vk == VK_HOME.0 {
            let line_start = self.text[..self.cursor]
                .rfind('\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            self.cursor = if ctrl { 0 } else { line_start };
            if !shift {
                self.anchor = self.cursor;
            }
            return (false, false);
        }
        if vk == VK_END.0 {
            let line_end = self.text[self.cursor..]
                .find('\n')
                .map(|i| self.cursor + i)
                .unwrap_or(self.text.len());
            self.cursor = if ctrl { self.text.len() } else { line_end };
            if !shift {
                self.anchor = self.cursor;
            }
            return (false, false);
        }
        if vk == VK_UP.0 && self.multiline {
            if let Some(ls) = self.text[..self.cursor].rfind('\n') {
                let col = self.text[ls + 1..self.cursor].chars().count();
                let prev_ls = self.text[..ls].rfind('\n').map(|i| i + 1).unwrap_or(0);
                let target_line = &self.text[prev_ls..ls];
                let offset = target_line
                    .char_indices()
                    .nth(col)
                    .map(|(i, _)| i)
                    .unwrap_or(target_line.len());
                self.cursor = prev_ls + offset;
                if !shift {
                    self.anchor = self.cursor;
                }
            }
            return (false, false);
        }
        if vk == VK_DOWN.0 && self.multiline {
            if let Some(nl) = self.text[self.cursor..].find('\n') {
                let line_start = self.text[..self.cursor]
                    .rfind('\n')
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let col = self.text[line_start..self.cursor].chars().count();
                let next_start = self.cursor + nl + 1;
                let next_end = self.text[next_start..]
                    .find('\n')
                    .map(|i| next_start + i)
                    .unwrap_or(self.text.len());
                let next_line = &self.text[next_start..next_end];
                let offset = next_line
                    .char_indices()
                    .nth(col)
                    .map(|(i, _)| i)
                    .unwrap_or(next_line.len());
                self.cursor = next_start + offset;
                if !shift {
                    self.anchor = self.cursor;
                }
            }
            return (false, false);
        }

        (false, false)
    }

    pub fn click_at(
        &mut self,
        shared: &mut D2dShared,
        font: &str,
        font_size: f32,
        rect: D2D_RECT_F,
        px: f32,
        py: f32,
    ) {
        self.focused = true;
        self.last_blink = Instant::now();
        let Some(fmt) = shared.text_format(
            font,
            font_size,
            TextWeight::Normal,
            TextAlign::Left,
            !self.multiline,
            self.multiline,
        ) else {
            return;
        };
        let w = (rect.right - rect.left).max(1.0);
        let h = if self.multiline {
            10000.0
        } else {
            (rect.bottom - rect.top).max(1.0)
        };
        let Some(layout) = shared.create_layout(&self.text, &fmt, w, h, false) else {
            return;
        };
        let mut is_trailing = windows::core::BOOL(0);
        let mut is_inside = windows::core::BOOL(0);
        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
        unsafe {
            if layout
                .HitTestPoint(
                    px - rect.left,
                    py - rect.top + self.scroll_y,
                    &mut is_trailing,
                    &mut is_inside,
                    &mut metrics,
                )
                .is_ok()
            {
                let utf16_pos = metrics.textPosition as usize
                    + if is_trailing.as_bool() {
                        metrics.length as usize
                    } else {
                        0
                    };
                self.cursor = utf16_offset_to_byte(&self.text, utf16_pos);
                self.anchor = self.cursor;
            }
        }
    }

    pub fn draw(
        &mut self,
        dc: &ID2D1DeviceContext,
        shared: &mut D2dShared,
        font: &str,
        font_size: f32,
        rect: D2D_RECT_F,
        placeholder: &str,
        now: Instant,
    ) {
        let Some(fmt) = shared.text_format(
            font,
            font_size,
            TextWeight::Normal,
            TextAlign::Left,
            !self.multiline,
            self.multiline,
        ) else {
            return;
        };
        let w = (rect.right - rect.left).max(1.0);
        let box_h = (rect.bottom - rect.top).max(1.0);
        let layout_h = if self.multiline { 10000.0 } else { box_h };

        if self.text.is_empty() {
            if let Some(layout) = shared.create_layout(placeholder, &fmt, w, box_h, false) {
                if let Some(brush) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.5)) {
                    unsafe {
                        dc.DrawTextLayout(
                            Vector2 {
                                X: rect.left,
                                Y: rect.top,
                            },
                            &layout,
                            &brush,
                            windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        );
                    }
                }
            }
        }

        let Some(layout) = shared.create_layout(&self.text, &fmt, w, layout_h, false) else {
            return;
        };

        unsafe {
            let mut text_metrics = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut text_metrics);

            // Compute caret position for auto-scroll & drawing
            let utf16_cursor = self.text[..self.cursor].encode_utf16().count() as u32;
            let (mut cx, mut cy) = (0.0f32, 0.0f32);
            let mut cm = DWRITE_HIT_TEST_METRICS::default();
            if layout
                .HitTestTextPosition(utf16_cursor, false, &mut cx, &mut cy, &mut cm)
                .is_ok()
            {
                if self.multiline {
                    let caret_h = cm.height.max(font_size + 2.0);
                    if cy - self.scroll_y < 0.0 {
                        self.scroll_y = cy;
                    } else if cy + caret_h - self.scroll_y > box_h {
                        self.scroll_y = cy + caret_h - box_h;
                    }
                    let max_scroll = (text_metrics.height - box_h).max(0.0);
                    self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
                } else {
                    self.scroll_y = 0.0;
                }
            }

            dc.PushAxisAlignedClip(
                &rect,
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );

            // Selection highlight
            if let Some((a, b)) = self.selection_range() {
                let u_a = self.text[..a].encode_utf16().count() as u32;
                let u_len = self.text[a..b].encode_utf16().count() as u32;
                let mut hit_buf = [DWRITE_HIT_TEST_METRICS::default(); 16];
                let mut actual = 0u32;
                if layout
                    .HitTestTextRange(u_a, u_len, 0.0, 0.0, Some(&mut hit_buf), &mut actual)
                    .is_ok()
                {
                    if let Some(sel_brush) = solid_brush(dc, d2d_color(Rgb::new(0x64, 0xD2, 0xFF), 0.35)) {
                        for m in hit_buf.iter().take((actual as usize).min(16)) {
                            dc.FillRectangle(
                                &D2D_RECT_F {
                                    left: rect.left + m.left,
                                    top: rect.top + m.top - self.scroll_y,
                                    right: rect.left + m.left + m.width,
                                    bottom: rect.top + m.top + m.height - self.scroll_y,
                                },
                                &sel_brush,
                            );
                        }
                    }
                }
            }

            if !self.text.is_empty() {
                if let Some(brush) = solid_brush(dc, D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }) {
                    dc.DrawTextLayout(
                        Vector2 {
                            X: rect.left,
                            Y: rect.top - self.scroll_y,
                        },
                        &layout,
                        &brush,
                        windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                }
            }

            // Blinking caret
            if self.focused && ((now.duration_since(self.last_blink).as_millis() / 530) % 2 == 0) {
                if let Some(cb) = solid_brush(dc, D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.95 }) {
                    let ch = cm.height.max(font_size + 2.0);
                    dc.DrawLine(
                        Vector2 {
                            X: rect.left + cx + 0.5,
                            Y: rect.top + cy - self.scroll_y + 1.0,
                        },
                        Vector2 {
                            X: rect.left + cx + 0.5,
                            Y: rect.top + cy - self.scroll_y + ch - 1.0,
                        },
                        &cb,
                        1.4,
                        None,
                    );
                }
            }

            dc.PopAxisAlignedClip();
        }
    }
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    if idx == 0 {
        return 0;
    }
    let mut i = idx - 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    if idx >= s.len() {
        return s.len();
    }
    let mut i = idx + 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn utf16_offset_to_byte(s: &str, utf16_off: usize) -> usize {
    let mut units = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        if units >= utf16_off {
            return byte_idx;
        }
        units += ch.len_utf16();
    }
    s.len()
}

fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_err() {
            return None;
        }
        if OpenClipboard(Some(hwnd)).is_err() {
            return None;
        }
        let mut res = None;
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            let hg = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(hg) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 65536 {
                    len += 1;
                }
                res = Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)));
                let _ = GlobalUnlock(hg);
            }
        }
        let _ = CloseClipboard();
        res
    }
}
