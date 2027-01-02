use super::*;

impl App {
    pub(super) fn group_header_hit_at(&self, x: i32, y: i32) -> Option<GroupHeaderHit> {
        let grid = self.geometry().grid;
        let index = self.group_header_at(x, y)?;
        let scale = grid.scale.max(0.1);
        let x_dip = (x as f32 - grid.grid_left) / scale;
        let layout = grid.grouped_layout(&self.tile_board);
        let rect = layout.groups.get(index)?.header_rect;
        let local_x = x_dip - rect.x;
        Some(if local_x <= GROUP_HEADER_COLLAPSE_WIDTH_DIP {
            GroupHeaderHit::Collapse(index)
        } else if local_x >= rect.width - GROUP_HEADER_GRIP_WIDTH_DIP {
            GroupHeaderHit::Drag(index)
        } else {
            GroupHeaderHit::Rename(index)
        })
    }

    #[must_use]
    pub fn is_group_drag_handle_at(&self, x: i32, y: i32) -> bool {
        matches!(
            self.group_header_hit_at(x, y),
            Some(GroupHeaderHit::Drag(_))
        )
    }

    #[must_use]
    pub fn nav_consumes_pointer(&self, x: i32, y: i32) -> bool {
        self.geometry().nav_consumes_pointer(x, y, self.nav_panel)
    }

    pub fn close_nav_panel(&mut self) -> bool {
        let open_panel = self.nav_panel;
        let changed = open_panel.is_open()
            || self.closing_nav_panel.is_some()
            || self.hovered_rail_item.is_some()
            || self.pressed_rail_item.is_some();
        if open_panel.is_open() {
            let duration = self.scaled_ui_duration(NAV_PANEL_EXIT_MS);
            if duration > 0 {
                self.closing_nav_panel = Some(open_panel);
                self.nav_panel_elapsed_ms = 0;
                self.nav_panel_duration_ms = duration;
            } else {
                self.closing_nav_panel = None;
                self.nav_panel_elapsed_ms = 0;
                self.nav_panel_duration_ms = 0;
            }
        }
        self.nav_panel = NavPanel::Closed;
        self.pressed_rail_item = None;
        self.hovered_search_row = None;
        self.pressed_search_row = None;
        self.sys_search_menu_open = false;
        self.sys_search_menu_anchor = None;
        self.sys_search_menu_hovered = None;
        self.hovered_power_row = None;
        self.pressed_power_row = None;
        self.hovered_account_row = None;
        self.pressed_account_row = None;
        if !self
            .geometry()
            .rail_layout
            .contains(self.pointer_x, self.pointer_y)
        {
            self.rail_hover_dwell_ms = 0;
            self.rail_expanded_target = false;
        }
        self.shell_focus_target = ShellFocusTarget::Canvas;
        self.letter_index_open = false;
        changed
    }

    /// Clears ordinary status text while preserving an actionable error.
    pub fn clear_regular_status(&mut self) {
        if !self.status_is_error {
            self.status_text.clear();
        }
    }

    pub(super) fn activate_rail_item(&mut self, item: RailItem) -> bool {
        match item {
            RailItem::ViewToggle => {
                let _ = self.close_nav_panel();
                let next = if self.view_mode == ViewMode::Tiles {
                    ViewMode::List
                } else {
                    ViewMode::Tiles
                };
                self.change_view_mode(next);
                true
            }
            RailItem::Power => {
                if self.nav_panel == NavPanel::Power {
                    let _ = self.close_nav_panel();
                } else {
                    self.open_nav_panel(NavPanel::Power);
                }
                true
            }
            RailItem::Account => {
                if self.nav_panel == NavPanel::Account {
                    let _ = self.close_nav_panel();
                } else {
                    self.open_nav_panel(NavPanel::Account);
                }
                true
            }
            RailItem::Settings
            | RailItem::Explorer
            | RailItem::Documents
            | RailItem::Downloads
            | RailItem::Music
            | RailItem::Pictures
            | RailItem::Videos
            | RailItem::Network
            | RailItem::PersonalFolder => {
                let _ = self.close_nav_panel();
                if let Err(error) = crate::power::open_rail_shortcut(item) {
                    self.status_text = format!("无法打开{}：{error}", item.label());
                    self.status_is_error = true;
                } else if self.run_mode == RunMode::Start && !self.import_mode {
                    crate::start_mode::request_collapse();
                }
                true
            }
        }
    }

