use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::settings::RgbColor;
pub use crate::tile_style::{
    COLOR_PRESET_COUNT, CUSTOM_TILE_MAX_COLS, CUSTOM_TILE_MAX_ROWS, DEFAULT_GROUP_GAP_DIP,
    DEFAULT_TILE_GAP_DIP, GRID_GAP_DIP, GRID_STRIDE_DIP, GRID_UNIT_DIP, GROUP_COLUMN_GAP_DIP,
    GROUP_UNIT_OPTIONS, GROUP_UNITS_MAX, GROUP_UNITS_MIN, LARGE_TILE_DIP, MEDIUM_TILE_DIP,
    SMALL_TILE_DIP, WIDE_TILE_HEIGHT_DIP, WIDE_TILE_WIDTH_DIP,
};
use crate::tiles::natural_name_cmp;

pub const CURRENT_BOARD_SCHEMA_VERSION: u32 = 2;
pub const MAX_GRID_ROW: u16 = 256;
pub const TILE_ICON_SCALE_PCT_MIN: u16 = 40;
pub const TILE_ICON_SCALE_PCT_MAX: u16 = 220;
pub const TILE_ICON_OFFSET_PCT_LIMIT: i8 = 50;

const fn is_zero_i8(value: &i8) -> bool {
    *value == 0
}
pub const DESKTOP_GROUP_ID: &str = "desktop";
/// Legacy names retained for callers that still describe tile columns.
pub const GRID_MIN_COLUMNS: u16 = 6;
pub const GRID_MAX_COLUMNS: u16 = 8;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Stable top-level source category stored in `tiles.json`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum TileSourceKind {
    #[serde(rename = "app")]
    Application,
    File,
    Folder,
    #[serde(rename = "tile_folder")]
    TileFolder,
}

impl TileSourceKind {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Application => "应用",
            Self::File => "文件",
            Self::Folder => "文件夹",
            Self::TileFolder => "磁贴文件夹",
        }
    }
}

/// Win10-style tile footprint measured in fundamental 48 DIP grid units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TileSize {
    Small,
    Medium,
    Wide,
    Large,
    Custom { cols: u8, rows: u8 },
}

impl TileSize {
    /// Construct a custom tile size clamped to `1..=12` × `1..=6` and
    /// normalized to standard variants when matching 1×1, 2×2, 4×2, or 4×4.
    #[must_use]
    pub const fn custom(cols: u8, rows: u8) -> Self {
        let cols = if cols < 1 {
            1
        } else if cols > CUSTOM_TILE_MAX_COLS {
            CUSTOM_TILE_MAX_COLS
        } else {
            cols
        };
        let rows = if rows < 1 {
            1
        } else if rows > CUSTOM_TILE_MAX_ROWS {
            CUSTOM_TILE_MAX_ROWS
        } else {
            rows
        };
        match (cols, rows) {
            (1, 1) => Self::Small,
            (2, 2) => Self::Medium,
            (4, 2) => Self::Wide,
            (4, 4) => Self::Large,
            _ => Self::Custom { cols, rows },
        }
    }

    #[must_use]
    pub const fn normalized(self) -> Self {
        match self {
            Self::Custom { cols, rows } => Self::custom(cols, rows),
            other => other,
        }
    }

    /// Column and row spans in grid units.
    #[must_use]
    pub const fn footprint(self) -> (u16, u16) {
        match self {
            Self::Small => (1, 1),
            Self::Medium => (2, 2),
            Self::Wide => (4, 2),
            Self::Large => (4, 4),
            Self::Custom { cols, rows } => {
                let c = if cols < 1 {
                    1
                } else if cols > CUSTOM_TILE_MAX_COLS {
                    CUSTOM_TILE_MAX_COLS
                } else {
                    cols
                };
                let r = if rows < 1 {
                    1
                } else if rows > CUSTOM_TILE_MAX_ROWS {
                    CUSTOM_TILE_MAX_ROWS
                } else {
                    rows
                };
                (c as u16, r as u16)
            }
        }
    }

    #[must_use]
    pub const fn column_units(self) -> u16 {
        self.footprint().0
    }

    #[must_use]
    pub const fn row_units(self) -> u16 {
        self.footprint().1
    }

    /// Largest footprint dimension. Prefer `width_dip`/`height_dip` for drawing.
    #[must_use]
    pub const fn cells(self) -> u16 {
        let (columns, rows) = self.footprint();
        if columns > rows { columns } else { rows }
    }

    #[must_use]
    pub const fn width_dip(self) -> f32 {
        self.width_dip_with_gap(GRID_GAP_DIP)
    }

    #[must_use]
    pub const fn height_dip(self) -> f32 {
        self.height_dip_with_gap(GRID_GAP_DIP)
    }

    #[must_use]
    pub const fn width_dip_with_gap(self, tile_gap_dip: f32) -> f32 {
        let n = self.footprint().0 as f32;
        n * GRID_UNIT_DIP + (n - 1.0) * tile_gap_dip
    }

    #[must_use]
    pub const fn height_dip_with_gap(self, tile_gap_dip: f32) -> f32 {
        let n = self.footprint().1 as f32;
        n * GRID_UNIT_DIP + (n - 1.0) * tile_gap_dip
    }

    /// Width for square compatibility; wide tiles also expose `height_dip`.
    #[must_use]
    pub const fn side_dip(self) -> f32 {
        self.width_dip()
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "小",
            Self::Medium => "中",
            Self::Wide => "宽",
            Self::Large => "大",
            Self::Custom { .. } => "自定义",
        }
    }

    #[must_use]
    pub fn display_label(self) -> String {
        match self {
            Self::Small => "小".to_owned(),
            Self::Medium => "中".to_owned(),
            Self::Wide => "宽".to_owned(),
            Self::Large => "大".to_owned(),
            Self::Custom { cols, rows } => format!("{cols}×{rows}"),
        }
    }

    /// Parse `"small"`, `"medium"`, `"wide"`, `"large"`, or `"WxH"` (e.g. `"3x2"`).
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim().to_ascii_lowercase();
        match trimmed.as_str() {
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "wide" => Some(Self::Wide),
            "large" => Some(Self::Large),
            other => {
                let (w, h) = other.split_once('x').or_else(|| other.split_once('×'))?;
                let cols = w.trim().parse::<u8>().ok()?;
                let rows = h.trim().parse::<u8>().ok()?;
                if cols == 0 || rows == 0 {
                    return None;
                }
                Some(Self::custom(cols, rows))
            }
        }
    }
}

impl Serialize for TileSize {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self.normalized() {
            Self::Small => serializer.serialize_str("small"),
            Self::Medium => serializer.serialize_str("medium"),
            Self::Wide => serializer.serialize_str("wide"),
            Self::Large => serializer.serialize_str("large"),
            Self::Custom { cols, rows } => serializer.serialize_str(&format!("{cols}x{rows}")),
        }
    }
}

impl<'de> Deserialize<'de> for TileSize {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Text(String),
            Dims { cols: u8, rows: u8 },
            Wrapped { custom: DimsInner },
        }
        #[derive(Deserialize)]
        struct DimsInner {
            cols: u8,
            rows: u8,
        }
        match Repr::deserialize(deserializer)? {
            Repr::Text(text) => Self::parse(&text)
                .ok_or_else(|| serde::de::Error::custom(format!("无效磁贴尺寸：{text}"))),
            Repr::Dims { cols, rows } => Ok(Self::custom(cols, rows)),
            Repr::Wrapped { custom } => Ok(Self::custom(custom.cols, custom.rows)),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Tile {
    pub id: String,
    pub kind: TileSourceKind,
    pub target: String,
    pub title_override: Option<String>,
    pub size: TileSize,
    pub group: String,
    pub color_override: Option<u8>,
    pub custom_color: Option<RgbColor>,
    pub custom_icon_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_scale_pct: Option<u16>,
    #[serde(default, skip_serializing_if = "is_zero_i8")]
    pub icon_offset_x_pct: i8,
    #[serde(default, skip_serializing_if = "is_zero_i8")]
    pub icon_offset_y_pct: i8,
    pub live_enabled: bool,
    pub last_opened_unix_ms: Option<u64>,
    pub start_pin_id: Option<String>,
    pub start_pin_missing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_col: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid_row: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folder_children: Vec<Tile>,
}

impl Default for Tile {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: TileSourceKind::File,
            target: String::new(),
            title_override: None,
            size: TileSize::Medium,
            group: DESKTOP_GROUP_ID.to_owned(),
            color_override: None,
            custom_color: None,
            custom_icon_path: None,
            icon_scale_pct: None,
            icon_offset_x_pct: 0,
            icon_offset_y_pct: 0,
            live_enabled: true,
            last_opened_unix_ms: None,
            start_pin_id: None,
            start_pin_missing: false,
            grid_col: None,
            grid_row: None,
            folder_children: Vec::new(),
        }
    }
}

impl Tile {
    #[must_use]
    pub fn icon_scale_factor(&self) -> f32 {
        self.icon_scale_pct.map_or(1.0, |pct| {
            f32::from(pct.clamp(TILE_ICON_SCALE_PCT_MIN, TILE_ICON_SCALE_PCT_MAX)) / 100.0
        })
    }

    #[must_use]
    pub fn icon_offset_frac(&self) -> (f32, f32) {
        (
            f32::from(
                self.icon_offset_x_pct
                    .clamp(-TILE_ICON_OFFSET_PCT_LIMIT, TILE_ICON_OFFSET_PCT_LIMIT),
            ) / 100.0,
            f32::from(
                self.icon_offset_y_pct
                    .clamp(-TILE_ICON_OFFSET_PCT_LIMIT, TILE_ICON_OFFSET_PCT_LIMIT),
            ) / 100.0,
        )
    }

    #[must_use]
    pub fn has_custom_appearance(&self) -> bool {
        self.color_override.is_some()
            || self.custom_color.is_some()
            || self.custom_icon_path.is_some()
            || self.title_override.is_some()
            || self.icon_scale_pct.is_some_and(|pct| pct != 100)
            || self.icon_offset_x_pct != 0
            || self.icon_offset_y_pct != 0
    }

    #[must_use]
    pub fn new(
        kind: TileSourceKind,
        target: impl Into<String>,
        size: TileSize,
        group: impl Into<String>,
    ) -> Self {
        let target = target.into();
        Self {
            id: stable_tile_id(&target),
            kind,
            target,
            title_override: None,
            size: size.normalized(),
            group: group.into(),
            color_override: None,
            custom_color: None,
            custom_icon_path: None,
            icon_scale_pct: None,
            icon_offset_x_pct: 0,
            icon_offset_y_pct: 0,
            live_enabled: true,
            last_opened_unix_ms: None,
            start_pin_id: None,
            start_pin_missing: false,
            grid_col: None,
            grid_row: None,
            folder_children: Vec::new(),
        }
    }

    /// User-facing fallback title used until shell metadata or an override exists.
    #[must_use]
    pub fn display_title(&self) -> String {
        let title = self.base_display_title();
        if self.start_pin_missing {
            format!("{title}（已取消固定）")
        } else {
            title
        }
    }

