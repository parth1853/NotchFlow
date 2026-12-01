// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn to_rgba(self, a: u8) -> [u8; 4] {
        [self.r, self.g, self.b, a]
    }
}

pub fn parse_hex_color(s: &str) -> Option<Rgb> {
    let s = s.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Rgb::new(r, g, b))
    } else if hex.len() == 8 {
        // #AARRGGBB
        let r = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let g = u8::from_str_radix(&hex[4..6], 16).ok()?;
        let b = u8::from_str_radix(&hex[6..8], 16).ok()?;
        Some(Rgb::new(r, g, b))
    } else {
        None
    }
}

pub fn mix(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    let t = amount.clamp(0.0, 1.0);
    Rgb {
        r: (a.r as f64 + (b.r as f64 - a.r as f64) * t).round() as u8,
        g: (a.g as f64 + (b.g as f64 - a.g as f64) * t).round() as u8,
        b: (a.b as f64 + (b.b as f64 - a.b as f64) * t).round() as u8,
    }
}

pub fn is_vivid(c: Rgb) -> bool {
    let (_, s, l) = to_hsl(c);
    s > 0.15 && l > 0.08 && l < 0.95
}

pub fn readable(c: Rgb) -> Rgb {
    let (h, s, l) = to_hsl(c);
    from_hsl(h, s.clamp(0.35, 0.9), l.clamp(0.55, 0.72))
}

/// Extracts dominant vibrant hue from BGRA8 pixels (sampled down to a ~32x32 grid).
pub fn vibrant_from_bgra(pixels: &[u8], width: u32, height: u32) -> Option<Rgb> {
    if width == 0 || height == 0 || pixels.len() < (width as usize * height as usize * 4) {
        return None;
    }
    const BUCKETS: usize = 12;
    let mut weight = [0.0f64; BUCKETS];
    let mut rs = [0.0f64; BUCKETS];
    let mut gs = [0.0f64; BUCKETS];
    let mut bs = [0.0f64; BUCKETS];

    let step_x = (width / 32).max(1);
    let step_y = (height / 32).max(1);

    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            let i = ((y * width + x) * 4) as usize;
            let b = pixels[i];
            let g = pixels[i + 1];
            let r = pixels[i + 2];
            let a = pixels[i + 3];
            if a >= 16 {
                let c = Rgb::new(r, g, b);
                let (hue, sat, light) = to_hsl(c);
                let w = sat * sat * (1.0 - (light - 0.5).abs() * 2.0);
                if w > 0.01 {
                    let k = ((hue / 360.0 * BUCKETS as f64) as usize) % BUCKETS;
                    weight[k] += w;
                    rs[k] += r as f64 * w;
                    gs[k] += g as f64 * w;
                    bs[k] += b as f64 * w;
                }
            }
            x += step_x;
        }
        y += step_y;
    }

    let mut best = 0;
    for i in 1..BUCKETS {
        if weight[i] > weight[best] {
            best = i;
        }
    }
    if weight[best] <= 0.0 {
        return None;
    }
    Some(Rgb::new(
        (rs[best] / weight[best]) as u8,
        (gs[best] / weight[best]) as u8,
        (bs[best] / weight[best]) as u8,
    ))
}

pub fn to_hsl(c: Rgb) -> (f64, f64, f64) {
    let r = c.r as f64 / 255.0;
    let g = c.g as f64 / 255.0;
    let b = c.b as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min) < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-9 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-9 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

pub fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    fn channel(p: f64, q: f64, mut t: f64) -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    }
    let hk = h / 360.0;
    let q2 = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p2 = 2.0 * l - q2;
    Rgb::new(
        (channel(p2, q2, hk + 1.0 / 3.0) * 255.0).round() as u8,
        (channel(p2, q2, hk) * 255.0).round() as u8,
        (channel(p2, q2, hk - 1.0 / 3.0) * 255.0).round() as u8,
    )
}
