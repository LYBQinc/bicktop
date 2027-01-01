//! Procedural scenic landscape + toggleable Bicktop-logo calibration bars
//! used for live optical filter preview cards and the physics optical bench screen.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use bicktop_core::GlassFilterKind;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_ROUNDED_RECT,
    ID2D1Geometry, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::Interface;

use super::layout::DipRect;

pub const PREVIEW_W: u32 = 136;
pub const PREVIEW_H: u32 = 88;

type PreviewCache = Mutex<HashMap<(GlassFilterKind, bool), Vec<u8>>>;

fn preview_cache() -> &'static PreviewCache {
    static CACHE: OnceLock<PreviewCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn base_cache(show_calibration: bool) -> Vec<u8> {
    static LANDSCAPE: OnceLock<Vec<u8>> = OnceLock::new();
    static WITH_CAL: OnceLock<Vec<u8>> = OnceLock::new();
    let slot = if show_calibration {
        &WITH_CAL
    } else {
        &LANDSCAPE
    };
    slot.get_or_init(|| generate_scene(PREVIEW_W as usize, PREVIEW_H as usize, show_calibration))
        .clone()
}

/// Base scenic alpine sunset landscape in premultiplied BGRA (no calibration bars).
pub fn base_landscape_bgra() -> Vec<u8> {
    base_cache(false)
}

/// Cached per-filter simulated optical preview in premultiplied BGRA.
pub fn render_filter_preview_bgra(kind: GlassFilterKind, show_calibration: bool) -> Vec<u8> {
    let key = (kind, show_calibration);
    if let Ok(guard) = preview_cache().lock()
        && let Some(cached) = guard.get(&key)
    {
        return cached.clone();
    }
    let src = base_cache(show_calibration);
    let out = apply_filter_simulation(kind, &src, PREVIEW_W as usize, PREVIEW_H as usize);
    if let Ok(mut guard) = preview_cache().lock() {
        guard.insert(key, out.clone());
    }
    out
}

