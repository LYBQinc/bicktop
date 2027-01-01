use super::*;

impl App {
    /// Rebuilds the visible icon request set from the current packed canvas.
    /// The request list is bounded by the viewport plus the folder prefetch
    /// margin; off-screen and stale requests are cancelled by `IconService`.
    pub fn sync_visible_icons(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        let requests = self.visible_icon_requests();
        self.icons.sync_visible(requests);
    }

    #[must_use]
    pub fn list_geometry(&self) -> ListViewGeometry {
        let bounds = self.geometry().list_bounds;
        ListViewGeometry::new(
            PixelBounds {
                left: bounds.left as f32,
                top: bounds.top as f32,
                right: bounds.right as f32,
                bottom: bounds.bottom as f32,
            },
            self.geometry().scale,
            &self.list_model,
        )
    }

    pub(super) fn visible_list_tile_indices(&self) -> Vec<usize> {
        let geometry = self.list_geometry();
        let margin = FOLDER_PREFETCH_MARGIN_DIP;
        let mut visible = visible_list_tile_indices(
            &geometry.layout,
            geometry.viewport_height_dip,
            self.list_scroll_dip,
            margin,
        );
        visible.extend(visible_list_tile_indices(
            &geometry.layout,
            geometry.viewport_height_dip,
            self.list_scroll_target_dip,
            margin,
        ));
        visible.sort_unstable();
        visible.dedup();
        visible
    }

