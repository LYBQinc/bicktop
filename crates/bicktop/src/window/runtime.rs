use super::*;

pub(super) static REDRAW_PENDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn current_frame_latency_waitable(
    app: &App,
) -> Option<windows::Win32::Foundation::HANDLE> {
    if app.bottom_mode {
        app.desktop.frame_latency_waitable()
    } else {
        app.window_presenter
            .as_ref()
            .and_then(Presenter::frame_latency_waitable)
    }
}

pub(super) fn waitable_pacing_active(app: &App) -> bool {
    waitable_pacing_allowed(
        app.waitable_pacing_disabled,
        waitable_pacing_eligible(
            app.animation_active(),
            app.compositor_motion_active(),
            app.needs_continuous_frames(),
        ),
        current_frame_latency_waitable(app).is_some(),
    )
}

pub(super) fn handle_hosted_settings_changed(hwnd: HWND, app: &mut App) {
    let active_settings = crate::app::settings_path();
    let active_tiles = crate::app::tiles_path();
    if app.store.path() != active_settings {
        app.store = SettingsStore::new(active_settings);
    }
    if app.tile_store.path() != active_tiles {
        app.tile_store = bicktop_core::TileBoardStore::new(active_tiles);
    }
    match app.store.load() {
        Ok(outcome) if outcome.settings != app.settings => {
            app.apply_external_settings(outcome.settings);
            if let Some(warning) = outcome.warning {
                app.status_text = warning;
                app.status_is_error = true;
            }
        }
        Ok(_) => {}
        Err(error) => {
            app.status_text = format!("重新读取设置失败：{error}");
            app.status_is_error = true;
        }
    }
    finalize_hosted_settings_change(hwnd, app);
    sync_animation_timers(hwnd, app);
    invalidate(hwnd);
}

pub(super) fn destroy_application(hwnd: HWND, app: &mut App) {
    aux_dialogs::close_all();
    taskbar_host::destroy_taskbar_host();
    crate::ui::settings_window::destroy_all();
    tray::remove_tray(hwnd);
    shadow::destroy_shadow();
    // SAFETY: Every timer id was created for this live window and is cancelled exactly once.
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_MAINTAIN_DESKTOP);
        let _ = KillTimer(Some(hwnd), TIMER_ANIMATION);
        let _ = KillTimer(Some(hwnd), TIMER_SETTINGS);
        let _ = KillTimer(Some(hwnd), TIMER_TILES);
        let _ = KillTimer(Some(hwnd), TIMER_SPARSE);
        let _ = KillTimer(Some(hwnd), TIMER_SETTINGS_WATCH);
    }
    app.timer_animation_running = false;
    set_high_res_timer(false);
    SPARSE_TIMER_DEADLINE.set(None);
    if let Some(mut target) = app.drop_target.take() {
        target.revoke();
    }
    app.desktop.release();
    app.clear_window_presenter();
    app.persist_pending();
    // SAFETY: Posts WM_QUIT to this GUI thread's queue.
    unsafe {
        PostQuitMessage(0);
    }
}

pub(super) fn toggle_window_mode(hwnd: HWND, app: &mut App) {
    if app.bottom_mode {
        app.desktop.detach(hwnd);
        app.clear_window_presenter();
        app.bottom_mode = false;
        app.status_is_error = false;
        app.clear_regular_status();
        apply_windowed_window(hwnd);
    } else {
        // Drop the HWND-bound swap chain before reparenting into Explorer.
        app.clear_window_presenter();
        match app.desktop.attach(hwnd) {
            Ok(()) => {
                app.bottom_mode = true;
                app.status_is_error = false;
                app.clear_regular_status();
            }
            Err(error) => {
                eprintln!("切换嵌入桌面模式失败：{error}");
                app.bottom_mode = false;
                app.status_text = format!("无法嵌入桌面，保留普通窗口：{error}");
                app.status_is_error = true;
                apply_windowed_window(hwnd);
            }
        }
    }
    app.refresh_metrics();
}

pub(super) fn apply_windowed_window(hwnd: HWND) {
    let style = (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize;
    // SAFETY: hwnd is the live application window owned by this UI thread.
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, 0);
    }

    let (x, y, width, height) = initial_window_bounds(false);
    // SAFETY: The new style matches WS_OVERLAPPEDWINDOW bounds. SWP_SHOWWINDOW
    // sets WS_VISIBLE directly, avoiding the first-call STARTUPINFO override
    // that applies when ShowWindow is invoked for a freshly launched process.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_FRAMECHANGED | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

fn start_corner_radius_dip(settings: &Settings) -> f32 {
    match settings.background_effect {
        bicktop_core::BackgroundEffect::Liquid => bicktop_core::DEFAULT_LIQUID_GLASS_RADIUS_DIP,
        bicktop_core::BackgroundEffect::Custom | bicktop_core::BackgroundEffect::Acrylic
            if settings.start_fullscreen =>
        {
            0.0
        }
        bicktop_core::BackgroundEffect::Custom | bicktop_core::BackgroundEffect::Acrylic => {
            settings.panel_radius_dip.max(0.0)
        }
    }
}

