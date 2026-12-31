//! Start-popup window sizing, shadow insets, and DWM compositor motion lifecycle.

use super::*;

pub(super) fn sync_start_shadow(hwnd: HWND, app: &App) {
    if app.run_mode != bicktop_core::RunMode::Start {
        return;
    }
    let use_win32_shadow = app
        .window_presenter
        .as_ref()
        .is_none_or(|p| !p.uses_composition_shadow());
    if use_win32_shadow {
        shadow::sync_shadow(
            hwnd,
            crate::start_mode::is_visible() && !crate::start_mode::is_exit_pending(),
            app.settings.window_shadow,
            app.settings.start_fullscreen,
            app.settings.panel_radius_dip,
        );
    } else {
        shadow::hide_shadow();
    }
}

pub(super) fn compute_start_insets(settings: &Settings, scale: f32) -> (i32, i32, i32, i32) {
    if settings.start_fullscreen || settings.window_shadow == bicktop_core::WindowShadowLevel::None
    {
        return (0, 0, 0, 0);
    }
    let pad = (28.0 * scale.max(0.75)).round() as i32;
    let left = match settings.start_anchor {
        bicktop_core::StartAnchor::BottomLeft => 0,
        bicktop_core::StartAnchor::BottomCenter => pad,
    };
    (left, pad, pad, 0)
}

pub(super) fn unpack_panel_xy(app: &App, lparam: LPARAM) -> (i32, i32) {
    let (x, y) = unpack_xy(lparam);
    (x - app.start_window_insets.0, y - app.start_window_insets.1)
}

pub(super) fn offset_anchor_rect(rect: RECT, insets: (i32, i32, i32, i32)) -> RECT {
    RECT {
        left: rect.left + insets.0,
        top: rect.top + insets.1,
        right: rect.right + insets.0,
        bottom: rect.bottom + insets.1,
    }
}

pub(super) fn composition_shadow_config(
    app: &App,
) -> Option<crate::presenter::compositor_motion::ShadowConfig> {
    if app.run_mode != bicktop_core::RunMode::Start
        || app.settings.start_fullscreen
        || app.settings.window_shadow == bicktop_core::WindowShadowLevel::None
    {
        return None;
    }
    let scale = app.scale.max(0.75);
    let opacity = match app.settings.window_shadow {
        bicktop_core::WindowShadowLevel::None => return None,
        bicktop_core::WindowShadowLevel::Soft => 0.28,
        bicktop_core::WindowShadowLevel::Standard => 0.40,
        bicktop_core::WindowShadowLevel::Deep => 0.52,
    };
    let corner_dip = match app.settings.background_effect {
        bicktop_core::BackgroundEffect::Liquid => {
            let (mask, rad) = app.settings.glass_filters.effective_corner_mask();
            if mask == bicktop_core::WindowCornerMask::Sharp {
                0.0
            } else {
                rad.max(0.0)
            }
        }
        _ => app.settings.panel_radius_dip.max(0.0),
    };
    Some(crate::presenter::compositor_motion::ShadowConfig {
        blur_radius_px: (app.settings.window_shadow.blur_radius_dip() * scale).max(0.0),
        opacity,
        offset_y_px: 4.0 * scale,
        corner_radius_px: corner_dip * scale,
    })
}