    #[allow(dead_code)]
    pub fn request_windows_search(&mut self) {
        self.close_context_menu();
        self.close_list_popups();
        let _ = self.close_nav_panel();
        self.windows_search_pending = true;
    }

    pub(super) fn open_nav_panel(&mut self, panel: NavPanel) {
        if !panel.is_open() {
            return;
        }
        self.close_context_menu();
        self.close_list_popups();
        self.closing_nav_panel = None;
        self.nav_panel = panel;
        self.nav_panel_elapsed_ms = 0;
        self.nav_panel_duration_ms = self.scaled_ui_duration(match panel {
            NavPanel::Search => NAV_PANEL_ENTER_MS,
            NavPanel::Power | NavPanel::Account => NAV_POWER_ENTER_MS,
            NavPanel::Closed => 0,
        });
        self.pressed_rail_item = None;
        match panel {
            NavPanel::Search => {
                self.shell_focus_target = ShellFocusTarget::SearchInput;
                self.sys_search_menu_open = false;
                self.sys_search_menu_anchor = None;
                self.sys_search_menu_hovered = None;
                self.sys_search_scroll_dip = 0.0;
                self.refresh_system_search();
                self.refresh_search_results();
                self.resize_search_panel_to_content();
                self.search_scroll_dip = 0.0;
                self.ensure_search_selection_visible();
            }
            NavPanel::Power => {
                self.power_selection = self.power_selection.min(PowerCommand::ALL.len() - 1);
                self.shell_focus_target = ShellFocusTarget::PowerRow(self.power_selection);
            }
            NavPanel::Account => {
                self.account_selection = self.account_selection.min(AccountCommand::ALL.len() - 1);
                self.shell_focus_target = ShellFocusTarget::AccountRow(self.account_selection);
            }
            NavPanel::Closed => {}
        }
    }

    pub fn change_view_mode(&mut self, mode: ViewMode) -> bool {
        if self.view_mode == mode {
            self.shell_focus_target = ShellFocusTarget::Canvas;
            return false;
        }
        let (selected_ids, focused_id) = self.selection_tile_ids();
        let interrupted_progress =
            if self.previous_view.is_some() && self.view_transition_duration_ms > 0 {
                bicktop_core::nav_view_enter_progress(
                    self.view_transition_elapsed_ms,
                    self.view_transition_duration_ms,
                )
                .clamp(0.0, 1.0)
            } else {
                1.0
            };
        let duration = self.scaled_view_switch_duration(NAV_VIEW_TRANSITION_MS);
        self.previous_view = (duration > 0).then_some(self.view_mode);
        self.view_mode = mode;
        self.view_transition_elapsed_ms = 0;
        self.view_transition_duration_ms = duration;
        self.view_transition_old_opacity = interrupted_progress;
        self.hovered = None;
        self.hovered_group_header = None;
        self.pressed = None;
        self.pressed_folder_child = None;
        self.active_folder_child_drag = None;
        self.rebound = None;
        self.hovered_list_tile = None;
        self.pressed_list_tile = None;
        self.letter_index_open = false;
        self.selected_folder_row = None;
        self.hovered_folder_row = None;
        self.restore_selection_tile_ids(&selected_ids, focused_id.as_deref());
        self.shell_focus_target = ShellFocusTarget::Canvas;
        self.refresh_list_model();
        self.clamp_scroll();
        self.refresh_visible_folder_snapshots();
        true
    }

    pub(super) fn refresh_search_results(&mut self) {
        let selected_id = self
            .search_results
            .selected_entry(self.search_selection)
            .and_then(|entry| self.tile_board.tiles.get(entry.tile_index))
            .map(|tile| tile.id.clone());
        self.search_results = search_tiles(&self.tile_board, self.search_input.query());
        let entries = self.search_results.entries();
        self.search_selection = selected_id
            .and_then(|id| {
                entries.iter().position(|entry| {
                    self.tile_board
                        .tiles
                        .get(entry.tile_index)
                        .is_some_and(|tile| tile.id == id)
                })
            })
            .or_else(|| (!entries.is_empty()).then_some(0));
        self.resize_search_panel_to_content();
        let maximum = self.search_max_scroll_dip();
        self.search_scroll_dip = self.search_scroll_dip.clamp(0.0, maximum);
    }

