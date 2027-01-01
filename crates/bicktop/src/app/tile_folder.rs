use super::*;

pub(super) const TILE_FOLDER_EXPAND_MS: u32 = 220;

impl App {
    #[must_use]
    pub fn tile_folder_expand_progress(&self) -> f32 {
        if self.tile_folder_expand_duration_ms == 0 {
            return 1.0;
        }
        bicktop_core::Easing::EaseOutCubic.apply_clamped(
            self.tile_folder_expand_elapsed_ms as f32 / self.tile_folder_expand_duration_ms as f32,
        )
    }

    /// Computes the active grouped tile layout with any expanded Win10 tile
    /// folder drawer applied, so rendering and pointer hit-testing always share
    /// the exact pushed-down coordinates.
    #[must_use]
    pub fn active_grouped_layout(&self) -> bicktop_core::GroupedLayout {
        let grid = self.geometry().grid;
        let mut layout = grid.grouped_layout(&self.tile_board);
        if let Some(folder_id) = self.expanded_tile_folder.as_deref() {
            bicktop_core::apply_expanded_tile_folder(
                &mut layout,
                &self.tile_board,
                folder_id,
                self.tile_folder_expand_progress(),
                grid.tile_gap_dip,
            );
        }
        layout
    }

    pub(super) fn toggle_tile_folder(&mut self, folder_id: &str) -> bool {
        let exists = self
            .tile_board
            .tiles
            .iter()
            .any(|t| t.id == folder_id && t.kind == TileSourceKind::TileFolder);
        if !exists {
            return false;
        }
        if self.expanded_tile_folder.as_deref() == Some(folder_id) {
            self.expanded_tile_folder = None;
            self.tile_folder_expand_elapsed_ms = 0;
            self.tile_folder_expand_duration_ms = 0;
        } else {
            self.expanded_tile_folder = Some(folder_id.to_owned());
            let dur = self.scaled_animation_duration(TILE_FOLDER_EXPAND_MS);
            self.tile_folder_expand_duration_ms = dur;
            self.tile_folder_expand_elapsed_ms = if dur == 0 { dur } else { 0 };
        }
        self.refresh_visible_folder_snapshots();
        self.sync_visible_icons();
        true
    }

    pub(super) fn collapse_tile_folder(&mut self) -> bool {
        self.pressed_folder_child = None;
        if self.active_folder_child_drag.take().is_some() {
            self.clear_regular_status();
        }
        if self.expanded_tile_folder.take().is_some() {
            self.tile_folder_expand_elapsed_ms = 0;
            self.tile_folder_expand_duration_ms = 0;
            true
        } else {
            false
        }
    }

    pub(super) fn dissolve_tile_folder(&mut self, folder_id: &str) -> bool {
        self.push_undo_snapshot();
        if self.tile_board.dissolve_tile_folder(folder_id) {
            if self.expanded_tile_folder.as_deref() == Some(folder_id) {
                let _ = self.collapse_tile_folder();
            }
            self.selection.retain_valid(self.tile_board.tiles.len());
            self.tiles_pending = true;
            self.refresh_visible_folder_snapshots();
            self.sync_visible_icons();
            self.status_text = "已解散磁贴文件夹（Ctrl+Z 撤销）".to_owned();
            self.status_is_error = false;
            true
        } else {
            false
        }
    }

    pub(super) fn create_empty_tile_folder(&mut self) -> bool {
        self.push_undo_snapshot();
        let group_id = bicktop_core::DESKTOP_GROUP_ID.to_owned();
        let id = self.tile_board.create_empty_tile_folder(&group_id);
        self.tiles_pending = true;
        if let Some(index) = self.tile_board.tiles.iter().position(|t| t.id == id) {
            let _ = self.begin_rename_tile(index);
        }
        true
    }

    pub(super) fn extract_folder_child(&mut self, folder_id: &str, child_index: usize) -> bool {
        self.push_undo_snapshot();
        if self
            .tile_board
            .extract_child_from_folder(folder_id, child_index)
        {
            let still_folder = self
                .tile_board
                .tiles
                .iter()
                .any(|t| t.id == folder_id && t.kind == TileSourceKind::TileFolder);
            if !still_folder && self.expanded_tile_folder.as_deref() == Some(folder_id) {
                let _ = self.collapse_tile_folder();
            }
            self.selection.retain_valid(self.tile_board.tiles.len());
            self.tiles_pending = true;
            self.sync_visible_icons();
            self.status_text = "已移出文件夹（Ctrl+Z 撤销）".to_owned();
            self.status_is_error = false;
            true
        } else {
            false
        }
    }

    pub(super) fn open_folder_child(&mut self, folder_id: &str, child_index: usize) -> bool {
        let Some(target) = self
            .tile_board
            .tiles
            .iter()
            .find(|t| t.id == folder_id && t.kind == TileSourceKind::TileFolder)
            .and_then(|f| f.folder_children.get(child_index))
            .map(|c| c.target.clone())
        else {
            return false;
        };
        if let Err(error) = self.shell_execute("open", &target, None) {
            self.status_text = format!("无法打开：{error}");
            self.status_is_error = true;
            return false;
        }
        if self.run_mode == RunMode::Start && !self.import_mode {
            self.start_hide_requested = true;
        }
        true
    }

