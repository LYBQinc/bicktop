use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::tile_board::{
    DESKTOP_GROUP_ID, GRID_UNIT_DIP, GridPlacement, GridRect, MAX_GRID_ROW, Tile, TileBoard,
    TileGroup, TileSize, grid_width_dip_with_gap, group_column_count_with_gaps, pack_with_gap,
    sanitize_columns,
};
pub use crate::tile_style::LIVE_TILE_DWELL_MS as FOLDER_LIVE_SWAP_MS;
pub use crate::tile_style::{
    CONTENT_SWAP_MS, DRAG_AUTOSCROLL_EDGE_DIP, DRAG_LONG_PRESS_MS, DRAG_REORDER_MS, DRAG_SETTLE_MS,
    DRAG_START_DISTANCE_DIP, FOLDER_OPEN_MS, FOLDER_PREVIEW_LIMIT, FOLDER_VISIBLE_UNSUBSCRIBE_MS,
    GRID_GAP_DIP, GROUP_BOTTOM_GAP_DIP, GROUP_COLUMN_GAP_DIP, GROUP_CONTENT_GAP_DIP,
    GROUP_HEADER_HEIGHT_DIP, HOVER_REVEAL_MS, PRESS_REBOUND_MS, REVEAL_ITEM_MS,
    REVEAL_MAX_DELAY_MS, REVEAL_STAGGER_MS, SCROLLBAR_FADE_DURATION_MS, SCROLLBAR_HOVER_WIDTH_DIP,
    SCROLLBAR_IDLE_FADE_MS, SIZE_TRANSITION_MS, SMOOTH_SCROLL_TIME_CONSTANT_MS, TILE_COLOR_PRESETS,
    WHEEL_STEP_DIP,
};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TileSortMode {
    /// Folders first, then natural order by display name.
    #[default]
    FolderNatural,
    NameNatural,
    SizeDescending,
    ModifiedDescending,
}

impl TileSortMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::FolderNatural => "文件夹优先",
            Self::NameNatural => "名称",
            Self::SizeDescending => "大小",
            Self::ModifiedDescending => "修改时间",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpatialDirection {
    Left,
    Right,
    Up,
    Down,
}

/// Find the nearest tile in a direction using rectangle centers and overlap,
/// rather than assuming that the packed grid has a fixed row stride.
#[must_use]
pub fn spatial_neighbor(
    placements: &[GridPlacement],
    current_tile: usize,
    direction: SpatialDirection,
) -> Option<usize> {
    let current = placements
        .iter()
        .find(|placement| placement.tile_index == current_tile)?;
    let cx = current.rect.x + current.rect.width * 0.5;
    let cy = current.rect.y + current.rect.height * 0.5;
    let mut best: Option<(f32, usize)> = None;

    for candidate in placements {
        if candidate.tile_index == current_tile {
            continue;
        }
        let nx = candidate.rect.x + candidate.rect.width * 0.5;
        let ny = candidate.rect.y + candidate.rect.height * 0.5;
        let dx = nx - cx;
        let dy = ny - cy;
        let valid = match direction {
            SpatialDirection::Left => dx < -0.5,
            SpatialDirection::Right => dx > 0.5,
            SpatialDirection::Up => dy < -0.5,
            SpatialDirection::Down => dy > 0.5,
        };
        if !valid {
            continue;
        }

        let (primary, cross, overlap) = match direction {
            SpatialDirection::Left | SpatialDirection::Right => {
                let overlap = interval_overlap(
                    current.rect.y,
                    current.rect.y + current.rect.height,
                    candidate.rect.y,
                    candidate.rect.y + candidate.rect.height,
                );
                (dx.abs(), dy.abs(), overlap)
            }
            SpatialDirection::Up | SpatialDirection::Down => {
                let overlap = interval_overlap(
                    current.rect.x,
                    current.rect.x + current.rect.width,
                    candidate.rect.x,
                    candidate.rect.x + candidate.rect.width,
                );
                (dy.abs(), dx.abs(), overlap)
            }
        };
        let cross_penalty = if overlap > 0.5 { 0.0 } else { cross * 1.5 };
        let score = primary + cross * 0.35 + cross_penalty;
        if best.is_none_or(|(best_score, _)| score < best_score - f32::EPSILON) {
            best = Some((score, candidate.tile_index));
        }
    }
    best.map(|(_, index)| index)
}

fn interval_overlap(left_a: f32, right_a: f32, left_b: f32, right_b: f32) -> f32 {
    (right_a.min(right_b) - left_a.max(left_b)).max(0.0)
}

/// Hit-test packed placements in DIP coordinates with a vertical scroll offset.
#[must_use]
pub fn hit_test_placements(
    placements: &[GridPlacement],
    x_dip: f32,
    y_dip: f32,
    scroll_dip: f32,
) -> Option<usize> {
    placements.iter().find_map(|placement| {
        let rect = placement.rect;
        let local_y = y_dip + scroll_dip;
        (x_dip >= rect.x
            && x_dip < rect.x + rect.width
            && local_y >= rect.y
            && local_y < rect.y + rect.height)
            .then_some(placement.tile_index)
    })
}

/// Return indices whose rectangles intersect a viewport. Used by icon requests
/// and folder subscriptions so off-screen tiles stop doing work.
#[must_use]
pub fn visible_tile_indices(
    placements: &[GridPlacement],
    scroll_dip: f32,
    viewport_top_dip: f32,
    viewport_bottom_dip: f32,
    margin_dip: f32,
) -> Vec<usize> {
    let top = viewport_top_dip + scroll_dip - margin_dip;
    let bottom = viewport_bottom_dip + scroll_dip + margin_dip;
    placements
        .iter()
        .filter_map(|placement| {
            let rect = placement.rect;
            (rect.y + rect.height > top && rect.y < bottom).then_some(placement.tile_index)
        })
        .collect()
}

/// One titled section in the root tile canvas. Header and tile geometry share
/// these coordinates so drawing, mouse hit-testing, and drag targets cannot
/// drift apart.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupBand {
    pub group_id: String,
    pub title: String,
    pub collapsed: bool,
    pub header_rect: GridRect,
    pub content_top: f32,
    pub content_bottom: f32,
    pub tile_indices: Vec<usize>,
}

/// Expanded Win10-style tile folder drawer positioned beneath its parent
/// folder tile, shifting lower tiles and lower groups downward in the same
/// waterfall column.
#[derive(Clone, Debug, PartialEq)]
pub struct ExpandedTileFolderBand {
    pub folder_tile_id: String,
    pub folder_tile_index: usize,
    pub title: String,
    pub drawer_rect: GridRect,
    pub header_rect: GridRect,
    pub collapse_rect: GridRect,
    pub notch_center_x: f32,
    pub child_placements: Vec<GridPlacement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupedLayout {
    /// Fixed number of grid units inside each group (4..=12).
    pub columns: u16,
    /// Number of waterfall columns that fit in the supplied canvas width.
    pub group_columns: u16,
    /// Width of one group in DIPs.
    pub group_width: f32,
    pub groups: Vec<GroupBand>,
    pub placements: Vec<GridPlacement>,
    pub content_height: f32,
    pub expanded_folder: Option<ExpandedTileFolderBand>,
}

impl GroupedLayout {
    /// Resolve a group header at a canvas-relative DIP point.
    #[must_use]
    pub fn group_header_at(&self, x_dip: f32, y_dip: f32, scroll_dip: f32) -> Option<usize> {
        let local_y = y_dip + scroll_dip;
        self.groups.iter().position(|group| {
            let rect = group.header_rect;
            x_dip >= rect.x
                && x_dip < rect.x + rect.width
                && local_y >= rect.y
                && local_y < rect.y + rect.height
        })
    }

    /// Find the section containing an absolute layout point. Useful for
    /// dragging a tile into another group without duplicating section geometry.
    #[must_use]
    pub fn group_at(&self, x_dip: f32, y_dip: f32) -> Option<usize> {
        self.groups.iter().position(|group| {
            let rect = group.header_rect;
            let bottom = if group.collapsed {
                rect.y + rect.height
            } else {
                group.content_bottom.max(group.content_top)
            };
            x_dip >= rect.x
                && x_dip <= rect.x + rect.width
                && y_dip >= rect.y
                && y_dip <= bottom + GROUP_CONTENT_GAP_DIP
        })
    }

    /// Y-only compatibility lookup. Prefer `group_at` for waterfall layouts.
    #[must_use]
    pub fn group_at_y(&self, y_dip: f32) -> Option<usize> {
        self.groups.iter().position(|group| {
            let top = group.header_rect.y;
            let bottom = if group.collapsed {
                group.header_rect.y + group.header_rect.height
            } else {
                group.content_bottom.max(group.content_top)
            };
            y_dip >= top && y_dip <= bottom + GROUP_CONTENT_GAP_DIP
        })
    }
}

/// Deterministically pack every tile group in persisted group order. Groups
/// are placed as a waterfall: each new group goes into the currently shortest
/// waterfall column, with ties resolved to the leftmost column. Collapsed
/// groups keep their header and consume no tile rows. Tile indices in returned
/// placements always refer to `board.tiles`.
#[must_use]
pub fn pack_grouped(board: &TileBoard, group_units: u16, canvas_width_dip: f32) -> GroupedLayout {
    pack_grouped_with_metrics(
        board,
        group_units,
        canvas_width_dip,
        GRID_GAP_DIP,
        GROUP_COLUMN_GAP_DIP,
    )
}

#[must_use]
pub fn pack_grouped_with_metrics(
    board: &TileBoard,
    group_units: u16,
    canvas_width_dip: f32,
    tile_gap_dip: f32,
    group_gap_dip: f32,
) -> GroupedLayout {
    let columns = sanitize_columns(group_units);
    let tile_gap = tile_gap_dip.clamp(0.0, 16.0);
    let group_gap = group_gap_dip.clamp(12.0, 64.0);
    let group_columns =
        group_column_count_with_gaps(canvas_width_dip, columns, tile_gap, group_gap);
    let group_width = grid_width_dip_with_gap(columns, tile_gap);
    let mut sections: Vec<TileGroup> = Vec::new();
    let mut buckets: Vec<Vec<usize>> = Vec::new();

    for group in &board.groups {
        sections.push(group.clone());
        buckets.push(Vec::new());
    }
    for (tile_index, tile) in board.tiles.iter().enumerate() {
        let section = sections
            .iter()
            .position(|group| group.id == tile.group)
            .unwrap_or_else(|| {
                sections.push(TileGroup {
                    id: tile.group.clone(),
                    title: tile.group.clone(),
                    collapsed: false,
                });
                buckets.push(Vec::new());
                sections.len() - 1
            });
        buckets[section].push(tile_index);
    }

    let mut groups = Vec::with_capacity(sections.len());
    let mut placements = Vec::with_capacity(board.tiles.len());
    let mut column_bottoms = vec![0.0_f32; usize::from(group_columns)];

    for (section_index, section) in sections.into_iter().enumerate() {
        let waterfall_column = column_bottoms
            .iter()
            .enumerate()
            .min_by(|(left_index, left), (right_index, right)| {
                left.total_cmp(right)
                    .then_with(|| left_index.cmp(right_index))
            })
            .map_or(0, |(index, _)| index);
        let x = waterfall_column as f32 * (group_width + group_gap);
        let y = column_bottoms[waterfall_column];
        let header_rect = GridRect {
            x,
            y,
            width: group_width,
            height: GROUP_HEADER_HEIGHT_DIP,
        };
        let content_top = y + GROUP_HEADER_HEIGHT_DIP + GROUP_CONTENT_GAP_DIP;
        let tile_indices = std::mem::take(&mut buckets[section_index]);
        let mut content_bottom = if section.collapsed {
            y + GROUP_HEADER_HEIGHT_DIP
        } else {
            content_top
        };

        if !section.collapsed {
            let local_tiles: Vec<Tile> = tile_indices
                .iter()
                .filter_map(|index| board.tiles.get(*index).cloned())
                .collect();
            for mut placement in pack_with_gap(&local_tiles, columns, tile_gap) {
                let Some(global_index) = tile_indices.get(placement.tile_index).copied() else {
                    continue;
                };
                placement.tile_index = global_index;
                placement.rect.x += x;
                placement.rect.y += content_top;
                content_bottom = content_bottom.max(placement.rect.y + placement.rect.height);
                placements.push(placement);
            }
        }

        column_bottoms[waterfall_column] = content_bottom + GROUP_BOTTOM_GAP_DIP;
        groups.push(GroupBand {
            group_id: section.id,
            title: section.title,
            collapsed: section.collapsed,
            header_rect,
            content_top,
            content_bottom,
            tile_indices,
        });
    }

    let content_height = column_bottoms
        .into_iter()
        .map(|bottom| (bottom - GROUP_BOTTOM_GAP_DIP).max(0.0))
        .fold(0.0_f32, f32::max);
    GroupedLayout {
        columns,
        group_columns,
        group_width,
        groups,
        placements,
        content_height,
        expanded_folder: None,
    }
}

/// Repack tiles while keeping every existing group band frozen at its exact
/// position from `base`. Used during tile-drag preview so hovering or moving
/// tiles inside one group never shifts, reflows, or swaps unrelated groups.
#[must_use]
pub fn pack_grouped_preserving_bands(
    board: &TileBoard,
    base: &GroupedLayout,
    tile_gap_dip: f32,
) -> GroupedLayout {
    let columns = sanitize_columns(base.columns);
    let tile_gap = tile_gap_dip.clamp(0.0, 16.0);
    let mut groups: Vec<GroupBand> = Vec::with_capacity(board.groups.len());
    let mut placements: Vec<GridPlacement> = Vec::with_capacity(board.tiles.len());

    let mut used_cols: Vec<f32> = Vec::new();
    let mut max_right = f32::NEG_INFINITY;
    let mut col_bottoms: Vec<(f32, f32)> = Vec::new();
    for g in &base.groups {
        max_right = max_right.max(g.header_rect.x + g.header_rect.width);
        let gb = if g.collapsed {
            g.header_rect.y + g.header_rect.height
        } else {
            g.content_bottom.max(g.content_top)
        } + GROUP_BOTTOM_GAP_DIP;
        if let Some((_, b)) = col_bottoms
            .iter_mut()
            .find(|(cx, _)| (*cx - g.header_rect.x).abs() <= 1.0)
        {
            *b = b.max(gb);
        } else {
            used_cols.push(g.header_rect.x);
            col_bottoms.push((g.header_rect.x, gb));
        }
    }

    for section in &board.groups {
        let tile_indices: Vec<usize> = board
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(idx, t)| (t.group == section.id).then_some(idx))
            .collect();
        let (header_rect, content_top, base_bottom) =
            if let Some(prev) = base.groups.iter().find(|g| g.group_id == section.id) {
                (prev.header_rect, prev.content_top, prev.content_bottom)
            } else {
                // Newly created group preview: place into an unused column on the
                // right if available, otherwise beneath the shortest existing column.
                let (nx, ny) = if used_cols.len() < usize::from(base.group_columns) {
                    let x = if max_right.is_finite() {
                        max_right + GROUP_COLUMN_GAP_DIP
                    } else {
                        0.0
                    };
                    max_right = x + base.group_width;
                    used_cols.push(x);
                    col_bottoms.push((x, GROUP_HEADER_HEIGHT_DIP + GROUP_CONTENT_GAP_DIP));
                    (x, 0.0)
                } else if let Some((sx, sb)) = col_bottoms
                    .iter()
                    .min_by(|(ax, ab), (bx, bb)| ab.total_cmp(bb).then_with(|| ax.total_cmp(bx)))
                    .copied()
                {
                    (sx, sb)
                } else {
                    (0.0, 0.0)
                };
                (
                    GridRect {
                        x: nx,
                        y: ny,
                        width: base.group_width,
                        height: GROUP_HEADER_HEIGHT_DIP,
                    },
                    ny + GROUP_HEADER_HEIGHT_DIP + GROUP_CONTENT_GAP_DIP,
                    ny + GROUP_HEADER_HEIGHT_DIP + GROUP_CONTENT_GAP_DIP,
                )
            };
        let mut content_bottom = if section.collapsed {
            header_rect.y + header_rect.height
        } else {
            base_bottom.max(content_top)
        };
        if !section.collapsed {
            let local_tiles: Vec<Tile> = tile_indices
                .iter()
                .filter_map(|index| board.tiles.get(*index).cloned())
                .collect();
            for mut placement in pack_with_gap(&local_tiles, columns, tile_gap) {
                let Some(global_index) = tile_indices.get(placement.tile_index).copied() else {
                    continue;
                };
                placement.tile_index = global_index;
                placement.rect.x += header_rect.x;
                placement.rect.y += content_top;
                content_bottom = content_bottom.max(placement.rect.y + placement.rect.height);
                placements.push(placement);
            }
        }
        groups.push(GroupBand {
            group_id: section.id.clone(),
            title: section.title.clone(),
            collapsed: section.collapsed,
            header_rect,
            content_top,
            content_bottom,
            tile_indices,
        });
    }

