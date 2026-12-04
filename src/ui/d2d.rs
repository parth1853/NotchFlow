// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::Rgb;
use crate::services::artwork::DecodedFrame;
use crate::services::weather::WeatherKind;
use std::collections::HashMap;
use std::sync::Arc;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_BORDER_MODE_HARD,
    D2D1_BORDER_MODE_SOFT, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1CreateFactory, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_BRUSH_PROPERTIES,
    D2D1_CAP_STYLE_ROUND, D2D1_COMBINE_MODE_EXCLUDE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PROPERTY_TYPE_ENUM,
    D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_UNIT_MODE_DIPS, ID2D1Bitmap1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Effect, ID2D1Factory, ID2D1Factory1, ID2D1Geometry,
    ID2D1GradientStopCollection, ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout, IDWriteTypography,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_ALPHA_MODE_UNSPECIFIED, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextWeight {
    Light,
    Normal,
    SemiBold,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TextFormatKey {
    family: String,
    size_tenths: u32,
    weight: TextWeight,
    align: TextAlign,
    center_v: bool,
    wrap: bool,
}

pub struct D2dShared {
    pub d3d: ID3D11Device,
    pub dxgi_dev: IDXGIDevice,
    pub dxgi_factory: IDXGIFactory2,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub dw_factory: IDWriteFactory,
    pub dcomp_device: IDCompositionDevice,
    formats: HashMap<TextFormatKey, IDWriteTextFormat>,
    tabular_typo: Option<IDWriteTypography>,
    round_stroke: Option<ID2D1StrokeStyle>,
}

impl D2dShared {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            let levels = [
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_0,
            ];
            let mut d3d = None;
            if D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )
            .is_err()
            {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    flags,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    None,
                )
                .map_err(|e| format!("D3D11CreateDevice failed: {e}"))?;
            }
            let d3d = d3d.ok_or_else(|| "No D3D11 device".to_string())?;
            let dxgi_dev: IDXGIDevice = d3d.cast().map_err(|e| format!("{e}"))?;
            let adapter = dxgi_dev.GetAdapter().map_err(|e| format!("{e}"))?;
            let dxgi_factory: IDXGIFactory2 = adapter.GetParent().map_err(|e| format!("{e}"))?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let d2d_device = d2d_factory
                .CreateDevice(&dxgi_dev)
                .map_err(|e| format!("D2D CreateDevice failed: {e}"))?;

            let dw_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)
                .map_err(|e| format!("DCompositionCreateDevice failed: {e}"))?;

            let tabular_typo = dw_factory.CreateTypography().ok();
            if let Some(ref typo) = tabular_typo {
                let _ = typo.AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                });
            }

            let round_stroke = ID2D1Factory::CreateStrokeStyle(
                &d2d_factory,
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                },
                None,
            )
            .ok();

            Ok(Self {
                d3d,
                dxgi_dev,
                dxgi_factory,
                d2d_factory,
                d2d_device,
                dw_factory,
                dcomp_device,
                formats: HashMap::new(),
                tabular_typo,
                round_stroke,
            })
        }
    }

    pub fn text_format(
        &mut self,
        family: &str,
        size: f32,
        weight: TextWeight,
        align: TextAlign,
        center_v: bool,
        wrap: bool,
    ) -> Option<IDWriteTextFormat> {
        let key = TextFormatKey {
            family: family.to_string(),
            size_tenths: (size * 10.0).round() as u32,
            weight,
            align,
            center_v,
            wrap,
        };
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        let w_family: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
        let dw_weight: DWRITE_FONT_WEIGHT = match weight {
            TextWeight::Light => DWRITE_FONT_WEIGHT_LIGHT,
            TextWeight::Normal => DWRITE_FONT_WEIGHT_NORMAL,
            TextWeight::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            TextWeight::Bold => DWRITE_FONT_WEIGHT_BOLD,
        };
        let dw_align: DWRITE_TEXT_ALIGNMENT = match align {
            TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let dw_palign: DWRITE_PARAGRAPH_ALIGNMENT = if center_v {
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER
        } else {
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR
        };

        unsafe {
            let fmt = self
                .dw_factory
                .CreateTextFormat(
                    PCWSTR(w_family.as_ptr()),
                    None,
                    dw_weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )
                .ok()?;
            let _ = fmt.SetTextAlignment(dw_align);
            let _ = fmt.SetParagraphAlignment(dw_palign);
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if !wrap {
                if let Ok(ellipsis) = self.dw_factory.CreateEllipsisTrimmingSign(&fmt) {
                    let _ = fmt.SetTrimming(
                        &DWRITE_TRIMMING {
                            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                            delimiter: 0,
                            delimiterCount: 0,
                        },
                        Some(&ellipsis),
                    );
                }
            }
            self.formats.insert(key, fmt.clone());
            Some(fmt)
        }
    }

    pub fn create_layout(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
        tabular: bool,
    ) -> Option<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout = self
                .dw_factory
                .CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))
                .ok()?;
            if tabular {
                if let Some(ref typo) = self.tabular_typo {
                    let _ = layout.SetTypography(
                        typo,
                        windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_RANGE {
                            startPosition: 0,
                            length: wide.len() as u32,
                        },
                    );
                }
            }
            Some(layout)
        }
    }

    pub fn measure_text(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
    ) -> (f32, f32) {
        let Some(layout) = self.create_layout(text, fmt, max_w, max_h, false) else {
            return (0.0, 0.0);
        };
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                (m.widthIncludingTrailingWhitespace, m.height)
            } else {
                (0.0, 0.0)
            }
        }
    }

    pub fn round_stroke(&self) -> Option<&ID2D1StrokeStyle> {
        self.round_stroke.as_ref()
    }
}

