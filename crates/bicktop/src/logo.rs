use std::path::Path;
use std::ptr;

use windows::Win32::Foundation::TRUE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Parametric sharp-square-corner `[x0, y0, x1, y1]` rectangles on a `span × span`
/// pixel grid. Every single horizontal and vertical bar has the exact same integer
/// thickness `t` (~9% of `span`), preventing 1px/2px quantization mismatch across DPIs.
pub(crate) fn logo_rects_px(span: u32) -> (u32, [[u32; 4]; 12]) {
    let t = if span < 16 {
        1
    } else {
        ((span * 9 + 50) / 100).max(2)
    };
    let center_gap = ((span * 6 + 50) / 100).max(if span >= 20 { 2 } else { 1 });
    let c1 = (span / 2).saturating_sub(t);
    let c2 = (c1 + t + center_gap).min(span.saturating_sub(t * 2));
    let split_gap = ((span * 11 + 50) / 100).max(2);
    let q1_end = c2.saturating_sub(split_gap).max(t + 1);
    let notch_end = c1.saturating_sub(split_gap).max(t + 1);
    let rects = [
        // Q1 (top-left open corner ┌)
        [0, 0, q1_end, t],
        [0, 0, t, q1_end],
        // Q2 (top-right open square with right-side notch)
        [c2, 0, span, t],
        [c2, 0, c2 + t, c1 + t],
        [span - t, 0, span, notch_end],
        // Q4 (bottom-right closed square, bridging Q2 and Q3)
        [c2, c1, span, c1 + t],
        [span - t, c1, span, span],
        [c1, span - t, span, span],
        [c1, c2, c1 + t, span],
        // Q3 (bottom-left open square with bottom-side notch)
        [0, c2, c1 + t, c2 + t],
        [0, c2, t, span],
        [0, span - t, notch_end, span],
    ];
    (t, rects)
}

const DARK_TASKBAR_STROKE: [u8; 4] = [0xFC, 0xF8, 0xF5, 0xFF]; // #F5F8FC BGRA
const LIGHT_TASKBAR_STROKE: [u8; 4] = [0x20, 0x19, 0x14, 0xFF]; // #141920 BGRA
const ACCENT_STROKE: [u8; 4] = [0xFF, 0x96, 0x25, 0xFF]; // #2596FF BGRA

fn paint_logo_glyph(
    buf: &mut [u8],
    stride_px: u32,
    ox: u32,
    oy: u32,
    span: u32,
    color_bgra: [u8; 4],
) {
    let (_, rects) = logo_rects_px(span);
    for [gx0, gy0, gx1, gy1] in rects {
        let x0 = ox + gx0;
        let y0 = oy + gy0;
        let x1 = ox + gx1;
        let y1 = oy + gy1;
        for y in y0..y1 {
            if y >= stride_px {
                continue;
            }
            let row = (y as usize) * (stride_px as usize);
            for x in x0..x1 {
                if x >= stride_px {
                    continue;
                }
                let off = (row + x as usize) * 4;
                buf[off..off + 4].copy_from_slice(&color_bgra);
            }
        }
    }
}

/// Renders the transparent system-tray glyph in premultiplied BGRA.
#[must_use]
pub fn render_tray_rgba(size: u32, light_taskbar: bool) -> Vec<u8> {
    let size = size.max(1);
    let mut pixels = vec![0_u8; size as usize * size as usize * 4];
    let stroke = if light_taskbar {
        LIGHT_TASKBAR_STROKE
    } else {
        DARK_TASKBAR_STROKE
    };
    paint_logo_glyph(&mut pixels, size, 0, 0, size, stroke);
    pixels
}

/// Renders the sharp square-corner app icon on a fully transparent background.
#[must_use]
pub fn render_app_badge_bgra(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let mut pixels = vec![0_u8; size as usize * size as usize * 4];
    let pad = if size < 24 { 0 } else { (size / 16).max(1) };
    let span = size.saturating_sub(pad * 2).max(1);
    paint_logo_glyph(&mut pixels, size, pad, pad, span, ACCENT_STROKE);
    pixels
}

/// Creates a theme-adaptive tray `HICON` owned by the caller (`DestroyIcon`).
pub fn create_tray_icon(size: u32, light_taskbar: bool) -> Result<HICON, String> {
    let bgra = render_tray_rgba(size, light_taskbar);
    bgra_to_hicon(size, size, &bgra)
}

/// Creates the sharp square app `HICON`.
pub fn create_app_icon(size: u32) -> Result<HICON, String> {
    let bgra = render_app_badge_bgra(size);
    bgra_to_hicon(size, size, &bgra)
}

