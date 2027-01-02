//! First-run configuration wizard and interactive gesture tutorial.
//!
//! Launches automatically when `settings.onboarding_completed == false`, and
//! can be reopened anytime from Settings or the tray menu.

use std::cell::RefCell;
use std::ffi::c_void;
use std::time::Instant;

use bicktop_core::{BackgroundEffect, ContextMenuScope, RunMode, Settings, SettingsStore};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
    GetWindowRect, IDC_ARROW, IsWindow, KillTimer, LoadCursorW, PostMessageW, RegisterClassW,
    SW_SHOWNORMAL, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow, WM_CLOSE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_NCDESTROY, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_CAPTION, WS_EX_DLGMODALFRAME, WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use crate::gfx::ComGuard;
use crate::gfx::d2d::RenderSurface;
use crate::gfx::text::{HAlign, TextRenderer, TextStyle, VAlign, WEIGHT_NORMAL, WEIGHT_SEMI_BOLD};

use super::onboarding_demos::draw_step3_cards;
use super::tile_color_dialog::blit_bgra;

const CLASS_NAME: PCWSTR = w!("Bicktop.OnboardingWizard");
const WIDTH_DIP: f32 = 620.0;
const HEIGHT_DIP: f32 = 640.0;
const TIMER_DEMO_ANIM: usize = 1;
const DEMO_FRAME_MS: u32 = 33;

const FOOTER_Y: f32 = 582.0;
const SKIP_BTN: (f32, f32, f32, f32) = (28.0, FOOTER_Y, 76.0, 34.0);
const BACK_BTN: (f32, f32, f32, f32) = (372.0, FOOTER_Y, 92.0, 34.0);
const NEXT_BTN: (f32, f32, f32, f32) = (474.0, FOOTER_Y, 118.0, 34.0);

struct State {
    hwnd: HWND,
    parent: HWND,
    scale: f32,
    step: u8,
    store: SettingsStore,
    settings: Settings,
    anim_start: Instant,
    timer_active: bool,
    surface: Option<RenderSurface>,
    text: Option<TextRenderer>,
    // Dropped last so Direct2D/DirectWrite resources release before COM uninit.
    _com: ComGuard,
}

thread_local! {
    static ACTIVE_HWND: RefCell<isize> = const { RefCell::new(0) };
}

