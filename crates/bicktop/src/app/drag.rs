use super::*;

#[inline]
fn is_ctrl_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
    // SAFETY: GetKeyState reads the calling thread's synchronous key state.
    unsafe { (GetKeyState(i32::from(VK_CONTROL.0)) as u16 & 0x8000) != 0 }
}

impl App {
    pub(super) fn tile_drag_autoscroll_speed(&self) -> f32 {
        if self.active_tile_drag.is_none() {
            return 0.0;
        }
        let geometry = self.geometry();
        let grid = geometry.grid;
        let pointer_x = self.pointer_x as f32;
        let pointer_y = self.pointer_y as f32;
        if pointer_x < grid.viewport_left || pointer_x > grid.viewport_right {
            return 0.0;
        }
        let edge = bicktop_core::tile_ui::DRAG_AUTOSCROLL_EDGE_DIP * grid.scale.max(0.1);
        if edge <= 0.0 {
            return 0.0;
        }
        let (direction, raw_factor) = if pointer_y < grid.grid_top {
            (-1.0, (grid.grid_top - pointer_y) / edge)
        } else if pointer_y < grid.grid_top + edge {
            (-1.0, (grid.grid_top + edge - pointer_y) / edge)
        } else if pointer_y > grid.grid_bottom {
            (1.0, (pointer_y - grid.grid_bottom) / edge)
        } else if pointer_y > grid.grid_bottom - edge {
            (1.0, (pointer_y - (grid.grid_bottom - edge)) / edge)
        } else {
            (0.0, 0.0)
        };
        if direction == 0.0 || raw_factor <= 0.0 {
            return 0.0;
        }
        let factor = raw_factor.clamp(DRAG_AUTOSCROLL_MIN_FACTOR, 1.0);
        direction * factor * DRAG_AUTOSCROLL_BASE_SPEED_DIP_PER_SECOND
    }

    pub(super) fn active_tile_drag_target(&self) -> Option<bicktop_core::DragTarget> {
        let drag = self.active_tile_drag.as_ref()?;
        let source = self.tile_board.tiles.get(drag.source_index)?;
        if source.id != drag.source_tile_id {
            return None;
        }
        let geometry = self.geometry();
        let grid = geometry.grid;
        let scale = grid.scale.max(0.1);
        let x_dip = (self.pointer_x as f32 - grid.grid_left) / scale;
        let y_dip = (self.pointer_y as f32 - grid.grid_top) / scale;
        let origin = drag.floating_viewport_origin_dip();
        let layout = grid.grouped_layout(&self.tile_board);
        bicktop_core::resolve_free_drag_target_with_options(
            &self.tile_board,
            &layout,
            drag.source_index,
            x_dip,
            y_dip,
            origin.0,
            origin.1,
            self.scroll_dip,
            grid.tile_gap_dip,
            drag.ctrl_merge,
        )
    }

    pub(crate) fn refresh_active_tile_drag_target(&mut self) -> bool {
        let ctrl = is_ctrl_down();
        let Some(ctrl_changed) = self.active_tile_drag.as_mut().map(|drag| {
            let changed = drag.ctrl_merge != ctrl;
            drag.ctrl_merge = ctrl;
            changed
        }) else {
            return false;
        };
        let target = self.active_tile_drag_target();
        let reorder_duration =
            self.scaled_animation_duration(bicktop_core::tile_ui::DRAG_REORDER_MS);
        let Some(drag) = self.active_tile_drag.as_mut() else {
            return false;
        };
        if drag.target == target {
            return ctrl_changed;
        }
        drag.previous_target = drag.target.clone();
        drag.target = target;
        drag.reorder_elapsed_ms = 0;
        drag.reorder_duration_ms = reorder_duration;
        true
    }

