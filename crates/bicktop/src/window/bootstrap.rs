use super::*;

pub fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _ole = OleGuard::new();
    let mode_override = cli_run_mode()?;
    let singleton = crate::singleton::acquire(mode_override)?;
    let _singleton = match singleton {
        crate::singleton::SingletonResult::Forwarded => return Ok(()),
        crate::singleton::SingletonResult::Primary(guard) => guard,
    };
    let store = SettingsStore::new(settings_path());
    let loaded = match store.load() {
        Ok(loaded) => loaded,
        Err(error) => bicktop_core::LoadOutcome {
            settings: Settings::default(),
            recovered: true,
            warning: Some(format!("读取设置失败，已使用默认值：{error}")),
            field_errors: Vec::new(),
        },
    };
    let effective_mode = mode_override.unwrap_or(loaded.settings.run_mode);
    let requested_windowed = std::env::args().any(|argument| argument == "--windowed");
    let requested_embedded = !requested_windowed && effective_mode != bicktop_core::RunMode::Start;

    // Per-monitor v2 awareness is opt-in; handle unavailable contexts by
    // falling back to the manifest / system default rather than failing startup.
    // SAFETY: DPI awareness has no pointer preconditions; failure is handled by fallback.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let (arrow, hand, sizeall) = class_cursors();
    CURSORS.set(Some(CursorSet {
        arrow,
        hand,
        sizeall,
    }));

    // SAFETY: Requesting the current process module requires no pointer input.
    let instance_module = unsafe { GetModuleHandleW(None) }?;
    let instance = HINSTANCE(instance_module.0);
    let icon_size = unsafe { GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CXICON) }
        .max(32) as u32;
    let icon_sm_size =
        unsafe { GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON) }.max(16)
            as u32;
    let app_icon = crate::logo::create_app_icon(icon_size).unwrap_or_default();
    let app_icon_sm = crate::logo::create_app_icon(icon_sm_size).unwrap_or_default();
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: app_icon,
        hCursor: arrow,
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: WINDOW_CLASS,
        hIconSm: app_icon_sm,
    };
    // SAFETY: The class descriptor points at static UTF-16 strings and the
    // callback has the required extern "system" ABI.
    let atom = unsafe { RegisterClassExW(&class) };
    if atom == 0 {
        return Err(Box::new(Error::from_thread()));
    }

    let mut initial = Box::new(App::new(
        HWND::default(),
        store,
        loaded,
        requested_embedded,
        mode_override,
    ));
    if let Err(error) =
        crate::startup_registry::sync_launch_on_startup(initial.settings.launch_on_startup)
    {
        initial.status_text = error;
        initial.status_is_error = true;
    }
    if let Err(error) =
        crate::context_menu_registry::sync_context_menu(initial.settings.context_menu_enabled)
    {
        initial.status_text = error;
        initial.status_is_error = true;
    }
    let app_pointer_raw = (&mut *initial) as *mut App;

    let (x, y, width, height) = initial_window_bounds(false);
    // Start hidden. Embedded mode is mounted into the desktop only after the
    // HWND, COM apartment, and D3D presentation path are ready, avoiding a
    // visible top-level flash.
    let starts_popup = initial.run_mode == bicktop_core::RunMode::Start;
    let style = if requested_embedded || starts_popup {
        WS_POPUP
    } else {
        WS_OVERLAPPEDWINDOW
    };
    let ex_style = if starts_popup {
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP
    } else if requested_embedded {
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
    } else {
        WINDOW_EX_STYLE(0)
    };

    // SAFETY: `initial` is boxed, stays at a stable address for the entire
    // message loop, and is passed to WM_CREATE through lpCreateParams.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            WINDOW_CLASS,
            w!("Bicktop"),
            style,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(instance),
            Some(app_pointer_raw.cast::<c_void>()),
        )
    }?;
    _singleton.attach_window(hwnd)?;
    tray::sync_tray_visibility(hwnd, !initial.settings.hide_tray_icon);
    taskbar_host::sync_taskbar_host(hwnd, &initial.settings);
    if !initial.settings.onboarding_completed && !cfg!(test) {
        let _ = crate::ui::onboarding::open(hwnd, initial.settings.clone(), initial.store.clone());
    }

    match RegisteredDropTarget::register(hwnd, Arc::clone(&initial.drop_region)) {
        Ok(target) => initial.drop_target = Some(target),
        Err(error) => {
            eprintln!("启用桌面文件拖入失败：{error}");
            initial.status_text =
                format!("{}  ·  无法启用桌面文件拖入：{error}", initial.status_text);
            initial.status_is_error = true;
        }
    }

    if starts_popup {
        // SAFETY: hwnd is live and starts hidden until the backup hotkey or Win hook summons it.
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        // Size the transparent popup (panel plus shadow/motion margins) before
        // the warm-up render so the cached Direct2D and Composition resources
        // match the geometry the first show will use.
        apply_start_window(hwnd, &mut initial, false)?;
        initial.refresh_metrics();
        let _ = initial.refresh_background(true);
        let _ = render::Frame::render(&initial);
        crate::start_mode::activate(hwnd, &initial.settings)?;
    } else if requested_embedded {
        if let Err(error) = initial.desktop.attach(hwnd) {
            eprintln!("嵌入桌面失败：{error}");
            initial.bottom_mode = false;
            initial.status_text = format!("无法嵌入桌面，已打开普通窗口：{error}");
            initial.status_is_error = true;
            apply_windowed_window(hwnd);
        }
    } else {
        apply_windowed_window(hwnd);
    }

    if !starts_popup {
        initial.begin_animation(AnimationKind::Startup, 280);
    }
    sync_animation_timers(hwnd, &mut initial);

    // SAFETY: hwnd is live for the whole message loop. UpdateWindow flushes
    // the first paint; the timer repairs host/z-order state and device loss.
    unsafe {
        let _ = UpdateWindow(hwnd);
        let _ = SetTimer(Some(hwnd), TIMER_MAINTAIN_DESKTOP, 4000, None);
        let _ = SetTimer(Some(hwnd), TIMER_SETTINGS_WATCH, 250, None);
    }
    // UpdateWindow performs the first paint, which is where the presenter (and
    // its frame-latency waitable) is created. Reconcile the animation clock
    // once more so waitable pacing takes over immediately instead of waiting
    // for the next timer tick.
    sync_animation_timers(hwnd, &mut initial);

    let mut message = MSG::default();
    update_diagnostic_title(hwnd, &initial);
    // Win32 message pump upgraded with DXGI frame-latency pacing. While a
    // continuous animation is running on a swap chain that exposes a frame
    // latency waitable, the UI thread blocks on that waitable (plus queued
    // input) instead of a WM_TIMER, so every frame is rendered and presented
    // in step with the display refresh. Without pacing this reduces to the
    // classic GetMessageW loop.
    const MAX_MESSAGES_PER_PUMP: usize = 64;
    const FRAME_WAIT_TIMEOUT_MS: u32 = 250;
    let mut waitable_timeout_logged = false;
    'message_loop: loop {
        // Drain a bounded batch of messages first so bursts of input/paint
        // traffic coalesce into at most one frame without starving pacing.
        let mut quit = false;
        for _ in 0..MAX_MESSAGES_PER_PUMP {
            // SAFETY: `message` is a valid out pointer owned by this thread.
            let available = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool();
            if !available {
                break;
            }
            if message.message == WM_QUIT {
                quit = true;
                break;
            }
            // SAFETY: `message` was populated by PeekMessageW.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if quit {
            break 'message_loop;
        }

        // Presenter replacement invalidates any latched pacing disable. This
        // lets a rebuilt/resized swap chain recover waitable pacing without
        // requiring a restart, while a failed waitable stays disabled until
        // the next presenter revision actually changes.
        let (disabled, seen) = recover_waitable_pacing_on_revision_change(
            initial.waitable_pacing_disabled,
            initial.presenter_revision_seen,
            initial.effective_presenter_revision(),
        );
        if initial.presenter_revision_seen != seen {
            waitable_timeout_logged = false;
        }
        initial.waitable_pacing_disabled = disabled;
        initial.presenter_revision_seen = seen;

        if !waitable_pacing_active(&initial) {
            waitable_timeout_logged = false;
            // A redraw may have been deferred while pacing was active and then
            // become unpaced (the animation ended or the waitable disappeared).
            // Flush it now so a no-redirection window never keeps a stale
            // surface; otherwise block for the next queued message.
            if REDRAW_PENDING.swap(false, std::sync::atomic::Ordering::AcqRel) {
                render_animation_frame(hwnd, &mut initial, false);
                if !REDRAW_PENDING.load(std::sync::atomic::Ordering::Acquire) {
                    continue;
                }
                // The helper deferred a retained composition animation or
                // failed to present. Wait for its completion/message instead of
                // spinning on the still-pending redraw.
            }
            // SAFETY: Standard blocking wait for this UI thread's messages.
            let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
            if result.0 <= 0 {
                break;
            }
            if message.message == WM_QUIT {
                break;
            }
            // SAFETY: `message` was populated by GetMessageW.
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            continue;
        }

        let Some(waitable) = current_frame_latency_waitable(&initial) else {
            // The waitable disappeared between checks; re-evaluate pacing.
            continue;
        };
        // Bound the wait so the UI loop remains responsive to maintenance
        // messages even when the swap chain's waitable is temporarily quiet.
        // A timeout is not a driver failure and must not disable pacing: the
        // object commonly stays quiet while the window is occluded/minimized
        // and resumes on its own when the compositor needs a new frame.
        // SAFETY: `waitable` is owned by the live presenter on this UI thread
        // and remains valid until we mutate the presenter between waits.
        let wait = unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&[waitable]),
                FRAME_WAIT_TIMEOUT_MS,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };
        if wait == WAIT_OBJECT_0 {
            // The waitable is auto-reset and only signals when the swap chain
            // can accept another frame, so render and Present(1, 0) right here.
            waitable_timeout_logged = false;
            let _ = render_waitable_frame(hwnd, &mut initial);
            continue;
        }
        if wait == WAIT_TIMEOUT {
            if !waitable_timeout_logged {
                crate::logging::event("animation.waitable.timeout", &[]);
                waitable_timeout_logged = true;
            }
            continue;
        }
        if wait == WAIT_FAILED {
            waitable_timeout_logged = false;
            crate::logging::event("animation.waitable.failed", &[]);
            initial.waitable_pacing_disabled = true;
            REDRAW_PENDING.store(true, std::sync::atomic::Ordering::Release);
            sync_animation_timers(hwnd, &mut initial);
            continue;
        }
        // WAIT_OBJECT_0 + 1 means queued input arrived; loop to dispatch it.
    }

    // Restore app state one last time while `initial` is still alive; the
    // window has already been destroyed by WM_CLOSE in normal shutdown.
    crate::start_mode::deactivate();
    drop(initial);
    let _ = APP_TITLE;
    Ok(())
}

fn cli_run_mode() -> Result<Option<bicktop_core::RunMode>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(index) = args.iter().position(|argument| argument == "--mode") else {
        return Ok(None);
    };
    let value = args
        .get(index + 1)
        .ok_or_else(|| "参数 --mode 缺少值".to_owned())?;
    bicktop_core::RunMode::parse(value)
        .map(Some)
        .ok_or_else(|| format!("未知运行模式：{value}（可用值：desktop-terminal、desktop、start）"))
}
