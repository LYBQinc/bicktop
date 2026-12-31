use super::*;

#[test]
fn timer_interval_is_clamped_to_safe_bounds() {
    assert_eq!(clamp_timer_interval_ms(0), MIN_TIMER_INTERVAL_MS);
    assert_eq!(clamp_timer_interval_ms(16), 16);
    assert_eq!(clamp_timer_interval_ms(u32::MAX), MAX_TIMER_INTERVAL_MS);
}

#[test]
fn sparse_timer_reschedules_on_missing_or_material_deadline_changes() {
    let base = Instant::now();
    let slack = SPARSE_RESCHEDULE_SLACK;

    assert!(should_reschedule_sparse(None, base));
    assert!(should_reschedule_sparse(
        Some(base),
        base + slack + Duration::from_millis(1)
    ));
    assert!(should_reschedule_sparse(
        Some(base + slack + Duration::from_millis(1)),
        base
    ));
    assert!(!should_reschedule_sparse(Some(base), base));
    assert!(!should_reschedule_sparse(Some(base), base + slack));
    assert!(!should_reschedule_sparse(Some(base + slack), base));
}

#[test]
fn wm_app_message_ids_are_pairwise_unique() {
    use std::collections::HashSet;

    let ids: [(&str, u32); 27] = [
        ("WM_APP_TOGGLE_MODE", WM_APP_TOGGLE_MODE),
        ("WM_APP_ICONS", WM_APP_ICONS),
        ("WM_APP_FOLDERS", WM_APP_FOLDERS),
        ("WM_APP_DROPPED_PATHS", WM_APP_DROPPED_PATHS),
        ("WM_APP_SETTINGS_CHANGED", WM_APP_SETTINGS_CHANGED),
        ("WM_APP_SYNC_START_PINS", WM_APP_SYNC_START_PINS),
        ("WM_APP_IMPORT_START_PINS", WM_APP_IMPORT_START_PINS),
        ("WM_APP_START_TOGGLE", WM_APP_START_TOGGLE),
        ("WM_APP_REDRAW", WM_APP_REDRAW),
        ("WM_APP_TRAY", WM_APP_TRAY),
        ("WM_APP_SYNC_USER_START_MENU", WM_APP_SYNC_USER_START_MENU),
        ("WM_APP_OPEN_ONBOARDING", WM_APP_OPEN_ONBOARDING),
        ("WM_APP_OPEN_SEARCH", WM_APP_OPEN_SEARCH),
        ("WM_APP_SEARCH_INDEX_READY", WM_APP_SEARCH_INDEX_READY),
        ("WM_APP_COMPOSITOR_DONE", WM_APP_COMPOSITOR_DONE),
        ("WM_APP_CHECK_UPDATES", WM_APP_CHECK_UPDATES),
        ("WM_APP_UPDATE_CHECK_DONE", WM_APP_UPDATE_CHECK_DONE),
        ("WM_APP_OPEN_CHANGELOG", WM_APP_OPEN_CHANGELOG),
        ("WM_APP_OPEN_FILTER_AXIS", WM_APP_OPEN_FILTER_AXIS),
        ("WM_APP_START_TREE_READY", WM_APP_START_TREE_READY),
        (
            "WM_APP_TILE_COLOR_PREVIEW",
            crate::ui::tile_color_dialog::WM_APP_TILE_COLOR_PREVIEW,
        ),
        (
            "WM_APP_TILE_COLOR_COMMIT",
            crate::ui::tile_color_dialog::WM_APP_TILE_COLOR_COMMIT,
        ),
        (
            "WM_APP_TILE_COLOR_CANCEL",
            crate::ui::tile_color_dialog::WM_APP_TILE_COLOR_CANCEL,
        ),
        (
            "WM_APP_TILE_COLOR_SAVE_SLOT",
            crate::ui::tile_color_dialog::WM_APP_TILE_COLOR_SAVE_SLOT,
        ),
        (
            "WM_APP_TILE_ICON_PREVIEW",
            crate::ui::tile_icon_dialog::WM_APP_TILE_ICON_PREVIEW,
        ),
        (
            "WM_APP_TILE_ICON_COMMIT",
            crate::ui::tile_icon_dialog::WM_APP_TILE_ICON_COMMIT,
        ),
        (
            "WM_APP_TILE_ICON_CANCEL",
            crate::ui::tile_icon_dialog::WM_APP_TILE_ICON_CANCEL,
        ),
    ];

    let mut seen = HashSet::new();
    for (name, value) in ids {
        assert!(
            seen.insert(value),
            "duplicate WM_APP message id detected for {name} (value={value})"
        );
    }
}