    pub(super) fn begin_tile_drag_from_press(&mut self) -> bool {
        let Some(press) = self.pressed.take() else {
            return false;
        };
        let valid_source = self
            .tile_board
            .tiles
            .get(press.source_index)
            .is_some_and(|tile| tile.id == press.tile_id);
        if !valid_source {
            return false;
        }
        let geometry = self.geometry();
        let grid = geometry.grid;
        let layout = grid.grouped_layout(&self.tile_board);
        let Some(placement) = layout
            .placements
            .iter()
            .find(|placement| placement.tile_index == press.source_index)
        else {
            return false;
        };
        let scale = grid.scale.max(0.1);
        let pointer_viewport = (
            (self.pointer_x as f32 - grid.grid_left) / scale,
            (self.pointer_y as f32 - grid.grid_top) / scale,
        );
        let source_viewport_origin = (placement.rect.x, placement.rect.y - self.scroll_dip);
        let start_viewport = (
            (press.start_x as f32 - grid.grid_left) / scale,
            (press.start_y as f32 - grid.grid_top) / scale,
        );
        let grab_offset = (
            (start_viewport.0 - source_viewport_origin.0).clamp(0.0, placement.rect.width),
            (start_viewport.1 - source_viewport_origin.1).clamp(0.0, placement.rect.height),
        );
        let x_dip = pointer_viewport.0;
        let y_dip = pointer_viewport.1;
        let ctrl_merge = is_ctrl_down();
        let target = bicktop_core::resolve_free_drag_target_with_options(
            &self.tile_board,
            &layout,
            press.source_index,
            x_dip,
            y_dip,
            source_viewport_origin.0,
            source_viewport_origin.1,
            self.scroll_dip,
            grid.tile_gap_dip,
            ctrl_merge,
        );
        let reorder_duration =
            self.scaled_animation_duration(bicktop_core::tile_ui::DRAG_REORDER_MS);
        self.tile_drag_settle = None;
        self.rebound = None;
        self.active_tile_drag = Some(ActiveTileDrag {
            source_index: press.source_index,
            source_tile_id: press.tile_id,
            pointer_viewport_dip: pointer_viewport,
            grab_offset_dip: grab_offset,
            size_dip: (placement.rect.width, placement.rect.height),
            previous_target: target.clone(),
            target,
            reorder_elapsed_ms: reorder_duration,
            reorder_duration_ms: reorder_duration,
            autoscroll_speed_dip_per_second: 0.0,
            ctrl_merge,
        });
        self.hovered = None;
        self.hovered_group_header = None;
        self.hovered_folder_row = None;
        acquire_window_capture(self.hwnd);
        true
    }

    pub(super) fn update_active_tile_drag_pointer(&mut self, x: i32, y: i32) -> bool {
        self.pointer_x = x;
        self.pointer_y = y;
        let geometry = self.geometry();
        let grid = geometry.grid;
        let scale = grid.scale.max(0.1);
        let pointer_viewport = (
            (x as f32 - grid.grid_left) / scale,
            (y as f32 - grid.grid_top) / scale,
        );
        if let Some(drag) = self.active_tile_drag.as_mut() {
            drag.pointer_viewport_dip = pointer_viewport;
        }
        let speed = self.tile_drag_autoscroll_speed();
        if let Some(drag) = self.active_tile_drag.as_mut() {
            drag.autoscroll_speed_dip_per_second = speed;
        }
        let _ = self.refresh_active_tile_drag_target();
        true
    }

    pub(super) fn active_group_drag_target(&self) -> Option<GroupDragTarget> {
        let drag = self.active_group_drag.as_ref()?;
        let geometry = self.geometry();
        let grid = geometry.grid;
        let scale = grid.scale.max(0.1);
        let x_dip = (self.pointer_x as f32 - grid.grid_left) / scale;
        let y_dip = (self.pointer_y as f32 - grid.grid_top) / scale;
        bicktop_core::resolve_group_drag_target_for_board(
            &self.tile_board,
            grid.columns,
            grid.canvas_width_dip,
            grid.tile_gap_dip,
            grid.group_gap_dip,
            &drag.source_group_id,
            x_dip,
            y_dip,
            self.scroll_dip,
            drag.target.as_ref(),
        )
    }