    fn base_display_title(&self) -> String {
        if let Some(title) = self
            .title_override
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
        {
            return title.to_owned();
        }
        if self.kind == TileSourceKind::TileFolder {
            return "磁贴文件夹".to_owned();
        }

        if let Some(rest) = strip_prefix_ignore_ascii_case(&self.target, "shell:appsfolder\\") {
            let label = rest.rsplit('\\').next().unwrap_or(rest).trim();
            if !label.is_empty() {
                return label.to_owned();
            }
        }

        let path = Path::new(self.target.trim());
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(self.target.trim());
        if self.kind == TileSourceKind::Application {
            path.file_stem()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(file_name)
                .to_owned()
        } else {
            file_name.to_owned()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TileGroup {
    pub id: String,
    pub title: String,
    pub collapsed: bool,
}

impl Default for TileGroup {
    fn default() -> Self {
        Self {
            id: DESKTOP_GROUP_ID.to_owned(),
            title: "桌面".to_owned(),
            collapsed: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TileBoard {
    pub schema_version: u32,
    pub groups: Vec<TileGroup>,
    pub tiles: Vec<Tile>,
}

impl Default for TileBoard {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_BOARD_SCHEMA_VERSION,
            groups: vec![TileGroup::default()],
            tiles: Vec::new(),
        }
    }
}

impl TileBoard {
    /// Repair IDs, group references, titles, and overrides in place.
    pub fn sanitize(&mut self) -> bool {
        let before = self.clone();
        self.schema_version = CURRENT_BOARD_SCHEMA_VERSION;

        let mut group_ids = HashSet::new();
        let mut clean_groups = Vec::with_capacity(self.groups.len());
        for (index, mut group) in self.groups.drain(..).enumerate() {
            group.id = group.id.trim().replace('\0', "");
            if group.id.is_empty() || !group_ids.insert(group.id.clone()) {
                let base = if group.id.is_empty() {
                    format!("group-{}", index + 1)
                } else {
                    format!("{}-{}", group.id, index + 1)
                };
                let mut candidate = base.clone();
                let mut suffix = 2usize;
                while !group_ids.insert(candidate.clone()) {
                    candidate = format!("{base}-{suffix}");
                    suffix += 1;
                }
                group.id = candidate;
            }
            group.title = group.title.replace('\0', "");
            group.title = group.title.trim().to_owned();
            clean_groups.push(group);
        }
        self.groups = clean_groups;

        if !self.groups.iter().any(|group| group.id == DESKTOP_GROUP_ID) {
            self.groups.insert(0, TileGroup::default());
        }
        let valid_groups: HashSet<String> =
            self.groups.iter().map(|group| group.id.clone()).collect();

        let mut tile_ids = HashSet::new();
        let mut targets = HashSet::new();
        let mut clean_tiles = Vec::with_capacity(self.tiles.len());
        for (index, mut tile) in self.tiles.drain(..).enumerate() {
            tile.target = tile.target.trim().trim_end_matches('\0').to_owned();
            if tile.target.is_empty() {
                continue;
            }
            let normalized = normalize_target_key(&tile.target);
            if normalized.is_empty() || !targets.insert(normalized) {
                continue;
            }

            tile.id = tile.id.trim().replace('\0', "");
            if tile.id.is_empty() {
                tile.id = stable_tile_id(&tile.target);
            }
            if !tile_ids.insert(tile.id.clone()) {
                let base = format!("{}-{}", tile.id, index + 1);
                let mut candidate = base.clone();
                let mut suffix = 2usize;
                while !tile_ids.insert(candidate.clone()) {
                    candidate = format!("{base}-{suffix}");
                    suffix += 1;
                }
                tile.id = candidate;
            }

            tile.title_override = tile
                .title_override
                .take()
                .map(|title| title.replace('\0', ""))
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty());

            tile.start_pin_id = tile
                .start_pin_id
                .take()
                .map(|id| id.replace('\0', ""))
                .map(|id| id.trim().to_owned())
                .filter(|id| !id.is_empty());
            if tile
                .color_override
                .is_some_and(|value| value >= COLOR_PRESET_COUNT)
            {
                tile.color_override = None;
            }
            tile.size = tile.size.normalized();
            match (tile.grid_col, tile.grid_row) {
                (Some(col), Some(row)) => {
                    tile.grid_col = Some(col.min(GROUP_UNITS_MAX.saturating_sub(1)));
                    tile.grid_row = Some(row.min(MAX_GRID_ROW));
                }
                _ => {
                    tile.grid_col = None;
                    tile.grid_row = None;
                }
            }
            tile.custom_icon_path = tile
                .custom_icon_path
                .take()
                .map(|path| path.replace('\0', ""))
                .map(|path| path.trim().to_owned())
                .filter(|path| !path.is_empty());
            tile.icon_scale_pct = tile
                .icon_scale_pct
                .map(|pct| pct.clamp(TILE_ICON_SCALE_PCT_MIN, TILE_ICON_SCALE_PCT_MAX))
                .filter(|&pct| pct != 100);
            tile.icon_offset_x_pct = tile
                .icon_offset_x_pct
                .clamp(-TILE_ICON_OFFSET_PCT_LIMIT, TILE_ICON_OFFSET_PCT_LIMIT);
            tile.icon_offset_y_pct = tile
                .icon_offset_y_pct
                .clamp(-TILE_ICON_OFFSET_PCT_LIMIT, TILE_ICON_OFFSET_PCT_LIMIT);
            if tile.kind == TileSourceKind::TileFolder {
                let mut child_targets = HashSet::new();
                tile.folder_children.retain_mut(|child| {
                    if child.kind == TileSourceKind::TileFolder {
                        return false;
                    }
                    child.target = child.target.trim().trim_end_matches('\0').to_owned();
                    let key = normalize_target_key(&child.target);
                    if key.is_empty() || !child_targets.insert(key) {
                        return false;
                    }
                    if child.id.trim().is_empty() {
                        child.id = stable_tile_id(&child.target);
                    }
                    child.size = child.size.normalized();
                    child.grid_col = None;
                    child.grid_row = None;
                    child.folder_children.clear();
                    true
                });
            } else {
                tile.folder_children.clear();
            }
            tile.group = tile.group.trim().replace('\0', "");
            if tile.group.is_empty() || !valid_groups.contains(&tile.group) {
                tile.group = DESKTOP_GROUP_ID.to_owned();
            }
            clean_tiles.push(tile);
        }
        self.tiles = clean_tiles;

        *self != before
    }

    /// Record the most recent time this root tile was opened on this device.
    pub fn mark_opened(&mut self, index: usize, unix_ms: u64) -> bool {
        let Some(tile) = self.tiles.get_mut(index) else {
            return false;
        };
        if tile.last_opened_unix_ms == Some(unix_ms) {
            return false;
        }
        tile.last_opened_unix_ms = Some(unix_ms);
        true
    }

    /// Toggle a persisted group between expanded and collapsed without
    /// changing any tile membership or order.
    pub fn toggle_group_collapsed(&mut self, group_id: &str) -> bool {
        let Some(group) = self.groups.iter_mut().find(|group| group.id == group_id) else {
            return false;
        };
        group.collapsed = !group.collapsed;
        true
    }

    /// Rename a persisted group while keeping its stable ID. Empty titles are
    /// valid persisted values; the renderer shows a hover-only placeholder.
    pub fn rename_group(&mut self, group_id: &str, title: &str) -> bool {
        let cleaned = title.replace('\0', "");
        let clean = cleaned.trim();
        let Some(group) = self.groups.iter_mut().find(|group| group.id == group_id) else {
            return false;
        };
        if group.title == clean {
            return false;
        }
        group.title = clean.to_owned();
        true
    }

    /// Merge `source_index` into `target_index` to create or append to a Win10
    /// tile folder. Returns the folder tile's ID on success.
    pub fn merge_tiles_into_folder(
        &mut self,
        source_index: usize,
        target_index: usize,
    ) -> Option<String> {
        if source_index == target_index
            || source_index >= self.tiles.len()
            || target_index >= self.tiles.len()
        {
            return None;
        }
        if self.tiles[source_index].kind == TileSourceKind::TileFolder {
            return None;
        }
        if self.tiles[target_index].kind == TileSourceKind::TileFolder {
            let mut source = self.tiles.remove(source_index);
            source.grid_col = None;
            source.grid_row = None;
            let adj_target = if source_index < target_index {
                target_index - 1
            } else {
                target_index
            };
            let folder = &mut self.tiles[adj_target];
            let key = normalize_target_key(&source.target);
            if !folder
                .folder_children
                .iter()
                .any(|c| normalize_target_key(&c.target) == key)
            {
                folder.folder_children.push(source);
            }
            return Some(folder.id.clone());
        }
        let target_id = self.tiles[target_index].id.clone();
        let mut source = self.tiles.remove(source_index);
        source.grid_col = None;
        source.grid_row = None;
        let adj_target = self.tiles.iter().position(|t| t.id == target_id)?;
        let mut target = self.tiles[adj_target].clone();
        let folder_key = format!("bicktop:folder:{}", target.id);
        let mut folder = Tile::new(
            TileSourceKind::TileFolder,
            folder_key,
            TileSize::Medium,
            target.group.clone(),
        );
        let mut suffix = 1usize;
        while self.tiles.iter().any(|t| t.id == folder.id) {
            suffix += 1;
            folder.target = format!("bicktop:folder:{}-{suffix}", target.id);
            folder.id = stable_tile_id(&folder.target);
        }
        folder.grid_col = target.grid_col;
        folder.grid_row = target.grid_row;
        target.grid_col = None;
        target.grid_row = None;
        folder.folder_children = vec![target, source];
        let folder_id = folder.id.clone();
        self.tiles[adj_target] = folder;
        Some(folder_id)
    }

    /// Reorder a child tile within a tile folder.
    pub fn reorder_folder_child(
        &mut self,
        folder_id: &str,
        from_index: usize,
        to_index: usize,
    ) -> bool {
        let Some(folder_pos) = self.tiles.iter().position(|t| t.id == folder_id) else {
            return false;
        };
        if self.tiles[folder_pos].kind != TileSourceKind::TileFolder {
            return false;
        }
        let len = self.tiles[folder_pos].folder_children.len();
        if from_index >= len || to_index >= len || from_index == to_index {
            return false;
        }
        for c in &mut self.tiles[folder_pos].folder_children {
            c.grid_col = None;
            c.grid_row = None;
        }
        let child = self.tiles[folder_pos].folder_children.remove(from_index);
        self.tiles[folder_pos]
            .folder_children
            .insert(to_index, child);
        true
    }

    /// Move a child tile out of a tile folder back to root tiles, optionally
    /// placing it in a target group and grid cell. Automatically dissolves the
    /// folder when only 1 child remains.
    pub fn extract_child_from_folder_at(
        &mut self,
        folder_id: &str,
        child_index: usize,
        target_group_id: Option<&str>,
        grid_col: Option<u16>,
        grid_row: Option<u16>,
    ) -> Option<String> {
        let folder_pos = self.tiles.iter().position(|t| t.id == folder_id)?;
        if self.tiles[folder_pos].kind != TileSourceKind::TileFolder
            || child_index >= self.tiles[folder_pos].folder_children.len()
        {
            return None;
        }
        let folder_group = self.tiles[folder_pos].group.clone();
        let folder_pos_coords = (
            self.tiles[folder_pos].grid_col,
            self.tiles[folder_pos].grid_row,
        );
        let target_group = target_group_id
            .filter(|id| self.groups.iter().any(|g| g.id == *id))
            .map(str::to_owned)
            .unwrap_or_else(|| folder_group.clone());
        let mut child = self.tiles[folder_pos].folder_children.remove(child_index);
        let child_id = child.id.clone();
        child.group = target_group;
        child.grid_col = grid_col;
        child.grid_row = grid_row;
        let insert_at = (folder_pos + 1).min(self.tiles.len());
        self.tiles.insert(insert_at, child);
        let remaining = self.tiles[folder_pos].folder_children.len();
        if remaining == 1 {
            let mut last = self.tiles[folder_pos].folder_children.remove(0);
            last.group = folder_group;
            last.grid_col = folder_pos_coords.0;
            last.grid_row = folder_pos_coords.1;
            self.tiles[folder_pos] = last;
        } else if remaining == 0 {
            self.tiles.remove(folder_pos);
        }
        Some(child_id)
    }

    /// Move a child tile out of a tile folder back to root tiles.
    /// Automatically dissolves the folder when only 1 child remains.
    pub fn extract_child_from_folder(&mut self, folder_id: &str, child_index: usize) -> bool {
        self.extract_child_from_folder_at(folder_id, child_index, None, None, None)
            .is_some()
    }

    /// Dissolve a tile folder back into its child tiles in place.
    pub fn dissolve_tile_folder(&mut self, folder_id: &str) -> bool {
        let Some(folder_pos) = self.tiles.iter().position(|t| t.id == folder_id) else {
            return false;
        };
        if self.tiles[folder_pos].kind != TileSourceKind::TileFolder {
            return false;
        }
        let mut folder = self.tiles.remove(folder_pos);
        for (offset, mut child) in folder.folder_children.drain(..).enumerate() {
            child.group = folder.group.clone();
            if offset == 0 {
                child.grid_col = folder.grid_col;
                child.grid_row = folder.grid_row;
            } else {
                child.grid_col = None;
                child.grid_row = None;
            }
            self.tiles.insert(folder_pos + offset, child);
        }
        true
    }

    /// Pin any unpositioned tiles in `group_id` to their current packed grid
    /// cells so subsequent moves, resizes, or unpins never shift them.
    pub fn materialize_group_positions(&mut self, group_id: &str, columns: u16, tile_gap_dip: f32) {
        let indices: Vec<usize> = self
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(index, tile)| (tile.group == group_id).then_some(index))
            .collect();
        if indices.is_empty()
            || indices
                .iter()
                .all(|&i| self.tiles[i].grid_col.is_some() && self.tiles[i].grid_row.is_some())
        {
            return;
        }
        let local_tiles: Vec<Tile> = indices.iter().map(|&i| self.tiles[i].clone()).collect();
        for placement in pack_with_gap(&local_tiles, columns, tile_gap_dip) {
            if let Some(&global_index) = indices.get(placement.tile_index) {
                let tile = &mut self.tiles[global_index];
                if tile.grid_col.is_none() || tile.grid_row.is_none() {
                    tile.grid_col = Some(placement.column);
                    tile.grid_row = Some(placement.row);
                }
            }
        }
    }

    /// Clear explicit grid positions for tiles in `group_id` so they pack compactly.
    pub fn compact_group_positions(&mut self, group_id: &str) -> bool {
        let mut changed = false;
        for tile in &mut self.tiles {
            if tile.group == group_id && (tile.grid_col.is_some() || tile.grid_row.is_some()) {
                tile.grid_col = None;
                tile.grid_row = None;
                changed = true;
            }
        }
        changed
    }

    /// Clear explicit grid positions for all tiles so every group packs compactly.
    pub fn compact_all_positions(&mut self) -> bool {
        let mut changed = false;
        for tile in &mut self.tiles {
            if tile.grid_col.is_some() || tile.grid_row.is_some() {
                tile.grid_col = None;
                tile.grid_row = None;
                changed = true;
            }
        }
        changed
    }

    /// Create an empty Win10 tile folder in `group_id` and return its ID.
    pub fn create_empty_tile_folder(&mut self, group_id: &str) -> String {
        let mut idx = 1usize;
        let mut target = format!("bicktop:folder:new-{idx}");
        let mut id = stable_tile_id(&target);
        while self.tiles.iter().any(|t| t.id == id) {
            idx += 1;
            target = format!("bicktop:folder:new-{idx}");
            id = stable_tile_id(&target);
        }
        let folder = Tile::new(
            TileSourceKind::TileFolder,
            target,
            TileSize::Medium,
            group_id,
        );
        self.tiles.push(folder);
        id
    }
}

/// Normalize a target into a deterministic, case-insensitive merge/ID key.
#[must_use]
pub fn normalize_target_key(target: &str) -> String {
    let trimmed = target.trim().trim_end_matches('\0');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("shell:"))
    {
        return trimmed.replace('/', "\\").to_lowercase();
    }

    let replaced = trimmed.replace('/', "\\");
    let without_verbatim = if replaced
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\\?\UNC\"))
    {
        format!(r"\\{}", &replaced[8..])
    } else if let Some(rest) = replaced.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        replaced
    };

