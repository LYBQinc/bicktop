//! Message dispatch and lifecycle cleanup for auxiliary dialogs
//! (onboarding wizard, tile color picker, tile icon adjust dialog).

use windows::Win32::Foundation::{HWND, LRESULT, WPARAM};

use crate::app::App;
use crate::ui::tile_color_dialog::{
    TileColorChoice, WM_APP_TILE_COLOR_CANCEL, WM_APP_TILE_COLOR_COMMIT, WM_APP_TILE_COLOR_PREVIEW,
    WM_APP_TILE_COLOR_SAVE_SLOT,
};
use crate::ui::tile_icon_dialog::{
    TileIconAdjust, WM_APP_TILE_ICON_CANCEL, WM_APP_TILE_ICON_COMMIT, WM_APP_TILE_ICON_PREVIEW,
};

use super::{
    WM_APP_CHECK_UPDATES, WM_APP_OPEN_CHANGELOG, WM_APP_OPEN_FILTER_AXIS, WM_APP_OPEN_ONBOARDING,
    WM_APP_UPDATE_CHECK_DONE, invalidate, schedule_pending_persist, sync_animation_timers,
};

pub(super) fn try_handle(
    hwnd: HWND,
    app: &mut App,
    message: u32,
    wparam: WPARAM,
) -> Option<LRESULT> {
    match message {
        WM_APP_OPEN_ONBOARDING => {
            if let Err(error) =
                crate::ui::onboarding::open(hwnd, app.settings.clone(), app.store.clone())
            {
                app.status_text = error;
                app.status_is_error = true;
                invalidate(hwnd);
            }
            Some(LRESULT(0))
        }
        WM_APP_CHECK_UPDATES => {
            crate::updater::start_check_async(hwnd, true);
            Some(LRESULT(0))
        }
        WM_APP_UPDATE_CHECK_DONE => {
            if let Some((manual, outcome)) = crate::updater::take_check_result()
                && (manual || matches!(outcome, crate::updater::UpdateCheckOutcome::Available(_)))
                && let Err(error) = crate::ui::update_dialog::open_update_check(
                    hwnd,
                    outcome,
                    app.settings.clone(),
                    app.store.clone(),
                )
            {
                app.status_text = error;
                app.status_is_error = true;
                invalidate(hwnd);
            }
            Some(LRESULT(0))
        }
        WM_APP_OPEN_CHANGELOG => {
            if let Err(error) = crate::ui::update_dialog::open_whats_new(
                hwnd,
                app.settings.clone(),
                app.store.clone(),
                true,
            ) {
                app.status_text = error;
                app.status_is_error = true;
                invalidate(hwnd);
            }
            Some(LRESULT(0))
        }
        WM_APP_OPEN_FILTER_AXIS => {
            if let Err(error) =
                crate::ui::filter_axis_dialog::open(hwnd, app.settings.clone(), app.store.clone())
            {
                app.status_text = error;
                app.status_is_error = true;
                invalidate(hwnd);
            }
            Some(LRESULT(0))
        }
        WM_APP_TILE_COLOR_PREVIEW => {
            let choice = TileColorChoice::unpack(wparam.0);
            app.apply_tile_color_session(Some(choice), false);
            invalidate(hwnd);
            Some(LRESULT(0))
        }
        WM_APP_TILE_COLOR_COMMIT => {
            let choice = TileColorChoice::unpack(wparam.0);
            app.apply_tile_color_session(Some(choice), true);
            schedule_pending_persist(hwnd, app);
            invalidate(hwnd);
            Some(LRESULT(0))
        }
        WM_APP_TILE_COLOR_CANCEL => {
            app.apply_tile_color_session(None, false);
            invalidate(hwnd);
            Some(LRESULT(0))
        }
        WM_APP_TILE_COLOR_SAVE_SLOT => {
            if let TileColorChoice::Custom(rgb) = TileColorChoice::unpack(wparam.0) {
                app.save_custom_tile_color_slot(rgb);
            }
            Some(LRESULT(0))
        }
        WM_APP_TILE_ICON_PREVIEW => {
            let adjust = TileIconAdjust::unpack(wparam.0);
            app.apply_tile_icon_session(Some(adjust), false);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            Some(LRESULT(0))
        }
        WM_APP_TILE_ICON_COMMIT => {
            let adjust = TileIconAdjust::unpack(wparam.0);
            app.apply_tile_icon_session(Some(adjust), true);
            schedule_pending_persist(hwnd, app);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            Some(LRESULT(0))
        }
        WM_APP_TILE_ICON_CANCEL => {
            app.apply_tile_icon_session(None, false);
            sync_animation_timers(hwnd, app);
            invalidate(hwnd);
            Some(LRESULT(0))
        }
        _ => None,
    }
}

pub(super) fn close_all() {
    crate::ui::filter_axis_dialog::close_all();
    crate::ui::import_dialog::close_all();
    crate::ui::onboarding::close_all();
    crate::ui::update_dialog::close_all();
    crate::ui::tile_color_dialog::close_all();
    crate::ui::tile_icon_dialog::close_all();
}
