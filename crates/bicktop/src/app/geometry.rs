use super::*;

pub(crate) fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}

pub(crate) fn grid_rect_contains(rect: GridRect, x: f32, y: f32) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

pub(crate) fn menu_row_at(rows: &[Option<GridRect>], x: f32, y: f32) -> Option<usize> {
    rows.iter()
        .position(|row| row.is_some_and(|rect| grid_rect_contains(rect, x, y)))
}

impl CanvasScrollbarGeometry {
    #[must_use]
    pub fn max_scroll_dip(&self) -> f32 {
        (self.content_height_dip - self.viewport_height_dip).max(0.0)
    }

    #[must_use]
    pub fn thumb_height_px(&self) -> f32 {
        let track_height = (self.track_bottom - self.track_top).max(0.0);
        let content = self.content_height_dip.max(0.1);
        let fraction = (self.viewport_height_dip / content).clamp(0.0, 1.0);
        (track_height * fraction).clamp(
            (CANVAS_SCROLLBAR_MIN_THUMB_DIP * self.scale).min(track_height),
            track_height,
        )
    }

    #[must_use]
    pub fn thumb_top_px(&self, scroll_dip: f32) -> f32 {
        let track_height = (self.track_bottom - self.track_top).max(0.0);
        let thumb_height = self.thumb_height_px();
        let travel = (track_height - thumb_height).max(0.0);
        let maximum = self.max_scroll_dip();
        if maximum <= 0.0 || !scroll_dip.is_finite() {
            return self.track_top;
        }
        self.track_top + travel * (scroll_dip / maximum).clamp(0.0, 1.0)
    }

    #[must_use]
    pub fn hit_test(&self, x: f32, y: f32) -> bool {
        x >= self.hit_left && x <= self.hit_right && y >= self.track_top && y <= self.track_bottom
    }

    #[must_use]
    pub fn scroll_from_pointer_y(&self, pointer_y: f32, grab_offset_px: f32) -> f32 {
        let track_height = (self.track_bottom - self.track_top).max(0.0);
        let thumb_height = self.thumb_height_px();
        let travel = (track_height - thumb_height).max(0.0);
        if travel <= 0.0 {
            return 0.0;
        }
        let top = (pointer_y - grab_offset_px).clamp(self.track_top, self.track_top + travel);
        ((top - self.track_top) / travel) * self.max_scroll_dip()
    }
}

impl TileRevealState {
    pub(super) fn new_with_mode(
        tile_ids: &[String],
        scale: f32,
        mode: bicktop_core::TileRevealMode,
    ) -> Self {
        let timeline = RevealTimeline::new_with_mode(scale, mode);
        let order = tile_ids
            .iter()
            .enumerate()
            .map(|(index, id)| (id.clone(), index))
            .collect();
        Self {
            timeline,
            elapsed_ms: 0,
            order,
        }
    }

    pub(super) fn new(tile_ids: &[String], scale: f32) -> Self {
        Self::new_with_mode(tile_ids, scale, bicktop_core::TileRevealMode::Staggered)
    }

    pub(super) fn advance(&mut self, delta_ms: u32) -> bool {
        if !self.is_active() {
            return false;
        }
        self.elapsed_ms = self
            .elapsed_ms
            .saturating_add(delta_ms)
            .min(self.timeline.total_duration_ms());
        true
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        self.timeline.enabled() && self.elapsed_ms < self.timeline.total_duration_ms()
    }

    #[must_use]
    pub fn evaluate(&self, tile_id: &str) -> RevealItem {
        let Some(index) = self.order.get(tile_id).copied() else {
            return RevealItem {
                progress: 1.0,
                opacity: 1.0,
                offset_dip: 0.0,
            };
        };
        self.timeline.evaluate(index, self.elapsed_ms)
    }

    pub(super) fn finish(&mut self) {
        self.elapsed_ms = self.timeline.total_duration_ms();
    }

    pub(super) fn finished(tile_ids: &[String], scale: f32) -> Self {
        let mut state =
            Self::new_with_mode(tile_ids, scale, bicktop_core::TileRevealMode::Staggered);
        state.finish();
        state
    }
}

