use std::cell::Cell;
use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::core::PCWSTR;

use crate::app::{AnimationKind, App};

use super::{MAX_TIMER_INTERVAL_MS, MIN_TIMER_INTERVAL_MS, SPARSE_RESCHEDULE_SLACK};

thread_local! {
    static HIGH_RES_TIMER_ACTIVE: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn set_high_res_timer(active: bool) {
    if HIGH_RES_TIMER_ACTIVE.get() == active {
        return;
    }
    // SAFETY: timeBeginPeriod/timeEndPeriod are paired strictly via HIGH_RES_TIMER_ACTIVE.
    unsafe {
        if active {
            let _ = windows::Win32::Media::timeBeginPeriod(1);
        } else {
            let _ = windows::Win32::Media::timeEndPeriod(1);
        }
    }
    HIGH_RES_TIMER_ACTIVE.set(active);
}

pub(super) fn e2e_observe_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("BICKTOP_E2E_OBSERVE").is_some())
}

pub(super) fn clamp_timer_interval_ms(delay_ms: u32) -> u32 {
    delay_ms.clamp(MIN_TIMER_INTERVAL_MS, MAX_TIMER_INTERVAL_MS)
}

pub(super) fn should_reschedule_sparse(current: Option<Instant>, candidate: Instant) -> bool {
    current.is_none_or(|current| {
        let difference = if current >= candidate {
            current.duration_since(candidate)
        } else {
            candidate.duration_since(current)
        };
        difference > SPARSE_RESCHEDULE_SLACK
    })
}

pub(super) fn waitable_pacing_allowed(
    disabled: bool,
    needs_continuous_frames: bool,
    has_waitable: bool,
) -> bool {
    !disabled && needs_continuous_frames && has_waitable
}

pub(super) fn waitable_pacing_eligible(
    animation_active: bool,
    compositor_motion_active: bool,
    needs_continuous_frames: bool,
) -> bool {
    animation_active && !compositor_motion_active && needs_continuous_frames
}

pub(super) fn recover_waitable_pacing_on_revision_change(
    disabled: bool,
    seen_revision: u64,
    current_revision: u64,
) -> (bool, u64) {
    if seen_revision == current_revision {
        (disabled, seen_revision)
    } else {
        (false, current_revision)
    }
}

pub(super) fn update_diagnostic_title(hwnd: HWND, app: &App) {
    if !e2e_observe_enabled() {
        return;
    }
    let visible = usize::from(
        app.run_mode == bicktop_core::RunMode::Start && crate::start_mode::is_visible(),
    );
    let hook = usize::from(
        app.run_mode == bicktop_core::RunMode::Start && crate::start_mode::hook_installed(),
    );
    let animation = match app.animation_kind {
        AnimationKind::None => "none",
        AnimationKind::Startup => "startup",
        AnimationKind::Navigation => "navigation",
        AnimationKind::StartOpen => "start-open",
        AnimationKind::StartClose => "start-close",
    };
    let selected = app
        .selected_primary()
        .map_or(-1, |index| i32::try_from(index).unwrap_or(i32::MAX));
    let geometry = app.geometry();
    let (tile_x, tile_y) = geometry
        .grid
        .grouped_layout(&app.tile_board)
        .placements
        .first()
        .map_or((-1, -1), |placement| {
            (
                (geometry.grid.grid_left
                    + (placement.rect.x + placement.rect.width * 0.5) * geometry.grid.scale)
                    .round() as i32,
                (geometry.grid.grid_top
                    + (placement.rect.y + placement.rect.height * 0.5) * geometry.grid.scale)
                    .round() as i32,
            )
        });
    let observed_status = format!(" | status={}", app.status_text.replace(['\r', '\n'], " "));
    let presenter = app
        .window_presenter
        .as_ref()
        .map_or("pending", |presenter| presenter.strategy().label());
    let title = format!(
        "Bicktop | mode={} | start_visible={} | winhook={} | presenter={} | animation={} | elapsed={} | duration={} | selected={} | tile_x={} | tile_y={} | status_empty={} | search={}{}",
        app.run_mode.slug(),
        visible,
        hook,
        presenter,
        animation,
        app.animation_elapsed_ms,
        app.animation_duration_ms,
        selected,
        tile_x,
        tile_y,
        usize::from(app.status_text.is_empty()),
        app.search_input.query(),
        observed_status,
    );
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: wide is a live NUL-terminated UTF-16 string and hwnd is live.
    let _ = unsafe {
        windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()))
    };
}