    let content_height = groups
        .iter()
        .map(|g| {
            if g.collapsed {
                g.header_rect.y + g.header_rect.height
            } else {
                g.content_bottom.max(g.content_top)
            }
        })
        .fold(base.content_height, f32::max);
    GroupedLayout {
        columns,
        group_columns: base.group_columns,
        group_width: base.group_width,
        groups,
        placements,
        content_height,
        expanded_folder: None,
    }
}

/// Mutate `layout` in place to expand `folder_id` directly beneath its tile,
/// pushing down lower tiles and lower groups in the same waterfall column while
/// leaving other waterfall columns untouched.
pub fn apply_expanded_tile_folder(
    layout: &mut GroupedLayout,
    board: &TileBoard,
    folder_id: &str,
    expand_progress: f32,
    tile_gap_dip: f32,
) {
    let progress = expand_progress.clamp(0.0, 1.0);
    if progress <= 0.001 {
        return;
    }
    let Some(folder_pos) = layout.placements.iter().find_map(|p| {
        let tile = board.tiles.get(p.tile_index)?;
        (tile.id == folder_id && tile.kind == crate::tile_board::TileSourceKind::TileFolder)
            .then_some(*p)
    }) else {
        return;
    };
    let folder = &board.tiles[folder_pos.tile_index];
    let Some(group_idx) = layout
        .groups
        .iter()
        .position(|g| g.tile_indices.contains(&folder_pos.tile_index))
    else {
        return;
    };
    let col_left = layout.groups[group_idx].header_rect.x;
    let col_width = layout.groups[group_idx].header_rect.width;
    let group_header_y = layout.groups[group_idx].header_rect.y;
    let gap = tile_gap_dip.clamp(0.0, 16.0);

    let inner_pad = 8.0_f32;
    let header_h = 28.0_f32;
    let normalized_children: Vec<Tile> = folder
        .folder_children
        .iter()
        .cloned()
        .map(|mut c| {
            c.grid_col = None;
            c.grid_row = None;
            c
        })
        .collect();
    let mut child_placements = pack_with_gap(&normalized_children, layout.columns, gap);
    let child_max_bottom = child_placements
        .iter()
        .map(|p| p.rect.y + p.rect.height)
        .fold(0.0_f32, f32::max);
    let full_h = header_h + child_max_bottom.max(48.0) + inner_pad * 2.0;
    let drawer_h = full_h * progress;
    let drawer_y = folder_pos.rect.y + folder_pos.rect.height + gap;
    let drawer_rect = GridRect {
        x: col_left,
        y: drawer_y,
        width: col_width,
        height: drawer_h,
    };
    let header_rect = GridRect {
        x: col_left,
        y: drawer_y,
        width: col_width,
        height: header_h.min(drawer_h),
    };
    let collapse_rect = GridRect {
        x: col_left + col_width - 32.0,
        y: drawer_y,
        width: 32.0,
        height: header_h.min(drawer_h),
    };
    let notch_center_x = (folder_pos.rect.x + folder_pos.rect.width * 0.5)
        .clamp(col_left + 16.0, col_left + col_width - 16.0);
    // Shift children into absolute layout coordinates inside the drawer.
    let child_origin_x = col_left + inner_pad;
    let child_origin_y = drawer_y + header_h + inner_pad;
    let max_inner_w = (col_width - inner_pad * 2.0).max(1.0);
    let raw_w = child_placements
        .iter()
        .map(|p| p.rect.x + p.rect.width)
        .fold(0.0_f32, f32::max)
        .max(1.0);
    let fit_scale = (max_inner_w / raw_w).min(1.0);
    for child in &mut child_placements {
        child.rect.x = child_origin_x + child.rect.x * fit_scale;
        child.rect.y = child_origin_y + child.rect.y * fit_scale;
        child.rect.width *= fit_scale;
        child.rect.height *= fit_scale;
    }

    let shift = drawer_h + gap;
    let push_threshold = folder_pos.rect.y + folder_pos.rect.height - 0.5;
    for placement in &mut layout.placements {
        let same_col =
            placement.rect.x >= col_left - 1.0 && placement.rect.x < col_left + col_width + 1.0;
        if same_col && placement.rect.y >= push_threshold {
            placement.rect.y += shift;
        }
    }
    for (idx, group) in layout.groups.iter_mut().enumerate() {
        let same_col = (group.header_rect.x - col_left).abs() < 1.0;
        if idx == group_idx {
            group.content_bottom += shift;
        } else if same_col && group.header_rect.y > group_header_y {
            group.header_rect.y += shift;
            group.content_top += shift;
            group.content_bottom += shift;
        }
    }
    layout.content_height = layout
        .groups
        .iter()
        .map(|g| g.content_bottom)
        .fold(layout.content_height, f32::max);
    layout.expanded_folder = Some(ExpandedTileFolderBand {
        folder_tile_id: folder.id.clone(),
        folder_tile_index: folder_pos.tile_index,
        title: folder.display_title(),
        drawer_rect,
        header_rect,
        collapse_rect,
        notch_center_x,
        child_placements,
    });
}

/// Keyboard/mouse multi-selection state for one tile canvas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TileSelection {
    selected: HashSet<usize>,
    focused: Option<usize>,
    anchor: Option<usize>,
}

impl TileSelection {
    #[must_use]
    pub fn focused(&self) -> Option<usize> {
        self.focused
    }

    #[must_use]
    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    #[must_use]
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    #[must_use]
    pub fn contains_only(&self, index: usize) -> bool {
        self.selected.len() == 1 && self.selected.contains(&index)
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.focused = None;
        self.anchor = None;
    }

    /// Apply a click. `toggle` is Ctrl-click, `range` is Shift-click.
    pub fn click(&mut self, index: usize, toggle: bool, range: bool) {
        if range {
            let anchor = self.anchor.or(self.focused).unwrap_or(index);
            let start = anchor.min(index);
            let end = anchor.max(index);
            self.selected = (start..=end).collect();
            self.focused = Some(index);
        } else if toggle {
            if !self.selected.remove(&index) {
                self.selected.insert(index);
            }
            self.focused = Some(index);
        } else {
            self.selected.clear();
            self.selected.insert(index);
            self.focused = Some(index);
            self.anchor = Some(index);
        }
    }

    /// Apply a click using an explicit visual ordering (left-to-right, top-to-bottom).
    /// Consecutive Shift-clicks preserve the anchor just like Windows Explorer.
    pub fn click_in_order(
        &mut self,
        index: usize,
        toggle: bool,
        range: bool,
        ordered_indices: &[usize],
    ) {
        if range {
            let anchor = self.anchor.or(self.focused).unwrap_or(index);
            if let (Some(a), Some(b)) = (
                ordered_indices.iter().position(|&item| item == anchor),
                ordered_indices.iter().position(|&item| item == index),
            ) {
                let (lo, hi) = (a.min(b), a.max(b));
                self.selected = ordered_indices[lo..=hi].iter().copied().collect();
                self.focused = Some(index);
                self.anchor = Some(anchor);
                return;
            }
        }
        self.click(index, toggle, range);
    }

    /// Replace selection with marquee-box hits, optionally unioned with `base`.
    pub fn set_marquee_selection(
        &mut self,
        indices: &[usize],
        additive: bool,
        base: &HashSet<usize>,
    ) {
        self.selected = if additive {
            base.iter()
                .copied()
                .chain(indices.iter().copied())
                .collect()
        } else {
            indices.iter().copied().collect()
        };
        if let Some(&last) = indices.last() {
            self.focused = Some(last);
            self.anchor.get_or_insert(last);
        }
    }

    pub fn select_all(&mut self, count: usize) {
        self.selected = (0..count).collect();
        if self.focused.is_none() && count > 0 {
            self.focused = Some(0);
            self.anchor = Some(0);
        }
    }

    /// Move keyboard focus spatially. With `extend`, the new target is added to
    /// the selection as if Shift were held.
    pub fn move_focus(
        &mut self,
        placements: &[GridPlacement],
        direction: SpatialDirection,
        extend: bool,
    ) -> bool {
        let current = self.focused.or_else(|| self.selected.iter().min().copied());
        let next = match current {
            Some(index) => spatial_neighbor(placements, index, direction).or(Some(index)),
            None => placements.first().map(|placement| placement.tile_index),
        };
        let Some(next) = next else {
            return false;
        };
        let changed = self.focused != Some(next)
            || if extend {
                !self.selected.contains(&next)
            } else {
                !self.contains_only(next)
            };
        self.focused = Some(next);
        if extend {
            self.selected.insert(next);
            self.anchor.get_or_insert(next);
        } else {
            self.selected.clear();
            self.selected.insert(next);
            self.anchor = Some(next);
        }
        changed
    }

    pub fn retain_valid(&mut self, count: usize) {
        self.selected.retain(|index| *index < count);
        self.focused = self.focused.filter(|index| *index < count);
        self.anchor = self.anchor.filter(|index| *index < count);
        if self.focused.is_none() {
            self.focused = self.selected.iter().min().copied();
        }
    }

    #[must_use]
    pub fn selected_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self.selected.iter().copied().collect();
        indices.sort_unstable();
        indices
    }
}

/// Move the source tile immediately before or after the target tile. Stable
/// tile IDs keep the operation correct even when source precedes target.
pub fn reorder_tile(tiles: &mut Vec<Tile>, source: usize, target: usize, after: bool) -> bool {
    if source == target || source >= tiles.len() || target >= tiles.len() {
        return false;
    }
    let target_id = tiles[target].id.clone();
    let moved = tiles.remove(source);
    let Some(target_position) = tiles.iter().position(|tile| tile.id == target_id) else {
        return false;
    };
    let insert_at = if after {
        target_position + 1
    } else {
        target_position
    };
    tiles.insert(insert_at.min(tiles.len()), moved);
    true
}

/// Move one tile to another persisted group. This never touches the filesystem.
pub fn assign_tile_group(tiles: &mut [Tile], index: usize, group_id: &str) -> bool {
    let Some(tile) = tiles.get_mut(index) else {
        return false;
    };
    if tile.group == group_id {
        return false;
    }
    tile.group = group_id.to_owned();
    true
}

/// Resolved drop destination for a tile drag. `target_index == None` means the
/// end of `group_id` (an empty group, a collapsed group, or the space below its
/// last tile). Coordinates are canvas-relative DIPs and share the exact geometry
/// returned by `pack_grouped`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragTarget {
    pub group_id: String,
    pub target_index: Option<usize>,
    pub after: bool,
    pub merge_into_folder: bool,
    pub grid_slot: Option<(u16, u16)>,
}

impl DragTarget {
    /// A drop into empty canvas space. `target_index` carries the group-list
    /// insertion point, which is interpreted only when `group_id` is empty.
    #[must_use]
    pub fn new_group(insert_before: usize) -> Self {
        Self {
            group_id: String::new(),
            target_index: Some(insert_before),
            after: false,
            merge_into_folder: false,
            grid_slot: None,
        }
    }

    #[must_use]
    pub fn is_new_group(&self) -> bool {
        self.group_id.is_empty()
    }
}

fn placement_contains(rect: GridRect, x: f32, y: f32) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

fn nearest_group_index(layout: &GroupedLayout, x: f32, local_y: f32) -> Option<usize> {
    if let Some(index) = layout.group_at(x, local_y) {
        return Some(index);
    }
    layout
        .groups
        .iter()
        .enumerate()
        .min_by(|(left_index, left), (right_index, right)| {
            let distance = |group: &GroupBand| {
                let rect = group.header_rect;
                let bottom = if group.collapsed {
                    rect.y + rect.height
                } else {
                    group.content_bottom.max(group.content_top)
                };
                let dx = if x < rect.x {
                    rect.x - x
                } else if x > rect.x + rect.width {
                    x - (rect.x + rect.width)
                } else {
                    0.0
                };
                let dy = if local_y < rect.y {
                    rect.y - local_y
                } else if local_y > bottom {
                    local_y - bottom
                } else {
                    0.0
                };
                dx * dx + dy * dy
            };
            distance(left)
                .total_cmp(&distance(right))
                .then_with(|| left_index.cmp(right_index))
        })
        .map(|(index, _)| index)
}