fn composition_shadow_parameters_for(
    settings: &Settings,
    run_mode: bicktop_core::RunMode,
    scale: f32,
) -> Option<crate::presenter::ShadowSpec> {
    if run_mode != bicktop_core::RunMode::Start
        || settings.start_fullscreen
        || settings.window_shadow == bicktop_core::WindowShadowLevel::None
    {
        return None;
    }
    let blur_radius_px = (settings.window_shadow.blur_radius_dip() * scale).max(1.0);
    let opacity = match settings.window_shadow {
        bicktop_core::WindowShadowLevel::None => 0.0,
        bicktop_core::WindowShadowLevel::Soft => 0.24,
        bicktop_core::WindowShadowLevel::Standard => 0.36,
        bicktop_core::WindowShadowLevel::Deep => 0.48,
    };
    Some(crate::presenter::ShadowSpec {
        blur_radius_px,
        corner_radius_px: (start_corner_radius_dip(settings) * scale).max(0.0),
        opacity,
        offset_y: (blur_radius_px * 0.14).round(),
    })
}

const SPRING_OFFSET_DISTANCE_PX: f32 = 32.0;
const SPRING_NORMALIZED_OVERSHOOT: f32 = 0.14;
const SPRING_SCALE_TRAVEL: f32 = 0.10;

fn start_window_margins_px(
    app: &App,
    panel_width: i32,
    panel_height: i32,
    scale: f32,
) -> (i32, i32, i32, i32) {
    let shadow = composition_shadow_parameters_for(&app.settings, app.run_mode, scale);
    let shadow_margin = shadow.map_or(0, |spec| {
        (spec.blur_radius_px * 2.0 + spec.offset_y + 12.0).ceil() as i32
    });
    start_window_margins_for_policy(
        app.settings.start_animation,
        app.animation_scale(),
        panel_width,
        panel_height,
        shadow_margin,
    )
}

pub(super) fn start_window_margins_for_policy(
    start_animation: bicktop_core::StartAnimation,
    animation_scale: f32,
    panel_width: i32,
    panel_height: i32,
    shadow_margin: i32,
) -> (i32, i32, i32, i32) {
    let panel_width = panel_width.max(1) as f32;
    let panel_height = panel_height.max(1) as f32;
    let shadow_margin = shadow_margin.max(0);
    if animation_scale <= 0.0 {
        return (shadow_margin, shadow_margin, shadow_margin, shadow_margin);
    }

    match start_animation {
        bicktop_core::StartAnimation::Slide => {
            let motion_distance = (panel_height * 0.14).clamp(48.0, 140.0).ceil() as i32;
            (
                shadow_margin,
                shadow_margin,
                shadow_margin,
                shadow_margin.saturating_add(motion_distance.max(1)),
            )
        }
        bicktop_core::StartAnimation::Spring => {
            // A natural-motion spring overshoots its normalized travel by less
            // than 14%. Scale only travels 10% of the way to 1.0, so its peak
            // is below 1.014; include the shadow extent that scales with the
            // root as well as the offset overshoot past the top resting edge.
            let scale_overshoot = SPRING_NORMALIZED_OVERSHOOT * SPRING_SCALE_TRAVEL;
            let side_scale_margin =
                ((panel_width * 0.5 + shadow_margin as f32) * scale_overshoot).ceil() as i32;
            let vertical_scale_margin =
                ((panel_height * 0.5 + shadow_margin as f32) * scale_overshoot).ceil() as i32;
            let offset_overshoot =
                (SPRING_OFFSET_DISTANCE_PX * SPRING_NORMALIZED_OVERSHOOT).ceil() as i32;
            let side = shadow_margin.saturating_add(side_scale_margin);
            let vertical = shadow_margin.saturating_add(vertical_scale_margin);
            (
                side,
                vertical.saturating_add(offset_overshoot),
                side,
                vertical.saturating_add(SPRING_OFFSET_DISTANCE_PX as i32),
            )
        }
        bicktop_core::StartAnimation::Fade
        | bicktop_core::StartAnimation::Scale
        | bicktop_core::StartAnimation::None => {
            (shadow_margin, shadow_margin, shadow_margin, shadow_margin)
        }
    }
}

