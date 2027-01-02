use super::*;

impl App {
    pub fn clamp_scroll(&mut self) {
        let maximum = self.geometry().grid.max_scroll_dip(&self.tile_board);
        if !self.scroll_dip.is_finite() {
            self.scroll_dip = 0.0;
        }
        if !self.scroll_target_dip.is_finite() {
            self.scroll_target_dip = self.scroll_dip;
        }
        self.scroll_dip = self.scroll_dip.clamp(0.0, maximum);
        self.scroll_target_dip = self.scroll_target_dip.clamp(0.0, maximum);

        let search_max = self.search_max_scroll_dip();
        self.search_scroll_dip = if self.search_scroll_dip.is_finite() {
            self.search_scroll_dip.clamp(0.0, search_max)
        } else {
            0.0
        };
        let list_max = self.list_max_scroll_dip();
        if !self.list_scroll_dip.is_finite() {
            self.list_scroll_dip = 0.0;
        }
        if !self.list_scroll_target_dip.is_finite() {
            self.list_scroll_target_dip = self.list_scroll_dip;
        }
        self.list_scroll_dip = self.list_scroll_dip.clamp(0.0, list_max);
        self.list_scroll_target_dip = self.list_scroll_target_dip.clamp(0.0, list_max);

        let tree_max = self.start_tree_max_scroll_dip();
        if !self.start_tree_scroll_dip.is_finite() {
            self.start_tree_scroll_dip = 0.0;
        }
        if !self.start_tree_scroll_target_dip.is_finite() {
            self.start_tree_scroll_target_dip = self.start_tree_scroll_dip;
        }
        self.start_tree_scroll_dip = self.start_tree_scroll_dip.clamp(0.0, tree_max);
        self.start_tree_scroll_target_dip = self.start_tree_scroll_target_dip.clamp(0.0, tree_max);

        let layouts = self.folder_list_layouts();
        let mut retained = HashSet::with_capacity(layouts.len());
        for (key, layout) in layouts {
            retained.insert(key.clone());
            let visual =
                layout.clamp_scroll(self.folder_list_scroll.get(&key).copied().unwrap_or(0.0));
            let target = layout.clamp_scroll(
                self.folder_list_scroll_targets
                    .get(&key)
                    .copied()
                    .unwrap_or(visual),
            );
            if visual <= 0.01 {
                self.folder_list_scroll.remove(&key);
            } else {
                self.folder_list_scroll.insert(key.clone(), visual);
            }
            if target <= 0.01 {
                self.folder_list_scroll_targets.remove(&key);
            } else {
                self.folder_list_scroll_targets.insert(key, target);
            }
        }
        self.folder_list_scroll
            .retain(|key, _| retained.contains(key));
        self.folder_list_scroll_targets
            .retain(|key, _| retained.contains(key));
    }

    pub(super) fn folder_list_layouts(&self) -> Vec<(String, FolderListLayout)> {
        let geometry = self.geometry();
        let packed = geometry.grid.grouped_layout(&self.tile_board);
        let mut layouts = HashMap::new();
        for placement in &packed.placements {
            let Some(tile) = self.tile_board.tiles.get(placement.tile_index) else {
                continue;
            };
            if !matches!(tile.size, TileSize::Large | TileSize::Wide)
                || tile.kind != TileSourceKind::Folder
            {
                continue;
            }
            let key = folder_snapshot_key(Path::new(&tile.target));
            let Some(snapshot) = self.folder_snapshots.get(&key) else {
                continue;
            };
            layouts.insert(
                key,
                FolderListLayout::new(
                    placement.rect.width,
                    placement.rect.height,
                    snapshot.entries.len(),
                ),
            );
        }
        let mut layouts: Vec<_> = layouts.into_iter().collect();
        layouts.sort_by(|left, right| left.0.cmp(&right.0));
        layouts
    }

    pub(super) fn folder_scrollbar_dragging_key(&self) -> Option<String> {
        let drag = self.dragging_folder_scrollbar?;
        if !self.folder_preview_input_enabled(drag.tile_index) {
            return None;
        }
        let tile = self.tile_board.tiles.get(drag.tile_index)?;
        (matches!(tile.size, TileSize::Large | TileSize::Wide)
            && tile.kind == TileSourceKind::Folder)
            .then(|| folder_snapshot_key(Path::new(&tile.target)))
    }

    pub(super) fn folder_scrollbar_key_has_stable_preview(&self, key: &str) -> bool {
        self.tile_board
            .tiles
            .iter()
            .enumerate()
            .any(|(index, tile)| {
                tile.kind == TileSourceKind::Folder
                    && matches!(tile.size, TileSize::Large | TileSize::Wide)
                    && folder_snapshot_key(Path::new(&tile.target)) == key
                    && self.folder_preview_input_enabled(index)
            })
    }