fn target_for_pointer_in_group(
    layout: &GroupedLayout,
    group_index: usize,
    source: usize,
    x: f32,
    local_y: f32,
) -> Option<DragTarget> {
    let group = layout.groups.get(group_index)?;
    if group.collapsed {
        return Some(DragTarget {
            group_id: group.group_id.clone(),
            target_index: None,
            after: true,
            merge_into_folder: false,
            grid_slot: None,
        });
    }

    let mut nearest: Option<(f32, usize, GridRect)> = None;
    for placement in &layout.placements {
        if placement.tile_index == source || !group.tile_indices.contains(&placement.tile_index) {
            continue;
        }
        let center_x = placement.rect.x + placement.rect.width * 0.5;
        let center_y = placement.rect.y + placement.rect.height * 0.5;
        let distance = (x - center_x).powi(2) + (local_y - center_y).powi(2);
        if nearest.is_none_or(|(best, _, _)| distance < best) {
            nearest = Some((distance, placement.tile_index, placement.rect));
        }
    }
    if let Some((_, tile_index, rect)) = nearest {
        let after = if local_y > rect.y + rect.height {
            true
        } else if local_y < rect.y {
            false
        } else {
            x >= rect.x + rect.width * 0.5
        };
        return Some(DragTarget {
            group_id: group.group_id.clone(),
            target_index: Some(tile_index),
            after,
            merge_into_folder: false,
            grid_slot: None,
        });
    }

    // The group has no tile other than the dragged source. Dropping there is
    // an end-of-group move; `apply_drag_target` reduces it to a no-op when the
    // source is already the group's only tile.
    Some(DragTarget {
        group_id: group.group_id.clone(),
        target_index: None,
        after: true,
        merge_into_folder: false,
        grid_slot: None,
    })
}

/// Resolve a pointer position into a deterministic tile-reorder destination.
/// A hit on the dragged tile itself represents a no-op, hits inside groups
/// resolve to a tile or group insertion point, and positions outside every
/// existing group resolve to a new-group insertion slot. The caller owns
/// visual preview; this function mutates nothing and is shared with the UI
/// state machine.
#[must_use]
pub fn resolve_drag_target(
    board: &TileBoard,
    layout: &GroupedLayout,
    source_index: usize,
    x_dip: f32,
    y_dip: f32,
    scroll_dip: f32,
) -> Option<DragTarget> {
    if !x_dip.is_finite() || !y_dip.is_finite() || !scroll_dip.is_finite() {
        return None;
    }
    let source_tile = board.tiles.get(source_index)?;
    let source_group = layout
        .groups
        .iter()
        .find(|group| group.group_id == source_tile.group)?;
    let local_y = y_dip + scroll_dip;

    if let Some(source_placement) = layout
        .placements
        .iter()
        .find(|placement| placement.tile_index == source_index)
        && placement_contains(source_placement.rect, x_dip, local_y)
    {
        return Some(DragTarget {
            group_id: source_group.group_id.clone(),
            target_index: Some(source_index),
            after: false,
            merge_into_folder: false,
            grid_slot: None,
        });
    }

    if let Some(placement) = layout
        .placements
        .iter()
        .find(|placement| placement_contains(placement.rect, x_dip, local_y))
    {
        let tile = board.tiles.get(placement.tile_index)?;
        let r = placement.rect;
        let in_merge_zone = source_tile.kind != crate::tile_board::TileSourceKind::TileFolder
            && x_dip >= r.x + r.width * 0.25
            && x_dip <= r.x + r.width * 0.75
            && local_y >= r.y + r.height * 0.25
            && local_y <= r.y + r.height * 0.75;
        let center_x = r.x + r.width * 0.5;
        return Some(DragTarget {
            group_id: tile.group.clone(),
            target_index: Some(placement.tile_index),
            after: x_dip >= center_x,
            merge_into_folder: in_merge_zone,
            grid_slot: None,
        });
    }

    if let Some(group_index) = layout.group_at(x_dip, local_y) {
        return target_for_pointer_in_group(layout, group_index, source_index, x_dip, local_y);
    }

    let nearest = nearest_group_index(layout, x_dip, local_y)?;
    let nearest_group = layout.groups.get(nearest)?;
    let insert_after = x_dip > nearest_group.header_rect.x + nearest_group.header_rect.width
        || local_y > nearest_group.header_rect.y + nearest_group.header_rect.height * 0.5;
    Some(DragTarget::new_group(nearest + usize::from(insert_after)))
}

fn group_exists(board: &TileBoard, group_id: &str) -> bool {
    board.groups.iter().any(|group| group.id == group_id)
        || board.tiles.iter().any(|tile| tile.group == group_id)
}

fn insertion_position_for_group(
    tiles: &[Tile],
    board_groups: &[TileGroup],
    target_group: &str,
) -> usize {
    let Some(target_rank) = board_groups
        .iter()
        .position(|group| group.id == target_group)
    else {
        return tiles.len();
    };
    tiles
        .iter()
        .position(|tile| {
            board_groups
                .iter()
                .position(|group| group.id == tile.group)
                .is_some_and(|rank| rank > target_rank)
        })
        .unwrap_or(tiles.len())
}

fn next_group_id(board: &TileBoard) -> String {
    let mut counter = 1_usize;
    loop {
        let candidate = format!("group-{counter}");
        if !group_exists(board, &candidate) {
            return candidate;
        }
        counter += 1;
    }
}

fn remove_empty_group(board: &mut TileBoard, group_id: &str) {
    if group_id != DESKTOP_GROUP_ID && !board.tiles.iter().any(|tile| tile.group == group_id) {
        board.groups.retain(|group| group.id != group_id);
    }
}

fn apply_new_group_drag(
    board: &mut TileBoard,
    source: usize,
    source_tile: &Tile,
    target: &DragTarget,
) -> bool {
    if source >= board.tiles.len() {
        return false;
    }
    let source_group = source_tile.group.clone();
    let insert_group_at = target
        .target_index
        .unwrap_or(board.groups.len())
        .min(board.groups.len());
    let group_id = next_group_id(board);
    board.groups.insert(
        insert_group_at,
        TileGroup {
            id: group_id.clone(),
            title: String::new(),
            collapsed: false,
        },
    );
    let insert_tile_at = insertion_position_for_group(&board.tiles, &board.groups, &group_id);
    let mut moved = board.tiles.remove(source);
    moved.group.clone_from(&group_id);
    let adjusted = if source < insert_tile_at {
        insert_tile_at.saturating_sub(1)
    } else {
        insert_tile_at
    };
    board.tiles.insert(adjusted.min(board.tiles.len()), moved);
    remove_empty_group(board, &source_group);
    true
}

/// Apply a resolved drag atomically. Stable tile IDs are used to find the
/// target after source removal, so reordering works in both directions and
/// across groups without duplicating or dropping a tile.
pub fn apply_drag_target(board: &mut TileBoard, source: usize, target: &DragTarget) -> bool {
    let Some(source_tile) = board.tiles.get(source).cloned() else {
        return false;
    };
    let source_group = source_tile.group.clone();
    if target.is_new_group() {
        return apply_new_group_drag(board, source, &source_tile, target);
    }
    if target.group_id.is_empty() || !group_exists(board, &target.group_id) {
        return false;
    }

    if let Some(target_index) = target.target_index {
        if target.merge_into_folder {
            return board
                .merge_tiles_into_folder(source, target_index)
                .is_some();
        }
        let Some(target_tile) = board.tiles.get(target_index) else {
            return false;
        };
        if target_tile.group != target.group_id || target_index == source {
            return false;
        }
        if source_group == target.group_id {
            let desired_slot = target_index + usize::from(target.after);
            let shifted_slot = if source < desired_slot {
                desired_slot - 1
            } else {
                desired_slot
            };
            if shifted_slot == source {
                return false;
            }
        }
        let target_id = target_tile.id.clone();
        let mut moved = board.tiles.remove(source);
        moved.group.clone_from(&target.group_id);
        let Some(target_position) = board.tiles.iter().position(|tile| tile.id == target_id) else {
            // The caller supplied a valid source/target pair, so restore the
            // source defensively rather than leave the board mutated if a
            // future caller violates the stable-ID invariant.
            board.tiles.insert(source.min(board.tiles.len()), moved);
            return false;
        };
        let insert_at = if target.after {
            target_position + 1
        } else {
            target_position
        };
        board.tiles.insert(insert_at.min(board.tiles.len()), moved);
        remove_empty_group(board, &source_group);
        return true;
    }

    if source_group == target.group_id {
        let last_in_group = board
            .tiles
            .iter()
            .enumerate()
            .rev()
            .find(|(_, tile)| tile.group == target.group_id)
            .map(|(index, _)| index);
        if last_in_group == Some(source) {
            return false;
        }
    }
    let insert_at = insertion_position_for_group(&board.tiles, &board.groups, &target.group_id);
    let mut moved = board.tiles.remove(source);
    moved.group.clone_from(&target.group_id);
    let adjusted = if source < insert_at {
        insert_at.saturating_sub(1)
    } else {
        insert_at
    };
    let last_in_group = board
        .tiles
        .iter()
        .enumerate()
        .rev()
        .find(|(_, tile)| tile.group == target.group_id)
        .map(|(index, _)| index);
    let insert_after_last = last_in_group.map_or(adjusted, |index| index + 1);
    board
        .tiles
        .insert(insert_after_last.min(board.tiles.len()), moved);
    remove_empty_group(board, &source_group);
    true
}

/// Resolve a drag into a grid-snapped free cell inside a group column, while
/// preserving Win10 center-50% tile-folder merge and empty-canvas new groups.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn resolve_free_drag_target(
    board: &TileBoard,
    layout: &GroupedLayout,
    source_index: usize,
    pointer_x_dip: f32,
    pointer_y_dip: f32,
    tile_origin_x_dip: f32,
    tile_origin_y_dip: f32,
    scroll_dip: f32,
    tile_gap_dip: f32,
) -> Option<DragTarget> {
    resolve_free_drag_target_with_options(
        board,
        layout,
        source_index,
        pointer_x_dip,
        pointer_y_dip,
        tile_origin_x_dip,
        tile_origin_y_dip,
        scroll_dip,
        tile_gap_dip,
        true,
    )
}

/// Resolve a drag into a grid-snapped free cell inside a group column.
/// When `allow_folder_create` is false, hovering a regular tile resolves to a
/// grid slot instead of merging into a new folder.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn resolve_free_drag_target_with_options(
    board: &TileBoard,
    layout: &GroupedLayout,
    source_index: usize,
    pointer_x_dip: f32,
    pointer_y_dip: f32,
    tile_origin_x_dip: f32,
    tile_origin_y_dip: f32,
    scroll_dip: f32,
    tile_gap_dip: f32,
    allow_folder_create: bool,
) -> Option<DragTarget> {
    if !pointer_x_dip.is_finite()
        || !pointer_y_dip.is_finite()
        || !tile_origin_x_dip.is_finite()
        || !tile_origin_y_dip.is_finite()
        || !scroll_dip.is_finite()
    {
        return None;
    }
    let source_tile = board.tiles.get(source_index)?;
    let local_pointer_y = pointer_y_dip + scroll_dip;
    let local_origin_y = tile_origin_y_dip + scroll_dip;

    if source_tile.kind != crate::tile_board::TileSourceKind::TileFolder
        && let Some(placement) = layout.placements.iter().find(|placement| {
            placement.tile_index != source_index
                && placement_contains(placement.rect, pointer_x_dip, local_pointer_y)
        })
    {
        let target_tile = board.tiles.get(placement.tile_index)?;
        let can_merge = allow_folder_create;
        let r = placement.rect;
        let margin = if allow_folder_create { 0.125 } else { 0.25 };
        let in_merge_zone = pointer_x_dip >= r.x + r.width * margin
            && pointer_x_dip <= r.x + r.width * (1.0 - margin)
            && local_pointer_y >= r.y + r.height * margin
            && local_pointer_y <= r.y + r.height * (1.0 - margin);
        if can_merge && in_merge_zone {
            return Some(DragTarget {
                group_id: target_tile.group.clone(),
                target_index: Some(placement.tile_index),
                after: false,
                merge_into_folder: true,
                grid_slot: None,
            });
        }
    }

    const NEW_GROUP_RIGHT_MARGIN_DIP: f32 = 64.0;
    const NEW_GROUP_BELOW_MARGIN_DIP: f32 = 220.0;

    let source_group_count = board
        .tiles
        .iter()
        .filter(|t| t.group == source_tile.group)
        .count();
    let can_create_new_group = source_group_count > 1 && !layout.groups.is_empty();

    // Collect distinct occupied waterfall columns and find the shortest column
    // (where `pack_grouped` places a newly appended group).
    let mut col_stats: Vec<(f32, f32)> = Vec::new(); // (header_x, bottom_y)
    let mut max_right = f32::NEG_INFINITY;
    for g in &layout.groups {
        let g_bottom = if g.collapsed {
            g.header_rect.y + g.header_rect.height
        } else {
            g.content_bottom.max(g.content_top)
        } + GROUP_BOTTOM_GAP_DIP;
        max_right = max_right.max(g.header_rect.x + g.header_rect.width);
        if let Some((_, existing_bottom)) = col_stats
            .iter_mut()
            .find(|(cx, _)| (*cx - g.header_rect.x).abs() <= 1.0)
        {
            *existing_bottom = existing_bottom.max(g_bottom);
        } else {
            col_stats.push((g.header_rect.x, g_bottom));
        }
    }
    let shortest_col_x = col_stats
        .iter()
        .min_by(|(ax, ab), (bx, bb)| ab.total_cmp(bb).then_with(|| ax.total_cmp(bx)))
        .map(|(x, _)| *x);

    let mut column_groups: Vec<&GroupBand> = layout
        .groups
        .iter()
        .filter(|g| {
            pointer_x_dip >= g.header_rect.x
                && pointer_x_dip <= g.header_rect.x + g.header_rect.width
        })
        .collect();
    if column_groups.is_empty() {
        if layout.groups.is_empty() {
            return None;
        }
        let has_empty_column = col_stats.len() < usize::from(layout.group_columns);
        if can_create_new_group
            && has_empty_column
            && pointer_x_dip > max_right + NEW_GROUP_RIGHT_MARGIN_DIP
        {
            return Some(DragTarget::new_group(layout.groups.len()));
        }
        // In the horizontal gap between columns, left of column 0, or past the
        // right edge when all columns are occupied: snap to the horizontally
        // nearest existing column instead of spuriously creating a group.
        let best_col_x = layout
            .groups
            .iter()
            .min_by(|a, b| {
                let da = if pointer_x_dip < a.header_rect.x {
                    a.header_rect.x - pointer_x_dip
                } else if pointer_x_dip > a.header_rect.x + a.header_rect.width {
                    pointer_x_dip - (a.header_rect.x + a.header_rect.width)
                } else {
                    0.0
                };
                let db = if pointer_x_dip < b.header_rect.x {
                    b.header_rect.x - pointer_x_dip
                } else if pointer_x_dip > b.header_rect.x + b.header_rect.width {
                    pointer_x_dip - (b.header_rect.x + b.header_rect.width)
                } else {
                    0.0
                };
                da.total_cmp(&db)
            })
            .map(|g| g.header_rect.x)?;
        column_groups = layout
            .groups
            .iter()
            .filter(|g| (g.header_rect.x - best_col_x).abs() <= 1.0)
            .collect();
    }
    column_groups.sort_by(|a, b| a.header_rect.y.total_cmp(&b.header_rect.y));
    let mut picked = column_groups[column_groups.len() - 1];
    for pair in column_groups.windows(2) {
        let upper_bottom = if pair[0].collapsed {
            pair[0].header_rect.y + pair[0].header_rect.height
        } else {
            pair[0].content_bottom.max(pair[0].content_top)
        };
        if local_pointer_y < upper_bottom + GROUP_BOTTOM_GAP_DIP * 0.35 {
            picked = pair[0];
            break;
        }
    }
    let is_bottom_group = column_groups
        .last()
        .is_some_and(|last| std::ptr::eq(picked, *last));
    let picked_bottom = if picked.collapsed {
        picked.header_rect.y + picked.header_rect.height
    } else {
        picked.content_bottom.max(picked.content_top)
    };
    let all_cols_used = col_stats.len() >= usize::from(layout.group_columns);
    let picked_is_shortest_col =
        shortest_col_x.is_some_and(|sx| (picked.header_rect.x - sx).abs() <= 1.0);
    if can_create_new_group
        && all_cols_used
        && is_bottom_group
        && picked_is_shortest_col
        && local_pointer_y > picked_bottom + NEW_GROUP_BELOW_MARGIN_DIP
    {
        return Some(DragTarget::new_group(layout.groups.len()));
    }
    if picked.collapsed {
        return Some(DragTarget {
            group_id: picked.group_id.clone(),
            target_index: None,
            after: true,
            merge_into_folder: false,
            grid_slot: None,
        });
    }
    let tile_gap = tile_gap_dip.clamp(0.0, 16.0);
    let stride = GRID_UNIT_DIP + tile_gap;
    let (raw_col_span, raw_row_span) = source_tile.size.footprint();
    let col_span = raw_col_span.min(layout.columns).max(1);
    let row_span = raw_row_span.max(1);
    let max_col = layout.columns.saturating_sub(col_span);
    let existing_rows = (((picked.content_bottom - picked.content_top + tile_gap).max(stride)
        / stride)
        .ceil() as u16)
        .max(row_span);
    let max_row = if is_bottom_group {
        existing_rows.saturating_add(2).min(200)
    } else {
        // Strictly clamp non-bottom stacked groups so dragging inside an upper
        // group never expands it downward into the group directly beneath it.
        existing_rows.saturating_sub(row_span)
    };
    let snap_col = ((tile_origin_x_dip - picked.header_rect.x) / stride)
        .round()
        .clamp(0.0, f32::from(max_col)) as u16;
    let snap_row = ((local_origin_y - picked.content_top) / stride)
        .round()
        .clamp(0.0, f32::from(max_row)) as u16;
    Some(DragTarget {
        group_id: picked.group_id.clone(),
        target_index: None,
        after: false,
        merge_into_folder: false,
        grid_slot: Some((snap_col, snap_row)),
    })
}