    pub(super) fn begin_group_drag(&mut self, group_index: usize) -> bool {
        if self.expanded_tile_folder.is_some() {
            let _ = self.collapse_tile_folder();
        }
        let geometry = self.geometry();
        let grid = geometry.grid;
        let layout = grid.grouped_layout(&self.tile_board);
        let Some(group) = layout.groups.get(group_index) else {
            return false;
        };
        let scale = grid.scale.max(0.1);
        let pointer_viewport_dip = (
            (self.pointer_x as f32 - grid.grid_left) / scale,
            (self.pointer_y as f32 - grid.grid_top) / scale,
        );
        let x_dip = pointer_viewport_dip.0;
        let y_dip = pointer_viewport_dip.1;
        let target = bicktop_core::resolve_group_drag_target_for_board(
            &self.tile_board,
            grid.columns,
            grid.canvas_width_dip,
            grid.tile_gap_dip,
            grid.group_gap_dip,
            &group.group_id,
            x_dip,
            y_dip,
            self.scroll_dip,
            None,
        );
        self.active_group_drag = Some(ActiveGroupDrag {
            source_group_id: group.group_id.clone(),
            pointer_viewport_dip,
            target,
        });
        self.hovered = None;
        self.hovered_group_header = None;
        self.hovered_folder_row = None;
        self.pressed = None;
        acquire_window_capture(self.hwnd);
        true
    }

    pub(super) fn update_active_group_drag_pointer(&mut self, x: i32, y: i32) -> bool {
        self.pointer_x = x;
        self.pointer_y = y;
        let grid = self.geometry().grid;
        let scale = grid.scale.max(0.1);
        let pointer_viewport_dip = (
            (x as f32 - grid.grid_left) / scale,
            (y as f32 - grid.grid_top) / scale,
        );
        let target = self.active_group_drag_target();
        let Some(drag) = self.active_group_drag.as_mut() else {
            return false;
        };
        drag.pointer_viewport_dip = pointer_viewport_dip;
        drag.target = target;
        true
    }

