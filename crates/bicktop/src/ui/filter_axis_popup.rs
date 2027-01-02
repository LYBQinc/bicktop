//! Standalone interactive Optical Filter Axis explorer popup launched when
//! the user selects Liquid Glass during first-run onboarding.

use std::cell::RefCell;
use std::ffi::c_void;

use bicktop_core::{GlassFilterStack, Settings, SettingsStore};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, GetWindowRect, IDC_ARROW, IsWindow, IsWindowVisible, LoadCursorW,
    PostMessageW, RegisterClassW, SPI_GETWORKAREA, SW_SHOWNORMAL, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, SystemParametersInfoW, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WNDCLASSW, WS_CAPTION, WS_EX_DLGMODALFRAME,
    WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use crate::gfx::ComGuard;
use crate::gfx::d2d::RenderSurface;
use crate::gfx::text::{HAlign, TextRenderer, TextStyle, VAlign, WEIGHT_NORMAL, WEIGHT_SEMI_BOLD};

use super::settings_window::filter_axis::{
    EmbeddedFilterAxisState, STUDIO_HEIGHT_DIP, draw_embedded_filter_axis,
};
use super::settings_window::layout::DipRect;
use super::tile_color_dialog::blit_bgra;

const CLASS_NAME: PCWSTR = w!("Bicktop.FilterAxisExplorer");
const WIDTH_DIP: f32 = 660.0;
const PAD_DIP: f32 = 20.0;
const STUDIO_W_DIP: f32 = 620.0;
const TOP_PAD_DIP: f32 = 16.0;
const FOOTER_H_DIP: f32 = 48.0;
const CONTENT_H_DIP: f32 = TOP_PAD_DIP + STUDIO_HEIGHT_DIP + 18.0;

struct State {
    hwnd: HWND,
    main_parent: HWND,
    scale: f32,
    height_dip: f32,
    scroll_dip: f32,
    store: SettingsStore,
    settings: Settings,
    axis: EmbeddedFilterAxisState,
    hover_done: bool,
    surface: Option<RenderSurface>,
    text: Option<TextRenderer>,
    _com: ComGuard,
}

thread_local! {
    static ACTIVE_HWND: RefCell<isize> = const { RefCell::new(0) };
    static LATEST_GLASS_FILTERS: RefCell<Option<GlassFilterStack>> = const { RefCell::new(None) };
}

pub(crate) fn window_handle() -> Option<HWND> {
    let raw = ACTIVE_HWND.with(|s| *s.borrow());
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut c_void);
    unsafe { IsWindow(Some(hwnd)).as_bool() }.then_some(hwnd)
}

/// Applies the most recent filter stack customized inside the explorer popup
/// so closing onboarding never overwrites those edits.
pub fn sync_latest_glass_filters(settings: &mut Settings) {
    LATEST_GLASS_FILTERS.with(|slot| {
        if let Some(stack) = slot.borrow().as_ref() {
            settings.glass_filters = stack.clone();
            settings.sync_legacy_from_glass_filters();
        }
    });
}

