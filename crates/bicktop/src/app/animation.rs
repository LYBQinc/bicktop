use super::*;

impl App {
    pub fn begin_animation(&mut self, kind: AnimationKind, duration_ms: u32) {
        let previous_visible = if self.animation_active()
            && matches!(
                (self.animation_kind, kind),
                (AnimationKind::StartOpen, AnimationKind::StartClose)
                    | (AnimationKind::StartClose, AnimationKind::StartOpen)
            ) {
            let progress = self.animation_progress();
            Some(if self.animation_kind == AnimationKind::StartOpen {
                progress
            } else {
                1.0 - progress
            })
        } else {
            None
        };
        self.animation_kind = kind;
        self.last_raw_clock_update = Some(Instant::now());
        let scale = if matches!(kind, AnimationKind::StartOpen | AnimationKind::StartClose) {
            self.settings
                .start_motion_time_scale(self.system_animations_enabled)
        } else {
            self.settings
                .animation_time_scale(self.system_animations_enabled)
        };
        if scale <= 0.0 {
            self.animation_duration_ms = duration_ms.max(1);
            self.animation_elapsed_ms = self.animation_duration_ms;
            self.animation_duration_secs = f64::from(self.animation_duration_ms) / 1000.0;
            self.animation_elapsed_secs = self.animation_duration_secs;
        } else {
            self.animation_duration_ms = ((duration_ms as f32) / scale).round().max(1.0) as u32;
            let start_progress = match (kind, previous_visible) {
                (AnimationKind::StartOpen, Some(visible)) => visible,
                (AnimationKind::StartClose, Some(visible)) => 1.0 - visible,
                _ => 0.0,
            };
            self.animation_duration_secs = f64::from(self.animation_duration_ms) / 1000.0;
            self.animation_elapsed_secs =
                f64::from(start_progress.clamp(0.0, 1.0)) * self.animation_duration_secs;
            self.animation_elapsed_ms =
                (start_progress.clamp(0.0, 1.0) * self.animation_duration_ms as f32).round() as u32;
        }
    }

    #[must_use]
    pub fn scaled_animation_duration(&self, duration_ms: u32) -> u32 {
        let scale = self.animation_scale();
        if scale <= 0.0 {
            0
        } else {
            ((duration_ms as f32) / scale).round().max(1.0) as u32
        }
    }

    #[must_use]
    pub fn scaled_view_switch_duration(&self, duration_ms: u32) -> u32 {
        let scale = self
            .settings
            .view_switch_time_scale(self.system_animations_enabled);
        if scale <= 0.0 {
            0
        } else {
            ((duration_ms as f32) / scale).round().max(1.0) as u32
        }
    }

    #[must_use]
    pub fn scaled_ui_duration(&self, duration_ms: u32) -> u32 {
        let scale = self
            .settings
            .ui_motion_time_scale(self.system_animations_enabled);
        if scale <= 0.0 {
            0
        } else {
            ((duration_ms as f32) / scale).round().max(1.0) as u32
        }
    }

    /// Advances timelines from the wall-clock time between timer dispatches.
    /// The full elapsed duration feeds live tiles and scrollbar idle clocks,
    /// while visual transitions cap long stalls to keep catch-up frames sane.
    pub fn advance_animation_at(&mut self, now: Instant) -> bool {
        let (raw_dt_secs, raw_delta_ms) = self.consume_raw_clock_secs(now);
        let changed = self.advance_animation_timelines_inner(raw_dt_secs, raw_delta_ms, Some(now));
        changed | self.advance_context_menu_hover(now) | self.advance_status_toast(now)
    }

    pub fn advance_status_toast(&mut self, now: Instant) -> bool {
        if self.status_text.is_empty() {
            let changed = self.status_opacity != 1.0
                || self.status_is_error
                || !self.status_seen_text.is_empty()
                || self.status_started_at.take().is_some();
            self.status_opacity = 1.0;
            self.status_is_error = false;
            self.status_seen_text.clear();
            return changed;
        }
        if self.status_seen_text != self.status_text || self.status_started_at.is_none() {
            self.status_seen_text = self.status_text.clone();
            self.status_started_at = Some(now);
            self.status_opacity = if self.scaled_animation_duration(150) == 0 {
                1.0
            } else {
                0.0
            };
            return true;
        }
        let elapsed = self.status_started_at.map_or(0, |started| {
            now.saturating_duration_since(started).as_millis()
        });
        if elapsed >= 3_800 {
            self.status_text.clear();
            self.status_seen_text.clear();
            self.status_started_at = None;
            self.status_is_error = false;
            self.status_opacity = 1.0;
            return true;
        }
        let enter_ms = u128::from(self.scaled_animation_duration(150));
        let opacity = if enter_ms > 0 && elapsed < enter_ms {
            bicktop_core::Easing::EaseOutCubic.apply_clamped(elapsed as f32 / enter_ms as f32)
        } else if elapsed <= 3_500 {
            1.0
        } else {
            1.0 - (elapsed - 3_500) as f32 / 300.0
        }
        .clamp(0.0, 1.0);
        if (opacity - self.status_opacity).abs() > 0.001 {
            self.status_opacity = opacity;
            true
        } else {
            false
        }
    }