pub struct WindowSurface {
    pub hwnd: HWND,
    pub dc: ID2D1DeviceContext,
    pub swap_chain: IDXGISwapChain1,
    dcomp: Option<(IDCompositionTarget, IDCompositionVisual)>,
    pub width_px: u32,
    pub height_px: u32,
    current_dpi: f32,
    bitmap_cache: HashMap<(usize, u32, u32), ID2D1Bitmap1>,
    capture_bitmap: Option<ID2D1Bitmap1>,
    capture_dpi: f32,
    blur_effect: Option<ID2D1Effect>,
    wp_cache_key: Option<(String, i32)>,
    wp_blurred: Option<(ID2D1Bitmap1, u32, u32)>,
    wp_last_check: Option<std::time::Instant>,
}

impl WindowSurface {
    pub fn new(shared: &D2dShared, hwnd: HWND, width_px: u32, height_px: u32) -> Result<Self, String> {
        Self::create_inner(shared, hwnd, width_px, height_px, true)
    }

    pub fn new_hwnd(shared: &D2dShared, hwnd: HWND, width_px: u32, height_px: u32) -> Result<Self, String> {
        Self::create_inner(shared, hwnd, width_px, height_px, false)
    }

    fn create_inner(
        shared: &D2dShared,
        hwnd: HWND,
        width_px: u32,
        height_px: u32,
        composition: bool,
    ) -> Result<Self, String> {
        let w = width_px.max(1);
        let h = height_px.max(1);
        unsafe {
            let dc = shared
                .d2d_device
                .CreateDeviceContext(windows::Win32::Graphics::Direct2D::D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("CreateDeviceContext failed: {e}"))?;
            dc.SetUnitMode(D2D1_UNIT_MODE_DIPS);

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: if composition {
                    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL
                } else {
                    DXGI_SWAP_EFFECT_FLIP_DISCARD
                },
                AlphaMode: if composition {
                    DXGI_ALPHA_MODE_PREMULTIPLIED
                } else {
                    DXGI_ALPHA_MODE_UNSPECIFIED
                },
                Flags: 0,
            };

            let (swap_chain, dcomp) = if composition {
                let swap_chain = shared
                    .dxgi_factory
                    .CreateSwapChainForComposition(&shared.dxgi_dev, &desc, None)
                    .map_err(|e| format!("CreateSwapChainForComposition failed: {e}"))?;
                let dcomp_target = shared
                    .dcomp_device
                    .CreateTargetForHwnd(hwnd, true)
                    .map_err(|e| format!("DComp CreateTargetForHwnd failed: {e}"))?;
                let dcomp_visual = shared
                    .dcomp_device
                    .CreateVisual()
                    .map_err(|e| format!("DComp CreateVisual failed: {e}"))?;
                dcomp_visual
                    .SetContent(&swap_chain)
                    .map_err(|e| format!("DComp SetContent failed: {e}"))?;
                dcomp_target
                    .SetRoot(&dcomp_visual)
                    .map_err(|e| format!("DComp SetRoot failed: {e}"))?;
                shared
                    .dcomp_device
                    .Commit()
                    .map_err(|e| format!("DComp Commit failed: {e}"))?;
                (swap_chain, Some((dcomp_target, dcomp_visual)))
            } else {
                let swap_chain = shared
                    .dxgi_factory
                    .CreateSwapChainForHwnd(&shared.dxgi_dev, hwnd, &desc, None, None)
                    .map_err(|e| format!("CreateSwapChainForHwnd failed: {e}"))?;
                (swap_chain, None)
            };

            let blur_effect = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok();
            if let Some(ref eff) = blur_effect {
                let border_hard: u32 = D2D1_BORDER_MODE_HARD.0 as u32;
                let _ = eff.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
                    D2D1_PROPERTY_TYPE_ENUM,
                    &border_hard.to_ne_bytes(),
                );
            }