fn bgra_to_hicon(width: u32, height: u32, bgra: &[u8]) -> Result<HICON, String> {
    let expected = width as usize * height as usize * 4;
    if bgra.len() != expected {
        return Err("图标像素尺寸不匹配".to_owned());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let mut bits: *mut std::ffi::c_void = ptr::null_mut();
    // SAFETY: Valid DIB header on UI thread; CreateIconIndirect copies both bitmaps.
    unsafe {
        let color_bmp = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|e| format!("创建图标位图失败：{e}"))?;
        if bits.is_null() {
            let _ = DeleteObject(color_bmp.into());
            return Err("图标位图数据指针为空".to_owned());
        }
        ptr::copy_nonoverlapping(bgra.as_ptr(), bits.cast::<u8>(), expected);

        let mask_bmp = CreateBitmap(width as i32, height as i32, 1, 1, None);
        if mask_bmp.0.is_null() {
            let _ = DeleteObject(color_bmp.into());
            return Err("创建图标掩码位图失败".to_owned());
        }
        let icon_info = ICONINFO {
            fIcon: TRUE,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let result = CreateIconIndirect(&icon_info);
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
        result.map_err(|e| format!("创建 HICON 失败：{e}"))
    }
}

/// Encodes a standard multi-size Windows `.ico` using 32-bit BGRA BMP DIB entries
/// so every version of `rc.exe` and Explorer displays sharp corners without rounding.
#[must_use]
pub fn encode_ico(sizes: &[u32]) -> Vec<u8> {
    let count = sizes.len();
    let header_len = 6 + count * 16;
    let mut out = Vec::with_capacity(header_len + 64 * 1024);

    // ICONDIR header
    out.extend_from_slice(&0_u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1_u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&(count as u16).to_le_bytes());

    let mut payloads: Vec<Vec<u8>> = Vec::with_capacity(count);
    let mut offset = header_len as u32;

    for &size in sizes {
        let top_down = render_app_badge_bgra(size);
        let payload = if size >= 64
            && let Ok(png) = crate::gfx::offscreen::encode_png_bytes(size, size, &top_down)
        {
            png
        } else {
            let mask_row_bytes = size.div_ceil(32) * 4;
            let pixel_bytes = size as usize * size as usize * 4;
            let mask_bytes = mask_row_bytes as usize * size as usize;
            let total = 40 + pixel_bytes + mask_bytes;

            let mut bmp = Vec::with_capacity(total);
            // BITMAPINFOHEADER (height doubled for XOR + AND masks in ICO format)
            bmp.extend_from_slice(&40_u32.to_le_bytes());
            bmp.extend_from_slice(&(size as i32).to_le_bytes());
            bmp.extend_from_slice(&((size * 2) as i32).to_le_bytes());
            bmp.extend_from_slice(&1_u16.to_le_bytes()); // planes
            bmp.extend_from_slice(&32_u16.to_le_bytes()); // bit count
            bmp.extend_from_slice(&0_u32.to_le_bytes()); // BI_RGB
            bmp.extend_from_slice(&((pixel_bytes + mask_bytes) as u32).to_le_bytes());
            bmp.extend_from_slice(&[0_u8; 16]);

            // BMP rows are stored bottom-up.
            let row_bytes = size as usize * 4;
            for y in (0..size as usize).rev() {
                let start = y * row_bytes;
                bmp.extend_from_slice(&top_down[start..start + row_bytes]);
            }
            // Bottom-up 1-bit AND mask (bit=1 where transparent, MSB-first, 4-byte padded rows).
            let mask_start = bmp.len();
            bmp.resize(mask_start + mask_bytes, 0);
            for (dst_row, y) in (0..size as usize).rev().enumerate() {
                let row_out = mask_start + dst_row * mask_row_bytes as usize;
                let row_in = y * row_bytes;
                for x in 0..size as usize {
                    if top_down[row_in + x * 4 + 3] == 0 {
                        bmp[row_out + x / 8] |= 1_u8 << (7 - (x % 8));
                    }
                }
            }
            bmp
        };

        let dim_byte = if size >= 256 { 0_u8 } else { size as u8 };
        out.push(dim_byte); // width
        out.push(dim_byte); // height
        out.push(0); // colors
        out.push(0); // reserved
        out.extend_from_slice(&1_u16.to_le_bytes()); // planes
        out.extend_from_slice(&32_u16.to_le_bytes()); // bpp
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());

        offset += payload.len() as u32;
        payloads.push(payload);
    }

    for payload in payloads {
        out.extend_from_slice(&payload);
    }
    out
}

/// Optional CLI hook `--dump-logo <dir>` to regenerate `.ico` and PNG assets.
pub fn run_cli_from_args() -> Option<Result<(), String>> {
    let mut args = std::env::args().skip(1);
    let first = args.next()?;
    if first != "--dump-logo" {
        return None;
    }
    let dir = args.next().unwrap_or_else(|| ".".to_owned());
    Some(dump_logo_assets(Path::new(&dir)))
}

