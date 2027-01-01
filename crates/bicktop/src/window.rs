use std::cell::Cell;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bicktop_core::{Settings, SettingsStore, SpatialDirection, TileSize};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_1, VK_2, VK_3, VK_A, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_F2, VK_F5, VK_HOME, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, HTCLIENT, HTRIGHT, HTTOP,
    HTTOPRIGHT, KillTimer, MA_NOACTIVATE, MINMAXINFO, MSG, PostMessageW, PostQuitMessage,
    RegisterClassExW, SW_HIDE, SW_SHOW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_COPYDATA, WM_CREATE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ERASEBKGND,
    WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_HOTKEY, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP,
    WS_VISIBLE,
};
use windows::core::{Error, PCWSTR, w};

use crate::app::{
    APP_TITLE, AnimationKind, App, SETTINGS_DEBOUNCE_MS, WINDOW_CLASS, app_pointer, class_cursors,
    install_app_pointer, settings_path,
};
use crate::drop_target::{RegisteredDropTarget, WM_APP_DROPPED_PATHS, take_dropped_paths};
use crate::folders::WM_APP_FOLDERS;
use crate::gfx::OleGuard;
use crate::gfx::icons::WM_APP_ICONS;
use crate::presenter::{PresentError, Presenter};
use crate::render;

pub const WM_APP_TOGGLE_MODE: u32 = WM_APP + 1;
pub const WM_APP_SETTINGS_CHANGED: u32 = WM_APP + 5;
pub const WM_APP_SYNC_START_PINS: u32 = WM_APP + 6;
pub const WM_APP_START_TOGGLE: u32 = WM_APP + 8;
pub const WM_APP_IMPORT_START_PINS: u32 = WM_APP + 7;
pub const WM_APP_REDRAW: u32 = WM_APP + 9;
pub const WM_APP_TRAY: u32 = WM_APP + 10;
pub const WM_APP_SYNC_USER_START_MENU: u32 = WM_APP + 11;
pub const WM_APP_OPEN_ONBOARDING: u32 = WM_APP + 12;
pub const WM_APP_OPEN_SEARCH: u32 = WM_APP + 13;
pub const WM_APP_SEARCH_INDEX_READY: u32 = WM_APP + 14;
pub const WM_APP_CHECK_UPDATES: u32 = WM_APP + 40;
pub const WM_APP_UPDATE_CHECK_DONE: u32 = WM_APP + 41;
pub const WM_APP_OPEN_CHANGELOG: u32 = WM_APP + 42;
pub const WM_APP_START_TREE_READY: u32 = crate::start_app_tree::WM_APP_START_TREE_READY;
pub const WM_APP_COMPOSITOR_DONE: u32 = crate::presenter::compositor_motion::WM_APP_COMPOSITOR_DONE;
const TIMER_MAINTAIN_DESKTOP: usize = 1;
const TIMER_ANIMATION: usize = 2;
const TIMER_SETTINGS: usize = 3;
const TIMER_TILES: usize = 4;
const TIMER_SPARSE: usize = 5;
const TIMER_SETTINGS_WATCH: usize = 6;
const TIMER_COMPOSITOR_GUARD: usize = 8;
const TIMER_LIQUID_LIVE: usize = 9;
const TIMER_AUTO_UPDATE: usize = 10;
const WM_POWERBROADCAST_MSG: u32 = 0x0218;
const MIN_TIMER_INTERVAL_MS: u32 = 1;
const MAX_TIMER_INTERVAL_MS: u32 = 60_000;
const SPARSE_RESCHEDULE_SLACK: Duration = Duration::from_millis(2);
const TILES_DEBOUNCE_MS: u32 = 300;
const MIN_WINDOW_WIDTH: i32 = 860;
const MIN_WINDOW_HEIGHT: i32 = 560;