    pub(super) fn visible_icon_requests(&self) -> Vec<IconRequestSpec> {
        if self.view_mode == ViewMode::List {
            let mut list_reqs: Vec<IconRequestSpec> = self
                .visible_list_tile_indices()
                .into_iter()
                .filter_map(|index| self.list_item_info(index))
                .map(|(_, target, kind, _)| {
                    IconRequestSpec::new(
                        &target,
                        kind,
                        icon_pixel_bucket(bicktop_core::NAV_LIST_ICON_DIP, self.scale),
                    )
                })
                .collect();
            self.append_sys_search_icon_requests(&mut list_reqs);
            return list_reqs;
        }
        let geometry = self.geometry();
        let grid = geometry.grid;
        let layout = grid.grouped_layout(&self.tile_board);
        let mut visible = visible_tile_indices(
            &layout.placements,
            self.scroll_dip,
            0.0,
            grid.viewport_height_dip(),
            FOLDER_PREFETCH_MARGIN_DIP,
        );
        visible.extend(visible_tile_indices(
            &layout.placements,
            self.scroll_target_dip,
            0.0,
            grid.viewport_height_dip(),
            FOLDER_PREFETCH_MARGIN_DIP,
        ));
        visible.sort_unstable();
        visible.dedup();
        let global_icon_scale = self.settings.icon_scale;
        let mut requests = Vec::with_capacity(visible.len() * 3);
        let mut push = |target: &str, kind: TileSourceKind, display_dip: f32| {
            requests.push(IconRequestSpec::new(
                target,
                kind,
                icon_pixel_bucket(display_dip, self.scale),
            ));
        };
        for index in visible {
            let Some(tile) = self.tile_board.tiles.get(index) else {
                continue;
            };
            let tile_icon_scale = (global_icon_scale * tile.icon_scale_factor()).clamp(0.30, 3.0);
            let icon_target = tile.custom_icon_path.as_deref().unwrap_or(&tile.target);
            let icon_kind = if tile.custom_icon_path.is_some() {
                TileSourceKind::File
            } else {
                tile.kind
            };
            if tile.kind == TileSourceKind::TileFolder {
                let is_expanded = self.expanded_tile_folder.as_deref() == Some(tile.id.as_str());
                let limit = if is_expanded {
                    tile.folder_children.len()
                } else {
                    9
                };
                for child in tile.folder_children.iter().take(limit) {
                    let c_target = child.custom_icon_path.as_deref().unwrap_or(&child.target);
                    let c_kind = if child.custom_icon_path.is_some() {
                        TileSourceKind::File
                    } else {
                        child.kind
                    };
                    push(
                        c_target,
                        c_kind,
                        if is_expanded {
                            MEDIUM_ICON_DIP
                        } else {
                            MEDIUM_FOLDER_ITEM_ICON_DIP
                        },
                    );
                }
                continue;
            }
            match tile.size {
                TileSize::Small => push(icon_target, icon_kind, SMALL_ICON_DIP * tile_icon_scale),
                TileSize::Medium if tile.kind == TileSourceKind::Folder => {
                    // The folder's own icon supplies the tile accent while the
                    // four preview cells use real child icons.
                    push(icon_target, icon_kind, MEDIUM_ICON_DIP * tile_icon_scale);
                    if let Some(snapshot) = self
                        .folder_snapshots
                        .get(&folder_snapshot_key(Path::new(&tile.target)))
                    {
                        for entry in snapshot.entries.iter().take(MEDIUM_FOLDER_PREVIEW_COUNT) {
                            let target = entry.path.to_string_lossy();
                            push(&target, entry.kind, MEDIUM_FOLDER_ITEM_ICON_DIP);
                        }
                    }
                }
                TileSize::Medium => push(icon_target, icon_kind, MEDIUM_ICON_DIP * tile_icon_scale),
                TileSize::Wide if tile.kind == TileSourceKind::Folder => {
                    push(&tile.target, tile.kind, MEDIUM_ICON_DIP);
                    let Some(placement) = layout
                        .placements
                        .iter()
                        .find(|placement| placement.tile_index == index)
                    else {
                        continue;
                    };
                    let key = folder_snapshot_key(Path::new(&tile.target));
                    if let Some(snapshot) = self.folder_snapshots.get(&key) {
                        let list_layout = FolderListLayout::new(
                            placement.rect.width,
                            placement.rect.height,
                            snapshot.entries.len(),
                        );
                        let scroll = list_layout.clamp_scroll(
                            self.folder_list_scroll.get(&key).copied().unwrap_or(0.0),
                        );
                        let target_scroll = list_layout.clamp_scroll(
                            self.folder_list_scroll_targets
                                .get(&key)
                                .copied()
                                .unwrap_or(scroll),
                        );
                        let mut rows = HashSet::new();
                        for position in [scroll, target_scroll] {
                            let visible_rows = list_layout.visible_rows(position);
                            let start = visible_rows.start.saturating_sub(2);
                            let end = (visible_rows.end + 2).min(snapshot.entries.len());
                            rows.extend(start..end);
                        }
                        let mut rows: Vec<_> = rows.into_iter().collect();
                        rows.sort_unstable();
                        for row in rows {
                            let entry = &snapshot.entries[row];
                            let target = entry.path.to_string_lossy();
                            push(&target, entry.kind, LARGE_FOLDER_ITEM_ICON_DIP);
                        }
                    }
                }
                TileSize::Wide => push(icon_target, icon_kind, WIDE_ICON_DIP * tile_icon_scale),
                TileSize::Large if tile.kind == TileSourceKind::Folder => {
                    push(&tile.target, tile.kind, LARGE_HEADER_ICON_DIP);
                    push(&tile.target, tile.kind, LARGE_ICON_DIP);
                    let Some(placement) = layout
                        .placements
                        .iter()
                        .find(|placement| placement.tile_index == index)
                    else {
                        continue;
                    };
                    let key = folder_snapshot_key(Path::new(&tile.target));
                    if let Some(snapshot) = self.folder_snapshots.get(&key) {
                        let list_layout = FolderListLayout::new(
                            placement.rect.width,
                            placement.rect.height,
                            snapshot.entries.len(),
                        );
                        let scroll = list_layout.clamp_scroll(
                            self.folder_list_scroll.get(&key).copied().unwrap_or(0.0),
                        );
                        let target_scroll = list_layout.clamp_scroll(
                            self.folder_list_scroll_targets
                                .get(&key)
                                .copied()
                                .unwrap_or(scroll),
                        );
                        let mut rows = HashSet::new();
                        for position in [scroll, target_scroll] {
                            let visible_rows = list_layout.visible_rows(position);
                            let start = visible_rows.start.saturating_sub(2);
                            let end = (visible_rows.end + 2).min(snapshot.entries.len());
                            rows.extend(start..end);
                        }
                        let mut rows: Vec<_> = rows.into_iter().collect();
                        rows.sort_unstable();
                        for row in rows {
                            let entry = &snapshot.entries[row];
                            let target = entry.path.to_string_lossy();
                            push(&target, entry.kind, LARGE_FOLDER_ITEM_ICON_DIP);
                        }
                    }
                }
                TileSize::Large => {
                    push(icon_target, icon_kind, LARGE_HEADER_ICON_DIP);
                    push(icon_target, icon_kind, LARGE_ICON_DIP * tile_icon_scale);
                }
                TileSize::Custom { cols, rows } => {
                    let min_span = cols.min(rows);
                    if min_span <= 1 {
                        push(icon_target, icon_kind, SMALL_ICON_DIP * tile_icon_scale);
                    } else if min_span >= 4 {
                        push(icon_target, icon_kind, LARGE_HEADER_ICON_DIP);
                        push(icon_target, icon_kind, LARGE_ICON_DIP * tile_icon_scale);
                    } else {
                        push(icon_target, icon_kind, MEDIUM_ICON_DIP * tile_icon_scale);
                    }
                }
            }
        }
        self.append_start_tree_icon_requests(&mut requests);
        self.append_sys_search_icon_requests(&mut requests);
        requests
    }

