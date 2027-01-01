use std::collections::{HashMap, HashSet};
use std::env;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bicktop_core::{
    AccountCommand, ContextMenuModel, DEFAULT_TILE_SCALE, DesktopTileCandidate, FolderListLayout,
    FolderSnapshot, GridRect, GroupDragTarget, LIVE_TILE_TRANSITION_MS, ListSortMode,
    ListViewModel, LiveTileVisual, LoadOutcome, MenuActivation, MenuCommand, MenuEntry,
    MenuGeometry, MenuSafeTriangle, NAV_FLYOUT_PADDING_DIP, NAV_FLYOUT_ROW_GAP_DIP,
    NAV_PANEL_ENTER_MS, NAV_PANEL_EXIT_MS, NAV_PANEL_LAYOUT_MS, NAV_POWER_ENTER_MS,
    NAV_RAIL_EXPANDED_WIDTH_DIP, NAV_RAIL_HOVER_MS, NAV_RAIL_PRESS_MS, NAV_RAIL_WIDTH_DIP,
    NAV_SEARCH_INPUT_HEIGHT_DIP, NAV_SEARCH_RESULT_ROW_DIP, NAV_VIEW_TRANSITION_MS, PowerCommand,
    RailItem, RevealItem, RevealTimeline, RunMode, START_APP_TREE_WIDTH_DIP, SearchInputState,
    SearchResults, Settings, SettingsStore, SpatialDirection, StartAppGroup, StartAppRowKind,
    TILE_CANVAS_BOTTOM_PADDING_DIP, TILE_CANVAS_SIDE_PADDING_DIP, TILE_CANVAS_TOP_PADDING_DIP,
    TILE_COLOR_PRESETS, Tile, TileBoard, TileBoardStore, TileDefaultAction, TileLoadState,
    TileSelection, TileSize, TileSortMode, TileSourceKind, ViewMode, apply_group_drag_target,
    build_list_view, default_action_for_kind, flatten_start_app_tree, hit_test_placements,
    hover_reveal_progress, live_tile_next_wake_ms, live_tile_visual, merge_desktop_tiles,
    move_search_selection, nav_control_progress, nav_pressed_scale, resize_tiles,
    resolve_group_drag_target, scrollbar_opacity, search_tiles,
    size_transition::SizeTransitionState, smooth_scroll_is_active, submenu_safe_triangle,
    tile_press_enter_scale, unpin_tile, visible_tile_indices,
};
#[cfg(test)]
use bicktop_core::{DEFAULT_GROUP_UNITS, GROUP_COLUMN_GAP_DIP, grid_width_dip, group_column_count};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    ScreenToClient,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, SHOP_FILEPATH, SHObjectProperties, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWLP_USERDATA, GetWindowLongPtrW, HCURSOR, IDC_ARROW, IDC_HAND, IDC_SIZEALL, LoadCursorW,
    PostMessageW, SPI_GETCLIENTAREAANIMATION, SPI_GETMENUSHOWDELAY, SW_SHOWNORMAL,
    SetWindowLongPtrW, SystemParametersInfoW, WM_CLOSE,
};
use windows::core::{PCWSTR, w};

use crate::desktop::DesktopRuntime;
use crate::desktop_tiles::{classify_desktop_target, scan_desktop_candidates};
use crate::drop_target::{DropRegion, RegisteredDropTarget};
use crate::folders::{FolderReadResult, FolderReadSpec, FolderService, FolderWatchSpec};
use crate::gfx::icons::{
    IconRequestSpec, IconService, LARGE_FOLDER_ITEM_ICON_DIP, LARGE_HEADER_ICON_DIP,
    LARGE_ICON_DIP, MEDIUM_FOLDER_ITEM_ICON_DIP, MEDIUM_FOLDER_PREVIEW_COUNT, MEDIUM_ICON_DIP,
    SMALL_ICON_DIP, WIDE_ICON_DIP, icon_pixel_bucket,
};
use crate::presenter::Presenter;
use crate::ui::list_view::{
    ListViewGeometry, PixelBounds, edge_target, navigation_target,
    visible_tile_indices as visible_list_tile_indices,
};
use crate::ui::power_menu::PowerMenuGeometry;
use crate::ui::rail::RailLayout;
use crate::ui::search_flyout::{desired_panel_height_dip, layout_search_rows};