    let unc = without_verbatim.starts_with(r"\\");
    let had_trailing_separator = without_verbatim.ends_with('\\');
    let segments: Vec<&str> = without_verbatim
        .split('\\')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect();
    if segments.is_empty() {
        return String::new();
    }
    let mut normalized = if unc {
        format!(r"\\{}", segments.join("\\"))
    } else {
        segments.join("\\")
    };
    if had_trailing_separator
        && segments.len() == 1
        && segments[0].len() == 2
        && segments[0].as_bytes()[1] == b':'
    {
        normalized.push('\\');
    }
    normalized.to_lowercase()
}

/// FNV-1a 64-bit identifier derived from the normalized target.
#[must_use]
pub fn stable_tile_id(target: &str) -> String {
    let normalized = normalize_target_key(target);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in normalized.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("tile-{hash:016x}")
}

/// Sort tiles by folder first, then natural case-insensitive title and target.
pub fn sort_board_tiles(tiles: &mut [Tile]) {
    tiles.sort_by(|left, right| {
        let left_folder = left.kind == TileSourceKind::Folder;
        let right_folder = right.kind == TileSourceKind::Folder;
        right_folder
            .cmp(&left_folder)
            .then_with(|| natural_name_cmp(&left.display_title(), &right.display_title()))
            .then_with(|| natural_name_cmp(&left.target, &right.target))
    });
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopTileCandidate {
    pub target: String,
    pub kind: TileSourceKind,
    pub title_override: Option<String>,
}

impl DesktopTileCandidate {
    #[must_use]
    pub fn new(
        target: impl Into<String>,
        kind: TileSourceKind,
        title_override: Option<String>,
    ) -> Self {
        Self {
            target: target.into(),
            kind,
            title_override,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesktopMergeReport {
    pub discovered: usize,
    pub added: usize,
    pub retained: usize,
    pub duplicates_skipped: usize,
}

/// Merge discovered desktop entries by normalized target without deleting pins.
pub fn merge_desktop_tiles(
    board: &mut TileBoard,
    candidates: &[DesktopTileCandidate],
) -> DesktopMergeReport {
    let mut report = DesktopMergeReport {
        discovered: candidates.len(),
        ..DesktopMergeReport::default()
    };
    if !board
        .groups
        .iter()
        .any(|group| group.id == DESKTOP_GROUP_ID)
    {
        board.groups.insert(0, TileGroup::default());
    }
    let mut existing_by_target: HashMap<String, usize> = board
        .tiles
        .iter()
        .enumerate()
        .map(|(index, tile)| (normalize_target_key(&tile.target), index))
        .collect();
    let mut seen_candidates = HashSet::new();
    for candidate in candidates {
        let key = normalize_target_key(&candidate.target);
        if key.is_empty() || !seen_candidates.insert(key.clone()) {
            report.duplicates_skipped += 1;
            continue;
        }
        if let Some(index) = existing_by_target.get(&key).copied() {
            if let Some(existing) = board.tiles.get_mut(index) {
                existing.kind = candidate.kind;
            }
            report.retained += 1;
            continue;
        }
        let mut tile = Tile::new(
            candidate.kind,
            candidate.target.clone(),
            TileSize::Medium,
            DESKTOP_GROUP_ID,
        );
        tile.title_override = candidate
            .title_override
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_owned);
        let mut unique_id = tile.id.clone();
        let mut suffix = 2usize;
        while board.tiles.iter().any(|existing| existing.id == unique_id) {
            unique_id = format!("{}-{suffix}", tile.id);
            suffix += 1;
        }
        tile.id = unique_id;
        let index = board.tiles.len();
        board.tiles.push(tile);
        existing_by_target.insert(key, index);
        report.added += 1;
    }
    report
}
/// Select the supported group width, clamped continuously to `4..=12` units.
#[must_use]
pub fn sanitize_columns(columns: u16) -> u16 {
    columns.clamp(GROUP_UNITS_MIN, GROUP_UNITS_MAX)
}

/// Number of grid units that fit across an available width, clamped to `4..=12`.
#[must_use]
pub fn columns_for_width(available_width_dip: f32) -> u16 {
    if !available_width_dip.is_finite() || available_width_dip <= 0.0 {
        return GROUP_UNIT_OPTIONS[0];
    }
    let units = ((available_width_dip + GRID_GAP_DIP) / GRID_STRIDE_DIP).floor();
    sanitize_columns(units as u16)
}

/// Full width of a group in DIPs using the default 4 DIP gap.
#[must_use]
pub fn grid_width_dip(columns: u16) -> f32 {
    grid_width_dip_with_gap(columns, GRID_GAP_DIP)
}

/// Full width of a group in DIPs using a custom tile gap.
#[must_use]
pub fn grid_width_dip_with_gap(columns: u16, tile_gap_dip: f32) -> f32 {
    let columns = f32::from(sanitize_columns(columns));
    let gap = tile_gap_dip.clamp(0.0, 16.0);
    columns * GRID_UNIT_DIP + (columns - 1.0) * gap
}

/// Number of group columns that fit in the tile canvas using default gaps.
#[must_use]
pub fn group_column_count(canvas_width_dip: f32, group_units: u16) -> u16 {
    group_column_count_with_gaps(
        canvas_width_dip,
        group_units,
        GRID_GAP_DIP,
        GROUP_COLUMN_GAP_DIP,
    )
}

/// Number of group columns that fit in the tile canvas using custom gaps.
#[must_use]
pub fn group_column_count_with_gaps(
    canvas_width_dip: f32,
    group_units: u16,
    tile_gap_dip: f32,
    group_gap_dip: f32,
) -> u16 {
    if !canvas_width_dip.is_finite() || canvas_width_dip <= 0.0 {
        return 1;
    }
    let group_gap = group_gap_dip.clamp(12.0, 64.0);
    let group_width = grid_width_dip_with_gap(group_units, tile_gap_dip);
    let columns = ((canvas_width_dip + group_gap) / (group_width + group_gap))
        .floor()
        .max(1.0);
    u16::try_from(columns as usize).unwrap_or(u16::MAX)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridPlacement {
    pub tile_index: usize,
    pub column: u16,
    pub row: u16,
    pub column_span: u16,
    pub row_span: u16,
    pub rect: GridRect,
}

/// Deterministic row-major first-fit packing into a 48 DIP grid with default
/// 4 DIP gaps.
#[must_use]
pub fn pack(tiles: &[Tile], columns: u16) -> Vec<GridPlacement> {
    pack_with_gap(tiles, columns, GRID_GAP_DIP)
}

/// Deterministic row-major first-fit packing into a 48 DIP grid with a custom
/// gap between units. Supports arbitrary `Custom { cols, rows }` tiles (clamped
/// to `columns` during layout without mutating persisted data). When odd spans,
/// custom tiles, or odd `columns` exist, `step = 1` is used; pure standard
/// even-span layouts keep even-column alignment.
#[must_use]
pub fn pack_with_gap(tiles: &[Tile], columns: u16, tile_gap_dip: f32) -> Vec<GridPlacement> {
    let columns = sanitize_columns(columns);
    let gap = tile_gap_dip.clamp(0.0, 16.0);
    let stride = GRID_UNIT_DIP + gap;
    let has_custom_or_odd = columns % 2 == 1
        || tiles.iter().any(|tile| {
            let (c, _) = tile.size.footprint();
            matches!(tile.size, TileSize::Custom { .. }) || (c > 1 && c % 2 == 1)
        });
    let mut rows: Vec<u16> = Vec::new();
    let mut placements: Vec<Option<GridPlacement>> = vec![None; tiles.len()];

    let place_at = |rows: &mut Vec<u16>,
                    tile_index: usize,
                    row: usize,
                    column: u16,
                    column_span: u16,
                    row_span: u16| {
        let required_rows = row + usize::from(row_span);
        if rows.len() < required_rows {
            rows.resize(required_rows, 0);
        }
        let mask = column_mask(column, column_span);
        for row_mask in &mut rows[row..required_rows] {
            *row_mask |= mask;
        }
        let width = f32::from(column_span) * GRID_UNIT_DIP + f32::from(column_span - 1) * gap;
        let height = f32::from(row_span) * GRID_UNIT_DIP + f32::from(row_span - 1) * gap;
        GridPlacement {
            tile_index,
            column,
            row: u16::try_from(row).unwrap_or(u16::MAX),
            column_span,
            row_span,
            rect: GridRect {
                x: f32::from(column) * stride,
                y: row as f32 * stride,
                width,
                height,
            },
        }
    };

    // Pass 1: honor explicitly placed (grid_col, grid_row) tiles, preserving empty gaps.
    for (tile_index, tile) in tiles.iter().enumerate() {
        let Some((raw_col, raw_row)) = tile.grid_col.zip(tile.grid_row) else {
            continue;
        };
        let (raw_col_span, row_span) = tile.size.footprint();
        let column_span = raw_col_span.min(columns).max(1);
        let row_span = row_span.max(1);
        let preferred_col = raw_col.min(columns.saturating_sub(column_span));
        let preferred_row = usize::from(raw_row.min(MAX_GRID_ROW));
        let (row, column) = if can_place(&rows, preferred_row, preferred_col, column_span, row_span)
        {
            (preferred_row, preferred_col)
        } else {
            let max_col = columns.saturating_sub(column_span);
            let mut found = None;
            let mut candidate_row = preferred_row;
            while found.is_none() {
                if can_place(&rows, candidate_row, preferred_col, column_span, row_span) {
                    found = Some((candidate_row, preferred_col));
                    break;
                }
                for c in 0..=max_col {
                    if can_place(&rows, candidate_row, c, column_span, row_span) {
                        found = Some((candidate_row, c));
                        break;
                    }
                }
                candidate_row += 1;
            }
            found.expect("an empty row always accepts a valid tile")
        };
        placements[tile_index] = Some(place_at(
            &mut rows,
            tile_index,
            row,
            column,
            column_span,
            row_span,
        ));
    }

    // Pass 2: pack remaining unpositioned tiles into the first unoccupied slot.
    let mut cursors: HashMap<(u16, u16), [usize; 13]> = HashMap::new();
    for (tile_index, tile) in tiles.iter().enumerate() {
        if placements[tile_index].is_some() {
            continue;
        }
        let (raw_col_span, row_span) = tile.size.footprint();
        let column_span = raw_col_span.min(columns).max(1);
        let row_span = row_span.max(1);
        let step = if has_custom_or_odd || column_span == 1 {
            1
        } else {
            2
        };
        let fp_cursors = cursors
            .entry((column_span, row_span))
            .or_insert([0usize; 13]);
        let mut best: Option<(usize, u16)> = None;
        let mut column = 0u16;
        while column + column_span <= columns {
            let cursor = &mut fp_cursors[usize::from(column)];
            while !can_place(&rows, *cursor, column, column_span, row_span) {
                *cursor += 1;
            }
            if best.is_none_or(|(best_row, best_column)| {
                *cursor < best_row || (*cursor == best_row && column < best_column)
            }) {
                best = Some((*cursor, column));
            }
            column += step;
        }
        let (row, column) = best.expect("an empty row always accepts a valid tile");
        placements[tile_index] = Some(place_at(
            &mut rows,
            tile_index,
            row,
            column,
            column_span,
            row_span,
        ));
    }
    placements.into_iter().flatten().collect()
}

fn can_place(rows: &[u16], row: usize, column: u16, column_span: u16, row_span: u16) -> bool {
    let mask = column_mask(column, column_span);
    (row..row + usize::from(row_span))
        .all(|candidate| rows.get(candidate).copied().unwrap_or(0) & mask == 0)
}

fn column_mask(column: u16, span: u16) -> u16 {
    let span = u32::from(span);
    (((1u32 << span) - 1) << column) as u16
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HsvColor {
    pub hue_degrees: f32,
    pub saturation: f32,
    pub value: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccentColor {
    pub rgb: [u8; 3],
    pub hsv: HsvColor,
}

/// Extract a dark, readable tile accent from top-down BGRA pixels.
#[must_use]
pub fn extract_tile_accent(bgra: &[u8], fallback_accent: [u8; 3]) -> AccentColor {
    let mut weights = [0.0_f32; 36];
    let mut sin_sum = [0.0_f32; 36];
    let mut cos_sum = [0.0_f32; 36];
    for pixel in bgra.as_chunks::<4>().0 {
        let blue = f32::from(pixel[0]) / 255.0;
        let green = f32::from(pixel[1]) / 255.0;
        let red = f32::from(pixel[2]) / 255.0;
        if pixel[3] <= 200 {
            continue;
        }
        let hsv = rgb_to_hsv(red, green, blue);
        if hsv.saturation < 0.12 || hsv.value < 0.08 {
            continue;
        }
        let bin = ((hsv.hue_degrees.rem_euclid(360.0) / 10.0).floor() as usize).min(35);
        let weight = hsv.saturation * hsv.value;
        weights[bin] += weight;
        let radians = hsv.hue_degrees.to_radians();
        sin_sum[bin] += radians.sin() * weight;
        cos_sum[bin] += radians.cos() * weight;
    }

    let mut best_center = None;
    let mut best_score = 0.0_f32;
    for center in 0..36usize {
        let previous = (center + 35) % 36;
        let next = (center + 1) % 36;
        let score = weights[previous] + weights[center] + weights[next];
        if score > best_score + f32::EPSILON {
            best_score = score;
            best_center = Some(center);
        }
    }

    if let Some(center) = best_center.filter(|_| best_score > 0.000_1) {
        let cluster = [(center + 35) % 36, center, (center + 1) % 36];
        let total_sin: f32 = cluster.into_iter().map(|index| sin_sum[index]).sum();
        let total_cos: f32 = cluster.into_iter().map(|index| cos_sum[index]).sum();
        let hue = if total_sin.abs() + total_cos.abs() < 0.000_1 {
            center as f32 * 10.0 + 5.0
        } else {
            total_sin.atan2(total_cos).to_degrees().rem_euclid(360.0)
        };
        return finalize_accent(hue, 0.65, 0.33);
    }

    let fallback_hsv = rgb_to_hsv(
        f32::from(fallback_accent[0]) / 255.0,
        f32::from(fallback_accent[1]) / 255.0,
        f32::from(fallback_accent[2]) / 255.0,
    );
    let hue = if fallback_hsv.saturation < 0.05 {
        210.0
    } else {
        fallback_hsv.hue_degrees
    };
    finalize_accent(
        hue,
        fallback_hsv.saturation.clamp(0.45, 0.75),
        fallback_hsv.value.clamp(0.22, 0.38),
    )
}

fn finalize_accent(mut hue: f32, saturation: f32, value: f32) -> AccentColor {
    hue = hue.rem_euclid(360.0);
    let saturation = saturation.clamp(0.45, 0.75);
    let mut value = value.clamp(0.22, 0.38);
    let mut rgb = hsv_to_rgb(hue, saturation, value);
    while contrast_ratio_with_white(rgb) < 4.5 && value > 0.0 {
        value = (value - 0.005).max(0.0);
        rgb = hsv_to_rgb(hue, saturation, value);
    }
    AccentColor {
        rgb,
        hsv: HsvColor {
            hue_degrees: hue,
            saturation,
            value,
        },
    }
}

fn rgb_to_hsv(red: f32, green: f32, blue: f32) -> HsvColor {
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let delta = max - min;
    let saturation = if max <= f32::EPSILON {
        0.0
    } else {
        delta / max
    };
    let hue = if delta <= f32::EPSILON {
        0.0
    } else if (max - red).abs() <= f32::EPSILON {
        60.0 * ((green - blue) / delta).rem_euclid(6.0)
    } else if (max - green).abs() <= f32::EPSILON {
        60.0 * ((blue - red) / delta + 2.0)
    } else {
        60.0 * ((red - green) / delta + 4.0)
    };
    HsvColor {
        hue_degrees: hue.rem_euclid(360.0),
        saturation,
        value: max,
    }
}

fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> [u8; 3] {
    let chroma = value * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let intermediate = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (red, green, blue) = match sector.floor() as u8 {
        0 => (chroma, intermediate, 0.0),
        1 => (intermediate, chroma, 0.0),
        2 => (0.0, chroma, intermediate),
        3 => (0.0, intermediate, chroma),
        4 => (intermediate, 0.0, chroma),
        _ => (chroma, 0.0, intermediate),
    };
    let offset = value - chroma;
    [
        ((red + offset).clamp(0.0, 1.0) * 255.0).round() as u8,
        ((green + offset).clamp(0.0, 1.0) * 255.0).round() as u8,
        ((blue + offset).clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

#[must_use]
pub fn relative_luminance(rgb: [u8; 3]) -> f32 {
    fn linear(channel: u8) -> f32 {
        let value = f32::from(channel) / 255.0;
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

#[must_use]
pub fn contrast_ratio_with_white(rgb: [u8; 3]) -> f32 {
    (1.05) / (relative_luminance(rgb) + 0.05)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileLoadState {
    Missing,
    Loaded,
    Repaired,
    Corrupt,
}

impl TileLoadState {
    #[must_use]
    pub const fn recovered(self) -> bool {
        matches!(self, Self::Repaired | Self::Corrupt)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileBoardLoadOutcome {
    pub board: TileBoard,
    pub state: TileLoadState,
    pub warning: Option<String>,
    pub backup_path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct TileBoardStore {
    path: PathBuf,
}

impl TileBoardStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn backup_path(&self) -> PathBuf {
        let mut name = self.path.as_os_str().to_os_string();
        name.push(".bak");
        PathBuf::from(name)
    }

    /// Load, repair in memory, and preserve corrupt input without overwriting it.
    pub fn load(&self) -> io::Result<TileBoardLoadOutcome> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(TileBoardLoadOutcome {
                    board: TileBoard::default(),
                    state: TileLoadState::Missing,
                    warning: None,
                    backup_path: None,
                });
            }
            Err(error) => return Err(error),
        };
        match serde_json::from_slice::<TileBoard>(&bytes) {
            Ok(mut board) => {
                let repaired = board.sanitize();
                Ok(TileBoardLoadOutcome {
                    board,
                    state: if repaired {
                        TileLoadState::Repaired
                    } else {
                        TileLoadState::Loaded
                    },
                    warning: repaired.then(|| "磁贴配置中的无效值已自动修复".to_owned()),
                    backup_path: None,
                })
            }
            Err(error) => {
                let backup = self.backup_path();
                let backup_result = fs::copy(&self.path, &backup);
                let warning = match backup_result {
                    Ok(_) => format!(
                        "磁贴配置损坏，已使用默认值；原文件保留，备份写入 {}：{error}",
                        backup.display()
                    ),
                    Err(ref backup_error) => format!(
                        "磁贴配置损坏，已使用默认值；备份到 {} 失败，原文件仍保留：{error}; {backup_error}",
                        backup.display()
                    ),
                };
                Ok(TileBoardLoadOutcome {
                    board: TileBoard::default(),
                    state: TileLoadState::Corrupt,
                    warning: Some(warning),
                    backup_path: backup_result.ok().map(|_| backup),
                })
            }
        }
    }

    /// Atomically replace `tiles.json` through a unique sibling temporary file.
    pub fn save(&self, board: &TileBoard) -> io::Result<()> {
        let mut clean = board.clone();
        clean.sanitize();
        let parent = self.path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "tiles path has no parent")
        })?;
        fs::create_dir_all(parent)?;
        let mut bytes = serde_json::to_vec_pretty(&clean)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        bytes.push(b'\n');
        let sequence = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let file_name = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("tiles.json");
        let temporary = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            sequence
        ));
        fs::write(&temporary, bytes)?;
        if let Err(error) = fs::rename(&temporary, &self.path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        Ok(())
    }
}

fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let candidate = value.get(..prefix.len())?;
    candidate
        .eq_ignore_ascii_case(prefix)
        .then(|| &value[prefix.len()..])
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let sequence = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system time")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "bicktop-tile-board-{label}-{}-{sequence}-{stamp}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tile(kind: TileSourceKind, target: &str, size: TileSize) -> Tile {
        Tile::new(kind, target, size, DESKTOP_GROUP_ID)
    }

    #[test]
    fn serde_uses_stable_kind_and_size_values() {
        let tile = tile(
            TileSourceKind::Application,
            r"C:\Apps\Editor.exe",
            TileSize::Small,
        );
        let json = serde_json::to_string(&tile).expect("serialize");
        assert!(json.contains("\"kind\":\"app\""));
        assert!(json.contains("\"size\":\"small\""));
        assert!(json.contains("\"group\":\"desktop\""));
        let decoded: Tile = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, tile);
    }

    #[test]
    fn last_opened_time_round_trips_and_updates_per_root_tile() {
        let mut board = TileBoard::default();
        board.tiles.push(tile(
            TileSourceKind::Application,
            r"C:\\Apps\\Editor.exe",
            TileSize::Medium,
        ));
        assert!(board.mark_opened(0, 1_700_000_000_000));
        assert!(!board.mark_opened(0, 1_700_000_000_000));
        assert!(!board.mark_opened(9, 1));
        let json = serde_json::to_string(&board).expect("serialize");
        let decoded: TileBoard = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(
            decoded.tiles[0].last_opened_unix_ms,
            Some(1_700_000_000_000)
        );
    }

    #[test]
    fn board_round_trips_all_fields() {
        let mut board = TileBoard::default();
        board.groups.push(TileGroup {
            id: "work".to_owned(),
            title: "工作".to_owned(),
            collapsed: true,
        });
        let mut first = tile(TileSourceKind::Folder, r"C:\Work", TileSize::Large);
        first.title_override = Some("项目".to_owned());
        first.color_override = Some(7);
        first.group = "work".to_owned();
        board.tiles.push(first);
        let json = serde_json::to_string_pretty(&board).expect("serialize board");
        assert_eq!(
            serde_json::from_str::<TileBoard>(&json).expect("decode"),
            board
        );
    }

    #[test]
    fn missing_serde_fields_use_defaults() {
        let board: TileBoard =
            serde_json::from_str("{\"tiles\":[{\"target\":\"C:\\\\a.txt\"}]}").expect("defaults");
        assert_eq!(board.schema_version, CURRENT_BOARD_SCHEMA_VERSION);
        assert_eq!(board.groups, vec![TileGroup::default()]);
        assert_eq!(board.tiles[0].size, TileSize::Medium);
        assert_eq!(board.tiles[0].kind, TileSourceKind::File);
        assert_eq!(board.tiles[0].group, DESKTOP_GROUP_ID);
    }

    #[test]
    fn sanitize_is_idempotent_for_clean_board() {
        let mut board = TileBoard::default();
        board
            .tiles
            .push(tile(TileSourceKind::Folder, r"C:\Work", TileSize::Medium));
        assert!(!board.sanitize());
        let before = board.clone();
        assert!(!board.clone().sanitize());
        assert_eq!(board, before);
    }

    #[test]
    fn sanitize_repairs_schema_and_missing_desktop_group() {
        let mut board = TileBoard {
            schema_version: 0,
            groups: vec![TileGroup {
                id: "other".to_owned(),
                title: "其他".to_owned(),
                collapsed: false,
            }],
            tiles: Vec::new(),
        };
        assert!(board.sanitize());
        assert_eq!(board.schema_version, CURRENT_BOARD_SCHEMA_VERSION);
        assert_eq!(board.groups[0], TileGroup::default());
    }

    #[test]
    fn sanitize_repairs_group_ids_and_titles() {
        let mut board = TileBoard {
            schema_version: CURRENT_BOARD_SCHEMA_VERSION,
            groups: vec![
                TileGroup {
                    id: "  ".to_owned(),
                    title: "  ".to_owned(),
                    collapsed: false,
                },
                TileGroup {
                    id: "a\0".to_owned(),
                    title: "甲\0".to_owned(),
                    collapsed: true,
                },
                TileGroup {
                    id: "a".to_owned(),
                    title: "乙".to_owned(),
                    collapsed: false,
                },
                TileGroup::default(),
            ],
            tiles: Vec::new(),
        };
        assert!(board.sanitize());
        assert!(board.groups.iter().all(|group| !group.id.contains('\0')));
        assert_eq!(board.groups[0].title, "");
        assert_eq!(board.groups[1].title, "甲");
        let ids: HashSet<_> = board.groups.iter().map(|group| &group.id).collect();
        assert_eq!(ids.len(), board.groups.len());
        assert!(board.groups.iter().any(|group| group.id == "a"));
    }

    #[test]
    fn group_toggle_and_rename_preserve_id_and_validate_input() {
        let mut board = TileBoard::default();
        assert!(board.toggle_group_collapsed(DESKTOP_GROUP_ID));
        assert!(board.groups[0].collapsed);
        assert!(!board.toggle_group_collapsed("missing"));

        assert!(board.rename_group(DESKTOP_GROUP_ID, "  工作\0区  "));
        assert_eq!(board.groups[0].id, DESKTOP_GROUP_ID);
        assert_eq!(board.groups[0].title, "工作区");
        assert!(!board.rename_group(DESKTOP_GROUP_ID, "工作区"));
        assert!(board.rename_group(DESKTOP_GROUP_ID, " \0 "));
        assert_eq!(board.groups[0].title, "");
        assert!(!board.rename_group(DESKTOP_GROUP_ID, ""));
        assert!(!board.rename_group("missing", "不存在"));
    }

    #[test]
    fn sanitize_drops_empty_and_duplicate_targets() {
        let first = tile(TileSourceKind::File, r"C:\Docs\Readme.txt", TileSize::Small);
        let duplicate = tile(TileSourceKind::File, r"c:/docs/README.TXT", TileSize::Large);
        let mut board = TileBoard {
            tiles: vec![
                tile(TileSourceKind::File, "   ", TileSize::Small),
                first.clone(),
                duplicate,
                tile(
                    TileSourceKind::File,
                    "C:\\Docs\\.\\Readme.txt",
                    TileSize::Small,
                ),
            ],
            ..TileBoard::default()
        };
        assert!(board.sanitize());
        assert_eq!(board.tiles.len(), 1);
        assert_eq!(board.tiles[0], first);
    }

    #[test]
    fn sanitize_repairs_empty_and_duplicate_tile_ids() {
        let mut first = tile(TileSourceKind::File, r"C:\a.txt", TileSize::Small);
        first.id.clear();
        let mut second = tile(TileSourceKind::File, r"C:\b.txt", TileSize::Small);
        second.id = "same".to_owned();
        let mut third = tile(TileSourceKind::File, r"C:\c.txt", TileSize::Small);
        third.id = "same".to_owned();
        let mut board = TileBoard {
            tiles: vec![first, second, third],
            ..TileBoard::default()
        };
        assert!(board.sanitize());
        assert!(board.tiles[0].id.starts_with("tile-"));
        assert_eq!(board.tiles[1].id, "same");
        assert_ne!(board.tiles[2].id, "same");
        assert_eq!(
            board
                .tiles
                .iter()
                .map(|item| &item.id)
                .collect::<HashSet<_>>()
                .len(),
            3
        );
    }

    #[test]
    fn sanitize_cleans_overrides_and_group_reference() {
        let mut item = tile(TileSourceKind::File, r"C:\a.txt", TileSize::Small);
        item.title_override = Some("  标题\0 ".to_owned());
        item.color_override = Some(COLOR_PRESET_COUNT);
        item.group = "missing".to_owned();
        let mut board = TileBoard::default();
        board.tiles.push(item);
        assert!(board.sanitize());
        assert_eq!(board.tiles[0].title_override.as_deref(), Some("标题"));
        assert_eq!(board.tiles[0].color_override, None);
        assert_eq!(board.tiles[0].group, DESKTOP_GROUP_ID);
    }

    #[test]
    fn sanitize_keeps_valid_color_and_group() {
        let mut board = TileBoard::default();
        board.groups.push(TileGroup {
            id: "work".to_owned(),
            title: "工作".to_owned(),
            collapsed: false,
        });
        let mut item = tile(TileSourceKind::File, r"C:\a.txt", TileSize::Small);
        item.title_override = Some("合法".to_owned());
        item.color_override = Some(COLOR_PRESET_COUNT - 1);
        item.group = "work".to_owned();
        board.tiles.push(item.clone());
        assert!(!board.sanitize());
        assert_eq!(board.tiles[0], item);
    }

    #[test]
    fn display_title_prefers_trimmed_override_and_falls_back() {
        let mut item = tile(TileSourceKind::File, r"C:\Docs\Readme.txt", TileSize::Small);
        item.title_override = Some("  新标题  ".to_owned());
        assert_eq!(item.display_title(), "新标题");
        item.title_override = Some("   ".to_owned());
        assert_eq!(item.display_title(), "Readme.txt");
    }

    #[test]
    fn display_title_strips_application_extension_only() {
        let app = tile(
            TileSourceKind::Application,
            r"C:\Apps\Editor.exe",
            TileSize::Medium,
        );
        let file = tile(
            TileSourceKind::File,
            r"C:\Docs\Editor.exe",
            TileSize::Medium,
        );
        assert_eq!(app.display_title(), "Editor");
        assert_eq!(file.display_title(), "Editor.exe");
    }

    #[test]
    fn display_title_understands_apps_folder_shell_targets() {
        let item = tile(
            TileSourceKind::Application,
            r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            TileSize::Medium,
        );
        assert_eq!(
            item.display_title(),
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"
        );
    }

    #[test]
    fn normalize_target_is_case_and_separator_insensitive() {
        assert_eq!(
            normalize_target_key(r"C:\Users\Demo\File.TXT"),
            normalize_target_key(r"c:/users/demo/file.txt")
        );
    }

    #[test]
    fn normalize_target_removes_verbatim_prefixes() {
        assert_eq!(normalize_target_key(r"\\?\C:\Demo\A.txt"), r"c:\demo\a.txt");
        assert_eq!(
            normalize_target_key(r"\\?\UNC\Server\Share\A.txt"),
            r"\\server\share\a.txt"
        );
    }

    #[test]
    fn normalize_target_handles_unc_and_drive_roots() {
        assert_eq!(
            normalize_target_key(r"\\Server\Share\Folder\"),
            r"\\server\share\folder"
        );
        assert_eq!(normalize_target_key(r"C:\"), r"c:\");
        assert_eq!(normalize_target_key("C:/"), r"c:\");
    }

    #[test]
    fn normalize_target_normalizes_shell_paths() {
        assert_eq!(
            normalize_target_key("Shell:AppsFolder/Example.App!Entry"),
            "shell:appsfolder\\example.app!entry"
        );
    }

    #[test]
    fn normalize_target_rejects_empty_dot_only_and_nul() {
        assert!(normalize_target_key("").is_empty());
        assert!(normalize_target_key("  \0").is_empty());
        assert!(normalize_target_key(r"\.\.").is_empty());
    }

    #[test]
    fn stable_tile_id_matches_published_fnv_vector() {
        assert_eq!(stable_tile_id(""), "tile-cbf29ce484222325");
        assert_eq!(stable_tile_id("hello"), "tile-a430d84680aabd0b");
    }

    #[test]
    fn stable_tile_id_collapses_equivalent_targets() {
        assert_eq!(
            stable_tile_id(r"C:\Demo\File.txt"),
            stable_tile_id("c:/demo/./file.TXT")
        );
    }

    #[test]
    fn sort_board_tiles_places_folders_first_then_natural_titles() {
        let folder = tile(TileSourceKind::Folder, r"C:\z-folder", TileSize::Small);
        let file10 = tile(TileSourceKind::File, r"C:\file10.txt", TileSize::Small);
        let file2 = tile(TileSourceKind::File, r"C:\file2.txt", TileSize::Small);
        let mut board = TileBoard {
            tiles: vec![file10, folder.clone(), file2.clone()],
            ..TileBoard::default()
        };
        sort_board_tiles(&mut board.tiles);
        assert_eq!(board.tiles[0], folder);
        assert_eq!(board.tiles[1], file2);
        assert_eq!(board.tiles[2].display_title(), "file10.txt");
    }

    #[test]
    fn merge_adds_new_candidates_with_stable_defaults() {
        let mut board = TileBoard::default();
        let report = merge_desktop_tiles(
            &mut board,
            &[DesktopTileCandidate::new(
                r"C:\Demo\App.exe",
                TileSourceKind::Application,
                Some("  应用  ".to_owned()),
            )],
        );
        assert_eq!(
            report,
            DesktopMergeReport {
                discovered: 1,
                added: 1,
                retained: 0,
                duplicates_skipped: 0,
            }
        );
        assert_eq!(board.tiles.len(), 1);
        let item = &board.tiles[0];
        assert_eq!(item.size, TileSize::Medium);
        assert_eq!(item.group, DESKTOP_GROUP_ID);
        assert_eq!(item.title_override.as_deref(), Some("应用"));
        assert_eq!(item.id, stable_tile_id(r"C:\Demo\App.exe"));
    }

    #[test]
    fn merge_preserves_existing_user_customization() {
        let mut existing = tile(TileSourceKind::File, r"C:\Demo\App.exe", TileSize::Large);
        existing.group = "custom".to_owned();
        existing.title_override = Some("我的应用".to_owned());
        existing.color_override = Some(3);
        let mut board = TileBoard::default();
        board.groups.push(TileGroup {
            id: "custom".to_owned(),
            title: "自定义".to_owned(),
            collapsed: false,
        });
        board.tiles.push(existing.clone());
        let report = merge_desktop_tiles(
            &mut board,
            &[DesktopTileCandidate::new(
                r"c:/demo/app.exe",
                TileSourceKind::Application,
                Some("忽略".to_owned()),
            )],
        );
        assert_eq!(report.retained, 1);
        assert_eq!(report.added, 0);
        assert_eq!(board.tiles[0].size, existing.size);
        assert_eq!(board.tiles[0].group, existing.group);
        assert_eq!(board.tiles[0].title_override, existing.title_override);
        assert_eq!(board.tiles[0].color_override, existing.color_override);
        assert_eq!(board.tiles[0].kind, TileSourceKind::Application);
    }

    #[test]
    fn merge_skips_empty_and_duplicate_candidate_targets() {
        let mut board = TileBoard::default();
        let report = merge_desktop_tiles(
            &mut board,
            &[
                DesktopTileCandidate::new(" ", TileSourceKind::File, None),
                DesktopTileCandidate::new(r"C:\A.txt", TileSourceKind::File, None),
                DesktopTileCandidate::new("c:/a.txt", TileSourceKind::File, None),
            ],
        );
        assert_eq!(report.discovered, 3);
        assert_eq!(report.added, 1);
        assert_eq!(report.duplicates_skipped, 2);
        assert_eq!(board.tiles.len(), 1);
    }

    #[test]
    fn merge_does_not_delete_absent_pins() {
        let mut board = TileBoard::default();
        let pinned = tile(TileSourceKind::File, r"C:\pinned.txt", TileSize::Small);
        board.tiles.push(pinned.clone());
        let report = merge_desktop_tiles(&mut board, &[]);
        assert_eq!(report.retained, 0);
        assert_eq!(board.tiles, vec![pinned]);
    }

    #[test]
    fn merge_creates_desktop_group_when_missing() {
        let mut board = TileBoard::default();
        board.groups.clear();
        merge_desktop_tiles(
            &mut board,
            &[DesktopTileCandidate::new(
                r"C:\A.txt",
                TileSourceKind::File,
                None,
            )],
        );
        assert_eq!(board.groups.first(), Some(&TileGroup::default()));
    }

    #[test]
    fn merge_preserves_candidate_order_and_repairs_id_collision() {
        let mut board = TileBoard::default();
        let mut collision = tile(TileSourceKind::File, r"C:\Other.txt", TileSize::Small);
        collision.id = stable_tile_id(r"C:\First.txt");
        board.tiles.push(collision);
        merge_desktop_tiles(
            &mut board,
            &[
                DesktopTileCandidate::new(r"C:\First.txt", TileSourceKind::File, None),
                DesktopTileCandidate::new(r"C:\Second.txt", TileSourceKind::File, None),
            ],
        );
        assert_eq!(board.tiles[1].display_title(), "First.txt");
        assert!(board.tiles[1].id.starts_with("tile-"));
        assert!(board.tiles[1].id.ends_with("-2"));
        assert_eq!(board.tiles[2].display_title(), "Second.txt");
    }

    #[test]
    fn columns_for_width_clamps_to_six_or_eight_grid_units() {
        for (width, expected) in [
            (0.0, 6),
            (-100.0, 6),
            (100.0, 4),
            (308.0, 6),
            (411.0, 7),
            (412.0, 8),
            (1_000.0, 12),
            (10_000.0, 12),
        ] {
            assert_eq!(columns_for_width(width), expected, "width={width}");
        }
    }

    #[test]
    fn columns_for_width_rejects_non_finite_values() {
        assert_eq!(columns_for_width(f32::NAN), 6);
        assert_eq!(columns_for_width(f32::INFINITY), 6);
        assert_eq!(columns_for_width(f32::NEG_INFINITY), 6);
    }

    #[test]
    fn sanitize_columns_accepts_only_six_or_eight() {
        for (input, expected) in [
            (0, 4),
            (1, 4),
            (4, 4),
            (5, 5),
            (6, 6),
            (7, 7),
            (8, 8),
            (11, 11),
            (12, 12),
            (u16::MAX, 12),
        ] {
            assert_eq!(sanitize_columns(input), expected, "input={input}");
        }
    }

    #[test]
    fn grid_width_matches_six_and_eight_unit_groups() {
        assert_eq!(GRID_UNIT_DIP, 48.0);
        assert_eq!(GRID_GAP_DIP, 4.0);
        assert_eq!(grid_width_dip(6), 308.0);
        assert_eq!(grid_width_dip(8), 412.0);
        assert_eq!(grid_width_dip(5), 256.0);
        assert_eq!(grid_width_dip(99), 620.0);
    }

    #[test]
    fn custom_tile_size_normalizes_and_round_trips_serde() {
        assert_eq!(TileSize::custom(1, 1), TileSize::Small);
        assert_eq!(TileSize::custom(2, 2), TileSize::Medium);
        assert_eq!(TileSize::custom(4, 2), TileSize::Wide);
        assert_eq!(TileSize::custom(4, 4), TileSize::Large);
        assert_eq!(
            TileSize::custom(0, 99),
            TileSize::Custom { cols: 1, rows: 6 }
        );
        assert_eq!(
            TileSize::custom(20, 0),
            TileSize::Custom { cols: 12, rows: 1 }
        );

        let custom = TileSize::Custom { cols: 3, rows: 2 };
        assert_eq!(serde_json::to_string(&custom).unwrap(), "\"3x2\"");
        assert_eq!(serde_json::from_str::<TileSize>("\"3x2\"").unwrap(), custom);
        assert_eq!(serde_json::from_str::<TileSize>("\"3×2\"").unwrap(), custom);
        assert_eq!(
            serde_json::from_str::<TileSize>("{\"cols\":3,\"rows\":2}").unwrap(),
            custom
        );
        assert_eq!(
            serde_json::from_str::<TileSize>("\"wide\"").unwrap(),
            TileSize::Wide
        );
    }

    #[test]
    fn pack_with_gap_clamps_oversized_custom_tiles_and_scales_gaps() {
        let tiles = vec![
            tile(
                TileSourceKind::Application,
                r"C:\a.exe",
                TileSize::Custom { cols: 8, rows: 2 },
            ),
            tile(
                TileSourceKind::Application,
                r"C:\b.exe",
                TileSize::Custom { cols: 3, rows: 1 },
            ),
            tile(
                TileSourceKind::Application,
                r"C:\c.exe",
                TileSize::Custom { cols: 3, rows: 1 },
            ),
        ];
        let packed = pack_with_gap(&tiles, 6, 8.0);
        assert_eq!(packed[0].column_span, 6);
        assert_eq!(packed[0].rect.width, 6.0 * 48.0 + 5.0 * 8.0);
        assert_eq!(packed[0].rect.height, 2.0 * 48.0 + 8.0);
        assert_eq!(packed[1].column, 0);
        assert_eq!(packed[1].row, 2);
        assert_eq!(packed[2].column, 3);
        assert_eq!(packed[2].row, 2);
        assert_eq!(packed[2].rect.x, 3.0 * (48.0 + 8.0));
    }

    #[test]
    fn tile_custom_color_and_icon_path_are_sanitized() {
        let mut board = TileBoard::default();
        let mut t = tile(TileSourceKind::Application, r"C:\a.exe", TileSize::Medium);
        t.custom_color = Some(RgbColor::new(12, 34, 56));
        t.custom_icon_path = Some("  C:\\icons\\a.png\0  ".to_owned());
        board.tiles.push(t);
        assert!(board.sanitize());
        assert_eq!(board.tiles[0].custom_color, Some(RgbColor::new(12, 34, 56)));
        assert_eq!(
            board.tiles[0].custom_icon_path.as_deref(),
            Some(r"C:\icons\a.png")
        );
    }

    #[test]
    fn group_columns_use_specified_waterfall_formula_with_minimum_one() {
        assert_eq!(group_column_count(0.0, 6), 1);
        assert_eq!(group_column_count(307.9, 6), 1);
        assert_eq!(group_column_count(308.0, 6), 1);
        assert_eq!(group_column_count(651.0, 6), 1);
        assert_eq!(group_column_count(652.0, 6), 2);
        assert_eq!(group_column_count(412.0, 8), 1);
        assert_eq!(group_column_count(859.0, 8), 1);
        assert_eq!(group_column_count(860.0, 8), 2);
    }

    #[test]
    fn tile_sizes_match_all_win10_geometry_equations() {
        assert_eq!(SMALL_TILE_DIP, 48.0);
        assert_eq!(MEDIUM_TILE_DIP, 100.0);
        assert_eq!(WIDE_TILE_WIDTH_DIP, 204.0);
        assert_eq!(WIDE_TILE_HEIGHT_DIP, 100.0);
        assert_eq!(LARGE_TILE_DIP, 204.0);
        assert_eq!(MEDIUM_TILE_DIP, 2.0 * SMALL_TILE_DIP + GRID_GAP_DIP);
        assert_eq!(WIDE_TILE_WIDTH_DIP, 2.0 * MEDIUM_TILE_DIP + GRID_GAP_DIP);
        assert_eq!(LARGE_TILE_DIP, 2.0 * MEDIUM_TILE_DIP + GRID_GAP_DIP);
        for (size, footprint, width, height) in [
            (TileSize::Small, (1, 1), 48.0, 48.0),
            (TileSize::Medium, (2, 2), 100.0, 100.0),
            (TileSize::Wide, (4, 2), 204.0, 100.0),
            (TileSize::Large, (4, 4), 204.0, 204.0),
        ] {
            assert_eq!(size.footprint(), footprint);
            assert_eq!((size.column_units(), size.row_units()), footprint);
            assert_eq!(size.width_dip(), width);
            assert_eq!(size.height_dip(), height);
            assert_eq!(size.side_dip(), width);
        }
    }

    fn reference_pack(tiles: &[Tile], columns: u16) -> Vec<(u16, u16, u16, u16)> {
        let columns = sanitize_columns(columns);
        let mut rows: Vec<u16> = Vec::new();
        let mut result = Vec::new();
        for tile in tiles {
            let (column_span, row_span) = tile.size.footprint();
            let step = if column_span == 1 { 1 } else { 2 };
            let mut found = None;
            let mut row = 0usize;
            while found.is_none() {
                let mut column = 0u16;
                while column + column_span <= columns {
                    if can_place(&rows, row, column, column_span, row_span) {
                        found = Some((row, column));
                        break;
                    }
                    column += step;
                }
                if found.is_none() {
                    row += 1;
                }
            }
            let (row, column) = found.expect("reference placement");
            let required = row + usize::from(row_span);
            rows.resize(rows.len().max(required), 0);
            let mask = column_mask(column, column_span);
            for slot in &mut rows[row..required] {
                *slot |= mask;
            }
            result.push((
                u16::try_from(row).expect("row fits"),
                column,
                column_span,
                row_span,
            ));
        }
        result
    }

    #[test]
    fn optimized_pack_matches_naive_first_fit_on_many_sequences() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        for columns in [6, 8] {
            for length in [0usize, 1, 2, 9, 37, 180] {
                let mut tiles = Vec::with_capacity(length);
                for index in 0..length {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    let size = match seed % 6 {
                        0 => TileSize::Large,
                        1 => TileSize::Wide,
                        2 | 3 => TileSize::Medium,
                        _ => TileSize::Small,
                    };
                    tiles.push(tile(
                        TileSourceKind::File,
                        &format!(r"C:\{columns}-{length}-{index}"),
                        size,
                    ));
                }
                let actual: Vec<_> = pack(&tiles, columns)
                    .into_iter()
                    .map(|placement| {
                        (
                            placement.row,
                            placement.column,
                            placement.column_span,
                            placement.row_span,
                        )
                    })
                    .collect();
                assert_eq!(
                    actual,
                    reference_pack(&tiles, columns),
                    "columns={columns}, length={length}"
                );
            }
        }
    }

    #[test]
    fn pack_empty_input_returns_empty() {
        assert!(pack(&[], 6).is_empty());
        assert!(pack(&[], 8).is_empty());
    }

    #[test]
    fn pack_small_tiles_fill_six_column_row_then_wrap() {
        let tiles: Vec<_> = (0..8)
            .map(|index| {
                tile(
                    TileSourceKind::File,
                    &format!(r"C:\{index}.txt"),
                    TileSize::Small,
                )
            })
            .collect();
        let placements = pack(&tiles, 6);
        for (index, placement) in placements.iter().take(6).enumerate() {
            assert_eq!((placement.column, placement.row), (index as u16, 0));
            assert_eq!(
                placement.rect,
                GridRect {
                    x: index as f32 * 52.0,
                    y: 0.0,
                    width: 48.0,
                    height: 48.0,
                }
            );
        }
        assert_eq!((placements[6].column, placements[6].row), (0, 1));
        assert_eq!((placements[7].column, placements[7].row), (1, 1));
    }

    #[test]
    fn pack_medium_tiles_use_even_columns_and_100_dip_rectangles() {
        let tiles = vec![
            tile(TileSourceKind::File, r"C:\a", TileSize::Medium),
            tile(TileSourceKind::File, r"C:\b", TileSize::Medium),
            tile(TileSourceKind::File, r"C:\c", TileSize::Medium),
            tile(TileSourceKind::File, r"C:\d", TileSize::Medium),
        ];
        let placements = pack(&tiles, 6);
        assert_eq!((placements[0].column, placements[0].row), (0, 0));
        assert_eq!((placements[1].column, placements[1].row), (2, 0));
        assert_eq!((placements[2].column, placements[2].row), (4, 0));
        assert_eq!((placements[3].column, placements[3].row), (0, 2));
        assert_eq!(
            placements[1].rect,
            GridRect {
                x: 104.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
            }
        );
        assert_eq!(placements[3].rect.y, 104.0);
    }

    #[test]
    fn pack_wide_tile_occupies_four_by_two_cells() {
        let tiles = vec![
            tile(TileSourceKind::Folder, r"C:\wide-a", TileSize::Wide),
            tile(TileSourceKind::Folder, r"C:\wide-b", TileSize::Wide),
        ];
        let six = pack(&tiles, 6);
        assert_eq!((six[0].column, six[0].row), (0, 0));
        assert_eq!((six[0].column_span, six[0].row_span), (4, 2));
        assert_eq!((six[1].column, six[1].row), (0, 2));
        assert_eq!(
            six[0].rect,
            GridRect {
                x: 0.0,
                y: 0.0,
                width: 204.0,
                height: 100.0,
            }
        );
        let eight = pack(&tiles, 8);
        assert_eq!((eight[0].column, eight[0].row), (0, 0));
        assert_eq!((eight[1].column, eight[1].row), (4, 0));
    }

    #[test]
    fn pack_large_tile_occupies_four_by_four_cells() {
        let tiles = vec![
            tile(TileSourceKind::Folder, r"C:\big-a", TileSize::Large),
            tile(TileSourceKind::Folder, r"C:\big-b", TileSize::Large),
        ];
        let placements = pack(&tiles, 8);
        assert_eq!((placements[0].column, placements[0].row), (0, 0));
        assert_eq!((placements[1].column, placements[1].row), (4, 0));
        assert_eq!((placements[0].column_span, placements[0].row_span), (4, 4));
        assert_eq!(
            placements[0].rect,
            GridRect {
                x: 0.0,
                y: 0.0,
                width: 204.0,
                height: 204.0,
            }
        );
    }

    #[test]
    fn pack_uses_holes_to_the_right_of_large_tiles() {
        let tiles = vec![
            tile(TileSourceKind::Folder, r"C:\big", TileSize::Large),
            tile(TileSourceKind::File, r"C:\small", TileSize::Small),
            tile(TileSourceKind::File, r"C:\medium", TileSize::Medium),
            tile(TileSourceKind::File, r"C:\wide", TileSize::Wide),
        ];
        let placements = pack(&tiles, 8);
        assert_eq!((placements[1].column, placements[1].row), (4, 0));
        assert_eq!((placements[2].column, placements[2].row), (6, 0));
        assert_eq!((placements[3].column, placements[3].row), (4, 2));
    }

    #[test]
    fn pack_backfills_alignment_holes_with_smaller_tiles() {
        let tiles = vec![
            tile(TileSourceKind::File, r"C:\small-0", TileSize::Small),
            tile(TileSourceKind::Folder, r"C:\wide", TileSize::Wide),
            tile(TileSourceKind::File, r"C:\medium", TileSize::Medium),
            tile(TileSourceKind::File, r"C:\small-1", TileSize::Small),
        ];
        let placements = pack(&tiles, 6);
        assert_eq!((placements[0].column, placements[0].row), (0, 0));
        assert_eq!((placements[1].column, placements[1].row), (2, 0));
        assert_eq!((placements[2].column, placements[2].row), (0, 1));
        assert_eq!((placements[3].column, placements[3].row), (1, 0));
    }

    #[test]
    fn pack_never_allows_rectangles_to_overlap_in_six_or_eight_columns() {
        let sizes = [
            TileSize::Large,
            TileSize::Wide,
            TileSize::Small,
            TileSize::Medium,
            TileSize::Small,
            TileSize::Large,
            TileSize::Wide,
            TileSize::Medium,
        ];
        let tiles: Vec<_> = sizes
            .into_iter()
            .enumerate()
            .map(|(index, size)| tile(TileSourceKind::File, &format!(r"C:\{index}"), size))
            .collect();
        for columns in [6, 8] {
            let placements = pack(&tiles, columns);
            for (index, left) in placements.iter().enumerate() {
                assert!(left.column + left.column_span <= sanitize_columns(columns));
                if left.column_span > 1 {
                    assert_eq!(left.column % 2, 0, "unaligned placement: {left:?}");
                }
                for right in placements.iter().skip(index + 1) {
                    let separated = left.rect.x + left.rect.width <= right.rect.x
                        || right.rect.x + right.rect.width <= left.rect.x
                        || left.rect.y + left.rect.height <= right.rect.y
                        || right.rect.y + right.rect.height <= left.rect.y;
                    assert!(
                        separated,
                        "overlap in {columns} columns: {left:?} / {right:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn pack_is_deterministic_and_tracks_input_indices() {
        let tiles = vec![
            tile(TileSourceKind::File, r"C:\a", TileSize::Small),
            tile(TileSourceKind::File, r"C:\b", TileSize::Medium),
            tile(TileSourceKind::File, r"C:\c", TileSize::Wide),
            tile(TileSourceKind::File, r"C:\d", TileSize::Large),
        ];
        for columns in [6, 8] {
            let first = pack(&tiles, columns);
            let second = pack(&tiles, columns);
            assert_eq!(first, second);
            assert_eq!(
                first.iter().map(|item| item.tile_index).collect::<Vec<_>>(),
                vec![0, 1, 2, 3]
            );
        }
    }

    #[test]
    fn pack_supports_thousand_mixed_tiles_within_five_milliseconds() {
        let tiles: Vec<_> = (0..1000)
            .map(|index| {
                let size = match index % 4 {
                    0 => TileSize::Large,
                    1 => TileSize::Wide,
                    2 => TileSize::Medium,
                    _ => TileSize::Small,
                };
                tile(TileSourceKind::File, &format!(r"C:\item-{index}"), size)
            })
            .collect();
        let started = Instant::now();
        let placements = pack(&tiles, 8);
        let elapsed = started.elapsed();
        assert_eq!(placements.len(), 1000);
        eprintln!("pack 1000 elapsed: {elapsed:?}");
        assert!(elapsed.as_micros() < 5_000, "packing took {elapsed:?}");
    }

    #[test]
    fn live_enabled_defaults_true_for_legacy_tiles_and_round_trips_false() {
        let legacy: Tile = serde_json::from_str(
            r#"{"id":"x","kind":"file","target":"C:\\x.txt","size":"medium","group":"desktop"}"#,
        )
        .expect("legacy tile");
        assert!(legacy.live_enabled);
        let mut disabled = legacy;
        disabled.live_enabled = false;
        let json = serde_json::to_string(&disabled).expect("serialize");
        let loaded: Tile = serde_json::from_str(&json).expect("deserialize");
        assert!(!loaded.live_enabled);
    }

    fn bgra_for_hue(hue: f32, saturation: f32, value: f32) -> [u8; 4] {
        let [red, green, blue] = hsv_to_rgb(hue, saturation, value);
        [blue, green, red, 255]
    }

    #[test]
    fn accent_extracts_hue_from_opaque_color_pixels() {
        let accent = extract_tile_accent(&[0, 0, 255, 255], [30, 90, 160]);
        assert!(accent.hsv.hue_degrees < 2.0 || accent.hsv.hue_degrees > 358.0);
        assert!((accent.hsv.saturation - 0.65).abs() < 0.001);
        assert!(accent.hsv.value <= 0.38);
    }

    #[test]
    fn accent_ignores_alpha_at_or_below_threshold() {
        let ignored = extract_tile_accent(&[0, 255, 0, 200], [80, 120, 200]);
        let included = extract_tile_accent(&[0, 255, 0, 201], [80, 120, 200]);
        assert!((ignored.hsv.hue_degrees - 210.0).abs() < 12.0);
        assert!((included.hsv.hue_degrees - 120.0).abs() < 12.0);
    }

    #[test]
    fn accent_ignores_transparent_grayscale_and_near_black_pixels() {
        let pixels = [0, 0, 0, 0, 30, 30, 30, 255, 0, 0, 12, 255];
        let accent = extract_tile_accent(&pixels, [70, 140, 220]);
        assert!((accent.hsv.hue_degrees - 210.0).abs() < 6.0);
    }

    #[test]
    fn accent_wraps_hue_across_zero_degrees() {
        let mut pixels = Vec::new();
        pixels.extend_from_slice(&bgra_for_hue(354.0, 0.8, 0.7));
        pixels.extend_from_slice(&bgra_for_hue(6.0, 0.8, 0.7));
        let accent = extract_tile_accent(&pixels, [0, 180, 0]);
        assert!(
            accent.hsv.hue_degrees < 2.0 || accent.hsv.hue_degrees > 358.0,
            "hue was {}",
            accent.hsv.hue_degrees
        );
    }

    #[test]
    fn accent_chooses_dominant_local_cluster() {
        let mut pixels = Vec::new();
        for _ in 0..10 {
            pixels.extend_from_slice(&bgra_for_hue(210.0, 0.8, 0.7));
        }
        for _ in 0..3 {
            pixels.extend_from_slice(&bgra_for_hue(25.0, 0.8, 0.7));
        }
        let accent = extract_tile_accent(&pixels, [255, 0, 0]);
        assert!((accent.hsv.hue_degrees - 210.0).abs() < 12.0);
    }

    #[test]
    fn accent_fallback_handles_gray_and_clamps_channels() {
        let gray = extract_tile_accent(&[], [128, 128, 128]);
        assert!((gray.hsv.hue_degrees - 210.0).abs() < 0.01);
        let bright_red = extract_tile_accent(&[], [255, 0, 0]);
        assert!((bright_red.hsv.hue_degrees < 1.0) || (bright_red.hsv.hue_degrees > 359.0));
        assert!((bright_red.hsv.saturation - 0.75).abs() < 0.001);
        assert!((bright_red.hsv.value - 0.38).abs() < 0.001);
    }

    #[test]
    fn accent_ignores_non_four_byte_tail() {
        let mut pixels = vec![0, 255, 0, 255];
        pixels.extend_from_slice(&[1, 2, 3]);
        let accent = extract_tile_accent(&pixels, [255, 0, 0]);
        assert!((accent.hsv.hue_degrees - 120.0).abs() < 12.0);
    }

    #[test]
    fn accent_always_keeps_white_text_contrast_at_least_four_point_five() {
        for hue in (0..360).step_by(15) {
            for fallback in [[255, 255, 0], [0, 255, 0], [255, 0, 255], [255, 255, 255]] {
                let accent = extract_tile_accent(&bgra_for_hue(hue as f32, 1.0, 1.0), fallback);
                assert!(
                    contrast_ratio_with_white(accent.rgb) >= 4.5,
                    "hue {hue}: {:?}",
                    accent.rgb
                );
                assert!(accent.hsv.saturation >= 0.45 && accent.hsv.saturation <= 0.75);
                assert!(accent.hsv.value >= 0.0 && accent.hsv.value <= 0.38);
            }
        }
    }

    #[test]
    fn luminance_and_contrast_match_wcag_reference_points() {
        assert!(relative_luminance([0, 0, 0]).abs() < f32::EPSILON);
        assert!((relative_luminance([255, 255, 255]) - 1.0).abs() < 0.0001);
        assert!((contrast_ratio_with_white([0, 0, 0]) - 21.0).abs() < 0.001);
        assert!((contrast_ratio_with_white([255, 255, 255]) - 1.0).abs() < 0.001);
    }

    #[test]
    fn store_missing_returns_default_without_creating_file() {
        let dir = TempDir::new("missing");
        let store = TileBoardStore::new(dir.0.join("tiles.json"));
        let outcome = store.load().expect("load missing");
        assert_eq!(outcome.state, TileLoadState::Missing);
        assert_eq!(outcome.board, TileBoard::default());
        assert_eq!(outcome.warning, None);
        assert!(!store.path().exists());
        assert!(!TileLoadState::Missing.recovered());
    }

    #[test]
    fn store_loads_valid_board() {
        let dir = TempDir::new("loaded");
        let path = dir.0.join("tiles.json");
        let store = TileBoardStore::new(&path);
        let mut board = TileBoard::default();
        board
            .tiles
            .push(tile(TileSourceKind::File, r"C:\a.txt", TileSize::Small));
        fs::write(&path, serde_json::to_vec(&board).expect("encode")).expect("write fixture");
        let outcome = store.load().expect("load");
        assert_eq!(outcome.state, TileLoadState::Loaded);
        assert_eq!(outcome.board, board);
        assert_eq!(outcome.warning, None);
        assert!(!TileLoadState::Loaded.recovered());
    }

    #[test]
    fn store_repairs_in_memory_without_rewriting_source() {
        let dir = TempDir::new("repaired");
        let path = dir.0.join("tiles.json");
        let original = br#"{"schema_version":0,"groups":[],"tiles":[{"target":"C:\\a.txt","color_override":99}]}"#;
        fs::write(&path, original).expect("write fixture");
        let store = TileBoardStore::new(&path);
        let outcome = store.load().expect("load");
        assert_eq!(outcome.state, TileLoadState::Repaired);
        assert!(outcome.warning.is_some());
        assert_eq!(outcome.board.schema_version, CURRENT_BOARD_SCHEMA_VERSION);
        assert_eq!(outcome.board.tiles.len(), 1);
        assert_eq!(outcome.board.tiles[0].color_override, None);
        assert_eq!(fs::read(&path).expect("read source"), original);
    }

    #[test]
    fn store_preserves_corrupt_file_and_writes_backup() {
        let dir = TempDir::new("corrupt");
        let path = dir.0.join("tiles.json");
        let broken = b"{ this is not json";
        fs::write(&path, broken).expect("write fixture");
        let store = TileBoardStore::new(&path);
        assert_eq!(store.backup_path(), dir.0.join("tiles.json.bak"));
        let outcome = store.load().expect("load corrupt");
        assert_eq!(outcome.state, TileLoadState::Corrupt);
        assert_eq!(outcome.board, TileBoard::default());
        assert_eq!(
            outcome.backup_path.as_deref(),
            Some(store.backup_path().as_path())
        );
        assert_eq!(fs::read(&path).expect("source survives"), broken);
        assert_eq!(fs::read(store.backup_path()).expect("backup"), broken);
        assert!(outcome.warning.expect("warning").contains("损坏"));
    }

    #[test]
    fn store_save_creates_parent_and_round_trips_sanitized_board() {
        let dir = TempDir::new("save");
        let path = dir.0.join("nested").join("tiles.json");
        let store = TileBoardStore::new(&path);
        let mut board = TileBoard {
            schema_version: 0,
            ..TileBoard::default()
        };
        board.tiles.push(tile(
            TileSourceKind::Folder,
            r"C:\Projects",
            TileSize::Large,
        ));
        store.save(&board).expect("save");
        let decoded: TileBoard =
            serde_json::from_slice(&fs::read(&path).expect("read")).expect("decode");
        assert_eq!(decoded.schema_version, CURRENT_BOARD_SCHEMA_VERSION);
        assert_eq!(decoded.tiles[0].size, TileSize::Large);
        let entries: Vec<_> = fs::read_dir(path.parent().expect("parent"))
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("tiles.json")]);
    }

    #[test]
    fn store_save_atomically_replaces_existing_file() {
        let dir = TempDir::new("replace");
        let path = dir.0.join("tiles.json");
        fs::write(&path, b"old").expect("old file");
        let store = TileBoardStore::new(&path);
        let board = TileBoard::default();
        store.save(&board).expect("save");
        let decoded: TileBoard =
            serde_json::from_slice(&fs::read(&path).expect("read")).expect("decode");
        assert_eq!(decoded, board);
        let leftovers: Vec<_> = fs::read_dir(&dir.0)
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn load_state_recovered_flags_are_explicit() {
        assert!(!TileLoadState::Missing.recovered());
        assert!(!TileLoadState::Loaded.recovered());
        assert!(TileLoadState::Repaired.recovered());
        assert!(TileLoadState::Corrupt.recovered());
    }

    #[test]
    fn tile_folder_merge_append_extract_auto_dissolve_and_dissolve() {
        let mut board = TileBoard::default();
        board.tiles.push(tile(
            TileSourceKind::Application,
            r"C:\a.exe",
            TileSize::Medium,
        ));
        board.tiles.push(tile(
            TileSourceKind::Application,
            r"C:\b.exe",
            TileSize::Medium,
        ));
        board.tiles.push(tile(
            TileSourceKind::Application,
            r"C:\c.exe",
            TileSize::Medium,
        ));

        let folder_id = board.merge_tiles_into_folder(1, 0).expect("create folder");
        assert_eq!(board.tiles.len(), 2);
        assert_eq!(board.tiles[0].kind, TileSourceKind::TileFolder);
        assert_eq!(board.tiles[0].folder_children.len(), 2);

        // Append 3rd tile into existing folder.
        let same_id = board.merge_tiles_into_folder(1, 0).expect("append folder");
        assert_eq!(same_id, folder_id);
        assert_eq!(board.tiles.len(), 1);
        assert_eq!(board.tiles[0].folder_children.len(), 3);

        // Extract 1 child -> folder still has 2 children.
        assert!(board.extract_child_from_folder(&folder_id, 0));
        assert_eq!(board.tiles.len(), 2);
        assert_eq!(board.tiles[0].kind, TileSourceKind::TileFolder);
        assert_eq!(board.tiles[0].folder_children.len(), 2);

        // Extract 2nd child -> only 1 remains, auto-dissolves to normal tile.
        assert!(board.extract_child_from_folder(&folder_id, 0));
        assert_eq!(board.tiles.len(), 3);
        assert!(
            board
                .tiles
                .iter()
                .all(|t| t.kind != TileSourceKind::TileFolder)
        );

        // Merge again and dissolve explicitly.
        let fid = board.merge_tiles_into_folder(1, 0).expect("re-merge");
        assert!(board.dissolve_tile_folder(&fid));
        assert_eq!(board.tiles.len(), 3);
        assert!(
            board
                .tiles
                .iter()
                .all(|t| t.kind != TileSourceKind::TileFolder)
        );
    }

    #[test]
    fn tile_folder_reorder_and_positioned_extract_work() {
        let mut board = TileBoard::default();
        board.groups.push(TileGroup {
            id: "extra".to_owned(),
            title: "Extra".to_owned(),
            collapsed: false,
        });
        board.tiles.push(tile(
            TileSourceKind::Application,
            r"C:\a.exe",
            TileSize::Medium,
        ));
        board.tiles.push(tile(
            TileSourceKind::Application,
            r"C:\b.exe",
            TileSize::Medium,
        ));
        board.tiles.push(tile(
            TileSourceKind::Application,
            r"C:\c.exe",
            TileSize::Medium,
        ));

        let fid = board.merge_tiles_into_folder(1, 0).expect("merge ab");
        let _ = board.merge_tiles_into_folder(1, 0).expect("merge c");
        let ids_before: Vec<String> = board.tiles[0]
            .folder_children
            .iter()
            .map(|t| t.id.clone())
            .collect();

        // Reorder child 0 -> 2 => [1, 2, 0]
        assert!(!board.reorder_folder_child(&fid, 0, 0));
        assert!(!board.reorder_folder_child(&fid, 0, 99));
        assert!(board.reorder_folder_child(&fid, 0, 2));
        let ids_after: Vec<String> = board.tiles[0]
            .folder_children
            .iter()
            .map(|t| t.id.clone())
            .collect();
        assert_eq!(
            ids_after,
            vec![
                ids_before[1].clone(),
                ids_before[2].clone(),
                ids_before[0].clone()
            ]
        );

        // Positioned extract of child 0 preserves folder (2 remain).
        let extracted_id = board
            .extract_child_from_folder_at(&fid, 0, Some("extra"), Some(2), Some(4))
            .expect("extract positioned");
        assert_eq!(extracted_id, ids_before[1]);
        assert_eq!(board.tiles.len(), 2);
        assert_eq!(board.tiles[0].kind, TileSourceKind::TileFolder);
        assert_eq!(board.tiles[0].folder_children.len(), 2);
        let extracted = board
            .tiles
            .iter()
            .find(|t| t.id == extracted_id)
            .expect("extracted tile present");
        assert_eq!(extracted.group, "extra");
        assert_eq!((extracted.grid_col, extracted.grid_row), (Some(2), Some(4)));

        // Extracting one more child auto-unwraps the folder back into normal tiles.
        let extracted2 = board
            .extract_child_from_folder_at(&fid, 0, Some("missing-group"), Some(0), Some(1))
            .expect("extract unwrap");
        assert_eq!(board.tiles.len(), 3);
        assert!(
            board
                .tiles
                .iter()
                .all(|t| t.kind != TileSourceKind::TileFolder)
        );
        let extracted2_tile = board
            .tiles
            .iter()
            .find(|t| t.id == extracted2)
            .expect("second extracted tile");
        assert_eq!(extracted2_tile.group, board.tiles[0].group);
        assert_eq!(
            (extracted2_tile.grid_col, extracted2_tile.grid_row),
            (Some(0), Some(1))
        );
    }
}
