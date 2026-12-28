use std::cell::RefCell;

use bicktop_core::WindowShadowLevel;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetWindowRect, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

const SHADOW_CLASS: PCWSTR = w!("Bicktop.StartShadow");
const SHADOW_MARGIN_DIP: f32 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct ShadowCacheKey {
    width: i32,
    height: i32,
    corner_radius_px: i32,
    blur_radius_px: i32,
}

struct ShadowWindowState {
    hwnd: HWND,
    last_key: Option<ShadowCacheKey>,
    last_bounds: Option<(i32, i32, i32, i32)>,
    visible: bool,
}

thread_local! {
    static SHADOW_STATE: RefCell<Option<ShadowWindowState>> = const { RefCell::new(None) };
    static CLASS_REGISTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn ensure_class_registered() -> Result<HINSTANCE, String> {
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }
        .map_err(|e| format!("获取模块句柄失败：{e}"))?
        .into();
    if CLASS_REGISTERED.get() {
        return Ok(instance);
    }
    let class = WNDCLASSW {
        hInstance: instance,
        lpszClassName: SHADOW_CLASS,
        lpfnWndProc: Some(shadow_wnd_proc),
        ..WNDCLASSW::default()
    };
    // SAFETY: class is valid for the duration of RegisterClassW.
    unsafe {
        let _ = RegisterClassW(&class);
    }
    CLASS_REGISTERED.set(true);
    Ok(instance)
}

unsafe extern "system" fn shadow_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe { windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_shadow_window() -> Result<HWND, String> {
    if let Some(hwnd) = SHADOW_STATE.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd))
        && !hwnd.0.is_null()
    {
        return Ok(hwnd);
    }
    let instance = ensure_class_registered()?;
    let ex_style =
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
    // SAFETY: Class is registered on this UI thread.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            SHADOW_CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| format!("创建阴影窗口失败：{e}"))?;
    SHADOW_STATE.with(|slot| {
        *slot.borrow_mut() = Some(ShadowWindowState {
            hwnd,
            last_key: None,
            last_bounds: None,
            visible: false,
        });
    });
    Ok(hwnd)
}

pub(super) fn hide_shadow() {
    SHADOW_STATE.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(state) = guard.as_mut()
            && state.visible
            && !state.hwnd.0.is_null()
        {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(state.hwnd, SW_HIDE);
            }
            state.visible = false;
        }
    });
}

pub(super) fn destroy_shadow() {
    let hwnd = SHADOW_STATE.with(|slot| slot.borrow_mut().take().map(|s| s.hwnd));
    if let Some(hwnd) = hwnd
        && !hwnd.0.is_null()
    {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub(super) fn sync_shadow(
    owner: HWND,
    visible: bool,
    level: WindowShadowLevel,
    fullscreen: bool,
    corner_radius_dip: f32,
    insets: (i32, i32, i32, i32),
) {
    if !visible || fullscreen || level == WindowShadowLevel::None || owner.0.is_null() {
        hide_shadow();
        return;
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(owner, &mut rect) }.is_err() {
        hide_shadow();
        return;
    }
    rect.left += insets.0;
    rect.top += insets.1;
    rect.right -= insets.2;
    rect.bottom -= insets.3;
    if rect.right <= rect.left || rect.bottom <= rect.top {
        hide_shadow();
        return;
    }
    let dpi = unsafe { GetDpiForWindow(owner) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let margin = (SHADOW_MARGIN_DIP * scale).round() as i32;
    let width = (rect.right - rect.left + margin * 2).max(1);
    let height = (rect.bottom - rect.top + margin * 2).max(1);
    let corner_px = (corner_radius_dip.clamp(0.0, 32.0) * scale).round() as i32;
    let blur_px = (level.blur_radius_dip() * scale).round() as i32;
    let Ok(shadow_hwnd) = ensure_shadow_window() else {
        return;
    };
    let key = ShadowCacheKey {
        width,
        height,
        corner_radius_px: corner_px,
        blur_radius_px: blur_px,
    };
    let bounds = (rect.left - margin, rect.top - margin, width, height);
    let (needs_redraw, needs_move) = SHADOW_STATE.with(|slot| {
        slot.borrow().as_ref().map_or((true, true), |s| {
            (
                s.last_key != Some(key),
                !s.visible || s.last_bounds != Some(bounds),
            )
        })
    });
    if !needs_redraw && !needs_move {
        return;
    }
    if needs_redraw {
        let _ = render_shadow_surface(
            shadow_hwnd,
            bounds.0,
            bounds.1,
            width,
            height,
            margin as f32,
            corner_px as f32,
            blur_px as f32,
            level,
        );
        SHADOW_STATE.with(|slot| {
            if let Some(state) = slot.borrow_mut().as_mut() {
                state.last_key = Some(key);
            }
        });
    }
    // SAFETY: Position shadow directly beneath owner without stealing focus.
    unsafe {
        let _ = SetWindowPos(
            shadow_hwnd,
            Some(owner),
            bounds.0,
            bounds.1,
            width,
            height,
            SWP_NOACTIVATE,
        );
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(shadow_hwnd, SW_SHOWNOACTIVATE);
    }
    SHADOW_STATE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.visible = true;
            state.last_bounds = Some(bounds);
        }
    });
}