pub(super) fn apply_start_window(hwnd: HWND, app: &mut App, show: bool) -> Result<(), String> {
    let _ = app.cancel_window_compositor_motion();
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
    let (panel_width, panel_height) = if app.settings.start_fullscreen {
        (work.right - work.left, work.bottom - work.top)
    } else {
        (
            (app.settings.start_width_dip * scale).round() as i32,
            (app.settings.start_height_dip * scale).round() as i32,
        )
    };
    let (panel_width, panel_height) = (panel_width.max(1), panel_height.max(1));
    let margins = start_window_margins_px(app, panel_width, panel_height, scale);
    let total_width = panel_width
        .saturating_add(margins.0)
        .saturating_add(margins.2)
        .max(1);
    let total_height = panel_height
        .saturating_add(margins.1)
        .saturating_add(margins.3)
        .max(1);
    let panel_x = match app.settings.start_anchor {
        bicktop_core::StartAnchor::BottomLeft => work.left,
        bicktop_core::StartAnchor::BottomCenter => {
            work.left + (work.right - work.left - panel_width) / 2
        }
    };
    let panel_y = work.bottom - panel_height;
    let x = panel_x - margins.0;
    let y = panel_y - margins.1;
    app.start_frame_margins_px = margins;
    app.width = panel_width;
    app.height = panel_height;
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
    // SAFETY: hwnd is live; the panel is positioned in the primary work area
    // and the surrounding transparent margin is reserved for shadow/motion.
    unsafe {
        SetWindowPos(
            hwnd,
            Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST),
            x,
            y,
            total_width,
            total_height,
            flags,
        )
    }
    .map_err(|error| format!("设置开始模式弹出窗口边界失败：{error}"))
}
pub(super) fn show_start_popup(hwnd: HWND, app: &mut App) {
    app.start_hide_delay_elapsed_ms = None;
    app.clear_start_hide_deadline();
    app.start_hide_requested = false;
    // Position the still-hidden popup first so the screen capture selects the
    // exact pixels underneath it, including composed and layered windows.
    if apply_start_window(hwnd, app, false).is_err() {
        crate::logging::event("start-window.show.failed", &[]);
        return;
    }
    app.refresh_metrics();
    crate::start_mode::begin_show();
    app.windows_search_pending = false;
    let started_at = Instant::now();
    app.begin_animation_at(AnimationKind::StartOpen, 260, started_at);
    // Pre-warm Direct2D, DirectComposition presenter, backdrop material, and
    // icons while hidden so cold working-set paging never eats into the
    // timeline. This is an unsynchronized hidden frame, never a visible one.
    render_current_frame(hwnd, app, false);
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
    app.advance_animation_at(Instant::now());
    start_compositor_window_motion(hwnd, app);
    let composition_shadow = app
        .window_presenter
        .as_ref()
        .is_some_and(Presenter::uses_composition_shadow);
    if composition_shadow {
        shadow::hide_shadow();
    } else {
        shadow::sync_shadow(
            hwnd,
            true,
            app.settings.window_shadow,
            app.settings.start_fullscreen,
            start_corner_radius_dip(&app.settings),
            app.start_frame_margins_px,
        );
    }
    update_diagnostic_title(hwnd, app);
    sync_animation_timers(hwnd, app);
}

pub(super) fn hide_start_popup(hwnd: HWND, app: &mut App) {
    app.start_hide_delay_elapsed_ms = None;
    if !crate::start_mode::is_visible() {
        app.clear_start_hide_deadline();
        return;
    }
    let now = Instant::now();
    if crate::start_mode::cancel_hide_for_refresh() {
        app.clear_start_hide_deadline();
        app.begin_animation_at(AnimationKind::StartOpen, 260, now);
    } else {
        crate::start_mode::begin_hide();
        app.begin_animation_at(AnimationKind::StartClose, 190, now);
        app.arm_start_hide_deadline(now);
    }
    start_compositor_window_motion(hwnd, app);
    let composition_shadow = app
        .window_presenter
        .as_ref()
        .is_some_and(Presenter::uses_composition_shadow);
    if composition_shadow {
        // The DropShadow lives in the same composition tree as the panel and
        // therefore follows exactly the same offset, scale, and opacity curve.
        shadow::hide_shadow();
    } else {
        // Keep the GDI fallback visible for CPU/timer-driven motion. It is
        // hidden by finish_start_exit_if_ready once the close has settled.
        shadow::sync_shadow(
            hwnd,
            true,
            app.settings.window_shadow,
            app.settings.start_fullscreen,
            start_corner_radius_dip(&app.settings),
            app.start_frame_margins_px,
        );
    }
    if start_exit_is_settled(app) {
        finish_start_exit_if_ready(hwnd, app);
    }
    sync_animation_timers(hwnd, app);
    invalidate(hwnd);
}

fn start_compositor_window_motion(_hwnd: HWND, app: &mut App) -> WindowMotionStart {
    if app.run_mode != bicktop_core::RunMode::Start
        || !matches!(
            app.animation_kind,
            AnimationKind::StartOpen | AnimationKind::StartClose
        )
        || render::frame_trace_enabled()
        || !app
            .window_presenter
            .as_ref()
            .is_some_and(Presenter::supports_window_motion)
    {
        let _ = app.cancel_window_compositor_motion();
        return WindowMotionStart::Unsupported;
    }

    let remaining_ms = app
        .animation_duration_ms
        .saturating_sub(app.animation_elapsed_ms);
    let from = render::current_window_motion(app);
    let to = render::target_window_motion(app);
    let opening = app.animation_kind == AnimationKind::StartOpen;
    let generation = app.allocate_compositor_motion_generation();
    let result = app
        .window_presenter
        .as_ref()
        .expect("window presenter was checked above")
        .animate_window_motion(
            from,
            to,
            remaining_ms,
            app.animation_scale(),
            app.settings.start_animation,
            opening,
            generation,
            WM_APP_COMPOSITION_DONE,
        );
    match result {
        WindowMotionStart::Animated => {
            app.mark_compositor_motion_started(generation, Instant::now());
        }
        WindowMotionStart::Settled => {
            app.settle_start_animation();
        }
        WindowMotionStart::Unsupported => {
            let _ = app.cancel_window_compositor_motion();
        }
    }
    result
}