pub fn close_all() {
    let raw = ACTIVE_HWND.with(|s| *s.borrow());
    if raw != 0 {
        let hwnd = HWND(raw as *mut c_void);
        if unsafe { IsWindow(Some(hwnd)).as_bool() } {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

pub fn open(
    owner: HWND,
    main_parent: HWND,
    settings: Settings,
    store: SettingsStore,
) -> Result<(), String> {
    close_all();
    LATEST_GLASS_FILTERS.with(|slot| *slot.borrow_mut() = Some(settings.glass_filters.clone()));

    let instance = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let hinst = HINSTANCE(instance.0);
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst,
        hCursor: cursor,
        lpszClassName: CLASS_NAME,
        ..WNDCLASSW::default()
    };
    unsafe { RegisterClassW(&wc) };

    let dpi_hwnd = if !owner.0.is_null() {
        owner
    } else {
        main_parent
    };
    let dpi = unsafe { GetDpiForWindow(dpi_hwnd) }.max(96);
    let scale = dpi as f32 / 96.0;
    let area = work_area_rect();
    let area_h_dip = (area.bottom - area.top).max(520) as f32 / scale;
    let height_dip = (CONTENT_H_DIP + FOOTER_H_DIP).min((area_h_dip - 40.0).max(480.0));

    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let ex_style = WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME;
    let mut outer = RECT {
        left: 0,
        top: 0,
        right: (WIDTH_DIP * scale).round() as i32,
        bottom: (height_dip * scale).round() as i32,
    };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut outer, style, false, ex_style, dpi) };
    let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
    let (x, y) = position_beside_or_center(owner, area, w, h);

    let raw_ptr = Box::into_raw(Box::new(State {
        hwnd: HWND::default(),
        main_parent,
        scale,
        height_dip,
        scroll_dip: 0.0,
        store,
        settings,
        axis: EmbeddedFilterAxisState::default(),
        hover_done: false,
        surface: None,
        text: None,
        _com: ComGuard::new(),
    }));
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            CLASS_NAME,
            w!("液态玻璃光学滤镜轴 — 实时探索"),
            style,
            x,
            y,
            w,
            h,
            (!owner.0.is_null()).then_some(owner),
            None,
            Some(hinst),
            Some(raw_ptr.cast()),
        )
    };
    let hwnd = match hwnd {
        Ok(hwnd) => hwnd,
        Err(error) => {
            unsafe { drop(Box::from_raw(raw_ptr)) };
            return Err(format!("创建滤镜轴探索窗口失败：{error}"));
        }
    };
    unsafe {
        (*raw_ptr).hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    ACTIVE_HWND.with(|s| *s.borrow_mut() = hwnd.0 as isize);
    Ok(())
}

fn work_area_rect() -> RECT {
    let mut area = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut area as *mut RECT).cast()),
            Default::default(),
        );
    }
    area
}

fn position_beside_or_center(owner: HWND, area: RECT, w: i32, h: i32) -> (i32, i32) {
    let mut pr = RECT::default();
    let has_owner = !owner.0.is_null()
        && unsafe { IsWindowVisible(owner).as_bool() }
        && unsafe { GetWindowRect(owner, &mut pr) }.is_ok()
        && (pr.right - pr.left) >= 120;
    let raw_x = if has_owner && pr.right + 16 + w <= area.right - 8 {
        pr.right + 16
    } else if has_owner && pr.left - 16 - w >= area.left + 8 {
        pr.left - 16 - w
    } else if has_owner {
        pr.left + ((pr.right - pr.left) - w) / 2
    } else {
        area.left + ((area.right - area.left) - w) / 2
    };
    let raw_y = if has_owner {
        pr.top + ((pr.bottom - pr.top) - h) / 2
    } else {
        area.top + ((area.bottom - area.top) - h) / 2
    };
    let x = raw_x.clamp(area.left + 8, (area.right - w - 8).max(area.left + 8));
    let y = raw_y.clamp(area.top + 8, (area.bottom - h - 8).max(area.top + 8));
    (x, y)
}

fn studio_bounds(scroll_dip: f32) -> DipRect {
    DipRect::new(
        PAD_DIP,
        TOP_PAD_DIP - scroll_dip,
        STUDIO_W_DIP,
        STUDIO_HEIGHT_DIP,
    )
}

fn done_btn_rect(height_dip: f32) -> DipRect {
    DipRect::new(
        WIDTH_DIP - PAD_DIP - 104.0,
        height_dip - FOOTER_H_DIP + 9.0,
        104.0,
        30.0,
    )
}

fn max_scroll(height_dip: f32) -> f32 {
    let view_h = (height_dip - FOOTER_H_DIP).max(1.0);
    (CONTENT_H_DIP - view_h).max(0.0)
}