pub(super) fn apply_start_window(
    hwnd: HWND,
    settings: &Settings,
    show: bool,
) -> Result<(i32, i32, i32, i32), String> {
    let mut work = RECT::default();
    // SAFETY: work is a valid RECT out pointer and the UI thread owns hwnd.
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            windows::Win32::UI::WindowsAndMessaging::SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            Default::default(),
        )
    }
    .map_err(|error| format!("读取主显示器工作区失败：{error}"))?;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let insets = compute_start_insets(settings, scale);
    let (panel_w, panel_h) = if settings.start_fullscreen {
        (work.right - work.left, work.bottom - work.top)
    } else {
        (
            (settings.start_width_dip * scale).round() as i32,
            (settings.start_height_dip * scale).round() as i32,
        )
    };
    let (panel_w, panel_h) = (panel_w.max(1), panel_h.max(1));
    let panel_x = match settings.start_anchor {
        bicktop_core::StartAnchor::BottomLeft => work.left,
        bicktop_core::StartAnchor::BottomCenter => {
            work.left + (work.right - work.left - panel_w) / 2
        }
    };
    let panel_y = work.bottom - panel_h;
    let win_x = panel_x - insets.0;
    let win_y = panel_y - insets.1;
    let win_w = panel_w + insets.0 + insets.2;
    let win_h = panel_h + insets.1 + insets.3;
    // SAFETY: hwnd is live and these scalar bounds/styles are valid UI-thread updates.
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, WS_POPUP.0 as isize);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP).0 as isize,
        );
    }
    let corner = windows::Win32::Graphics::Dwm::DWMWCP_DONOTROUND;
    // SAFETY: corner is a valid preference value for the live start window.
    let _ = unsafe {
        windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of_val(&corner) as u32,
        )
    };
    let flags = SWP_FRAMECHANGED
        | SWP_NOACTIVATE
        | if show {
            windows::Win32::UI::WindowsAndMessaging::SWP_SHOWWINDOW
        } else {
            Default::default()
        };
    // SAFETY: hwnd is live; the bounds are expanded cleanly by shadow insets.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST),
            win_x,
            win_y,
            win_w,
            win_h,
            flags,
        )
    }
    .map_err(|error| format!("设置开始模式弹出窗口边界失败：{error}"))?;
    Ok(insets)
}

pub(super) fn on_compositor_motion_completed(hwnd: HWND, app: &mut App, generation: Option<usize>) {
    if let Some(g) = generation
        && g != app.compositor_motion_generation
    {
        return;
    }
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_COMPOSITOR_GUARD);
    }
    if !app.compositor_motion_active {
        return;
    }
    app.compositor_motion_active = false;
    app.animation_elapsed_secs = app.animation_duration_secs;
    app.animation_elapsed_ms = app.animation_duration_ms;
    let endpoint = render::current_window_motion(app);
    if let Some(presenter) = app.window_presenter.as_ref() {
        presenter.stop_compositor_motion(endpoint);
    }
    finish_start_exit_if_ready(hwnd, app);
    sync_animation_timers(hwnd, app);
    update_diagnostic_title(hwnd, app);
}

pub(super) fn is_live_liquid_glass_active(app: &App) -> bool {
    !app.bottom_mode
        && app.run_mode == bicktop_core::RunMode::Start
        && app.settings.background_effect == bicktop_core::BackgroundEffect::Liquid
        && crate::start_mode::is_visible()
}

fn start_open_duration_ms(settings: &Settings) -> u32 {
    match settings
        .start_animation
        .effective_for(settings.background_effect)
    {
        bicktop_core::StartAnimation::Flow => 460,
        bicktop_core::StartAnimation::Spring => 360,
        _ => 260,
    }
}

fn start_close_duration_ms(settings: &Settings) -> u32 {
    match settings
        .start_animation
        .effective_for(settings.background_effect)
    {
        bicktop_core::StartAnimation::Flow => 260,
        bicktop_core::StartAnimation::Spring => 220,
        _ => 190,
    }
}

fn try_launch_compositor_motion(
    hwnd: HWND,
    app: &mut App,
    opening: bool,
    from_motion: render::BackdropMotion,
) -> bool {
    let can_comp = app.run_mode == bicktop_core::RunMode::Start
        && app.settings.background_effect != bicktop_core::BackgroundEffect::Liquid
        && !render::frame_trace_enabled()
        && app
            .window_presenter
            .as_ref()
            .is_some_and(Presenter::supports_compositor_motion);
    if !can_comp {
        return false;
    }
    let to_motion = if opening {
        render::BackdropMotion::IDENTITY
    } else {
        render::end_motion_for_close(app)
    };
    let effective_anim = app
        .settings
        .start_animation
        .effective_for(app.settings.background_effect);
    let params = crate::presenter::compositor_motion::CompositorMotionParams {
        animation: effective_anim,
        opening,
        duration_ms: app.animation_duration_ms,
        from_offset_y: from_motion.offset_y,
        from_scale_x: from_motion.scale_x,
        from_scale_y: from_motion.scale_y,
        from_opacity: from_motion.opacity,
        to_offset_y: to_motion.offset_y,
        to_scale_x: to_motion.scale_x,
        to_scale_y: to_motion.scale_y,
        to_opacity: to_motion.opacity,
        pivot_y: from_motion.pivot_y,
    };
    app.compositor_motion_generation = app.compositor_motion_generation.wrapping_add(1);
    let generation = app.compositor_motion_generation;
    let started = app
        .window_presenter
        .as_ref()
        .expect("presenter checked")
        .start_compositor_motion(params, hwnd, generation);
    if started {
        app.compositor_motion_active = true;
        let guard_ms = app.animation_duration_ms.saturating_add(60).max(80);
        unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_COMPOSITOR_GUARD, guard_ms, None);
        }
        true
    } else {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_COMPOSITOR_GUARD);
        }
        app.compositor_motion_active = false;
        false
    }
}