impl GridGeometry {
    #[must_use]
    pub fn grouped_layout(&self, board: &TileBoard) -> bicktop_core::GroupedLayout {
        bicktop_core::pack_grouped_with_metrics(
            board,
            self.columns,
            self.canvas_width_dip,
            self.tile_gap_dip,
            self.group_gap_dip,
        )
    }

    #[must_use]
    pub fn content_height_dip(&self, board: &TileBoard) -> f32 {
        self.grouped_layout(board).content_height
    }

    #[must_use]
    pub fn viewport_height_dip(&self) -> f32 {
        ((self.grid_bottom - self.grid_top) / self.scale.max(0.1)).max(0.0)
    }

    #[must_use]
    pub fn max_scroll_dip(&self, board: &TileBoard) -> f32 {
        (self.content_height_dip(board) - self.viewport_height_dip()).max(0.0)
    }

    #[cfg(test)]
    #[must_use]
    pub fn index_at(
        &self,
        x_px: i32,
        y_px: i32,
        scroll_dip: f32,
        board: &TileBoard,
    ) -> Option<usize> {
        let x = x_px as f32;
        let y = y_px as f32;
        if x < self.viewport_left
            || x >= self.viewport_right
            || y < self.grid_top
            || y >= self.grid_bottom
        {
            return None;
        }
        let x_dip = (x - self.grid_left) / self.scale.max(0.1);
        let y_dip = (y - self.grid_top) / self.scale.max(0.1);
        let layout = self.grouped_layout(board);
        hit_test_placements(&layout.placements, x_dip, y_dip, scroll_dip)
    }

    #[cfg(test)]
    #[must_use]
    pub fn group_header_at(
        &self,
        x_px: i32,
        y_px: i32,
        scroll_dip: f32,
        board: &TileBoard,
    ) -> Option<usize> {
        let x = x_px as f32;
        let y = y_px as f32;
        if x < self.viewport_left
            || x >= self.viewport_right
            || y < self.grid_top
            || y >= self.grid_bottom
        {
            return None;
        }
        let x_dip = (x - self.grid_left) / self.scale.max(0.1);
        let y_dip = (y - self.grid_top) / self.scale.max(0.1);
        self.grouped_layout(board)
            .group_header_at(x_dip, y_dip, scroll_dip)
    }
}

impl UiGeometry {
    #[must_use]
    pub fn rail_item_rect(&self, item: RailItem) -> windows::Win32::Foundation::RECT {
        self.rail_layout.item_rect(item)
    }

    #[must_use]
    pub fn rail_item_at(&self, x: i32, y: i32) -> Option<RailItem> {
        self.rail_layout.item_at(x, y)
    }

    #[must_use]
    pub fn nav_rail_contains(&self, x: i32, y: i32) -> bool {
        self.rail_layout.contains(x, y)
    }

    #[must_use]
    pub const fn nav_panel_rect(
        &self,
        panel: NavPanel,
    ) -> Option<windows::Win32::Foundation::RECT> {
        match panel {
            NavPanel::Closed => None,
            NavPanel::Search => Some(self.search_panel),
            NavPanel::Power => Some(self.power_panel),
            NavPanel::Account => Some(self.account_panel),
        }
    }

    #[must_use]
    pub fn nav_panel_contains(&self, panel: NavPanel, x: i32, y: i32) -> bool {
        self.nav_panel_rect(panel)
            .is_some_and(|rect| point_in_rect(&rect, x, y))
    }

    #[must_use]
    pub fn nav_panel_padding(&self) -> i32 {
        (NAV_FLYOUT_PADDING_DIP * self.scale).round().max(0.0) as i32
    }

    #[allow(dead_code)]
    #[must_use]
    pub fn nav_power_row_height(&self) -> i32 {
        self.power_menu.row_height
    }

    #[must_use]
    pub fn nav_row_gap(&self) -> i32 {
        (NAV_FLYOUT_ROW_GAP_DIP * self.scale).round().max(0.0) as i32
    }

