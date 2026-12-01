// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::Rgb;
use crate::services::quick_apps;
use crate::services::updater::{self, REPOSITORY};
use crate::services::whats_new::{self, WhatsNewRelease};
use crate::ui::d2d::{
    d2d_color, draw_glyph, draw_text_fmt, solid_brush, D2dShared, TextAlign, TextWeight,
    WindowSurface,
};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, LoadCursorW,
    PostMessageW, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetWindowPos, ShowWindow, HTCLIENT, HTCAPTION, IDC_ARROW, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNORMAL, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOPMOST, WS_POPUP,
};

const WIDTH: f32 = 440.0;
const HEIGHT: f32 = 560.0;

struct WhatsNewState {
    shared: Rc<RefCell<D2dShared>>,
    surface: WindowSurface,
    releases: Vec<WhatsNewRelease>,
    updated_from: Option<(u32, u32, u32)>,
    scroll_y: f32,
    max_scroll: f32,
    hover_btn: Option<u8>, // 1 = release notes, 2 = got it
    notes_rect: D2D_RECT_F,
    ok_rect: D2D_RECT_F,
}

pub struct WhatsNewWindow {
    pub hwnd: HWND,
}

impl WhatsNewWindow {
    pub fn open(
        shared: Rc<RefCell<D2dShared>>,
        updated_from: Option<(u32, u32, u32)>,
    ) -> Result<Self, String> {
        let releases = whats_new::releases_since(updated_from);
        let hinst = unsafe { GetModuleHandleW(None).map_err(|e| format!("{e}"))? };
        let class_name = w!("DislandRustWhatsNew");
        unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        }

        let (sx, sy) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST,
                class_name,
                w!("What's new in Disland Rust"),
                WS_POPUP,
                (sx - WIDTH as i32) / 2,
                (sy - HEIGHT as i32) / 2,
                WIDTH as i32,
                HEIGHT as i32,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .map_err(|e| format!("CreateWindowExW WhatsNew failed: {e}"))?
        };

        let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 };
        let px_w = (WIDTH * dpi).round() as u32;
        let px_h = (HEIGHT * dpi).round() as u32;
        let surface = WindowSurface::new(&shared.borrow(), hwnd, px_w, px_h)?;

        let state = Box::new(WhatsNewState {
            shared,
            surface,
            releases,
            updated_from,
            scroll_y: 0.0,
            max_scroll: 0.0,
            hover_btn: None,
            notes_rect: D2D_RECT_F::default(),
            ok_rect: D2D_RECT_F::default(),
        });

        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                Box::into_raw(state) as isize,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let flags = SWP_NOMOVE | SWP_NOSIZE;
            let _ = SetWindowPos(
                hwnd,
                Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST),
                0,
                0,
                0,
                0,
                flags,
            );
            let _ = SetWindowPos(
                hwnd,
                Some(windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                flags,
            );
            let _ = SetForegroundWindow(hwnd);
        }
        render_hwnd(hwnd);
        Ok(Self { hwnd })
    }
}