pub(super) fn show_start_popup(hwnd: HWND, app: &mut App) {
    app.start_hide_delay_elapsed_ms = None;
    app.start_hide_requested = false;
    let Ok(insets) = apply_start_window(hwnd, &app.settings, false) else {
        crate::logging::event("start-window.show.failed", &[]);
        return;
    };
    app.start_window_insets = insets;
    app.refresh_metrics();
    let interrupting = app.compositor_motion_active || crate::start_mode::is_exit_pending();
    let from_motion = if interrupting {
        render::current_window_motion(app)
    } else {
        render::start_motion_at_zero(app)
    };
    crate::start_mode::begin_show();
    app.windows_search_pending = false;
    app.motion_surface_clean = false;
    frame_stats::reset_clock();
    let open_ms = start_open_duration_ms(&app.settings);
    app.begin_animation(AnimationKind::StartOpen, open_ms);
    // Ensure presenter and pre-render ONE clean content frame before ShowWindow.
    let width = app.width.max(1) as u32;
    let height = app.height.max(1) as u32;
    let _ = ensure_window_presenter(hwnd, app, width, height);
    let comp_mode = app.settings.background_effect != bicktop_core::BackgroundEffect::Liquid
        && app
            .window_presenter
            .as_ref()
            .is_some_and(Presenter::supports_compositor_motion);
    let use_comp_shadow = app
        .window_presenter
        .as_ref()
        .is_some_and(Presenter::uses_composition_shadow);
    if comp_mode {
        // Pre-seed the starting visual offset/scale/opacity while still hidden.
        if let Some(p) = app.window_presenter.as_ref() {
            p.stop_compositor_motion(from_motion);
        }
        app.compositor_motion_active = true;
    }
    render_current_frame(hwnd, app);
    if use_comp_shadow {
        shadow::hide_shadow();
    }
    // SAFETY: hwnd is live and is an owned top-level start popup.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        if SetForegroundWindow(hwnd).as_bool() {
            crate::start_mode::confirm_foreground();
        } else {
            let flash = windows::Win32::UI::WindowsAndMessaging::FLASHWINFO {
                cbSize: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::FLASHWINFO>()
                    as u32,
                hwnd,
                dwFlags: windows::Win32::UI::WindowsAndMessaging::FLASHW_ALL
                    | windows::Win32::UI::WindowsAndMessaging::FLASHW_TIMERNOFG,
                uCount: 2,
                dwTimeout: 0,
            };
            let _ = windows::Win32::UI::WindowsAndMessaging::FlashWindowEx(&flash);
            crate::logging::event("start-window.foreground.failed", &[]);
        }
    }
    if !use_comp_shadow {
        shadow::sync_shadow(
            hwnd,
            true,
            app.settings.window_shadow,
            app.settings.start_fullscreen,
            app.settings.panel_radius_dip,
        );
    }
    frame_stats::reset_clock();
    if !try_launch_compositor_motion(hwnd, app, true, from_motion) {
        app.compositor_motion_active = false;
        let open_ms = start_open_duration_ms(&app.settings);
        app.begin_animation(AnimationKind::StartOpen, open_ms);
    }
    update_diagnostic_title(hwnd, app);
    sync_animation_timers(hwnd, app);
}