            Ok(Self {
                hwnd,
                dc,
                swap_chain,
                dcomp,
                width_px: w,
                height_px: h,
                current_dpi: 96.0,
                bitmap_cache: HashMap::new(),
                capture_bitmap: None,
                capture_dpi: 96.0,
                blur_effect,
                wp_cache_key: None,
                wp_blurred: None,
                wp_last_check: None,
            })
        }
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32) {
        let w = width_px.max(1);
        let h = height_px.max(1);
        if w == self.width_px && h == self.height_px {
            return;
        }
        unsafe {
            self.dc.SetTarget(None);
            if self
                .swap_chain
                .ResizeBuffers(2, w, h, DXGI_FORMAT_B8G8R8A8_UNORM, Default::default())
                .is_ok()
            {
                self.width_px = w;
                self.height_px = h;
            }
        }
    }

    pub fn begin_draw(&mut self, effective_dpi: f32) -> bool {
        self.current_dpi = effective_dpi;
        unsafe {
            let Ok(surface) = self.swap_chain.GetBuffer::<IDXGISurface>(0) else {
                return false;
            };
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: if self.dcomp.is_some() {
                        D2D1_ALPHA_MODE_PREMULTIPLIED
                    } else {
                        windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_IGNORE
                    },
                },
                dpiX: effective_dpi,
                dpiY: effective_dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let Ok(bmp) = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&props)) else {
                return false;
            };
            self.dc.SetTarget(&bmp);
            self.dc.SetDpi(effective_dpi, effective_dpi);
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: if self.dcomp.is_some() { 0.0 } else { 1.0 },
            }));
            true
        }
    }

    pub fn end_draw(&self, shared: &D2dShared) {
        unsafe {
            let _ = self.dc.EndDraw(None, None);
            self.dc.SetTarget(None);
            let _ = self.swap_chain.Present(0, DXGI_PRESENT(0));
            if self.dcomp.is_some() {
                let _ = shared.dcomp_device.Commit();
            }
        }
    }

    pub fn bitmap_for_frame(&mut self, frame: &Arc<DecodedFrame>) -> Option<ID2D1Bitmap1> {
        let key = (Arc::as_ptr(frame) as usize, frame.width, frame.height);
        if let Some(bmp) = self.bitmap_cache.get(&key) {
            return Some(bmp.clone());
        }
        if self.bitmap_cache.len() > 160 {
            self.bitmap_cache.clear();
        }
        let bmp = create_d2d_bitmap(&self.dc, &frame.pixels, frame.width, frame.height)?;
        self.bitmap_cache.insert(key, bmp.clone());
        Some(bmp)
    }

    pub fn draw_capture_blurred(
        &mut self,
        pixels: &[u8],
        pw: u32,
        ph: u32,
        dest_rect: D2D_RECT_F,
        blur_radius_px: f32,
        opacity: f32,
    ) {
        if pw == 0 || ph == 0 {
            return;
        }
        let need_recreate = match &self.capture_bitmap {
            Some(b) => unsafe {
                let sz = b.GetPixelSize();
                sz.width != pw || sz.height != ph || (self.capture_dpi - self.current_dpi).abs() > 0.5
            },
            None => true,
        };
        if need_recreate {
            self.capture_bitmap = create_d2d_bitmap_dpi(&self.dc, pixels, pw, ph, self.current_dpi);
            self.capture_dpi = self.current_dpi;
        } else if let Some(ref b) = self.capture_bitmap {
            unsafe {
                let _ = b.CopyFromMemory(None, pixels.as_ptr() as *const _, pw * 4);
            }
        }
        let Some(ref bmp) = self.capture_bitmap else {
            return;
        };

        unsafe {
            if let Some(ref eff) = self.blur_effect {
                let std_dev = (blur_radius_px / 3.0).max(0.01);
                let _ = eff.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                    windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_FLOAT,
                    &std_dev.to_ne_bytes(),
                );
                eff.SetInput(0, bmp, true);
                if let Ok(out_img) = eff.GetOutput() {
                    let layer = self.dc.CreateLayer(None).ok();
                    if let Some(ref lyr) = layer {
                        self.dc.PushLayer(
                            &D2D1_LAYER_PARAMETERS1 {
                                contentBounds: dest_rect,
                                maskTransform: Matrix3x2::identity(),
                                opacity: opacity.clamp(0.0, 1.0),
                                ..Default::default()
                            },
                            lyr,
                        );
                    }
                    self.dc.DrawImage(
                        &out_img,
                        Some(&Vector2 {
                            X: dest_rect.left,
                            Y: dest_rect.top,
                        }),
                        Some(&D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: dest_rect.right - dest_rect.left,
                            bottom: dest_rect.bottom - dest_rect.top,
                        }),
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    );
                    if layer.is_some() {
                        self.dc.PopLayer();
                    }
                    return;
                }
            }
            ID2D1RenderTarget::DrawBitmap(
                &self.dc,
                bmp,
                Some(&dest_rect),
                opacity.clamp(0.0, 1.0),
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    pub fn ensure_wallpaper_blur(&mut self, blur_radius_px: f32) {
        let bucket = (blur_radius_px.round() as i32).clamp(1, 60);
        let now = std::time::Instant::now();
        if let Some((_, b)) = self.wp_cache_key {
            if b == bucket
                && self.wp_blurred.is_some()
                && self.wp_last_check.is_some_and(|t| now.duration_since(t).as_secs() < 3)
            {
                return;
            }
        }
        self.wp_last_check = Some(now);
        let Some(path) = current_wallpaper_path() else {
            return;
        };
        if self.wp_cache_key.as_ref().is_some_and(|(p, b)| p == &path && *b == bucket)
            && self.wp_blurred.is_some()
        {
            return;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let Some(art) = crate::services::artwork::Artwork::decode(&bytes, 1280) else {
            return;
        };
        let w = art.still.width;
        let h = art.still.height;
        let Some(src_bmp) = create_d2d_bitmap(&self.dc, &art.still.pixels, w, h) else {
            return;
        };
        let target_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
            ..Default::default()
        };
        unsafe {
            let Ok(dst_bmp) = self.dc.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                    width: w,
                    height: h,
                },
                None,
                0,
                &target_props,
            ) else {
                return;
            };
            self.dc.SetTarget(&dst_bmp);
            self.dc.SetDpi(96.0, 96.0);
            self.dc.SetTransform(&Matrix3x2::identity());
            self.dc.BeginDraw();
            self.dc.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }));
            if let Some(ref eff) = self.blur_effect {
                let std_dev = (blur_radius_px / 3.0).max(0.01);
                let _ = eff.SetValue(
                    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                    windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_FLOAT,
                    &std_dev.to_ne_bytes(),
                );
                eff.SetInput(0, &src_bmp, true);
                if let Ok(out_img) = eff.GetOutput() {
                    self.dc.DrawImage(
                        &out_img,
                        Some(&Vector2 { X: 0.0, Y: 0.0 }),
                        Some(&D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: w as f32,
                            bottom: h as f32,
                        }),
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    );
                }
            } else {
                ID2D1RenderTarget::DrawBitmap(
                    &self.dc,
                    &src_bmp,
                    Some(&D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: w as f32,
                        bottom: h as f32,
                    }),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            let _ = self.dc.EndDraw(None, None);
            self.dc.SetTarget(None);
            self.wp_cache_key = Some((path, bucket));
            self.wp_blurred = Some((dst_bmp, w, h));
        }
    }

    pub fn draw_wallpaper_blurred(
        &self,
        screen_rect: RECT,
        mon_rect: RECT,
        dest_rect: D2D_RECT_F,
        opacity: f32,
    ) -> bool {
        let Some((ref bmp, bw, bh)) = self.wp_blurred else {
            return false;
        };
        let mon_w = (mon_rect.right - mon_rect.left).max(1) as f32;
        let mon_h = (mon_rect.bottom - mon_rect.top).max(1) as f32;
        let u0 = ((screen_rect.left - mon_rect.left) as f32 / mon_w).clamp(0.0, 1.0);
        let v0 = ((screen_rect.top - mon_rect.top) as f32 / mon_h).clamp(0.0, 1.0);
        let u1 = ((screen_rect.right - mon_rect.left) as f32 / mon_w).clamp(u0 + 0.001, 1.0);
        let v1 = ((screen_rect.bottom - mon_rect.top) as f32 / mon_h).clamp(v0 + 0.001, 1.0);
        let src_rect = D2D_RECT_F {
            left: u0 * bw as f32,
            top: v0 * bh as f32,
            right: u1 * bw as f32,
            bottom: v1 * bh as f32,
        };
        unsafe {
            ID2D1RenderTarget::DrawBitmap(
                &self.dc,
                bmp,
                Some(&dest_rect),
                opacity.clamp(0.0, 1.0),
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                Some(&src_rect),
            );
        }
        true
    }

    /// Reads back buffer 0 of the DXGI swapchain surface as premultiplied BGRA8.
    pub fn capture_bgra(&self) -> Option<(Vec<u8>, u32, u32)> {
        use windows::Win32::Graphics::Direct2D::{
            D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_MAP_OPTIONS_READ,
        };
        let w = self.width_px;
        let h = self.height_px;
        if w == 0 || h == 0 {
            return None;
        }
        unsafe {
            let surface: IDXGISurface = self.swap_chain.GetBuffer(0).ok()?;
            let dxgi_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let src_bmp = self.dc.CreateBitmapFromDxgiSurface(&surface, Some(&dxgi_props)).ok()?;
            let staging_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let staging = self
                .dc
                .CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    None,
                    0,
                    &staging_props,
                )
                .ok()?;
            staging.CopyFromBitmap(None, &src_bmp, None).ok()?;
            let mapped = staging.Map(D2D1_MAP_OPTIONS_READ).ok()?;
            let pitch = mapped.pitch as usize;
            let row_bytes = (w * 4) as usize;
            let mut out = vec![0u8; row_bytes * h as usize];
            for y in 0..h as usize {
                std::ptr::copy_nonoverlapping(
                    mapped.bits.add(y * pitch),
                    out.as_mut_ptr().add(y * row_bytes),
                    row_bytes,
                );
            }
            let _ = staging.Unmap();
            Some((out, w, h))
        }
    }
}