fn render_hwnd(hwnd: HWND) {
    unsafe {
        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
        ) as *mut WhatsNewState;
        if ptr.is_null() {
            return;
        }
        let st = &mut *ptr;
        let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let effective_dpi = 96.0 * dpi;
        if !st.surface.begin_draw(effective_dpi) {
            return;
        }

        let dc = st.surface.dc.clone();
        let mut sh = st.shared.borrow_mut();

        // Card
        let card = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 1.0,
                top: 1.0,
                right: WIDTH - 1.0,
                bottom: HEIGHT - 1.0,
            },
            radiusX: 22.0,
            radiusY: 22.0,
        };
        if let Some(bg) = solid_brush(&dc, d2d_color(Rgb::new(0x1C, 0x1C, 0x1E), 0.99)) {
            dc.FillRoundedRectangle(&card, &bg);
        }
        if let Some(rim) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.18)) {
            dc.DrawRoundedRectangle(&card, &rim, 1.0, None);
        }

        // Pill badge
        let pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 26.0,
                top: 24.0,
                right: 118.0,
                bottom: 54.0,
            },
            radiusX: 15.0,
            radiusY: 15.0,
        };
        if let Some(pb) = solid_brush(&dc, d2d_color(Rgb::BLACK, 1.0)) {
            dc.FillRoundedRectangle(&pill, &pb);
        }
        if let Some(pr) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.25)) {
            dc.DrawRoundedRectangle(&pill, &pr, 1.0, None);
        }
        if let Some(dot) = solid_brush(&dc, d2d_color(Rgb::new(0x30, 0xD1, 0x58), 1.0)) {
            dc.FillEllipse(
                &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: windows_numerics::Vector2 {
                        X: 102.0,
                        Y: 39.0,
                    },
                    radiusX: 4.5,
                    radiusY: 4.5,
                },
                &dot,
            );
        }

        let current = updater::UpdateService::current_version_str();
        let title_str = if st.updated_from.is_some() {
            "Disland Rust is up to date"
        } else {
            "What's new in Disland Rust"
        };
        let sub_str = if let Some(u) = st.updated_from {
            format!(
                "Updated from {}.{}.{} to {current}. Here's what's new:",
                u.0, u.1, u.2
            )
        } else {
            format!("Version {current}")
        };

        if let Some(f) = sh.text_format(
            "Segoe UI Variable Text",
            22.0,
            TextWeight::SemiBold,
            TextAlign::Left,
            false,
            false,
        ) {
            draw_text_fmt(
                &dc,
                &sh,
                title_str,
                &f,
                D2D_RECT_F {
                    left: 26.0,
                    top: 68.0,
                    right: WIDTH - 26.0,
                    bottom: 100.0,
                },
                d2d_color(Rgb::WHITE, 1.0),
                false,
                false,
            );
        }
        if let Some(f) = sh.text_format(
            "Segoe UI Variable Text",
            13.0,
            TextWeight::Normal,
            TextAlign::Left,
            false,
            false,
        ) {
            draw_text_fmt(
                &dc,
                &sh,
                &sub_str,
                &f,
                D2D_RECT_F {
                    left: 26.0,
                    top: 100.0,
                    right: WIDTH - 26.0,
                    bottom: 122.0,
                },
                d2d_color(Rgb::WHITE, 0.6),
                false,
                false,
            );
        }

        let list_top = 132.0;
        let list_bottom = HEIGHT - 70.0;
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: 26.0,
                top: list_top,
                right: WIDTH - 26.0,
                bottom: list_bottom,
            },
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );

        let mut y = list_top - st.scroll_y;
        let multi = st.releases.len() > 1;
        for rel in &st.releases {
            if multi {
                let ver_label = format!("VERSION {}.{}.{}", rel.version.0, rel.version.1, rel.version.2);
                if let Some(f) = sh.text_format(
                    "Segoe UI Variable Text",
                    11.0,
                    TextWeight::SemiBold,
                    TextAlign::Left,
                    false,
                    false,
                ) {
                    draw_text_fmt(
                        &dc,
                        &sh,
                        &ver_label,
                        &f,
                        D2D_RECT_F {
                            left: 26.0,
                            top: y + 6.0,
                            right: WIDTH - 26.0,
                            bottom: y + 24.0,
                        },
                        d2d_color(Rgb::WHITE, 0.6),
                        false,
                        false,
                    );
                }
                y += 26.0;
            }
            for item in &rel.items {
                y += 10.0;
                let badge = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 26.0,
                        top: y,
                        right: 62.0,
                        bottom: y + 36.0,
                    },
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                if let Some(bb) = solid_brush(&dc, d2d_color(item.color, 0.18)) {
                    dc.FillRoundedRectangle(&badge, &bb);
                }
                draw_glyph(
                    &dc,
                    &mut sh,
                    item.glyph,
                    badge.rect,
                    16.0,
                    d2d_color(item.color, 1.0),
                    false,
                );
                if let Some(ft) = sh.text_format(
                    "Segoe UI Variable Text",
                    14.0,
                    TextWeight::SemiBold,
                    TextAlign::Left,
                    false,
                    false,
                ) {
                    draw_text_fmt(
                        &dc,
                        &sh,
                        item.title,
                        &ft,
                        D2D_RECT_F {
                            left: 76.0,
                            top: y,
                            right: WIDTH - 26.0,
                            bottom: y + 20.0,
                        },
                        d2d_color(Rgb::WHITE, 1.0),
                        false,
                        false,
                    );
                }
                let mut desc_h = 36.0;
                if let Some(fd) = sh.text_format(
                    "Segoe UI Variable Text",
                    12.5,
                    TextWeight::Normal,
                    TextAlign::Left,
                    false,
                    true,
                ) {
                    let (_, mh) = sh.measure_text(item.text, &fd, WIDTH - 102.0, 200.0);
                    desc_h = mh.max(18.0);
                    draw_text_fmt(
                        &dc,
                        &sh,
                        item.text,
                        &fd,
                        D2D_RECT_F {
                            left: 76.0,
                            top: y + 20.0,
                            right: WIDTH - 26.0,
                            bottom: y + 20.0 + desc_h + 2.0,
                        },
                        d2d_color(Rgb::WHITE, 0.6),
                        false,
                        false,
                    );
                }
                y += (20.0 + desc_h).max(38.0) + 4.0;
            }
        }
        let total_h = (y + st.scroll_y) - list_top;
        st.max_scroll = (total_h - (list_bottom - list_top)).max(0.0);
        dc.PopAxisAlignedClip();

        // Bottom buttons
        st.notes_rect = D2D_RECT_F {
            left: 26.0,
            top: HEIGHT - 54.0,
            right: 132.0,
            bottom: HEIGHT - 22.0,
        };
        st.ok_rect = D2D_RECT_F {
            left: WIDTH - 118.0,
            top: HEIGHT - 54.0,
            right: WIDTH - 26.0,
            bottom: HEIGHT - 22.0,
        };

        let notes_alpha = if st.hover_btn == Some(1) { 0.22 } else { 0.12 };
        if let Some(nb) = solid_brush(&dc, d2d_color(Rgb::WHITE, notes_alpha)) {
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: st.notes_rect,
                    radiusX: 14.0,
                    radiusY: 14.0,
                },
                &nb,
            );
        }
        if let Some(ob) = solid_brush(
            &dc,
            d2d_color(
                Rgb::new(0x0A, 0x84, 0xFF),
                if st.hover_btn == Some(2) { 1.0 } else { 0.9 },
            ),
        ) {
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: st.ok_rect,
                    radiusX: 14.0,
                    radiusY: 14.0,
                },
                &ob,
            );
        }
        if let Some(bf) = sh.text_format(
            "Segoe UI Variable Text",
            12.0,
            TextWeight::SemiBold,
            TextAlign::Center,
            true,
            false,
        ) {
            draw_text_fmt(
                &dc,
                &sh,
                "Release notes",
                &bf,
                st.notes_rect,
                d2d_color(Rgb::WHITE, 1.0),
                false,
                false,
            );
            draw_text_fmt(
                &dc,
                &sh,
                "Got it",
                &bf,
                st.ok_rect,
                d2d_color(Rgb::WHITE, 1.0),
                false,
                false,
            );
        }

        st.surface.end_draw(&sh);
        let _ = POINT::default();
        let _ = RECT::default();
        let _ = HTCLIENT;
    }
}