fn persist_and_notify(state: &mut State) {
    state.settings.sanitize();
    LATEST_GLASS_FILTERS.with(|slot| {
        *slot.borrow_mut() = Some(state.settings.glass_filters.clone());
    });
    let _ = state.store.save(&state.settings);
    if !state.main_parent.0.is_null() {
        let _ = unsafe {
            PostMessageW(
                Some(state.main_parent),
                crate::window::WM_APP_SETTINGS_CHANGED,
                WPARAM(0),
                LPARAM(0),
            )
        };
    }
}

fn unpack_xy(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xFFFF) as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    )
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut State;
    if msg == WM_NCDESTROY {
        if !ptr.is_null() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *ptr };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = unsafe { BeginPaint(hwnd, &mut ps) };
            let _ = paint(state);
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = unpack_xy(lparam);
            let xd = x as f32 / state.scale.max(0.5);
            let yd = y as f32 / state.scale.max(0.5);
            let over_done = done_btn_rect(state.height_dip).contains(xd, yd);
            let hover_changed = over_done != state.hover_done;
            state.hover_done = over_done;
            let bounds = studio_bounds(state.scroll_dip);
            let (changed, persist) =
                state
                    .axis
                    .on_pointer_move(bounds, xd, yd, &mut state.settings);
            if persist {
                persist_and_notify(state);
            }
            if changed || hover_changed {
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = unpack_xy(lparam);
            let xd = x as f32 / state.scale.max(0.5);
            let yd = y as f32 / state.scale.max(0.5);
            if done_btn_rect(state.height_dip).contains(xd, yd) {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            if yd >= state.height_dip - FOOTER_H_DIP {
                return LRESULT(0);
            }
            let bounds = studio_bounds(state.scroll_dip);
            let (changed, persist, capture) =
                state
                    .axis
                    .on_lbutton_down(bounds, xd, yd, &mut state.settings);
            if persist {
                persist_and_notify(state);
            }
            if capture && unsafe { GetCapture() } != hwnd {
                let _ = unsafe { SetCapture(hwnd) };
            }
            if changed {
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state.axis.is_dragging() {
                let (changed, persist) = state.axis.on_lbutton_up(&mut state.settings);
                if unsafe { GetCapture() } == hwnd {
                    let _ = unsafe { ReleaseCapture() };
                }
                if persist {
                    persist_and_notify(state);
                }
                if changed {
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                }
            } else if unsafe { GetCapture() } == hwnd {
                let _ = unsafe { ReleaseCapture() };
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = unpack_xy(lparam);
            let xd = x as f32 / state.scale.max(0.5);
            let yd = y as f32 / state.scale.max(0.5);
            let bounds = studio_bounds(state.scroll_dip);
            let (changed, persist) = state
                .axis
                .on_rbutton_up(bounds, xd, yd, &mut state.settings);
            if persist {
                persist_and_notify(state);
            }
            if changed {
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32;
            let max = max_scroll(state.height_dip);
            let next = (state.scroll_dip - delta / 120.0 * 48.0).clamp(0.0, max);
            if (next - state.scroll_dip).abs() > 0.1 {
                state.scroll_dip = next;
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if lparam.0 != hwnd.0 as isize {
                state.axis.cancel_drag();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            ACTIVE_HWND.with(|s| {
                if *s.borrow() == hwnd.0 as isize {
                    *s.borrow_mut() = 0;
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn c_rgba(rgb: [u8; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(rgb[0]) / 255.0,
        g: f32::from(rgb[1]) / 255.0,
        b: f32::from(rgb[2]) / 255.0,
        a: a.clamp(0.0, 1.0),
    }
}

fn paint(state: &mut State) -> Result<(), String> {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(state.hwnd, &mut rc) };
    let s = state.scale.max(0.5);
    let width = (rc.right - rc.left)
        .max((WIDTH_DIP * s).round() as i32)
        .max(1) as u32;
    let height = (rc.bottom - rc.top)
        .max((state.height_dip * s).round() as i32)
        .max(1) as u32;
    state.height_dip = height as f32 / s;
    state.scroll_dip = state.scroll_dip.clamp(0.0, max_scroll(state.height_dip));

    if state.surface.is_none() {
        state.surface = Some(RenderSurface::new(width, height)?);
    }
    if state.text.is_none() {
        state.text = Some(TextRenderer::new()?);
    }
    let surface = state.surface.as_ref().expect("surface initialized");
    let text = state.text.as_ref().expect("text renderer initialized");
    let accent_rgb = crate::render::resolved_accent_rgb(&state.settings);

    surface.begin_draw();
    let target = surface.target();
    let bg = c_rgba(bicktop_core::SETTINGS_CONTENT_RGB, 1.0);
    unsafe { target.Clear(Some(&bg)) };

    draw_embedded_filter_axis(
        target,
        text,
        studio_bounds(state.scroll_dip),
        &state.settings,
        &state.axis,
        accent_rgb,
        s,
    );

    // Pinned footer bar
    let footer_y = state.height_dip - FOOTER_H_DIP;
    let footer_rect = D2D_RECT_F {
        left: 0.0,
        top: footer_y * s,
        right: width as f32,
        bottom: height as f32,
    };
    if let Ok(fb) = unsafe { target.CreateSolidColorBrush(&c_rgba([0x14, 0x17, 0x1D], 1.0), None) }
    {
        unsafe { target.FillRectangle(&footer_rect, &fb) };
    }
    if let Ok(lb) = unsafe { target.CreateSolidColorBrush(&c_rgba([0xFF, 0xFF, 0xFF], 0.12), None) }
    {
        unsafe {
            target.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: footer_y * s,
                    right: width as f32,
                    bottom: footer_y * s + 1.0,
                },
                &lb,
            );
        }
    }
    if let Ok(tb) = unsafe { target.CreateSolidColorBrush(&c_rgba([0xFF, 0xFF, 0xFF], 0.62), None) }
    {
        let style = TextStyle::ui(11.5 * s, WEIGHT_NORMAL, c_rgba([0xFF, 0xFF, 0xFF], 0.62))
            .valign(VAlign::Center);
        let _ = text.draw(
            target,
            &tb,
            "所有调整实时生效并自动保存 · 随时可在「设置 → 主题」继续编辑",
            &style,
            PAD_DIP * s,
            footer_y * s,
            (WIDTH_DIP - PAD_DIP * 2.0 - 116.0) * s,
            FOOTER_H_DIP * s,
        );
    }
    let btn = done_btn_rect(state.height_dip);
    let btn_fill = if state.hover_done {
        c_rgba(accent_rgb, 0.92)
    } else {
        c_rgba(accent_rgb, 1.0)
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: btn.x * s,
            top: btn.y * s,
            right: btn.right() * s,
            bottom: btn.bottom() * s,
        },
        radiusX: 5.0 * s,
        radiusY: 5.0 * s,
    };
    if let Ok(bb) = unsafe { target.CreateSolidColorBrush(&btn_fill, None) } {
        unsafe { target.FillRoundedRectangle(&rr, &bb) };
        let style = TextStyle::ui(12.2 * s, WEIGHT_SEMI_BOLD, c_rgba([0xFF, 0xFF, 0xFF], 1.0))
            .align(HAlign::Center)
            .valign(VAlign::Center);
        unsafe { bb.SetColor(&c_rgba([0xFF, 0xFF, 0xFF], 1.0)) };
        let _ = text.draw(
            target,
            &bb,
            "完成探索",
            &style,
            btn.x * s,
            btn.y * s,
            btn.width * s,
            btn.height * s,
        );
    }

    let pixels = surface.finish()?;
    blit_bgra(state.hwnd, width, height, &pixels);
    Ok(())
}