#[derive(Clone, Copy)]
struct CursorSet {
    arrow: windows::Win32::UI::WindowsAndMessaging::HCURSOR,
    hand: windows::Win32::UI::WindowsAndMessaging::HCURSOR,
    sizeall: windows::Win32::UI::WindowsAndMessaging::HCURSOR,
}

thread_local! {
    static CURSORS: Cell<Option<CursorSet>> = const { Cell::new(None) };
    static SPARSE_TIMER_DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

mod bootstrap;
pub use bootstrap::run;
pub(crate) use pacing::adaptation_summary_text;

mod geometry;
use geometry::*;

// SAFETY: Windows invokes this callback with handles/messages for the registered class.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_msg = tray::taskbar_created_message();
    if taskbar_msg != 0 && message == taskbar_msg {
        tray::reinstall_tray(hwnd);
        return LRESULT(0);
    }
    if message == WM_APP {
        // SAFETY: The pointer is installed for this live HWND on the UI thread.
        let Some(app) = (unsafe { app_pointer(hwnd) }) else {
            return LRESULT(0);
        };
        // SAFETY: app_pointer comes from live HWND user data for this UI thread.
        let app = unsafe { &mut *app };
        let requested = match wparam.0 {
            2 => Some(bicktop_core::RunMode::Desktop),
            3 => Some(bicktop_core::RunMode::Start),
            _ => None,
        };
        if let Some(mode) = requested {
            let _ = switch_run_mode(hwnd, app, mode);
        } else if wparam.0 == 4 && app.run_mode == bicktop_core::RunMode::Start {
            toggle_start_popup(hwnd, app);
        }
        invalidate(hwnd);
        return LRESULT(0);
    }
    if message == WM_CREATE {
        SPARSE_TIMER_DEADLINE.set(None);
        // SAFETY: WM_CREATE carries a pointer to CREATESTRUCTW whose
        // lpCreateParams is the boxed App passed to CreateWindowExW.
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        let app = create.lpCreateParams as *mut App;
        if !app.is_null() {
            // SAFETY: `app` comes from the live Box in `run`.
            unsafe {
                install_app_pointer(hwnd, app);
                (*app).attach_hwnd(hwnd);
            }
        }
        return LRESULT(0);
    }

    // SAFETY: The pointer is installed on WM_CREATE and cleared on
    // WM_NCDESTROY; it remains valid for every intervening message.
    let Some(app_ptr) = (unsafe { app_pointer(hwnd) }) else {
        // SAFETY: Forwarding an unhandled message to the default procedure is valid.
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    };
    // SAFETY: The pointer stays valid until WM_NCDESTROY clears it, and this UI
    // thread handles messages serially.
    let app = unsafe { &mut *app_ptr };
    consume_settings_open_request(hwnd, app);

    if let Some(result) = aux_dialogs::try_handle(hwnd, app, message, wparam) {
        return result;
    }
    match message {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint_window(hwnd, app);
            LRESULT(0)
        }
        WM_SIZE => {
            app.refresh_metrics();
            sync_start_shadow(hwnd, app);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_EXITSIZEMOVE => {
            if app.run_mode == bicktop_core::RunMode::Start && !app.settings.start_fullscreen {
                persist_start_popup_size(hwnd, app);
            }
            let _ = app.refresh_background(false);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if !app.bottom_mode && lparam.0 != 0 {
                // SAFETY: WM_DPICHANGED supplies a valid RECT pointer in LPARAM.
                let suggested = unsafe { &*(lparam.0 as *const RECT) };
                // SAFETY: The suggested rectangle was just validated and the HWND is live.
                let _ = unsafe {
                    SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
            }
            if app.bottom_mode {
                maintain_embedded_mode(hwnd, app);
            }
            app.refresh_metrics();
            tray::refresh_tray_icon(hwnd);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            if app.bottom_mode {
                maintain_embedded_mode(hwnd, app);
            }
            app.refresh_metrics();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            app.refresh_animation_preference();
            let _ = app.refresh_background(true);
            if app.bottom_mode {
                maintain_embedded_mode(hwnd, app);
            }
            app.refresh_metrics();
            tray::refresh_tray_icon(hwnd);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if !app.bottom_mode && lparam.0 != 0 {
                // SAFETY: WM_GETMINMAXINFO supplies a valid MINMAXINFO output pointer.
                let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                // SAFETY: The HWND is live on this UI thread.
                let dpi = unsafe { GetDpiForWindow(hwnd) };
                let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
                let (minimum_width, minimum_height) =
                    if app.run_mode == bicktop_core::RunMode::Start {
                        (640.0, 480.0)
                    } else {
                        (MIN_WINDOW_WIDTH as f32, MIN_WINDOW_HEIGHT as f32)
                    };
                info.ptMinTrackSize.x = (minimum_width * scale).round() as i32;
                info.ptMinTrackSize.y = (minimum_height * scale).round() as i32;
                return LRESULT(0);
            }
            // SAFETY: Forwarding an unhandled message to the default procedure is valid.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_MOUSEACTIVATE => {
            if app.bottom_mode {
                LRESULT(MA_NOACTIVATE as isize)
            } else {
                // SAFETY: Windowed mode defers activation policy to the default procedure.
                unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
            }
        }
        WM_TIMER if wparam.0 == TIMER_MAINTAIN_DESKTOP => {
            if app.needs_continuous_frames() || app.compositor_motion_active() {
                return LRESULT(0);
            }
            if app.bottom_mode {
                maintain_embedded_mode(hwnd, app);
            }
            if app.run_mode == bicktop_core::RunMode::Desktop {
                let _ = app.refresh_background(true);
            }
            let _ = app.reload_settings_if_changed();
            taskbar_host::sync_taskbar_host(hwnd, &app.settings);
            if app.run_mode == bicktop_core::RunMode::Start {
                crate::start_mode::maintain(hwnd, &app.settings);
            }
            finish_start_exit_if_ready(hwnd, app);
            sync_animation_timers(hwnd, app);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == taskbar_host::TIMER_TASKBAR_HOST => {
            if !app.needs_continuous_frames() && !app.compositor_motion_active() {
                taskbar_host::sync_taskbar_host(hwnd, &app.settings);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_COMPOSITOR_GUARD => {
            on_compositor_motion_completed(hwnd, app, None);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_AUTO_UPDATE => {
            // SAFETY: One-shot timer created on this live window.
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_AUTO_UPDATE) };
            if app.settings.auto_check_updates {
                crate::updater::start_check_async(hwnd, false);
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST_MSG => {
            sync_animation_timers(hwnd, app);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_LIQUID_LIVE => {
            if !is_live_liquid_glass_active(app) || app.needs_continuous_frames() {
                set_liquid_live_timer(hwnd, false, 0);
                return LRESULT(0);
            }
            let poll_ms = u64::from(
                current_adaptation(hwnd, app.settings.animation_refresh_mode).liquid_live_poll_ms,
            );
            if app
                .window_presenter
                .as_ref()
                .is_some_and(|p| p.poll_live_liquid_desktop_changed(poll_ms))
            {
                render_current_frame(hwnd, app);
            }
            LRESULT(0)
        }
        WM_APP_COMPOSITOR_DONE => {
            on_compositor_motion_completed(hwnd, app, Some(wparam.0));
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ANIMATION => {
            let _ = app.advance_animation_at(Instant::now());
            consume_start_hide_request(hwnd, app);
            finish_start_exit_if_ready(hwnd, app);
            if !app.bottom_mode
                && app.run_mode == bicktop_core::RunMode::Start
                && !crate::start_mode::is_visible()
            {
                sync_animation_timers(hwnd, app);
                return LRESULT(0);
            }
            REDRAW_PENDING.store(false, std::sync::atomic::Ordering::Release);
            render_animation_frame(hwnd, app);
            LRESULT(0)
        }
        WM_APP_REDRAW
        | WM_APP_START_TOGGLE
        | WM_APP_OPEN_SEARCH
        | WM_APP_SEARCH_INDEX_READY
        | WM_APP_START_TREE_READY
        | WM_APP_TOGGLE_MODE
        | WM_APP_SETTINGS_CHANGED
        | WM_APP_SYNC_START_PINS
        | WM_APP_IMPORT_START_PINS
        | WM_APP_SYNC_USER_START_MENU
        | WM_APP_ICONS
        | WM_APP_FOLDERS
        | WM_APP_DROPPED_PATHS => {
            app_messages::dispatch_app_message(hwnd, app, message).unwrap_or(LRESULT(0))
        }
        WM_TIMER if wparam.0 == TIMER_SPARSE => {
            SPARSE_TIMER_DEADLINE.set(None);
            let _ = app.advance_animation_at(Instant::now());
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_SETTINGS_WATCH => {
            if app.needs_continuous_frames() || app.compositor_motion_active() {
                return LRESULT(0);
            }
            if app.reload_settings_if_changed() {
                finalize_hosted_settings_change(hwnd, app);
                sync_animation_timers(hwnd, app);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_SETTINGS => {
            app.persist_settings();
            // SAFETY: The timer was created on this live window.
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_SETTINGS) };
            LRESULT(0)
        }
        WM_HOTKEY => {
            if app.run_mode == bicktop_core::RunMode::Start {
                app.import_mode = false;
                toggle_start_popup(hwnd, app);
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            tray::handle_tray_message(hwnd, app, lparam);
            LRESULT(0)
        }
        WM_NCHITTEST
            if app.run_mode == bicktop_core::RunMode::Start && !app.settings.start_fullscreen =>
        {
            start_popup_hit_test(hwnd, app.start_window_insets, lparam)
        }
        WM_TIMER if wparam.0 == TIMER_TILES => {
            app.persist_tiles();
            // SAFETY: The timer was created on this live window.
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_TILES) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            ensure_track_mouse_leave(hwnd);
            let (x, y) = unpack_panel_xy(app, lparam);
            if app.on_pointer_move(x, y) {
                sync_animation_timers(hwnd, app);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        0x02A3 => {
            clear_track_mouse_leave();
            if app.clear_pointer_hover() {
                sync_animation_timers(hwnd, app);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = unpack_panel_xy(app, lparam);
            if app.run_mode == bicktop_core::RunMode::Start
                && (x < 0 || y < 0 || x >= app.width || y >= app.height)
            {
                if !app.import_mode {
                    hide_start_popup(hwnd, app);
                }
                return LRESULT(0);
            }
            app.pointer_x = x;
            app.pointer_y = y;
            app.keyboard_focus_visible = false;
            if app.context_menu.is_some() {
                app.context_menu_pointer_consumed = true;
                let _ = app.on_context_menu_lbutton_down(x, y);
                invalidate(hwnd);
                return LRESULT(0);
            }
            if app.context_menu_pointer_consumed {
                app.context_menu_pointer_consumed = false;
            }
            let toggle = modifier_down(VK_CONTROL);
            let range = modifier_down(VK_SHIFT);
            if app.on_lbutton_down(x, y, toggle, range) {
                sync_animation_timers(hwnd, app);
                schedule_pending_persist(hwnd, app);
                update_diagnostic_title(hwnd, app);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if app.context_menu_pointer_consumed {
                // Keep the guard until the next ordinary button-down so the
                // second press of an eager double-click cannot reach a tile.
                return LRESULT(0);
            }
            let (x, y) = unpack_panel_xy(app, lparam);
            app.pointer_x = x;
            app.pointer_y = y;
            let changed = app.on_lbutton_up(x, y);
            consume_settings_open_request(hwnd, app);
            consume_start_hide_request(hwnd, app);
            consume_windows_search_request(hwnd, app);
            if changed {
                sync_animation_timers(hwnd, app);
                update_diagnostic_title(hwnd, app);
            }
            schedule_pending_persist(hwnd, app);
            if changed {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let (x, y) = unpack_panel_xy(app, lparam);
            if app.on_mbutton_down(x, y, modifier_down(VK_CONTROL), modifier_down(VK_SHIFT)) {
                sync_animation_timers(hwnd, app);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            if app.context_menu.is_some() || app.context_menu_pointer_consumed {
                app.context_menu_pointer_consumed = false;
                invalidate(hwnd);
                return LRESULT(0);
            }
            let (x, y) = unpack_panel_xy(app, lparam);
            app.pointer_x = x;
            app.pointer_y = y;
            app.on_double_click(x, y, modifier_down(VK_CONTROL));
            consume_start_hide_request(hwnd, app);
            sync_animation_timers(hwnd, app);
            schedule_pending_persist(hwnd, app);
            update_diagnostic_title(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if app.context_menu.is_some() || app.is_tile_dragging() {
                return LRESULT(0);
            }
            let delta = ((wparam.0 >> 16) as u16 as i16) as i32;
            let (screen_x, screen_y) = unpack_xy(lparam);
            let mut point = POINT {
                x: screen_x,
                y: screen_y,
            };
            // SAFETY: `point` is a valid in/out POINT for the client conversion.
            if unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
                let px = point.x - app.start_window_insets.0;
                let py = point.y - app.start_window_insets.1;
                app.pointer_x = px;
                app.pointer_y = py;
                if app.on_wheel(px, py, delta) {
                    sync_animation_timers(hwnd, app);
                    if waitable_vsync_handle(app).is_none() {
                        invalidate(hwnd);
                    }
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lparam.0 & 0xffff) as u32 == HTCLIENT => {
            let (mut cx, mut cy) = (app.pointer_x, app.pointer_y);
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok()
                && unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool()
            {
                cx = pt.x - app.start_window_insets.0;
                cy = pt.y - app.start_window_insets.1;
            }
            if let Some(cursors) = CURSORS.get() {
                let over_sb = app
                    .canvas_scrollbar_geometry()
                    .is_some_and(|g| g.hit_test(cx as f32, cy as f32));
                let over_fsb = app.folder_list_scrollbar_at(cx, cy).is_some();
                let over_panel = app.nav_panel.is_open()
                    && app.panel_row_at_pointer(app.nav_panel, cx, cy).is_some();
                let over_line = app.view_mode == bicktop_core::ViewMode::List
                    && app.list_entry_at(cx, cy).is_some();
                let cursor = if app.context_menu.is_some() {
                    if app.context_menu_accepts_pointer(cx, cy) {
                        cursors.hand
                    } else {
                        cursors.arrow
                    }
                } else if app.is_tile_dragging()
                    || app.is_group_dragging()
                    || app.is_group_drag_handle_at(cx, cy)
                {
                    cursors.sizeall
                } else if over_panel || over_fsb || over_sb || over_line {
                    cursors.hand
                } else if app.nav_consumes_pointer(cx, cy) {
                    cursors.arrow
                } else if app.tile_at(cx, cy).is_some() || app.group_header_at(cx, cy).is_some() {
                    cursors.hand
                } else {
                    cursors.arrow
                };
                unsafe { SetCursor(Some(cursor)) };
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_RBUTTONUP => {
            let (client_x, client_y) = unpack_panel_xy(app, lparam);
            if app.run_mode == bicktop_core::RunMode::Start
                && (client_x < 0 || client_y < 0 || client_x >= app.width || client_y >= app.height)
            {
                if !app.import_mode {
                    hide_start_popup(hwnd, app);
                }
                return LRESULT(0);
            }
            app.pointer_x = client_x;
            app.pointer_y = client_y;
            if !app.handle_sys_search_rbutton_up(client_x, client_y) {
                app.show_context_menu(client_x, client_y);
            }
            schedule_pending_persist(hwnd, app);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_IME_SETCONTEXT => ime::on_ime_set_context(hwnd, message, wparam, lparam),
        WM_IME_STARTCOMPOSITION => {
            if app.rename_state.is_none() && app.nav_panel != crate::app::NavPanel::Search {
                app.open_start_search();
                consume_windows_search_request(hwnd, app);
                sync_animation_timers(hwnd, app);
                invalidate(hwnd);
            }
            let anchor = offset_anchor_rect(
                app.geometry().nav_search_input_row(),
                app.start_window_insets,
            );
            ime::sync_ime_anchor(hwnd, anchor);
            LRESULT(0)
        }
        WM_IME_COMPOSITION => {
            let flags = lparam.0 as u32;
            let anchor = offset_anchor_rect(
                app.geometry().nav_search_input_row(),
                app.start_window_insets,
            );
            ime::sync_ime_anchor(hwnd, anchor);
            if (flags & ime::FLAG_COMPSTR) != 0 {
                app.ime_composition =
                    ime::read_ime_string(hwnd, ime::KIND_COMPSTR).unwrap_or_default();
                if app.rename_state.is_none() && app.nav_panel != crate::app::NavPanel::Search {
                    app.open_start_search();
                    consume_windows_search_request(hwnd, app);
                }
            }
            if (flags & ime::FLAG_RESULTSTR) != 0 {
                let text = ime::read_ime_string(hwnd, ime::KIND_RESULTSTR).unwrap_or_default();
                app.ime_composition.clear();
                for unit in text.encode_utf16() {
                    if app.rename_state.is_some() {
                        let _ = app.rename_input_utf16(unit);
                    } else {
                        if app.nav_panel != crate::app::NavPanel::Search {
                            app.open_start_search();
                        }
                        let _ = app.search_input_utf16(unit);
                    }
                }
                app.keyboard_focus_visible = true;
            }
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_IME_ENDCOMPOSITION => {
            app.ime_composition.clear();
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_CHAR => {
            let unit = wparam.0 as u16;
            if app.rename_state.is_some() {
                if app.rename_input_utf16(unit) {
                    app.keyboard_focus_visible = true;
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            if app.nav_panel == crate::app::NavPanel::Search {
                if !(0x0000..=0x001f).contains(&unit) && unit != 0x007f {
                    let _ = app.search_input_utf16(unit);
                    app.keyboard_focus_visible = true;
                    update_diagnostic_title(hwnd, app);
                    sync_animation_timers(hwnd, app);
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            if (app.bottom_mode || app.run_mode == bicktop_core::RunMode::Start)
                && !(0x0000..=0x001f).contains(&unit)
                && unit != 0x007f
                && app.begin_search_with_utf16(unit)
            {
                consume_windows_search_request(hwnd, app);
                sync_animation_timers(hwnd, app);
                invalidate(hwnd);
                return LRESULT(0);
            }
            if !app.bottom_mode {
                let Some(character) = char::from_u32(wparam.0 as u32) else {
                    return LRESULT(0);
                };
                if character.is_control() {
                    return LRESULT(0);
                }
            }
            // SAFETY: Unhandled text messages are forwarded to the default procedure.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let key = wparam.0 as u16;
            if app.run_mode == bicktop_core::RunMode::Start
                && key == VK_ESCAPE.0
                && !app.import_mode
            {
                hide_start_popup(hwnd, app);
                return LRESULT(0);
            }
            if app.context_menu.is_some() {
                if app.handle_context_menu_key(key) {
                    app.keyboard_focus_visible = true;
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            if app.rename_state.is_some() {
                if handle_key(app, key) {
                    app.keyboard_focus_visible = true;
                    sync_animation_timers(hwnd, app);
                    schedule_pending_persist(hwnd, app);
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            if app.handle_list_popup_key(key) {
                app.keyboard_focus_visible = true;
                invalidate(hwnd);
                return LRESULT(0);
            }
            if app.nav_panel.is_open() {
                let changed = app.handle_nav_panel_key(key);
                app.keyboard_focus_visible = true;
                if changed {
                    sync_animation_timers(hwnd, app);
                    schedule_pending_persist(hwnd, app);
                }
                invalidate(hwnd);
                return LRESULT(0);
            }
            if key == VK_ESCAPE.0 && app.has_pointer_gesture() {
                if app.cancel_pointer_interaction() {
                    app.keyboard_focus_visible = true;
                    schedule_pending_persist(hwnd, app);
                    sync_animation_timers(hwnd, app);
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            if app.is_tile_dragging() {
                if key == VK_CONTROL.0 && app.refresh_active_tile_drag_target() {
                    sync_animation_timers(hwnd, app);
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            if !app.bottom_mode && handle_key(app, key) {
                consume_start_hide_request(hwnd, app);
                consume_windows_search_request(hwnd, app);
                app.keyboard_focus_visible = true;
                sync_animation_timers(hwnd, app);
                schedule_pending_persist(hwnd, app);
                invalidate(hwnd);
                return LRESULT(0);
            }
            // SAFETY: Embedded mode ignores keys, so default processing remains appropriate.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_KEYUP => {
            if wparam.0 as u16 == VK_CONTROL.0 && app.is_tile_dragging() {
                if app.refresh_active_tile_drag_target() {
                    sync_animation_timers(hwnd, app);
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_KILLFOCUS => {
            app.ime_composition.clear();
            if app.import_mode {
                if app.context_menu.is_some() {
                    app.close_context_menu();
                    invalidate(hwnd);
                }
                return LRESULT(0);
            }
            if app.run_mode == bicktop_core::RunMode::Start
                && crate::start_mode::is_visible()
                && !crate::start_mode::is_exit_pending()
                && !crate::start_mode::take_failed_foreground_grace()
                && !crate::ui::settings_window::foreground_belongs_to_settings(hwnd)
            {
                crate::start_mode::mark_blur_hide_if_on_start();
                hide_start_popup(hwnd, app);
            }
            let had_transient_input = app.context_menu.is_some()
                || app.context_menu_pointer_consumed
                || app.nav_panel.is_open()
                || app.hovered_rail_item.is_some()
                || app.keyboard_focus_visible;
            let had_pointer_gesture = app.has_pointer_gesture();
            app.clear_transient_input();
            let cleared_hover = app.clear_pointer_hover();
            let cancelled_gesture = app.cancel_pointer_interaction();
            if cancelled_gesture {
                sync_animation_timers(hwnd, app);
                schedule_pending_persist(hwnd, app);
            }
            if had_transient_input || cleared_hover || had_pointer_gesture || cancelled_gesture {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if lparam.0 == hwnd.0 as isize {
                return LRESULT(0);
            }
            if app.on_capture_changed() {
                sync_animation_timers(hwnd, app);
                schedule_pending_persist(hwnd, app);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_COPYDATA => handle_copy_data(hwnd, app, lparam),
        WM_CLOSE => {
            app.persist_pending();
            // SAFETY: The close request targets this live window on its own UI thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            destroy_application(hwnd, app);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            // SAFETY: Clear the slot before the Box in `run` is dropped.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            // SAFETY: Forwarding the destruction notification to the default procedure is valid.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        _ => {
            // SAFETY: Unhandled messages may always be forwarded by a window procedure.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
    }
}

mod app_messages;
mod aux_dialogs;
mod frame_stats;
mod ime;
mod input;
use input::*;

mod pacing;
use pacing::*;
mod render_loop;
use render_loop::*;
mod runtime;
use runtime::*;
mod shadow;
mod start_popup;
use start_popup::*;
pub(crate) mod taskbar_host;
mod taskbar_icon;
mod tray;

#[cfg(test)]
mod tests;