/// Draws a premultiplied BGRA buffer inside `bounds`, optionally clipped to rounded corners.
pub fn draw_bgra_bitmap(
    t: &ID2D1RenderTarget,
    bounds: DipRect,
    width: u32,
    height: u32,
    pixels: &[u8],
    corner_radius_dip: f32,
    scale: f32,
) {
    if width == 0 || height == 0 || pixels.len() < (width * height * 4) as usize {
        return;
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let Ok(bitmap) = (unsafe {
        t.CreateBitmap(
            D2D_SIZE_U { width, height },
            Some(pixels.as_ptr().cast()),
            width * 4,
            &props,
        )
    }) else {
        return;
    };
    let dest = D2D_RECT_F {
        left: bounds.x * scale,
        top: bounds.y * scale,
        right: bounds.right() * scale,
        bottom: bounds.bottom() * scale,
    };
    let radius = corner_radius_dip.max(0.0) * scale;
    if radius > 0.5
        && let Ok(factory) = unsafe { t.GetFactory() }
        && let Ok(geom) = unsafe {
            factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                rect: dest,
                radiusX: radius,
                radiusY: radius,
            })
        }
        && let Ok(mask) = geom.cast::<ID2D1Geometry>()
        && let Ok(layer) = unsafe { t.CreateLayer(None) }
    {
        let mut params = D2D1_LAYER_PARAMETERS {
            contentBounds: dest,
            geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe {
            t.PushLayer(&params, &layer);
            std::mem::ManuallyDrop::drop(&mut params.geometricMask);
            t.DrawBitmap(
                &bitmap,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            t.PopLayer();
        }
        return;
    }
    unsafe {
        t.DrawBitmap(
            &bitmap,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
}

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

#[inline]
fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

fn generate_scene(w: usize, h: usize, show_calibration: bool) -> Vec<u8> {
    let mut rgb = vec![[0.0_f32; 3]; w * h];
    let horizon = 0.62_f32;
    let sun_x = 0.76_f32;
    let sun_y = 0.28_f32;

    for y in 0..h {
        let v = y as f32 / (h - 1).max(1) as f32;
        for x in 0..w {
            let u = x as f32 / (w - 1).max(1) as f32;

            // Sky gradient (indigo zenith → cyan mid → coral/amber horizon)
            let sky_t = clamp01(v / horizon);
            let mut col = if sky_t < 0.52 {
                lerp3([0.09, 0.16, 0.36], [0.22, 0.44, 0.66], sky_t / 0.52)
            } else {
                lerp3(
                    [0.22, 0.44, 0.66],
                    [0.98, 0.63, 0.36],
                    (sky_t - 0.52) / 0.48,
                )
            };

            // Sun disk + warm halo
            let aspect = w as f32 / h as f32;
            let dx = (u - sun_x) * aspect;
            let dy = v - sun_y;
            let d = (dx * dx + dy * dy).sqrt();
            let halo = (-d * 4.8).exp() * 0.62;
            col = [
                col[0] + halo * 1.0,
                col[1] + halo * 0.76,
                col[2] + halo * 0.42,
            ];
            if d < 0.085 {
                let core = clamp01((0.085 - d) / 0.018);
                col = lerp3(col, [1.0, 0.96, 0.82], core);
            }

            // Layered mountain silhouettes
            let far_ridge = 0.44
                - 0.12 * (u * 5.2 - 0.4).sin().abs()
                - 0.07 * (u * 11.4 + 1.1).sin()
                - 0.03 * (u * 23.0).cos();
            let mid_ridge =
                0.52 - 0.11 * ((u - 0.28) * 6.8).sin().abs() - 0.05 * (u * 14.2 + 0.7).cos();

            // Far sunlit alpine range
            if v >= far_ridge && v < horizon {
                let slope = (u * 5.2 - 0.4).cos();
                let snow = clamp01((0.46 - v) * 8.0);
                let base = if slope > 0.0 {
                    [0.52, 0.56, 0.70]
                } else {
                    [0.24, 0.28, 0.44]
                };
                col = lerp3(
                    base,
                    [0.98, 0.90, 0.86],
                    snow * if slope > 0.0 { 0.88 } else { 0.45 },
                );
            }

            // Mid crisp dark teal/blue mountain ridge
            if v >= mid_ridge && v < horizon {
                let depth = clamp01((v - mid_ridge) / (horizon - mid_ridge).max(0.01));
                let facet = ((u - 0.28) * 6.8).cos();
                let c = if facet > 0.0 {
                    lerp3([0.28, 0.42, 0.52], [0.10, 0.20, 0.29], depth)
                } else {
                    lerp3([0.11, 0.17, 0.28], [0.07, 0.12, 0.20], depth)
                };
                col = c;
            }

            // Reflective alpine lake below horizon
            if v >= horizon {
                let lv = clamp01((v - horizon) / (1.0 - horizon));
                let ripple = (v * 95.0 + u * 8.0).sin() * 0.012;
                let mirror_u = clamp01(u + ripple);
                let mut water = lerp3([0.82, 0.58, 0.42], [0.07, 0.24, 0.34], lv.powf(0.65));
                // Sun reflection shimmer path
                let sun_dx = (mirror_u - sun_x).abs();
                let shimmer = (-sun_dx * (14.0 - lv * 7.0)).exp()
                    * (0.45 + 0.55 * ((v * 140.0 + u * 15.0).sin() * 0.5 + 0.5));
                water = [
                    water[0] + shimmer * 0.72,
                    water[1] + shimmer * 0.56,
                    water[2] + shimmer * 0.30,
                ];
                // Subtle shoreline darkening
                col = lerp3(water, [0.05, 0.11, 0.16], (lv * 1.4 - 0.85).max(0.0));
            }

            // Foreground pine silhouette framing left/right bottom corners
            let tree_wave = ((u * 46.0).sin().abs() * 0.65 + (u * 93.0).cos().abs() * 0.35) * 0.07;
            let edge_weight = (0.28 - u).max(0.0) * 1.3 + (u - 0.74).max(0.0) * 1.35;
            if edge_weight > 0.0 && v > horizon + 0.10 - edge_weight * 0.58 - tree_wave {
                col = [0.04, 0.07, 0.09];
            }

            rgb[y * w + x] = [clamp01(col[0]), clamp01(col[1]), clamp01(col[2])];
        }
    }

    if show_calibration {
        overlay_bicktop_calibration(&mut rgb, w, h);
    }

    let mut bgra = vec![0_u8; w * h * 4];
    for i in 0..w * h {
        let [r, g, b] = rgb[i];
        bgra[i * 4] = (b * 255.0).round() as u8;
        bgra[i * 4 + 1] = (g * 255.0).round() as u8;
        bgra[i * 4 + 2] = (r * 255.0).round() as u8;
        bgra[i * 4 + 3] = 255;
    }
    bgra
}

/// Stamps the Bicktop sharp-corner geometric mark in the center of the preview:
/// - Top-left Q1 open corner (rects 0..2): smooth grayscale calibration strip.
/// - Connected Q2 + Q4 + Q3 strokes (rects 2..12): continuous rainbow spectral strip.
fn overlay_bicktop_calibration(rgb: &mut [[f32; 3]], w: usize, h: usize) {
    let span = 46_u32;
    let (_, rects) = crate::logo::logo_rects_px(span);
    let ox = (w as i32 - span as i32) / 2;
    let oy = (h as i32 - span as i32) / 2 - 4;

    // 1px dark halo outline for high legibility against both bright sky and dark hills.
    for [gx0, gy0, gx1, gy1] in rects {
        for y in (oy + gy0 as i32 - 1)..=(oy + gy1 as i32) {
            if y < 0 || y >= h as i32 {
                continue;
            }
            for x in (ox + gx0 as i32 - 1)..=(ox + gx1 as i32) {
                if x < 0 || x >= w as i32 {
                    continue;
                }
                let p = &mut rgb[y as usize * w + x as usize];
                *p = lerp3(*p, [0.05, 0.06, 0.08], 0.72);
            }
        }
    }

    // Q1 (grayscale strip: black → white flowing cleanly across the L-corner).
    for &[gx0, gy0, gx1, gy1] in &rects[..2] {
        for y in gy0..gy1 {
            let py = oy + y as i32;
            if py < 0 || py >= h as i32 {
                continue;
            }
            for x in gx0..gx1 {
                let px = ox + x as i32;
                if px < 0 || px >= w as i32 {
                    continue;
                }
                let t = clamp01(((x + y) as f32) / (span as f32 * 0.62));
                rgb[py as usize * w + px as usize] = [t, t, t];
            }
        }
    }

    // Q2 + Q4 + Q3 (smooth rainbow spectral gradient flowing across the logo).
    for &[gx0, gy0, gx1, gy1] in &rects[2..] {
        for y in gy0..gy1 {
            let py = oy + y as i32;
            if py < 0 || py >= h as i32 {
                continue;
            }
            for x in gx0..gx1 {
                let px = ox + x as i32;
                if px < 0 || px >= w as i32 {
                    continue;
                }
                let nx = x as f32 / span as f32;
                let ny = y as f32 / span as f32;
                let hue = clamp01(nx * 0.56 + ny * 0.44) * 330.0;
                rgb[py as usize * w + px as usize] = hsv_to_rgb(hue, 0.94, 0.98);
            }
        }
    }
}

fn sample_bilinear(buf: &[[f32; 3]], w: usize, h: usize, u: f32, v: f32) -> [f32; 3] {
    let fx = clamp01(u) * (w - 1) as f32;
    let fy = clamp01(v) * (h - 1) as f32;
    let x0 = fx.floor() as usize;
    let y0 = fy.floor() as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let c00 = buf[y0 * w + x0];
    let c10 = buf[y0 * w + x1];
    let c01 = buf[y1 * w + x0];
    let c11 = buf[y1 * w + x1];
    lerp3(lerp3(c00, c10, tx), lerp3(c01, c11, tx), ty)
}

fn box_blur(src: &[[f32; 3]], w: usize, h: usize, radius: usize) -> Vec<[f32; 3]> {
    let mut horiz = vec![[0.0_f32; 3]; w * h];
    let mut out = vec![[0.0_f32; 3]; w * h];
    let r = radius as isize;
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0_f32; 3];
            let mut cnt = 0.0_f32;
            for k in -r..=r {
                let sx = (x as isize + k).clamp(0, (w - 1) as isize) as usize;
                let c = src[y * w + sx];
                sum[0] += c[0];
                sum[1] += c[1];
                sum[2] += c[2];
                cnt += 1.0;
            }
            horiz[y * w + x] = [sum[0] / cnt, sum[1] / cnt, sum[2] / cnt];
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0_f32; 3];
            let mut cnt = 0.0_f32;
            for k in -r..=r {
                let sy = (y as isize + k).clamp(0, (h - 1) as isize) as usize;
                let c = horiz[sy * w + x];
                sum[0] += c[0];
                sum[1] += c[1];
                sum[2] += c[2];
                cnt += 1.0;
            }
            out[y * w + x] = [sum[0] / cnt, sum[1] / cnt, sum[2] / cnt];
        }
    }
    out
}