pub(super) fn hide_start_popup(hwnd: HWND, app: &mut App) {
    app.start_hide_delay_elapsed_ms = None;
    if !crate::start_mode::is_visible() {
        return;
    }
    let from_motion = render::current_window_motion(app);
    let opening = crate::start_mode::cancel_hide_for_refresh();
    if opening {
        let open_ms = start_open_duration_ms(&app.settings);
        app.begin_animation(AnimationKind::StartOpen, open_ms);
    } else {
        if !app
            .window_presenter
            .as_ref()
            .is_some_and(Presenter::uses_composition_shadow)
        {
            shadow::hide_shadow();
        }
        crate::start_mode::begin_hide();
        let close_ms = start_close_duration_ms(&app.settings);
        app.begin_animation(AnimationKind::StartClose, close_ms);
    }
    if !app.animation_active() {
        finish_start_exit_if_ready(hwnd, app);
        sync_animation_timers(hwnd, app);
        return;
    }
    if try_launch_compositor_motion(hwnd, app, opening, from_motion) {
        sync_animation_timers(hwnd, app);
        update_diagnostic_title(hwnd, app);
        return;
    }
    sync_animation_timers(hwnd, app);
    // Preserve motion_surface_clean so StartClose immediately runs the GPU fast path.
    let was_clean = app.motion_surface_clean;
    invalidate(hwnd);
    app.motion_surface_clean = was_clean;
}

pub(super) fn toggle_start_popup(hwnd: HWND, app: &mut App) {
    if crate::start_mode::consume_blur_hide_on_start() {
        return;
    }
    if crate::start_mode::is_visible() && !crate::start_mode::is_exit_pending() {
        hide_start_popup(hwnd, app);
    } else {
        show_start_popup(hwnd, app);
    }
}

pub(super) fn finish_start_exit_if_ready(hwnd: HWND, app: &mut App) {
    if app.run_mode != bicktop_core::RunMode::Start {
        return;
    }
    if crate::start_mode::take_collapse_request()
        && crate::start_mode::is_visible()
        && !crate::start_mode::is_exit_pending()
    {
        hide_start_popup(hwnd, app);
    }
    if crate::start_mode::is_exit_pending()
        && !app.compositor_motion_active
        && !app.animation_active()
    {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_COMPOSITOR_GUARD);
        }
        shadow::hide_shadow();
        // SAFETY: hwnd is the owned start popup and is still live.
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        set_liquid_live_timer(hwnd, false, 0);
        if let Some(presenter) = app.window_presenter.as_ref() {
            presenter.release_live_liquid();
        }
        crate::start_mode::finish_hide();
        let _ = app.close_nav_panel();
        if app.windows_search_pending {
            app.windows_search_pending = false;
            crate::start_mode::launch_windows_start_search();
        }
        update_diagnostic_title(hwnd, app);
    }
}

pub(super) fn start_popup_hit_test(
    hwnd: HWND,
    insets: (i32, i32, i32, i32),
    lparam: LPARAM,
) -> LRESULT {
    let x = (lparam.0 & 0xffff) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
    let mut bounds = RECT::default();
    // SAFETY: bounds is a valid out pointer and hwnd is live.
    if unsafe { GetWindowRect(hwnd, &mut bounds) }.is_err() {
        return LRESULT(HTCLIENT as isize);
    }
    let panel_top = bounds.top + insets.1;
    let panel_right = bounds.right - insets.2;
    let grip = 10_i32;
    if x >= panel_right - grip
        && x <= panel_right + 2
        && y >= panel_top - 2
        && y <= panel_top + grip
    {
        LRESULT(HTTOPRIGHT as isize)
    } else if y >= panel_top - 2 && y <= panel_top + grip && x <= panel_right + 2 {
        LRESULT(HTTOP as isize)
    } else if x >= panel_right - grip && x <= panel_right + 2 && y >= panel_top - 2 {
        LRESULT(HTRIGHT as isize)
    } else {
        LRESULT(HTCLIENT as isize)
    }
}

pub(super) fn persist_start_popup_size(hwnd: HWND, app: &mut App) {
    let mut bounds = RECT::default();
    // SAFETY: bounds is a valid out pointer and hwnd is live.
    if unsafe { GetWindowRect(hwnd, &mut bounds) }.is_err() {
        return;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let (il, it, ir, ib) = app.start_window_insets;
    let width = (bounds.right - bounds.left - il - ir).max(1) as f32 / scale;
    let height = (bounds.bottom - bounds.top - it - ib).max(1) as f32 / scale;
    let (width, height) = bicktop_core::clamp_start_size(width, height);
    app.settings.start_width_dip = width;
    app.settings.start_height_dip = height;
    app.persist_settings();
}
