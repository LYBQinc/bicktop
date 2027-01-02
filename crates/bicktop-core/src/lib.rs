//! Platform-independent state, layout, persistence, and directory catalog logic.
#![forbid(unsafe_code)]

pub mod anim;
pub mod background;
pub mod browser;
pub mod collation;
pub mod color_picker;
pub mod context_menu;
pub mod folder_list;
pub mod glass_filters;
pub mod layout;
pub mod list_view;
pub mod navigation;
pub mod run_mode;
pub mod search;
pub mod settings;
pub mod size_transition;
pub mod start_app_tree;
pub mod start_pins;
pub mod system_search;
pub mod system_settings_catalog;
pub mod tile_board;
pub mod tile_folder;
pub mod tile_style;
pub mod tile_ui;
pub mod tiles;

pub use anim::{
    Easing, Keyframe, KeyframeTrack, LIVE_TILE_MAX_CONCURRENT, LIVE_TILE_TRANSITION_MS,
    LiveTileTransition, LiveTileVisual, LoopMode, RevealItem, RevealTimeline, Spring, SpringConfig,
    TILE_PRESS_OVERSHOOT, TILE_PRESS_SCALE, Timeline, TrackError, cubic_bezier,
    hover_reveal_duration_ms, hover_reveal_progress, lerp, live_tile_next_wake_delay_ms,
    live_tile_next_wake_ms, live_tile_phase_offsets, live_tile_visual, nav_control_progress,
    nav_panel_enter_offset_dip, nav_panel_enter_opacity, nav_panel_exit_offset_dip,
    nav_panel_exit_opacity, nav_power_enter_offset_dip, nav_pressed_scale, nav_view_ease,
    nav_view_enter_offset_dip, nav_view_enter_progress, nav_view_exit_opacity,
    press_rebound_duration_ms, scrollbar_opacity, smooth_scroll_is_active, smooth_scroll_step,
    smooth_scroll_step_f32, stable_live_tile_hash, tile_press_enter_scale,
    tile_press_rebound_scale, tile_press_rebound_scale_from,
};
pub use background::{
    BackgroundEffect, BackgroundFit, BackgroundSource, PixelRect, PixelSize, WallpaperPosition,
    WallpaperTransform, contrast_ratio, effective_background, ensure_automatic_contrast,
    tiled_noise_sample, wallpaper_source_coordinate, wallpaper_transform,
};
pub use browser::{BrowserError, DirectoryListing, list_directory};
pub use collation::{list_group_for_char, list_group_for_text, search_initials};
pub use color_picker::{HsvColor, hsv_to_rgb, push_recent_custom_color, rgb_to_hsv};
pub use context_menu::{
    ContextMenuModel, MENU_CHECK_COLUMN_DIP, MENU_CORNER_RADIUS_DIP, MENU_HORIZONTAL_PADDING_DIP,
    MENU_ROW_HEIGHT_DIP, MENU_SEPARATOR_HEIGHT_DIP, MENU_VERTICAL_PADDING_DIP, MENU_WIDTH_DIP,
    MenuActivation, MenuCommand, MenuEntry, MenuGeometry, MenuSafeTriangle, SUBMENU_OVERLAP_DIP,
    SUBMENU_WIDTH_DIP, SubmenuGeometry, submenu_safe_triangle,
};
pub use folder_list::{
    FOLDER_LIST_BOTTOM_PADDING_DIP, FOLDER_LIST_DETAIL_WIDTH_DIP, FOLDER_LIST_HEADER_DIP,
    FOLDER_LIST_ICON_DIP, FOLDER_LIST_ICON_INSET_DIP, FOLDER_LIST_NAME_INSET_DIP,
    FOLDER_LIST_ROW_DIP, FOLDER_LIST_SCROLLBAR_HIT_WIDTH_DIP, FOLDER_LIST_SCROLLBAR_INSET_DIP,
    FOLDER_LIST_SCROLLBAR_MIN_THUMB_DIP, FOLDER_LIST_SCROLLBAR_WIDTH_DIP,
    FOLDER_LIST_SIDE_PADDING_DIP, FolderListLayout,
};
pub use glass_filters::{
    CompiledGlassFilters, DEFAULT_IDENTITY_CURVE, GlassFilterCategory, GlassFilterKind,
    GlassFilterLayer, GlassFilterStack, MAX_GLASS_FILTER_LAYERS, WindowCornerMask,
};
pub use layout::Rect;
pub use list_view::{
    InstalledAppEntry, LIST_SORT_MODES, LetterIndexItem, ListCategory, ListEntryLayout,
    ListGroupLayout, ListSortMode, ListViewEntry, ListViewGroup, ListViewLayout, ListViewModel,
    TimeBucket, build_list_view, build_list_view_with_installed_apps, build_list_view_with_times,
    layout_list_view, time_bucket,
};
pub use navigation::{
    AccountCommand, NAV_RAIL_EXPANDED_WIDTH_DIP, PowerCommand, PowerDispatch, RailItem, RailRect,
    START_APP_TREE_WIDTH_DIP, SearchInputState, TileDefaultAction, ViewMode,
    default_action_for_kind, move_search_selection, rail_item_rect, rail_item_rects_for_config,
    select_power_command,
};
pub use run_mode::{
    AnimationRefreshMode, ContextMenuScope, CustomHotkey, LeftRailConfig, RunMode, StartAnchor,
    StartAnimation, StartHotkey, clamp_start_size,
};
pub use search::{
    SEARCH_RECENT_LIMIT, SearchBucket, SearchEntry, SearchGroup, SearchResults,
    compare_recent_times, evaluate_expression, recent_tiles, search_tiles,
};
pub use settings::{
    ANIMATION_SPEED_LIMITS, BACKGROUND_TRANSPARENCY_LIMITS, BLUR_SIGMA_LIMITS,
    CURRENT_SCHEMA_VERSION, ConfigPreset, ConfigPresetStore, DEFAULT_ANIMATION_SPEED,
    DEFAULT_AUTO_CONTRAST, DEFAULT_BACKGROUND_SOLID_COLOR, DEFAULT_BACKGROUND_TRANSPARENCY,
    DEFAULT_BLUR_SIGMA, DEFAULT_CONTEXT_MENU_ENABLED, DEFAULT_FOLLOW_SYSTEM_THEME,
    DEFAULT_GLASS_BEVEL_DIP, DEFAULT_GLASS_BLUR_SIGMA, DEFAULT_GLASS_DISPERSION,
    DEFAULT_GLASS_GLARE_INTENSITY, DEFAULT_GLASS_TINT_COLOR, DEFAULT_GLASS_TINT_OPACITY,
    DEFAULT_GROUP_GAP_DIP, DEFAULT_HIDE_TRAY_ICON, DEFAULT_HOT_CORNER_ENABLED,
    DEFAULT_HOVER_REVEAL_INTENSITY, DEFAULT_ICON_SCALE, DEFAULT_LIQUID_GLASS_RADIUS_DIP,
    DEFAULT_LIST_SORT_DESCENDING, DEFAULT_NOISE, DEFAULT_PANEL_RADIUS_DIP, DEFAULT_REDUCE_MOTION,
    DEFAULT_REFRACTION_STRENGTH, DEFAULT_SHOW_TILE_LABELS, DEFAULT_SYNC_PINNED_START_ON_LAUNCH,
    DEFAULT_TASKBAR_START_BUTTON_ENABLED, DEFAULT_THEME_COLOR, DEFAULT_TILE_DRAG_AVOIDANCE,
    DEFAULT_TILE_GAP_DIP, DEFAULT_TILE_GLASS_BEVEL_DIP, DEFAULT_TILE_GLASS_BLUR_SIGMA,
    DEFAULT_TILE_GLASS_DISPERSION, DEFAULT_TILE_GLASS_GLARE_INTENSITY,
    DEFAULT_TILE_GLASS_REFRACTION, DEFAULT_TILE_GLASS_TINT_OPACITY, DEFAULT_TILE_LIQUID_GLASS,
    DEFAULT_TILE_OPACITY, DEFAULT_TILE_SIZE, DEFAULT_TINT_COLOR, DEFAULT_TINT_OPACITY,
    DEFAULT_TRANSPARENCY_ENABLED, DEFAULT_WALLPAPER_BRIGHTNESS, DEFAULT_WALLPAPER_SATURATION,
    GLASS_BEVEL_DIP_LIMITS, GLASS_BLUR_SIGMA_LIMITS, GLASS_DISPERSION_LIMITS,
    GLASS_GLARE_INTENSITY_LIMITS, GLASS_TINT_OPACITY_LIMITS, GROUP_GAP_LIMITS,
    HOVER_REVEAL_INTENSITY_LIMITS, ICON_SCALE_LIMITS, LIQUID_GLASS_RADIUS_LIMITS, LoadOutcome,
    NOISE_LIMITS, PANEL_RADIUS_LIMITS, REFRACTION_STRENGTH_LIMITS, RgbColor, Settings,
    SettingsFieldError, SettingsStore, TILE_CORNER_RADIUS_LIMITS, TILE_GAP_LIMITS,
    TILE_GLASS_BEVEL_DIP_LIMITS, TILE_GLASS_BLUR_SIGMA_LIMITS, TILE_GLASS_DISPERSION_LIMITS,
    TILE_GLASS_GLARE_INTENSITY_LIMITS, TILE_GLASS_REFRACTION_LIMITS,
    TILE_GLASS_TINT_OPACITY_LIMITS, TILE_OPACITY_LIMITS, TILE_SCALE_LIMITS, TINT_OPACITY_LIMITS,
    TaskbarAppearance, TaskbarStartColorMode, TaskbarStartStyle, TileRevealMode,
    WALLPAPER_BRIGHTNESS_LIMITS, WALLPAPER_SATURATION_LIMITS, WindowShadowLevel, parse_hex_color,
    parse_settings_bytes,
};
pub use size_transition::{SizeTransitionState, SizeTransitionVisual};
pub use start_app_tree::{
    START_APP_FOLDER_HEIGHT_DIP, START_APP_GROUP_HEADER_HEIGHT_DIP, START_APP_ITEM_HEIGHT_DIP,
    START_APP_RECENT_ITEM_HEIGHT_DIP, StartAppGroup, StartAppItem, StartAppNode, StartAppRow,
    StartAppRowKind, build_start_app_tree, flatten_start_app_tree,
};
pub use start_pins::{
    START_PINS_GROUP_ID, START_PINS_GROUP_TITLE, StartPinSyncReport, StartPinnedItem,
    parse_start_layout, start_pin_stable_id, sync_start_pinned_tiles,
};
pub use system_search::{
    RecentSearchEntry, RecentSearchHistory, SEARCH_HISTORY_LIMIT, SysSearchAction,
    SysSearchCategory, SysSearchGroup, SysSearchItem, SysSearchKind, SysSearchResults,
    available_actions, builtin_settings_items, format_file_size, format_relative_time_zh,
    query_system_search,
};
pub use tile_board::{
    AccentColor, CURRENT_BOARD_SCHEMA_VERSION, DESKTOP_GROUP_ID, DesktopMergeReport,
    DesktopTileCandidate, GRID_MAX_COLUMNS, GRID_MIN_COLUMNS, GridPlacement, GridRect, Tile,
    TileBoard, TileBoardLoadOutcome, TileBoardStore, TileGroup, TileLoadState, TileSize,
    TileSourceKind, columns_for_width, contrast_ratio_with_white, extract_tile_accent,
    grid_width_dip, grid_width_dip_with_gap, group_column_count, group_column_count_with_gaps,
    merge_desktop_tiles, normalize_target_key, pack, pack_with_gap, relative_luminance,
    sanitize_columns, sort_board_tiles, stable_tile_id,
};
pub use tile_folder::{
    FOLDER_DETECT_LIMIT, FOLDER_SNAPSHOT_LIMIT, FolderEntry, FolderReadIssue, FolderSnapshot,
    read_folder_snapshot, sort_folder_entries, source_kind_for_path,
};
pub use tile_style::*;
pub use tile_ui::{
    DRAG_AUTOSCROLL_EDGE_DIP, DRAG_LONG_PRESS_MS, DRAG_REORDER_MS, DRAG_SETTLE_MS,
    DRAG_START_DISTANCE_DIP, DragTarget, ExpandedTileFolderBand, FOLDER_PREVIEW_LIMIT,
    GROUP_BOTTOM_GAP_DIP, GROUP_CONTENT_GAP_DIP, GROUP_HEADER_HEIGHT_DIP, GroupBand,
    GroupDragTarget, GroupedLayout, SpatialDirection, TILE_COLOR_PRESETS, TileSelection,
    TileSortMode, apply_drag_target, apply_drag_target_in_grid,
    apply_drag_target_in_grid_with_avoidance, apply_expanded_tile_folder, apply_group_drag_target,
    assign_tile_group, hit_test_placements, pack_grouped, pack_grouped_preserving_bands,
    pack_grouped_with_metrics, preset_or_accent, reorder_tile, resize_tiles, resolve_drag_target,
    resolve_free_drag_target, resolve_free_drag_target_with_options, resolve_group_drag_target,
    resolve_group_drag_target_for_board, spatial_neighbor, unpin_tile, visible_tile_indices,
    visual_tile_order,
};
pub use tiles::{TileEntry, TileKind};