fn rounded_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hx + r;
    let qy = (py - cy).abs() - hy + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[allow(clippy::too_many_arguments)]
fn render_shadow_surface(
    hwnd: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    margin: f32,
    corner_radius: f32,
    blur_radius: f32,
    level: WindowShadowLevel,
) -> Result<(), String> {
    let peak_alpha = match level {
        WindowShadowLevel::None => 0.0,
        WindowShadowLevel::Soft => 0.24,
        WindowShadowLevel::Standard => 0.36,
        WindowShadowLevel::Deep => 0.48,
    };
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    // SAFETY: Creating a temporary compatible memory DC and DIB section on the UI thread.
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.0.is_null() {
            return Err("CreateCompatibleDC 失败".to_owned());
        }
        let Ok(bitmap) = CreateDIBSection(Some(hdc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        else {
            let _ = DeleteDC(hdc);
            return Err("CreateDIBSection 失败".to_owned());
        };
        if bits.is_null() {
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(hdc);
            return Err("DIB bits 为空".to_owned());
        }
        let old = SelectObject(hdc, bitmap.into());
        let len = (width as usize) * (height as usize);
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), len);
        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.5;
        let hx = (width as f32 * 0.5 - margin).max(1.0);
        let hy = (height as f32 * 0.5 - margin).max(1.0);
        let sigma = (blur_radius * 0.42).max(1.0);
        let offset_y = (blur_radius * 0.14).round();
        let inv_2s2 = 1.0 / (2.0 * sigma * sigma);
        let r = corner_radius.min(hx).min(hy).max(0.0);
        let inner_left = (margin + r).ceil() as i32;
        let inner_right = (width as f32 - margin - r).floor() as i32;
        let inner_top = (margin + r).ceil() as i32;
        let inner_bottom = (height as f32 - margin - r).floor() as i32;
        for py in 0..height {
            let row = py as usize * width as usize;
            let yf = py as f32 + 0.5;
            let row_in_interior = py >= inner_top && py < inner_bottom && inner_left < inner_right;
            for px in 0..width {
                if row_in_interior && px == inner_left {
                    // CreateDIBSection zero-initializes the interior buffer; skip straight to the right border.
                    break;
                }
                let xf = px as f32 + 0.5;
                let inner_d = rounded_rect_sdf(xf, yf, cx, cy, hx, hy, r);
                if inner_d <= 0.0 {
                    // Punch out interior rounded panel strictly to transparent
                    // so live Acrylic/Liquid materials are never darkened.
                    pixels[row + px as usize] = 0;
                    continue;
                }
                let sd = rounded_rect_sdf(xf, yf - offset_y, cx, cy, hx, hy, r).max(0.0);
                let a = (peak_alpha * (-(sd * sd) * inv_2s2).exp()).clamp(0.0, 1.0);
                let alpha = (a * 255.0).round() as u32;
                // Premultiplied black: RGB = 0, A = alpha.
                pixels[row + px as usize] = alpha << 24;
            }
            if row_in_interior {
                for px in inner_right..width {
                    let xf = px as f32 + 0.5;
                    let inner_d = rounded_rect_sdf(xf, yf, cx, cy, hx, hy, r);
                    if inner_d <= 0.0 {
                        pixels[row + px as usize] = 0;
                        continue;
                    }
                    let sd = rounded_rect_sdf(xf, yf - offset_y, cx, cy, hx, hy, r).max(0.0);
                    let a = (peak_alpha * (-(sd * sd) * inv_2s2).exp()).clamp(0.0, 1.0);
                    let alpha = (a * 255.0).round() as u32;
                    pixels[row + px as usize] = alpha << 24;
                }
            }
        }
        let dst = POINT { x, y };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            None,
            Some(&dst),
            Some(&size),
            Some(hdc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(hdc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(hdc);
    }
    Ok(())
}