pub fn close_all() {
    let raw = ACTIVE_HWND.with(|s| *s.borrow());
    if raw != 0 {
        let hwnd = HWND(raw as *mut c_void);
        if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

pub fn open(parent: HWND, mut settings: Settings, store: SettingsStore) -> Result<(), String> {
    close_all();
    if !settings.onboarding_completed {
        settings.apply_material_preset(settings.background_effect);
    }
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

    let dpi = unsafe { GetDpiForWindow(parent) }.max(96);
    let scale = dpi as f32 / 96.0;
    let mut outer = RECT {
        left: 0,
        top: 0,
        right: (WIDTH_DIP * scale).round() as i32,
        bottom: (HEIGHT_DIP * scale).round() as i32,
    };
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let ex_style = WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME;
    let _ = unsafe { AdjustWindowRectExForDpi(&mut outer, style, false, ex_style, dpi) };
    let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
    let mut pr = RECT::default();
    let _ = unsafe { GetWindowRect(parent, &mut pr) };
    let mut x = pr.left + ((pr.right - pr.left) - w) / 2;
    let mut y = pr.top + ((pr.bottom - pr.top) - h) / 2;
    if pr.right - pr.left < 100 {
        x = 240;
        y = 110;
    }

    let raw_ptr = Box::into_raw(Box::new(State {
        hwnd: HWND::default(),
        parent,
        scale,
        step: 0,
        store,
        settings,
        anim_start: Instant::now(),
        timer_active: false,
        surface: None,
        text: None,
        _com: ComGuard::new(),
    }));
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            CLASS_NAME,
            w!("欢迎使用 Bicktop — 初次配置与教程"),
            style,
            x.max(40),
            y.max(40),
            w,
            h,
            None,
            None,
            Some(hinst),
            Some(raw_ptr.cast()),
        )
    };
    let hwnd = match hwnd {
        Ok(hwnd) => hwnd,
        Err(error) => {
            unsafe { drop(Box::from_raw(raw_ptr)) };
            return Err(format!("创建引导窗口失败：{error}"));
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

fn hit(r: (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

fn sync_demo_timer(state: &mut State) {
    let want = state.step == 2;
    if want && !state.timer_active {
        state.anim_start = Instant::now();
        // SAFETY: state.hwnd is live while the wizard window exists.
        if unsafe { SetTimer(Some(state.hwnd), TIMER_DEMO_ANIM, DEMO_FRAME_MS, None) } != 0 {
            state.timer_active = true;
        }
    } else if !want && state.timer_active {
        // SAFETY: Matches the timer created above on this same HWND.
        let _ = unsafe { KillTimer(Some(state.hwnd), TIMER_DEMO_ANIM) };
        state.timer_active = false;
    }
}

fn finish(state: &mut State) {
    if state.timer_active {
        let _ = unsafe { KillTimer(Some(state.hwnd), TIMER_DEMO_ANIM) };
        state.timer_active = false;
    }
    if state.settings.background_effect == BackgroundEffect::Liquid {
        super::filter_axis_popup::sync_latest_glass_filters(&mut state.settings);
    }
    super::filter_axis_popup::close_all();
    state.settings.onboarding_completed = true;
    state.settings.last_seen_version = crate::updater::CURRENT_VERSION.to_owned();
    state.settings.sanitize();
    let _ = state.store.save(&state.settings);
    if !state.parent.0.is_null() {
        unsafe {
            let _ = PostMessageW(
                Some(state.parent),
                crate::window::WM_APP_SETTINGS_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    unsafe {
        let _ = DestroyWindow(state.hwnd);
    }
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
        WM_TIMER if wparam.0 == TIMER_DEMO_ANIM => {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / state.scale;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / state.scale;
            if hit(SKIP_BTN, x, y) {
                finish(state);
                return LRESULT(0);
            }
            if state.step > 0 && hit(BACK_BTN, x, y) {
                state.step -= 1;
                sync_demo_timer(state);
            } else if hit(NEXT_BTN, x, y) {
                if state.step < 2 {
                    state.step += 1;
                    sync_demo_timer(state);
                } else {
                    finish(state);
                    return LRESULT(0);
                }
            } else {
                match state.step {
                    0 => {
                        if hit((28.0, 98.0, 272.0, 188.0), x, y) {
                            state.settings.run_mode = RunMode::Start;
                            let next =
                                if state.settings.background_effect == BackgroundEffect::Custom {
                                    BackgroundEffect::Acrylic
                                } else {
                                    state.settings.background_effect
                                };
                            state.settings.apply_material_preset(next);
                            if next != BackgroundEffect::Liquid {
                                super::filter_axis_popup::close_all();
                            }
                        } else if hit((320.0, 98.0, 272.0, 188.0), x, y) {
                            state.settings.run_mode = RunMode::Desktop;
                            state
                                .settings
                                .apply_material_preset(BackgroundEffect::Custom);
                            super::filter_axis_popup::close_all();
                        } else if state.settings.run_mode == RunMode::Start {
                            let choices = [
                                BackgroundEffect::Acrylic,
                                BackgroundEffect::Liquid,
                                BackgroundEffect::Custom,
                            ];
                            let mut opened_explorer = false;
                            for (i, eff) in choices.into_iter().enumerate() {
                                if hit((28.0 + i as f32 * 194.0, 330.0, 176.0, 118.0), x, y) {
                                    if eff == BackgroundEffect::Liquid {
                                        if state.settings.background_effect
                                            != BackgroundEffect::Liquid
                                        {
                                            state
                                                .settings
                                                .apply_material_preset(BackgroundEffect::Liquid);
                                        } else {
                                            super::filter_axis_popup::sync_latest_glass_filters(
                                                &mut state.settings,
                                            );
                                        }
                                        state.settings.sanitize();
                                        let _ = state.store.save(&state.settings);
                                        if !state.parent.0.is_null() {
                                            unsafe {
                                                let _ = PostMessageW(
                                                    Some(state.parent),
                                                    crate::window::WM_APP_SETTINGS_CHANGED,
                                                    WPARAM(0),
                                                    LPARAM(0),
                                                );
                                            }
                                        }
                                        let _ = super::filter_axis_popup::open(
                                            state.hwnd,
                                            state.parent,
                                            state.settings.clone(),
                                            state.store.clone(),
                                        );
                                        opened_explorer = true;
                                    } else {
                                        state.settings.apply_material_preset(eff);
                                        super::filter_axis_popup::close_all();
                                    }
                                }
                            }
                            if !opened_explorer
                                && state.settings.background_effect == BackgroundEffect::Liquid
                                && hit((28.0, 464.0, 224.0, 32.0), x, y)
                            {
                                super::filter_axis_popup::sync_latest_glass_filters(
                                    &mut state.settings,
                                );
                                let _ = super::filter_axis_popup::open(
                                    state.hwnd,
                                    state.parent,
                                    state.settings.clone(),
                                    state.store.clone(),
                                );
                            }
                        }
                    }
                    1 => {
                        if hit((28.0, 104.0, 564.0, 102.0), x, y) {
                            state.settings.taskbar_start_button_enabled =
                                !state.settings.taskbar_start_button_enabled;
                        }
                        let scopes = [
                            ContextMenuScope::Off,
                            ContextMenuScope::AppsAndShortcuts,
                            ContextMenuScope::AllFiles,
                        ];
                        for (i, scope) in scopes.into_iter().enumerate() {
                            if hit((44.0 + i as f32 * 180.0, 290.0, 168.0, 46.0), x, y) {
                                state.settings.context_menu_scope = scope;
                                state.settings.context_menu_enabled =
                                    scope != ContextMenuScope::Off;
                            }
                        }
                    }
                    _ => {}
                }
            }
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == 0x1B {
                finish(state);
            } else if wparam.0 as u16 == 0x0D {
                if state.step < 2 {
                    state.step += 1;
                    sync_demo_timer(state);
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                } else {
                    finish(state);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            finish(state);
            LRESULT(0)
        }
        WM_DESTROY => {
            super::filter_axis_popup::close_all();
            if state.timer_active {
                let _ = unsafe { KillTimer(Some(hwnd), TIMER_DEMO_ANIM) };
                state.timer_active = false;
            }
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

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: a.clamp(0.0, 1.0),
    }
}

fn accent_rgba(rgb: [u8; 3], a: f32) -> D2D1_COLOR_F {
    rgba(rgb[0], rgb[1], rgb[2], a)
}

fn paint(state: &mut State) -> Result<(), String> {
    let s = state.scale;
    let width = (WIDTH_DIP * s).round().max(1.0) as u32;
    let height = (HEIGHT_DIP * s).round().max(1.0) as u32;
    if state.surface.is_none() {
        state.surface = Some(RenderSurface::new(width, height)?);
    }
    if state.text.is_none() {
        state.text = Some(TextRenderer::new()?);
    }
    let surface = state.surface.as_ref().expect("surface initialized");
    let text = state.text.as_ref().expect("text renderer initialized");
    let accent_rgb = crate::render::resolved_accent_rgb(&state.settings);
    let accent = accent_rgba(accent_rgb, 1.0);

    surface.begin_draw();
    let target = surface.target();
    let brush = unsafe { target.CreateSolidColorBrush(&rgba(255, 255, 255, 1.0), None) }
        .map_err(|e| e.to_string())?;
    let bg = rgba(22, 25, 30, 1.0);
    unsafe { target.Clear(Some(&bg)) };

    let draw_round = |r: (f32, f32, f32, f32),
                      rad: f32,
                      fill: D2D1_COLOR_F,
                      stroke: Option<D2D1_COLOR_F>| unsafe {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: r.0 * s,
                top: r.1 * s,
                right: (r.0 + r.2) * s,
                bottom: (r.1 + r.3) * s,
            },
            radiusX: rad * s,
            radiusY: rad * s,
        };
        brush.SetColor(&fill);
        target.FillRoundedRectangle(&rr, &brush);
        if let Some(c) = stroke {
            brush.SetColor(&c);
            target.DrawRoundedRectangle(&rr, &brush, (1.4 * s).max(1.0), None);
        }
    };
    let draw_text =
        |val: &str, r: (f32, f32, f32, f32), size: f32, weight: u16, col: D2D1_COLOR_F| {
            let style = TextStyle::ui(size * s, weight, col)
                .wrap()
                .valign(VAlign::Top);
            let _ = text.draw(
                target,
                &brush,
                val,
                &style,
                r.0 * s,
                r.1 * s,
                r.2 * s,
                r.3 * s,
            );
        };
    let draw_btn_label =
        |val: &str, r: (f32, f32, f32, f32), size: f32, weight: u16, col: D2D1_COLOR_F| {
            let style = TextStyle::ui(size * s, weight, col)
                .align(HAlign::Center)
                .valign(VAlign::Center);
            let _ = text.draw(
                target,
                &brush,
                val,
                &style,
                r.0 * s,
                r.1 * s,
                r.2 * s,
                r.3 * s,
            );
        };

    // Header + step dots
    let titles = [
        (
            "1 / 3  选择运行模式与材质",
            "之后随时可在 Bicktop 设置中切换",
        ),
        (
            "2 / 3  系统集成与导入方式",
            "托管开始按钮、配置右键导入菜单与商店应用固定技巧",
        ),
        (
            "3 / 3  效率手势教程",
            "掌握这四个常用手势，整理、合并与导入磁贴更高效",
        ),
    ];
    let (heading, subtitle) = titles[usize::from(state.step)];
    draw_text(
        heading,
        (28.0, 26.0, 460.0, 32.0),
        21.0,
        WEIGHT_SEMI_BOLD,
        rgba(255, 255, 255, 0.96),
    );
    draw_text(
        subtitle,
        (28.0, 62.0, 480.0, 24.0),
        13.0,
        WEIGHT_NORMAL,
        rgba(255, 255, 255, 0.65),
    );
    for i in 0..3_u8 {
        let cx = 540.0 + i as f32 * 18.0;
        let col = if i == state.step {
            accent
        } else {
            rgba(255, 255, 255, 0.25)
        };
        unsafe {
            brush.SetColor(&col);
            target.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2::new(cx * s, 42.0 * s),
                    radiusX: 4.5 * s,
                    radiusY: 4.5 * s,
                },
                &brush,
            );
        }
    }

    match state.step {
        0 => {
            let start_sel = state.settings.run_mode == RunMode::Start;
            draw_round(
                (28.0, 98.0, 272.0, 188.0),
                8.0,
                if start_sel {
                    accent_rgba(accent_rgb, 0.16)
                } else {
                    rgba(35, 39, 46, 1.0)
                },
                Some(if start_sel {
                    accent
                } else {
                    rgba(255, 255, 255, 0.14)
                }),
            );
            draw_text(
                "开始菜单模式（推荐）",
                (46.0, 114.0, 236.0, 26.0),
                15.5,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.96),
            );
            draw_text(
                "• 按 Win 键或开始按钮弹出\n• 单击磁贴打开，中键仅选中\n• 支持实时亚克力 / 液态玻璃\n• 失焦或按 Esc 自动收起",
                (46.0, 150.0, 236.0, 120.0),
                12.5,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.78),
            );

            let desk_sel = state.settings.run_mode == RunMode::Desktop;
            draw_round(
                (320.0, 98.0, 272.0, 188.0),
                8.0,
                if desk_sel {
                    accent_rgba(accent_rgb, 0.16)
                } else {
                    rgba(35, 39, 46, 1.0)
                },
                Some(if desk_sel {
                    accent
                } else {
                    rgba(255, 255, 255, 0.14)
                }),
            );
            draw_text(
                "桌面接管模式",
                (338.0, 114.0, 236.0, 26.0),
                15.5,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.96),
            );
            draw_text(
                "• 常驻系统桌面底层\n• 双击磁贴打开\n• 使用自定义壁纸或纯色背景\n• 不遮挡任何普通窗口",
                (338.0, 150.0, 236.0, 120.0),
                12.5,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.78),
            );

            if start_sel {
                draw_text(
                    "选择开始菜单背景材质",
                    (28.0, 304.0, 260.0, 22.0),
                    13.5,
                    WEIGHT_SEMI_BOLD,
                    rgba(255, 255, 255, 0.92),
                );
                let material_cards = [
                    (
                        BackgroundEffect::Acrylic,
                        "亚克力（推荐）",
                        "流畅省电，支持自定义\n透明度与模糊强度",
                    ),
                    (
                        BackgroundEffect::Liquid,
                        "液态玻璃",
                        "物理折射与色散边缘\n建议独显设备开启",
                    ),
                    (
                        BackgroundEffect::Custom,
                        "自定义背景",
                        "纯色或自定义壁纸\n极低性能占用",
                    ),
                ];
                for (i, (eff, label, desc)) in material_cards.into_iter().enumerate() {
                    let r = (28.0 + i as f32 * 194.0, 330.0, 176.0, 118.0);
                    let active = state.settings.background_effect == eff;
                    draw_round(
                        r,
                        7.0,
                        if active {
                            accent_rgba(accent_rgb, 0.18)
                        } else {
                            rgba(35, 39, 46, 1.0)
                        },
                        Some(if active {
                            accent
                        } else {
                            rgba(255, 255, 255, 0.14)
                        }),
                    );
                    draw_text(
                        label,
                        (r.0 + 14.0, r.1 + 18.0, r.2 - 28.0, 24.0),
                        14.0,
                        WEIGHT_SEMI_BOLD,
                        rgba(255, 255, 255, 0.96),
                    );
                    draw_text(
                        desc,
                        (r.0 + 14.0, r.1 + 52.0, r.2 - 28.0, 54.0),
                        11.8,
                        WEIGHT_NORMAL,
                        rgba(255, 255, 255, 0.72),
                    );
                }
                if state.settings.background_effect == BackgroundEffect::Liquid {
                    let explore_btn = (28.0, 464.0, 224.0, 32.0);
                    draw_round(
                        explore_btn,
                        5.0,
                        accent_rgba(accent_rgb, 0.22),
                        Some(accent),
                    );
                    draw_btn_label(
                        "打开光学滤镜轴探索与定制...",
                        explore_btn,
                        12.2,
                        WEIGHT_SEMI_BOLD,
                        rgba(255, 255, 255, 0.96),
                    );
                    draw_text(
                        "提示：选择「液态玻璃」已弹出光学滤镜轴探索窗；之后随时可在「设置 → 主题」切换材质。",
                        (28.0, 506.0, 564.0, 28.0),
                        12.0,
                        WEIGHT_NORMAL,
                        rgba(255, 255, 255, 0.60),
                    );
                } else {
                    draw_text(
                        "提示：之后随时可在「设置 → 主题」切换材质；若觉得卡顿，可随时切回「亚克力」。",
                        (28.0, 464.0, 564.0, 28.0),
                        12.0,
                        WEIGHT_NORMAL,
                        rgba(255, 255, 255, 0.60),
                    );
                }
            } else {
                draw_round(
                    (28.0, 314.0, 564.0, 86.0),
                    7.0,
                    rgba(35, 39, 46, 1.0),
                    Some(rgba(255, 255, 255, 0.12)),
                );
                draw_text(
                    "桌面接管模式使用自定义背景",
                    (46.0, 332.0, 528.0, 24.0),
                    13.5,
                    WEIGHT_SEMI_BOLD,
                    rgba(255, 255, 255, 0.92),
                );
                draw_text(
                    "你可以在「设置 → 主题」选择纯色或壁纸背景。若后续想体验实时亚克力或液态玻璃，可随时切回「开始菜单模式」。",
                    (46.0, 360.0, 528.0, 32.0),
                    12.0,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.68),
                );
            }
        }
        1 => {
            // Card 1: Taskbar Start button takeover
            let r1 = (28.0, 104.0, 564.0, 102.0);
            let on1 = state.settings.taskbar_start_button_enabled;
            draw_round(
                r1,
                7.0,
                rgba(35, 39, 46, 1.0),
                Some(if on1 {
                    accent
                } else {
                    rgba(255, 255, 255, 0.12)
                }),
            );
            draw_text(
                "替换左下角 Windows 开始按钮",
                (r1.0 + 18.0, r1.1 + 16.0, 468.0, 24.0),
                14.5,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.96),
            );
            draw_text(
                "开启后点击左下角开始图标将打开 Bicktop（不再弹出 Win11 开始菜单），\n右键仍保留系统菜单；卸载或关闭此开关可随时无痕恢复。",
                (r1.0 + 18.0, r1.1 + 46.0, 476.0, 44.0),
                12.0,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.70),
            );
            let pill = (r1.0 + r1.2 - 60.0, r1.1 + 22.0, 42.0, 20.0);
            draw_round(
                pill,
                10.0,
                if on1 {
                    accent
                } else {
                    rgba(255, 255, 255, 0.2)
                },
                None,
            );
            let kx = if on1 { pill.0 + 32.0 } else { pill.0 + 10.0 };
            unsafe {
                brush.SetColor(&rgba(255, 255, 255, 1.0));
                target.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2::new(kx * s, (pill.1 + 10.0) * s),
                        radiusX: 7.0 * s,
                        radiusY: 7.0 * s,
                    },
                    &brush,
                );
            }

            // Card 2: 3-state Explorer right-click menu
            let r2 = (28.0, 222.0, 564.0, 132.0);
            draw_round(
                r2,
                7.0,
                rgba(35, 39, 46, 1.0),
                Some(rgba(255, 255, 255, 0.14)),
            );
            draw_text(
                "资源管理器右键菜单「导入至 Bicktop」",
                (r2.0 + 18.0, r2.1 + 14.0, 520.0, 24.0),
                14.5,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.96),
            );
            draw_text(
                "无需拖拽大窗口，在桌面或文件夹右键即可快速添加为磁贴：",
                (r2.0 + 18.0, r2.1 + 40.0, 520.0, 20.0),
                12.0,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.68),
            );
            let scope_items = [
                (ContextMenuScope::Off, "关闭", "不添加右键项"),
                (
                    ContextMenuScope::AppsAndShortcuts,
                    "快捷方式与程序",
                    "推荐 · .lnk / .exe / .url",
                ),
                (
                    ContextMenuScope::AllFiles,
                    "所有文件与文件夹",
                    "支持任意文件与目录",
                ),
            ];
            for (i, (scope, label, hint)) in scope_items.into_iter().enumerate() {
                let br = (44.0 + i as f32 * 180.0, 290.0, 168.0, 46.0);
                let active = state.settings.context_menu_scope == scope;
                draw_round(
                    br,
                    5.0,
                    if active {
                        accent_rgba(accent_rgb, 0.22)
                    } else {
                        rgba(26, 30, 36, 1.0)
                    },
                    Some(if active {
                        accent
                    } else {
                        rgba(255, 255, 255, 0.14)
                    }),
                );
                draw_btn_label(
                    label,
                    (br.0, br.1 + 5.0, br.2, 20.0),
                    12.5,
                    WEIGHT_SEMI_BOLD,
                    rgba(255, 255, 255, 0.95),
                );
                draw_btn_label(
                    hint,
                    (br.0, br.1 + 25.0, br.2, 16.0),
                    10.2,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.60),
                );
            }

            // Card 3: Quick tips for Store apps & floating import dialog
            let r3 = (28.0, 370.0, 564.0, 156.0);
            draw_round(
                r3,
                7.0,
                rgba(28, 33, 40, 1.0),
                Some(rgba(255, 255, 255, 0.10)),
            );
            draw_text(
                "快速添加应用小贴士",
                (r3.0 + 18.0, r3.1 + 16.0, 520.0, 24.0),
                14.0,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.94),
            );
            draw_text(
                "• 左侧「列表视图」已自动读取全部已安装应用（含微软商店应用），\n  在应用上右键 →「固定到磁贴」即可加入主画布。\n• 画布空白处右键 →「导入...」可弹出角落悬浮小窗，边看桌面边批量拖入文件。\n• 也可以右键开启「固定模式」，此时开始菜单不会因点击外部而自动收起。",
                (r3.0 + 18.0, r3.1 + 48.0, 528.0, 96.0),
                12.0,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.74),
            );
        }
        _ => {
            let elapsed = state.anim_start.elapsed().as_secs_f32();
            draw_step3_cards(target, &brush, text, s, accent_rgb, elapsed);
        }
    }

    // Footer
    draw_round(
        SKIP_BTN,
        4.0,
        rgba(38, 42, 49, 1.0),
        Some(rgba(255, 255, 255, 0.14)),
    );
    draw_btn_label(
        "跳过",
        SKIP_BTN,
        13.0,
        WEIGHT_NORMAL,
        rgba(255, 255, 255, 0.82),
    );
    if state.step > 0 {
        draw_round(
            BACK_BTN,
            4.0,
            rgba(46, 50, 58, 1.0),
            Some(rgba(255, 255, 255, 0.16)),
        );
        draw_btn_label(
            "上一步",
            BACK_BTN,
            13.0,
            WEIGHT_NORMAL,
            rgba(255, 255, 255, 0.92),
        );
    }
    draw_round(NEXT_BTN, 4.0, accent, None);
    let next_label = if state.step < 2 {
        "下一步"
    } else {
        "开始使用"
    };
    draw_btn_label(
        next_label,
        NEXT_BTN,
        13.0,
        WEIGHT_SEMI_BOLD,
        rgba(255, 255, 255, 1.0),
    );

    let pixels = surface.finish()?;
    blit_bgra(state.hwnd, width, height, &pixels);
    Ok(())
}
