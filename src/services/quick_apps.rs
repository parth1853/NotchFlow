// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::services::artwork::DecodedFrame;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItemImageFactory,
    SHCreateItemFromParsingName, ShellExecuteW, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
}

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<DecodedFrame>>>>> = OnceLock::new();
static NAME_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

const STANDARD_SIZES: [i32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

pub fn snap_size(pixels: f64) -> i32 {
    let mut best = 32;
    let mut best_diff = f64::MAX;
    for s in STANDARD_SIZES {
        let diff = (s as f64 - pixels).abs();
        if diff < best_diff {
            best_diff = diff;
            best = s;
        }
    }
    if best_diff <= 1.5 {
        best
    } else {
        pixels.round() as i32
    }
}

pub fn list_installed_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None)
        {
            if let Ok(enum_items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems)
            {
                let mut batch: [Option<IShellItem>; 16] = Default::default();
                let mut fetched = 0u32;
                while enum_items.Next(&mut batch, Some(&mut fetched)).is_ok() && fetched > 0 {
                    for slot in batch.iter_mut().take(fetched as usize) {
                        if let Some(item) = slot.take() {
                            let name = item
                                .GetDisplayName(SIGDN_NORMALDISPLAY)
                                .ok()
                                .map(|p| {
                                    let s = p.to_string().unwrap_or_default();
                                    CoTaskMemFree(Some(p.0 as *const _));
                                    s
                                })
                                .unwrap_or_default();
                            let id = item
                                .GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)
                                .ok()
                                .map(|p| {
                                    let s = p.to_string().unwrap_or_default();
                                    CoTaskMemFree(Some(p.0 as *const _));
                                    s
                                })
                                .unwrap_or_default();
                            if !name.trim().is_empty() && !id.trim().is_empty() {
                                apps.push(InstalledApp { id, name });
                            }
                        }
                    }
                    fetched = 0;
                }
            }
        }
        if need_uninit {
            CoUninitialize();
        }
    }
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

pub fn get_name(id: &str) -> Option<String> {
    let cache = NAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = cache.lock() {
        if let Some(v) = g.get(id) {
            return v.clone();
        }
    }
    let path_w = apps_folder_w(id);
    let name = unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(path_w.as_ptr()), None)
            .ok()
            .and_then(|item| item.GetDisplayName(SIGDN_NORMALDISPLAY).ok())
            .map(|p| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            });
        if need_uninit {
            CoUninitialize();
        }
        res
    };
    if let Ok(mut g) = cache.lock() {
        g.insert(id.to_string(), name.clone());
    }
    name
}

pub fn get_icon(id: &str, size: i32) -> Option<Arc<DecodedFrame>> {
    let key = format!("{size}|{id}");
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(g) = cache.lock() {
        if let Some(v) = g.get(&key) {
            return v.clone();
        }
    }
    let frame = load_app_icon(id, size).map(Arc::new);
    if let Ok(mut g) = cache.lock() {
        g.insert(key, frame.clone());
    }
    frame
}

pub fn get_file_image(path: &str, size: i32) -> Option<Arc<DecodedFrame>> {
    let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let request = STANDARD_SIZES
        .iter()
        .copied()
        .find(|&s| s >= size)
        .unwrap_or(256);
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
            PCWSTR(path_w.as_ptr()),
            None,
        )
        .ok()
        .and_then(|factory| {
            let hbm = factory
                .GetImage(
                    SIZE {
                        cx: request,
                        cy: request,
                    },
                    SIIGBF_RESIZETOFIT,
                )
                .ok()?;
            let frame = hbitmap_to_pbgra(hbm);
            let _ = DeleteObject(hbm.into());
            frame.map(|f| Arc::new(resample(&f, size as u32, 0.0)))
        });
        if need_uninit {
            CoUninitialize();
        }
        res
    }
}

pub fn launch(id: &str) {
    let path_w = apps_folder_w(id);
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(path_w.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_path(target: &str) {
    let target_w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target_w.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn apps_folder_w(id: &str) -> Vec<u16> {
    let s = format!("shell:AppsFolder\\{id}");
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn load_app_icon(id: &str, size: i32) -> Option<DecodedFrame> {
    let path_w = apps_folder_w(id);
    let packaged = id.contains('!');
    let request = if packaged {
        size
    } else {
        STANDARD_SIZES
            .iter()
            .copied()
            .find(|&s| s >= size)
            .unwrap_or(256)
    };
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let need_uninit = hr.is_ok();
        let res = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
            PCWSTR(path_w.as_ptr()),
            None,
        )
        .ok()
        .and_then(|factory| {
            let flags = if packaged {
                SIIGBF_RESIZETOFIT
            } else {
                SIIGBF_ICONONLY
            };
            let hbm = factory
                .GetImage(
                    SIZE {
                        cx: request,
                        cy: request,
                    },
                    flags,
                )
                .ok()?;
            let frame = hbitmap_to_pbgra(hbm);
            let _ = DeleteObject(hbm.into());
            frame.map(|f| {
                if packaged {
                    let trimmed = trim_transparent(&f);
                    resample(&trimmed, size as u32, 0.06)
                } else {
                    resample(&f, size as u32, 0.0)
                }
            })
        });
        if need_uninit {
            CoUninitialize();
        }
        res
    }
}

pub fn fit_logo(frame: &DecodedFrame, size: u32) -> DecodedFrame {
    let trimmed = trim_transparent(frame);
    resample(&trimmed, size, 0.06)
}

unsafe fn hbitmap_to_pbgra(hbm: HBITMAP) -> Option<DecodedFrame> {
    let mut bm = BITMAP::default();
    if GetObjectW(
        hbm.into(),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut _),
    ) == 0
        || bm.bmWidth <= 0
        || bm.bmHeight <= 0
    {
        return None;
    }
    let w = bm.bmWidth as u32;
    let h = bm.bmHeight as u32;
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: bm.bmWidth,
        biHeight: -bm.bmHeight,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let ok = GetDIBits(
        dc,
        hbm,
        0,
        h,
        Some(pixels.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    ) != 0;
    let _ = ReleaseDC(None, dc);
    if !ok {
        return None;
    }

    let any_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    if !any_alpha {
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 255;
        }
    } else {
        // Straight alpha -> premultiplied alpha for Direct2D.
        for px in pixels.chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a < 255 {
                px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
            }
        }
    }

    Some(DecodedFrame {
        width: w,
        height: h,
        pixels,
    })
}

