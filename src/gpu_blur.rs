// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::window_watcher::{is_shown_on_screen, rects_intersect};
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Once;
use windows::core::{w, IUnknown, Interface, BOOL, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice3, IDCompositionDesktopDevice, IDCompositionDevice3,
    IDCompositionGaussianBlurEffect, IDCompositionRectangleClip, IDCompositionTarget,
    IDCompositionVisual2, IDCompositionVisual3,
};
use windows::Win32::Graphics::Dwm::{DwmUnregisterThumbnail, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_VISIBLE};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GetWindowRect, RegisterClassExW,
    SetWindowPos, ShowWindow, HTTRANSPARENT, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
    SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const MAX_WINDOWS: usize = 24;

#[repr(C)]
struct ThumbnailProperties {
    dw_flags: u32,
    rc_destination: RECT,
    rc_source: RECT,
    opacity: u8,
    f_visible: i32,
    f_source_client_area_only: i32,
}

type CreateSharedThumbnailVisualFn = unsafe extern "system" fn(
    hwnd_dest: HWND,
    hwnd_src: HWND,
    flags: u32,
    props: *const ThumbnailProperties,
    dcomp_device: *mut c_void,
    visual: *mut *mut c_void,
    thumbnail: *mut isize,
) -> HRESULT;

struct Layer {
    hwnd: isize,
    thumbnail: isize,
    visual: IDCompositionVisual2,
    rect: RECT,
}

pub struct GpuBlurBackdrop {
    hwnd: HWND,
    device: IDCompositionDesktopDevice,
    _target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    blur_container: IDCompositionVisual2,
    root3: Option<IDCompositionVisual3>,
    clip: IDCompositionRectangleClip,
    blur: IDCompositionGaussianBlurEffect,
    create_thumbnail: CreateSharedThumbnailVisualFn,
    layers: Vec<Layer>,
    excluded: HashSet<isize>,
    bounds: RECT,
    visible: bool,
    last_shape: Option<(f32, f32, f32, f32, f32, f32, f32)>,
}

static REGISTER_CLASS: Once = Once::new();

impl GpuBlurBackdrop {
    pub fn new() -> Result<Self, String> {
        let create_thumbnail = load_private_api()?;
        let hinstance = unsafe { GetModuleHandleW(None).map_err(|e| format!("{e}"))? };
        let class_name = w!("DislandRustGpuBlurBackdrop");

        REGISTER_CLASS.call_once(|| unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(gpu_blur_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        });

        let ex_style = WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | WS_EX_TOPMOST
            | WS_EX_TRANSPARENT
            | WS_EX_NOREDIRECTIONBITMAP;
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                class_name,
                w!("Disland Rust Glass"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
            .map_err(|e| format!("CreateWindowExW failed: {e}"))?
        };

        let mut excluded = HashSet::new();
        excluded.insert(hwnd.0 as isize);

        let device: IDCompositionDesktopDevice = unsafe {
            DCompositionCreateDevice3::<Option<&IUnknown>, IDCompositionDesktopDevice>(None)
                .map_err(|e| {
                    let _ = DestroyWindow(hwnd);
                    format!("DCompositionCreateDevice3 failed: {e}")
                })?
        };

        let target = unsafe {
            device.CreateTargetForHwnd(hwnd, true).map_err(|e| {
                let _ = DestroyWindow(hwnd);
                format!("CreateTargetForHwnd failed: {e}")
            })?
        };
        let root = unsafe { device.CreateVisual().map_err(|e| format!("{e}"))? };
        let blur_container = unsafe { device.CreateVisual().map_err(|e| format!("{e}"))? };
        let clip = unsafe { device.CreateRectangleClip().map_err(|e| format!("{e}"))? };
        let device3: IDCompositionDevice3 = device.cast().map_err(|e| format!("{e}"))?;
        let blur = unsafe { device3.CreateGaussianBlurEffect().map_err(|e| format!("{e}"))? };

        unsafe {
            let _ = blur.SetBorderMode(windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD);
            let _ = blur_container.SetEffect(&blur);
            let _ = root.AddVisual(&blur_container, false, None);
            let _ = root.SetClip(&clip);
            let _ = target.SetRoot(&root);
            let _ = device.Commit();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let root3: Option<IDCompositionVisual3> = root.cast().ok();

        Ok(Self {
            hwnd,
            device,
            _target: target,
            _root: root,
            blur_container,
            root3,
            clip,
            blur,
            create_thumbnail,
            layers: Vec::new(),
            excluded,
            bounds: RECT::default(),
            visible: true,
            last_shape: None,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn exclude(&mut self, hwnd: HWND) {
        self.excluded.insert(hwnd.0 as isize);
    }

    pub fn set_bounds(&mut self, r: RECT) {
        if r == self.bounds {
            return;
        }
        self.bounds = r;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            );
        }
        self.clear_layers();
        self.sync_windows();
    }

    pub fn set_visible(&mut self, visible: bool) {
        if visible == self.visible {
            return;
        }
        self.visible = visible;
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
            );
        }
        if visible {
            self.sync_windows();
        }
    }