fn hit_rect(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
    ) as *mut WhatsNewState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
    let x = ((lparam.0 & 0xFFFF) as i16) as f32 / dpi;
    let y = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 / dpi;

    match msg {
        WM_PAINT => {
            render_hwnd(hwnd);
            let _ = windows::Win32::Graphics::Gdi::ValidateRect(Some(hwnd), None);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let next = if hit_rect(st.notes_rect, x, y) {
                Some(1)
            } else if hit_rect(st.ok_rect, x, y) {
                Some(2)
            } else {
                None
            };
            if next != st.hover_btn {
                st.hover_btn = next;
                render_hwnd(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if !hit_rect(st.notes_rect, x, y) && !hit_rect(st.ok_rect, x, y) {
                let _ = ReleaseCapture();
                let _ = SendMessageW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::WM_NCLBUTTONDOWN,
                    Some(WPARAM(HTCAPTION as usize)),
                    Some(LPARAM(0)),
                );
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if hit_rect(st.notes_rect, x, y) {
                let cur = updater::UpdateService::current_version_str();
                quick_apps::open_path(&format!("https://github.com/{REPOSITORY}/releases/tag/v{cur}"));
            } else if hit_rect(st.ok_rect, x, y) {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32;
            st.scroll_y = (st.scroll_y - delta * 0.4).clamp(0.0, st.max_scroll);
            render_hwnd(hwnd);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = Box::from_raw(ptr);
            windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                0,
            );
            let _ = PostMessageW(None, windows::Win32::UI::WindowsAndMessaging::WM_NULL, Default::default(), Default::default());
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

const _: fn() = || {
    let _ = PCWSTR::null();
};