fn start_exit_is_settled(app: &App) -> bool {
    !app.animation_active() && app.compositor_motion_active_generation.is_none()
}

pub(super) fn toggle_start_popup(hwnd: HWND, app: &mut App) {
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
    if !crate::start_mode::is_exit_pending() {
        return;
    }
    let now = Instant::now();
    let settled = start_exit_is_settled(app);
    let deadline_expired = app.start_hide_deadline_expired_at(now);
    if !settled && !deadline_expired {
        return;
    }
    if !settled {
        // A composition batch can lose its completion notification, leaving
        // the visual at its transparent endpoint while the HWND stays visible
        // and topmost. Force the retained motion to its endpoint and hide the
        // window at the hard deadline.
        let _ = app.cancel_window_compositor_motion_at(now);
        app.settle_start_animation();
        crate::logging::event("start-window.hide.deadline", &[]);
    }
    app.clear_start_hide_deadline();
    REDRAW_PENDING.store(false, std::sync::atomic::Ordering::Release);
    shadow::hide_shadow();
    // SAFETY: hwnd is the owned start popup and is still live.
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    crate::start_mode::finish_hide();
    let _ = app.close_nav_panel();
    if app.windows_search_pending {
        app.windows_search_pending = false;
        crate::start_mode::launch_windows_start_search();
    }
    update_diagnostic_title(hwnd, app);
}

pub(super) fn start_popup_hit_test(hwnd: HWND, app: &App, lparam: LPARAM) -> LRESULT {
    let x = (lparam.0 & 0xffff) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
    let mut bounds = RECT::default();
    // SAFETY: bounds is a valid out pointer and hwnd is live.
    if unsafe { GetWindowRect(hwnd, &mut bounds) }.is_err() {
        return LRESULT(HTCLIENT as isize);
    }
    let (left, top, right, bottom) = app.start_frame_margins_px;
    let panel = RECT {
        left: bounds.left + left,
        top: bounds.top + top,
        right: bounds.right - right,
        bottom: bounds.bottom - bottom,
    };
    if x < panel.left || x >= panel.right || y < panel.top || y >= panel.bottom {
        return LRESULT(HTTRANSPARENT as isize);
    }
    let grip = 10_i32;
    if x >= panel.right - grip && y <= panel.top + grip {
        LRESULT(HTTOPRIGHT as isize)
    } else if y <= panel.top + grip {
        LRESULT(HTTOP as isize)
    } else if x >= panel.right - grip {
        LRESULT(HTRIGHT as isize)
    } else {
        LRESULT(HTCLIENT as isize)
    }
}

pub(super) fn persist_start_popup_size(_hwnd: HWND, app: &mut App) {
    let scale = app.scale.max(0.1);
    let width = app.width.max(1) as f32 / scale;
    let height = app.height.max(1) as f32 / scale;
    let (width, height) = bicktop_core::clamp_start_size(width, height);
    app.settings.start_width_dip = width;
    app.settings.start_height_dip = height;
    app.persist_settings();
}

pub(super) fn finalize_hosted_settings_change(hwnd: HWND, app: &mut App) {
    if let Err(error) =
        crate::startup_registry::sync_launch_on_startup(app.settings.launch_on_startup)
    {
        app.status_text = error;
        app.status_is_error = true;
    }
    if let Err(error) =
        crate::context_menu_registry::sync_context_menu(app.settings.context_menu_enabled)
    {
        app.status_text = error;
        app.status_is_error = true;
    }
    tray::sync_tray_visibility(hwnd, !app.settings.hide_tray_icon);
    taskbar_host::sync_taskbar_host(hwnd, &app.settings);
    if app.launch_mode_override.is_none() && app.run_mode != app.settings.run_mode {
        let _ = switch_run_mode(hwnd, app, app.settings.run_mode);
    } else if app.run_mode == bicktop_core::RunMode::Start {
        let visible = crate::start_mode::is_visible() && !crate::start_mode::is_exit_pending();
        let _ = apply_start_window(hwnd, app, visible);
        app.refresh_metrics();
        let _ = app.refresh_background(true);
        crate::start_mode::maintain(hwnd, &app.settings);
        if !app
            .window_presenter
            .as_ref()
            .is_some_and(Presenter::uses_composition_shadow)
        {
            shadow::sync_shadow(
                hwnd,
                crate::start_mode::is_visible() && !crate::start_mode::is_exit_pending(),
                app.settings.window_shadow,
                app.settings.start_fullscreen,
                start_corner_radius_dip(&app.settings),
                app.start_frame_margins_px,
            );
        }
    }
}