    pub fn sync_windows(&mut self) {
        if !self.visible || self.bounds.right <= self.bounds.left {
            return;
        }

        struct EnumCtx<'a> {
            excluded: &'a HashSet<isize>,
            bounds: RECT,
            behind: Vec<(HWND, RECT)>,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut EnumCtx<'_>);
            if ctx.excluded.contains(&(hwnd.0 as isize)) || !is_shown_on_screen(hwnd) {
                return BOOL(1);
            }
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_err() || !rects_intersect(r, ctx.bounds) {
                return BOOL(1);
            }
            ctx.behind.push((hwnd, r));
            BOOL((ctx.behind.len() < MAX_WINDOWS) as i32)
        }

        let mut ctx = EnumCtx {
            excluded: &self.excluded,
            bounds: self.bounds,
            behind: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut EnumCtx<'_> as isize));
        }
        ctx.behind.reverse();

        let behind = ctx.behind;
        let same_order = behind.len() == self.layers.len()
            && behind
                .iter()
                .zip(self.layers.iter())
                .all(|((h, _), l)| h.0 as isize == l.hwnd);

        if !same_order {
            self.clear_layers();
            for (hwnd, rect) in behind {
                self.add_layer(hwnd, rect);
            }
        } else {
            for (i, (_, rect)) in behind.into_iter().enumerate() {
                if rect != self.layers[i].rect {
                    self.replace_layer(i, rect);
                }
            }
        }
        unsafe {
            let _ = self.device.Commit();
        }
    }

    pub fn set_shape(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        blur_radius: f32,
        opacity: f32,
    ) {
        let shape = (x, y, width, height, radius, blur_radius, opacity);
        if self.last_shape == Some(shape) {
            return;
        }
        self.last_shape = Some(shape);
        unsafe {
            let _ = self.clip.SetLeft2(x);
            let _ = self.clip.SetTop2(y);
            let _ = self.clip.SetRight2(x + width);
            let _ = self.clip.SetBottom2(y + height);
            let _ = self.clip.SetTopLeftRadiusX2(radius);
            let _ = self.clip.SetTopLeftRadiusY2(radius);
            let _ = self.clip.SetTopRightRadiusX2(radius);
            let _ = self.clip.SetTopRightRadiusY2(radius);
            let _ = self.clip.SetBottomLeftRadiusX2(radius);
            let _ = self.clip.SetBottomLeftRadiusY2(radius);
            let _ = self.clip.SetBottomRightRadiusX2(radius);
            let _ = self.clip.SetBottomRightRadiusY2(radius);
            let _ = self.blur.SetStandardDeviation2((blur_radius / 3.0).max(0.01));
            if let Some(root3) = &self.root3 {
                let _ = root3.SetOpacity2(opacity.clamp(0.0, 1.0));
            }
            let _ = self.device.Commit();
        }
    }

    fn properties(&self, window_rect: RECT) -> ThumbnailProperties {
        let left = window_rect.left.max(self.bounds.left);
        let top = window_rect.top.max(self.bounds.top);
        let right = window_rect.right.min(self.bounds.right);
        let bottom = window_rect.bottom.min(self.bounds.bottom);
        ThumbnailProperties {
            dw_flags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE,
            rc_source: RECT {
                left: left - window_rect.left,
                top: top - window_rect.top,
                right: right - window_rect.left,
                bottom: bottom - window_rect.top,
            },
            rc_destination: RECT {
                left: left - self.bounds.left,
                top: top - self.bounds.top,
                right: right - self.bounds.left,
                bottom: bottom - self.bounds.top,
            },
            opacity: 255,
            f_visible: 1,
            f_source_client_area_only: 0,
        }
    }

    fn create_thumbnail_visual(
        &self,
        src_hwnd: HWND,
        rect: RECT,
    ) -> Option<(IDCompositionVisual2, isize)> {
        let props = self.properties(rect);
        let mut visual_ptr: *mut c_void = std::ptr::null_mut();
        let mut thumb: isize = 0;
        let hr = unsafe {
            (self.create_thumbnail)(
                self.hwnd,
                src_hwnd,
                2,
                &props,
                self.device.as_raw(),
                &mut visual_ptr,
                &mut thumb,
            )
        };
        if hr.is_err() || visual_ptr.is_null() {
            return None;
        }
        let visual = unsafe { IDCompositionVisual2::from_raw(visual_ptr) };
        Some((visual, thumb))
    }

    fn add_layer(&mut self, hwnd: HWND, rect: RECT) {
        let Some((visual, thumbnail)) = self.create_thumbnail_visual(hwnd, rect) else {
            return;
        };
        unsafe {
            let _ = self.blur_container.AddVisual(&visual, false, None);
        }
        self.layers.push(Layer {
            hwnd: hwnd.0 as isize,
            thumbnail,
            visual,
            rect,
        });
    }

    fn replace_layer(&mut self, index: usize, rect: RECT) {
        let old_hwnd = HWND(self.layers[index].hwnd as *mut c_void);
        let Some((visual, thumbnail)) = self.create_thumbnail_visual(old_hwnd, rect) else {
            return;
        };
        unsafe {
            if index > 0 {
                let _ = self
                    .blur_container
                    .AddVisual(&visual, true, &self.layers[index - 1].visual);
            } else if self.layers.len() > 1 {
                let _ = self
                    .blur_container
                    .AddVisual(&visual, false, &self.layers[1].visual);
            } else {
                let _ = self.blur_container.AddVisual(&visual, false, None);
            }
            let _ = self.blur_container.RemoveVisual(&self.layers[index].visual);
            let _ = DwmUnregisterThumbnail(self.layers[index].thumbnail);
        }
        self.layers[index] = Layer {
            hwnd: old_hwnd.0 as isize,
            thumbnail,
            visual,
            rect,
        };
    }

    fn clear_layers(&mut self) {
        unsafe {
            for layer in self.layers.drain(..) {
                let _ = self.blur_container.RemoveVisual(&layer.visual);
                let _ = DwmUnregisterThumbnail(layer.thumbnail);
            }
        }
    }

    pub fn probe_exit_code() -> i32 {
        match Self::new() {
            Ok(mut backdrop) => {
                backdrop.set_bounds(RECT {
                    left: 0,
                    top: 0,
                    right: 200,
                    bottom: 100,
                });
                backdrop.set_shape(0.0, 0.0, 200.0, 50.0, 25.0, 12.0, 1.0);
                backdrop.set_visible(false);
                if backdrop.layers.is_empty() {
                    2
                } else {
                    0
                }
            }
            Err(_) => 1,
        }
    }
}

impl Drop for GpuBlurBackdrop {
    fn drop(&mut self) {
        self.clear_layers();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn load_private_api() -> Result<CreateSharedThumbnailVisualFn, String> {
    unsafe {
        let dwmapi = LoadLibraryW(PCWSTR(w!("dwmapi.dll").as_ptr()))
            .map_err(|e| format!("LoadLibrary dwmapi failed: {e}"))?;
        let proc = GetProcAddress(dwmapi, PCSTR(147usize as *const u8))
            .ok_or_else(|| "DwmpCreateSharedThumbnailVisual ordinal 147 not found".to_string())?;
        Ok(std::mem::transmute(proc))
    }
}

unsafe extern "system" fn gpu_blur_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
