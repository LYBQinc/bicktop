//! Dispatches custom `WM_APP_*` messages for the main window procedure.

use super::*;

pub(super) fn dispatch_app_message(hwnd: HWND, app: &mut App, message: u32) -> Option<LRESULT> {
    match message {
        WM_APP_REDRAW => {
            REDRAW_PENDING.store(false, std::sync::atomic::Ordering::Release);
            if waitable_vsync_handle(app).is_none() || !app.needs_continuous_frames() {
                render_animation_frame(hwnd, app);
            }
        }
        WM_APP_START_TOGGLE => {
            if app.run_mode == bicktop_core::RunMode::Start {
                app.import_mode = false;
                toggle_start_popup(hwnd, app);
            }
        }
        WM_APP_OPEN_SEARCH => {
            if app.run_mode == bicktop_core::RunMode::Start
                && (!crate::start_mode::is_visible() || crate::start_mode::is_exit_pending())
            {
                app.import_mode = false;
                show_start_popup(hwnd, app);
            }
            app.open_start_search();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_SEARCH_INDEX_READY => {
            let _ = app.poll_search_index();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_START_TREE_READY => {
            if let Some(groups) = app.start_tree_service.take_ready() {
                app.start_app_tree = groups;
                app.start_tree_scroll_dip = 0.0;
                app.start_tree_scroll_target_dip = 0.0;
                app.sync_visible_icons();
                invalidate(hwnd);
            }
        }
        WM_APP_TOGGLE_MODE => {
            toggle_window_mode(hwnd, app);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_SETTINGS_CHANGED => {
            handle_hosted_settings_changed(hwnd, app);
        }
        WM_APP_SYNC_START_PINS => {
            let _ = app.sync_start_pins();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_IMPORT_START_PINS => {
            let _ = app.import_manual_start_pins();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_SYNC_USER_START_MENU => {
            let _ = app.sync_user_start_menu();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_ICONS => {
            let _ = app.poll_icon_results();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_FOLDERS => {
            let _ = app.poll_folder_results();
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
        }
        WM_APP_DROPPED_PATHS => {
            let paths = take_dropped_paths();
            if app.import_dropped_paths(paths) {
                sync_animation_timers(hwnd, app);
                schedule_pending_persist(hwnd, app);
            }
            invalidate(hwnd);
        }
        _ => return None,
    }
    Some(LRESULT(0))
}
