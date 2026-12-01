// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    SRCCOPY,
};

/// Copies a screen rectangle into a reusable top-down 32-bit BGRA DIB for fallback Liquid Glass blur.
pub struct ScreenCapture {
    dc: HDC,
    dib: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    pub width: i32,
    pub height: i32,
}

impl ScreenCapture {
    pub fn new() -> Self {
        Self {
            dc: HDC::default(),
            dib: HBITMAP::default(),
            previous: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            width: 0,
            height: 0,
        }
    }

    pub fn capture(&mut self, x: i32, y: i32, width: i32, height: i32) -> Option<&[u8]> {
        if width <= 0 || height <= 0 {
            return None;
        }
        self.ensure_buffer(width, height);
        if self.bits.is_null() {
            return None;
        }
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return None;
            }
            let ok = BitBlt(
                self.dc,
                0,
                0,
                width,
                height,
                Some(screen),
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            )
            .is_ok();
            let _ = ReleaseDC(None, screen);
            if !ok {
                return None;
            }
            let len = (width as usize) * (height as usize) * 4;
            let slice = std::slice::from_raw_parts_mut(self.bits, len);
            // GDI BitBlt leaves alpha undefined/0 on some surfaces; force opaque 255 for Direct2D premultiplied bitmap.
            for px in slice.chunks_exact_mut(4) {
                px[3] = 255;
            }
            Some(slice)
        }
    }

    fn ensure_buffer(&mut self, width: i32, height: i32) {
        if self.width == width && self.height == height && !self.dib.is_invalid() {
            return;
        }
        self.free();
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return;
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = match CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(h) if !h.is_invalid() && !bits.is_null() => h,
                _ => {
                    let _ = DeleteDC(dc);
                    return;
                }
            };
            let prev = SelectObject(dc, dib.into());
            self.dc = dc;
            self.dib = dib;
            self.previous = prev;
            self.bits = bits as *mut u8;
            self.width = width;
            self.height = height;
        }
    }

    fn free(&mut self) {
        unsafe {
            if !self.dc.is_invalid() {
                if !self.previous.is_invalid() {
                    let _ = SelectObject(self.dc, self.previous);
                }
                let _ = DeleteDC(self.dc);
            }
            if !self.dib.is_invalid() {
                let _ = DeleteObject(self.dib.into());
            }
        }
        self.dc = HDC::default();
        self.dib = HBITMAP::default();
        self.previous = HGDIOBJ::default();
        self.bits = std::ptr::null_mut();
        self.width = 0;
        self.height = 0;
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        self.free();
    }
}