    pub(super) fn begin_folder_child_drag_from_press(&mut self) -> bool {
        let Some(press) = self.pressed_folder_child.take() else {
            return false;
        };
        if self.expanded_tile_folder.as_deref() != Some(press.folder_id.as_str()) {
            return false;
        }
        let grid = self.geometry().grid;
        let layout = self.active_grouped_layout();
        let Some(drawer) = layout.expanded_folder else {
            return false;
        };
        if drawer.folder_tile_id != press.folder_id {
            return false;
        }
        let Some(placement) = drawer
            .child_placements
            .iter()
            .find(|p| p.tile_index == press.child_index)
        else {
            return false;
        };
        let scale = grid.scale.max(0.1);
        let pointer_content_dip = (
            (self.pointer_x as f32 - grid.grid_left) / scale,
            (self.pointer_y as f32 - grid.grid_top) / scale + self.scroll_dip,
        );
        let grab_offset_dip = (
            pointer_content_dip.0 - placement.rect.x,
            pointer_content_dip.1 - placement.rect.y,
        );
        self.active_folder_child_drag = Some(ActiveFolderChildDrag {
            folder_id: press.folder_id,
            source_child_index: press.child_index,
            pointer_content_dip,
            grab_offset_dip,
            size_dip: (placement.rect.width, placement.rect.height),
            drop_slot_index: Some(press.child_index),
        });
        self.hovered = None;
        self.hovered_group_header = None;
        self.hovered_folder_row = None;
        if !self.hwnd.0.is_null() {
            // SAFETY: self.hwnd is live on this UI thread while dragging.
            let _ = unsafe { SetCapture(self.hwnd) };
        }
        let _ = self.update_active_folder_child_drag_pointer(self.pointer_x, self.pointer_y);
        true
    }

    pub(super) fn update_active_folder_child_drag_pointer(&mut self, x: i32, y: i32) -> bool {
        self.pointer_x = x;
        self.pointer_y = y;
        let Some(folder_id) = self
            .active_folder_child_drag
            .as_ref()
            .map(|d| d.folder_id.clone())
        else {
            return false;
        };
        let grid = self.geometry().grid;
        let scale = grid.scale.max(0.1);
        let pointer_content_dip = (
            (x as f32 - grid.grid_left) / scale,
            (y as f32 - grid.grid_top) / scale + self.scroll_dip,
        );
        let layout = self.active_grouped_layout();
        let next_slot = layout
            .expanded_folder
            .as_ref()
            .filter(|d| d.folder_tile_id == folder_id)
            .and_then(|drawer| {
                let margin = 8.0_f32;
                let expanded_rect = bicktop_core::GridRect {
                    x: drawer.drawer_rect.x - margin,
                    y: drawer.drawer_rect.y - margin,
                    width: drawer.drawer_rect.width + margin * 2.0,
                    height: drawer.drawer_rect.height + margin * 2.0,
                };
                if !grid_rect_contains(expanded_rect, pointer_content_dip.0, pointer_content_dip.1)
                {
                    return None;
                }
                drawer
                    .child_placements
                    .iter()
                    .min_by(|a, b| {
                        let acx = a.rect.x + a.rect.width * 0.5;
                        let acy = a.rect.y + a.rect.height * 0.5;
                        let bcx = b.rect.x + b.rect.width * 0.5;
                        let bcy = b.rect.y + b.rect.height * 0.5;
                        let ad = (pointer_content_dip.0 - acx).powi(2)
                            + (pointer_content_dip.1 - acy).powi(2);
                        let bd = (pointer_content_dip.0 - bcx).powi(2)
                            + (pointer_content_dip.1 - bcy).powi(2);
                        ad.total_cmp(&bd)
                    })
                    .map(|nearest| nearest.tile_index)
            });

        let Some(drag) = self.active_folder_child_drag.as_mut() else {
            return false;
        };
        drag.pointer_content_dip = pointer_content_dip;
        drag.drop_slot_index = next_slot;
        if next_slot.is_none() {
            self.status_text = "松开以移出文件夹".to_owned();
            self.status_is_error = false;
        } else {
            self.clear_regular_status();
        }
        true
    }