pub(super) fn switch_run_mode(
    hwnd: HWND,
    app: &mut App,
    requested: bicktop_core::RunMode,
) -> Result<(), String> {
    let previous = app.run_mode;
    if previous == requested {
        return Ok(());
    }
    // Strict order: input hooks/hotkeys, old HWND host, new host, wallpaper cache.
    crate::start_mode::deactivate();
    app.clear_window_presenter();
    if app.bottom_mode {
        app.desktop.detach(hwnd);
        app.bottom_mode = false;
    }
    let result = match requested {
        bicktop_core::RunMode::Desktop => app
            .desktop
            .attach(hwnd)
            .map(|()| {
                app.bottom_mode = true;
            })
            .map_err(|error| format!("创建桌面宿主失败：{error}")),
        bicktop_core::RunMode::Start => {
            // SAFETY: hwnd is live and remains owned while its host is rebuilt.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            apply_start_window(hwnd, app, false)
                .and_then(|()| crate::start_mode::activate(hwnd, &app.settings))
        }
    };
    if let Err(error) = result {
        app.run_mode = previous;
        app.clear_window_presenter();
        app.bottom_mode = false;
        let _ = match previous {
            bicktop_core::RunMode::Desktop => app.desktop.attach(hwnd).map(|()| {
                app.bottom_mode = true;
            }),
            bicktop_core::RunMode::Start => apply_start_window(hwnd, app, false)
                .and_then(|()| crate::start_mode::activate(hwnd, &app.settings)),
        };
        app.status_text = format!("切换运行模式失败，已回滚到 {}：{error}", previous.label());
        app.status_is_error = true;
        app.refresh_metrics();
        return Err(error);
    }
    app.run_mode = requested;
    app.wallpaper = crate::app::WallpaperCache::default();
    let _ = app.refresh_background(true);
    app.refresh_metrics();
    app.status_is_error = false;
    app.status_text.clear();
    update_diagnostic_title(hwnd, app);
    invalidate(hwnd);
    Ok(())
}
pub(super) fn maintain_embedded_mode(hwnd: HWND, app: &mut App) {
    if app.desktop.maintain(hwnd).is_err() {
        app.desktop.detach(hwnd);
        app.clear_window_presenter();
        app.bottom_mode = false;
        crate::logging::event("desktop-host.changed", &[]);
        apply_windowed_window(hwnd);
        app.refresh_metrics();
        invalidate(hwnd);
    }
}

pub(super) fn paint_window(hwnd: HWND, app: &mut App) {
    // SAFETY: WM_PAINT owns the update region. BeginPaint and EndPaint are
    // kept paired on every path so the update region is always validated.
    let mut paint_struct = PAINTSTRUCT::default();
    // SAFETY: WM_PAINT supplies a live HWND and paint_struct is a valid out pointer.
    let _window_dc = unsafe { BeginPaint(hwnd, &mut paint_struct) };

    REDRAW_PENDING.store(true, std::sync::atomic::Ordering::Release);
    if !waitable_pacing_active(app) {
        render_animation_frame(hwnd, app, false);
    }

    // SAFETY: Matches BeginPaint above.
    unsafe {
        let _ = EndPaint(hwnd, &paint_struct);
    }
}

pub(super) fn render_animation_frame(hwnd: HWND, app: &mut App, synced: bool) {
    // Drain asynchronous icon/folder work before deciding whether the
    // composition-driven window motion still owns the whole animation. The
    // moving visual is retained by the compositor, so no per-frame CPU raster
    // is needed while only the root window motion is changing.
    let folders = app.poll_folder_results();
    let icons = app.poll_icon_results();
    if folders == 0 && icons == 0 && app.compositor_motion_active() && app.is_pure_window_motion() {
        // The retained visual is moving on the compositor thread. Keep the
        // content request dirty until root motion settles (or until fresh
        // asynchronous content arrives) so the update cannot be lost.
        REDRAW_PENDING.store(true, std::sync::atomic::Ordering::Release);
        sync_animation_timers(hwnd, app);
        update_diagnostic_title(hwnd, app);
        return;
    }
    let _ = render_current_frame_result(hwnd, app, synced);
}