    pub fn handle_list_popup_key(&mut self, key: u16) -> bool {
        if self.view_mode != ViewMode::List {
            return false;
        }
        if key == VK_ESCAPE.0 && (self.list_sort_open || self.letter_index_open) {
            let _ = self.close_list_popups();
            self.shell_focus_target = ShellFocusTarget::Canvas;
            return true;
        }
        false
    }

    /// Opens Bicktop's integrated system search and inserts the typed UTF-16 unit.
    pub fn begin_search_with_utf16(&mut self, unit: u16) -> bool {
        if (0x0000..=0x001f).contains(&unit) || unit == 0x007f {
            return false;
        }
        if self.nav_panel != NavPanel::Search {
            self.open_nav_panel(NavPanel::Search);
        }
        self.search_input_utf16(unit)
    }

    pub fn search_input_utf16(&mut self, unit: u16) -> bool {
        if self.nav_panel != NavPanel::Search {
            return false;
        }
        self.shell_focus_target = ShellFocusTarget::SearchInput;
        if self.search_input.push_utf16(unit) {
            self.sys_search_selected = Some(0);
            self.sys_search_scroll_dip = 0.0;
            self.sys_search_menu_open = false;
            self.refresh_system_search();
            self.refresh_search_results();
            self.ensure_search_selection_visible();
            true
        } else {
            false
        }
    }

    pub fn search_backspace(&mut self) -> bool {
        if self.nav_panel != NavPanel::Search || !self.search_input.backspace() {
            return false;
        }
        self.sys_search_selected = None;
        self.sys_search_scroll_dip = 0.0;
        self.refresh_system_search();
        self.refresh_search_results();
        self.ensure_search_selection_visible();
        true
    }

    pub(super) fn search_delete_or_clear(&mut self) -> bool {
        if self.nav_panel != NavPanel::Search || !self.search_input.clear() {
            return false;
        }
        self.sys_search_selected = None;
        self.sys_search_scroll_dip = 0.0;
        self.refresh_system_search();
        self.refresh_search_results();
        self.search_scroll_dip = 0.0;
        true
    }

    pub(super) fn ensure_search_selection_visible(&mut self) {
        let Some(index) = self.search_selection else {
            return;
        };
        let geometry = self.geometry();
        let Some(viewport) = geometry.nav_panel_content_viewport(NavPanel::Search) else {
            return;
        };
        let scale = geometry.scale.max(0.1);
        let viewport_height = (viewport.bottom - viewport.top).max(0) as f32 / scale;
        let layout = layout_search_rows(&self.search_results);
        let Some((top, bottom)) = layout.keyboard_row_rect(index, 0.0) else {
            return;
        };
        let maximum = self.search_max_scroll_dip();
        let mut next = self.search_scroll_dip.clamp(0.0, maximum);
        if top < next {
            next = top;
        } else if bottom > next + viewport_height {
            next = bottom - viewport_height;
        }
        self.search_scroll_dip = next.clamp(0.0, maximum);
    }

    pub(super) fn execute_search_selection(&mut self) -> bool {
        if let Some(calc) = self.search_results.calc_result.clone() {
            copy_text_to_clipboard(self.hwnd, &calc);
            self.status_text = format!("已复制结果：{calc}");
            self.status_is_error = false;
            let _ = self.close_nav_panel();
            if self.run_mode == RunMode::Start {
                crate::start_mode::request_collapse();
            }
            return true;
        }
        let Some(entry) = self.search_results.selected_entry(self.search_selection) else {
            return false;
        };
        let index = entry.tile_index;
        let _ = self.close_nav_panel();
        self.open_entry(index, false);
        if self.run_mode == RunMode::Start {
            crate::start_mode::request_collapse();
        }
        true
    }

    pub fn open_start_search(&mut self) {
        self.request_windows_search();
    }

    pub(super) fn execute_power_row(&mut self, row_index: usize) -> bool {
        self.execute_power_row_with(row_index, crate::power::execute)
    }