    #[must_use]
    pub fn nav_search_input_row(&self) -> windows::Win32::Foundation::RECT {
        let padding = self.nav_panel_padding();
        let row_height = (crate::ui::system_search_layout::SYS_SEARCH_INPUT_HEIGHT_DIP * self.scale)
            .round()
            .max(1.0) as i32;
        windows::Win32::Foundation::RECT {
            left: self.search_panel.left + padding,
            top: self.search_panel.top + padding,
            right: (self.search_panel.right - padding).max(self.search_panel.left + padding),
            bottom: self.search_panel.top + padding + row_height,
        }
    }

    #[must_use]
    pub fn nav_panel_content_viewport(
        &self,
        panel: NavPanel,
    ) -> Option<windows::Win32::Foundation::RECT> {
        let bounds = self.nav_panel_rect(panel)?;
        let padding = self.nav_panel_padding();
        let top = match panel {
            NavPanel::Search => bounds.top.saturating_add(padding),
            NavPanel::Power | NavPanel::Account => bounds.top,
            NavPanel::Closed => return None,
        };
        let bottom = match panel {
            NavPanel::Search => {
                let input = self.nav_search_input_row();
                input.top.saturating_sub(self.nav_row_gap()).max(top)
            }
            NavPanel::Power | NavPanel::Account => bounds.bottom.max(top),
            NavPanel::Closed => return None,
        };
        Some(windows::Win32::Foundation::RECT {
            left: bounds.left
                + if panel == NavPanel::Search {
                    padding
                } else {
                    0
                },
            top,
            right: bounds.right
                - if panel == NavPanel::Search {
                    padding
                } else {
                    0
                },
            bottom,
        })
    }

    #[allow(dead_code)]
    #[must_use]
    pub fn nav_panel_row_height(&self, panel: NavPanel) -> i32 {
        match panel {
            NavPanel::Search => (NAV_SEARCH_RESULT_ROW_DIP * self.scale).round().max(1.0) as i32,
            NavPanel::Power | NavPanel::Account => self.nav_power_row_height(),
            NavPanel::Closed => 0,
        }
    }

    #[allow(dead_code)]
    #[must_use]
    pub fn nav_panel_content_height(&self, panel: NavPanel, row_count: usize) -> f32 {
        if self.nav_panel_content_viewport(panel).is_none() {
            return 0.0;
        }
        let row_height = self.nav_panel_row_height(panel) as f32 / self.scale.max(0.1);
        let row_gap = self.nav_row_gap() as f32 / self.scale.max(0.1);
        if row_count == 0 {
            0.0
        } else {
            row_count as f32 * row_height + row_count.saturating_sub(1) as f32 * row_gap
        }
    }

    #[allow(dead_code)]
    #[must_use]
    pub fn nav_panel_max_scroll_dip(&self, panel: NavPanel, row_count: usize) -> f32 {
        let Some(content) = self.nav_panel_content_viewport(panel) else {
            return 0.0;
        };
        let viewport = (content.bottom - content.top).max(0) as f32 / self.scale.max(0.1);
        (self.nav_panel_content_height(panel, row_count) - viewport).max(0.0)
    }

    #[must_use]
    pub fn nav_accent_bar(
        &self,
        bounds: windows::Win32::Foundation::RECT,
    ) -> windows::Win32::Foundation::RECT {
        crate::ui::rail::accent_bar(bounds, self.scale)
    }

    pub fn resize_search_panel(&mut self, height_dip: f32) {
        let maximum = (self.work_area_height.max(0) as f32 / self.scale.max(0.1)) * 0.70;
        let height = height_dip.clamp(0.0, maximum.max(0.0));
        self.search_panel.bottom = self.work_area_bottom;
        self.search_panel.top = self
            .work_area_bottom
            .saturating_sub((height * self.scale).round().max(0.0) as i32)
            .max(0);
    }

    #[must_use]
    pub fn nav_consumes_pointer(&self, x: i32, y: i32, panel: NavPanel) -> bool {
        self.nav_rail_contains(x, y)
            || (panel.is_open() && self.nav_panel_contains(panel, x, y))
            || self
                .start_app_tree_bounds
                .is_some_and(|r| point_in_rect(&r, x, y))
    }
}