fn render_current_frame_inner(hwnd: HWND, app: &mut App, synced: bool) -> Result<(), String> {
    let _ = app.poll_folder_results();
    let _ = app.poll_icon_results();
    sync_animation_timers(hwnd, app);
    if app.bottom_mode {
        if let Some(frame) = render::Frame::render_live(app, false) {
            let result = app.desktop.present_frame(&frame, synced);
            frame.recycle();
            if let Err(error) = result {
                crate::logging::event("desktop-frame.present.failed", &[]);
                return Err(error);
            }
        } else {
            crate::logging::event("frame.render.failed", &[]);
            return Err("桌面帧渲染失败".to_owned());
        }
    } else {
        let width = app.width.max(1) as u32;
        let height = app.height.max(1) as u32;
        let gpu_window_motion = match ensure_window_presenter(hwnd, app, width, height) {
            Ok(()) => {
                app.run_mode == bicktop_core::RunMode::Start
                    && matches!(
                        app.animation_kind,
                        AnimationKind::StartOpen | AnimationKind::StartClose
                    )
                    && !render::frame_trace_enabled()
                    && app
                        .window_presenter
                        .as_ref()
                        .is_some_and(Presenter::supports_window_motion)
            }
            Err(_) => false,
        };
        if let Some(frame) = render::Frame::render_live(app, gpu_window_motion) {
            let result = present_window_frame(hwnd, app, &frame, synced);
            frame.recycle();
            if let Err(error) = result {
                crate::logging::event("window-frame.present.failed", &[]);
                return Err(error);
            }
        } else {
            crate::logging::event("frame.render.failed", &[]);
            return Err("窗口帧渲染失败".to_owned());
        }
    }
    update_diagnostic_title(hwnd, app);
    // Presenter creation may have just enabled a waitable object. Reconcile
    // timers after that creation so the fallback clock is stopped immediately.
    sync_animation_timers(hwnd, app);
    Ok(())
}

fn render_current_frame_result(hwnd: HWND, app: &mut App, synced: bool) -> Result<(), String> {
    match render_current_frame_inner(hwnd, app, synced) {
        Ok(()) => {
            REDRAW_PENDING.store(false, std::sync::atomic::Ordering::Release);
            Ok(())
        }
        Err(error) => {
            // A failed raster or present did not consume the requested content.
            // Retain it so the next paced tick, timer, or completion can retry.
            REDRAW_PENDING.store(true, std::sync::atomic::Ordering::Release);
            sync_animation_timers(hwnd, app);
            Err(error)
        }
    }
}

pub(super) fn render_current_frame(hwnd: HWND, app: &mut App, synced: bool) {
    let _ = render_current_frame_result(hwnd, app, synced);
}

pub(super) fn render_waitable_frame(hwnd: HWND, app: &mut App) -> Result<(), String> {
    let _ = app.advance_animation_at(Instant::now());
    consume_start_hide_request(hwnd, app);
    finish_start_exit_if_ready(hwnd, app);
    render_current_frame_result(hwnd, app, true)
}

fn ensure_window_presenter(
    hwnd: HWND,
    app: &mut App,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let (left, top, _, _) = app.start_frame_margins_px;
    let content_offset = (left, top);
    let shadow = (app.run_mode == bicktop_core::RunMode::Start)
        .then(|| {
            composition_shadow_parameters_for(&app.settings, app.run_mode, app.scale.max(0.75))
        })
        .flatten();
    let strategy_mismatch = app.window_presenter.as_ref().is_none_or(|presenter| {
        app.run_mode == bicktop_core::RunMode::Start
            && !presenter.matches_requested_backdrop(app.uses_system_material())
    });
    let mut needs_recreate = strategy_mismatch;
    if !needs_recreate
        && app
            .window_presenter
            .as_ref()
            .is_some_and(|presenter| !presenter.matches_dimensions(width, height))
    {
        // ResizeBuffers invalidates the retained visual tree. Cancel both
        // sides first so a failed resize cannot leave App waiting forever.
        let _ = app.cancel_window_compositor_motion();
        let resized = app
            .window_presenter
            .as_mut()
            .is_some_and(|presenter| presenter.resize(width, height).is_ok());
        if resized {
            app.window_presenter_revision = app.window_presenter_revision.wrapping_add(1);
        } else {
            needs_recreate = true;
        }
    }
    if needs_recreate {
        app.clear_window_presenter();
        let presenter = if app.run_mode == bicktop_core::RunMode::Start {
            Presenter::create_transparent(
                hwnd,
                width,
                height,
                system_material_parameters(app),
                content_offset,
                shadow,
            )
        } else {
            Presenter::create(hwnd, width, height)
        }
        .map_err(|error| format!("创建窗口呈现器失败：{error}"))?;
        app.replace_window_presenter(presenter);
    } else if let Some(presenter) = app.window_presenter.as_mut() {
        presenter.set_content_offset(content_offset.0, content_offset.1);
        presenter.set_shadow(shadow);
    }
    Ok(())
}