    pub(super) fn advance_animation_timelines_inner(
        &mut self,
        raw_dt_secs: f64,
        raw_delta_ms: u32,
        press_now: Option<Instant>,
    ) -> bool {
        let delta_ms = raw_delta_ms.min(250);
        let dt_secs = raw_dt_secs.clamp(0.0, 0.25);
        let dt_ms_f32 = (dt_secs * 1000.0) as f32;
        let mut changed = self.advance_raw_clocks(raw_delta_ms);

        if self.animation_active() {
            let is_start = matches!(
                self.animation_kind,
                AnimationKind::StartOpen | AnimationKind::StartClose
            );
            if self.animation_duration_secs > 0.0 {
                let step = if self.animation_elapsed_secs > 0.0 && is_start {
                    dt_secs.min(0.033)
                } else {
                    dt_secs
                };
                self.animation_elapsed_secs =
                    (self.animation_elapsed_secs + step).min(self.animation_duration_secs);
                self.animation_elapsed_ms = (self.animation_elapsed_secs * 1000.0)
                    .round()
                    .min(f64::from(self.animation_duration_ms))
                    as u32;
            } else {
                let step = if self.animation_elapsed_ms > 0 && is_start {
                    delta_ms.min(33)
                } else {
                    delta_ms
                };
                self.animation_elapsed_ms = self
                    .animation_elapsed_ms
                    .saturating_add(step)
                    .min(self.animation_duration_ms);
            }
            changed = true;
        }
        if self.tile_folder_expand_elapsed_ms < self.tile_folder_expand_duration_ms {
            self.tile_folder_expand_elapsed_ms = self
                .tile_folder_expand_elapsed_ms
                .saturating_add(delta_ms)
                .min(self.tile_folder_expand_duration_ms);
            changed = true;
        }

        if self.tile_reveal.is_active() {
            let reveal_scale = self
                .settings
                .tile_reveal_time_scale(self.system_animations_enabled);
            let step_ms = if reveal_scale <= 0.0 {
                delta_ms
            } else {
                ((delta_ms as f32) * (reveal_scale / self.animation_scale().max(0.001)))
                    .round()
                    .max(1.0) as u32
            };
            self.tile_reveal.advance(step_ms);
            changed = true;
        }

        if let Some(elapsed) = self.start_hide_delay_elapsed_ms.as_mut() {
            *elapsed = elapsed.saturating_add(delta_ms);
            changed = true;
            if *elapsed >= 96 {
                self.start_hide_delay_elapsed_ms = None;
                self.start_hide_requested = true;
                changed = true;
            }
        }

        let menu_enter_duration = self.scaled_animation_duration(150);
        if let Some(menu) = self.context_menu.as_mut()
            && menu.age_ms < menu_enter_duration
        {
            menu.age_ms = menu
                .age_ms
                .saturating_add(delta_ms)
                .min(menu_enter_duration);
            changed = true;
        }
        if self.closing_context_menu.is_some() {
            let duration = self.scaled_animation_duration(110);
            self.context_menu_exit_elapsed_ms = self
                .context_menu_exit_elapsed_ms
                .saturating_add(delta_ms)
                .min(duration);
            changed = true;
            if self.context_menu_exit_elapsed_ms >= duration {
                self.closing_context_menu = None;
                self.context_menu_exit_elapsed_ms = 0;
            }
        }

        if self.hover_visual_tile != self.hovered {
            self.hover_outgoing_tile = self.hover_visual_tile;
            self.hover_outgoing_elapsed_ms = 0;
            self.hover_outgoing_start_opacity = hover_reveal_progress(
                self.hover_elapsed_ms,
                self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS),
            );
            self.hover_visual_tile = self.hovered;
            self.hover_elapsed_ms = 0;
            changed = true;
        }
        if self.hover_visual_tile.is_some() {
            let duration = self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS);
            if duration > 0 && self.hover_elapsed_ms < duration {
                self.hover_elapsed_ms =
                    self.hover_elapsed_ms.saturating_add(delta_ms).min(duration);
                changed = true;
            }
        }
        if self.hover_outgoing_tile.is_some() {
            let duration = self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS);
            if duration == 0 || self.hover_outgoing_elapsed_ms >= duration {
                self.hover_outgoing_elapsed_ms = duration;
                self.hover_outgoing_tile = None;
                self.hover_outgoing_start_opacity = 0.0;
            } else {
                self.hover_outgoing_elapsed_ms = self
                    .hover_outgoing_elapsed_ms
                    .saturating_add(delta_ms)
                    .min(duration);
                if self.hover_outgoing_elapsed_ms >= duration {
                    self.hover_outgoing_tile = None;
                    self.hover_outgoing_start_opacity = 0.0;
                }
            }
            changed = true;
        }

        if let Some(rebound) = self.rebound.as_mut() {
            rebound.elapsed_ms = rebound
                .elapsed_ms
                .saturating_add(delta_ms)
                .min(rebound.duration_ms);
            changed = true;
        }
        if self
            .rebound
            .as_ref()
            .is_some_and(|rebound| rebound.elapsed_ms >= rebound.duration_ms)
        {
            self.rebound = None;
        }

        if let Some(transition) = self.size_transition.as_mut() {
            transition.advance(delta_ms);
            changed = true;
        }
        if self
            .size_transition
            .as_ref()
            .is_some_and(SizeTransitionState::is_finished)
        {
            self.size_transition = None;
        }

        if let Some(settle) = self.tile_drag_settle.as_mut() {
            settle.elapsed_ms = settle
                .elapsed_ms
                .saturating_add(delta_ms)
                .min(settle.duration_ms);
            changed = true;
        }
        if self
            .tile_drag_settle
            .as_ref()
            .is_some_and(|settle| settle.elapsed_ms >= settle.duration_ms)
        {
            self.tile_drag_settle = None;
        }

        let root_press = self.pressed.is_some();
        if let Some(press) = self.pressed.as_mut() {
            press.elapsed_ms = match press_now {
                Some(now) => now
                    .saturating_duration_since(press.pressed_at)
                    .as_millis()
                    .min(u128::from(bicktop_core::tile_ui::DRAG_LONG_PRESS_MS))
                    as u32,
                None => press
                    .elapsed_ms
                    .saturating_add(delta_ms)
                    .min(bicktop_core::tile_ui::DRAG_LONG_PRESS_MS),
            };
        }
        let drag_threshold_sq = {
            let t = bicktop_core::tile_ui::DRAG_START_DISTANCE_DIP * self.geometry().scale.max(0.1);
            t * t
        };
        if root_press
            && self.pressed.as_ref().is_some_and(|press| {
                let dx = (self.pointer_x - press.start_x) as f32;
                let dy = (self.pointer_y - press.start_y) as f32;
                press.elapsed_ms >= bicktop_core::tile_ui::DRAG_LONG_PRESS_MS
                    || (press.elapsed_ms >= TILE_DRAG_HOLD_MS
                        && dx * dx + dy * dy > drag_threshold_sq)
            })
            && self.begin_tile_drag_from_press()
        {
            changed = true;
        }

        let folder_child_press = self.pressed_folder_child.is_some();
        if let Some(press) = self.pressed_folder_child.as_mut() {
            press.elapsed_ms = match press_now {
                Some(now) => now
                    .saturating_duration_since(press.pressed_at)
                    .as_millis()
                    .min(u128::from(bicktop_core::tile_ui::DRAG_LONG_PRESS_MS))
                    as u32,
                None => press
                    .elapsed_ms
                    .saturating_add(delta_ms)
                    .min(bicktop_core::tile_ui::DRAG_LONG_PRESS_MS),
            };
        }
        if folder_child_press
            && self.pressed_folder_child.as_ref().is_some_and(|press| {
                let dx = (self.pointer_x - press.start_x) as f32;
                let dy = (self.pointer_y - press.start_y) as f32;
                press.elapsed_ms >= bicktop_core::tile_ui::DRAG_LONG_PRESS_MS
                    || (press.elapsed_ms >= TILE_DRAG_HOLD_MS
                        && dx * dx + dy * dy > drag_threshold_sq)
            })
            && self.begin_folder_child_drag_from_press()
        {
            changed = true;
        }

        if let Some(drag) = self.active_tile_drag.as_mut()
            && drag.reorder_elapsed_ms < drag.reorder_duration_ms
        {
            drag.reorder_elapsed_ms = drag
                .reorder_elapsed_ms
                .saturating_add(delta_ms)
                .min(drag.reorder_duration_ms);
            changed = true;
        }

        if self.active_tile_drag.is_some() {
            let speed = self.tile_drag_autoscroll_speed();
            if let Some(drag) = self.active_tile_drag.as_mut() {
                drag.autoscroll_speed_dip_per_second = speed;
            }
            if speed.abs() > 0.01 {
                let maximum = self.geometry().grid.max_scroll_dip(&self.tile_board);
                let next = (self.scroll_dip + speed * delta_ms as f32 / 1000.0).clamp(0.0, maximum);
                if (next - self.scroll_dip).abs() > 0.001 {
                    self.scroll_dip = next;
                    self.scroll_target_dip = next;
                    self.scrollbar_idle_ms = 0;
                    self.refresh_visible_folder_snapshots();
                    let _ = self.refresh_active_tile_drag_target();
                    changed = true;
                }
            }
        }

        if self.previous_view.is_some() {
            let duration = self.view_transition_duration_ms;
            self.view_transition_elapsed_ms = self
                .view_transition_elapsed_ms
                .saturating_add(delta_ms)
                .min(duration);
            changed = true;
            if duration == 0 || self.view_transition_elapsed_ms >= duration {
                self.previous_view = None;
                self.view_transition_elapsed_ms = 0;
                self.view_transition_duration_ms = 0;
            }
        }

        if self.closing_nav_panel.is_some() {
            let duration = self.nav_panel_duration_ms;
            self.nav_panel_elapsed_ms = self
                .nav_panel_elapsed_ms
                .saturating_add(delta_ms)
                .min(duration);
            changed = true;
            if duration == 0 || self.nav_panel_elapsed_ms >= duration {
                self.closing_nav_panel = None;
                self.nav_panel_elapsed_ms = 0;
                self.nav_panel_duration_ms = 0;
            }
        } else if self.nav_panel.is_open() && self.nav_panel_elapsed_ms < self.nav_panel_duration_ms
        {
            self.nav_panel_elapsed_ms = self
                .nav_panel_elapsed_ms
                .saturating_add(delta_ms)
                .min(self.nav_panel_duration_ms);
            changed = true;
        }

        if self.nav_hover_visual_item != self.hovered_rail_item {
            let duration = self.scaled_animation_duration(NAV_RAIL_HOVER_MS);
            self.nav_hover_outgoing_item = self.nav_hover_visual_item;
            self.nav_hover_outgoing_elapsed_ms = 0;
            self.nav_hover_outgoing_start_opacity =
                nav_control_progress(self.nav_hover_elapsed_ms, duration);
            self.nav_hover_visual_item = self.hovered_rail_item;
            self.nav_hover_elapsed_ms = 0;
            changed = true;
        }
        if self.nav_hover_visual_item.is_some() {
            let duration = self.scaled_animation_duration(NAV_RAIL_HOVER_MS);
            if duration > 0 && self.nav_hover_elapsed_ms < duration {
                self.nav_hover_elapsed_ms = self
                    .nav_hover_elapsed_ms
                    .saturating_add(delta_ms)
                    .min(duration);
                changed = true;
            }
        }
        if self.nav_hover_outgoing_item.is_some() {
            let duration = self.scaled_animation_duration(NAV_RAIL_HOVER_MS);
            if duration == 0 || self.nav_hover_outgoing_elapsed_ms >= duration {
                self.nav_hover_outgoing_elapsed_ms = duration;
                self.nav_hover_outgoing_item = None;
                self.nav_hover_outgoing_start_opacity = 0.0;
            } else {
                self.nav_hover_outgoing_elapsed_ms = self
                    .nav_hover_outgoing_elapsed_ms
                    .saturating_add(delta_ms)
                    .min(duration);
                if self.nav_hover_outgoing_elapsed_ms >= duration {
                    self.nav_hover_outgoing_item = None;
                    self.nav_hover_outgoing_start_opacity = 0.0;
                }
            }
            changed = true;
        }

        if self.nav_press_visual_item != self.pressed_rail_item {
            let duration = self.scaled_animation_duration(NAV_RAIL_PRESS_MS);
            self.nav_press_outgoing_item = self.nav_press_visual_item;
            self.nav_press_outgoing_elapsed_ms = 0;
            self.nav_press_outgoing_start_opacity =
                nav_control_progress(self.nav_press_elapsed_ms, duration);
            self.nav_press_outgoing_start_scale =
                nav_pressed_scale(self.nav_press_elapsed_ms, duration);
            self.nav_press_visual_item = self.pressed_rail_item;
            self.nav_press_elapsed_ms = 0;
            changed = true;
        }
        if self.nav_press_visual_item.is_some() {
            let duration = self.scaled_animation_duration(NAV_RAIL_PRESS_MS);
            if duration > 0 && self.nav_press_elapsed_ms < duration {
                self.nav_press_elapsed_ms = self
                    .nav_press_elapsed_ms
                    .saturating_add(delta_ms)
                    .min(duration);
                changed = true;
            }
        }
        if self.nav_press_outgoing_item.is_some() {
            let duration = self.scaled_animation_duration(NAV_RAIL_PRESS_MS);
            if duration == 0 || self.nav_press_outgoing_elapsed_ms >= duration {
                self.nav_press_outgoing_elapsed_ms = duration;
                self.nav_press_outgoing_item = None;
                self.nav_press_outgoing_start_opacity = 0.0;
                self.nav_press_outgoing_start_scale = 1.0;
            } else {
                self.nav_press_outgoing_elapsed_ms = self
                    .nav_press_outgoing_elapsed_ms
                    .saturating_add(delta_ms)
                    .min(duration);
                if self.nav_press_outgoing_elapsed_ms >= duration {
                    self.nav_press_outgoing_item = None;
                    self.nav_press_outgoing_start_opacity = 0.0;
                    self.nav_press_outgoing_start_scale = 1.0;
                }
            }
            changed = true;
        }
        if self.advance_search_panel_height(delta_ms) {
            changed = true;
        }
        // Hover-expand left rail dwell (180 ms) & smooth expansion animation (160 ms).
        let in_collapsed_rail = self
            .geometry()
            .rail_layout
            .collapsed_contains(self.pointer_x, self.pointer_y);
        let in_expanded_rail = self
            .geometry()
            .rail_layout
            .contains(self.pointer_x, self.pointer_y);
        let flyout_open = matches!(self.nav_panel, NavPanel::Power | NavPanel::Account);
        let drag_active = self.active_tile_drag.is_some()
            || self.active_group_drag.is_some()
            || self.context_menu.is_some();
        if !drag_active && (in_collapsed_rail || flyout_open) {
            if !self.rail_expanded_target {
                if self.rail_expand_progress > 0.05 || flyout_open {
                    self.rail_expanded_target = true;
                    changed = true;
                } else {
                    self.rail_hover_dwell_ms = self.rail_hover_dwell_ms.saturating_add(delta_ms);
                    if self.rail_hover_dwell_ms >= 180 {
                        self.rail_expanded_target = true;
                    }
                    changed = true;
                }
            }
        } else if !drag_active && self.rail_expand_progress > 0.05 && in_expanded_rail {
            self.rail_expanded_target = true;
        } else {
            self.rail_hover_dwell_ms = 0;
            self.rail_expanded_target = false;
        }
        let target_expand = if self.rail_expanded_target {
            1.0_f32
        } else {
            0.0_f32
        };
        if (self.rail_expand_progress - target_expand).abs() > 0.001 {
            let expand_dur = self.scaled_ui_duration(160);
            if expand_dur == 0 {
                self.rail_expand_progress = target_expand;
            } else {
                let step = dt_ms_f32 / expand_dur as f32;
                if target_expand > self.rail_expand_progress {
                    self.rail_expand_progress = (self.rail_expand_progress + step).min(1.0);
                } else {
                    self.rail_expand_progress = (self.rail_expand_progress - step).max(0.0);
                }
            }
            changed = true;
        }
        // Smooth scroll for docked Start app tree.
        let tree_max = self.start_tree_max_scroll_dip();
        let (next_tree, target_tree, tree_changed) = Self::step_scroll_axis(
            self.start_tree_scroll_dip,
            self.start_tree_scroll_target_dip,
            tree_max,
            dt_ms_f32,
            self.animation_scale(),
        );
        self.start_tree_scroll_target_dip = target_tree;
        self.start_tree_scroll_dip = next_tree;
        // Start app list auto-hiding scrollbar opacity.
        let show_tree_bar = (self.start_tree_hovered || tree_changed)
            && self.rail_expand_progress <= 0.25
            && !self.nav_panel.is_open();
        let target_bar = if show_tree_bar { 1.0_f32 } else { 0.0_f32 };
        if (self.start_tree_scrollbar_opacity - target_bar).abs() > 0.001 {
            let dur = self.scaled_ui_duration(if show_tree_bar { 120 } else { 180 });
            if dur == 0 {
                self.start_tree_scrollbar_opacity = target_bar;
            } else {
                let step = dt_ms_f32 / dur as f32;
                self.start_tree_scrollbar_opacity =
                    if target_bar > self.start_tree_scrollbar_opacity {
                        (self.start_tree_scrollbar_opacity + step).min(1.0)
                    } else {
                        (self.start_tree_scrollbar_opacity - step).max(0.0)
                    };
            }
            changed = true;
        }
        // Start app list hover reveal incoming/outgoing fade.
        let tree_hover_dur = self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS);
        if self.start_tree_hover_visual_row != self.hovered_start_tree_row {
            self.start_tree_hover_outgoing_row = self.start_tree_hover_visual_row;
            self.start_tree_hover_outgoing_elapsed_ms = 0;
            self.start_tree_hover_outgoing_start_opacity =
                hover_reveal_progress(self.start_tree_hover_elapsed_ms, tree_hover_dur);
            self.start_tree_hover_visual_row = self.hovered_start_tree_row;
            self.start_tree_hover_elapsed_ms = 0;
            changed = true;
        }
        if self.start_tree_hover_visual_row.is_some() {
            if tree_hover_dur > 0 && self.start_tree_hover_elapsed_ms < tree_hover_dur {
                self.start_tree_hover_elapsed_ms = self
                    .start_tree_hover_elapsed_ms
                    .saturating_add(delta_ms)
                    .min(tree_hover_dur);
                changed = true;
            } else if tree_hover_dur == 0 {
                self.start_tree_hover_elapsed_ms = 0;
            }
        }
        if self.start_tree_hover_outgoing_row.is_some() {
            if tree_hover_dur > 0 && self.start_tree_hover_outgoing_elapsed_ms < tree_hover_dur {
                self.start_tree_hover_outgoing_elapsed_ms = self
                    .start_tree_hover_outgoing_elapsed_ms
                    .saturating_add(delta_ms)
                    .min(tree_hover_dur);
                changed = true;
            }
            if tree_hover_dur == 0 || self.start_tree_hover_outgoing_elapsed_ms >= tree_hover_dur {
                self.start_tree_hover_outgoing_row = None;
                self.start_tree_hover_outgoing_elapsed_ms = 0;
                self.start_tree_hover_outgoing_start_opacity = 0.0;
                changed = true;
            }
        }
        if tree_changed {
            changed = true;
        }

        if self.wallpaper.advance(delta_ms) {
            changed = true;
        }
        if self.advance_list_smooth_scroll(dt_ms_f32) {
            self.sync_visible_icons();
            changed = true;
        }
        if self.advance_canvas_smooth_scroll(dt_ms_f32) {
            self.refresh_visible_folder_snapshots();
            changed = true;
        }
        if self.advance_folder_list_smooth_scroll(dt_ms_f32) {
            self.refresh_visible_folder_snapshots();
            changed = true;
        }

        changed
    }

    pub(super) fn advance_raw_clocks(&mut self, raw_delta_ms: u32) -> bool {
        let mut changed = false;
        if self.animation_scale() > 0.0 && !self.live_tile_phases.is_empty() {
            self.live_clock_ms = self.live_clock_ms.saturating_add(u64::from(raw_delta_ms));
            changed = true;
        }
        if self.canvas_scrollbar_hovered || self.dragging_canvas_scrollbar.is_some() {
            if self.scrollbar_idle_ms != 0 {
                changed = true;
            }
            self.scrollbar_idle_ms = 0;
        } else if self.scrollbar_idle_ms < SCROLLBAR_HIDDEN_IDLE_MS {
            self.scrollbar_idle_ms = self
                .scrollbar_idle_ms
                .saturating_add(raw_delta_ms)
                .min(SCROLLBAR_HIDDEN_IDLE_MS);
            changed = true;
        }

        let dragging_key = self.folder_scrollbar_dragging_key();
        for (key, idle_ms) in &mut self.folder_scrollbar_idle_ms {
            let active = self.folder_scrollbar_hovered_key.as_deref() == Some(key.as_str())
                || dragging_key.as_deref() == Some(key.as_str());
            if active {
                if *idle_ms != 0 {
                    changed = true;
                }
                *idle_ms = 0;
            } else if *idle_ms < SCROLLBAR_HIDDEN_IDLE_MS {
                *idle_ms = idle_ms
                    .saturating_add(raw_delta_ms)
                    .min(SCROLLBAR_HIDDEN_IDLE_MS);
                changed = true;
            }
        }
        if self.sync_folder_scrollbar_interaction_state() {
            changed = true;
        }
        changed
    }

    pub fn catch_up_wall_clock(&mut self, now: Instant) -> bool {
        let raw_delta = self.consume_raw_clock_ms(now);
        raw_delta > 0 && self.advance_raw_clocks(raw_delta)
    }

    fn step_scroll_axis(
        current: f32,
        target: f32,
        maximum: f32,
        delta_ms: f32,
        scale: f32,
    ) -> (f32, f32, bool) {
        let target = if target.is_finite() {
            target.clamp(0.0, maximum)
        } else {
            0.0
        };
        let current = if current.is_finite() {
            current.clamp(0.0, maximum)
        } else {
            target
        };
        let next = if scale <= 0.0 {
            target
        } else {
            bicktop_core::smooth_scroll_step_f32(
                current,
                target,
                delta_ms,
                bicktop_core::tile_ui::SMOOTH_SCROLL_TIME_CONSTANT_MS / scale,
            )
        };
        let next = if smooth_scroll_is_active(next, target) {
            next
        } else {
            target
        };
        (next, target, (next - current).abs() > 0.001)
    }

    pub(super) fn advance_canvas_smooth_scroll(&mut self, delta_ms: f32) -> bool {
        let maximum = self.geometry().grid.max_scroll_dip(&self.tile_board);
        let (next, target, changed) = Self::step_scroll_axis(
            self.scroll_dip,
            self.scroll_target_dip,
            maximum,
            delta_ms,
            self.animation_scale(),
        );
        self.scroll_target_dip = target;
        self.scroll_dip = next;
        changed
    }

    pub(super) fn advance_list_smooth_scroll(&mut self, delta_ms: f32) -> bool {
        if self.view_mode == ViewMode::Tiles {
            return false;
        }
        let maximum = self.list_max_scroll_dip();
        let (next, target, changed) = Self::step_scroll_axis(
            self.list_scroll_dip,
            self.list_scroll_target_dip,
            maximum,
            delta_ms,
            self.animation_scale(),
        );
        self.list_scroll_target_dip = target;
        self.list_scroll_dip = next;
        changed
    }

    pub(super) fn advance_folder_list_smooth_scroll(&mut self, delta_ms: f32) -> bool {
        if self.folder_list_scroll.is_empty() && self.folder_list_scroll_targets.is_empty() {
            return false;
        }
        let layouts = self.folder_list_layouts();
        let scale = self.animation_scale();
        let mut changed = false;
        let mut retained = HashSet::with_capacity(layouts.len());
        for (key, layout) in layouts {
            retained.insert(key.clone());
            let max_s = layout.clamp_scroll(f32::INFINITY);
            let raw_t = self
                .folder_list_scroll_targets
                .get(&key)
                .copied()
                .unwrap_or(0.0);
            let raw_c = self.folder_list_scroll.get(&key).copied().unwrap_or(raw_t);
            let (next, target, moved) =
                Self::step_scroll_axis(raw_c, raw_t, max_s, delta_ms, scale);
            changed |= moved;
            if target <= 0.01 {
                self.folder_list_scroll_targets.remove(&key);
            } else {
                self.folder_list_scroll_targets.insert(key.clone(), target);
            }
            if next <= 0.01 {
                self.folder_list_scroll.remove(&key);
            } else {
                self.folder_list_scroll.insert(key, next);
            }
        }
        self.folder_list_scroll
            .retain(|key, _| retained.contains(key));
        self.folder_list_scroll_targets
            .retain(|key, _| retained.contains(key));
        changed
    }

    pub(super) fn hover_animation_running(&self) -> bool {
        let duration = self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS);
        duration > 0
            && (self.hover_visual_tile.is_some() && self.hover_elapsed_ms < duration
                || self.hover_outgoing_tile.is_some() && self.hover_outgoing_elapsed_ms < duration)
    }

    pub(super) fn visible_live_tile_animating(&self) -> bool {
        self.live_tile_phases.iter().any(|(tile_id, phase)| {
            phase.is_some() && self.live_visual_for_tile(tile_id).is_animating()
        })
    }

    pub(super) fn canvas_scrollbar_fading(&self) -> bool {
        let idle = self.scrollbar_idle_ms;
        let fade_start = bicktop_core::tile_ui::SCROLLBAR_IDLE_FADE_MS;
        let fade_end = fade_start + bicktop_core::tile_ui::SCROLLBAR_FADE_DURATION_MS;
        !self.canvas_scrollbar_hovered
            && self.dragging_canvas_scrollbar.is_none()
            && idle > fade_start
            && idle < fade_end
            && self.canvas_scrollbar_geometry().is_some()
    }

    pub(super) fn folder_scrollbar_fading(&self) -> bool {
        self.folder_scrollbar_idle_ms.keys().any(|key| {
            let opacity = self.folder_scrollbar_opacity(key);
            opacity > 0.0 && opacity < 1.0
        })
    }

    #[must_use]
    pub fn is_scrolling_active(&self) -> bool {
        smooth_scroll_is_active(self.scroll_dip, self.scroll_target_dip)
            || (self.rail_expanded_target && self.rail_expand_progress < 0.999)
            || (!self.rail_expanded_target && self.rail_expand_progress > 0.001)
            || (!self.rail_expanded_target
                && self.context_menu.is_none()
                && self.active_tile_drag.is_none()
                && self.active_group_drag.is_none()
                && (self.hovered_rail_item.is_some()
                    || self
                        .geometry()
                        .rail_layout
                        .collapsed_contains(self.pointer_x, self.pointer_y)))
            || (self.rail_hover_dwell_ms > 0 && self.rail_hover_dwell_ms < 180)
            || smooth_scroll_is_active(
                self.start_tree_scroll_dip,
                self.start_tree_scroll_target_dip,
            )
            || smooth_scroll_is_active(self.list_scroll_dip, self.list_scroll_target_dip)
            || self.dragging_canvas_scrollbar.is_some()
            || self.dragging_folder_scrollbar.is_some()
    }

    /// True while any background animation, pending long press, live drag, or
    /// settle transition needs a continuous frame repaint loop.
    #[must_use]
    pub fn needs_continuous_frames(&self) -> bool {
        (self.animation_active() && !self.compositor_motion_active)
            || self.tile_folder_expand_elapsed_ms < self.tile_folder_expand_duration_ms
            || self.needs_icon_animation()
            || self.pressed.is_some()
            || self.pressed_folder_child.is_some()
            || self.active_folder_child_drag.is_some()
            || self.pressed_start_tree_drag.is_some()
            || self.active_start_tree_drag.is_some()
            || self.active_tile_drag.is_some()
            || self.active_group_drag.is_some()
            || self.tile_drag_settle.is_some()
            || self
                .size_transition
                .as_ref()
                .is_some_and(|transition| !transition.is_finished())
            || self.tile_reveal.is_active()
            || self.hover_animation_running()
            || (self.animation_scale() > 0.0 && self.hover_visual_tile != self.hovered)
            || self.rebound.is_some()
            || smooth_scroll_is_active(self.scroll_dip, self.scroll_target_dip)
            || self.folder_list_scroll.iter().any(|(key, scroll)| {
                smooth_scroll_is_active(
                    *scroll,
                    self.folder_list_scroll_targets
                        .get(key)
                        .copied()
                        .unwrap_or(0.0),
                )
            })
            || self.canvas_scrollbar_fading()
            || self.folder_scrollbar_fading()
            || self.wallpaper.is_transitioning()
            || !self.status_text.is_empty()
            || self.visible_live_tile_animating()
            || self
                .context_menu
                .as_ref()
                .is_some_and(|menu| menu.age_ms < self.scaled_animation_duration(150))
            || self.closing_context_menu.is_some()
            || (self.animation_scale() > 0.0
                && (self.nav_hover_visual_item != self.hovered_rail_item
                    || self.nav_press_visual_item != self.pressed_rail_item))
            || self.previous_view.is_some()
            || self.closing_nav_panel.is_some()
            || (self.nav_panel.is_open() && self.nav_panel_elapsed_ms < self.nav_panel_duration_ms)
            || self.search_panel_height_animation_active()
            || (self.nav_hover_visual_item.is_some()
                && self.nav_hover_elapsed_ms < self.scaled_animation_duration(NAV_RAIL_HOVER_MS))
            || (self.nav_hover_outgoing_item.is_some()
                && self.nav_hover_outgoing_elapsed_ms
                    < self.scaled_animation_duration(NAV_RAIL_HOVER_MS))
            || (self.nav_press_visual_item.is_some()
                && self.nav_press_elapsed_ms < self.scaled_animation_duration(NAV_RAIL_PRESS_MS))
            || (self.nav_press_outgoing_item.is_some()
                && self.nav_press_outgoing_elapsed_ms
                    < self.scaled_animation_duration(NAV_RAIL_PRESS_MS))
            || (self.rail_expanded_target && self.rail_expand_progress < 0.999)
            || (!self.rail_expanded_target && self.rail_expand_progress > 0.001)
            || (!self.rail_expanded_target
                && self.context_menu.is_none()
                && self.active_tile_drag.is_none()
                && self.active_group_drag.is_none()
                && (self.hovered_rail_item.is_some()
                    || self
                        .geometry()
                        .rail_layout
                        .collapsed_contains(self.pointer_x, self.pointer_y)))
            || (self.rail_hover_dwell_ms > 0 && self.rail_hover_dwell_ms < 180)
            || smooth_scroll_is_active(
                self.start_tree_scroll_dip,
                self.start_tree_scroll_target_dip,
            )
            || (self.start_tree_scrollbar_opacity > 0.001
                && self.start_tree_scrollbar_opacity < 0.999)
            || (self.start_tree_hovered && self.start_tree_scrollbar_opacity < 0.999)
            || (!self.start_tree_hovered && self.start_tree_scrollbar_opacity > 0.001)
            || (self.animation_scale() > 0.0
                && self.start_tree_hover_visual_row != self.hovered_start_tree_row)
            || (self.start_tree_hover_visual_row.is_some()
                && self.start_tree_hover_elapsed_ms
                    < self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS))
            || self.start_tree_hover_outgoing_row.is_some()
            || smooth_scroll_is_active(self.list_scroll_dip, self.list_scroll_target_dip)
    }

    /// Earliest sparse wake-up that starts a live-tile swap or a scrollbar fade
    /// while no continuous-frame animation is currently running.
    #[must_use]
    pub fn next_sparse_wake_ms(&self) -> Option<u32> {
        if self.needs_continuous_frames() {
            return None;
        }
        let mut wake = None;
        let scale = self.animation_scale();
        if scale > 0.0 && !self.live_tile_phases.is_empty() {
            let phases: Vec<Option<u32>> = self.live_tile_phases.values().copied().collect();
            let clock = (self.live_clock_ms as f64 * f64::from(scale)) as u64;
            let transition = self.scaled_animation_duration(LIVE_TILE_TRANSITION_MS);
            if let Some(delay_scaled) = live_tile_next_wake_ms(&phases, clock, transition) {
                if delay_scaled == 0 {
                    return Some(0);
                }
                let real_delay = ((f64::from(delay_scaled) / f64::from(scale)).ceil() as u64)
                    .saturating_add(1)
                    .min(u64::from(u32::MAX)) as u32;
                wake = Some(wake.map_or(real_delay, |current: u32| current.min(real_delay)));
            }
        }

        let fade_start = bicktop_core::tile_ui::SCROLLBAR_IDLE_FADE_MS;
        let fade_end = fade_start + bicktop_core::tile_ui::SCROLLBAR_FADE_DURATION_MS;
        let canvas_active =
            self.canvas_scrollbar_hovered || self.dragging_canvas_scrollbar.is_some();
        if !canvas_active
            && self.canvas_scrollbar_geometry().is_some()
            && self.scrollbar_idle_ms <= fade_start
        {
            let delay = (fade_start - self.scrollbar_idle_ms).saturating_add(1);
            wake = Some(wake.map_or(delay, |current: u32| current.min(delay)));
        }
        let dragging = self.folder_scrollbar_dragging_key();
        for (key, idle) in &self.folder_scrollbar_idle_ms {
            let active = self.folder_scrollbar_hovered_key.as_deref() == Some(key.as_str())
                || dragging.as_deref() == Some(key.as_str());
            if active || *idle >= fade_end {
                continue;
            }
            if *idle <= fade_start {
                let delay = (fade_start - *idle).saturating_add(1);
                wake = Some(wake.map_or(delay, |current: u32| current.min(delay)));
            }
        }
        if let Some(delay) = self.context_menu_hover_wake_ms() {
            wake = Some(wake.map_or(delay, |current: u32| current.min(delay)));
        }
        wake
    }

    #[must_use]
    pub fn has_pointer_gesture(&self) -> bool {
        self.dragging_canvas_scrollbar.is_some()
            || self.is_folder_scrollbar_dragging()
            || self.pressed.is_some()
            || self.pressed_folder_child.is_some()
            || self.active_folder_child_drag.is_some()
            || self.pressed_start_tree_drag.is_some()
            || self.active_start_tree_drag.is_some()
            || self.pressed_rail_item.is_some()
            || self.pressed_search_row.is_some()
            || self.pressed_power_row.is_some()
            || self.pressed_account_row.is_some()
            || self.pressed_start_tree_row.is_some()
            || self.pressed_list_tile.is_some()
            || self.active_tile_drag.is_some()
            || self.active_group_drag.is_some()
    }

    #[must_use]
    pub fn is_tile_dragging(&self) -> bool {
        self.active_tile_drag.is_some()
    }

    #[must_use]
    pub fn is_group_dragging(&self) -> bool {
        self.active_group_drag.is_some()
    }

    #[must_use]
    pub fn animation_active(&self) -> bool {
        self.animation_kind != AnimationKind::None
            && if self.animation_duration_secs > 0.0 {
                self.animation_elapsed_secs < self.animation_duration_secs
            } else {
                self.animation_elapsed_ms < self.animation_duration_ms
            }
    }

    #[must_use]
    pub fn animation_progress(&self) -> f32 {
        if self.animation_duration_secs > 0.0 {
            return (self.animation_elapsed_secs / self.animation_duration_secs).clamp(0.0, 1.0)
                as f32;
        }
        if self.animation_duration_ms == 0 {
            return 1.0;
        }
        (self.animation_elapsed_ms as f32 / self.animation_duration_ms as f32).clamp(0.0, 1.0)
    }
}