fn rects_intersect_cells(a: (u16, u16, u16, u16), b: (u16, u16, u16, u16)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

fn cell_can_place(rows: &[u16], row: usize, col: u16, col_span: u16, row_span: u16) -> bool {
    let mask = (((1u32 << u32::from(col_span)) - 1) << col) as u16;
    (row..row + usize::from(row_span)).all(|r| rows.get(r).copied().unwrap_or(0) & mask == 0)
}

fn cell_mark(rows: &mut Vec<u16>, row: usize, col: u16, col_span: u16, row_span: u16) {
    let end = row + usize::from(row_span);
    if rows.len() < end {
        rows.resize(end, 0);
    }
    let mask = (((1u32 << u32::from(col_span)) - 1) << col) as u16;
    for slot in &mut rows[row..end] {
        *slot |= mask;
    }
}

/// Apply a drag target using free-grid placement so sibling tiles stay at
/// their exact grid coordinates instead of reflowing to the top-left.
pub fn apply_drag_target_in_grid(
    board: &mut TileBoard,
    source: usize,
    target: &DragTarget,
    columns: u16,
    tile_gap_dip: f32,
) -> bool {
    apply_drag_target_in_grid_with_avoidance(board, source, target, columns, tile_gap_dip, true)
}

/// Apply a drag target with configurable sibling avoidance.
/// When `avoid_others` is false, dropping onto any occupied cell returns
/// `false` without modifying `board`, leaving sibling tiles untouched.
pub fn apply_drag_target_in_grid_with_avoidance(
    board: &mut TileBoard,
    source: usize,
    target: &DragTarget,
    columns: u16,
    tile_gap_dip: f32,
    avoid_others: bool,
) -> bool {
    let columns = sanitize_columns(columns);
    let Some(source_tile) = board.tiles.get(source).cloned() else {
        return false;
    };
    let old_group = source_tile.group.clone();
    if target.is_new_group() {
        board.materialize_group_positions(&old_group, columns, tile_gap_dip);
        let source_id = source_tile.id.clone();
        if !apply_new_group_drag(board, source, &source_tile, target) {
            return false;
        }
        if let Some(moved) = board.tiles.iter_mut().find(|t| t.id == source_id) {
            moved.grid_col = Some(0);
            moved.grid_row = Some(0);
        }
        return true;
    }
    if target.merge_into_folder {
        board.materialize_group_positions(&old_group, columns, tile_gap_dip);
        board.materialize_group_positions(&target.group_id, columns, tile_gap_dip);
        return apply_drag_target(board, source, target);
    }
    if let Some((raw_dest_col, raw_dest_row)) = target.grid_slot {
        if target.group_id.is_empty() || !group_exists(board, &target.group_id) {
            return false;
        }
        let (raw_w, raw_h) = board.tiles[source].size.footprint();
        let col_span = raw_w.min(columns).max(1);
        let row_span = raw_h.max(1);
        let dest_col = raw_dest_col.min(columns.saturating_sub(col_span));
        let dest_row = raw_dest_row.min(MAX_GRID_ROW);
        let old_col = board.tiles[source].grid_col;
        let old_row = board.tiles[source].grid_row;
        if old_group == target.group_id && old_col == Some(dest_col) && old_row == Some(dest_row) {
            return false;
        }
        if !avoid_others {
            let mut probe = board.clone();
            probe.materialize_group_positions(&target.group_id, columns, tile_gap_dip);
            let dest_rect = (dest_col, dest_row, col_span, row_span);
            let blocked = probe.tiles.iter().enumerate().any(|(idx, tile)| {
                if idx == source || tile.group != target.group_id {
                    return false;
                }
                let Some((c, r)) = tile.grid_col.zip(tile.grid_row) else {
                    return false;
                };
                let (tw, th) = tile.size.footprint();
                let w = tw.min(columns).max(1);
                let h = th.max(1);
                rects_intersect_cells(
                    dest_rect,
                    (c.min(columns.saturating_sub(w)), r.min(MAX_GRID_ROW), w, h),
                )
            });
            if blocked {
                return false;
            }
            board.materialize_group_positions(&old_group, columns, tile_gap_dip);
            if target.group_id != old_group {
                board.materialize_group_positions(&target.group_id, columns, tile_gap_dip);
            }
            board.tiles[source].group = target.group_id.clone();
            board.tiles[source].grid_col = Some(dest_col);
            board.tiles[source].grid_row = Some(dest_row);
            remove_empty_group(board, &old_group);
            return true;
        }
        board.materialize_group_positions(&old_group, columns, tile_gap_dip);
        if target.group_id != old_group {
            board.materialize_group_positions(&target.group_id, columns, tile_gap_dip);
        }
        board.tiles[source].group = target.group_id.clone();
        board.tiles[source].grid_col = Some(dest_col);
        board.tiles[source].grid_row = Some(dest_row);

        let dest_rect = (dest_col, dest_row, col_span, row_span);
        let mut rows = Vec::new();
        cell_mark(
            &mut rows,
            usize::from(dest_row),
            dest_col,
            col_span,
            row_span,
        );
        let mut overlapping = Vec::new();
        for (idx, tile) in board.tiles.iter().enumerate() {
            if idx == source || tile.group != target.group_id {
                continue;
            }
            let Some((c, r)) = tile.grid_col.zip(tile.grid_row) else {
                continue;
            };
            let (tw, th) = tile.size.footprint();
            let w = tw.min(columns).max(1);
            let h = th.max(1);
            let c = c.min(columns.saturating_sub(w));
            let r = r.min(MAX_GRID_ROW);
            if rects_intersect_cells(dest_rect, (c, r, w, h)) {
                overlapping.push((r, c, idx, w, h));
            } else {
                cell_mark(&mut rows, usize::from(r), c, w, h);
            }
        }
        overlapping.sort_unstable();
        if old_group == target.group_id
            && overlapping.len() == 1
            && let (Some(oc), Some(or)) = (old_col, old_row)
        {
            let (_, _, idx, w, h) = overlapping[0];
            let swap_col = oc.min(columns.saturating_sub(w));
            let swap_row = or.min(MAX_GRID_ROW);
            if cell_can_place(&rows, usize::from(swap_row), swap_col, w, h) {
                board.tiles[idx].grid_col = Some(swap_col);
                board.tiles[idx].grid_row = Some(swap_row);
                remove_empty_group(board, &old_group);
                return true;
            }
        }
        for (cur_r, cur_c, idx, w, h) in overlapping {
            let max_c = columns.saturating_sub(w);
            let mut placed = None;
            let mut cand_r = usize::from(cur_r);
            while placed.is_none() {
                let mut cols: Vec<u16> = (0..=max_c).collect();
                cols.sort_by_key(|&c| (c.abs_diff(cur_c), c));
                for c in cols {
                    if cell_can_place(&rows, cand_r, c, w, h) {
                        placed = Some((cand_r, c));
                        break;
                    }
                }
                cand_r += 1;
            }
            let (final_r, final_c) = placed.expect("an empty row always accepts a tile");
            board.tiles[idx].grid_col = Some(final_c);
            board.tiles[idx].grid_row = Some(u16::try_from(final_r).unwrap_or(MAX_GRID_ROW));
            cell_mark(&mut rows, final_r, final_c, w, h);
        }
        remove_empty_group(board, &old_group);
        return true;
    }

    board.materialize_group_positions(&old_group, columns, tile_gap_dip);
    let source_id = source_tile.id.clone();
    if apply_drag_target(board, source, target) {
        if let Some(moved) = board.tiles.iter_mut().find(|t| t.id == source_id) {
            moved.grid_col = None;
            moved.grid_row = None;
        }
        true
    } else {
        false
    }
}

/// Destination for dragging a whole group by its header grip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDragTarget {
    pub group_id: String,
    pub after: bool,
}

/// Compute visual tile reading order across groups: each group in persisted
/// order, and tiles inside each group sorted top-to-bottom, then left-to-right.
#[must_use]
pub fn visual_tile_order(layout: &GroupedLayout) -> Vec<usize> {
    let mut ordered = Vec::with_capacity(layout.placements.len());
    for group in &layout.groups {
        let mut group_items: Vec<&GridPlacement> = layout
            .placements
            .iter()
            .filter(|placement| group.tile_indices.contains(&placement.tile_index))
            .collect();
        group_items.sort_by_key(|placement| {
            (
                placement.rect.y.round() as i32,
                placement.rect.x.round() as i32,
                placement.tile_index,
            )
        });
        ordered.extend(
            group_items
                .into_iter()
                .map(|placement| placement.tile_index),
        );
    }
    ordered
}

/// Resolve a group drag to the nearest other group.
/// - When the pointer is horizontally inside a group column, compare against
///   that group's full vertical midpoint (header + content) instead of just
///   the thin header bar.
/// - When dragging across horizontal waterfall columns, compare against the
///   target group's horizontal midpoint so left/right insertion matches intent.
#[must_use]
pub fn resolve_group_drag_target(
    layout: &GroupedLayout,
    source_group_id: &str,
    x_dip: f32,
    y_dip: f32,
    scroll_dip: f32,
) -> Option<GroupDragTarget> {
    if !x_dip.is_finite() || !y_dip.is_finite() || !scroll_dip.is_finite() {
        return None;
    }
    if !layout
        .groups
        .iter()
        .any(|group| group.group_id == source_group_id)
    {
        return None;
    }
    let local_y = y_dip + scroll_dip;
    let group_bottom = |group: &GroupBand| {
        if group.collapsed {
            group.header_rect.y + group.header_rect.height
        } else {
            group.content_bottom.max(group.content_top)
        }
    };
    let (_, target) = layout
        .groups
        .iter()
        .enumerate()
        .filter(|(_, group)| group.group_id != source_group_id)
        .min_by(|(left_index, left), (right_index, right)| {
            let distance = |group: &GroupBand| {
                let rect = group.header_rect;
                let bottom = group_bottom(group);
                let dx = if x_dip < rect.x {
                    rect.x - x_dip
                } else if x_dip > rect.x + rect.width {
                    x_dip - (rect.x + rect.width)
                } else {
                    0.0
                };
                let dy = if local_y < rect.y {
                    rect.y - local_y
                } else if local_y > bottom {
                    local_y - bottom
                } else {
                    0.0
                };
                dx * dx + dy * dy
            };
            distance(left)
                .total_cmp(&distance(right))
                .then_with(|| left_index.cmp(right_index))
        })?;
    let rect = target.header_rect;
    let bottom = group_bottom(target);
    let inside_col = x_dip >= rect.x && x_dip <= rect.x + rect.width;
    let after = if inside_col {
        let mid_y = (rect.y + bottom) * 0.5;
        local_y > mid_y
    } else {
        let mid_x = rect.x + rect.width * 0.5;
        x_dip > mid_x
    };
    Some(GroupDragTarget {
        group_id: target.group_id.clone(),
        after,
    })
}

