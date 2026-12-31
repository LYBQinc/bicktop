use super::*;

pub(super) static REDRAW_PENDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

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
        let _ = KillTimer(Some(hwnd), TIMER_LIQUID_LIVE);
        let _ = KillTimer(Some(hwnd), TIMER_AUTO_UPDATE);
    }
    set_liquid_live_timer(hwnd, false, 0);
    app.timer_animation_running = false;
    set_high_res_timer(false);
    SPARSE_TIMER_DEADLINE.set(None);
    if let Some(mut target) = app.drop_target.take() {
        target.revoke();
    }
    app.desktop.release();
    app.window_presenter = None;
    app.persist_pending();
    // SAFETY: Posts WM_QUIT to this GUI thread's queue.
    unsafe {
        PostQuitMessage(0);
    }
}

pub(super) fn toggle_window_mode(hwnd: HWND, app: &mut App) {
    if app.bottom_mode {
        app.desktop.detach(hwnd);
        app.window_presenter = None;
        app.bottom_mode = false;
        app.status_is_error = false;
        app.clear_regular_status();
        apply_windowed_window(hwnd);
    } else {
        // Drop the HWND-bound swap chain before reparenting into Explorer.
        app.window_presenter = None;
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

pub(super) fn finalize_hosted_settings_change(hwnd: HWND, app: &mut App) {
    if let Err(error) =
        crate::startup_registry::sync_launch_on_startup(app.settings.launch_on_startup)
    {
        app.status_text = error;
        app.status_is_error = true;
    }
    if let Err(error) =
        crate::context_menu_registry::sync_context_menu(app.settings.context_menu_scope)
    {
        app.status_text = error;
        app.status_is_error = true;
    }
    tray::sync_tray_visibility(hwnd, !app.settings.hide_tray_icon);
    taskbar_host::sync_taskbar_host(hwnd, &app.settings);
    if app.launch_mode_override.is_none() && app.run_mode != app.settings.run_mode {
        let _ = switch_run_mode(hwnd, app, app.settings.run_mode);
    } else if app.run_mode == bicktop_core::RunMode::Start {
        let _ = app.refresh_background(true);
        crate::start_mode::maintain(hwnd, &app.settings);
        sync_start_shadow(hwnd, app);
    } else {
        let _ = app.refresh_background(true);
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
    app.window_presenter = None;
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
            apply_start_window(hwnd, &app.settings, false)
                .map(|insets| {
                    app.start_window_insets = insets;
                })
                .and_then(|()| crate::start_mode::activate(hwnd, &app.settings))
        }
    };
    if let Err(error) = result {
        app.run_mode = previous;
        app.window_presenter = None;
        app.bottom_mode = false;
        let _ = match previous {
            bicktop_core::RunMode::Desktop => app.desktop.attach(hwnd).map(|()| {
                app.bottom_mode = true;
            }),
            bicktop_core::RunMode::Start => apply_start_window(hwnd, &app.settings, false)
                .map(|insets| {
                    app.start_window_insets = insets;
                })
                .and_then(|()| crate::start_mode::activate(hwnd, &app.settings)),
        };
        app.status_text = format!("切换运行模式失败，已回滚到 {}：{error}", previous.label());
        app.status_is_error = true;
        app.refresh_metrics();
        return Err(error);
    }
    app.run_mode = requested;
    app.wallpaper = crate::app::WallpaperCache::default();
    app.refresh_metrics();
    let _ = app.refresh_background(true);
    app.status_is_error = false;
    app.status_text.clear();
    update_diagnostic_title(hwnd, app);
    invalidate(hwnd);
    Ok(())
}
pub(super) fn maintain_embedded_mode(hwnd: HWND, app: &mut App) {
    if app.desktop.maintain(hwnd).is_err() {
        app.desktop.detach(hwnd);
        app.window_presenter = None;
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

    render_current_frame(hwnd, app);

    // SAFETY: Matches BeginPaint above.
    unsafe {
        let _ = EndPaint(hwnd, &paint_struct);
    }
}

pub(super) fn ensure_window_presenter(
    hwnd: HWND,
    app: &mut App,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let strategy_mismatch = app
        .window_presenter
        .as_ref()
        .is_none_or(|presenter| app.uses_system_material() && !presenter.supports_live_backdrop());
    let mut needs_recreate = strategy_mismatch;
    if !needs_recreate
        && let Some(presenter) = app.window_presenter.as_mut()
        && !presenter.matches_dimensions(width, height)
        && presenter.resize(width, height).is_err()
    {
        needs_recreate = true;
    }
    if needs_recreate {
        app.window_presenter = None;
        let material = system_material_parameters(app);
        let presenter = if app.run_mode == bicktop_core::RunMode::Start {
            Presenter::create_transparent(hwnd, width, height, material.as_ref())
        } else {
            Presenter::create(hwnd, width, height)
        }
        .map_err(|error| format!("创建窗口呈现器失败：{error}"))?;
        app.window_presenter = Some(presenter);
    }
    if let Some(presenter) = app.window_presenter.as_ref() {
        let (il, it, _, _) = app.start_window_insets;
        presenter.set_base_offset(il as f32, it as f32);
        let material = system_material_parameters(app);
        presenter.set_backdrop_mode(material.as_ref());
        presenter.set_composition_shadow(composition_shadow_config(app));
    }
    Ok(())
}

pub(super) fn present_window_frame(
    hwnd: HWND,
    app: &mut App,
    frame: &render::Frame,
) -> Result<(), String> {
    ensure_window_presenter(hwnd, app, frame.width(), frame.height())?;

    let material = system_material_parameters(app);
    if let (Some(presenter), Some(mat)) = (app.window_presenter.as_ref(), material.as_ref()) {
        presenter.set_backdrop_material(mat);
    }

    let first = app
        .window_presenter
        .as_ref()
        .expect("window presenter was created above")
        .present(frame);
    match first {
        Ok(()) => Ok(()),
        Err(PresentError::Other(error)) => {
            app.window_presenter = None;
            Err(format!("窗口呈现失败：{error}"))
        }
        Err(PresentError::DeviceLost) => {
            app.window_presenter = None;
            let presenter = if app.run_mode == bicktop_core::RunMode::Start {
                Presenter::create_transparent(
                    hwnd,
                    frame.width(),
                    frame.height(),
                    material.as_ref(),
                )
            } else {
                Presenter::create(hwnd, frame.width(), frame.height())
            }
            .map_err(|error| format!("图形设备丢失，重新创建窗口呈现器失败：{error}"))?;
            app.window_presenter = Some(presenter);
            match app
                .window_presenter
                .as_ref()
                .expect("retry window presenter was created above")
                .present(frame)
            {
                Ok(()) => Ok(()),
                Err(PresentError::DeviceLost) => {
                    app.window_presenter = None;
                    Err("图形设备丢失，窗口呈现重试仍失败".to_owned())
                }
                Err(PresentError::Other(error)) => {
                    app.window_presenter = None;
                    Err(format!("图形设备恢复后的窗口呈现失败：{error}"))
                }
            }
        }
    }
}

pub(super) fn system_material_parameters(app: &App) -> Option<crate::presenter::BackdropMaterial> {
    let scale = app.scale.max(0.75);
    app.uses_system_material()
        .then(|| match app.settings.background_effect {
            bicktop_core::BackgroundEffect::Liquid => {
                let mut compiled_filters = app.settings.glass_filters.compile(scale);
                if app.settings.start_fullscreen {
                    compiled_filters.corner_mask = bicktop_core::WindowCornerMask::Sharp;
                    compiled_filters.corner_radius_px = 0.0;
                }
                let corner_radius_px = compiled_filters.corner_radius_px;
                let tile_glass_alpha = app.tile_glass_alpha();
                let (tile_lenses, drag_glass) = if app.settings.tile_liquid_glass
                    && app.view_mode == bicktop_core::ViewMode::Tiles
                    && tile_glass_alpha > 0.005
                {
                    let grid = app.geometry().grid;
                    let radius_px = app.settings.tile_corner_radius_dip.max(0.0) * scale;
                    let lenses = crate::render::live_tile_lens_rects(app);
                    let drag_glass = app.active_tile_drag.as_ref().map(|drag| {
                        let origin = drag.floating_viewport_origin_dip();
                        let tension_mode = if !app.settings.tile_glass_tension {
                            0.0
                        } else if drag.ctrl_merge {
                            2.0
                        } else {
                            1.0
                        };
                        let merge_active =
                            if drag.target.as_ref().is_some_and(|t| t.merge_into_folder) {
                                1.0
                            } else {
                                0.0
                            };
                        crate::presenter::DragGlassLens {
                            x: grid.grid_left + origin.0 * grid.scale,
                            y: grid.grid_top + origin.1 * grid.scale,
                            w: drag.size_dip.0 * grid.scale,
                            h: drag.size_dip.1 * grid.scale,
                            radius_px,
                            tension_mode,
                            smooth_k_px: 30.0 * scale,
                            merge_active,
                        }
                    });
                    (lenses, drag_glass)
                } else {
                    (Vec::new(), None)
                };
                crate::presenter::BackdropMaterial {
                    is_liquid: true,
                    blur_sigma: compiled_filters.blur_sigma_px.max(0.0),
                    refraction: compiled_filters.refraction.max(0.0),
                    dispersion: compiled_filters.dispersion.max(0.0),
                    bevel_px: compiled_filters.bevel_px.max(4.0),
                    corner_radius_px,
                    glare_intensity: compiled_filters.glare_intensity.max(0.0),
                    tint_rgb: compiled_filters.tint_rgb,
                    tint_opacity: compiled_filters.tint_opacity.clamp(0.0, 1.0),
                    tile_bevel_px: app.settings.tile_glass_bevel_dip.max(4.0) * scale,
                    tile_refraction: app.settings.tile_glass_refraction.max(0.0),
                    tile_dispersion: app.settings.tile_glass_dispersion.max(0.0),
                    tile_blur_sigma: app.settings.tile_glass_blur_sigma.max(0.0) * scale,
                    tile_glare_intensity: app.settings.tile_glass_glare_intensity.max(0.0),
                    tile_tint_opacity: app.settings.tile_glass_tint_opacity.clamp(0.0, 1.0),
                    tile_glass_alpha,
                    tile_lenses,
                    drag_glass,
                    compiled_filters,
                }
            }
            _ => {
                let corner_radius_px = if app.settings.start_fullscreen {
                    0.0
                } else {
                    app.settings.panel_radius_dip.max(0.0) * scale
                };
                crate::presenter::BackdropMaterial {
                    is_liquid: false,
                    blur_sigma: app.settings.blur_sigma.max(0.0) * scale,
                    refraction: 0.0,
                    dispersion: 0.0,
                    bevel_px: 0.0,
                    corner_radius_px,
                    glare_intensity: 0.0,
                    tint_rgb: [0.0, 0.0, 0.0],
                    tint_opacity: 0.0,
                    tile_bevel_px: 0.0,
                    tile_refraction: 0.0,
                    tile_dispersion: 0.0,
                    tile_blur_sigma: 0.0,
                    tile_glare_intensity: 0.0,
                    tile_tint_opacity: 0.0,
                    tile_glass_alpha: 0.0,
                    tile_lenses: Vec::new(),
                    drag_glass: None,
                    compiled_filters: bicktop_core::CompiledGlassFilters::default(),
                }
            }
        })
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
            if !app.animation_active() && !crate::start_mode::is_visible() {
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
    // SAFETY: Caller passes the live application window on the UI thread.
    if let Some(app) = unsafe { app_pointer(hwnd) } {
        // SAFETY: Pointer comes from HWND user data for the live UI thread.
        unsafe { (*app).motion_surface_clean = false };
    }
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

pub(super) fn unpack_xy(lparam: LPARAM) -> (i32, i32) {
    let packed = lparam.0 as usize;
    let x = (packed & 0xffff) as u16 as i16 as i32;
    let y = ((packed >> 16) & 0xffff) as u16 as i16 as i32;
    (x, y)
}