pub(super) fn present_window_frame(
    hwnd: HWND,
    app: &mut App,
    frame: &render::Frame,
    synced: bool,
) -> Result<(), String> {
    ensure_window_presenter(hwnd, app, frame.width(), frame.height())?;

    if let (Some(presenter), Some((sigma, refraction, corner_radius_px))) = (
        app.window_presenter.as_ref(),
        system_material_parameters(app),
    ) {
        presenter.set_backdrop_material(sigma, refraction, corner_radius_px);
    }

    let first = present_window_presenter(app, frame, synced);
    match first {
        Ok(()) => Ok(()),
        Err(PresentError::Other(error)) => {
            app.clear_window_presenter();
            Err(format!("窗口呈现失败：{error}"))
        }
        Err(PresentError::DeviceLost) => {
            app.clear_window_presenter();
            let presenter = if app.run_mode == bicktop_core::RunMode::Start {
                let (left, top, _, _) = app.start_frame_margins_px;
                let shadow = composition_shadow_parameters_for(
                    &app.settings,
                    app.run_mode,
                    app.scale.max(0.75),
                );
                Presenter::create_transparent(
                    hwnd,
                    frame.width(),
                    frame.height(),
                    system_material_parameters(app),
                    (left, top),
                    shadow,
                )
            } else {
                Presenter::create(hwnd, frame.width(), frame.height())
            }
            .map_err(|error| format!("图形设备丢失，重新创建窗口呈现器失败：{error}"))?;
            app.replace_window_presenter(presenter);

            // A recovered presenter may fall back to a strategy without
            // Composition window motion. Re-rasterize once in CPU-baked form
            // so that the frame and the surface cannot apply motion twice.
            let retry_frame = (!frame.motion_baked_into_pixels()
                && !app
                    .window_presenter
                    .as_ref()
                    .is_some_and(Presenter::supports_window_motion))
            .then(|| render::Frame::render_live(app, false))
            .flatten();
            let retry = retry_frame.as_ref().unwrap_or(frame);
            let result = present_window_presenter(app, retry, synced);
            if let Some(temporary) = retry_frame {
                temporary.recycle();
            }
            match result {
                Ok(()) => Ok(()),
                Err(PresentError::DeviceLost) => {
                    app.clear_window_presenter();
                    Err("图形设备丢失，窗口呈现重试仍失败".to_owned())
                }
                Err(PresentError::Other(error)) => {
                    app.clear_window_presenter();
                    Err(format!("图形设备恢复后的窗口呈现失败：{error}"))
                }
            }
        }
    }
}

fn present_window_presenter(
    app: &App,
    frame: &render::Frame,
    synced: bool,
) -> std::result::Result<(), PresentError> {
    let presenter = app
        .window_presenter
        .as_ref()
        .expect("window presenter was ensured before presenting");
    if synced {
        presenter.present_synced(frame)
    } else {
        presenter.present(frame)
    }
}

fn system_material_parameters(app: &App) -> Option<(f32, f32, f32)> {
    let scale = app.scale.max(0.75);
    app.uses_system_material()
        .then(|| match app.settings.background_effect {
            bicktop_core::BackgroundEffect::Liquid => (
                8.0 * scale,
                app.settings.refraction_strength.max(0.0),
                bicktop_core::DEFAULT_LIQUID_GLASS_RADIUS_DIP * scale,
            ),
            _ => {
                let radius = if app.settings.start_fullscreen {
                    0.0
                } else {
                    app.settings.panel_radius_dip.max(0.0) * scale
                };
                (app.settings.blur_sigma.max(0.0) * scale, 0.0, radius)
            }
        })
}

pub(super) fn sync_animation_timers(hwnd: HWND, app: &mut App) {
    let now = Instant::now();
    if app.needs_continuous_frames() {
        if SPARSE_TIMER_DEADLINE.get().is_some() {
            // SAFETY: The sparse timer belongs to this live window.
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_SPARSE) };
            SPARSE_TIMER_DEADLINE.set(None);
        }
        if waitable_pacing_active(app) {
            if app.timer_animation_running {
                // SAFETY: The animation timer belongs to this live window.
                let _ = unsafe { KillTimer(Some(hwnd), TIMER_ANIMATION) };
                app.timer_animation_running = false;
                set_high_res_timer(false);
            }
            return;
        }
        if !app.timer_animation_running {
            // SAFETY: hwnd is live for the duration of the message loop.
            let timer = unsafe { SetTimer(Some(hwnd), TIMER_ANIMATION, ANIMATION_FRAME_MS, None) };
            app.timer_animation_running = timer != 0;
            set_high_res_timer(app.timer_animation_running);
        }
        return;
    }

    let _ = app.catch_up_wall_clock(now);
    if app.timer_animation_running {
        // SAFETY: The animation timer belongs to this live window.
        let _ = unsafe { KillTimer(Some(hwnd), TIMER_ANIMATION) };
        app.timer_animation_running = false;
        set_high_res_timer(false);
    }
    if !app.animation_active() && !app.compositor_motion_active() {
        app.animation_kind = AnimationKind::None;
    }

    let Some(delay_ms) = app.next_sparse_wake_ms() else {
        if SPARSE_TIMER_DEADLINE.get().is_some() {
            // SAFETY: The sparse timer belongs to this live window.
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_SPARSE) };
            SPARSE_TIMER_DEADLINE.set(None);
        }
        return;
    };
    let interval_ms = clamp_timer_interval_ms(delay_ms);
    let candidate = now + Duration::from_millis(u64::from(interval_ms));
    let current = SPARSE_TIMER_DEADLINE.get();
    if should_reschedule_sparse(current, candidate) {
        // SAFETY: hwnd is live and this timer id is owned by the window.
        let timer = unsafe { SetTimer(Some(hwnd), TIMER_SPARSE, interval_ms, None) };
        SPARSE_TIMER_DEADLINE.set((timer != 0).then_some(candidate));
    }
}