/// Resolve a group drag by simulating every possible insertion order under
/// `pack_grouped_with_metrics` (shortest-column waterfall) and picking the
/// target whose ACTUAL landing rectangle sits closest to the pointer.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn resolve_group_drag_target_for_board(
    board: &TileBoard,
    group_units: u16,
    canvas_width_dip: f32,
    tile_gap_dip: f32,
    group_gap_dip: f32,
    source_group_id: &str,
    x_dip: f32,
    y_dip: f32,
    scroll_dip: f32,
    previous_target: Option<&GroupDragTarget>,
) -> Option<GroupDragTarget> {
    if !x_dip.is_finite() || !y_dip.is_finite() || !scroll_dip.is_finite() {
        return None;
    }
    let group_count = board.groups.len();
    if group_count < 2 {
        return None;
    }
    let source_index = board
        .groups
        .iter()
        .position(|group| group.id == source_group_id)?;
    let local_y = y_dip + scroll_dip;

    let remaining_groups: Vec<&TileGroup> = board
        .groups
        .iter()
        .filter(|g| g.id != source_group_id)
        .collect();

    let prev_pos = previous_target
        .and_then(|t| {
            remaining_groups
                .iter()
                .position(|g| g.id == t.group_id)
                .map(|idx| if t.after { idx + 1 } else { idx })
        })
        .unwrap_or(source_index);

    let mut best_pos = source_index;
    let mut best_cost = f32::INFINITY;
    let mut prev_cost = f32::INFINITY;

    for pos in 0..group_count {
        let mut candidate = board.clone();
        let moved = candidate.groups.remove(source_index);
        candidate.groups.insert(pos, moved);
        let cand_layout = pack_grouped_with_metrics(
            &candidate,
            group_units,
            canvas_width_dip,
            tile_gap_dip,
            group_gap_dip,
        );
        let Some(band) = cand_layout
            .groups
            .iter()
            .find(|g| g.group_id == source_group_id)
        else {
            continue;
        };
        let rect = band.header_rect;
        let band_bottom = if band.collapsed {
            rect.y + rect.height
        } else {
            band.content_bottom.max(rect.y + rect.height)
        };
        let dx = if x_dip < rect.x {
            rect.x - x_dip
        } else if x_dip > rect.x + rect.width {
            x_dip - (rect.x + rect.width)
        } else {
            0.0
        };
        let dy_body = if local_y < rect.y {
            rect.y - local_y
        } else if local_y > band_bottom {
            local_y - band_bottom
        } else {
            0.0
        };
        let dy_header = (local_y - (rect.y + rect.height * 0.5)).abs();
        let dx_center = (x_dip - (rect.x + rect.width * 0.5)).abs();
        let cost = dx * 4.0 + dy_body * 2.0 + dy_header * 0.35 + dx_center * 0.05;
        if pos == prev_pos {
            prev_cost = cost;
        }
        if cost < best_cost {
            best_cost = cost;
            best_pos = pos;
        }
    }

    if prev_cost <= best_cost + 8.0 {
        best_pos = prev_pos;
    }
    if best_pos == source_index {
        return None;
    }
    if best_pos == 0 {
        Some(GroupDragTarget {
            group_id: remaining_groups[0].id.clone(),
            after: false,
        })
    } else {
        Some(GroupDragTarget {
            group_id: remaining_groups[best_pos - 1].id.clone(),
            after: true,
        })
    }
}

/// Reorder whole groups while leaving tile membership and stable IDs intact.
pub fn apply_group_drag_target(
    board: &mut TileBoard,
    source_group_id: &str,
    target: &GroupDragTarget,
) -> bool {
    if source_group_id == target.group_id || !group_exists(board, &target.group_id) {
        return false;
    }
    let Some(source_index) = board
        .groups
        .iter()
        .position(|group| group.id == source_group_id)
    else {
        return false;
    };
    let Some(target_index) = board
        .groups
        .iter()
        .position(|group| group.id == target.group_id)
    else {
        return false;
    };
    if (target_index == source_index + 1 && !target.after)
        || (target_index + 1 == source_index && target.after)
    {
        return false;
    }
    let moved = board.groups.remove(source_index);
    let target_position = board
        .groups
        .iter()
        .position(|group| group.id == target.group_id)
        .unwrap_or(target_index.min(board.groups.len()));
    let insert_at = if target.after {
        target_position + 1
    } else {
        target_position
    };
    board
        .groups
        .insert(insert_at.min(board.groups.len()), moved);
    true
}

/// Apply a toolbar or keyboard size command to selected tiles.
pub fn resize_tiles(tiles: &mut [Tile], selected: &[usize], size: TileSize) -> usize {
    let mut changed = 0;
    let mut seen = HashSet::new();
    for index in selected.iter().copied() {
        if let Some(tile) = tiles.get_mut(index)
            && seen.insert(index)
            && tile.size != size
        {
            tile.size = size;
            changed += 1;
        }
    }
    changed
}

/// Unpin a tile from the board only. The target file remains untouched.
pub fn unpin_tile(board: &mut TileBoard, index: usize) -> Option<Tile> {
    let removed = (index < board.tiles.len()).then(|| board.tiles.remove(index))?;
    remove_empty_group(board, &removed.group);
    Some(removed)
}