    pub(super) fn finish_active_folder_child_drag(&mut self) -> bool {
        let Some(drag) = self.active_folder_child_drag.take() else {
            return false;
        };
        if !self.hwnd.0.is_null() {
            // SAFETY: Capture was acquired when folder-child drag began.
            let _ = unsafe { ReleaseCapture() };
        }
        self.clear_regular_status();

        if let Some(target_idx) = drag.drop_slot_index {
            if target_idx != drag.source_child_index {
                self.push_undo_snapshot();
                if self.tile_board.reorder_folder_child(
                    &drag.folder_id,
                    drag.source_child_index,
                    target_idx,
                ) {
                    self.tiles_pending = true;
                    self.sync_visible_icons();
                }
            }
            return true;
        }

        // Dropped outside drawer: extract to main tile board near the floating origin.
        let grid = self.geometry().grid;
        let layout = grid.grouped_layout(&self.tile_board);
        let origin_x = drag.pointer_content_dip.0 - drag.grab_offset_dip.0;
        let origin_y = drag.pointer_content_dip.1 - drag.grab_offset_dip.1;
        let drop_cx = origin_x + drag.size_dip.0 * 0.5;
        let drop_cy = origin_y + drag.size_dip.1 * 0.5;
        let stride = (bicktop_core::GRID_UNIT_DIP + grid.tile_gap_dip.clamp(0.0, 16.0)).max(1.0);
        let max_col = layout.columns.saturating_sub(1);

        let target_group = layout
            .groups
            .iter()
            .filter(|g| !g.collapsed)
            .find(|g| {
                drop_cx >= g.header_rect.x
                    && drop_cx <= g.header_rect.x + g.header_rect.width
                    && drop_cy >= g.header_rect.y
                    && drop_cy <= g.content_bottom + stride
            })
            .or_else(|| {
                layout
                    .groups
                    .iter()
                    .filter(|g| !g.collapsed)
                    .min_by(|a, b| {
                        let acx = a.header_rect.x + a.header_rect.width * 0.5;
                        let acy = (a.header_rect.y + a.content_bottom) * 0.5;
                        let bcx = b.header_rect.x + b.header_rect.width * 0.5;
                        let bcy = (b.header_rect.y + b.content_bottom) * 0.5;
                        let ad = (drop_cx - acx).powi(2) + (drop_cy - acy).powi(2);
                        let bd = (drop_cx - bcx).powi(2) + (drop_cy - bcy).powi(2);
                        ad.total_cmp(&bd)
                    })
            });

        let (group_id, grid_col, grid_row) = if let Some(group) = target_group {
            let content_top = group.header_rect.y
                + group.header_rect.height
                + bicktop_core::GROUP_CONTENT_GAP_DIP;
            let raw_col = ((origin_x - group.header_rect.x) / stride).round();
            let raw_row = ((origin_y - content_top) / stride).round();
            let col = raw_col.clamp(0.0, f32::from(max_col)) as u16;
            let row = raw_row.max(0.0).min(u16::MAX as f32) as u16;
            (Some(group.group_id.clone()), Some(col), Some(row))
        } else {
            (None, None, None)
        };

        self.push_undo_snapshot();
        if self
            .tile_board
            .extract_child_from_folder_at(
                &drag.folder_id,
                drag.source_child_index,
                group_id.as_deref(),
                grid_col,
                grid_row,
            )
            .is_some()
        {
            let still_folder = self
                .tile_board
                .tiles
                .iter()
                .any(|t| t.id == drag.folder_id && t.kind == TileSourceKind::TileFolder);
            if !still_folder
                && self.expanded_tile_folder.as_deref() == Some(drag.folder_id.as_str())
            {
                let _ = self.collapse_tile_folder();
            }
            self.selection.retain_valid(self.tile_board.tiles.len());
            self.tiles_pending = true;
            self.sync_visible_icons();
            self.status_text = "已移出文件夹（Ctrl+Z 撤销）".to_owned();
            self.status_is_error = false;
        }
        true
    }

    /// Hit-test inside the expanded tile folder drawer (collapse button, header, or child tile).
    pub(super) fn hit_test_expanded_drawer(&self, x_px: i32, y_px: i32) -> DrawerHit {
        if self.expanded_tile_folder.is_none() {
            return DrawerHit::None;
        }
        let grid = self.geometry().grid;
        let layout = self.active_grouped_layout();
        let Some(drawer) = layout.expanded_folder else {
            return DrawerHit::None;
        };
        let scale = grid.scale.max(0.1);
        let x_dip = (x_px as f32 - grid.grid_left) / scale;
        let y_dip = (y_px as f32 - grid.grid_top) / scale + self.scroll_dip;
        if !grid_rect_contains(drawer.drawer_rect, x_dip, y_dip) {
            return DrawerHit::None;
        }
        if grid_rect_contains(drawer.collapse_rect, x_dip, y_dip) {
            return DrawerHit::Collapse;
        }
        if grid_rect_contains(drawer.header_rect, x_dip, y_dip) {
            return DrawerHit::Header {
                folder_tile_index: drawer.folder_tile_index,
            };
        }
        for child in &drawer.child_placements {
            if grid_rect_contains(child.rect, x_dip, y_dip) {
                return DrawerHit::Child {
                    folder_id: drawer.folder_tile_id,
                    child_index: child.tile_index,
                };
            }
        }
        DrawerHit::Background
    }
}

pub(super) enum DrawerHit {
    None,
    Collapse,
    Header {
        folder_tile_index: usize,
    },
    Child {
        folder_id: String,
        child_index: usize,
    },
    Background,
}