fn trim_transparent(src: &DecodedFrame) -> DecodedFrame {
    let w = src.width as i32;
    let h = src.height as i32;
    let (mut left, mut top, mut right, mut bottom) = (w, h, -1i32, -1i32);
    for y in 0..h {
        for x in 0..w {
            let a = src.pixels[((y * w + x) * 4 + 3) as usize];
            if a >= 8 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
        }
    }
    if right < left {
        return src.clone();
    }
    let side = (right - left + 1).max(bottom - top + 1);
    let cx = (left + right + 1) as f64 / 2.0;
    let cy = (top + bottom + 1) as f64 / 2.0;
    let x0 = (cx - side as f64 / 2.0)
        .round()
        .clamp(0.0, (w - side).max(0) as f64) as i32;
    let y0 = (cy - side as f64 / 2.0)
        .round()
        .clamp(0.0, (h - side).max(0) as f64) as i32;
    let cw = side.min(w - x0).max(1) as u32;
    let ch = side.min(h - y0).max(1) as u32;
    let mut out = vec![0u8; (cw * ch * 4) as usize];
    for y in 0..ch as i32 {
        let s_row = (((y0 + y) * w + x0) * 4) as usize;
        let d_row = (y as u32 * cw * 4) as usize;
        out[d_row..d_row + (cw * 4) as usize]
            .copy_from_slice(&src.pixels[s_row..s_row + (cw * 4) as usize]);
    }
    DecodedFrame {
        width: cw,
        height: ch,
        pixels: out,
    }
}

fn resample(src: &DecodedFrame, size: u32, inset: f64) -> DecodedFrame {
    if inset == 0.0 && src.width == size && src.height == size {
        return src.clone();
    }
    let box_sz = size as f64 * (1.0 - 2.0 * inset);
    let scale = (box_sz / src.width.max(1) as f64).min(box_sz / src.height.max(1) as f64);
    let dw = (src.width as f64 * scale).max(1.0);
    let dh = (src.height as f64 * scale).max(1.0);
    let ox = (size as f64 - dw) / 2.0;
    let oy = (size as f64 - dh) / 2.0;
    let mut out = vec![0u8; (size * size * 4) as usize];

    for y in 0..size {
        let sy_f = (y as f64 + 0.5 - oy) / dh * src.height as f64 - 0.5;
        if sy_f < -0.5 || sy_f >= src.height as f64 - 0.5 {
            continue;
        }
        let y0 = (sy_f.floor() as i32).clamp(0, src.height as i32 - 1) as u32;
        let y1 = (y0 + 1).min(src.height - 1);
        let wy = (sy_f - y0 as f64).clamp(0.0, 1.0);
        for x in 0..size {
            let sx_f = (x as f64 + 0.5 - ox) / dw * src.width as f64 - 0.5;
            if sx_f < -0.5 || sx_f >= src.width as f64 - 0.5 {
                continue;
            }
            let x0 = (sx_f.floor() as i32).clamp(0, src.width as i32 - 1) as u32;
            let x1 = (x0 + 1).min(src.width - 1);
            let wx = (sx_f - x0 as f64).clamp(0.0, 1.0);

            let di = ((y * size + x) * 4) as usize;
            let i00 = ((y0 * src.width + x0) * 4) as usize;
            let i10 = ((y0 * src.width + x1) * 4) as usize;
            let i01 = ((y1 * src.width + x0) * 4) as usize;
            let i11 = ((y1 * src.width + x1) * 4) as usize;

            for c in 0..4 {
                let top = src.pixels[i00 + c] as f64 * (1.0 - wx) + src.pixels[i10 + c] as f64 * wx;
                let bot = src.pixels[i01 + c] as f64 * (1.0 - wx) + src.pixels[i11 + c] as f64 * wx;
                out[di + c] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    DecodedFrame {
        width: size,
        height: size,
        pixels: out,
    }
}