/// Map an override index to the persisted palette. Invalid indices fall back to
/// the caller-supplied automatic accent.
#[must_use]
pub fn preset_or_accent(override_index: Option<u8>, automatic: [u8; 3]) -> [u8; 3] {
    override_index
        .and_then(|index| TILE_COLOR_PRESETS.get(usize::from(index)).copied())
        .unwrap_or(automatic)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TileSourceKind;
    use crate::tile_board::{TileGroup, pack};

    fn tile(index: usize, size: TileSize) -> Tile {
        Tile::new(
            TileSourceKind::File,
            format!(r"C:\demo\file{index}.txt"),
            size,
            "desktop",
        )
    }

    fn board_with(sizes: &[TileSize]) -> TileBoard {
        TileBoard {
            tiles: sizes
                .iter()
                .enumerate()
                .map(|(index, size)| tile(index, *size))
                .collect(),
            ..TileBoard::default()
        }
    }

    #[test]
    fn spatial_navigation_follows_packed_geometry() {
        let board = board_with(&[TileSize::Small; 8]);
        let placements = pack(&board.tiles, 6);
        assert_eq!(
            spatial_neighbor(&placements, 0, SpatialDirection::Right),
            Some(1)
        );
        assert_eq!(
            spatial_neighbor(&placements, 1, SpatialDirection::Left),
            Some(0)
        );
        assert_eq!(
            spatial_neighbor(&placements, 0, SpatialDirection::Down),
            Some(6)
        );
        assert_eq!(
            spatial_neighbor(&placements, 7, SpatialDirection::Up),
            Some(1)
        );
        assert_eq!(spatial_neighbor(&placements, 0, SpatialDirection::Up), None);
    }

    #[test]
    fn spatial_navigation_handles_mixed_sizes() {
        let board = board_with(&[
            TileSize::Large,
            TileSize::Small,
            TileSize::Small,
            TileSize::Small,
            TileSize::Small,
            TileSize::Small,
        ]);
        let placements = pack(&board.tiles, 6);
        assert_eq!(
            spatial_neighbor(&placements, 1, SpatialDirection::Right),
            Some(2)
        );
        assert_eq!(
            spatial_neighbor(&placements, 2, SpatialDirection::Left),
            Some(1)
        );
        assert_eq!(
            spatial_neighbor(&placements, 1, SpatialDirection::Down),
            Some(3)
        );
        assert_eq!(
            spatial_neighbor(&placements, 3, SpatialDirection::Up),
            Some(1)
        );
        assert_eq!(
            spatial_neighbor(&placements, 3, SpatialDirection::Down),
            Some(5)
        );
    }

    #[test]
    fn hit_testing_accounts_for_scroll() {
        let board = board_with(&[TileSize::Small; 20]);
        let placements = pack(&board.tiles, 6);
        assert_eq!(hit_test_placements(&placements, 1.0, 1.0, 0.0), Some(0));
        assert_eq!(hit_test_placements(&placements, 1.0, 1.0, 104.0), Some(12));
        assert_eq!(hit_test_placements(&placements, 50.0, 1.0, 0.0), None);
    }

    #[test]
    fn grouped_pack_keeps_global_indices_and_offsets_sections() {
        let mut board = TileBoard {
            groups: vec![
                TileGroup {
                    id: "work".to_owned(),
                    title: "Work".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "play".to_owned(),
                    title: "Play".to_owned(),
                    collapsed: false,
                },
            ],
            ..TileBoard::default()
        };
        let mut first = tile(0, TileSize::Large);
        first.group = "work".to_owned();
        let mut second = tile(1, TileSize::Small);
        second.group = "play".to_owned();
        let mut third = tile(2, TileSize::Small);
        third.group = "work".to_owned();
        board.tiles = vec![first, second, third];

        let layout = pack_grouped(&board, 6, 308.0);
        assert_eq!(layout.groups.len(), 2);
        assert_eq!(layout.groups[0].tile_indices, vec![0, 2]);
        assert_eq!(layout.groups[1].tile_indices, vec![1]);
        assert_eq!(layout.placements.len(), 3);
        assert!(layout.placements.iter().any(|item| item.tile_index == 2));
        let play = &layout.groups[1];
        assert!(play.header_rect.y > layout.groups[0].content_bottom);
        assert!(layout.content_height >= play.content_bottom);
    }

    #[test]
    fn collapsed_group_keeps_header_and_skips_tiles() {
        let mut board = board_with(&[TileSize::Small, TileSize::Small]);
        board.groups.push(TileGroup {
            id: "later".to_owned(),
            title: "Later".to_owned(),
            collapsed: true,
        });
        board.tiles[1].group = "later".to_owned();
        let layout = pack_grouped(&board, 6, 308.0);
        assert_eq!(layout.placements.len(), 1);
        assert_eq!(layout.groups[1].tile_indices, vec![1]);
        assert!(layout.groups[1].collapsed);
        assert_eq!(
            layout.groups[1].content_bottom,
            layout.groups[1].header_rect.y + GROUP_HEADER_HEIGHT_DIP
        );
        assert_eq!(layout.group_header_at(10.0, 2.0, 0.0), Some(0));
        assert_eq!(
            layout.group_header_at(10.0, layout.groups[1].header_rect.y + 1.0, 0.0),
            Some(1)
        );
    }

    #[test]
    fn grouped_pack_synthesizes_missing_group_in_tile_order() {
        let mut board = board_with(&[TileSize::Small, TileSize::Small]);
        board.tiles[0].group = "missing-a".to_owned();
        board.tiles[1].group = "missing-b".to_owned();
        let layout = pack_grouped(&board, 6, 308.0);
        assert_eq!(layout.groups.len(), 3);
        assert_eq!(layout.groups[1].group_id, "missing-a");
        assert_eq!(layout.groups[2].group_id, "missing-b");
        assert_eq!(layout.placements.len(), 2);
    }

    #[test]
    fn grouped_layout_resolves_drag_target_section() {
        let board = board_with(&[TileSize::Small; 2]);
        let layout = pack_grouped(&board, 6, 308.0);
        let group = &layout.groups[0];
        assert_eq!(layout.group_at_y(group.header_rect.y + 1.0), Some(0));
        assert_eq!(layout.group_at_y(group.content_top + 10.0), Some(0));
        assert_eq!(layout.group_at_y(layout.content_height + 100.0), None);
    }

    #[test]
    fn grouped_pack_uses_shortest_waterfall_column_and_ties_choose_left() {
        let mut board = TileBoard {
            groups: vec![
                TileGroup {
                    id: "a".into(),
                    title: "A".into(),
                    collapsed: false,
                },
                TileGroup {
                    id: "b".into(),
                    title: "B".into(),
                    collapsed: false,
                },
                TileGroup {
                    id: "c".into(),
                    title: "C".into(),
                    collapsed: false,
                },
            ],
            ..TileBoard::default()
        };
        let mut medium = tile(0, TileSize::Medium);
        medium.group = "a".into();
        let mut small_b = tile(1, TileSize::Small);
        small_b.group = "b".into();
        let mut small_c = tile(2, TileSize::Small);
        small_c.group = "c".into();
        board.tiles = vec![medium, small_b, small_c];

        // 652 DIP fits exactly two 308 DIP groups with a 36 DIP gutter.
        let layout = pack_grouped(&board, 6, 652.0);
        assert_eq!(layout.group_columns, 2);
        assert_eq!(layout.group_width, 308.0);
        assert_eq!(
            (
                layout.groups[0].header_rect.x,
                layout.groups[0].header_rect.y
            ),
            (0.0, 0.0)
        );
        assert_eq!(
            (
                layout.groups[1].header_rect.x,
                layout.groups[1].header_rect.y
            ),
            (344.0, 0.0)
        );
        // A is taller (156), so C chooses the second column at B's bottom (104).
        assert_eq!(
            (
                layout.groups[2].header_rect.x,
                layout.groups[2].header_rect.y
            ),
            (344.0, 104.0)
        );
        assert_eq!(layout.content_height, 188.0);

        let mut equal = TileBoard {
            groups: board.groups.clone(),
            ..TileBoard::default()
        };
        for (index, group) in ["a", "b", "c"].into_iter().enumerate() {
            let mut item = tile(index, TileSize::Small);
            item.group = group.into();
            equal.tiles.push(item);
        }
        let tied = pack_grouped(&equal, 6, 652.0);
        assert_eq!(
            (tied.groups[1].header_rect.x, tied.groups[1].header_rect.y),
            (344.0, 0.0)
        );
        // Equal bottoms at 104 choose the leftmost column for the third group.
        assert_eq!(
            (tied.groups[2].header_rect.x, tied.groups[2].header_rect.y),
            (0.0, 104.0)
        );
        assert!(tied.group_at(10.0, 110.0).is_some());
        assert_eq!(tied.group_at(10.0, 110.0), Some(2));
        assert_eq!(tied.group_at(350.0, 10.0), Some(1));
    }

    #[test]
    fn grouped_pack_keeps_one_waterfall_column_on_narrow_canvas() {
        let mut board = TileBoard {
            groups: vec![
                TileGroup {
                    id: "a".into(),
                    title: "A".into(),
                    collapsed: false,
                },
                TileGroup {
                    id: "b".into(),
                    title: "B".into(),
                    collapsed: false,
                },
            ],
            ..TileBoard::default()
        };
        let mut first = tile(0, TileSize::Small);
        first.group = "a".into();
        let mut second = tile(1, TileSize::Small);
        second.group = "b".into();
        board.tiles = vec![first, second];
        let layout = pack_grouped(&board, 6, 307.0);
        assert_eq!(layout.group_columns, 1);
        assert_eq!(
            (
                layout.groups[0].header_rect.x,
                layout.groups[0].header_rect.y
            ),
            (0.0, 0.0)
        );
        assert_eq!(
            (
                layout.groups[1].header_rect.x,
                layout.groups[1].header_rect.y
            ),
            (0.0, 104.0)
        );
        assert_eq!(layout.content_height, 188.0);
    }

    #[test]
    fn grouped_pack_supports_eight_unit_groups_with_412_dip_width() {
        let board = board_with(&[TileSize::Wide, TileSize::Large, TileSize::Medium]);
        let layout = pack_grouped(&board, 8, 860.0);
        assert_eq!(layout.columns, 8);
        assert_eq!(layout.group_width, 412.0);
        assert_eq!(layout.group_columns, 2);
        assert_eq!(layout.placements.len(), 3);
        assert!(
            layout
                .placements
                .iter()
                .all(|placement| placement.rect.x + placement.rect.width <= 412.0)
        );
    }

    #[test]
    fn collapsed_group_consumes_only_the_32_dip_header() {
        let mut board = board_with(&[TileSize::Small, TileSize::Small, TileSize::Small]);
        board.groups.push(TileGroup {
            id: "folded".into(),
            title: "Folded".into(),
            collapsed: true,
        });
        board.tiles[0].group = "folded".into();
        board.tiles[1].group = "desktop".into();
        board.tiles[2].group = "desktop".into();
        let layout = pack_grouped(&board, 6, 308.0);
        let desktop = &layout.groups[0];
        assert_eq!(desktop.header_rect.y, 0.0);
        assert_eq!(desktop.content_top, 36.0);
        assert_eq!(desktop.content_bottom, 84.0);
        let folded = &layout.groups[1];
        // The collapsed group consumes only its header and the 20 DIP bottom gap.
        assert_eq!(folded.header_rect.y, 104.0);
        assert_eq!(folded.header_rect.height, GROUP_HEADER_HEIGHT_DIP);
        assert_eq!(folded.content_bottom, 136.0);
        assert_eq!(layout.content_height, 136.0);
    }

    #[test]
    fn visible_indices_include_margin_and_skip_offscreen_rows() {
        let board = board_with(&[TileSize::Small; 18]);
        let placements = pack(&board.tiles, 6);
        let visible = visible_tile_indices(&placements, 104.0, 0.0, 1.0, 0.0);
        assert_eq!(visible, vec![12, 13, 14, 15, 16, 17]);
        assert!(visible_tile_indices(&placements, 0.0, 100.0, 101.0, 0.0).is_empty());
        assert_eq!(
            visible_tile_indices(&placements, 104.0, 0.0, 1.0, 8.0),
            (6..18).collect::<Vec<_>>()
        );
    }

    #[test]
    fn selection_toggle_and_range_are_deterministic() {
        let mut selection = TileSelection::default();
        selection.click(2, false, false);
        assert!(selection.contains_only(2));
        selection.click(4, true, false);
        assert_eq!(selection.selected_indices(), vec![2, 4]);
        selection.click(1, false, true);
        assert_eq!(selection.selected_indices(), vec![1, 2]);
        selection.click(2, true, false);
        assert_eq!(selection.selected_indices(), vec![1]);
    }

    #[test]
    fn keyboard_focus_moves_and_extends_selection() {
        let board = board_with(&[TileSize::Small; 12]);
        let placements = pack(&board.tiles, 6);
        let mut selection = TileSelection::default();
        assert!(selection.move_focus(&placements, SpatialDirection::Right, false));
        assert_eq!(selection.focused(), Some(0));
        assert!(selection.move_focus(&placements, SpatialDirection::Right, false));
        assert_eq!(selection.focused(), Some(1));
        assert!(selection.move_focus(&placements, SpatialDirection::Down, true));
        assert_eq!(selection.selected_indices(), vec![1, 7]);
    }

    #[test]
    fn select_all_and_retain_valid_drop_stale_indices() {
        let mut selection = TileSelection::default();
        selection.select_all(5);
        selection.retain_valid(3);
        assert_eq!(selection.selected_indices(), vec![0, 1, 2]);
        assert_eq!(selection.focused(), Some(0));
    }

    #[test]
    fn drag_target_resolves_left_right_and_self_noop() {
        let board = board_with(&[TileSize::Small; 4]);
        let layout = pack_grouped(&board, 6, 308.0);
        let target_rect = layout
            .placements
            .iter()
            .find(|placement| placement.tile_index == 2)
            .expect("target placement")
            .rect;
        let y = target_rect.y + target_rect.height * 0.5;
        let before = resolve_drag_target(
            &board,
            &layout,
            0,
            target_rect.x + target_rect.width * 0.25,
            y,
            0.0,
        )
        .expect("before target");
        assert_eq!(before.group_id, "desktop");
        assert_eq!(before.target_index, Some(2));
        assert!(!before.after);

        let after = resolve_drag_target(
            &board,
            &layout,
            0,
            target_rect.x + target_rect.width * 0.75,
            y,
            0.0,
        )
        .expect("after target");
        assert_eq!(after.target_index, Some(2));
        assert!(after.after);

        let source_rect = layout
            .placements
            .iter()
            .find(|placement| placement.tile_index == 0)
            .expect("source placement")
            .rect;
        let unchanged = resolve_drag_target(
            &board,
            &layout,
            0,
            source_rect.x + 4.0,
            source_rect.y + 4.0,
            0.0,
        )
        .expect("self target");
        assert_eq!(unchanged.target_index, Some(0));
        let mut unchanged_board = board.clone();
        assert!(!apply_drag_target(&mut unchanged_board, 0, &unchanged));
        assert_eq!(unchanged_board, board);

        assert!(resolve_drag_target(&board, &layout, 99, 0.0, 0.0, 0.0).is_none());
        assert!(resolve_drag_target(&board, &layout, 0, f32::NAN, 0.0, 0.0).is_none());
        assert!(resolve_drag_target(&board, &layout, 0, 0.0, 0.0, f32::INFINITY).is_none());
    }

    #[test]
    fn drag_target_accounts_for_scroll_and_gaps() {
        let board = board_with(&[TileSize::Small; 12]);
        let layout = pack_grouped(&board, 6, 308.0);
        let target_rect = layout
            .placements
            .iter()
            .find(|placement| placement.tile_index == 9)
            .expect("target placement")
            .rect;
        let scroll = 120.0;
        let target = resolve_drag_target(
            &board,
            &layout,
            0,
            target_rect.x + 6.0,
            target_rect.y + 12.0 - scroll,
            scroll,
        )
        .expect("scrolled target");
        assert_eq!(target.target_index, Some(9));
        assert!(!target.after);

        // A point in the four-DIP horizontal gutter resolves to the nearest
        // tile instead of becoming a dead zone.
        let spacer = resolve_drag_target(
            &board,
            &layout,
            0,
            target_rect.x + target_rect.width + 3.0,
            target_rect.y + target_rect.height * 0.5,
            0.0,
        )
        .expect("gutter target");
        assert!(spacer.target_index.is_some());
    }

    #[test]
    fn drag_target_handles_empty_collapsed_and_cross_group_destinations() {
        let mut board = board_with(&[TileSize::Small; 4]);
        board.groups.extend([
            TileGroup {
                id: "work".to_owned(),
                title: "Work".to_owned(),
                collapsed: false,
            },
            TileGroup {
                id: "empty".to_owned(),
                title: "Empty".to_owned(),
                collapsed: false,
            },
            TileGroup {
                id: "folded".to_owned(),
                title: "Folded".to_owned(),
                collapsed: true,
            },
        ]);
        board.tiles[2].group = "work".to_owned();
        board.tiles[3].group = "folded".to_owned();
        let layout = pack_grouped(&board, 6, 308.0);

        let work_rect = layout
            .placements
            .iter()
            .find(|placement| placement.tile_index == 2)
            .expect("work placement")
            .rect;
        let cross = resolve_drag_target(
            &board,
            &layout,
            0,
            work_rect.x + work_rect.width * 0.75,
            work_rect.y + work_rect.height * 0.5,
            0.0,
        )
        .expect("cross-group target");
        assert_eq!(cross.group_id, "work");
        assert_eq!(cross.target_index, Some(2));
        assert!(cross.after);

        let empty_header = layout
            .groups
            .iter()
            .find(|group| group.group_id == "empty")
            .expect("empty group")
            .header_rect;
        let empty = resolve_drag_target(
            &board,
            &layout,
            0,
            empty_header.x + 8.0,
            empty_header.y + empty_header.height * 0.5,
            0.0,
        )
        .expect("empty group target");
        assert_eq!(empty.group_id, "empty");
        assert_eq!(empty.target_index, None);
        assert!(empty.after);

        let folded_header = layout
            .groups
            .iter()
            .find(|group| group.group_id == "folded")
            .expect("folded group")
            .header_rect;
        let folded = resolve_drag_target(
            &board,
            &layout,
            0,
            folded_header.x + 8.0,
            folded_header.y + folded_header.height * 0.5,
            0.0,
        )
        .expect("folded group target");
        assert_eq!(folded.group_id, "folded");
        assert_eq!(folded.target_index, None);

        let mut moved = board.clone();
        assert!(apply_drag_target(&mut moved, 0, &empty));
        assert_eq!(moved.tiles.len(), board.tiles.len());
        assert_eq!(
            moved
                .tiles
                .iter()
                .filter(|tile| tile.group == "empty")
                .count(),
            1
        );
        let mut ids: Vec<&str> = moved.tiles.iter().map(|tile| tile.id.as_str()).collect();
        ids.sort_unstable();
        let mut original: Vec<&str> = board.tiles.iter().map(|tile| tile.id.as_str()).collect();
        original.sort_unstable();
        assert_eq!(ids, original);

        let original_folded_id = board.tiles[3].id.clone();
        let moved_id = board.tiles[0].id.clone();
        let mut appended = board;
        assert!(apply_drag_target(&mut appended, 0, &folded));
        let folded_tiles: Vec<&str> = appended
            .tiles
            .iter()
            .filter(|tile| tile.group == "folded")
            .map(|tile| tile.id.as_str())
            .collect();
        assert_eq!(
            folded_tiles,
            vec![original_folded_id.as_str(), moved_id.as_str()]
        );
    }

    #[test]
    fn applying_drag_target_is_stable_and_detects_noops() {
        let mut board = board_with(&[TileSize::Small; 4]);
        board.groups.push(TileGroup {
            id: "work".to_owned(),
            title: "Work".to_owned(),
            collapsed: false,
        });
        board.tiles[2].group = "work".to_owned();
        board.tiles[3].group = "work".to_owned();
        let original_ids: Vec<String> = board.tiles.iter().map(|tile| tile.id.clone()).collect();

        // These two destinations already match the source order.
        let before_next = DragTarget {
            group_id: "desktop".to_owned(),
            target_index: Some(1),
            after: false,
            merge_into_folder: false,
            grid_slot: None,
        };
        let before_previous = DragTarget {
            group_id: "work".to_owned(),
            target_index: Some(2),
            after: true,
            merge_into_folder: false,
            grid_slot: None,
        };
        let mut noop = board.clone();
        assert!(!apply_drag_target(&mut noop, 0, &before_next));
        assert!(!apply_drag_target(&mut noop, 3, &before_previous));
        assert_eq!(noop, board);

        let cross = DragTarget {
            group_id: "work".to_owned(),
            target_index: Some(2),
            after: true,
            merge_into_folder: false,
            grid_slot: None,
        };
        assert!(apply_drag_target(&mut board, 0, &cross));
        assert_eq!(board.tiles.len(), original_ids.len());
        let moved = board
            .tiles
            .iter()
            .find(|tile| tile.id == original_ids[0])
            .expect("moved tile kept its stable id");
        assert_eq!(moved.group, "work");
        assert_eq!(
            board
                .tiles
                .iter()
                .filter(|tile| tile.group == "work")
                .map(|tile| tile.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                original_ids[2].as_str(),
                original_ids[0].as_str(),
                original_ids[3].as_str()
            ]
        );
        let mut unique: Vec<&str> = board.tiles.iter().map(|tile| tile.id.as_str()).collect();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), original_ids.len());

        assert!(!apply_drag_target(
            &mut board,
            0,
            &DragTarget {
                group_id: "missing".to_owned(),
                target_index: None,
                after: true,
                merge_into_folder: false,
                grid_slot: None,
            }
        ));
        assert!(!apply_drag_target(
            &mut board,
            0,
            &DragTarget {
                group_id: "work".to_owned(),
                target_index: Some(0),
                after: false,
                merge_into_folder: false,
                grid_slot: None,
            }
        ));
    }

    #[test]
    fn drag_outside_groups_creates_an_empty_titled_group() {
        let mut board = board_with(&[TileSize::Small; 3]);
        let layout = pack_grouped(&board, 6, 624.0);
        let desktop = layout.groups[0].header_rect;
        let target = resolve_drag_target(
            &board,
            &layout,
            0,
            desktop.x + desktop.width + 12.0,
            desktop.y + desktop.height * 0.5,
            0.0,
        )
        .expect("outside-group target");
        assert!(target.is_new_group());
        assert_eq!(target.target_index, Some(1));

        let source_id = board.tiles[0].id.clone();
        assert!(apply_drag_target(&mut board, 0, &target));
        assert_eq!(board.tiles.len(), 3);
        assert_eq!(board.groups.len(), 2);
        let created = &board.groups[1];
        assert_eq!(created.id, "group-1");
        assert!(created.title.is_empty());
        let moved = board
            .tiles
            .iter()
            .find(|tile| tile.id == source_id)
            .expect("moved tile remains present");
        assert_eq!(moved.group, created.id);
    }

    #[test]
    fn moving_the_last_tile_deletes_ordinary_groups_but_keeps_desktop() {
        let mut board = board_with(&[TileSize::Small; 2]);
        board.groups.push(TileGroup {
            id: "work".to_owned(),
            title: "Work".to_owned(),
            collapsed: false,
        });
        board.tiles[1].group = "work".to_owned();
        let target = DragTarget {
            group_id: "desktop".to_owned(),
            target_index: Some(0),
            after: true,
            merge_into_folder: false,
            grid_slot: None,
        };
        assert!(apply_drag_target(&mut board, 1, &target));
        assert!(!board.groups.iter().any(|group| group.id == "work"));
        assert!(board.groups.iter().any(|group| group.id == "desktop"));

        let mut only_desktop = board_with(&[TileSize::Small; 1]);
        only_desktop.groups.push(TileGroup {
            id: "work".to_owned(),
            title: "Work".to_owned(),
            collapsed: false,
        });
        let move_to_work = DragTarget {
            group_id: "work".to_owned(),
            target_index: None,
            after: true,
            merge_into_folder: false,
            grid_slot: None,
        };
        assert!(apply_drag_target(&mut only_desktop, 0, &move_to_work));
        assert!(
            only_desktop
                .groups
                .iter()
                .any(|group| group.id == "desktop")
        );
    }

    #[test]
    fn unpinning_the_last_tile_deletes_ordinary_groups_but_keeps_desktop() {
        let mut board = board_with(&[TileSize::Small; 2]);
        board.groups.push(TileGroup {
            id: "work".to_owned(),
            title: "Work".to_owned(),
            collapsed: false,
        });
        board.tiles[1].group = "work".to_owned();

        let removed = unpin_tile(&mut board, 1).expect("work tile removed");
        assert_eq!(removed.group, "work");
        assert_eq!(board.tiles.len(), 1);
        assert!(!board.groups.iter().any(|group| group.id == "work"));
        assert!(board.groups.iter().any(|group| group.id == "desktop"));

        let only_tile = unpin_tile(&mut board, 0).expect("desktop tile removed");
        assert_eq!(only_tile.group, "desktop");
        assert!(board.tiles.is_empty());
        assert!(board.groups.iter().any(|group| group.id == "desktop"));
    }

    #[test]
    fn group_drag_reorders_columns_and_rejects_noops() {
        let mut board = board_with(&[TileSize::Small; 3]);
        board.groups.extend([
            TileGroup {
                id: "work".to_owned(),
                title: "Work".to_owned(),
                collapsed: false,
            },
            TileGroup {
                id: "play".to_owned(),
                title: "Play".to_owned(),
                collapsed: false,
            },
        ]);
        board.tiles[1].group = "work".to_owned();
        board.tiles[2].group = "play".to_owned();
        let layout = pack_grouped(&board, 6, 1000.0);
        let play_band = layout
            .groups
            .iter()
            .find(|group| group.group_id == "play")
            .expect("play group");
        let play = play_band.header_rect;
        let target = resolve_group_drag_target(
            &layout,
            "work",
            play.x + 20.0,
            play_band.content_bottom - 10.0,
            0.0,
        )
        .expect("group target");
        assert_eq!(target.group_id, "play");
        assert!(target.after);
        assert!(apply_group_drag_target(&mut board, "work", &target));
        let order: Vec<&str> = board.groups.iter().map(|group| group.id.as_str()).collect();
        assert_eq!(order, vec!["desktop", "play", "work"]);
        assert_eq!(board.tiles[1].group, "work");
        assert!(!apply_group_drag_target(
            &mut board,
            "work",
            &GroupDragTarget {
                group_id: "play".to_owned(),
                after: true,
            }
        ));
    }

    #[test]
    fn reorder_moves_tile_after_target_in_both_directions() {
        let mut tiles: Vec<Tile> = (0..4).map(|i| tile(i, TileSize::Small)).collect();
        let ids: Vec<String> = tiles.iter().map(|tile| tile.id.clone()).collect();
        assert!(reorder_tile(&mut tiles, 0, 2, true));
        assert_eq!(tiles[2].id, ids[0]);
        assert_eq!(tiles[3].id, ids[3]);
        assert!(reorder_tile(&mut tiles, 3, 1, false));
        assert_eq!(tiles[1].id, ids[3]);
        assert_eq!(tiles[2].id, ids[2]);
        assert!(!reorder_tile(&mut tiles, 1, 1, false));
        assert!(!reorder_tile(&mut tiles, 9, 0, false));
    }

    #[test]
    fn assignment_resize_and_unpin_never_touch_target_or_other_tiles() {
        let mut board = board_with(&[TileSize::Small, TileSize::Medium, TileSize::Large]);
        board.groups.push(TileGroup {
            id: "work".to_owned(),
            title: "Work".to_owned(),
            collapsed: false,
        });
        assert!(assign_tile_group(&mut board.tiles, 1, "work"));
        assert!(!assign_tile_group(&mut board.tiles, 1, "work"));
        assert_eq!(
            resize_tiles(&mut board.tiles, &[1, 1, 2], TileSize::Large),
            1
        );
        let removed = unpin_tile(&mut board, 0).expect("tile removed");
        assert_eq!(removed.target, r"C:\demo\file0.txt");
        assert_eq!(board.tiles.len(), 2);
    }

    #[test]
    fn palette_overrides_fall_back_to_automatic_accent() {
        assert_eq!(preset_or_accent(Some(2), [1, 2, 3]), TILE_COLOR_PRESETS[2]);
        assert_eq!(preset_or_accent(Some(99), [1, 2, 3]), [1, 2, 3]);
        assert_eq!(preset_or_accent(None, [1, 2, 3]), [1, 2, 3]);
    }

    #[test]
    fn resolve_drag_target_detects_center_merge_and_drawer_pushes_down_same_column() {
        let mut board = board_with(&[TileSize::Medium; 4]);
        let layout = pack_grouped(&board, 6, 400.0);
        let target_rect = layout.placements[0].rect;
        // Center of tile 0 should request folder merge when dragging tile 1.
        let center_target = resolve_drag_target(
            &board,
            &layout,
            1,
            target_rect.x + target_rect.width * 0.5,
            target_rect.y + target_rect.height * 0.5,
            0.0,
        )
        .expect("center target");
        assert!(center_target.merge_into_folder);
        assert!(apply_drag_target(&mut board, 1, &center_target));
        let folder_id = board.tiles[0].id.clone();
        assert_eq!(
            board.tiles[0].kind,
            crate::tile_board::TileSourceKind::TileFolder
        );

        // Add a second group in a separate waterfall column (wide canvas).
        board.groups.push(TileGroup {
            id: "col2".to_owned(),
            title: "Col2".to_owned(),
            collapsed: false,
        });
        let mut side = Tile::new(
            crate::tile_board::TileSourceKind::Application,
            r"C:\side.exe",
            TileSize::Medium,
            "col2",
        );
        side.group = "col2".to_owned();
        board.tiles.push(side);
        let side_idx = board.tiles.len() - 1;

        let mut base = pack_grouped(&board, 6, 1000.0);
        let before_side_y = base
            .placements
            .iter()
            .find(|p| p.tile_index == side_idx)
            .unwrap()
            .rect
            .y;
        apply_expanded_tile_folder(&mut base, &board, &folder_id, 1.0, 4.0);
        let drawer = base.expanded_folder.as_ref().expect("drawer band");
        assert!(drawer.drawer_rect.height > 60.0);
        // Side waterfall column must stay completely untouched!
        let after_side_y = base
            .placements
            .iter()
            .find(|p| p.tile_index == side_idx)
            .unwrap()
            .rect
            .y;
        assert_eq!(before_side_y, after_side_y);
    }

    #[test]
    fn free_grid_placement_preserves_holes_and_swaps_edges_without_reflow() {
        let mut board = board_with(&[TileSize::Small; 3]);
        let layout = pack_grouped(&board, 6, 400.0);
        let group_top = layout.groups[0].content_top;
        // Drag tile 0 far right and down to (col=4, row=3) leaving empty holes.
        let stride = GRID_UNIT_DIP + 4.0;
        let dest = resolve_free_drag_target(
            &board,
            &layout,
            0,
            4.0 * stride + 10.0,
            group_top + 3.0 * stride + 10.0,
            4.0 * stride,
            group_top + 3.0 * stride,
            0.0,
            4.0,
        )
        .expect("free slot target");
        assert_eq!(dest.grid_slot, Some((4, 3)));
        assert!(apply_drag_target_in_grid(&mut board, 0, &dest, 6, 4.0));
        assert_eq!(
            (board.tiles[0].grid_col, board.tiles[0].grid_row),
            (Some(4), Some(3))
        );
        // Siblings stay frozen at (1, 0) and (2, 0).
        assert_eq!(
            (board.tiles[1].grid_col, board.tiles[1].grid_row),
            (Some(1), Some(0))
        );
        assert_eq!(
            (board.tiles[2].grid_col, board.tiles[2].grid_row),
            (Some(2), Some(0))
        );

        let packed = pack_with_gap(&board.tiles, 6, 4.0);
        assert_eq!((packed[0].column, packed[0].row), (4, 3));
        assert_eq!((packed[1].column, packed[1].row), (1, 0));
        assert_eq!((packed[2].column, packed[2].row), (2, 0));

        // Drag tile 1 onto edge of tile 2 -> clean swap; tile 0 stays at (4, 3).
        let swap = DragTarget {
            group_id: "desktop".to_owned(),
            target_index: None,
            after: false,
            merge_into_folder: false,
            grid_slot: Some((2, 0)),
        };
        assert!(apply_drag_target_in_grid(&mut board, 1, &swap, 6, 4.0));
        assert_eq!(
            (board.tiles[1].grid_col, board.tiles[1].grid_row),
            (Some(2), Some(0))
        );
        assert_eq!(
            (board.tiles[2].grid_col, board.tiles[2].grid_row),
            (Some(1), Some(0))
        );
        assert_eq!(
            (board.tiles[0].grid_col, board.tiles[0].grid_row),
            (Some(4), Some(3))
        );

        // Compacting clears explicit coordinates and packs back to (0..3, 0).
        assert!(board.compact_all_positions());
        let compacted = pack_with_gap(&board.tiles, 6, 4.0);
        assert_eq!((compacted[0].column, compacted[0].row), (0, 0));
        assert_eq!((compacted[1].column, compacted[1].row), (1, 0));
        assert_eq!((compacted[2].column, compacted[2].row), (2, 0));
    }

    #[test]
    fn free_drag_target_keeps_center_folder_merge_and_persistence_roundtrips() {
        let board = board_with(&[TileSize::Medium; 2]);
        let layout = pack_grouped(&board, 6, 400.0);
        let r = layout.placements[0].rect;
        let center = resolve_free_drag_target(
            &board,
            &layout,
            1,
            r.x + r.width * 0.5,
            r.y + r.height * 0.5,
            r.x,
            r.y,
            0.0,
            4.0,
        )
        .expect("merge target");
        assert!(center.merge_into_folder);

        // JSON persistence round-trips grid_col/grid_row and accepts legacy JSON without them.
        let mut pinned = board;
        pinned.tiles[0].grid_col = Some(3);
        pinned.tiles[0].grid_row = Some(2);
        let json = serde_json::to_string(&pinned).expect("serialize");
        let parsed: TileBoard = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(
            (parsed.tiles[0].grid_col, parsed.tiles[0].grid_row),
            (Some(3), Some(2))
        );
        assert_eq!(
            (parsed.tiles[1].grid_col, parsed.tiles[1].grid_row),
            (None, None)
        );
        let legacy = r#"{"schema_version":2,"groups":[{"id":"desktop","title":"桌面","collapsed":false}],"tiles":[{"id":"t1","kind":"file","target":"C:\\a.txt","size":"medium","group":"desktop"}]}"#;
        let mut legacy_board: TileBoard = serde_json::from_str(legacy).expect("legacy json");
        assert!(!legacy_board.sanitize());
        assert_eq!(
            (
                legacy_board.tiles[0].grid_col,
                legacy_board.tiles[0].grid_row
            ),
            (None, None)
        );
    }

    #[test]
    fn shift_selection_follows_visual_order_and_marquee_updates_selection() {
        let mut board = TileBoard::default();
        // Deliberately push tiles in reverse/scrambled array order relative to grid positions.
        for (idx, (col, row)) in [(4, 0), (0, 2), (2, 0), (0, 0), (2, 2)]
            .into_iter()
            .enumerate()
        {
            let mut tile = Tile::new(
                TileSourceKind::File,
                format!("C:\\t\\item-{idx}.txt"),
                TileSize::Medium,
                DESKTOP_GROUP_ID,
            );
            tile.grid_col = Some(col);
            tile.grid_row = Some(row);
            board.tiles.push(tile);
        }
        let layout = pack_grouped(&board, 6, 800.0);
        let order = visual_tile_order(&layout);
        // Expected reading order: (0,0)->3, (2,0)->2, (4,0)->0, (0,2)->1, (2,2)->4.
        assert_eq!(order, vec![3, 2, 0, 1, 4]);

        let mut selection = TileSelection::default();
        selection.click_in_order(3, false, false, &order);
        selection.click_in_order(0, false, true, &order);
        assert_eq!(selection.selected_indices(), vec![0, 2, 3]);

        // Marquee additive preserves base selection.
        let base: HashSet<usize> = [3].into_iter().collect();
        selection.set_marquee_selection(&[1, 4], true, &base);
        assert_eq!(selection.selected_indices(), vec![1, 3, 4]);
    }

    #[test]
    fn group_drag_target_uses_full_body_midpoint_and_column_side() {
        let mut board = TileBoard {
            groups: vec![
                TileGroup {
                    id: DESKTOP_GROUP_ID.to_owned(),
                    title: "A".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "g2".to_owned(),
                    title: "B".to_owned(),
                    collapsed: false,
                },
            ],
            ..TileBoard::default()
        };
        for i in 0..6 {
            board.tiles.push(Tile::new(
                TileSourceKind::File,
                format!("C:\\a\\{i}.txt"),
                TileSize::Medium,
                DESKTOP_GROUP_ID,
            ));
            board.tiles.push(Tile::new(
                TileSourceKind::File,
                format!("C:\\b\\{i}.txt"),
                TileSize::Medium,
                "g2",
            ));
        }
        // Narrow canvas forces vertical stacking (1 column).
        let layout = pack_grouped(&board, 6, 340.0);
        let g2 = layout
            .groups
            .iter()
            .find(|g| g.group_id == "g2")
            .expect("g2");
        let upper_y = g2.header_rect.y + 40.0;
        let lower_y = g2.content_bottom - 20.0;
        let upper = resolve_group_drag_target(
            &layout,
            DESKTOP_GROUP_ID,
            g2.header_rect.x + 10.0,
            upper_y,
            0.0,
        )
        .expect("upper target");
        let lower = resolve_group_drag_target(
            &layout,
            DESKTOP_GROUP_ID,
            g2.header_rect.x + 10.0,
            lower_y,
            0.0,
        )
        .expect("lower target");
        assert!(!upper.after, "upper half of tall group must insert before");
        assert!(lower.after, "lower half of tall group must insert after");
    }

    #[test]
    fn group_drag_for_board_matches_actual_waterfall_landing_column() {
        let mut board = TileBoard {
            groups: vec![
                TileGroup {
                    id: "g1".to_owned(),
                    title: "G1".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "g2".to_owned(),
                    title: "G2".to_owned(),
                    collapsed: false,
                },
            ],
            ..TileBoard::default()
        };
        for i in 0..2 {
            board.tiles.push(Tile::new(
                TileSourceKind::File,
                format!("C:\\g1\\{i}.txt"),
                TileSize::Medium,
                "g1",
            ));
            board.tiles.push(Tile::new(
                TileSourceKind::File,
                format!("C:\\g2\\{i}.txt"),
                TileSize::Medium,
                "g2",
            ));
        }
        // Wide canvas puts g1 in column 0 and g2 in column 1 side by side.
        let layout = pack_grouped_with_metrics(&board, 6, 960.0, 4.0, 24.0);
        let g2 = layout
            .groups
            .iter()
            .find(|g| g.group_id == "g2")
            .expect("g2");
        let target = resolve_group_drag_target_for_board(
            &board,
            6,
            960.0,
            4.0,
            24.0,
            "g1",
            g2.header_rect.x + g2.header_rect.width * 0.5,
            g2.header_rect.y + 12.0,
            0.0,
            None,
        )
        .expect("dragging g1 onto g2 header in column 1 must move g1");
        let mut reordered = board.clone();
        assert!(apply_group_drag_target(&mut reordered, "g1", &target));
        let next_layout = pack_grouped_with_metrics(&reordered, 6, 960.0, 4.0, 24.0);
        let landed = next_layout
            .groups
            .iter()
            .find(|g| g.group_id == "g1")
            .expect("landed g1");
        assert!(
            (landed.header_rect.x - g2.header_rect.x).abs() < 1.0,
            "g1 should land in column 1, got x={} vs {}",
            landed.header_rect.x,
            g2.header_rect.x
        );
    }

    #[test]
    fn group_drag_for_board_hits_all_four_quadrants_of_2x2_waterfall() {
        let mut board = TileBoard {
            groups: ["g1", "g2", "g3", "g4"]
                .into_iter()
                .map(|id| TileGroup {
                    id: id.to_owned(),
                    title: id.to_owned(),
                    collapsed: false,
                })
                .collect(),
            ..TileBoard::default()
        };
        for gid in ["g1", "g2", "g3", "g4"] {
            for i in 0..4 {
                board.tiles.push(Tile::new(
                    TileSourceKind::File,
                    format!("C:\\{gid}\\{i}.txt"),
                    TileSize::Medium,
                    gid,
                ));
            }
        }
        let base = pack_grouped_with_metrics(&board, 6, 960.0, 4.0, 24.0);
        for slot in &base.groups {
            let cx = slot.header_rect.x + slot.header_rect.width * 0.5;
            let cy = (slot.header_rect.y + slot.content_bottom) * 0.5;
            let target = resolve_group_drag_target_for_board(
                &board, 6, 960.0, 4.0, 24.0, "g1", cx, cy, 0.0, None,
            );
            let mut candidate = board.clone();
            if let Some(t) = target.as_ref() {
                let _ = apply_group_drag_target(&mut candidate, "g1", t);
            }
            let landed_layout = pack_grouped_with_metrics(&candidate, 6, 960.0, 4.0, 24.0);
            let landed = landed_layout
                .groups
                .iter()
                .find(|g| g.group_id == "g1")
                .expect("g1");
            assert!(
                (landed.header_rect.x - slot.header_rect.x).abs() < 1.0
                    && (landed.header_rect.y - slot.header_rect.y).abs() < 1.0,
                "for slot {} expected ({}, {}), got ({}, {})",
                slot.group_id,
                slot.header_rect.x,
                slot.header_rect.y,
                landed.header_rect.x,
                landed.header_rect.y
            );
        }
    }

    #[test]
    fn merged_folder_children_swap_visual_positions_on_reorder() {
        let mut a = Tile::new(
            TileSourceKind::File,
            "C:\\a.txt",
            TileSize::Medium,
            DESKTOP_GROUP_ID,
        );
        a.grid_col = Some(2);
        a.grid_row = Some(1);
        let mut b = Tile::new(
            TileSourceKind::File,
            "C:\\b.txt",
            TileSize::Medium,
            DESKTOP_GROUP_ID,
        );
        b.grid_col = Some(0);
        b.grid_row = Some(0);
        let mut board = TileBoard {
            tiles: vec![a, b],
            ..TileBoard::default()
        };
        let folder_id = board
            .merge_tiles_into_folder(1, 0)
            .expect("merge into folder");
        let mut layout_before = pack_grouped(&board, 6, 600.0);
        apply_expanded_tile_folder(&mut layout_before, &board, &folder_id, 1.0, 4.0);
        let drawer_before = layout_before.expanded_folder.expect("drawer before");
        let x0_before = drawer_before.child_placements[0].rect.x;
        let x1_before = drawer_before.child_placements[1].rect.x;
        assert!(
            x0_before < x1_before,
            "first child should sit left of second"
        );

        assert!(board.reorder_folder_child(&folder_id, 0, 1));
        let mut layout_after = pack_grouped(&board, 6, 600.0);
        apply_expanded_tile_folder(&mut layout_after, &board, &folder_id, 1.0, 4.0);
        let folder = board
            .tiles
            .iter()
            .find(|t| t.id == folder_id)
            .expect("folder");
        assert!(folder.folder_children[0].target.ends_with("b.txt"));
        assert!(folder.folder_children[0].grid_col.is_none());
        let drawer_after = layout_after.expanded_folder.expect("drawer after");
        assert!(
            drawer_after.child_placements[0].rect.x < drawer_after.child_placements[1].rect.x,
            "reordered child 0 (b.txt) must occupy the left slot"
        );
    }

    #[test]
    fn drag_without_avoidance_blocks_occupied_slot_and_allows_empty_slot() {
        let mut a = Tile::new(
            TileSourceKind::File,
            "C:\\a.txt",
            TileSize::Medium,
            DESKTOP_GROUP_ID,
        );
        a.grid_col = Some(0);
        a.grid_row = Some(0);
        let mut b = Tile::new(
            TileSourceKind::File,
            "C:\\b.txt",
            TileSize::Medium,
            DESKTOP_GROUP_ID,
        );
        b.grid_col = Some(2);
        b.grid_row = Some(0);
        let board = TileBoard {
            groups: vec![TileGroup {
                id: DESKTOP_GROUP_ID.to_owned(),
                title: "桌面".to_owned(),
                collapsed: false,
            }],
            tiles: vec![a, b],
            ..TileBoard::default()
        };

        let occupied = DragTarget {
            group_id: DESKTOP_GROUP_ID.to_owned(),
            target_index: None,
            after: false,
            merge_into_folder: false,
            grid_slot: Some((2, 0)),
        };
        let mut blocked_board = board.clone();
        assert!(!apply_drag_target_in_grid_with_avoidance(
            &mut blocked_board,
            0,
            &occupied,
            6,
            4.0,
            false
        ));
        assert_eq!(blocked_board.tiles[0].grid_col, Some(0));
        assert_eq!(blocked_board.tiles[1].grid_col, Some(2));

        let empty = DragTarget {
            group_id: DESKTOP_GROUP_ID.to_owned(),
            target_index: None,
            after: false,
            merge_into_folder: false,
            grid_slot: Some((4, 0)),
        };
        let mut free_board = board.clone();
        assert!(apply_drag_target_in_grid_with_avoidance(
            &mut free_board,
            0,
            &empty,
            6,
            4.0,
            false
        ));
        assert_eq!(free_board.tiles[0].grid_col, Some(4));
        assert_eq!(free_board.tiles[1].grid_col, Some(2));

        let mut avoid_board = board;
        assert!(apply_drag_target_in_grid_with_avoidance(
            &mut avoid_board,
            0,
            &occupied,
            6,
            4.0,
            true
        ));
        assert_eq!(avoid_board.tiles[0].grid_col, Some(2));
        assert_eq!(avoid_board.tiles[1].grid_col, Some(0));
    }

    #[test]
    fn free_drag_between_columns_never_creates_spurious_new_group() {
        let mut board = TileBoard {
            schema_version: 2,
            groups: vec![
                TileGroup {
                    id: DESKTOP_GROUP_ID.to_owned(),
                    title: "Col0".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "col1".to_owned(),
                    title: "Col1".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "col2".to_owned(),
                    title: "Col2".to_owned(),
                    collapsed: false,
                },
            ],
            tiles: vec![],
        };
        let make = |id: &str, group: &str, col: u16, row: u16| Tile {
            id: id.to_owned(),
            kind: TileSourceKind::File,
            target: format!(r"C:\{id}.txt"),
            size: TileSize::Medium,
            group: group.to_owned(),
            grid_col: Some(col),
            grid_row: Some(row),
            ..Tile::default()
        };
        // Col 0 is shorter (1 row), Col 1 and Col 2 are taller (3 rows).
        board.tiles.push(make("c0a", DESKTOP_GROUP_ID, 0, 0));
        board.tiles.push(make("c1a", "col1", 0, 0));
        board.tiles.push(make("c1b", "col1", 0, 4));
        board.tiles.push(make("c2a", "col2", 0, 0));
        board.tiles.push(make("c2b", "col2", 0, 4));
        let source_idx = 3; // c2a in col2 (count > 1)

        // Fit 3 columns with group_units = 6 and tile_gap = 4.0, group_gap = 28.0.
        let group_w = grid_width_dip_with_gap(6, 4.0);
        let canvas_w = group_w * 3.0 + 28.0 * 2.0 + 20.0;
        let layout = pack_grouped_with_metrics(&board, 6, canvas_w, 4.0, 28.0);
        assert_eq!(layout.group_columns, 3);
        let col0 = &layout.groups[0];
        let col1 = &layout.groups[1];
        let col2 = &layout.groups[2];

        // 1. Horizontal gap between Col 1 and Col 2 must snap to a nearby column, never create a group.
        let gap_x = (col1.header_rect.x + col1.header_rect.width + col2.header_rect.x) * 0.5;
        let gap_target = resolve_free_drag_target(
            &board,
            &layout,
            source_idx,
            gap_x,
            col2.content_top + 40.0,
            gap_x,
            col2.content_top + 40.0,
            0.0,
            4.0,
        )
        .expect("gap target");
        assert!(!gap_target.is_new_group());
        assert!(gap_target.grid_slot.is_some());
        assert!(gap_target.group_id == "col1" || gap_target.group_id == "col2");

        // 2. Dragging below Col 2 (taller column) must NOT jump a new-group bar to Col 0.
        let below_c2 = resolve_free_drag_target(
            &board,
            &layout,
            source_idx,
            col2.header_rect.x + 60.0,
            col2.content_bottom + 260.0,
            col2.header_rect.x + 60.0,
            col2.content_bottom + 260.0,
            0.0,
            4.0,
        )
        .expect("below col2 target");
        assert!(!below_c2.is_new_group());
        assert_eq!(below_c2.group_id, "col2");

        // 3. Dragging far below Col 0 (the shortest column) intentionally creates a new group there.
        let below_c0 = resolve_free_drag_target(
            &board,
            &layout,
            source_idx,
            col0.header_rect.x + 60.0,
            col0.content_bottom + 260.0,
            col0.header_rect.x + 60.0,
            col0.content_bottom + 260.0,
            0.0,
            4.0,
        )
        .expect("below col0 target");
        assert!(below_c0.is_new_group());
        assert_eq!(below_c0.target_index, Some(3));

        // 4. Single-group board on wide canvas: dragging > 64 DIP right of Col 0 creates a new column group.
        let single_board = board_with(&[TileSize::Small; 3]);
        let wide_layout = pack_grouped_with_metrics(&single_board, 6, canvas_w, 4.0, 28.0);
        assert!(wide_layout.group_columns >= 2);
        let c0 = &wide_layout.groups[0];
        let right_edge_near = resolve_free_drag_target(
            &single_board,
            &wide_layout,
            0,
            c0.header_rect.x + c0.header_rect.width + 20.0,
            c0.content_top + 20.0,
            c0.header_rect.x + c0.header_rect.width + 20.0,
            c0.content_top + 20.0,
            0.0,
            4.0,
        )
        .expect("near right edge");
        assert!(!right_edge_near.is_new_group());
        let right_edge_far = resolve_free_drag_target(
            &single_board,
            &wide_layout,
            0,
            c0.header_rect.x + c0.header_rect.width + 90.0,
            c0.content_top + 20.0,
            c0.header_rect.x + c0.header_rect.width + 90.0,
            c0.content_top + 20.0,
            0.0,
            4.0,
        )
        .expect("far right edge");
        assert!(right_edge_far.is_new_group());
    }

    #[test]
    fn vertical_drag_between_stacked_groups_never_expands_upper_or_moves_other_groups() {
        let mut board = TileBoard {
            schema_version: 2,
            groups: vec![
                TileGroup {
                    id: "upper".to_owned(),
                    title: "Upper".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "col1".to_owned(),
                    title: "Col1".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "lower".to_owned(),
                    title: "Lower".to_owned(),
                    collapsed: false,
                },
            ],
            tiles: vec![],
        };
        let make = |id: &str, group: &str, col: u16, row: u16| Tile {
            id: id.to_owned(),
            kind: TileSourceKind::File,
            target: format!(r"C:\{id}.txt"),
            size: TileSize::Small,
            group: group.to_owned(),
            grid_col: Some(col),
            grid_row: Some(row),
            ..Tile::default()
        };
        // Upper (1 row) in Col 0, Col1 (3 rows) in Col 1 -> Lower stacks under Upper in Col 0.
        board.tiles.push(make("u0", "upper", 0, 0));
        board.tiles.push(make("u1", "upper", 1, 0));
        board.tiles.push(make("c0", "col1", 0, 0));
        board.tiles.push(make("c1", "col1", 0, 3));
        board.tiles.push(make("l0", "lower", 0, 0));

        let group_w = grid_width_dip_with_gap(6, 4.0);
        let canvas_w = group_w * 2.0 + 28.0 + 20.0;
        let base = pack_grouped_with_metrics(&board, 6, canvas_w, 4.0, 28.0);
        let upper = base.groups.iter().find(|g| g.group_id == "upper").unwrap();
        let lower = base.groups.iter().find(|g| g.group_id == "lower").unwrap();
        assert!((upper.header_rect.x - lower.header_rect.x).abs() < 1.0);
        assert!(upper.content_bottom < lower.header_rect.y);

        // 1. Inside upper: snap_row is strictly clamped to 0 (cannot push lower down).
        let in_upper = resolve_free_drag_target(
            &board,
            &base,
            0,
            upper.header_rect.x + 12.0,
            upper.content_bottom - 2.0,
            upper.header_rect.x + 12.0,
            upper.content_bottom + 80.0,
            0.0,
            4.0,
        )
        .expect("in upper target");
        assert_eq!(in_upper.group_id, "upper");
        assert_eq!(in_upper.grid_slot, Some((0, 0)));

        // 2. Just below upper.content_bottom switches cleanly to lower (no new group).
        let to_lower = resolve_free_drag_target(
            &board,
            &base,
            0,
            lower.header_rect.x + 12.0,
            upper.content_bottom + GROUP_BOTTOM_GAP_DIP * 0.5,
            lower.header_rect.x + 12.0,
            lower.content_top,
            0.0,
            4.0,
        )
        .expect("to lower target");
        assert!(!to_lower.is_new_group());
        assert_eq!(to_lower.group_id, "lower");

        // 3. Preserved-band layout keeps EVERY existing group header frozen during drag preview.
        let mut preview = board.clone();
        assert!(apply_drag_target_in_grid_with_avoidance(
            &mut preview,
            0,
            &to_lower,
            6,
            4.0,
            true
        ));
        let frozen = pack_grouped_preserving_bands(&preview, &base, 4.0);
        for orig in &base.groups {
            let after = frozen
                .groups
                .iter()
                .find(|g| g.group_id == orig.group_id)
                .unwrap();
            assert_eq!(after.header_rect.x, orig.header_rect.x);
            assert_eq!(after.header_rect.y, orig.header_rect.y);
        }
    }
}