    pub(super) fn execute_power_row_with<F>(&mut self, row_index: usize, executor: F) -> bool
    where
        F: FnOnce(PowerCommand) -> Result<(), String>,
    {
        let Some(command) = PowerCommand::ALL.get(row_index).copied() else {
            return false;
        };
        let _ = self.close_nav_panel();
        if let Err(error) = executor(command) {
            self.status_text = format!("无法执行电源操作：{error}");
            self.status_is_error = true;
        }
        true
    }

    pub(super) fn execute_account_row(&mut self, row_index: usize) -> bool {
        let Some(command) = AccountCommand::ALL.get(row_index).copied() else {
            return false;
        };
        let _ = self.close_nav_panel();
        if let Err(error) = crate::power::execute_account(command) {
            self.status_text = format!("无法执行账户操作：{error}");
            self.status_is_error = true;
        } else if self.run_mode == RunMode::Start && !self.import_mode {
            crate::start_mode::request_collapse();
        }
        true
    }

    pub(crate) fn start_tree_rows(&self) -> (Vec<bicktop_core::StartAppRow>, f32) {
        flatten_start_app_tree(&self.start_app_tree, &self.start_tree_expanded_folders)
    }

    pub(crate) fn start_tree_max_scroll_dip(&self) -> f32 {
        let geometry = self.geometry();
        let Some(bounds) = geometry.start_app_tree_bounds else {
            return 0.0;
        };
        let (_, content_h) = self.start_tree_rows();
        let view_h = (bounds.bottom - bounds.top).max(0) as f32 / geometry.scale.max(0.1);
        (content_h - view_h).max(0.0)
    }

    pub(crate) fn start_tree_row_at(&self, x: i32, y: i32) -> Option<usize> {
        let geometry = self.geometry();
        let bounds = geometry.start_app_tree_bounds?;
        if !point_in_rect(&bounds, x, y) || geometry.nav_rail_contains(x, y) {
            return None;
        }
        let scale = geometry.scale.max(0.1);
        let y_dip = (y - bounds.top) as f32 / scale + self.start_tree_scroll_dip;
        let (rows, _) = self.start_tree_rows();
        rows.iter()
            .position(|r| y_dip >= r.y_dip && y_dip < r.y_dip + r.height_dip)
    }

    pub(super) fn activate_start_tree_row(&mut self, row_index: usize) -> bool {
        let (rows, _) = self.start_tree_rows();
        let Some(row) = rows.get(row_index) else {
            return false;
        };
        match &row.kind {
            StartAppRowKind::GroupHeader { .. } => false,
            StartAppRowKind::Folder { key, .. } => {
                if !self.start_tree_expanded_folders.remove(key) {
                    self.start_tree_expanded_folders.insert(key.clone());
                }
                let max = self.start_tree_max_scroll_dip();
                self.start_tree_scroll_target_dip =
                    self.start_tree_scroll_target_dip.clamp(0.0, max);
                self.start_tree_scroll_dip = self.start_tree_scroll_dip.clamp(0.0, max);
                self.sync_visible_icons();
                true
            }
            StartAppRowKind::App { item, .. } => {
                let target = item.target.clone();
                self.launch_target_raw(&target);
                if self.run_mode == RunMode::Start && !self.import_mode {
                    crate::start_mode::request_collapse();
                }
                true
            }
        }
    }

