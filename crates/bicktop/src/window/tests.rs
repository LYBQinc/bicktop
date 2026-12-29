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
fn waitable_pacing_requires_enabled_continuous_work_and_a_waitable() {
    assert!(!waitable_pacing_allowed(true, true, true));
    assert!(!waitable_pacing_allowed(false, false, true));
    assert!(!waitable_pacing_allowed(false, true, false));
    assert!(waitable_pacing_allowed(false, true, true));
}

#[test]
fn waitable_pacing_is_limited_to_app_timeline_frames() {
    assert!(waitable_pacing_eligible(true, false, true));
    assert!(!waitable_pacing_eligible(false, false, true));
    assert!(!waitable_pacing_eligible(true, true, true));
    assert!(!waitable_pacing_eligible(true, false, false));
}

#[test]
fn waitable_pacing_recovers_only_when_the_presenter_revision_changes() {
    assert_eq!(
        recover_waitable_pacing_on_revision_change(true, 7, 7),
        (true, 7)
    );
    assert_eq!(
        recover_waitable_pacing_on_revision_change(true, 7, 8),
        (false, 8)
    );
    assert_eq!(
        recover_waitable_pacing_on_revision_change(false, 7, 8),
        (false, 8)
    );
}

#[test]
fn spring_margins_cover_lateral_scale_overshoot() {
    const SHADOW_MARGIN: i32 = 30;
    const PANEL_WIDTH: i32 = 1000;
    const SCALE_OVERSHOOT: f32 = 0.014;
    let (left, _, right, _) = start_window_margins_for_policy(
        bicktop_core::StartAnimation::Spring,
        1.0,
        PANEL_WIDTH,
        800,
        SHADOW_MARGIN,
    );
    let required = ((PANEL_WIDTH as f32 * 0.5 + SHADOW_MARGIN as f32) * SCALE_OVERSHOOT).ceil()
        as i32
        + SHADOW_MARGIN;
    assert!(left >= required);
    assert!(right >= required);
    assert_eq!(left, right);
}

#[test]
fn spring_margins_cover_upward_overshoot_and_retain_bottom_entry_travel() {
    const SHADOW_MARGIN: i32 = 30;
    const PANEL_HEIGHT: i32 = 800;
    const SCALE_OVERSHOOT: f32 = 0.014;
    const UPWARD_OVERSHOOT: i32 = 5;
    const BOTTOM_ENTRY_TRAVEL: i32 = 32;
    let (_, top, _, bottom) = start_window_margins_for_policy(
        bicktop_core::StartAnimation::Spring,
        1.0,
        1000,
        PANEL_HEIGHT,
        SHADOW_MARGIN,
    );
    let vertical_scale_margin =
        ((PANEL_HEIGHT as f32 * 0.5 + SHADOW_MARGIN as f32) * SCALE_OVERSHOOT).ceil() as i32;
    let resting_extent = SHADOW_MARGIN + vertical_scale_margin;
    assert!(top >= resting_extent + UPWARD_OVERSHOOT);
    assert!(bottom >= resting_extent + BOTTOM_ENTRY_TRAVEL);
}

#[test]
fn non_spring_margins_do_not_reserve_spring_overshoot() {
    const SHADOW_MARGIN: i32 = 30;
    for policy in [
        bicktop_core::StartAnimation::Fade,
        bicktop_core::StartAnimation::Scale,
        bicktop_core::StartAnimation::None,
    ] {
        assert_eq!(
            start_window_margins_for_policy(policy, 1.0, 1000, 800, SHADOW_MARGIN),
            (SHADOW_MARGIN, SHADOW_MARGIN, SHADOW_MARGIN, SHADOW_MARGIN)
        );
    }
    assert_eq!(
        start_window_margins_for_policy(
            bicktop_core::StartAnimation::Slide,
            1.0,
            1000,
            800,
            SHADOW_MARGIN,
        ),
        (SHADOW_MARGIN, SHADOW_MARGIN, SHADOW_MARGIN, 142)
    );
    assert_eq!(
        start_window_margins_for_policy(
            bicktop_core::StartAnimation::Spring,
            0.0,
            1000,
            800,
            SHADOW_MARGIN,
        ),
        (SHADOW_MARGIN, SHADOW_MARGIN, SHADOW_MARGIN, SHADOW_MARGIN)
    );
}
