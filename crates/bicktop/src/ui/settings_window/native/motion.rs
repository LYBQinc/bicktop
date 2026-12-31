use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct VisualSnapshot {
    pub hovered: Option<SettingsControlId>,
    pub pressed: Option<SettingsControlId>,
}

impl SettingsWindowState {
    pub(super) fn set_visual(
        &mut self,
        hovered: Option<SettingsControlId>,
        pressed: Option<SettingsControlId>,
    ) {
        let before = VisualSnapshot {
            hovered: self.hovered,
            pressed: self.pressed,
        };
        let after = VisualSnapshot { hovered, pressed };
        if before == after {
            return;
        }
        if self.motion_time_scale() > 0.0 {
            self.previous_visual = Some(before);
            self.visual_transition_started = Some(Instant::now());
            // SAFETY: hwnd is live and owns this UI-thread timer.
            let _ = unsafe { SetTimer(Some(self.hwnd), SETTINGS_MOTION_TIMER, 16, None) };
        } else {
            self.previous_visual = None;
            self.visual_transition_started = None;
        }
        self.hovered = hovered;
        self.pressed = pressed;
    }

    pub(super) fn motion_time_scale(&self) -> f32 {
        self.settings
            .ui_motion_time_scale(crate::app::system_animations_enabled())
    }

    pub(super) fn visual_transition_state(&self) -> Option<(VisualSnapshot, f32)> {
        let previous = self.previous_visual?;
        let started = self.visual_transition_started?;
        let duration = 0.083 / self.motion_time_scale().max(0.001);
        Some((
            previous,
            (started.elapsed().as_secs_f32() / duration.max(0.001)).clamp(0.0, 1.0),
        ))
    }

    pub(super) fn finish_visual_transition(&mut self) {
        self.previous_visual = None;
        self.visual_transition_started = None;
    }

    pub(super) fn motion_transition_active(&self) -> bool {
        self.previous_page.is_some() || self.previous_visual.is_some()
    }
}