fn apply_filter_simulation(kind: GlassFilterKind, bgra: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut src = vec![[0.0_f32; 3]; w * h];
    for i in 0..w * h {
        src[i] = [
            bgra[i * 4 + 2] as f32 / 255.0,
            bgra[i * 4 + 1] as f32 / 255.0,
            bgra[i * 4] as f32 / 255.0,
        ];
    }

    let mut dst = src.clone();
    match kind {
        GlassFilterKind::ShapeMask => {
            for y in 0..h {
                let v = (y as f32 / (h - 1) as f32) * 2.0 - 1.0;
                for x in 0..w {
                    let u = (x as f32 / (w - 1) as f32) * 2.0 - 1.0;
                    // Squircle window aperture cutout
                    let d = (u.abs().powf(4.2) + v.abs().powf(4.2)).powf(1.0 / 4.2);
                    if d > 0.86 {
                        dst[y * w + x] = lerp3(src[y * w + x], [0.04, 0.05, 0.07], 0.86);
                    } else if d > 0.81 {
                        dst[y * w + x] = lerp3(src[y * w + x], [0.80, 0.92, 1.0], 0.55);
                    }
                }
            }
        }
        GlassFilterKind::EdgeBevel => {
            for y in 0..h {
                let v = y as f32 / (h - 1) as f32;
                for x in 0..w {
                    let u = x as f32 / (w - 1) as f32;
                    let edge_x = u.min(1.0 - u);
                    let edge_y = v.min(1.0 - v);
                    let edge = edge_x.min(edge_y);
                    let band = clamp01((0.18 - edge) / 0.18);
                    if band > 0.001 {
                        let nx = if u < 0.5 { -1.0 } else { 1.0 } * band;
                        let ny = if v < 0.5 { -1.0 } else { 1.0 } * band;
                        let r = sample_bilinear(&src, w, h, u + nx * 0.055, v + ny * 0.055)[0];
                        let g = sample_bilinear(&src, w, h, u + nx * 0.036, v + ny * 0.036)[1];
                        let b = sample_bilinear(&src, w, h, u + nx * 0.018, v + ny * 0.018)[2];
                        let rim = band.powf(3.0) * 0.55;
                        dst[y * w + x] = [r + rim, g + rim * 1.05, b + rim * 1.15];
                    }
                }
            }
        }
        GlassFilterKind::LookVintage => {
            for p in &mut dst {
                let r = p[0] * 1.05 + p[1] * 0.14 + 0.06;
                let g = p[0] * 0.10 + p[1] * 0.92 + 0.03;
                let b = p[2] * 0.72 + p[0] * 0.08 + 0.04;
                *p = [r, g, b];
            }
        }
        GlassFilterKind::LookBlueHour => {
            for p in &mut dst {
                let l = p[0] * 0.299 + p[1] * 0.587 + p[2] * 0.114;
                *p = [
                    lerp(p[0], l * 0.56, 0.55) + 0.02,
                    lerp(p[1], l * 0.82, 0.45) + 0.04,
                    lerp(p[2], l * 1.24, 0.50) + 0.14,
                ];
            }
        }
        GlassFilterKind::LookRoseViolet => {
            for p in &mut dst {
                *p = [p[0] * 1.10 + 0.08, p[1] * 0.80, p[2] * 1.14 + 0.10];
            }
        }
        GlassFilterKind::LookWarmGold => {
            for p in &mut dst {
                *p = [p[0] * 1.18 + 0.06, p[1] * 1.04 + 0.02, p[2] * 0.74];
            }
        }
        GlassFilterKind::LookMonoFilm => {
            for p in &mut dst {
                let l = clamp01(p[0] * 0.299 + p[1] * 0.587 + p[2] * 0.114);
                let c = clamp01((l - 0.5) * 1.38 + 0.5);
                *p = [c, c, c];
            }
        }
        GlassFilterKind::LookTealCinema => {
            for p in &mut dst {
                let l = p[0] * 0.299 + p[1] * 0.587 + p[2] * 0.114;
                let sh = clamp01(1.0 - l * 1.6);
                let hi = clamp01((l - 0.42) * 1.7);
                *p = [
                    p[0] * (1.0 - sh * 0.35) + hi * 0.22,
                    p[1] * 1.04 + sh * 0.12 + hi * 0.05,
                    p[2] * (1.0 - hi * 0.25) + sh * 0.22,
                ];
            }
        }
        GlassFilterKind::Tint => {
            for p in &mut dst {
                *p = lerp3(*p, [0.16, 0.62, 0.98], 0.46);
            }
        }
        GlassFilterKind::Dimming => {
            for p in &mut dst {
                *p = [p[0] * 0.42, p[1] * 0.42, p[2] * 0.44];
            }
        }
        GlassFilterKind::ScreenBright => {
            for p in &mut dst {
                *p = [
                    1.0 - (1.0 - p[0]) * 0.55,
                    1.0 - (1.0 - p[1]) * 0.52,
                    1.0 - (1.0 - p[2]) * 0.45,
                ];
            }
        }
        GlassFilterKind::ColorBalance => {
            for p in &mut dst {
                let l = p[0] * 0.299 + p[1] * 0.587 + p[2] * 0.114;
                let r = ((lerp(l, p[0], 1.65)) - 0.5) * 1.24 + 0.5;
                let g = ((lerp(l, p[1], 1.65)) - 0.5) * 1.24 + 0.5;
                let b = ((lerp(l, p[2], 1.65)) - 0.5) * 1.24 + 0.5;
                *p = [r, g, b];
            }
        }
        GlassFilterKind::FrostedBlur => {
            let b1 = box_blur(&src, w, h, 3);
            let b2 = box_blur(&b1, w, h, 3);
            for (d, c) in dst.iter_mut().zip(b2.iter()) {
                *d = lerp3(*c, [0.92, 0.95, 1.0], 0.12);
            }
        }
        GlassFilterKind::MistHaze => {
            let bloom = box_blur(&src, w, h, 5);
            for (i, p) in dst.iter_mut().enumerate() {
                let b = bloom[i];
                *p = [
                    lerp(p[0], 1.0 - (1.0 - p[0]) * (1.0 - b[0]), 0.65) + 0.08,
                    lerp(p[1], 1.0 - (1.0 - p[1]) * (1.0 - b[1]), 0.65) + 0.08,
                    lerp(p[2], 1.0 - (1.0 - p[2]) * (1.0 - b[2]), 0.65) + 0.09,
                ];
            }
        }
        GlassFilterKind::MicroScratch => {
            for y in 0..h {
                let v = y as f32;
                for x in 0..w {
                    let u = x as f32;
                    let s1 = ((u * 0.42 + v * 0.90) % 27.0 - 13.5).abs();
                    let s2 = ((u * -0.35 + v * 0.94 + 9.0) % 39.0 - 19.5).abs();
                    let s3 = ((u * 0.78 - v * 0.62 + 5.0) % 45.0 - 22.5).abs();
                    let line = ((0.75 - s1).max(0.0) * 0.75
                        + (0.65 - s2).max(0.0) * 0.55
                        + (0.55 - s3).max(0.0) * 0.50)
                        .min(0.85);
                    if line > 0.01 {
                        dst[y * w + x] = lerp3(src[y * w + x], [0.95, 0.98, 1.0], line);
                    }
                }
            }
        }
        GlassFilterKind::GlareHighlight => {
            for y in 0..h {
                let v = y as f32 / (h - 1) as f32;
                for x in 0..w {
                    let u = x as f32 / (w - 1) as f32;
                    let band = (-(((u * 0.7 + v * 0.7) - 0.58) * 6.5).powi(2)).exp() * 0.62;
                    let rim = clamp01((0.18 - u.min(v)) / 0.18) * 0.28;
                    let g = band + rim;
                    dst[y * w + x] = [
                        src[y * w + x][0] + g * 0.95,
                        src[y * w + x][1] + g * 0.98,
                        src[y * w + x][2] + g * 1.06,
                    ];
                }
            }
        }
        GlassFilterKind::OpticalMosaic => {
            let cols = 6.0_f32;
            let rows = 4.0_f32;
            for y in 0..h {
                let v = y as f32 / (h - 1) as f32;
                for x in 0..w {
                    let u = x as f32 / (w - 1) as f32;
                    let cu = (u * cols).floor();
                    let cv = (v * rows).floor();
                    let lu = u * cols - cu - 0.5;
                    let lv = v * rows - cv - 0.5;
                    let center_u = (cu + 0.5) / cols;
                    let center_v = (cv + 0.5) / rows;
                    let c = sample_bilinear(&src, w, h, center_u + lu * 0.04, center_v + lv * 0.04);
                    let edge = lu.abs().max(lv.abs());
                    let bevel = clamp01((edge - 0.36) / 0.14);
                    let spec = if lu + lv < 0.0 {
                        bevel * 0.38
                    } else {
                        -bevel * 0.20
                    };
                    dst[y * w + x] = [c[0] + spec, c[1] + spec, c[2] + spec];
                }
            }
        }
        GlassFilterKind::PebbleRipple => {
            for y in 0..h {
                let v = y as f32 / (h - 1) as f32;
                for x in 0..w {
                    let u = x as f32 / (w - 1) as f32;
                    let w1 = (u * 14.0 + v * 6.0).sin();
                    let w2 = (v * 11.0 - u * 7.0).cos();
                    let w3 = ((u + v) * 9.0).sin();
                    let du = (w1 * 0.6 + w3 * 0.4) * 0.032;
                    let dv = (w2 * 0.6 - w3 * 0.4) * 0.038;
                    let mut c = sample_bilinear(&src, w, h, u + du, v + dv);
                    let caustic = clamp01((w1 * w2 + 0.3) * 0.65).powf(3.0) * 0.34;
                    c[0] += caustic;
                    c[1] += caustic * 1.05;
                    c[2] += caustic * 1.15;
                    dst[y * w + x] = c;
                }
            }
        }
        GlassFilterKind::MacroLens => {
            let aspect = w as f32 / h as f32;
            for y in 0..h {
                let v = y as f32 / (h - 1) as f32;
                for x in 0..w {
                    let u = x as f32 / (w - 1) as f32;
                    let dx = (u - 0.5) * aspect;
                    let dy = v - 0.5;
                    let r = (dx * dx + dy * dy).sqrt();
                    let lens_r = 0.42;
                    if r < lens_r {
                        let k = 1.0 - (r / lens_r).powi(2);
                        let zoom = 1.0 - 0.38 * k;
                        let su = 0.5 + (u - 0.5) * zoom;
                        let sv = 0.5 + (v - 0.5) * zoom;
                        let cr = sample_bilinear(&src, w, h, su + (u - 0.5) * 0.025, sv)[0];
                        let cg = sample_bilinear(&src, w, h, su, sv)[1];
                        let cb = sample_bilinear(&src, w, h, su - (u - 0.5) * 0.025, sv)[2];
                        let ring = clamp01((r - (lens_r - 0.055)) / 0.055);
                        dst[y * w + x] = [cr + ring * 0.32, cg + ring * 0.36, cb + ring * 0.42];
                    }
                }
            }
        }
        GlassFilterKind::ToneCurve => {
            for p in &mut dst {
                for ch in p.iter_mut() {
                    let x = clamp01(*ch);
                    // Punchy S-curve contrast transform
                    *ch = clamp01(x * x * (3.0 - 2.0 * x) * 1.08 - 0.02);
                }
            }
        }
    }

    let mut out = vec![0_u8; w * h * 4];
    for (i, [r, g, b]) in dst.into_iter().enumerate() {
        out[i * 4] = (clamp01(b) * 255.0).round() as u8;
        out[i * 4 + 1] = (clamp01(g) * 255.0).round() as u8;
        out[i * 4 + 2] = (clamp01(r) * 255.0).round() as u8;
        out[i * 4 + 3] = 255;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_filter_previews_render_and_calibration_toggle_changes_pixels() {
        for kind in GlassFilterKind::ALL {
            let with_cal = render_filter_preview_bgra(kind, true);
            let no_cal = render_filter_preview_bgra(kind, false);
            assert_eq!(with_cal.len(), (PREVIEW_W * PREVIEW_H * 4) as usize);
            assert_eq!(no_cal.len(), (PREVIEW_W * PREVIEW_H * 4) as usize);
            assert_ne!(
                with_cal, no_cal,
                "calibration toggle must visibly change preview for {:?}",
                kind
            );
        }
    }
}