    pub(crate) fn launch_target_raw(&mut self, target: &str) {
        let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(
                Some(self.hwnd),
                windows::core::w!("open"),
                windows::core::PCWSTR(wide.as_ptr()),
                windows::core::PCWSTR::null(),
                windows::core::PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if res.0 as isize <= 32 {
            self.status_text = format!("无法打开：{target}");
            self.status_is_error = true;
        }
    }

    pub(crate) fn panel_row_at_pointer(&self, panel: NavPanel, x: i32, y: i32) -> Option<usize> {
        let geometry = self.geometry();
        match panel {
            NavPanel::Search => {
                let viewport = geometry.nav_panel_content_viewport(panel)?;
                if !point_in_rect(&viewport, x, y) {
                    return None;
                }
                let scale = geometry.scale.max(0.1);
                let y_dip = (y - viewport.top) as f32 / scale;
                let layout = layout_search_rows(&self.search_results);
                let row = layout.row_at(y_dip, self.search_scroll_dip)?;
                layout.rows.get(row)?.keyboard_index
            }
            NavPanel::Power => geometry.power_menu.row_at(x, y),
            NavPanel::Account => geometry.account_menu.row_at(x, y),
            NavPanel::Closed => None,
        }
    }

    pub(super) fn handle_nav_lbutton_down(&mut self, x: i32, y: i32) -> bool {
        let geometry = self.geometry();
        if let Some(item) = geometry.rail_item_at(x, y) {
            self.pressed_rail_item = Some(item);
            self.hovered_rail_item = Some(item);
            return true;
        }
        if geometry.nav_rail_contains(x, y) {
            return true;
        }
        if self.nav_panel.is_open() {
            let panel = self.nav_panel;
            if panel == NavPanel::Search {
                if self.handle_sys_search_lbutton_down(x, y)
                    || geometry.nav_panel_contains(panel, x, y)
                {
                    return true;
                }
                let starts_on_canvas_target = self.run_mode == RunMode::Start
                    && match self.view_mode {
                        ViewMode::Tiles => self.tile_at(x, y).is_some(),
                        ViewMode::List => self.list_entry_at(x, y).is_some(),
                    };
                let _ = self.close_nav_panel();
                return !starts_on_canvas_target;
            }
            if !geometry.nav_panel_contains(panel, x, y) {
                let starts_on_canvas_target = self.run_mode == RunMode::Start
                    && match self.view_mode {
                        ViewMode::Tiles => self.tile_at(x, y).is_some(),
                        ViewMode::List => self.list_entry_at(x, y).is_some(),
                    };
                let _ = self.close_nav_panel();
                return !starts_on_canvas_target;
            }
            let row = self.panel_row_at_pointer(panel, x, y);
            match panel {
                NavPanel::Search => {
                    self.search_selection = row.or(self.search_selection);
                    self.hovered_search_row = row;
                    self.pressed_search_row = row;
                }
                NavPanel::Power => {
                    self.power_selection = row.unwrap_or(self.power_selection);
                    self.hovered_power_row = row;
                    self.pressed_power_row = row;
                    if let Some(index) = row {
                        self.shell_focus_target = ShellFocusTarget::PowerRow(index);
                    }
                }
                NavPanel::Account => {
                    self.account_selection = row.unwrap_or(self.account_selection);
                    self.hovered_account_row = row;
                    self.pressed_account_row = row;
                    if let Some(index) = row {
                        self.shell_focus_target = ShellFocusTarget::AccountRow(index);
                    }
                }
                NavPanel::Closed => {}
            }
            return true;
        }
        if let Some(row) = self.start_tree_row_at(x, y) {
            self.pressed_start_tree_row = Some(row);
            self.hovered_start_tree_row = Some(row);
            let (rows, _) = self.start_tree_rows();
            if let Some(StartAppRowKind::App { item, .. }) = rows.get(row).map(|r| &r.kind) {
                self.pressed_start_tree_drag = Some(StartTreePressState {
                    title: item.title.clone(),
                    target: item.target.clone(),
                    kind: item.kind,
                    start_x: x,
                    start_y: y,
                });
                acquire_window_capture(self.hwnd);
            }
            return true;
        }
        geometry
            .start_app_tree_bounds
            .is_some_and(|r| point_in_rect(&r, x, y))
    }

    pub(super) fn handle_nav_lbutton_up(&mut self, x: i32, y: i32) -> bool {
        let geometry = self.geometry();
        if let Some(item) = self.pressed_rail_item.take() {
            if geometry.rail_item_at(x, y) == Some(item) {
                self.keyboard_focus_visible = false;
                let _ = self.activate_rail_item(item);
                if self.nav_panel == NavPanel::Closed && item != RailItem::Settings {
                    self.hovered_rail_item = Some(item);
                }
            } else {
                self.hovered_rail_item = geometry.rail_item_at(x, y);
            }
            return true;
        }
        if let Some(row) = self.pressed_start_tree_row.take() {
            if self.start_tree_row_at(x, y) == Some(row) {
                let _ = self.activate_start_tree_row(row);
            }
            return true;
        }
        if let Some(row) = self.pressed_search_row.take() {
            if self.panel_row_at_pointer(NavPanel::Search, x, y) == Some(row) {
                self.search_selection = Some(row);
                let _ = self.execute_search_selection();
            }
            return true;
        }
        if let Some(row) = self.pressed_power_row.take() {
            if self.panel_row_at_pointer(NavPanel::Power, x, y) == Some(row) {
                self.power_selection = row;
                let _ = self.execute_power_row(row);
            }
            return true;
        }
        if let Some(row) = self.pressed_account_row.take() {
            if self.panel_row_at_pointer(NavPanel::Account, x, y) == Some(row) {
                self.account_selection = row;
                let _ = self.execute_account_row(row);
            }
            return true;
        }
        self.nav_consumes_pointer(x, y)
    }

    pub(super) fn handle_nav_pointer_move(&mut self, x: i32, y: i32) -> bool {
        let geometry = self.geometry();
        let previous_item = self.hovered_rail_item;
        let previous_tree = self.hovered_start_tree_row;
        self.hovered_rail_item = geometry.rail_item_at(x, y);
        let in_collapsed = geometry.rail_layout.collapsed_contains(x, y);
        let in_expanded = geometry.rail_layout.contains(x, y);
        let keep_expanded = matches!(self.nav_panel, NavPanel::Power | NavPanel::Account)
            || (self.rail_expand_progress > 0.05 && in_expanded);
        if in_collapsed || keep_expanded {
            if keep_expanded {
                self.rail_expanded_target = true;
            }
        } else {
            self.rail_hover_dwell_ms = 0;
            self.rail_expanded_target = false;
        }

        if self.nav_panel.is_open() {
            let panel = self.nav_panel;
            if panel == NavPanel::Search {
                return self.handle_sys_search_pointer_move(x, y);
            }
            let row = if geometry.nav_panel_contains(panel, x, y) {
                self.panel_row_at_pointer(panel, x, y)
            } else {
                None
            };
            self.hovered_search_row = (panel == NavPanel::Search).then_some(row).flatten();
            self.hovered_power_row = (panel == NavPanel::Power).then_some(row).flatten();
            self.hovered_account_row = (panel == NavPanel::Account).then_some(row).flatten();
            return true;
        }
        self.hovered_search_row = None;
        self.hovered_power_row = None;
        self.hovered_account_row = None;
        self.start_tree_hovered = !self.nav_panel.is_open()
            && self.rail_expand_progress <= 0.25
            && geometry
                .start_app_tree_bounds
                .is_some_and(|r| point_in_rect(&r, x, y))
            && !geometry.nav_rail_contains(x, y);
        self.hovered_start_tree_row = if self.start_tree_hovered {
            self.start_tree_row_at(x, y)
        } else {
            None
        };
        (previous_item != self.hovered_rail_item) || (previous_tree != self.hovered_start_tree_row)
    }

    pub fn handle_nav_panel_key(&mut self, key: u16) -> bool {
        let panel = self.nav_panel;
        if !panel.is_open() {
            return false;
        }
        if panel == NavPanel::Search {
            return self.handle_sys_search_key(key);
        }
        if key == VK_ESCAPE.0 {
            let _ = self.close_nav_panel();
            return true;
        }
        match panel {
            NavPanel::Search => match key {
                value if value == VK_BACK.0 => {
                    let _ = self.search_backspace();
                }
                value if value == VK_DELETE.0 => {
                    let _ = self.search_delete_or_clear();
                }
                value if value == VK_UP.0 => {
                    self.search_selection = move_search_selection(
                        self.search_selection,
                        self.search_results.result_count(),
                        false,
                    );
                    self.ensure_search_selection_visible();
                }
                value if value == VK_DOWN.0 => {
                    self.search_selection = move_search_selection(
                        self.search_selection,
                        self.search_results.result_count(),
                        true,
                    );
                    self.ensure_search_selection_visible();
                }
                value if value == VK_HOME.0 => {
                    self.search_selection = (!self.search_results.is_empty()).then_some(0);
                    self.ensure_search_selection_visible();
                }
                value if value == VK_END.0 => {
                    self.search_selection = self.search_results.result_count().checked_sub(1);
                    self.ensure_search_selection_visible();
                }
                value if value == VK_RETURN.0 => {
                    let _ = self.execute_search_selection();
                }
                _ => {}
            },
            NavPanel::Power => {
                let count = PowerCommand::ALL.len();
                match key {
                    value if value == VK_UP.0 => {
                        self.power_selection = if self.power_selection == 0 {
                            count - 1
                        } else {
                            self.power_selection - 1
                        };
                    }
                    value if value == VK_DOWN.0 => {
                        self.power_selection = (self.power_selection + 1) % count;
                    }
                    value if value == VK_HOME.0 => self.power_selection = 0,
                    value if value == VK_END.0 => self.power_selection = count - 1,
                    value if value == VK_RETURN.0 || value == VK_SPACE.0 => {
                        let _ = self.execute_power_row(self.power_selection);
                    }
                    _ => {}
                }
                if self.nav_panel == NavPanel::Power {
                    self.shell_focus_target = ShellFocusTarget::PowerRow(self.power_selection);
                }
            }
            NavPanel::Account => {
                let count = AccountCommand::ALL.len();
                match key {
                    value if value == VK_UP.0 => {
                        self.account_selection = if self.account_selection == 0 {
                            count - 1
                        } else {
                            self.account_selection - 1
                        };
                    }
                    value if value == VK_DOWN.0 => {
                        self.account_selection = (self.account_selection + 1) % count;
                    }
                    value if value == VK_HOME.0 => self.account_selection = 0,
                    value if value == VK_END.0 => self.account_selection = count - 1,
                    value if value == VK_RETURN.0 || value == VK_SPACE.0 => {
                        let _ = self.execute_account_row(self.account_selection);
                    }
                    _ => {}
                }
                if self.nav_panel == NavPanel::Account {
                    self.shell_focus_target = ShellFocusTarget::AccountRow(self.account_selection);
                }
            }
            NavPanel::Closed => return false,
        }
        true
    }

    /// Clears input state that belongs to a transient popup after focus loss.
    pub fn clear_transient_input(&mut self) {
        self.context_menu = None;
        self.context_menu_pointer_consumed = false;
        self.closing_nav_panel = None;
        self.nav_panel = NavPanel::Closed;
        self.hovered_rail_item = None;
        self.pressed_rail_item = None;
        self.hovered_search_row = None;
        self.pressed_search_row = None;
        self.sys_search_menu_open = false;
        self.sys_search_menu_anchor = None;
        self.sys_search_menu_hovered = None;
        self.hovered_power_row = None;
        self.pressed_power_row = None;
        self.hovered_account_row = None;
        self.pressed_account_row = None;
        self.rail_hover_dwell_ms = 0;
        self.rail_expanded_target = false;
        self.rail_expand_progress = 0.0;
        self.hovered_start_tree_row = None;
        self.pressed_start_tree_row = None;
        self.pressed_start_tree_drag = None;
        self.active_start_tree_drag = None;
        self.start_tree_hovered = false;
        self.start_tree_scrollbar_opacity = 0.0;
        self.start_tree_hover_visual_row = None;
        self.start_tree_hover_outgoing_row = None;
        self.hovered_list_tile = None;
        self.pressed_list_tile = None;
        self.letter_index_open = false;
        self.hovered = None;
        self.hovered_group_header = None;
        self.hovered_folder_row = None;
        self.shell_focus_target = ShellFocusTarget::Canvas;
        self.keyboard_focus_visible = false;
        self.pending_high_surrogate = None;
    }
    pub(super) fn update_active_start_tree_drag_pointer(&mut self, x: i32, y: i32) -> bool {
        self.pointer_x = x;
        self.pointer_y = y;
        let grid = self.geometry().grid;
        let scale = grid.scale.max(0.1);
        let over_canvas = (x as f32) >= grid.viewport_left && (x as f32) <= grid.viewport_right;
        let (drop_preview_rect_dip, target_group_id, target_col, target_row) = if over_canvas {
            let layout = self.active_grouped_layout();
            let px_dip = (x as f32 - grid.grid_left) / scale;
            let py_dip = (y as f32 - grid.grid_top) / scale + self.scroll_dip;
            let gap = grid.tile_gap_dip.clamp(0.0, 16.0);
            let stride = (bicktop_core::GRID_UNIT_DIP + gap).max(1.0);
            let (col_span, row_span) = self.settings.default_tile_size.footprint();
            let col_span = col_span.min(layout.columns).max(1);
            let max_col = layout.columns.saturating_sub(col_span);
            let target_group = layout
                .groups
                .iter()
                .filter(|g| !g.collapsed)
                .find(|g| {
                    px_dip >= g.header_rect.x
                        && px_dip <= g.header_rect.x + g.header_rect.width
                        && py_dip >= g.header_rect.y
                        && py_dip <= g.content_bottom + stride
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
                            let ad = (px_dip - acx).powi(2) + (py_dip - acy).powi(2);
                            let bd = (px_dip - bcx).powi(2) + (py_dip - bcy).powi(2);
                            ad.total_cmp(&bd)
                        })
                });
            if let Some(group) = target_group {
                let content_top = group.header_rect.y
                    + group.header_rect.height
                    + bicktop_core::GROUP_CONTENT_GAP_DIP;
                let w = f32::from(col_span) * bicktop_core::GRID_UNIT_DIP
                    + f32::from(col_span.saturating_sub(1)) * gap;
                let h = f32::from(row_span) * bicktop_core::GRID_UNIT_DIP
                    + f32::from(row_span.saturating_sub(1)) * gap;
                let col = ((px_dip - w * 0.5 - group.header_rect.x) / stride)
                    .round()
                    .clamp(0.0, f32::from(max_col)) as u16;
                let row = ((py_dip - h * 0.5 - content_top) / stride)
                    .round()
                    .max(0.0)
                    .min(u16::MAX as f32) as u16;
                let rect = GridRect {
                    x: group.header_rect.x + f32::from(col) * stride,
                    y: content_top + f32::from(row) * stride,
                    width: w,
                    height: h,
                };
                (
                    Some(rect),
                    Some(group.group_id.clone()),
                    Some(col),
                    Some(row),
                )
            } else {
                (None, None, None, None)
            }
        } else {
            (None, None, None, None)
        };