/// Saves premultiplied BGRA pixels to a PNG file via WIC.
/// When `composite_wallpaper` is true, composites pixels onto a dark studio gradient backdrop.
pub fn save_png_file(
    path: &std::path::Path,
    bgra: &[u8],
    w: u32,
    h: u32,
    composite_wallpaper: bool,
    crop: Option<(u32, u32, u32, u32)>,
) -> bool {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
        IWICImagingFactory, WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    const GENERIC_WRITE_ACCESS: u32 = 0x4000_0000;

    if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
        return false;
    }
    let (cx, cy, cw, ch) = crop.unwrap_or((0, 0, w, h));
    let cx = cx.min(w.saturating_sub(1));
    let cy = cy.min(h.saturating_sub(1));
    let cw = cw.min(w - cx).max(1);
    let ch = ch.min(h - cy).max(1);

    let mut flat = vec![0u8; (cw * ch * 4) as usize];
    for row in 0..ch {
        let sy = cy + row;
        let fy = row as f32 / ch.max(1) as f32;
        for col in 0..cw {
            let sx = cx + col;
            let fx = col as f32 / cw.max(1) as f32;
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((row * cw + col) * 4) as usize;
            let sb = bgra[si] as f32;
            let sg = bgra[si + 1] as f32;
            let sr = bgra[si + 2] as f32;
            let sa = bgra[si + 3] as f32 / 255.0;
            if composite_wallpaper {
                // Sleek deep indigo/slate desktop backdrop
                let bg_b = (42.0 + 36.0 * fx + 24.0 * (1.0 - fy)).clamp(0.0, 255.0);
                let bg_g = (22.0 + 26.0 * (1.0 - fx) + 18.0 * fy).clamp(0.0, 255.0);
                let bg_r = (26.0 + 28.0 * fx + 12.0 * (1.0 - fy)).clamp(0.0, 255.0);
                let inv = 1.0 - sa;
                flat[di] = (sb + bg_b * inv).clamp(0.0, 255.0) as u8;
                flat[di + 1] = (sg + bg_g * inv).clamp(0.0, 255.0) as u8;
                flat[di + 2] = (sr + bg_r * inv).clamp(0.0, 255.0) as u8;
                flat[di + 3] = 255;
            } else if sa > 0.001 {
                flat[di] = (sb / sa).clamp(0.0, 255.0) as u8;
                flat[di + 1] = (sg / sa).clamp(0.0, 255.0) as u8;
                flat[di + 2] = (sr / sa).clamp(0.0, 255.0) as u8;
                flat[di + 3] = bgra[si + 3];
            }
        }
    }

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let wide_path: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let Ok(factory) =
            CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(stream) = factory.CreateStream() else {
            return false;
        };
        if stream
            .InitializeFromFilename(
                windows::core::PCWSTR(wide_path.as_ptr()),
                GENERIC_WRITE_ACCESS,
            )
            .is_err()
        {
            return false;
        }
        let Ok(encoder) = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) else {
            return false;
        };
        if encoder.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
            return false;
        }
        let mut frame = None;
        if encoder.CreateNewFrame(&mut frame, std::ptr::null_mut()).is_err() {
            return false;
        }
        let Some(frame) = frame else {
            return false;
        };
        if frame.Initialize(None).is_err() {
            return false;
        }
        let _ = frame.SetSize(cw, ch);
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        let _ = frame.SetPixelFormat(&mut fmt);
        if frame.WritePixels(ch, cw * 4, &flat).is_err() {
            return false;
        }
        if frame.Commit().is_err() {
            return false;
        }
        encoder.Commit().is_ok()
    }
}