    pub(super) fn finish_active_group_drag(&mut self) -> bool {
        let Some(drag) = self.active_group_drag.take() else {
            return false;
        };
        let before_board = self.tile_board.clone();
        let moved = drag.target.as_ref().is_some_and(|target| {
            apply_group_drag_target(&mut self.tile_board, &drag.source_group_id, target)
        });
        if moved {
            if self.undo_stack.last() != Some(&before_board) {
                self.undo_stack.push(before_board);
                if self.undo_stack.len() > 15 {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
            }
            self.tile_board.groups = self.tile_board.groups.clone();
            self.hovered = None;
            self.hovered_group_header = None;
            self.reset_canvas_motion_state(false, false);
            self.tiles_pending = true;
            self.refresh_visible_folder_snapshots();
        }
        release_window_capture(self.hwnd);
        true
    }

    pub(super) fn selection_tile_ids(&self) -> (Vec<String>, Option<String>) {
        let selected = self
            .selection
            .selected_indices()
            .into_iter()
            .filter_map(|index| self.tile_board.tiles.get(index))
            .map(|tile| tile.id.clone())
            .collect();
        let focused = self
            .selection
            .focused()
            .and_then(|index| self.tile_board.tiles.get(index))
            .map(|tile| tile.id.clone());
        (selected, focused)
    }

    pub(super) fn restore_selection_tile_ids(
        &mut self,
        selected_ids: &[String],
        focused_id: Option<&str>,
    ) {
        let mut indices: Vec<usize> = selected_ids
            .iter()
            .filter_map(|id| self.tile_board.tiles.iter().position(|tile| tile.id == *id))
            .collect();
        if let Some(focused) =
            focused_id.and_then(|id| self.tile_board.tiles.iter().position(|tile| tile.id == id))
            && let Some(position) = indices.iter().position(|index| *index == focused)
        {
            indices.remove(position);
            indices.push(focused);
        }
        self.selection.clear();
        for (position, index) in indices.into_iter().enumerate() {
            self.selection.click(index, position > 0, false);
        }
    }

    pub(super) fn begin_drag_settle(&mut self, drag: &ActiveTileDrag) {
        let duration = self.scaled_animation_duration(bicktop_core::tile_ui::DRAG_SETTLE_MS);
        if duration == 0 {
            self.tile_drag_settle = None;
            return;
        }
        let origin = drag.floating_viewport_origin_dip();
        self.tile_drag_settle = Some(TileDragSettle {
            tile_id: drag.source_tile_id.clone(),
            from_origin_absolute_dip: (origin.0, origin.1 + self.scroll_dip),
            elapsed_ms: 0,
            duration_ms: duration,
        });
    }

    pub(super) fn finish_active_tile_drag(&mut self) -> bool {
        let Some(drag) = self.active_tile_drag.take() else {
            return false;
        };
        let source_tile_id = drag.source_tile_id.clone();
        let creates_group = drag
            .target
            .as_ref()
            .is_some_and(bicktop_core::DragTarget::is_new_group);
        let (selected_ids, focused_id) = self.selection_tile_ids();
        let before_board = self.tile_board.clone();
        let grid = self.geometry().grid;
        let moved = drag.target.as_ref().is_some_and(|target| {
            bicktop_core::apply_drag_target_in_grid_with_avoidance(
                &mut self.tile_board,
                drag.source_index,
                target,
                grid.columns,
                grid.tile_gap_dip,
                self.settings.tile_drag_avoidance && !drag.ctrl_merge,
            )
        });
        if moved {
            if self.undo_stack.last() != Some(&before_board) {
                self.undo_stack.push(before_board);
                if self.undo_stack.len() > 15 {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
            }
            self.tile_board.tiles = self.tile_board.tiles.clone();
            self.tile_board.groups = self.tile_board.groups.clone();
            self.restore_selection_tile_ids(&selected_ids, focused_id.as_deref());
            self.hovered = None;
            self.hovered_group_header = None;
            self.reset_canvas_motion_state(false, false);
            self.tiles_pending = true;
            self.refresh_visible_folder_snapshots();
            if creates_group
                && let Some(group_id) = self
                    .tile_board
                    .tiles
                    .iter()
                    .find(|tile| tile.id == source_tile_id)
                    .map(|tile| tile.group.clone())
            {
                let _ = self.begin_rename_group_by_id(&group_id);
            }
        }
        self.begin_drag_settle(&drag);
        release_window_capture(self.hwnd);
        true
    }

    pub(super) fn cancel_pointer_gesture_state(&mut self, release_capture: bool) -> bool {
        let mut changed = false;
        let had_capture = self.dragging_canvas_scrollbar.is_some()
            || self.dragging_folder_scrollbar.is_some()
            || self.pressed.is_some()
            || self.pressed_folder_child.is_some()
            || self.active_folder_child_drag.is_some()
            || self.pressed_start_tree_drag.is_some()
            || self.active_start_tree_drag.is_some()
            || self.active_tile_drag.is_some()
            || self.active_tile_resize.is_some()
            || self.active_group_drag.is_some()
            || self.pending_group_drag.is_some()
            || self.active_marquee.is_some()
            || self.pending_marquee.is_some();
        if self.active_marquee.take().is_some() || self.pending_marquee.take().is_some() {
            changed = true;
        }
        if self.pending_group_drag.take().is_some() {
            changed = true;
        }
        if self.active_tile_resize.take().is_some() {
            self.clear_regular_status();
            changed = true;
        }
        if let Some(drag) = self.active_tile_drag.take() {
            self.begin_drag_settle(&drag);
            changed = true;
        }
        if self.active_group_drag.take().is_some() {
            self.hovered_group_header = None;
            changed = true;
        }
        if self.pressed.take().is_some() {
            self.rebound = None;
            changed = true;
        }
        if self.pressed_folder_child.take().is_some() {
            changed = true;
        }
        if self.active_folder_child_drag.take().is_some() {
            self.clear_regular_status();
            changed = true;
        }
        if self.pressed_start_tree_drag.take().is_some() {
            changed = true;
        }
        if self.active_start_tree_drag.take().is_some() {
            self.clear_regular_status();
            changed = true;
        }
        if self.dragging_canvas_scrollbar.take().is_some() {
            self.canvas_scrollbar_hovered = false;
            changed = true;
        }
        if self.dragging_folder_scrollbar.take().is_some() {
            self.folder_scrollbar_hovered_key = None;
            changed = true;
        }
        if self.rebound.take().is_some() {
            changed = true;
        }
        if self.pressed_rail_item.take().is_some() {
            changed = true;
        }
        if self.pressed_search_row.take().is_some() {
            changed = true;
        }
        if self.pressed_power_row.take().is_some() {
            changed = true;
        }
        if self.pressed_list_tile.take().is_some() {
            changed = true;
        }
        if release_capture && had_capture {
            release_window_capture(self.hwnd);
        }
        changed
    }

    /// Cancels divider, scrollbar, long-press, or tile-drag interaction and
    /// returns a dragged tile to its original slot without committing data.
    pub fn cancel_pointer_interaction(&mut self) -> bool {
        self.cancel_pointer_gesture_state(true)
    }

    pub fn on_mbutton_down(&mut self, x: i32, y: i32, toggle: bool, range: bool) -> bool {
        self.pointer_x = x;
        self.pointer_y = y;
        self.keyboard_focus_visible = false;
        if self.context_menu.is_some() {
            self.close_context_menu();
            return true;
        }
        if self.active_tile_drag.is_some()
            || self.active_group_drag.is_some()
            || self.active_tile_resize.is_some()
            || self.active_marquee.is_some()
        {
            let _ = self.cancel_pointer_interaction();
            return true;
        }
        if self.rename_state.is_some() {
            let _ = self.confirm_rename();
        }
        if self.nav_panel.is_open() || self.geometry().nav_consumes_pointer(x, y, self.nav_panel) {
            let was_open = self.nav_panel.is_open();
            if was_open {
                self.nav_panel = NavPanel::Closed;
            }
            return was_open;
        }
        if self.view_mode != ViewMode::Tiles {
            let list = self.list_geometry();
            if let Some(index) = list.entry_at(x, y, self.list_scroll_dip) {
                self.hovered_list_tile = Some(index);
                self.selected_folder_row = None;
                let list_order: Vec<usize> = list
                    .layout
                    .groups
                    .iter()
                    .flat_map(|group| group.entries.iter().map(|entry| entry.tile_index))
                    .collect();
                self.selection
                    .click_in_order(index, toggle, range, &list_order);
                return true;
            }
            if !toggle && !self.selection.is_empty() {
                self.selection.clear();
                return true;
            }
            return false;
        }
        if let Some(index) = self.tile_at(x, y) {
            self.selected_folder_row = None;
            self.pressed = None;
            let layout = self.active_grouped_layout();
            let ordered = bicktop_core::visual_tile_order(&layout);
            self.selection
                .click_in_order(index, toggle, range, &ordered);
            return true;
        }
        if !toggle && (!self.selection.is_empty() || self.selected_folder_row.is_some()) {
            self.selection.clear();
            self.selected_folder_row = None;
            return true;
        }
        false
    }

    pub(super) fn pointer_to_content_dip(&self, x: i32, y: i32) -> (f32, f32) {
        let grid = self.geometry().grid;
        let scale = grid.scale.max(0.1);
        (
            (x as f32 - grid.grid_left) / scale,
            (y as f32 - grid.grid_top) / scale + self.scroll_dip,
        )
    }

    pub(super) fn update_marquee_pointer(&mut self, x: i32, y: i32) -> bool {
        let current = self.pointer_to_content_dip(x, y);
        let Some(marquee) = self.active_marquee.as_mut() else {
            return false;
        };
        marquee.current_dip = current;
        let box_rect = marquee.content_rect();
        let additive = marquee.additive;
        let base = marquee.base_selection.clone();
        let layout = self.active_grouped_layout();
        let mut hits: Vec<usize> = layout
            .placements
            .iter()
            .filter(|placement| {
                let r = placement.rect;
                r.x < box_rect.x + box_rect.width
                    && r.x + r.width > box_rect.x
                    && r.y < box_rect.y + box_rect.height
                    && r.y + r.height > box_rect.y
            })
            .map(|placement| placement.tile_index)
            .collect();
        hits.sort_unstable();
        hits.dedup();
        self.selection.set_marquee_selection(&hits, additive, &base);
        true
    }
}
