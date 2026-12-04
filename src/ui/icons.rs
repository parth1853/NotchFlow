// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::ui::d2d::{solid_brush, D2dShared};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
};
use windows_numerics::Vector2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Home,
    Bell,
    Calendar,
    Todo,
    Notes,
    Shelf,
    Sun,
    Apps,
    Wallpaper,
    Gear,
    Power,
    Check,
    Close,
    Volume,
    VolumeMute,
    Brightness,
    Battery,
    Timer,
    Mic,
    MicMute,
    Camera,
    Play,
    Pause,
    Previous,
    Next,
    Clipboard,
    Paste,
    Lock,
    Device,
    Music,
}

/// Renders crisp vector icons on a 24x24 design grid centered inside `rect`.
/// Never depends on external icon fonts (zero missing-glyph boxes on any Windows build).
pub fn draw_icon(
    dc: &ID2D1DeviceContext,
    shared: &D2dShared,
    kind: IconKind,
    rect: D2D_RECT_F,
    size: f32,
    color: D2D1_COLOR_F,
) {
    let Some(brush) = solid_brush(dc, color) else {
        return;
    };
    let rw = (rect.right - rect.left).max(1.0);
    let rh = (rect.bottom - rect.top).max(1.0);
    let box_sz = size.min(rw).min(rh).max(8.0);
    let ox = rect.left + (rw - box_sz) * 0.5;
    let oy = rect.top + (rh - box_sz) * 0.5;
    let s = box_sz / 24.0;
    let pt = |x: f32, y: f32| Vector2 {
        X: ox + x * s,
        Y: oy + y * s,
    };
    let stroke_w = (1.8 * s).max(1.2);
    let round = shared.round_stroke();

    let draw_poly = |pts: &[(f32, f32)], closed: bool, fill: bool, sw: f32| unsafe {
        if pts.is_empty() {
            return;
        }
        if let Ok(path) = shared.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(
                    pt(pts[0].0, pts[0].1),
                    if fill { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW },
                );
                for &(px, py) in &pts[1..] {
                    sink.AddLine(pt(px, py));
                }
                sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                if sink.Close().is_ok() {
                    if fill {
                        dc.FillGeometry(&path, &brush, None);
                    } else {
                        dc.DrawGeometry(&path, &brush, sw, round);
                    }
                }
            }
        }
    };

    unsafe {
        match kind {
            IconKind::Check => {
                draw_poly(&[(5.0, 12.5), (10.0, 17.5), (19.0, 7.0)], false, false, stroke_w * 1.25);
            }
            IconKind::Close => {
                dc.DrawLine(pt(6.5, 6.5), pt(17.5, 17.5), &brush, stroke_w, round);
                dc.DrawLine(pt(17.5, 6.5), pt(6.5, 17.5), &brush, stroke_w, round);
            }
            IconKind::Home => {
                draw_poly(&[(3.5, 11.5), (12.0, 4.0), (20.5, 11.5)], false, false, stroke_w);
                draw_poly(&[(6.0, 10.5), (6.0, 19.5), (10.0, 19.5), (10.0, 14.5), (14.0, 14.5), (14.0, 19.5), (18.0, 19.5), (18.0, 10.5)], false, false, stroke_w);
            }
            IconKind::Bell => {
                draw_poly(
                    &[(6.5, 16.5), (6.5, 11.0), (8.0, 7.2), (12.0, 5.5), (16.0, 7.2), (17.5, 11.0), (17.5, 16.5)],
                    false,
                    false,
                    stroke_w,
                );
                dc.DrawLine(pt(4.5, 16.5), pt(19.5, 16.5), &brush, stroke_w, round);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(12.0, 19.5), radiusX: 1.7 * s, radiusY: 1.7 * s }, &brush);
                dc.DrawLine(pt(12.0, 3.5), pt(12.0, 5.5), &brush, stroke_w, round);
            }
            IconKind::Calendar => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 4.0 * s,
                        top: oy + 5.5 * s,
                        right: ox + 20.0 * s,
                        bottom: oy + 20.0 * s,
                    },
                    radiusX: 2.5 * s,
                    radiusY: 2.5 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                dc.DrawLine(pt(4.0, 10.0), pt(20.0, 10.0), &brush, stroke_w, round);
                dc.DrawLine(pt(8.5, 3.5), pt(8.5, 7.0), &brush, stroke_w, round);
                dc.DrawLine(pt(15.5, 3.5), pt(15.5, 7.0), &brush, stroke_w, round);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(9.0, 14.5), radiusX: 1.3 * s, radiusY: 1.3 * s }, &brush);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(15.0, 14.5), radiusX: 1.3 * s, radiusY: 1.3 * s }, &brush);
            }
            IconKind::Todo => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 4.0 * s,
                        top: oy + 4.0 * s,
                        right: ox + 20.0 * s,
                        bottom: oy + 20.0 * s,
                    },
                    radiusX: 3.5 * s,
                    radiusY: 3.5 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                draw_poly(&[(7.5, 12.2), (10.6, 15.4), (16.8, 8.8)], false, false, stroke_w);
            }
            IconKind::Notes => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 4.5 * s,
                        top: oy + 3.5 * s,
                        right: ox + 19.5 * s,
                        bottom: oy + 20.5 * s,
                    },
                    radiusX: 2.5 * s,
                    radiusY: 2.5 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                dc.DrawLine(pt(8.0, 9.0), pt(16.0, 9.0), &brush, stroke_w * 0.9, round);
                dc.DrawLine(pt(8.0, 13.0), pt(16.0, 13.0), &brush, stroke_w * 0.9, round);
                dc.DrawLine(pt(8.0, 17.0), pt(13.0, 17.0), &brush, stroke_w * 0.9, round);
            }
            IconKind::Shelf => {
                draw_poly(
                    &[(3.5, 6.5), (9.5, 6.5), (11.5, 9.0), (20.5, 9.0), (20.5, 18.5), (3.5, 18.5)],
                    true,
                    false,
                    stroke_w,
                );
            }
            IconKind::Sun | IconKind::Brightness => {
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(12.0, 12.0), radiusX: 4.5 * s, radiusY: 4.5 * s }, &brush);
                let rays = [
                    ((12.0, 2.5), (12.0, 5.0)),
                    ((12.0, 19.0), (12.0, 21.5)),
                    ((2.5, 12.0), (5.0, 12.0)),
                    ((19.0, 12.0), (21.5, 12.0)),
                    ((5.2, 5.2), (7.0, 7.0)),
                    ((17.0, 17.0), (18.8, 18.8)),
                    ((5.2, 18.8), (7.0, 17.0)),
                    ((17.0, 7.0), (18.8, 5.2)),
                ];
                for ((x0, y0), (x1, y1)) in rays {
                    dc.DrawLine(pt(x0, y0), pt(x1, y1), &brush, stroke_w, round);
                }
            }
            IconKind::Apps => {
                for gy in [5.0f32, 13.5] {
                    for gx in [5.0f32, 13.5] {
                        let r = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: ox + gx * s,
                                top: oy + gy * s,
                                right: ox + (gx + 5.5) * s,
                                bottom: oy + (gy + 5.5) * s,
                            },
                            radiusX: 1.5 * s,
                            radiusY: 1.5 * s,
                        };
                        dc.DrawRoundedRectangle(&r, &brush, stroke_w * 0.9, round);
                    }
                }
            }
            IconKind::Wallpaper => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 3.5 * s,
                        top: oy + 5.0 * s,
                        right: ox + 20.5 * s,
                        bottom: oy + 19.0 * s,
                    },
                    radiusX: 2.5 * s,
                    radiusY: 2.5 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                draw_poly(&[(5.5, 17.0), (10.0, 12.0), (13.5, 15.2), (16.5, 12.8), (19.0, 17.0)], false, false, stroke_w * 0.9);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(8.5, 9.0), radiusX: 1.4 * s, radiusY: 1.4 * s }, &brush);
            }
            IconKind::Gear => {
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(12.0, 12.0), radiusX: 5.5 * s, radiusY: 5.5 * s }, &brush, stroke_w, round);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(12.0, 12.0), radiusX: 2.0 * s, radiusY: 2.0 * s }, &brush);
                for k in 0..8 {
                    let ang = (k as f32) * std::f32::consts::FRAC_PI_4;
                    let (ca, sa) = (ang.cos(), ang.sin());
                    dc.DrawLine(
                        pt(12.0 + ca * 5.8, 12.0 + sa * 5.8),
                        pt(12.0 + ca * 8.8, 12.0 + sa * 8.8),
                        &brush,
                        stroke_w * 1.1,
                        round,
                    );
                }
            }
            IconKind::Power => {
                if let Ok(path) = shared.d2d_factory.CreatePathGeometry() {
                    if let Ok(sink) = path.Open() {
                        sink.BeginFigure(pt(7.2, 7.2), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT {
                            point: pt(16.8, 7.2),
                            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                width: 6.8 * s,
                                height: 6.8 * s,
                            },
                            rotationAngle: 0.0,
                            sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                            arcSize: windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_LARGE,
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        if sink.Close().is_ok() {
                            dc.DrawGeometry(&path, &brush, stroke_w, round);
                        }
                    }
                }
                dc.DrawLine(pt(12.0, 4.0), pt(12.0, 11.5), &brush, stroke_w, round);
            }
            IconKind::Volume => {
                draw_poly(&[(4.5, 9.5), (8.5, 9.5), (13.0, 5.5), (13.0, 18.5), (8.5, 14.5), (4.5, 14.5)], true, true, stroke_w);
                dc.DrawLine(pt(16.2, 9.0), pt(16.2, 15.0), &brush, stroke_w, round);
                dc.DrawLine(pt(19.2, 6.8), pt(19.2, 17.2), &brush, stroke_w, round);
            }
            IconKind::VolumeMute => {
                draw_poly(&[(4.0, 9.5), (8.0, 9.5), (12.5, 5.5), (12.5, 18.5), (8.0, 14.5), (4.0, 14.5)], true, true, stroke_w);
                dc.DrawLine(pt(15.5, 9.0), pt(20.5, 15.0), &brush, stroke_w, round);
                dc.DrawLine(pt(20.5, 9.0), pt(15.5, 15.0), &brush, stroke_w, round);
            }
            IconKind::Battery => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 3.0 * s,
                        top: oy + 7.0 * s,
                        right: ox + 19.0 * s,
                        bottom: oy + 17.0 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                dc.FillRectangle(
                    &D2D_RECT_F { left: ox + 5.5 * s, top: oy + 9.5 * s, right: ox + 14.5 * s, bottom: oy + 14.5 * s },
                    &brush,
                );
                dc.FillRectangle(
                    &D2D_RECT_F { left: ox + 19.5 * s, top: oy + 10.0 * s, right: ox + 21.5 * s, bottom: oy + 14.0 * s },
                    &brush,
                );
            }
            IconKind::Timer => {
                dc.DrawEllipse(&D2D1_ELLIPSE { point: pt(12.0, 13.0), radiusX: 7.0 * s, radiusY: 7.0 * s }, &brush, stroke_w, round);
                dc.DrawLine(pt(9.5, 4.0), pt(14.5, 4.0), &brush, stroke_w, round);
                dc.DrawLine(pt(12.0, 13.0), pt(12.0, 8.8), &brush, stroke_w, round);
                dc.DrawLine(pt(12.0, 13.0), pt(15.2, 13.0), &brush, stroke_w, round);
            }
            IconKind::Mic | IconKind::MicMute => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 9.0 * s,
                        top: oy + 4.0 * s,
                        right: ox + 15.0 * s,
                        bottom: oy + 14.0 * s,
                    },
                    radiusX: 3.0 * s,
                    radiusY: 3.0 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                draw_poly(&[(6.5, 11.5), (6.5, 15.0), (9.0, 17.2), (15.0, 17.2), (17.5, 15.0), (17.5, 11.5)], false, false, stroke_w);
                dc.DrawLine(pt(12.0, 17.5), pt(12.0, 20.5), &brush, stroke_w, round);
                dc.DrawLine(pt(9.0, 20.5), pt(15.0, 20.5), &brush, stroke_w, round);
                if kind == IconKind::MicMute {
                    dc.DrawLine(pt(5.0, 5.0), pt(19.0, 19.0), &brush, stroke_w * 1.1, round);
                }
            }
            IconKind::Camera => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 3.5 * s,
                        top: oy + 7.0 * s,
                        right: ox + 15.5 * s,
                        bottom: oy + 17.0 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                draw_poly(&[(15.8, 10.5), (20.5, 7.5), (20.5, 16.5), (15.8, 13.5)], true, true, stroke_w);
            }
            IconKind::Play => {
                draw_poly(&[(7.0, 5.0), (19.0, 12.0), (7.0, 19.0)], true, true, stroke_w);
            }
            IconKind::Pause => {
                let b1 = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: ox + 6.5 * s, top: oy + 5.5 * s, right: ox + 10.2 * s, bottom: oy + 18.5 * s },
                    radiusX: 1.2 * s,
                    radiusY: 1.2 * s,
                };
                let b2 = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: ox + 13.8 * s, top: oy + 5.5 * s, right: ox + 17.5 * s, bottom: oy + 18.5 * s },
                    radiusX: 1.2 * s,
                    radiusY: 1.2 * s,
                };
                dc.FillRoundedRectangle(&b1, &brush);
                dc.FillRoundedRectangle(&b2, &brush);
            }
            IconKind::Previous => {
                dc.FillRectangle(
                    &D2D_RECT_F { left: ox + 5.5 * s, top: oy + 6.0 * s, right: ox + 8.0 * s, bottom: oy + 18.0 * s },
                    &brush,
                );
                draw_poly(&[(18.5, 5.5), (9.5, 12.0), (18.5, 18.5)], true, true, stroke_w);
            }
            IconKind::Next => {
                draw_poly(&[(5.5, 5.5), (14.5, 12.0), (5.5, 18.5)], true, true, stroke_w);
                dc.FillRectangle(
                    &D2D_RECT_F { left: ox + 16.0 * s, top: oy + 6.0 * s, right: ox + 18.5 * s, bottom: oy + 18.0 * s },
                    &brush,
                );
            }
            IconKind::Clipboard | IconKind::Paste => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 5.5 * s,
                        top: oy + 5.5 * s,
                        right: ox + 18.5 * s,
                        bottom: oy + 20.0 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                let clip = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 9.0 * s,
                        top: oy + 3.5 * s,
                        right: ox + 15.0 * s,
                        bottom: oy + 7.0 * s,
                    },
                    radiusX: 1.2 * s,
                    radiusY: 1.2 * s,
                };
                dc.FillRoundedRectangle(&clip, &brush);
            }
            IconKind::Lock => {
                let body = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 5.5 * s,
                        top: oy + 10.5 * s,
                        right: ox + 18.5 * s,
                        bottom: oy + 20.0 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                dc.DrawRoundedRectangle(&body, &brush, stroke_w, round);
                draw_poly(&[(8.0, 10.5), (8.0, 6.8), (10.0, 4.8), (14.0, 4.8), (16.0, 6.8), (16.0, 10.5)], false, false, stroke_w);
            }
            IconKind::Device => {
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 4.0 * s,
                        top: oy + 6.0 * s,
                        right: ox + 20.0 * s,
                        bottom: oy + 16.5 * s,
                    },
                    radiusX: 2.0 * s,
                    radiusY: 2.0 * s,
                };
                dc.DrawRoundedRectangle(&r, &brush, stroke_w, round);
                dc.DrawLine(pt(8.5, 19.5), pt(15.5, 19.5), &brush, stroke_w, round);
                dc.DrawLine(pt(12.0, 16.5), pt(12.0, 19.5), &brush, stroke_w, round);
            }
            IconKind::Music => {
                draw_poly(&[(10.0, 16.0), (10.0, 6.0), (18.5, 4.5), (18.5, 14.5)], false, false, stroke_w);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(8.2, 17.0), radiusX: 2.5 * s, radiusY: 2.0 * s }, &brush);
                dc.FillEllipse(&D2D1_ELLIPSE { point: pt(16.7, 15.5), radiusX: 2.5 * s, radiusY: 2.0 * s }, &brush);
            }
        }
    }
}
