// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::sync::Arc;
use std::time::Duration;
use windows::core::{w, Interface};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapDecoder,
    IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

const MAX_FRAMES: usize = 300;
const MAX_TOTAL_PIXELS: usize = 8_000_000;

#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA8 bytes (`width * height * 4`).
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Artwork {
    pub still: DecodedFrame,
    pub frames: Option<Vec<DecodedFrame>>,
    pub delays: Option<Vec<Duration>>,
}

impl Artwork {
    pub fn is_animated(&self) -> bool {
        self.frames.as_ref().is_some_and(|f| f.len() > 1)
    }

    pub fn decode(data: &[u8], max_size: u32) -> Option<Arc<Self>> {
        if data.is_empty() {
            return None;
        }
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let need_uninit = hr.is_ok();
            let result = decode_inner(data, max_size);
            if need_uninit {
                CoUninitialize();
            }
            result.map(Arc::new)
        }
    }
}

unsafe fn decode_inner(data: &[u8], max_size: u32) -> Option<Artwork> {
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let stream = factory.CreateStream().ok()?;
    stream.InitializeFromMemory(data).ok()?;

    let decoder: IWICBitmapDecoder = factory
        .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
        .ok()?;

    let frame_count = decoder.GetFrameCount().ok()?;
    if frame_count == 0 {
        return None;
    }

    let is_gif = data.len() > 6 && &data[0..3] == b"GIF";
    if is_gif && frame_count > 1 {
        if let Some(anim) = decode_gif(&factory, &decoder, frame_count, max_size) {
            return Some(anim);
        }
    }

    let frame = decoder.GetFrame(0).ok()?;
    let (mut w, mut h) = (0u32, 0u32);
    frame.GetSize(&mut w, &mut h).ok()?;
    if w == 0 || h == 0 {
        return None;
    }

    let source: IWICBitmapSource = frame.cast().ok()?;
    let (out_w, out_h, scaled_source) = if w.max(h) > max_size {
        let scale = max_size as f64 / w.max(h) as f64;
        let nw = (w as f64 * scale).round().max(1.0) as u32;
        let nh = (h as f64 * scale).round().max(1.0) as u32;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&source, nw, nh, WICBitmapInterpolationModeFant)
            .ok()?;
        (nw, nh, scaler.cast::<IWICBitmapSource>().ok()?)
    } else {
        (w, h, source)
    };

    let pixels = to_pbgra(&factory, &scaled_source, out_w, out_h)?;
    Some(Artwork {
        still: DecodedFrame {
            width: out_w,
            height: out_h,
            pixels,
        },
        frames: None,
        delays: None,
    })
}