    fn append_start_tree_icon_requests(&self, requests: &mut Vec<IconRequestSpec>) {
        if self.view_mode != ViewMode::Tiles || self.start_app_tree.is_empty() {
            return;
        }
        let geometry = self.geometry();
        let Some(bounds) = geometry.start_app_tree_bounds else {
            return;
        };
        let scale = geometry.scale.max(0.1);
        let view_h_dip = (bounds.bottom - bounds.top).max(0) as f32 / scale;
        let scroll_min = self
            .start_tree_scroll_dip
            .min(self.start_tree_scroll_target_dip)
            .max(0.0);
        let scroll_max = self
            .start_tree_scroll_dip
            .max(self.start_tree_scroll_target_dip)
            .max(0.0);
        let min_y = scroll_min - 240.0;
        let max_y = scroll_max + view_h_dip + 240.0;
        let bucket = icon_pixel_bucket(24.0, self.scale);
        let (rows, _) = self.start_tree_rows();
        for row in rows {
            if row.y_dip + row.height_dip < min_y || row.y_dip > max_y {
                continue;
            }
            if let StartAppRowKind::App { item, .. } = row.kind {
                requests.push(IconRequestSpec::new(&item.target, item.kind, bucket));
            }
        }
    }

    /// Smooth [0..1] opacity multiplier for Liquid Glass tile lenses when a
    /// Start Menu flyout (`Account`, `Power`, `Search`) opens or closes.
    #[must_use]
    pub fn tile_glass_alpha(&self) -> f32 {
        let alpha = if self.nav_panel.is_open() {
            1.0 - bicktop_core::nav_panel_enter_opacity(
                self.nav_panel_elapsed_ms,
                self.nav_panel_duration_ms,
            )
        } else if self.closing_nav_panel.is_some() {
            1.0 - bicktop_core::nav_panel_exit_opacity(
                self.nav_panel_elapsed_ms,
                self.nav_panel_duration_ms,
            )
        } else {
            1.0
        };
        alpha.clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn compositor_motion_active(&self) -> bool {
        self.compositor_motion_active
    }

    #[cfg(test)]
    pub(super) fn advance_animation_timelines(&mut self, raw_delta_ms: u32) -> bool {
        self.advance_animation_timelines_inner(f64::from(raw_delta_ms) / 1000.0, raw_delta_ms, None)
    }

    pub(super) fn consume_raw_clock_secs(&mut self, now: Instant) -> (f64, u32) {
        let Some(previous) = self.last_raw_clock_update else {
            self.last_raw_clock_update = Some(now);
            return (0.0, 0);
        };
        let dt_secs = now.saturating_duration_since(previous).as_secs_f64();
        self.last_raw_clock_update = Some(now);
        let total_ms = (self.raw_clock_remainder_secs + dt_secs) * 1000.0;
        let whole_ms = total_ms.floor().clamp(0.0, u32::MAX as f64) as u32;
        self.raw_clock_remainder_secs = ((total_ms - f64::from(whole_ms)) / 1000.0).max(0.0);
        (dt_secs, whole_ms)
    }

    pub(super) fn consume_raw_clock_ms(&mut self, now: Instant) -> u32 {
        self.consume_raw_clock_secs(now).1
    }

    /// Drains finished icon jobs on the UI thread and reconciles the visible
    /// set before the next render when new icons arrived.
    pub fn poll_icon_results(&mut self) -> usize {
        let accepted = self.icons.poll_results();
        if accepted > 0 {
            self.sync_visible_icons();
        }
        accepted
    }

    /// True when only Start open/close window motion is animating and no
    /// internal tile, list, panel, drag, scroll, hover, or toast transition
    /// needs a fresh CPU rasterization.
    #[must_use]
    pub fn is_pure_window_motion(&self) -> bool {
        matches!(
            self.animation_kind,
            AnimationKind::StartOpen | AnimationKind::StartClose
        ) && self.animation_active()
            && self.tile_folder_expand_elapsed_ms >= self.tile_folder_expand_duration_ms
            && !self.needs_icon_animation()
            && self.pressed.is_none()
            && self.pressed_folder_child.is_none()
            && self.active_folder_child_drag.is_none()
            && self.pressed_start_tree_drag.is_none()
            && self.active_start_tree_drag.is_none()
            && self.active_tile_drag.is_none()
            && self.active_group_drag.is_none()
            && self.tile_drag_settle.is_none()
            && self
                .size_transition
                .as_ref()
                .is_none_or(SizeTransitionState::is_finished)
            && !self.tile_reveal.is_active()
            && !self.hover_animation_running()
            && !(self.animation_scale() > 0.0 && self.hover_visual_tile != self.hovered)
            && self.rebound.is_none()
            && !smooth_scroll_is_active(self.scroll_dip, self.scroll_target_dip)
            && !self.folder_list_scroll.iter().any(|(key, scroll)| {
                smooth_scroll_is_active(
                    *scroll,
                    self.folder_list_scroll_targets
                        .get(key)
                        .copied()
                        .unwrap_or(0.0),
                )
            })
            && !self.canvas_scrollbar_fading()
            && !self.folder_scrollbar_fading()
            && !self.wallpaper.is_transitioning()
            && self.status_text.is_empty()
            && !self.visible_live_tile_animating()
            && !self
                .context_menu
                .as_ref()
                .is_some_and(|menu| menu.age_ms < self.scaled_animation_duration(150))
            && self.closing_context_menu.is_none()
            && !(self.animation_scale() > 0.0
                && (self.nav_hover_visual_item != self.hovered_rail_item
                    || self.nav_press_visual_item != self.pressed_rail_item))
            && self.previous_view.is_none()
            && self.closing_nav_panel.is_none()
            && !(self.nav_panel.is_open() && self.nav_panel_elapsed_ms < self.nav_panel_duration_ms)
            && !self.search_panel_height_animation_active()
            && !(self.nav_hover_visual_item.is_some()
                && self.nav_hover_elapsed_ms < self.scaled_animation_duration(NAV_RAIL_HOVER_MS))
            && !(self.nav_hover_outgoing_item.is_some()
                && self.nav_hover_outgoing_elapsed_ms
                    < self.scaled_animation_duration(NAV_RAIL_HOVER_MS))
            && !(self.nav_press_visual_item.is_some()
                && self.nav_press_elapsed_ms < self.scaled_animation_duration(NAV_RAIL_PRESS_MS))
            && !(self.nav_press_outgoing_item.is_some()
                && self.nav_press_outgoing_elapsed_ms
                    < self.scaled_animation_duration(NAV_RAIL_PRESS_MS))
            && !smooth_scroll_is_active(
                self.start_tree_scroll_dip,
                self.start_tree_scroll_target_dip,
            )
            && !(self.start_tree_hovered && self.start_tree_scrollbar_opacity < 0.999)
            && !(!self.start_tree_hovered && self.start_tree_scrollbar_opacity > 0.001)
            && !(self.animation_scale() > 0.0
                && self.start_tree_hover_visual_row != self.hovered_start_tree_row)
            && !(self.start_tree_hover_visual_row.is_some()
                && self.start_tree_hover_elapsed_ms
                    < self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS))
            && self.start_tree_hover_outgoing_row.is_none()
            && !smooth_scroll_is_active(self.list_scroll_dip, self.list_scroll_target_dip)
    }