    pub(super) fn sync_folder_scrollbar_interaction_state(&mut self) -> bool {
        let drag_invalid = self
            .dragging_folder_scrollbar
            .is_some_and(|drag| !self.folder_preview_input_enabled(drag.tile_index));
        if drag_invalid {
            self.dragging_folder_scrollbar = None;
            self.folder_scrollbar_hovered_key = None;
            return true;
        }
        let hover_invalid = self
            .folder_scrollbar_hovered_key
            .as_deref()
            .is_some_and(|key| !self.folder_scrollbar_key_has_stable_preview(key));
        if hover_invalid {
            self.folder_scrollbar_hovered_key = None;
            return true;
        }
        false
    }

    pub(super) fn reset_canvas_motion_state(&mut self, replay_reveal: bool, reset_scroll: bool) {
        let tile_ids: Vec<String> = self
            .tile_board
            .tiles
            .iter()
            .map(|tile| tile.id.clone())
            .collect();
        let scale = self.animation_scale();
        self.tile_reveal = if replay_reveal {
            TileRevealState::new_with_mode(&tile_ids, scale, self.settings.tile_reveal_mode)
        } else {
            TileRevealState::finished(&tile_ids, scale)
        };
        self.hover_elapsed_ms = 0;
        self.hover_visual_tile = self.hovered;
        self.hover_outgoing_tile = None;
        self.hover_outgoing_elapsed_ms = 0;
        self.hover_outgoing_start_opacity = 0.0;
        self.rebound = None;
        self.pressed = None;
        if reset_scroll {
            self.scroll_dip = 0.0;
            self.scroll_target_dip = 0.0;
            self.folder_list_scroll.clear();
            self.folder_list_scroll_targets.clear();
        } else {
            self.clamp_scroll();
            self.scroll_dip = self.scroll_target_dip;
            let layouts = self.folder_list_layouts();
            for (key, layout) in layouts {
                let target = layout.clamp_scroll(
                    self.folder_list_scroll_targets
                        .get(&key)
                        .copied()
                        .unwrap_or(0.0),
                );
                self.folder_list_scroll_targets.insert(key.clone(), target);
                self.folder_list_scroll.insert(key, target);
            }
        }
        let canvas_overflow = self.canvas_scrollbar_geometry().is_some();
        self.scrollbar_idle_ms = if canvas_overflow {
            0
        } else {
            SCROLLBAR_HIDDEN_IDLE_MS
        };
        self.canvas_scrollbar_had_overflow = canvas_overflow;
        self.canvas_scrollbar_hovered = false;
        self.dragging_canvas_scrollbar = None;
        self.folder_scrollbar_hovered_key = None;
        self.folder_scrollbar_idle_ms.clear();
        self.dragging_folder_scrollbar = None;
        self.live_tile_phases.clear();
        self.size_transition = None;
    }

    pub(super) fn reset_scrollbar_idle(&mut self, folder_key: Option<&str>) {
        if let Some(key) = folder_key {
            self.folder_scrollbar_idle_ms.insert(key.to_owned(), 0);
        } else {
            self.scrollbar_idle_ms = 0;
        }
    }

    pub(super) fn update_canvas_scrollbar_drag(&mut self, y: i32) -> bool {
        let Some(drag) = self.dragging_canvas_scrollbar else {
            return false;
        };
        let Some(geometry) = self.canvas_scrollbar_geometry() else {
            return false;
        };
        let next = geometry.scroll_from_pointer_y(y as f32, drag.grab_offset_px);
        let changed =
            (next - self.scroll_dip).abs() > 0.01 || (next - self.scroll_target_dip).abs() > 0.01;
        self.scroll_dip = next;
        self.scroll_target_dip = next;
        self.scrollbar_idle_ms = 0;
        if changed {
            self.refresh_visible_folder_snapshots();
        }
        changed
    }

    pub(super) fn begin_canvas_scrollbar_drag(&mut self, x: i32, y: i32) -> bool {
        let Some(geometry) = self.canvas_scrollbar_geometry() else {
            return false;
        };
        if !geometry.hit_test(x as f32, y as f32) {
            return false;
        }
        let thumb_top = geometry.thumb_top_px(self.scroll_dip);
        let thumb_height = geometry.thumb_height_px();
        let grab_offset_px = if y as f32 >= thumb_top && y as f32 <= thumb_top + thumb_height {
            y as f32 - thumb_top
        } else {
            thumb_height * 0.5
        };
        let next = geometry.scroll_from_pointer_y(y as f32, grab_offset_px);
        self.scroll_dip = next;
        self.scroll_target_dip = next;
        self.scrollbar_idle_ms = 0;
        self.canvas_scrollbar_hovered = true;
        self.dragging_canvas_scrollbar = Some(CanvasScrollbarDrag { grab_offset_px });
        self.pressed = None;
        self.rebound = None;
        self.refresh_visible_folder_snapshots();
        true
    }
}