pub(super) fn schedule_settings_persist(hwnd: HWND) {
    // SAFETY: Reusing this timer id resets the debounce window on each drag.
    let _ = unsafe { SetTimer(Some(hwnd), TIMER_SETTINGS, SETTINGS_DEBOUNCE_MS, None) };
}

pub(super) fn schedule_tiles_persist(hwnd: HWND) {
    // SAFETY: Reusing this timer id keeps the latest tile mutation in the debounce window.
    let _ = unsafe { SetTimer(Some(hwnd), TIMER_TILES, TILES_DEBOUNCE_MS, None) };
}

pub(super) fn schedule_pending_persist(hwnd: HWND, app: &App) {
    if app.settings_pending {
        schedule_settings_persist(hwnd);
    }
    if app.tiles_pending {
        schedule_tiles_persist(hwnd);
    }
}

pub(super) fn consume_settings_open_request(hwnd: HWND, app: &mut App) {
    if !app.settings_open_requested {
        return;
    }
    app.settings_open_requested = false;
    if let Err(error) =
        crate::ui::settings_window::open_or_activate(hwnd, app.settings.clone(), app.store.clone())
    {
        app.status_text = format!("无法打开设置窗口：{error}");
        app.status_is_error = true;
    }
}

pub(super) fn consume_start_hide_request(hwnd: HWND, app: &mut App) {
    if app.start_hide_requested {
        app.start_hide_requested = false;
        if app.run_mode == bicktop_core::RunMode::Start && !app.import_mode {
            hide_start_popup(hwnd, app);
        }
    }
}

pub(super) fn consume_windows_search_request(hwnd: HWND, app: &mut App) {
    if !app.windows_search_pending {
        return;
    }
    if app.run_mode == bicktop_core::RunMode::Start {
        if crate::start_mode::is_visible() {
            if !crate::start_mode::is_exit_pending() {
                hide_start_popup(hwnd, app);
            }
            if start_exit_is_settled(app) && !crate::start_mode::is_visible() {
                app.windows_search_pending = false;
                crate::start_mode::launch_windows_start_search();
            }
        } else {
            app.windows_search_pending = false;
            crate::start_mode::launch_windows_start_search();
        }
    } else {
        app.windows_search_pending = false;
        crate::start_mode::launch_windows_start_search();
    }
}

pub(super) fn handle_copy_data(hwnd: HWND, app: &mut App, lparam: LPARAM) -> LRESULT {
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    if lparam.0 == 0 {
        return LRESULT(0);
    }
    // SAFETY: WM_COPYDATA guarantees lparam points to a valid COPYDATASTRUCT for the call.
    let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
    if cds.dwData != crate::singleton::COPYDATA_ADD_TILE || cds.lpData.is_null() || cds.cbData == 0
    {
        return LRESULT(0);
    }
    // SAFETY: `lpData` stays valid for `cbData` bytes during synchronous WM_COPYDATA.
    let bytes = unsafe { std::slice::from_raw_parts(cds.lpData.cast::<u8>(), cds.cbData as usize) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return LRESULT(0);
    };
    let path = std::path::PathBuf::from(text);
    let _ = app.import_dropped_paths(vec![path]);
    app.status_text = "已添加磁贴".to_owned();
    app.status_is_error = false;
    schedule_pending_persist(hwnd, app);
    sync_animation_timers(hwnd, app);
    invalidate(hwnd);
    LRESULT(1)
}

pub(super) fn invalidate(hwnd: HWND) {
    // A no-redirection DirectComposition window has no reliable traditional
    // paint surface. Coalesce an explicit render request for that path; normal
    // windows keep the cheaper WM_PAINT route and avoid double frames.
    let no_redirection =
        unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0;
    if no_redirection {
        if !REDRAW_PENDING.swap(true, std::sync::atomic::Ordering::AcqRel)
            && unsafe { PostMessageW(Some(hwnd), WM_APP_REDRAW, WPARAM(0), LPARAM(0)) }.is_err()
        {
            REDRAW_PENDING.store(false, std::sync::atomic::Ordering::Release);
            // SAFETY: The live window still has a conventional fallback path.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        return;
    }
    // SAFETY: Invalidating a live window schedules WM_PAINT. The background is
    // painted by our double-buffered renderer, so erase is false.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub(super) fn message_client_xy(app: &App, lparam: LPARAM) -> (i32, i32) {
    let (mut x, mut y) = unpack_xy(lparam);
    if app.run_mode == bicktop_core::RunMode::Start {
        x -= app.start_frame_margins_px.0;
        y -= app.start_frame_margins_px.1;
    }
    (x, y)
}

pub(super) fn window_client_point_to_frame(app: &App, point: &mut POINT) {
    if app.run_mode == bicktop_core::RunMode::Start {
        point.x -= app.start_frame_margins_px.0;
        point.y -= app.start_frame_margins_px.1;
    }
}

pub(super) fn unpack_xy(lparam: LPARAM) -> (i32, i32) {
    let packed = lparam.0 as usize;
    let x = (packed & 0xffff) as u16 as i16 as i32;
    let y = ((packed >> 16) & 0xffff) as u16 as i16 as i32;
    (x, y)
}