    #[must_use]
    pub fn needs_icon_animation(&self) -> bool {
        self.icons.has_pending() && self.icons.animations_enabled()
    }

    pub fn refresh_animation_preference(&mut self) {
        let enabled = system_animations_enabled();
        self.system_animations_enabled = enabled;
        self.icons.set_animations_enabled(enabled);
        self.reset_canvas_motion_state(true, false);
        self.clamp_scroll();
        self.refresh_visible_folder_snapshots();
    }

    #[must_use]
    pub fn geometry(&self) -> UiGeometry {
        let mut geometry = geometry::compute_geometry_full(
            (self.width, self.height),
            self.scale,
            self.settings.group_units,
            self.settings.tile_scale,
            self.settings.tile_gap_dip,
            self.settings.group_gap_dip,
            (self.work_area_bottom, self.work_area_height),
            self.run_mode,
            &self.settings.left_rail,
            self.rail_expand_progress,
            self.view_mode,
        );
        geometry.resize_search_panel(self.search_panel_height_dip);
        geometry
    }

    #[must_use]
    pub fn animation_scale(&self) -> f32 {
        self.settings
            .animation_time_scale(self.system_animations_enabled)
    }

    #[must_use]
    pub fn pressed_tile_id(&self) -> Option<&str> {
        self.pressed.as_ref().map(|press| press.tile_id.as_str())
    }