mod actions;
mod animation;
mod bootstrap;
mod context_menu;
mod drag;
mod folder_list;
mod geometry;
mod list_search;
mod navigation;
pub(crate) use navigation::copy_text_to_clipboard;
mod persistence;
mod pointer;
mod render_state;
mod scroll;
mod start_pins;
mod system_search;
pub(crate) mod tile_customize;
mod tile_folder;
mod wallpaper;

#[cfg(test)]
pub use geometry::compute_geometry;
pub use geometry::compute_geometry_for_mode;
pub(crate) use geometry::{
    client_origin_on_screen, grid_rect_contains, menu_row_at, unix_time_ms,
    work_area_metrics_in_client,
};
pub use wallpaper::{WallpaperBackground, WallpaperCache};

pub const APP_TITLE: &str = "Bicktop";
pub const WINDOW_CLASS: PCWSTR = w!("Bicktop.NativeShell");
pub const SETTINGS_DEBOUNCE_MS: u32 = 300;
const GROUP_HEADER_COLLAPSE_WIDTH_DIP: f32 = 22.0;
const GROUP_HEADER_GRIP_WIDTH_DIP: f32 = 28.0;
const FOLDER_PREFETCH_MARGIN_DIP: f32 = 180.0;
const DRAG_AUTOSCROLL_BASE_SPEED_DIP_PER_SECOND: f32 = 720.0;
const DRAG_AUTOSCROLL_MIN_FACTOR: f32 = 0.25;
const CANVAS_SCROLLBAR_WIDTH_DIP: f32 = 3.0;
const CANVAS_SCROLLBAR_HIT_WIDTH_DIP: f32 = 14.0;
const CANVAS_SCROLLBAR_MIN_THUMB_DIP: f32 = 32.0;
const SCROLLBAR_HIDDEN_IDLE_MS: u32 = bicktop_core::tile_ui::SCROLLBAR_IDLE_FADE_MS
    + bicktop_core::tile_ui::SCROLLBAR_FADE_DURATION_MS;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnimationKind {
    None,
    Startup,
    Navigation,
    StartOpen,
    StartClose,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NavPanel {
    #[default]
    Closed,
    Search,
    Power,
    Account,
}

impl NavPanel {
    #[must_use]
    pub const fn is_open(self) -> bool {
        !matches!(self, Self::Closed)
    }

    #[must_use]
    pub const fn button(self) -> Option<RailItem> {
        match self {
            Self::Power => Some(RailItem::Power),
            Self::Account => Some(RailItem::Account),
            Self::Search | Self::Closed => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShellLaunch {
    pub verb: String,
    pub file: String,
    pub parameters: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ShellFocusTarget {
    #[default]
    Canvas,
    Rail(RailItem),
    SearchInput,
    PowerRow(usize),
    AccountRow(usize),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RenameTarget {
    Tile { index: usize },
    Group { group_id: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RenameState {
    pub target: RenameTarget,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ContextMenuTarget {
    Canvas,
    Tiles {
        primary: usize,
    },
    ListTile {
        primary: usize,
    },
    Group {
        group_id: String,
    },
    FolderRow {
        tile_index: usize,
        entry_target: String,
    },
    TileFolderChild {
        folder_id: String,
        child_index: usize,
    },
    StartTreeApp {
        title: String,
        target: String,
        kind: TileSourceKind,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderRowSelection {
    pub tile_index: usize,
    pub entry_target: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FolderScrollbarDrag {
    pub tile_index: usize,
    pub grab_offset_dip: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasScrollbarDrag {
    pub grab_offset_px: f32,
}

/// Shared physical-pixel geometry for the tile canvas scrollbar. Input and
/// rendering consume this same track/thumb mapping so dragging cannot drift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanvasScrollbarGeometry {
    pub track_left: f32,
    pub track_top: f32,
    pub track_right: f32,
    pub track_bottom: f32,
    pub hit_left: f32,
    pub hit_right: f32,
    pub viewport_height_dip: f32,
    pub content_height_dip: f32,
    pub scale: f32,
}

#[must_use]
pub fn canvas_scrollbar_geometry(
    geometry: &GridGeometry,
    content_height_dip: f32,
) -> Option<CanvasScrollbarGeometry> {
    let viewport_height_dip = geometry.viewport_height_dip();
    if content_height_dip <= viewport_height_dip + 0.5 {
        return None;
    }
    let scale = geometry.scale.max(0.1);
    let half_hit = CANVAS_SCROLLBAR_HIT_WIDTH_DIP * 0.5 * scale;
    let half_track = CANVAS_SCROLLBAR_WIDTH_DIP * 0.5 * scale;
    let nominal_center = (geometry.viewport_right - 9.0 * scale)
        .max(geometry.grid_left + geometry.grid_width + half_hit);
    let center = nominal_center.min(geometry.viewport_right - 1.0);
    Some(CanvasScrollbarGeometry {
        track_left: center - half_track,
        track_top: geometry.grid_top + 2.0 * scale,
        track_right: center + half_track,
        track_bottom: (geometry.grid_bottom - 2.0 * scale).max(geometry.grid_top + 3.0 * scale),
        hit_left: center - half_hit,
        hit_right: center + half_hit,
        viewport_height_dip,
        content_height_dip,
        scale,
    })
}

pub(super) const TILE_DRAG_HOLD_MS: u32 = 200;

/// Acquires mouse capture only if this window does not already own it,
/// avoiding redundant `SetCapture` calls that trigger synchronous `WM_CAPTURECHANGED`.
pub(super) fn acquire_window_capture(hwnd: HWND) {
    if !hwnd.0.is_null() {
        // SAFETY: hwnd is live on this UI thread.
        unsafe {
            if GetCapture() != hwnd {
                let _ = SetCapture(hwnd);
            }
        }
    }
}

/// Releases mouse capture only when this window currently owns it.
pub(super) fn release_window_capture(hwnd: HWND) {
    if !hwnd.0.is_null() {
        // SAFETY: hwnd is live on this UI thread.
        unsafe {
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
        }
    }
}

#[derive(Clone, Debug)]
struct TilePressState {
    source_index: usize,
    tile_id: String,
    start_x: i32,
    start_y: i32,
    elapsed_ms: u32,
    pressed_at: Instant,
}

impl TilePressState {
    fn hold_elapsed_ms(&self) -> u32 {
        let wall_ms = self
            .pressed_at
            .elapsed()
            .as_millis()
            .min(u128::from(u32::MAX)) as u32;
        self.elapsed_ms.max(wall_ms)
    }
}

#[derive(Clone, Debug)]
struct FolderChildPressState {
    folder_id: String,
    child_index: usize,
    start_x: i32,
    start_y: i32,
    elapsed_ms: u32,
    pressed_at: Instant,
}

impl FolderChildPressState {
    fn hold_elapsed_ms(&self) -> u32 {
        let wall_ms = self
            .pressed_at
            .elapsed()
            .as_millis()
            .min(u128::from(u32::MAX)) as u32;
        self.elapsed_ms.max(wall_ms)
    }
}

#[derive(Clone, Debug)]
pub struct ActiveFolderChildDrag {
    pub folder_id: String,
    pub source_child_index: usize,
    pub pointer_content_dip: (f32, f32),
    pub grab_offset_dip: (f32, f32),
    pub size_dip: (f32, f32),
    pub drop_slot_index: Option<usize>,
}

#[derive(Clone, Debug)]
struct StartTreePressState {
    title: String,
    target: String,
    kind: TileSourceKind,
    start_x: i32,
    start_y: i32,
}

#[derive(Clone, Debug)]
pub struct ActiveStartTreeDrag {
    pub title: String,
    pub target: String,
    pub kind: TileSourceKind,
    pub pointer_x: i32,
    pub pointer_y: i32,
    pub over_canvas: bool,
    pub drop_preview_rect_dip: Option<GridRect>,
    pub target_group_id: Option<String>,
    pub target_col: Option<u16>,
    pub target_row: Option<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TileReboundState {
    pub tile_id: String,
    pub elapsed_ms: u32,
    pub duration_ms: u32,
    pub start_scale: f32,
}

#[derive(Clone, Debug)]
pub struct TileRevealState {
    timeline: RevealTimeline,
    elapsed_ms: u32,
    order: HashMap<String, usize>,
}

impl Default for TileRevealState {
    fn default() -> Self {
        Self::new(&[], 0.0)
    }
}

/// Live tile-drag state shared with the renderer. Coordinates ending in
/// `viewport` are relative to the tile viewport; the insertion target adds
/// the current scroll internally so the resolved destination stays stable
/// while edge auto-scroll moves content under the pointer.
#[derive(Clone, Debug)]
pub struct ActiveTileDrag {
    pub source_index: usize,
    pub source_tile_id: String,
    pub pointer_viewport_dip: (f32, f32),
    pub grab_offset_dip: (f32, f32),
    pub size_dip: (f32, f32),
    pub target: Option<bicktop_core::DragTarget>,
    pub previous_target: Option<bicktop_core::DragTarget>,
    pub reorder_elapsed_ms: u32,
    pub reorder_duration_ms: u32,
    pub autoscroll_speed_dip_per_second: f32,
    pub ctrl_merge: bool,
}

impl ActiveTileDrag {
    #[must_use]
    pub fn floating_viewport_origin_dip(&self) -> (f32, f32) {
        (
            self.pointer_viewport_dip.0 - self.grab_offset_dip.0,
            self.pointer_viewport_dip.1 - self.grab_offset_dip.1,
        )
    }

    #[must_use]
    pub fn reorder_progress(&self) -> f32 {
        if self.reorder_duration_ms == 0 {
            return 1.0;
        }
        (self.reorder_elapsed_ms as f32 / self.reorder_duration_ms as f32).clamp(0.0, 1.0)
    }
}

/// Live whole-group drag state shared with the renderer. The source uses its
/// stable group ID so column reordering cannot corrupt the active drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveTileResize {
    pub tile_index: usize,
    pub origin_dip: (f32, f32),
    pub initial_size: TileSize,
    pub preview_size: TileSize,
    pub max_cols: u8,
}

#[derive(Clone, Debug)]
pub struct ActiveGroupDrag {
    pub source_group_id: String,
    pub pointer_viewport_dip: (f32, f32),
    pub target: Option<GroupDragTarget>,
}

/// Short snap-back or drop-settle transition. The renderer resolves the
/// destination from the stable tile ID, while the source origin is stored in
/// absolute packed-canvas coordinates so viewport scrolling does not alter it.
#[derive(Clone, Debug)]
pub struct TileDragSettle {
    pub tile_id: String,
    pub from_origin_absolute_dip: (f32, f32),
    pub elapsed_ms: u32,
    pub duration_ms: u32,
}

impl TileDragSettle {
    #[must_use]
    pub fn progress(&self) -> f32 {
        if self.duration_ms == 0 {
            return 1.0;
        }
        (self.elapsed_ms as f32 / self.duration_ms as f32).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ListToolbarControl {
    Sort,
    Order,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FolderRowHover {
    tile_index: usize,
    row: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingContextHover {
    pub next_root: Option<usize>,
    pub point_dip: (f32, f32),
    pub due: Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenuState {
    pub model: ContextMenuModel,
    pub anchor_dip: (f32, f32),
    pub target: ContextMenuTarget,
    pub pending_hover: Option<PendingContextHover>,
    pub safe_triangle: Option<MenuSafeTriangle>,
    pub last_pointer_dip: Option<(f32, f32)>,
    pub submenu_leave_started_at: Option<Instant>,
    pub age_ms: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveMarqueeSelect {
    pub start_dip: (f32, f32),
    pub current_dip: (f32, f32),
    pub additive: bool,
    pub base_selection: HashSet<usize>,
}

impl ActiveMarqueeSelect {
    #[must_use]
    pub fn content_rect(&self) -> GridRect {
        let left = self.start_dip.0.min(self.current_dip.0);
        let right = self.start_dip.0.max(self.current_dip.0);
        let top = self.start_dip.1.min(self.current_dip.1);
        let bottom = self.start_dip.1.max(self.current_dip.1);
        GridRect {
            x: left,
            y: top,
            width: (right - left).max(0.0),
            height: (bottom - top).max(0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ContextMenuHit {
    RootRow(usize),
    RootInside,
    SubmenuRow(usize),
    SubmenuInside,
    Outside,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GroupHeaderHit {
    Collapse(usize),
    Rename(usize),
    Drag(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridGeometry {
    pub viewport_left: f32,
    pub viewport_right: f32,
    pub grid_left: f32,
    pub grid_width: f32,
    pub grid_top: f32,
    pub grid_bottom: f32,
    /// Number of grid units in each group (4..=12).
    pub columns: u16,
    /// Effective DIP-to-pixel scale for tile layout (DPI scale × tile_scale).
    pub scale: f32,
    /// Canvas width in layout DIPs, used to choose waterfall columns.
    pub canvas_width_dip: f32,
    /// Configurable gap between grid units in DIPs.
    pub tile_gap_dip: f32,
    /// Configurable gap between group columns in DIPs.
    pub group_gap_dip: f32,
}

#[derive(Clone, Debug)]
pub struct UiGeometry {
    pub scale: f32,
    pub grid: GridGeometry,
    pub rail_layout: RailLayout,
    pub rail: windows::Win32::Foundation::RECT,
    pub start_app_tree_bounds: Option<windows::Win32::Foundation::RECT>,
    pub power_button: windows::Win32::Foundation::RECT,
    #[allow(dead_code)]
    pub account_button: windows::Win32::Foundation::RECT,
    pub search_panel: windows::Win32::Foundation::RECT,
    pub power_menu: PowerMenuGeometry,
    pub power_panel: windows::Win32::Foundation::RECT,
    pub account_menu: crate::ui::power_menu::AccountMenuGeometry,
    pub account_panel: windows::Win32::Foundation::RECT,
    pub list_bounds: windows::Win32::Foundation::RECT,
    pub work_area_bottom: i32,
    pub work_area_height: i32,
}

pub struct App {
    pub hwnd: HWND,
    pub store: SettingsStore,
    pub tile_store: TileBoardStore,
    pub tile_board: TileBoard,
    pub tile_load_state: TileLoadState,
    pub selection: TileSelection,
    pub hovered: Option<usize>,
    pub hovered_group_header: Option<usize>,
    pressed: Option<TilePressState>,
    pressed_folder_child: Option<FolderChildPressState>,
    pub active_folder_child_drag: Option<ActiveFolderChildDrag>,
    pressed_start_tree_drag: Option<StartTreePressState>,
    pub active_start_tree_drag: Option<ActiveStartTreeDrag>,
    pub active_tile_drag: Option<ActiveTileDrag>,
    pub active_tile_resize: Option<ActiveTileResize>,
    pub active_group_drag: Option<ActiveGroupDrag>,
    pending_group_drag: Option<(usize, i32, i32)>,
    pub active_marquee: Option<ActiveMarqueeSelect>,
    pending_marquee: Option<(i32, i32, bool)>,
    pub tile_drag_settle: Option<TileDragSettle>,
    pub size_transition: Option<SizeTransitionState>,
    pub folder_list_scroll: HashMap<String, f32>,
    pub selected_folder_row: Option<FolderRowSelection>,
    hovered_folder_row: Option<FolderRowHover>,
    dragging_folder_scrollbar: Option<FolderScrollbarDrag>,
    pub folder_snapshots: HashMap<String, FolderSnapshot>,
    folder_read_revisions: HashMap<String, u64>,
    folder_service: FolderService,
    pub settings: Settings,
    pub run_mode: RunMode,
    pub launch_mode_override: Option<RunMode>,
    pub bottom_mode: bool,
    pub desktop: DesktopRuntime,
    pub pointer_x: i32,
    pub pointer_y: i32,
    pub scroll_dip: f32,
    pub dragging_canvas_scrollbar: Option<CanvasScrollbarDrag>,
    pub scale: f32,
    pub width: i32,
    pub height: i32,
    pub work_area_bottom: i32,
    pub work_area_height: i32,
    pub status_text: String,
    pub status_is_error: bool,
    pub status_opacity: f32,
    status_started_at: Option<Instant>,
    status_seen_text: String,
    pub animation_kind: AnimationKind,
    pub animation_elapsed_ms: u32,
    pub animation_duration_ms: u32,
    pub animation_elapsed_secs: f64,
    pub animation_duration_secs: f64,
    pub timer_animation_running: bool,
    pub system_animations_enabled: bool,
    pub tile_reveal: TileRevealState,
    pub hover_elapsed_ms: u32,
    pub hover_visual_tile: Option<usize>,
    pub hover_outgoing_tile: Option<usize>,
    pub hover_outgoing_elapsed_ms: u32,
    pub hover_outgoing_start_opacity: f32,
    pub start_hide_delay_elapsed_ms: Option<u32>,
    pub rebound: Option<TileReboundState>,
    pub scroll_target_dip: f32,
    pub folder_list_scroll_targets: HashMap<String, f32>,
    pub live_clock_ms: u64,
    pub live_tile_phases: HashMap<String, Option<u32>>,
    pub scrollbar_idle_ms: u32,
    canvas_scrollbar_had_overflow: bool,
    pub canvas_scrollbar_hovered: bool,
    pub folder_scrollbar_hovered_key: Option<String>,
    pub folder_scrollbar_idle_ms: HashMap<String, u32>,
    last_raw_clock_update: Option<Instant>,
    pub(crate) raw_clock_remainder_secs: f64,
    pub icons: IconService,
    pub wallpaper: WallpaperCache,
    pub settings_pending: bool,
    pub tiles_pending: bool,
    pub undo_stack: Vec<TileBoard>,
    pub redo_stack: Vec<TileBoard>,
    pub drop_region: Arc<DropRegion>,
    pub drop_target: Option<RegisteredDropTarget>,
    pub rename_state: Option<RenameState>,
    pub context_menu: Option<ContextMenuState>,
    pub closing_context_menu: Option<ContextMenuState>,
    pub context_menu_exit_elapsed_ms: u32,
    pub context_menu_pointer_consumed: bool,
    pub nav_panel: NavPanel,
    pub hovered_rail_item: Option<RailItem>,
    pub keyboard_focus_visible: bool,
    pub view_mode: ViewMode,
    pub previous_view: Option<ViewMode>,
    pub view_transition_elapsed_ms: u32,
    pub view_transition_duration_ms: u32,
    pub view_transition_old_opacity: f32,
    pub closing_nav_panel: Option<NavPanel>,
    pub nav_hover_elapsed_ms: u32,
    pub nav_hover_visual_item: Option<RailItem>,
    pub nav_hover_outgoing_item: Option<RailItem>,
    pub nav_hover_outgoing_elapsed_ms: u32,
    pub nav_hover_outgoing_start_opacity: f32,
    pub nav_press_elapsed_ms: u32,
    pub nav_press_visual_item: Option<RailItem>,
    pub nav_press_outgoing_item: Option<RailItem>,
    pub nav_press_outgoing_elapsed_ms: u32,
    pub nav_press_outgoing_start_opacity: f32,
    pub nav_press_outgoing_start_scale: f32,
    pub nav_panel_elapsed_ms: u32,
    pub nav_panel_duration_ms: u32,
    pub pressed_rail_item: Option<RailItem>,
    pub search_input: SearchInputState,
    pub search_results: SearchResults,
    pub search_selection: Option<usize>,
    pub search_scroll_dip: f32,
    pub search_service: crate::search_service::SearchService,
    pub sys_search_history: bicktop_core::RecentSearchHistory,
    pub sys_search_category: bicktop_core::SysSearchCategory,
    pub sys_search_results: bicktop_core::SysSearchResults,
    pub sys_search_selected: Option<usize>,
    pub sys_search_hovered_row: Option<usize>,
    pub sys_search_hover_category: Option<bicktop_core::SysSearchCategory>,
    pub sys_search_hover_clear_query: bool,
    pub sys_search_hover_clear_history: bool,
    pub sys_search_hover_open: bool,
    pub sys_search_hover_options: bool,
    pub sys_search_menu_open: bool,
    pub sys_search_menu_anchor: Option<(f32, f32)>,
    pub sys_search_menu_hovered: Option<usize>,
    pub sys_search_scroll_dip: f32,
    pub search_panel_height_dip: f32,
    pub search_panel_height_target_dip: f32,
    pub search_panel_height_from_dip: f32,
    pub search_panel_height_elapsed_ms: u32,
    pub search_panel_height_duration_ms: u32,
    pub hovered_search_row: Option<usize>,
    pub pressed_search_row: Option<usize>,
    pub power_selection: usize,
    pub hovered_power_row: Option<usize>,
    pub pressed_power_row: Option<usize>,
    pub account_selection: usize,
    pub hovered_account_row: Option<usize>,
    pub pressed_account_row: Option<usize>,
    pub rail_hover_dwell_ms: u32,
    pub rail_expand_progress: f32,
    pub rail_expanded_target: bool,
    pub start_app_tree: Vec<StartAppGroup>,
    pub start_tree_expanded_folders: HashSet<String>,
    pub start_tree_scroll_dip: f32,
    pub start_tree_scroll_target_dip: f32,
    pub hovered_start_tree_row: Option<usize>,
    pub pressed_start_tree_row: Option<usize>,
    pub start_tree_hovered: bool,
    pub start_tree_scrollbar_opacity: f32,
    pub start_tree_hover_visual_row: Option<usize>,
    pub start_tree_hover_elapsed_ms: u32,
    pub start_tree_hover_outgoing_row: Option<usize>,
    pub start_tree_hover_outgoing_elapsed_ms: u32,
    pub start_tree_hover_outgoing_start_opacity: f32,
    pub start_tree_service: crate::start_app_tree::StartAppTreeService,
    pub list_model: ListViewModel,
    pub installed_apps: Vec<bicktop_core::InstalledAppEntry>,
    pub list_sort_open: bool,
    pub hovered_list_control: Option<ListToolbarControl>,
    pub pressed_list_control: Option<ListToolbarControl>,
    pub hovered_letter_index: Option<usize>,
    pub hovered_list_header: Option<usize>,
    pub list_scroll_dip: f32,
    pub list_scroll_target_dip: f32,
    pub hovered_list_tile: Option<usize>,
    pub pressed_list_tile: Option<usize>,
    pub letter_index_open: bool,
    pub shell_focus_target: ShellFocusTarget,
    pub last_shell_launch: Option<ShellLaunch>,
    pub settings_open_requested: bool,
    pub start_hide_requested: bool,
    pub windows_search_pending: bool,
    pub tile_color_session: Option<Vec<TileColorBackup>>,
    pub tile_icon_session: Option<Vec<TileIconBackup>>,
    pub ime_composition: String,
    pub import_mode: bool,
    pub expanded_tile_folder: Option<String>,
    pub tile_folder_expand_elapsed_ms: u32,
    pub tile_folder_expand_duration_ms: u32,
    pending_high_surrogate: Option<u16>,
    pub(crate) motion_surface_clean: bool,
    pub start_window_insets: (i32, i32, i32, i32),
    pub compositor_motion_active: bool,
    pub compositor_motion_generation: usize,
    pub window_presenter: Option<Presenter>,
}

#[must_use]
pub fn point_in_rect(rect: &windows::Win32::Foundation::RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

fn decode_utf16_unit(pending_high: &mut Option<u16>, unit: u16) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) {
        *pending_high = Some(unit);
        return None;
    }
    if (0xDC00..=0xDFFF).contains(&unit) {
        let high = pending_high.take()?;
        let scalar = 0x1_0000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(unit) - 0xDC00);
        return char::from_u32(scalar);
    }
    *pending_high = None;
    char::from_u32(u32::from(unit))
}

fn backspace_rename_text(pending_high: &mut Option<u16>, text: &mut String) -> bool {
    if pending_high.take().is_some() {
        return true;
    }
    text.pop().is_some()
}

#[must_use]
pub fn settings_path() -> PathBuf {
    crate::config_dir::active_config_dir().join("settings.json")
}

#[must_use]
pub fn tiles_path() -> PathBuf {
    settings_path().with_file_name("tiles.json")
}

mod menus;
use menus::*;

fn widen(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

// SAFETY: The caller guarantees `app` remains live while installed and passes
// the window handle that owns the user-data slot.
pub unsafe fn install_app_pointer(hwnd: HWND, app: *mut App) {
    // SAFETY: The caller upholds the live-pointer lifetime contract.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app as isize);
    }
}

/// Fetch the application pointer installed by `install_app_pointer`.
// SAFETY: The caller ensures the window and user-data slot are live.
pub unsafe fn app_pointer(hwnd: HWND) -> Option<*mut App> {
    // SAFETY: The caller upholds the live-pointer lifetime contract.
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut App;
    (!raw.is_null()).then_some(raw)
}

pub fn class_cursors() -> (HCURSOR, HCURSOR, HCURSOR) {
    // SAFETY: Standard cursor identifiers are process-global constants and
    // returned shared handles remain valid for the process lifetime.
    unsafe {
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let hand = LoadCursorW(None, IDC_HAND).unwrap_or(arrow);
        let sizeall = LoadCursorW(None, IDC_SIZEALL).unwrap_or(arrow);
        (arrow, hand, sizeall)
    }
}

fn folder_snapshot_key(path: &Path) -> String {
    let mut key = path.to_string_lossy().replace('/', "\\");
    while key.len() > 3 && key.ends_with('\\') {
        key.pop();
    }
    key.to_lowercase()
}

fn shell_actions_disabled() -> bool {
    env::var("BICKTOP_DISABLE_SHELL_ACTIONS").is_ok_and(|value| value == "1")
}

pub type TileColorBackup = (String, Option<u8>, Option<bicktop_core::RgbColor>);
pub type TileIconBackup = (String, Option<u16>, i8, i8);

pub(super) fn system_menu_show_delay_ms() -> u32 {
    let mut delay = 400_u32;
    // SAFETY: `delay` is a valid writable UINT for SPI_GETMENUSHOWDELAY.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETMENUSHOWDELAY,
            0,
            Some((&mut delay as *mut u32).cast()),
            Default::default(),
        )
    };
    if result.is_ok() { delay } else { 400 }
}
pub(crate) fn system_animations_enabled() -> bool {
    let mut enabled = windows::core::BOOL(1);
    // SAFETY: `enabled` is a valid BOOL output pointer for this query; a
    // failed query is treated as animations disabled rather than unsafe state.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut windows::core::BOOL).cast()),
            Default::default(),
        )
    };
    result.is_ok() && enabled.as_bool()
}

fn grouped_rect_map(
    board: &TileBoard,
    layout: &bicktop_core::GroupedLayout,
) -> HashMap<String, GridRect> {
    layout
        .placements
        .iter()
        .filter_map(|placement| {
            board
                .tiles
                .get(placement.tile_index)
                .map(|tile| (tile.id.clone(), placement.rect))
        })
        .collect()
}
#[cfg(test)]
mod tests;