/// Computes shared shell, navigation, and tile-grid geometry in physical pixels.
/// Input routing and off-screen rendering consume the same geometry, which
/// keeps DPI-scaled hits aligned with what is actually painted.
#[must_use]
#[cfg(test)]
pub fn compute_geometry(
    size: (i32, i32),
    scale: f32,
    group_units: u16,
    tile_scale: f32,
    work_area: (i32, i32),
) -> UiGeometry {
    compute_geometry_for_mode(
        size,
        scale,
        group_units,
        tile_scale,
        work_area,
        RunMode::Desktop,
    )
}

#[must_use]
pub fn compute_geometry_for_mode(
    size: (i32, i32),
    scale: f32,
    group_units: u16,
    tile_scale: f32,
    work_area: (i32, i32),
    run_mode: RunMode,
) -> UiGeometry {
    compute_geometry_with_gaps(
        size,
        scale,
        group_units,
        tile_scale,
        bicktop_core::DEFAULT_TILE_GAP_DIP,
        bicktop_core::DEFAULT_GROUP_GAP_DIP,
        work_area,
        run_mode,
    )
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn compute_geometry_with_gaps(
    size: (i32, i32),
    scale: f32,
    group_units: u16,
    tile_scale: f32,
    tile_gap_dip: f32,
    group_gap_dip: f32,
    work_area: (i32, i32),
    run_mode: RunMode,
) -> UiGeometry {
    compute_geometry_full(
        size,
        scale,
        group_units,
        tile_scale,
        tile_gap_dip,
        group_gap_dip,
        work_area,
        run_mode,
        &bicktop_core::LeftRailConfig::default(),
        0.0,
        ViewMode::Tiles,
    )
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn compute_geometry_full(
    size: (i32, i32),
    scale: f32,
    group_units: u16,
    tile_scale: f32,
    tile_gap_dip: f32,
    group_gap_dip: f32,
    work_area: (i32, i32),
    _run_mode: RunMode,
    left_rail_cfg: &bicktop_core::LeftRailConfig,
    rail_expand_progress: f32,
    view_mode: ViewMode,
) -> UiGeometry {
    let tile_gap_dip = tile_gap_dip.clamp(0.0, 16.0);
    let group_gap_dip = group_gap_dip.clamp(12.0, 64.0);
    let (width, height) = size;
    let (work_area_bottom, work_area_height) = work_area;
    let scale = scale.max(0.75);
    let tile_scale = if tile_scale.is_finite() {
        tile_scale.clamp(bicktop_core::TILE_SCALE_MIN, bicktop_core::TILE_SCALE_MAX)
    } else {
        DEFAULT_TILE_SCALE
    };
    let group_units = bicktop_core::sanitize_columns(group_units);
    let grid_scale = scale * tile_scale;
    let width = width.max(1);
    let height = height.max(1);
    let left_right = width as f32;

    let expand_t = rail_expand_progress.clamp(0.0, 1.0);
    let rail_width_dip =
        NAV_RAIL_WIDTH_DIP + (NAV_RAIL_EXPANDED_WIDTH_DIP - NAV_RAIL_WIDTH_DIP) * expand_t;
    let rail_layout =
        RailLayout::compute_with_config(width, height, scale, left_rail_cfg, rail_width_dip);
    let rail = rail_layout.bounds;
    let collapsed_rail_right = rail_layout.collapsed_bounds.right.min(width);
    let power_button = rail_layout.item_rect(RailItem::Power);
    let account_button = rail_layout.item_rect(RailItem::Account);

    let show_tree = left_rail_cfg.show_start_app_list
        && view_mode == ViewMode::Tiles
        && width >= (720.0 * scale).round() as i32;
    let start_app_tree_bounds = show_tree.then(|| {
        let tree_w = (START_APP_TREE_WIDTH_DIP * scale).round().max(1.0) as i32;
        windows::Win32::Foundation::RECT {
            left: collapsed_rail_right,
            top: 0,
            right: collapsed_rail_right.saturating_add(tree_w).min(width),
            bottom: height,
        }
    });

    let panel_left = collapsed_rail_right;
    let work_bottom = work_area_bottom.clamp(0, height);
    let search_width_px = (crate::ui::system_search_layout::SYS_SEARCH_PANEL_WIDTH_DIP * scale)
        .round()
        .max(1.0) as i32;
    let search_right = panel_left
        .saturating_add(search_width_px)
        .min(width)
        .max(panel_left);
    let avail_h = work_area_height.max(work_bottom).max(1) as f32;
    let search_height_px = (crate::ui::system_search_layout::SYS_SEARCH_PANEL_HEIGHT_DIP * scale)
        .min(avail_h * 0.90)
        .max(240.0 * scale)
        .round() as i32;
    let search_panel = windows::Win32::Foundation::RECT {
        left: panel_left,
        top: work_bottom.saturating_sub(search_height_px).max(0),
        right: search_right,
        bottom: work_bottom,
    };
    let power_menu = crate::ui::power_menu::power_menu_geometry(width, power_button, scale);
    let power_panel = power_menu.panel;
    let account_menu = crate::ui::power_menu::account_menu_geometry(width, account_button, scale);
    let account_panel = account_menu.panel;
    let list_bounds = windows::Win32::Foundation::RECT {
        left: collapsed_rail_right,
        top: 0,
        right: left_right
            .round()
            .clamp(collapsed_rail_right as f32, width as f32) as i32,
        bottom: height,
    };

    let canvas_padding = TILE_CANVAS_SIDE_PADDING_DIP * scale;
    let viewport_left = start_app_tree_bounds.map_or(collapsed_rail_right, |r| r.right) as f32;
    let grid_top = (TILE_CANVAS_TOP_PADDING_DIP * scale).round();
    let grid_bottom =
        (height as f32 - (TILE_CANVAS_BOTTOM_PADDING_DIP * scale).round()).max(grid_top + 1.0);
    let available_canvas_width = (left_right - viewport_left - canvas_padding * 2.0).max(1.0);
    let canvas_width_dip = available_canvas_width / grid_scale;
    let group_columns = bicktop_core::group_column_count_with_gaps(
        canvas_width_dip,
        group_units,
        tile_gap_dip,
        group_gap_dip,
    );
    let group_width = bicktop_core::grid_width_dip_with_gap(group_units, tile_gap_dip);
    let layout_width_dip = f32::from(group_columns) * group_width
        + f32::from(group_columns.saturating_sub(1)) * group_gap_dip;
    let grid_width = layout_width_dip * grid_scale;
    let grid_left = (viewport_left + canvas_padding).round();

    UiGeometry {
        scale,
        grid: GridGeometry {
            viewport_left,
            viewport_right: left_right,
            grid_left,
            grid_width,
            grid_top,
            grid_bottom,
            columns: group_units,
            scale: grid_scale,
            canvas_width_dip,
            tile_gap_dip,
            group_gap_dip,
        },
        rail_layout,
        rail,
        start_app_tree_bounds,
        power_button,
        account_button,
        search_panel,
        power_menu,
        power_panel,
        account_menu,
        account_panel,
        list_bounds,
        work_area_bottom: work_bottom,
        work_area_height: work_area_height.max(0),
    }
}

pub(crate) fn work_area_metrics_in_client(hwnd: HWND) -> Option<(i32, i32)> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: hwnd is live and MonitorFromWindow returns a borrowed monitor
    // handle suitable for the following GetMonitorInfoW query.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.0.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    // SAFETY: info has the required size and is writable for the duration of
    // the call; monitor came from MonitorFromWindow above.
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let mut point = POINT {
        x: info.rcWork.left,
        y: info.rcWork.bottom,
    };
    // SAFETY: hwnd is live and point is a valid in/out POINT.
    if !unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
        return None;
    }
    Some((point.y, (info.rcWork.bottom - info.rcWork.top).max(0)))
}

pub(crate) fn client_origin_on_screen(hwnd: HWND) -> Option<(i32, i32)> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: hwnd is live and point is a valid in/out POINT.
    if !unsafe { ClientToScreen(hwnd, &mut point) }.as_bool() {
        return None;
    }
    Some((point.x, point.y))
}