    #[must_use]
    pub fn pressed_tile_elapsed_ms(&self) -> u32 {
        self.pressed.as_ref().map_or(0, |press| press.elapsed_ms)
    }

    #[must_use]
    pub fn hover_progress(&self) -> f32 {
        hover_reveal_progress(
            self.hover_elapsed_ms,
            self.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS),
        )
    }

    #[must_use]
    pub fn canvas_scrollbar_geometry(&self) -> Option<CanvasScrollbarGeometry> {
        if self.view_mode != ViewMode::Tiles {
            return None;
        }
        let geometry = self.geometry();
        let content = geometry.grid.content_height_dip(&self.tile_board);
        canvas_scrollbar_geometry(&geometry.grid, content)
    }

    #[must_use]
    pub fn canvas_scrollbar_opacity(&self) -> f32 {
        scrollbar_opacity(
            self.scrollbar_idle_ms,
            self.canvas_scrollbar_hovered || self.dragging_canvas_scrollbar.is_some(),
        )
    }

    #[must_use]
    pub fn folder_scrollbar_opacity(&self, key: &str) -> f32 {
        let active = self.folder_scrollbar_hovered_key.as_deref() == Some(key)
            || self.folder_scrollbar_dragging_key().as_deref() == Some(key);
        scrollbar_opacity(
            self.folder_scrollbar_idle_ms
                .get(key)
                .copied()
                .unwrap_or(SCROLLBAR_HIDDEN_IDLE_MS),
            active,
        )
    }

    #[must_use]
    pub fn live_visual_for_tile(&self, tile_id: &str) -> LiveTileVisual {
        let scale = self.animation_scale();
        let clock_ms = (self.live_clock_ms as f64 * f64::from(scale.max(0.0))) as u64;
        let phase = self.live_tile_phases.get(tile_id).copied().flatten();
        live_tile_visual(
            phase,
            clock_ms,
            self.scaled_animation_duration(LIVE_TILE_TRANSITION_MS),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_clock_preserves_sub_millisecond_remainders() {
        let mut app = crate::app::tests::test_app_with_board(TileBoard::default());
        app.system_animations_enabled = true;
        app.begin_animation(AnimationKind::StartOpen, 260);
        let base = Instant::now();
        app.last_raw_clock_update = Some(base);
        // Five 600 us ticks total 3.0 ms; dropping remainders would record 0 ms.
        for step in 1..=5 {
            let _ = app.advance_animation_at(base + std::time::Duration::from_micros(600 * step));
        }
        assert_eq!(app.animation_elapsed_ms, 3);
    }
}