        if let Some(drag) = self.active_start_tree_drag.as_mut() {
            drag.pointer_x = x;
            drag.pointer_y = y;
            drag.over_canvas = over_canvas;
            drag.drop_preview_rect_dip = drop_preview_rect_dip;
            drag.target_group_id = target_group_id;
            drag.target_col = target_col;
            drag.target_row = target_row;
        }
        self.status_text = if over_canvas {
            "松开以固定到此处".to_owned()
        } else {
            "拖到右侧磁贴区以固定".to_owned()
        };
        self.status_is_error = false;
        true
    }

    pub(super) fn finish_active_start_tree_drag(&mut self) -> bool {
        let Some(drag) = self.active_start_tree_drag.take() else {
            return false;
        };
        release_window_capture(self.hwnd);
        self.clear_regular_status();
        if !drag.over_canvas {
            return true;
        }
        let target_group = drag
            .target_group_id
            .filter(|id| self.tile_board.groups.iter().any(|g| &g.id == id))
            .unwrap_or_else(|| {
                self.tile_board
                    .groups
                    .first()
                    .map(|g| g.id.clone())
                    .unwrap_or_else(|| bicktop_core::DESKTOP_GROUP_ID.to_owned())
            });
        let norm = bicktop_core::normalize_target_key(&drag.target);
        self.push_undo_snapshot();
        if let Some(existing) = self
            .tile_board
            .tiles
            .iter_mut()
            .find(|t| bicktop_core::normalize_target_key(&t.target) == norm)
        {
            existing.group = target_group;
            existing.grid_col = drag.target_col;
            existing.grid_row = drag.target_row;
            self.status_text = format!("已移动已有磁贴：{}", drag.title);
            self.status_is_error = false;
        } else {
            let mut tile = Tile::new(
                drag.kind,
                drag.target.clone(),
                self.settings.default_tile_size,
                target_group,
            );
            tile.title_override = Some(drag.title.clone());
            tile.grid_col = drag.target_col;
            tile.grid_row = drag.target_row;
            self.tile_board.tiles.push(tile);
            self.status_text = format!("已固定到磁贴：{}", drag.title);
            self.status_is_error = false;
        }
        self.tiles_pending = true;
        self.sync_visible_icons();
        true
    }
}

pub(crate) fn copy_text_to_clipboard(hwnd: HWND, text: &str) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;

    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    // SAFETY: Standard Win32 clipboard sequence on the UI thread.
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(handle) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let ptr = GlobalLock(handle);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr.cast::<u16>(), wide.len());
                let _ = GlobalUnlock(handle);
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(handle.0)));
            }
        }
        let _ = CloseClipboard();
    }
}