fn dump_logo_assets(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("创建目录失败：{e}"))?;
    let ico = encode_ico(&[16, 20, 24, 28, 32, 36, 40, 48, 64, 256]);
    std::fs::write(dir.join("bicktop.ico"), ico).map_err(|e| format!("写入 ICO 失败：{e}"))?;

    let badge = render_app_badge_bgra(512);
    let frame = crate::render::Frame::from_bgra(512, 512, badge)?;
    crate::gfx::offscreen::write_png(&frame, &dir.join("bicktop-logo.png"))?;

    // Also emit a tray comparison strip (dark + light taskbar) for visual inspection.
    let tray_dark = render_tray_rgba(256, false);
    let tray_light = render_tray_rgba(256, true);
    let mut strip = vec![0_u8; 512 * 256 * 4];
    for y in 0..256_usize {
        for x in 0..256_usize {
            let src = (y * 256 + x) * 4;
            let dst_d = (y * 512 + x) * 4;
            let dst_l = (y * 512 + x + 256) * 4;
            // Composite dark glyph over #1C1C1C, light glyph over #F3F3F3.
            let a_d = tray_dark[src + 3];
            strip[dst_d..dst_d + 4].copy_from_slice(if a_d > 0 {
                &tray_dark[src..src + 4]
            } else {
                &[0x1C, 0x1C, 0x1C, 0xFF]
            });
            let a_l = tray_light[src + 3];
            strip[dst_l..dst_l + 4].copy_from_slice(if a_l > 0 {
                &tray_light[src..src + 4]
            } else {
                &[0xF3, 0xF3, 0xF3, 0xFF]
            });
        }
    }
    let strip_frame = crate::render::Frame::from_bgra(512, 256, strip)?;
    crate::gfx::offscreen::write_png(&strip_frame, &dir.join("bicktop-tray-preview.png"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

    fn px(buf: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y as usize) * (size as usize) + (x as usize)) * 4;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn logo_is_diagonally_symmetric_with_sharp_square_corners_and_notches() {
        for size in [16_u32, 20, 22, 24, 28, 32, 36, 40, 48, 64, 256] {
            let (t, rects) = logo_rects_px(size);
            for [x0, y0, x1, y1] in rects {
                let w = x1 - x0;
                let h = y1 - y0;
                assert_eq!(
                    w.min(h),
                    t,
                    "size={size}: bar [{x0},{y0},{x1},{y1}] thickness {} != {t}",
                    w.min(h)
                );
            }
            let tray = render_tray_rgba(size, false);
            for y in 0..size {
                for x in 0..size {
                    assert_eq!(px(&tray, size, x, y), px(&tray, size, y, x));
                }
            }
            assert_eq!(px(&tray, size, size / 2, size / 2)[3], 0);
            assert_eq!(px(&tray, size, 0, 0)[3], 255);
            assert_eq!(px(&tray, size, size - 1, size - 1)[3], 255);
            // Q2 right notch & Q3 bottom notch remain open.
            let notch_y = rects[4][3];
            assert_eq!(px(&tray, size, size - 1, notch_y)[3], 0);
            assert_eq!(px(&tray, size, notch_y, size - 1)[3], 0);
        }

        let badge = render_app_badge_bgra(64);
        for y in 0..64 {
            for x in 0..64 {
                assert_eq!(px(&badge, 64, x, y), px(&badge, 64, y, x));
            }
        }
        // App icon background must be fully transparent with crisp sharp stroke corners.
        assert_eq!(px(&badge, 64, 0, 0)[3], 0);
        assert_eq!(px(&badge, 64, 32, 32)[3], 0);
        assert_eq!(px(&badge, 64, 4, 4), ACCENT_STROKE);
        assert_eq!(px(&badge, 64, 59, 59), ACCENT_STROKE);
    }

    #[test]
    fn hicon_and_ico_builders_succeed() {
        let tray = create_tray_icon(16, false).expect("tray icon");
        let app = create_app_icon(32).expect("app icon");
        unsafe {
            let _ = DestroyIcon(tray);
            let _ = DestroyIcon(app);
        }
        let ico = encode_ico(&[16, 32, 256]);
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 3);
        // Verify the 256x256 frame (index 2) is PNG-compressed.
        let entry2 = 6 + 2 * 16;
        let len2 = u32::from_le_bytes(ico[entry2 + 8..entry2 + 12].try_into().unwrap()) as usize;
        let off2 = u32::from_le_bytes(ico[entry2 + 12..entry2 + 16].try_into().unwrap()) as usize;
        assert!(len2 >= 8);
        assert_eq!(&ico[off2..off2 + 8], b"\x89PNG\r\n\x1a\n");
        assert!(
            ico.len() < 16 * 1024,
            "expected compact ICO (< 16 KB), got {} bytes",
            ico.len()
        );
    }
}