fn current_wallpaper_path() -> Option<String> {
    let mut buf = [0u16; 520];
    let ok = unsafe {
        windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            Default::default(),
        )
        .is_ok()
    };
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path = String::from_utf16_lossy(&buf[..len]);
    if path.trim().is_empty() {
        None
    } else {
        Some(path)
    }
}

fn create_d2d_bitmap(
    dc: &ID2D1DeviceContext,
    pixels: &[u8],
    w: u32,
    h: u32,
) -> Option<ID2D1Bitmap1> {
    create_d2d_bitmap_dpi(dc, pixels, w, h, 96.0)
}

fn create_d2d_bitmap_dpi(
    dc: &ID2D1DeviceContext,
    pixels: &[u8],
    w: u32,
    h: u32,
    dpi: f32,
) -> Option<ID2D1Bitmap1> {
    if w == 0 || h == 0 || pixels.len() < (w * h * 4) as usize {
        return None;
    }
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        ..Default::default()
    };
    unsafe {
        dc.CreateBitmap(
            windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                width: w,
                height: h,
            },
            Some(pixels.as_ptr() as *const _),
            w * 4,
            &props,
        )
        .ok()
    }
}

pub fn d2d_color(rgb: Rgb, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb.r as f32 / 255.0,
        g: rgb.g as f32 / 255.0,
        b: rgb.b as f32 / 255.0,
        a: a.clamp(0.0, 1.0),
    }
}

pub fn solid_brush(dc: &ID2D1DeviceContext, color: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { dc.CreateSolidColorBrush(&color, None).ok() }
}

