use super::*;

impl App {
    pub fn clear_pointer_hover(&mut self) -> bool {
        let was_in_bounds = self.pointer_x >= 0 || self.pointer_y >= 0;
        let had = was_in_bounds
            || self.hovered.is_some()
            || self.hovered_list_tile.is_some()
            || self.hovered_folder_row.is_some()
            || self.hovered_group_header.is_some()
            || self.folder_scrollbar_hovered_key.is_some()
            || self.canvas_scrollbar_hovered
            || self.hovered_rail_item.is_some();
        self.pointer_x = -10_000;
        self.pointer_y = -10_000;
        self.hovered = None;
        self.hovered_list_tile = None;
        self.hovered_folder_row = None;
        self.hovered_group_header = None;
        self.folder_scrollbar_hovered_key = None;
        self.canvas_scrollbar_hovered = false;
        self.hovered_rail_item = None;
        self.hovered_start_tree_row = None;
        self.start_tree_hovered = false;
        had
    }

    pub fn on_pointer_move(&mut self, x: i32, y: i32) -> bool {
        let pointer_moved = self.pointer_x != x || self.pointer_y != y;
        self.pointer_x = x;
        self.pointer_y = y;
        if self.context_menu.is_some() {
            return self.handle_context_menu_pointer_move(x, y);
        }
        if self.active_tile_resize.is_some() {
            return self.update_active_tile_resize_pointer(x, y);
        }
        if self.active_marquee.is_some() {
            return self.update_marquee_pointer(x, y);
        }
        if let Some((start_x, start_y, additive)) = self.pending_marquee {
            let threshold =
                bicktop_core::tile_ui::DRAG_START_DISTANCE_DIP * self.geometry().scale.max(0.1);
            let dx = (x - start_x) as f32;
            let dy = (y - start_y) as f32;
            if dx * dx + dy * dy > threshold * threshold {
                self.pending_marquee = None;
                self.pressed = None;
                let start_dip = self.pointer_to_content_dip(start_x, start_y);
                let current_dip = self.pointer_to_content_dip(x, y);
                let base_selection = if additive {
                    self.selection.selected_indices().into_iter().collect()
                } else {
                    HashSet::new()
                };
                self.active_marquee = Some(ActiveMarqueeSelect {
                    start_dip,
                    current_dip,
                    additive,
                    base_selection,
                });
                return self.update_marquee_pointer(x, y);
            }
            return false;
        }
        if let Some((group_index, start_x, start_y)) = self.pending_group_drag {
            let threshold =
                bicktop_core::tile_ui::DRAG_START_DISTANCE_DIP * self.geometry().scale.max(0.1);
            let dx = (x - start_x) as f32;
            let dy = (y - start_y) as f32;
            if dx * dx + dy * dy > threshold * threshold {
                self.pending_group_drag = None;
                return self.begin_group_drag(group_index);
            }
        }
        if self.active_start_tree_drag.is_some() {
            return self.update_active_start_tree_drag_pointer(x, y);
        }
        if let Some(press) = self.pressed_start_tree_drag.as_ref() {
            let threshold = 8.0 * self.geometry().scale.max(0.1);
            let dx = (x - press.start_x) as f32;
            let dy = (y - press.start_y) as f32;
            if dx * dx + dy * dy > threshold * threshold
                && let Some(press) = self.pressed_start_tree_drag.take()
            {
                self.pressed_start_tree_row = None;
                self.active_start_tree_drag = Some(ActiveStartTreeDrag {
                    title: press.title,
                    target: press.target,
                    kind: press.kind,
                    pointer_x: x,
                    pointer_y: y,
                    over_canvas: false,
                    drop_preview_rect_dip: None,
                    target_group_id: None,
                    target_col: None,
                    target_row: None,
                });
                return self.update_active_start_tree_drag_pointer(x, y);
            }
        }
        if self.active_group_drag.is_some() {
            return self.update_active_group_drag_pointer(x, y);
        }
        if self.active_folder_child_drag.is_some() {
            return self.update_active_folder_child_drag_pointer(x, y);
        }
        if self.active_tile_drag.is_some() {
            return self.update_active_tile_drag_pointer(x, y);
        }
        if self.dragging_canvas_scrollbar.is_some() {
            return self.update_canvas_scrollbar_drag(y);
        }
        if self.dragging_folder_scrollbar.is_some() {
            let changed = self.update_folder_scrollbar_drag(x, y);
            if changed {
                self.refresh_visible_folder_snapshots();
            }
            return changed;
        }
        if let Some(press) = self.pressed_folder_child.as_ref() {
            let threshold =
                bicktop_core::tile_ui::DRAG_START_DISTANCE_DIP * self.geometry().scale.max(0.1);
            let delta_x = (x - press.start_x) as f32;
            let delta_y = (y - press.start_y) as f32;
            if press.hold_elapsed_ms() >= TILE_DRAG_HOLD_MS
                && delta_x * delta_x + delta_y * delta_y > threshold * threshold
                && self.begin_folder_child_drag_from_press()
            {
                return true;
            }
        }
        if let Some(press) = self.pressed.as_ref() {
            let threshold =
                bicktop_core::tile_ui::DRAG_START_DISTANCE_DIP * self.geometry().scale.max(0.1);
            let delta_x = (x - press.start_x) as f32;
            let delta_y = (y - press.start_y) as f32;
            if press.hold_elapsed_ms() >= TILE_DRAG_HOLD_MS
                && delta_x * delta_x + delta_y * delta_y > threshold * threshold
                && self.begin_tile_drag_from_press()
            {
                return true;
            }
        }

        let nav_changed = self.handle_nav_pointer_move(x, y);
        let nav_geometry = self.geometry();
        let nav_consumes =
            self.nav_panel.is_open() || nav_geometry.nav_consumes_pointer(x, y, self.nav_panel);
        if nav_consumes {
            let had_canvas_hover = self.hovered.is_some()
                || self.hovered_list_tile.is_some()
                || self.hovered_folder_row.is_some()
                || self.hovered_group_header.is_some()
                || self.folder_scrollbar_hovered_key.is_some()
                || self.canvas_scrollbar_hovered;
            self.hovered = None;
            self.hovered_list_tile = None;
            self.hovered_folder_row = None;
            self.hovered_group_header = None;
            self.folder_scrollbar_hovered_key = None;
            self.canvas_scrollbar_hovered = false;
            return nav_changed
                || had_canvas_hover
                || (pointer_moved && self.settings.hover_reveal_intensity > 0.001);
        }

        if self.view_mode != ViewMode::Tiles {
            let geometry = self.list_geometry();
            let hovered_line = geometry.entry_at(x, y, self.list_scroll_dip);
            let hovered_control = if geometry.sort_box.contains(x as f32, y as f32) {
                Some(ListToolbarControl::Sort)
            } else if geometry.sort_order.contains(x as f32, y as f32) {
                Some(ListToolbarControl::Order)
            } else {
                None
            };
            let hovered_header = geometry.header_at(x, y, self.list_scroll_dip);
            let hovered_letter_index = if self.letter_index_open {
                geometry
                    .letter_index(&self.list_model)
                    .and_then(|index| index.hit(x, y).map(|cell| cell.item.label))
                    .and_then(|label| {
                        self.list_model
                            .letter_index()
                            .iter()
                            .position(|item| item.label == label)
                    })
            } else {
                None
            };
            let line_changed = hovered_line != self.hovered_list_tile
                || hovered_control != self.hovered_list_control
                || hovered_letter_index != self.hovered_letter_index
                || hovered_header != self.hovered_list_header;
            let had_canvas_hover = self.hovered.is_some()
                || self.hovered_folder_row.is_some()
                || self.hovered_group_header.is_some()
                || self.folder_scrollbar_hovered_key.is_some()
                || self.canvas_scrollbar_hovered;
            self.hovered = None;
            self.hovered_folder_row = None;
            self.hovered_group_header = None;
            self.folder_scrollbar_hovered_key = None;
            self.canvas_scrollbar_hovered = false;
            self.hovered_list_tile = hovered_line;
            self.hovered_list_control = hovered_control;
            self.hovered_letter_index = hovered_letter_index;
            self.hovered_list_header = hovered_header;
            return nav_changed
                || line_changed
                || had_canvas_hover
                || (pointer_moved
                    && self.settings.hover_reveal_intensity > 0.001
                    && geometry.content.contains(x as f32, y as f32));
        }

        self.hovered_list_tile = None;
        let hovered = self.tile_at(x, y);
        let hovered_row = self
            .folder_list_row_at(x, y)
            .map(|(tile_index, row)| FolderRowHover { tile_index, row });
        let hovered_folder_scrollbar = self
            .folder_list_scrollbar_at(x, y)
            .map(|(_, _, key, _, _)| key);
        let hovered_canvas_scrollbar = hovered_folder_scrollbar.is_none()
            && self
                .canvas_scrollbar_geometry()
                .is_some_and(|geometry| geometry.hit_test(x as f32, y as f32));
        if let Some(key) = hovered_folder_scrollbar.as_deref() {
            self.folder_scrollbar_idle_ms.insert(key.to_owned(), 0);
        }
        if hovered_canvas_scrollbar {
            self.scrollbar_idle_ms = 0;
        }
        let hovered_group = if hovered.is_none() {
            self.group_header_at(x, y)
        } else {
            None
        };
        let hover_target_changed = hovered != self.hovered;
        let changed = nav_changed
            || hover_target_changed
            || hovered_row != self.hovered_folder_row
            || hovered_group != self.hovered_group_header
            || hovered_folder_scrollbar != self.folder_scrollbar_hovered_key
            || hovered_canvas_scrollbar != self.canvas_scrollbar_hovered;
        if changed {
            self.hovered = hovered;
            self.hovered_folder_row = hovered_row;
            self.hovered_group_header = hovered_group;
            self.folder_scrollbar_hovered_key = hovered_folder_scrollbar;
            self.canvas_scrollbar_hovered = hovered_canvas_scrollbar;
            return true;
        }
        if pointer_moved {
            if self.hovered.is_some() || self.canvas_scrollbar_hovered {
                return true;
            }
            if self.settings.hover_reveal_intensity > 0.001 && !self.tile_board.tiles.is_empty() {
                let grid = self.geometry().grid;
                let reveal_pad = 85.0 * grid.scale;
                let fx = x as f32;
                let fy = y as f32;
                if fx >= grid.grid_left - reveal_pad
                    && fx <= grid.viewport_right + reveal_pad
                    && fy >= grid.grid_top - reveal_pad
                    && fy <= grid.grid_bottom + reveal_pad
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn on_lbutton_down(&mut self, x: i32, y: i32, toggle: bool, range: bool) -> bool {
        self.pointer_x = x;
        self.pointer_y = y;
        self.keyboard_focus_visible = false;
        if self.active_tile_drag.is_some()
            || self.active_group_drag.is_some()
            || self.active_folder_child_drag.is_some()
            || self.active_start_tree_drag.is_some()
        {
            let _ = self.cancel_pointer_interaction();
            return true;
        }
        self.pressed = None;
        self.pressed_folder_child = None;
        self.pressed_start_tree_drag = None;
        self.pressed_list_tile = None;
        self.rebound = None;
        self.tile_drag_settle = None;
        if self.rename_state.is_some() {
            let _ = self.confirm_rename();
        }
        if self.handle_nav_lbutton_down(x, y) {
            return true;
        }
        if self.view_mode != ViewMode::Tiles {
            let list = self.list_geometry();
            let mut popup_changed = false;
            if self.list_sort_open {
                let menu = list.sort_menu();
                if let Some(mode) = menu.mode_at(x, y) {
                    self.apply_list_sort_mode(mode);
                    return true;
                }
                if menu.contains(x, y) {
                    return true;
                }
                popup_changed = self.close_list_popups();
            }
            if self.letter_index_open {
                if let Some(index) = list.letter_index(&self.list_model) {
                    if let Some(cell) = index.hit(x, y) {
                        if let Some(group_index) = cell.item.group_index {
                            self.jump_to_list_group(group_index);
                        }
                        return true;
                    }
                    if index.contains(x, y) {
                        return true;
                    }
                    self.letter_index_open = false;
                    popup_changed = true;
                } else {
                    self.letter_index_open = false;
                    popup_changed = true;
                }
            }
            if list.sort_box.contains(x as f32, y as f32) {
                self.letter_index_open = false;
                self.list_sort_open = !self.list_sort_open;
                self.hovered_list_control = Some(ListToolbarControl::Sort);
                return true;
            }
            if list.sort_order.contains(x as f32, y as f32) {
                self.pressed_list_control = Some(ListToolbarControl::Order);
                self.hovered_list_control = Some(ListToolbarControl::Order);
                return true;
            }
            if !list.bounds.contains(x as f32, y as f32) {
                if !toggle && !self.selection.is_empty() {
                    self.selection.clear();
                }
                self.hovered_list_tile = None;
                self.hovered_list_header = None;
                return popup_changed;
            }
            if let Some(index) = list.entry_at(x, y, self.list_scroll_dip) {
                self.hovered_list_tile = Some(index);
                self.hovered_list_header = None;
                self.selected_folder_row = None;
                self.hovered = None;
                self.hovered_folder_row = None;
                self.hovered_group_header = None;
                self.folder_scrollbar_hovered_key = None;
                self.canvas_scrollbar_hovered = false;
                let list_order: Vec<usize> = list
                    .layout
                    .groups
                    .iter()
                    .flat_map(|group| group.entries.iter().map(|entry| entry.tile_index))
                    .collect();
                self.selection
                    .click_in_order(index, toggle, range, &list_order);
                if self.selection.is_selected(index) {
                    self.pressed_list_tile = Some(index);
                }
                return true;
            }
            if let Some(group_index) = list.header_at(x, y, self.list_scroll_dip) {
                if self.list_model.sort_mode == ListSortMode::NameInitial {
                    self.letter_index_open = true;
                    self.hovered_list_header = Some(group_index);
                } else {
                    let _ = self.jump_to_list_group(group_index);
                }
                return true;
            }
            if list.toolbar.contains(x as f32, y as f32)
                || list.content.contains(x as f32, y as f32)
            {
                if !toggle && !self.selection.is_empty() {
                    self.selection.clear();
                    self.selected_folder_row = None;
                }
                self.hovered_list_tile = None;
                return true;
            }
            return popup_changed;
        }

        if self.begin_canvas_scrollbar_drag(x, y) {
            acquire_window_capture(self.hwnd);
            return true;
        }
        match self.hit_test_expanded_drawer(x, y) {
            super::tile_folder::DrawerHit::Collapse => {
                return self.collapse_tile_folder();
            }
            super::tile_folder::DrawerHit::Header { folder_tile_index } => {
                return self.begin_rename_tile(folder_tile_index);
            }
            super::tile_folder::DrawerHit::Child {
                folder_id,
                child_index,
            } => {
                self.pressed_folder_child = Some(FolderChildPressState {
                    folder_id,
                    child_index,
                    start_x: x,
                    start_y: y,
                    elapsed_ms: 0,
                    pressed_at: Instant::now(),
                });
                acquire_window_capture(self.hwnd);
                return true;
            }
            super::tile_folder::DrawerHit::Background => {
                return true;
            }
            super::tile_folder::DrawerHit::None => {}
        }
        if let Some(hit) = self.group_header_hit_at(x, y) {
            return match hit {
                GroupHeaderHit::Collapse(index) => self.toggle_group_header(index),
                GroupHeaderHit::Rename(index) => {
                    self.pending_group_drag = Some((index, x, y));
                    acquire_window_capture(self.hwnd);
                    true
                }
                GroupHeaderHit::Drag(index) => self.begin_group_drag(index),
            };
        }
        if self.begin_folder_scrollbar_drag(x, y) {
            acquire_window_capture(self.hwnd);
            return true;
        }
        if let Some((tile_index, row)) = self.folder_list_row_at(x, y)
            && self.select_folder_row(tile_index, row)
        {
            return true;
        }
        if let Some(index) = self.tile_at(x, y) {
            self.selected_folder_row = None;
            let layout = self.active_grouped_layout();
            let ordered = bicktop_core::visual_tile_order(&layout);
            self.selection
                .click_in_order(index, toggle, range, &ordered);
            if self.try_begin_tile_resize(index, x, y) {
                acquire_window_capture(self.hwnd);
                return true;
            }
            if self.selection.is_selected(index)
                && let Some(tile_id) = self.tile_board.tiles.get(index).map(|tile| tile.id.clone())
            {
                self.pressed = Some(TilePressState {
                    source_index: index,
                    tile_id,
                    start_x: x,
                    start_y: y,
                    elapsed_ms: 0,
                    pressed_at: Instant::now(),
                });
                acquire_window_capture(self.hwnd);
            }
            return true;
        }
        self.selected_folder_row = None;
        self.pressed = None;
        if !toggle {
            self.selection.clear();
        }
        self.pending_marquee = Some((x, y, toggle));
        acquire_window_capture(self.hwnd);
        true
    }

    pub fn on_capture_changed(&mut self) -> bool {
        // Capture may already be gone here, so do not call ReleaseCapture a
        // second time. Every gesture is cancelled without committing a drop.
        self.cancel_pointer_gesture_state(false)
    }

    pub fn on_lbutton_up(&mut self, x: i32, y: i32) -> bool {
        self.pointer_x = x;
        self.pointer_y = y;
        if self.active_start_tree_drag.is_some() {
            let _ = self.update_active_start_tree_drag_pointer(x, y);
            return self.finish_active_start_tree_drag();
        }
        if self.pressed_start_tree_drag.take().is_some() {
            release_window_capture(self.hwnd);
        }
        if self.dragging_canvas_scrollbar.is_none()
            && self.dragging_folder_scrollbar.is_none()
            && self.handle_nav_lbutton_up(x, y)
        {
            return true;
        }
        if self.dragging_canvas_scrollbar.is_some() {
            let _ = self.update_canvas_scrollbar_drag(y);
            self.dragging_canvas_scrollbar = None;
            self.scrollbar_idle_ms = 0;
            release_window_capture(self.hwnd);
            return true;
        }
        if let Some(drag) = self.dragging_folder_scrollbar.take() {
            let preview_stable = self.folder_preview_input_enabled(drag.tile_index);
            if preview_stable
                && let Some(key) = self
                    .folder_list_scrollbar_at(x, y)
                    .map(|(_, _, key, _, _)| key)
                    .or_else(|| self.folder_scrollbar_hovered_key.clone())
            {
                self.folder_scrollbar_hovered_key = Some(key.clone());
                self.folder_scrollbar_idle_ms.insert(key, 0);
            } else if !preview_stable {
                self.folder_scrollbar_hovered_key = None;
            }
            release_window_capture(self.hwnd);
            return true;
        }
        if self.active_marquee.take().is_some() || self.pending_marquee.take().is_some() {
            release_window_capture(self.hwnd);
            return true;
        }
        if let Some((group_index, _, _)) = self.pending_group_drag.take() {
            release_window_capture(self.hwnd);
            return self.begin_rename_group(group_index);
        }
        if let Some(resize) = self.active_tile_resize.take() {
            release_window_capture(self.hwnd);
            self.clear_regular_status();
            if resize.preview_size != resize.initial_size {
                self.push_undo_snapshot();
                let _ = self.resize_selected(resize.preview_size);
            }
            return true;
        }
        if self.active_start_tree_drag.is_some() {
            return self.update_active_start_tree_drag_pointer(x, y);
        }
        if let Some(press) = self.pressed_start_tree_drag.as_ref() {
            let threshold = 8.0 * self.geometry().scale.max(0.1);
            let dx = (x - press.start_x) as f32;
            let dy = (y - press.start_y) as f32;
            if dx * dx + dy * dy > threshold * threshold
                && let Some(press) = self.pressed_start_tree_drag.take()
            {
                self.pressed_start_tree_row = None;
                self.active_start_tree_drag = Some(ActiveStartTreeDrag {
                    title: press.title,
                    target: press.target,
                    kind: press.kind,
                    pointer_x: x,
                    pointer_y: y,
                    over_canvas: false,
                    drop_preview_rect_dip: None,
                    target_group_id: None,
                    target_col: None,
                    target_row: None,
                });
                return self.update_active_start_tree_drag_pointer(x, y);
            }
        }
        if self.active_group_drag.is_some() {
            let _ = self.update_active_group_drag_pointer(x, y);
            return self.finish_active_group_drag();
        }
        if self.active_folder_child_drag.is_some() {
            let _ = self.update_active_folder_child_drag_pointer(x, y);
            return self.finish_active_folder_child_drag();
        }
        if self.active_tile_drag.is_some() {
            let _ = self.update_active_tile_drag_pointer(x, y);
            return self.finish_active_tile_drag();
        }
        if let Some(press) = self.pressed_folder_child.take() {
            release_window_capture(self.hwnd);
            if self.run_mode == RunMode::Start {
                let within_hold = press.hold_elapsed_ms() < TILE_DRAG_HOLD_MS;
                let still_on_child = matches!(
                    self.hit_test_expanded_drawer(x, y),
                    super::tile_folder::DrawerHit::Child {
                        folder_id,
                        child_index,
                    } if folder_id == press.folder_id && child_index == press.child_index
                );
                if within_hold || still_on_child {
                    let _ = self.open_folder_child(&press.folder_id, press.child_index);
                }
            }
            return true;
        }
        if let Some(control) = self.pressed_list_control.take() {
            if control == ListToolbarControl::Order {
                let geometry = self.list_geometry();
                if geometry.sort_order.contains(x as f32, y as f32) {
                    self.toggle_list_sort_order();
                }
            }
            return true;
        }
        if let Some(index) = self.pressed_list_tile.take() {
            if self.list_entry_at(x, y) == Some(index) && self.selection.is_selected(index) {
                self.hovered_list_tile = Some(index);
                if self.run_mode == RunMode::Start {
                    self.open_entry(index, false);
                }
            }
            return true;
        }
        let Some(press) = self.pressed.take() else {
            return false;
        };
        release_window_capture(self.hwnd);
        let still_exists = self
            .tile_board
            .tiles
            .get(press.source_index)
            .is_some_and(|tile| tile.id == press.tile_id);
        if still_exists {
            let within_hold = press.hold_elapsed_ms() < TILE_DRAG_HOLD_MS;
            if self.run_mode == RunMode::Start
                && (within_hold || self.tile_at(x, y) == Some(press.source_index))
            {
                self.open_entry(press.source_index, false);
                if self.start_hide_requested
                    && self.scaled_animation_duration(bicktop_core::tile_ui::PRESS_REBOUND_MS) > 0
                {
                    // Keep the local press visible briefly before the whole
                    // Start surface begins its exit transition.
                    self.start_hide_requested = false;
                    self.start_hide_delay_elapsed_ms = Some(0);
                }
            }
            let duration = self.scaled_animation_duration(bicktop_core::tile_ui::PRESS_REBOUND_MS);
            if duration > 0 {
                let start_scale = tile_press_enter_scale(
                    press.elapsed_ms,
                    self.scaled_animation_duration(bicktop_core::PRESS_ENTER_MS),
                );
                self.rebound = Some(TileReboundState {
                    tile_id: press.tile_id,
                    elapsed_ms: 0,
                    duration_ms: duration,
                    start_scale,
                });
            }
        }
        true
    }

    pub fn on_double_click(&mut self, x: i32, y: i32, ctrl: bool) {
        if self.active_tile_drag.is_some()
            || self.active_group_drag.is_some()
            || self.active_folder_child_drag.is_some()
        {
            return;
        }
        if self.nav_panel.is_open() || self.nav_consumes_pointer(x, y) {
            return;
        }
        if let super::tile_folder::DrawerHit::Child {
            folder_id,
            child_index,
        } = self.hit_test_expanded_drawer(x, y)
        {
            self.pressed_folder_child = None;
            let _ = self.open_folder_child(&folder_id, child_index);
            return;
        }
        self.pressed = None;
        self.pressed_folder_child = None;
        self.rebound = None;
        self.tile_drag_settle = None;
        if self.view_mode != ViewMode::Tiles {
            if let Some(index) = self.list_entry_at(x, y) {
                self.selection.click(index, false, false);
                self.open_entry(index, ctrl);
            }
            return;
        }
        if let Some(hit) = self.group_header_hit_at(x, y) {
            if let GroupHeaderHit::Rename(group_index) = hit {
                let _ = self.begin_rename_group(group_index);
            }
            return;
        }
        if self.folder_list_scrollbar_at(x, y).is_some() {
            return;
        }
        if let Some((tile_index, row)) = self.folder_list_row_at(x, y) {
            if self.select_folder_row(tile_index, row) {
                let _ = self.open_folder_row_entry(tile_index, row);
            }
            return;
        }
        if let Some(index) = self.tile_at(x, y) {
            self.selection.click(index, false, false);
            self.open_entry(index, ctrl);
        }
    }

    pub fn on_wheel(&mut self, x: i32, y: i32, wheel_delta: i32) -> bool {
        let geometry = self.geometry();
        if self.nav_panel.is_open() {
            match self.nav_panel {
                NavPanel::Search => {
                    if self.sys_search_layout().panel.contains(x as f32, y as f32) {
                        let _ = self.handle_sys_search_wheel(wheel_delta);
                    }
                }
                NavPanel::Power | NavPanel::Account | NavPanel::Closed => {}
            }
            return true;
        }
        if geometry.nav_rail_contains(x, y) {
            return true;
        }
        if geometry
            .start_app_tree_bounds
            .is_some_and(|r| point_in_rect(&r, x, y))
        {
            let steps = wheel_delta as f32 / 120.0;
            let maximum = self.start_tree_max_scroll_dip();
            let next = (self.start_tree_scroll_target_dip
                - steps * bicktop_core::tile_ui::WHEEL_STEP_DIP)
                .clamp(0.0, maximum);
            let changed = (next - self.start_tree_scroll_target_dip).abs() > 0.01;
            self.start_tree_scroll_target_dip = next;
            if wheel_delta % 120 != 0 || self.animation_scale() <= 0.0 {
                self.start_tree_scroll_dip = next;
            }
            self.sync_visible_icons();
            return changed;
        }
        if self.view_mode != ViewMode::Tiles {
            let list = self.list_geometry();
            if !list.bounds.contains(x as f32, y as f32) {
                return false;
            }
            let steps = wheel_delta as f32 / 120.0;
            let maximum = self.list_max_scroll_dip();
            let next = (self.list_scroll_target_dip
                - steps * bicktop_core::tile_ui::WHEEL_STEP_DIP)
                .clamp(0.0, maximum);
            self.list_scroll_target_dip = next;
            if wheel_delta % 120 != 0 || self.animation_scale() <= 0.0 {
                self.list_scroll_dip = next;
            }
            self.sync_visible_icons();
            return true;
        }

        let mut wheel_delta = wheel_delta;
        let direct = wheel_delta % 120 != 0;
        if let Some((layout, key, target)) = self.folder_list_wheel_target_at(x, y) {
            let (next_scroll, residual) = layout.apply_wheel(target, wheel_delta);
            let was_hidden = self
                .folder_scrollbar_idle_ms
                .get(&key)
                .copied()
                .unwrap_or(SCROLLBAR_HIDDEN_IDLE_MS)
                >= SCROLLBAR_HIDDEN_IDLE_MS;
            let changed = self.set_folder_list_scroll_target(&key, &layout, next_scroll);
            if direct {
                let _ = self.set_folder_list_scroll_visual(&key, &layout, next_scroll);
            }
            self.folder_scrollbar_idle_ms.insert(key, 0);
            if changed {
                self.refresh_visible_folder_snapshots();
            }
            if was_hidden && layout.max_scroll() > 0.0 {
                return true;
            }
            if residual == 0 {
                return true;
            }
            wheel_delta = residual;
        }
        if x as f32 >= geometry.grid.viewport_right
            || y as f32 <= geometry.grid.grid_top
            || y as f32 >= geometry.grid.grid_bottom
        {
            return false;
        }
        let steps = wheel_delta as f32 / 120.0;
        let maximum = geometry.grid.max_scroll_dip(&self.tile_board);
        let next = (self.scroll_target_dip - steps * bicktop_core::tile_ui::WHEEL_STEP_DIP)
            .clamp(0.0, maximum);
        let changed = (next - self.scroll_target_dip).abs() > 0.01;
        let was_hidden = self.scrollbar_idle_ms >= SCROLLBAR_HIDDEN_IDLE_MS;
        self.scroll_target_dip = next;
        if direct || self.animation_scale() <= 0.0 {
            self.scroll_dip = next;
        }
        self.scrollbar_idle_ms = 0;
        let has_preview_folders = self.tile_board.tiles.iter().any(|t| {
            t.kind == TileSourceKind::Folder && matches!(t.size, TileSize::Large | TileSize::Wide)
        });
        if has_preview_folders {
            self.refresh_visible_folder_snapshots();
        }
        changed || (was_hidden && maximum > 0.0)
    }

    fn try_begin_tile_resize(&mut self, index: usize, x: i32, y: i32) -> bool {
        let Some(tile) = self.tile_board.tiles.get(index) else {
            return false;
        };
        let grid = self.geometry().grid;
        let layout = grid.grouped_layout(&self.tile_board);
        let Some(placement) = layout
            .placements
            .iter()
            .find(|item| item.tile_index == index)
        else {
            return false;
        };
        let scale = grid.scale.max(0.1);
        let x_dip = (x as f32 - grid.grid_left) / scale;
        let y_dip = (y as f32 - grid.grid_top) / scale + self.scroll_dip;
        let in_corner = x_dip >= placement.rect.x + placement.rect.width - 12.0
            && y_dip >= placement.rect.y + placement.rect.height - 12.0;
        let alt_down = !cfg!(test)
            && (unsafe {
                windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(i32::from(
                    windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU.0,
                ))
            } & 0x8000_u16 as i16)
                != 0;
        if !in_corner && !alt_down {
            return false;
        }
        let initial_size = tile.size;
        let max_cols = grid
            .columns
            .saturating_sub(placement.column)
            .min(u16::from(bicktop_core::CUSTOM_TILE_MAX_COLS))
            .max(1) as u8;
        self.active_tile_resize = Some(ActiveTileResize {
            tile_index: index,
            origin_dip: (placement.rect.x, placement.rect.y),
            initial_size,
            preview_size: initial_size,
            max_cols,
        });
        self.status_text = format!("拖动调整磁贴大小：{}", initial_size.display_label());
        self.status_is_error = false;
        true
    }

    fn update_active_tile_resize_pointer(&mut self, x: i32, y: i32) -> bool {
        if self.active_tile_resize.is_none() {
            return false;
        }
        let grid = self.geometry().grid;
        let scroll_dip = self.scroll_dip;
        let Some(resize) = self.active_tile_resize.as_mut() else {
            return false;
        };
        let scale = grid.scale.max(0.1);
        let x_dip = (x as f32 - grid.grid_left) / scale;
        let y_dip = (y as f32 - grid.grid_top) / scale + scroll_dip;
        let gap = grid.tile_gap_dip.clamp(0.0, 16.0);
        let stride = bicktop_core::GRID_UNIT_DIP + gap;
        let raw_cols = ((x_dip - resize.origin_dip.0 + gap) / stride)
            .ceil()
            .max(1.0) as u8;
        let raw_rows = ((y_dip - resize.origin_dip.1 + gap) / stride)
            .ceil()
            .max(1.0) as u8;
        let next = TileSize::custom(raw_cols.min(resize.max_cols), raw_rows);
        if next == resize.preview_size {
            return false;
        }
        resize.preview_size = next;
        self.status_text = format!("调整磁贴大小：{}", next.display_label());
        self.status_is_error = false;
        true
    }
}