unsafe fn decode_gif(
    factory: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
    frame_count: u32,
    max_size: u32,
) -> Option<Artwork> {
    let first = decoder.GetFrame(0).ok()?;
    let (mut src_w, mut src_h) = (0u32, 0u32);
    if let Ok(meta) = decoder.GetMetadataQueryReader() {
        src_w = read_u16(&meta, w!("/logscrdesc/Width")).unwrap_or(0) as u32;
        src_h = read_u16(&meta, w!("/logscrdesc/Height")).unwrap_or(0) as u32;
    }
    if src_w == 0 || src_h == 0 {
        first.GetSize(&mut src_w, &mut src_h).ok()?;
    }
    if src_w == 0 || src_h == 0 {
        return None;
    }

    let scale = (max_size as f64 / src_w.max(src_h) as f64).min(1.0);
    let out_w = (src_w as f64 * scale).ceil().max(1.0) as u32;
    let out_h = (src_h as f64 * scale).ceil().max(1.0) as u32;

    let mut count = (frame_count as usize).min(MAX_FRAMES);
    let px_per_frame = (out_w as usize) * (out_h as usize);
    if px_per_frame * count > MAX_TOTAL_PIXELS {
        count = (MAX_TOTAL_PIXELS / px_per_frame.max(1)).max(1);
    }
    if count <= 1 {
        return None;
    }

    let mut frames = Vec::with_capacity(count);
    let mut delays = Vec::with_capacity(count);
    let mut canvas = vec![0u8; px_per_frame * 4];
    let mut restore_point: Option<Vec<u8>> = None;
    let mut last_disposal = 0u8;
    let mut last_rect = (0u32, 0u32, 0u32, 0u32);

    for i in 0..count {
        let frame = decoder.GetFrame(i as u32).ok()?;
        let (mut fw, mut fh) = (0u32, 0u32);
        frame.GetSize(&mut fw, &mut fh).ok()?;
        let (mut left, mut top, mut disposal, mut delay_cs) = (0u32, 0u32, 0u8, 0u16);
        if let Ok(meta) = frame.GetMetadataQueryReader() {
            left = read_u16(&meta, w!("/imgdesc/Left")).unwrap_or(0) as u32;
            top = read_u16(&meta, w!("/imgdesc/Top")).unwrap_or(0) as u32;
            disposal = read_u8(&meta, w!("/grctlext/Disposal")).unwrap_or(0);
            delay_cs = read_u16(&meta, w!("/grctlext/Delay")).unwrap_or(0);
        }
        delays.push(Duration::from_millis(if delay_cs <= 1 {
            100
        } else {
            delay_cs as u64 * 10
        }));

        if last_disposal == 3 {
            if let Some(ref prev) = restore_point {
                canvas.copy_from_slice(prev);
            }
        } else if last_disposal == 2 {
            let (lx, ly, lw, lh) = last_rect;
            let x0 = ((lx as f64 * scale).floor() as u32).min(out_w);
            let y0 = ((ly as f64 * scale).floor() as u32).min(out_h);
            let x1 = (((lx + lw) as f64 * scale).ceil() as u32).min(out_w);
            let y1 = (((ly + lh) as f64 * scale).ceil() as u32).min(out_h);
            for y in y0..y1 {
                let row = (y * out_w) as usize;
                for x in x0..x1 {
                    let p = (row + x as usize) * 4;
                    canvas[p..p + 4].fill(0);
                }
            }
        }

        if disposal == 3 {
            restore_point = Some(canvas.clone());
        }

        let dst_x = ((left as f64 * scale).round() as u32).min(out_w);
        let dst_y = ((top as f64 * scale).round() as u32).min(out_h);
        let dst_w = ((fw as f64 * scale).round() as u32).max(1).min(out_w - dst_x);
        let dst_h = ((fh as f64 * scale).round() as u32).max(1).min(out_h - dst_y);

        let src: IWICBitmapSource = frame.cast().ok()?;
        let scaled = if dst_w != fw || dst_h != fh {
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&src, dst_w, dst_h, WICBitmapInterpolationModeFant)
                .ok()?;
            scaler.cast::<IWICBitmapSource>().ok()?
        } else {
            src
        };

        if let Some(patch) = to_pbgra(factory, &scaled, dst_w, dst_h) {
            for py in 0..dst_h {
                let cy = dst_y + py;
                for px in 0..dst_w {
                    let cx = dst_x + px;
                    let si = ((py * dst_w + px) * 4) as usize;
                    let di = ((cy * out_w + cx) * 4) as usize;
                    let sa = patch[si + 3] as u32;
                    if sa == 255 {
                        canvas[di..di + 4].copy_from_slice(&patch[si..si + 4]);
                    } else if sa > 0 {
                        let inv = 255 - sa;
                        canvas[di] = (patch[si] as u32 + (canvas[di] as u32 * inv) / 255) as u8;
                        canvas[di + 1] =
                            (patch[si + 1] as u32 + (canvas[di + 1] as u32 * inv) / 255) as u8;
                        canvas[di + 2] =
                            (patch[si + 2] as u32 + (canvas[di + 2] as u32 * inv) / 255) as u8;
                        canvas[di + 3] = (sa + (canvas[di + 3] as u32 * inv) / 255) as u8;
                    }
                }
            }
        }

        frames.push(DecodedFrame {
            width: out_w,
            height: out_h,
            pixels: canvas.clone(),
        });
        last_disposal = disposal;
        last_rect = (left, top, fw, fh);
    }

    let still = frames[0].clone();
    Some(Artwork {
        still,
        frames: Some(frames),
        delays: Some(delays),
    })
}

unsafe fn to_pbgra(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    w: u32,
    h: u32,
) -> Option<Vec<u8>> {
    let converter = factory.CreateFormatConverter().ok()?;
    converter
        .Initialize(
            source,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .ok()?;
    let stride = w * 4;
    let mut pixels = vec![0u8; (stride * h) as usize];
    converter
        .CopyPixels(std::ptr::null(), stride, &mut pixels)
        .ok()?;
    Some(pixels)
}

unsafe fn read_u16(
    meta: &windows::Win32::Graphics::Imaging::IWICMetadataQueryReader,
    name: windows::core::PCWSTR,
) -> Option<u16> {
    let mut pv = PROPVARIANT::default();
    if meta.GetMetadataByName(name, &mut pv).is_ok() {
        let val = u16::try_from(&pv).ok();
        return val;
    }
    None
}

unsafe fn read_u8(
    meta: &windows::Win32::Graphics::Imaging::IWICMetadataQueryReader,
    name: windows::core::PCWSTR,
) -> Option<u8> {
    let mut pv = PROPVARIANT::default();
    if meta.GetMetadataByName(name, &mut pv).is_ok() {
        let val = u16::try_from(&pv).ok().map(|v| v as u8);
        return val;
    }
    None
}