pub fn draw_text_fmt(
    dc: &ID2D1DeviceContext,
    shared: &D2dShared,
    text: &str,
    fmt: &IDWriteTextFormat,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
    tabular: bool,
    shadow: bool,
) {
    let Some(layout) = shared.create_layout(
        text,
        fmt,
        (rect.right - rect.left).max(1.0),
        (rect.bottom - rect.top).max(1.0),
        tabular,
    ) else {
        return;
    };
    unsafe {
        if shadow {
            if let Some(sb) = solid_brush(
                dc,
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.65 * color.a,
                },
            ) {
                dc.DrawTextLayout(
                    Vector2 {
                        X: rect.left,
                        Y: rect.top + 1.0,
                    },
                    &layout,
                    &sb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
        }
        if let Some(brush) = solid_brush(dc, color) {
            dc.DrawTextLayout(
                Vector2 {
                    X: rect.left,
                    Y: rect.top,
                },
                &layout,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
    }
}

pub fn draw_glyph(
    dc: &ID2D1DeviceContext,
    shared: &mut D2dShared,
    glyph: &str,
    rect: D2D_RECT_F,
    size: f32,
    color: D2D1_COLOR_F,
    shadow: bool,
) {
    use crate::ui::icons::{draw_icon, IconKind};
    let mapped = match glyph {
        "\u{E80F}" => Some(IconKind::Home),
        "\u{EA8F}" | "\u{E789}" => Some(IconKind::Bell),
        "\u{E787}" => Some(IconKind::Calendar),
        "\u{E762}" | "\u{E9D5}" => Some(IconKind::Todo),
        "\u{E70B}" => Some(IconKind::Notes),
        "\u{E8B7}" => Some(IconKind::Shelf),
        "\u{E753}" | "\u{E706}" | "\u{E707}" => Some(IconKind::Sun),
        "\u{E71D}" | "\u{E8B3}" => Some(IconKind::Apps),
        "\u{E91B}" => Some(IconKind::Wallpaper),
        "\u{E713}" => Some(IconKind::Gear),
        "\u{E7E8}" => Some(IconKind::Power),
        "\u{E73E}" => Some(IconKind::Check),
        "\u{E711}" => Some(IconKind::Close),
        "\u{E767}" => Some(IconKind::Volume),
        "\u{E74F}" => Some(IconKind::VolumeMute),
        "\u{E83F}" | "\u{EBB6}" | "\u{E83E}" => Some(IconKind::Battery),
        "\u{E916}" => Some(IconKind::Timer),
        "\u{E720}" => Some(IconKind::Mic),
        "\u{EC54}" => Some(IconKind::MicMute),
        "\u{E714}" => Some(IconKind::Camera),
        "\u{E768}" => Some(IconKind::Play),
        "\u{E769}" => Some(IconKind::Pause),
        "\u{E892}" => Some(IconKind::Previous),
        "\u{E893}" => Some(IconKind::Next),
        "\u{E8C8}" => Some(IconKind::Clipboard),
        "\u{E77F}" => Some(IconKind::Paste),
        "\u{E72E}" => Some(IconKind::Lock),
        "\u{E7F6}" | "\u{E962}" | "\u{E765}" | "\u{E7FC}" | "\u{E8EA}" | "\u{E88E}"
        | "\u{E7F4}" | "\u{E839}" | "\u{E701}" | "\u{E871}" | "\u{E705}" | "\u{E708}"
        | "\u{E895}" => Some(IconKind::Device),
        "\u{E8D6}" => Some(IconKind::Music),
        _ => None,
    };
    if let Some(kind) = mapped {
        if shadow {
            let sr = D2D_RECT_F {
                left: rect.left,
                top: rect.top + 1.0,
                right: rect.right,
                bottom: rect.bottom + 1.0,
            };
            draw_icon(
                dc,
                shared,
                kind,
                sr,
                size,
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.55 * color.a,
                },
            );
        }
        draw_icon(dc, shared, kind, rect, size, color);
        return;
    }
    if let Some(fmt) = shared.text_format(
        "Segoe MDL2 Assets",
        size,
        TextWeight::Normal,
        TextAlign::Center,
        true,
        false,
    ) {
        draw_text_fmt(dc, shared, glyph, &fmt, rect, color, false, shadow);
    }
}

pub fn make_linear_gradient(
    dc: &ID2D1DeviceContext,
    start: Vector2,
    end: Vector2,
    stops: &[(f32, D2D1_COLOR_F)],
) -> Option<ID2D1LinearGradientBrush> {
    let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(pos, col)| D2D1_GRADIENT_STOP {
            position: pos,
            color: col,
        })
        .collect();
    unsafe {
        let coll: ID2D1GradientStopCollection = ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &d2d_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )
        .ok()?;
        dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: start,
                endPoint: end,
            },
            Some(&D2D1_BRUSH_PROPERTIES {
                opacity: 1.0,
                transform: Matrix3x2::identity(),
            }),
            &coll,
        )
        .ok()
    }
}

pub fn pill_top(t: f64, island_top_margin: f64) -> f64 {
    island_top_margin * (1.0 - t / 0.4).max(0.0)
}

pub fn morph_square(t: f64) -> f64 {
    ((t - 0.4) / 0.3).clamp(0.0, 1.0)
}

pub fn morph_flare(t: f64) -> f64 {
    ((t - 0.7) / 0.3).clamp(0.0, 1.0)
}

pub fn build_island_geometry(
    factory: &ID2D1Factory1,
    base_width: f64,
    w: f64,
    h: f64,
    r: f64,
    notch_t: f64,
    roundness: f64,
    island_top_margin: f64,
) -> Option<ID2D1Geometry> {
    unsafe {
        if notch_t <= 0.0001 {
            let x = ((base_width - w) / 2.0) as f32;
            let y = island_top_margin as f32;
            let g = factory
                .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w as f32,
                        bottom: y + h as f32,
                    },
                    radiusX: r as f32,
                    radiusY: r as f32,
                })
                .ok()?;
            return g.cast().ok();
        }

        let x = (base_width - w) / 2.0;
        let top = pill_top(notch_t, island_top_margin);
        let bottom = top + h;
        let top_radius = r * (1.0 - morph_square(notch_t));
        let s = (8.0 * roundness.max(0.25)).min(h / 2.0) * morph_flare(notch_t);

        let path: ID2D1PathGeometry = factory.CreatePathGeometry().ok()?.into();
        let sink = path.Open().ok()?;
        if s > 0.0 {
            sink.BeginFigure(
                Vector2 {
                    X: (x - s) as f32,
                    Y: top as f32,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: Vector2 {
                    X: x as f32,
                    Y: top as f32,
                },
                point2: Vector2 {
                    X: x as f32,
                    Y: (top + s) as f32,
                },
            });
        } else {
            sink.BeginFigure(
                Vector2 {
                    X: x as f32,
                    Y: (top + top_radius) as f32,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
        }

        sink.AddLine(Vector2 {
            X: x as f32,
            Y: (bottom - r) as f32,
        });
        if r > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 {
                    X: (x + r) as f32,
                    Y: bottom as f32,
                },
                size: D2D_SIZE_F {
                    width: r as f32,
                    height: r as f32,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        sink.AddLine(Vector2 {
            X: (x + w - r) as f32,
            Y: bottom as f32,
        });
        if r > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 {
                    X: (x + w) as f32,
                    Y: (bottom - r) as f32,
                },
                size: D2D_SIZE_F {
                    width: r as f32,
                    height: r as f32,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
        }
        if s > 0.0 {
            sink.AddLine(Vector2 {
                X: (x + w) as f32,
                Y: (top + s) as f32,
            });
            sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                point1: Vector2 {
                    X: (x + w) as f32,
                    Y: top as f32,
                },
                point2: Vector2 {
                    X: (x + w + s) as f32,
                    Y: top as f32,
                },
            });
        } else {
            sink.AddLine(Vector2 {
                X: (x + w) as f32,
                Y: (top + top_radius) as f32,
            });
            if top_radius > 0.0 {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: Vector2 {
                        X: (x + w - top_radius) as f32,
                        Y: top as f32,
                    },
                    size: D2D_SIZE_F {
                        width: top_radius as f32,
                        height: top_radius as f32,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
            sink.AddLine(Vector2 {
                X: (x + top_radius) as f32,
                Y: top as f32,
            });
            if top_radius > 0.0 {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: Vector2 {
                        X: x as f32,
                        Y: (top + top_radius) as f32,
                    },
                    size: D2D_SIZE_F {
                        width: top_radius as f32,
                        height: top_radius as f32,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            }
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close().ok()?;
        path.cast().ok()
    }
}

/// Vector weather icons on a 24x24 design grid, scaled to `(x, y, size)`.
pub fn draw_weather_icon(
    dc: &ID2D1DeviceContext,
    shared: &D2dShared,
    kind: WeatherKind,
    is_day: bool,
    x: f32,
    y: f32,
    size: f32,
) {
    let sun_col = d2d_color(Rgb::new(0xFF, 0xD6, 0x0A), 1.0);
    let moon_col = d2d_color(Rgb::new(0xE5, 0xE5, 0xEA), 1.0);
    let cloud_light = d2d_color(Rgb::new(0xF2, 0xF2, 0xF7), 1.0);
    let cloud_gray = d2d_color(Rgb::new(0xC7, 0xC7, 0xCC), 1.0);
    let water_col = d2d_color(Rgb::new(0x64, 0xD2, 0xFF), 1.0);
    let white_col = d2d_color(Rgb::WHITE, 1.0);

    let s = size / 24.0;
    let pt = |px: f32, py: f32| Vector2 {
        X: x + px * s,
        Y: y + py * s,
    };

    let draw_sky = |scale: f32, dx: f32, dy: f32| {
        let map = |px: f32, py: f32| {
            let cx = 12.0 + (px - 12.0) * scale + dx;
            let cy = 12.0 + (py - 12.0) * scale + dy;
            pt(cx, cy)
        };
        if is_day {
            if let Some(brush) = solid_brush(dc, sun_col) {
                unsafe {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: map(12.0, 12.0),
                            radiusX: 5.0 * scale * s,
                            radiusY: 5.0 * scale * s,
                        },
                        &brush,
                    );
                    let rays = [
                        ((12.0, 1.5), (12.0, 4.0)),
                        ((12.0, 20.0), (12.0, 22.5)),
                        ((1.5, 12.0), (4.0, 12.0)),
                        ((20.0, 12.0), (22.5, 12.0)),
                        ((4.6, 4.6), (6.3, 6.3)),
                        ((17.7, 17.7), (19.4, 19.4)),
                        ((4.6, 19.4), (6.3, 17.7)),
                        ((17.7, 6.3), (19.4, 4.6)),
                    ];
                    for ((x0, y0), (x1, y1)) in rays {
                        dc.DrawLine(
                            map(x0, y0),
                            map(x1, y1),
                            &brush,
                            1.8 * scale * s,
                            shared.round_stroke(),
                        );
                    }
                }
            }
        } else if let Some(brush) = solid_brush(dc, moon_col) {
            unsafe {
                if let (Ok(e1), Ok(e2), Ok(out)) = (
                    shared.d2d_factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
                        point: map(12.0, 12.0),
                        radiusX: 8.0 * scale * s,
                        radiusY: 8.0 * scale * s,
                    }),
                    shared.d2d_factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
                        point: map(16.5, 8.5),
                        radiusX: 7.0 * scale * s,
                        radiusY: 7.0 * scale * s,
                    }),
                    shared.d2d_factory.CreatePathGeometry(),
                ) {
                    if let Ok(sink) = out.Open() {
                        let _ = e1.CombineWithGeometry(
                            &e2,
                            D2D1_COMBINE_MODE_EXCLUDE,
                            None,
                            0.25,
                            &sink,
                        );
                        let _ = sink.Close();
                        dc.FillGeometry(&out, &brush, None);
                    }
                }
            }
        }
    };

    let draw_cloud = |dx: f32, dy: f32, col: D2D1_COLOR_F| {
        if let Some(brush) = solid_brush(dc, col) {
            let p = |px: f32, py: f32| pt(px + dx, py + dy);
            unsafe {
                if let Ok(path) = shared.d2d_factory.CreatePathGeometry() {
                    if let Ok(sink) = path.Open() {
                        sink.BeginFigure(p(7.0, 19.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(p(17.5, 19.0));
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(17.5, 10.0),
                            size: D2D_SIZE_F {
                                width: 4.5 * s,
                                height: 4.5 * s,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(6.2, 11.6),
                            size: D2D_SIZE_F {
                                width: 6.0 * s,
                                height: 6.0 * s,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: p(7.0, 19.0),
                            size: D2D_SIZE_F {
                                width: 3.75 * s,
                                height: 3.75 * s,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        if sink.Close().is_ok() {
                            dc.FillGeometry(&path, &brush, None);
                        }
                    }
                }
            }
        }
    };

    match kind {
        WeatherKind::Clear => draw_sky(1.0, 0.0, 0.0),
        WeatherKind::PartlyCloudy => {
            draw_sky(0.62, -3.2, -3.4);
            draw_cloud(1.5, 1.5, cloud_light);
        }
        WeatherKind::Cloudy => draw_cloud(0.0, -1.0, cloud_gray),
        WeatherKind::Fog => {
            if let Some(brush) = solid_brush(dc, cloud_gray) {
                unsafe {
                    for (x0, x1, ly) in [(4.0, 20.0, 9.0), (6.0, 18.0, 13.0), (4.0, 20.0, 17.0)] {
                        dc.DrawLine(
                            pt(x0, ly),
                            pt(x1, ly),
                            &brush,
                            2.0 * s,
                            shared.round_stroke(),
                        );
                    }
                }
            }
        }
        WeatherKind::Drizzle => {
            draw_cloud(0.0, -4.0, cloud_gray);
            if let Some(brush) = solid_brush(dc, water_col) {
                unsafe {
                    for ((x0, y0), (x1, y1)) in [
                        ((9.0, 18.5), (8.5, 20.0)),
                        ((15.0, 18.5), (14.5, 20.0)),
                        ((12.0, 20.5), (11.5, 22.0)),
                    ] {
                        dc.DrawLine(
                            pt(x0, y0),
                            pt(x1, y1),
                            &brush,
                            1.6 * s,
                            shared.round_stroke(),
                        );
                    }
                }
            }
        }
        WeatherKind::Rain => {
            draw_cloud(0.0, -4.0, cloud_gray);
            if let Some(brush) = solid_brush(dc, water_col) {
                unsafe {
                    for ((x0, y0), (x1, y1)) in [
                        ((8.5, 18.0), (7.3, 21.5)),
                        ((12.5, 18.0), (11.3, 21.5)),
                        ((16.5, 18.0), (15.3, 21.5)),
                    ] {
                        dc.DrawLine(
                            pt(x0, y0),
                            pt(x1, y1),
                            &brush,
                            1.7 * s,
                            shared.round_stroke(),
                        );
                    }
                }
            }
        }
        WeatherKind::Snow => {
            draw_cloud(0.0, -4.0, cloud_gray);
            if let Some(brush) = solid_brush(dc, white_col) {
                unsafe {
                    for (cx, cy) in [(8.0, 19.0), (12.0, 21.5), (16.0, 19.0)] {
                        dc.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(cx, cy),
                                radiusX: 1.3 * s,
                                radiusY: 1.3 * s,
                            },
                            &brush,
                        );
                    }
                }
            }
        }
        WeatherKind::Thunder => {
            draw_cloud(0.0, -4.0, cloud_gray);
            if let Some(brush) = solid_brush(dc, sun_col) {
                unsafe {
                    if let Ok(path) = shared.d2d_factory.CreatePathGeometry() {
                        if let Ok(sink) = path.Open() {
                            let pts = [
                                (12.8, 15.0),
                                (9.6, 19.6),
                                (12.0, 19.6),
                                (10.6, 23.2),
                                (15.2, 17.8),
                                (12.6, 17.8),
                                (14.2, 15.0),
                            ];
                            sink.BeginFigure(pt(pts[0].0, pts[0].1), D2D1_FIGURE_BEGIN_FILLED);
                            for &(px, py) in &pts[1..] {
                                sink.AddLine(pt(px, py));
                            }
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            if sink.Close().is_ok() {
                                dc.FillGeometry(&path, &brush, None);
                            }
                        }
                    }
                }
            }
        }
    }
}

const _: fn() = || {
    let _ = RECT::default();
    let _ = D2D1_BEZIER_SEGMENT::default();
    let _ = D2D1_BORDER_MODE_SOFT;
};
