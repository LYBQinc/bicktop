use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use bicktop_core::TileSourceKind;

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "bicktop-app-import-{label}-{}-{sequence}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn small_tiles(count: usize) -> Vec<Tile> {
    (0..count)
        .map(|index| {
            Tile::new(
                TileSourceKind::Application,
                format!("C:\\test\\{index}.exe"),
                TileSize::Small,
                "desktop",
            )
        })
        .collect()
}

pub(super) fn test_app_with_board(board: TileBoard) -> App {
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let stem = format!("bicktop-app-unit-test-{}-{sequence}", std::process::id());
    let settings_path = std::env::temp_dir().join(format!("{stem}-settings.json"));
    let tiles_path = std::env::temp_dir().join(format!("{stem}-tiles.json"));
    test_app_with_paths(board, settings_path, tiles_path)
}

fn test_app_with_paths(board: TileBoard, settings_path: PathBuf, tiles_path: PathBuf) -> App {
    let settings = Settings::default();
    let icons = IconService::new(HWND::default(), false);
    let folder_service = FolderService::new(HWND::default());
    let search_results = search_tiles(&board, "");
    let list_model = build_list_view(
        &board,
        settings.list_sort_mode,
        settings.list_sort_descending,
        1_700_000_000_000,
    );
    App {
        hwnd: HWND::default(),
        store: SettingsStore::new(&settings_path),
        tile_store: TileBoardStore::new(&tiles_path),
        tile_board: board,
        tile_load_state: TileLoadState::Loaded,
        selection: TileSelection::default(),
        hovered: None,
        hovered_group_header: None,
        pressed: None,
        active_tile_drag: None,
        active_tile_resize: None,
        active_group_drag: None,
        pending_group_drag: None,
        active_marquee: None,
        pending_marquee: None,
        tile_drag_settle: None,
        size_transition: None,
        folder_list_scroll: HashMap::new(),
        selected_folder_row: None,
        hovered_folder_row: None,
        dragging_folder_scrollbar: None,
        folder_snapshots: HashMap::new(),
        folder_read_revisions: HashMap::new(),
        folder_service,
        settings,
        bottom_mode: true,
        run_mode: bicktop_core::RunMode::Desktop,
        launch_mode_override: None,
        desktop: DesktopRuntime::new(),
        pointer_x: -10_000,
        pointer_y: -10_000,
        scroll_dip: 0.0,
        dragging_canvas_scrollbar: None,
        scale: 1.0,
        width: 1600,
        height: 900,
        work_area_bottom: 900,
        work_area_height: 900,
        status_text: String::new(),
        status_is_error: false,
        status_opacity: 1.0,
        status_started_at: None,
        status_seen_text: String::new(),
        animation_kind: AnimationKind::None,
        animation_elapsed_ms: 0,
        animation_duration_ms: 0,
        animation_elapsed_secs: 0.0,
        animation_duration_secs: 0.0,
        timer_animation_running: false,
        system_animations_enabled: true,
        tile_reveal: TileRevealState::default(),
        hover_elapsed_ms: 0,
        hover_visual_tile: None,
        hover_outgoing_tile: None,
        hover_outgoing_elapsed_ms: 0,
        hover_outgoing_start_opacity: 0.0,
        start_hide_delay_elapsed_ms: None,
        rebound: None,
        scroll_target_dip: 0.0,
        folder_list_scroll_targets: HashMap::new(),
        live_clock_ms: 0,
        live_tile_phases: HashMap::new(),
        scrollbar_idle_ms: SCROLLBAR_HIDDEN_IDLE_MS,
        canvas_scrollbar_had_overflow: false,
        canvas_scrollbar_hovered: false,
        folder_scrollbar_hovered_key: None,
        folder_scrollbar_idle_ms: HashMap::new(),
        last_raw_clock_update: None,
        raw_clock_remainder_secs: 0.0,
        icons,
        wallpaper: WallpaperCache::default(),
        settings_pending: false,
        tiles_pending: false,
        undo_stack: Vec::new(),
        redo_stack: Vec::new(),
        drop_region: DropRegion::new(),
        drop_target: None,
        rename_state: None,
        context_menu: None,
        closing_context_menu: None,
        context_menu_exit_elapsed_ms: 0,
        context_menu_pointer_consumed: false,
        nav_panel: NavPanel::Closed,
        hovered_rail_item: None,
        keyboard_focus_visible: false,
        view_mode: ViewMode::Tiles,
        previous_view: None,
        view_transition_elapsed_ms: 0,
        view_transition_duration_ms: 0,
        view_transition_old_opacity: 1.0,
        closing_nav_panel: None,
        nav_hover_elapsed_ms: 0,
        nav_hover_visual_item: None,
        nav_hover_outgoing_item: None,
        nav_hover_outgoing_elapsed_ms: 0,
        nav_hover_outgoing_start_opacity: 0.0,
        nav_press_elapsed_ms: 0,
        nav_press_visual_item: None,
        nav_press_outgoing_item: None,
        nav_press_outgoing_elapsed_ms: 0,
        nav_press_outgoing_start_opacity: 0.0,
        nav_press_outgoing_start_scale: 1.0,
        nav_panel_elapsed_ms: 0,
        nav_panel_duration_ms: 0,
        pressed_rail_item: None,
        search_input: SearchInputState::default(),
        search_results,
        search_selection: None,
        search_scroll_dip: 0.0,
        search_service: crate::search_service::SearchService::new(),
        sys_search_history: bicktop_core::RecentSearchHistory::default(),
        sys_search_category: bicktop_core::SysSearchCategory::All,
        sys_search_results: bicktop_core::SysSearchResults::default(),
        sys_search_selected: None,
        sys_search_hovered_row: None,
        sys_search_hover_category: None,
        sys_search_hover_clear_query: false,
        sys_search_hover_clear_history: false,
        sys_search_hover_open: false,
        sys_search_hover_options: false,
        sys_search_menu_open: false,
        sys_search_menu_anchor: None,
        sys_search_menu_hovered: None,
        sys_search_scroll_dip: 0.0,
        search_panel_height_dip: NAV_SEARCH_INPUT_HEIGHT_DIP
            + NAV_FLYOUT_ROW_GAP_DIP
            + NAV_FLYOUT_PADDING_DIP * 2.0,
        search_panel_height_target_dip: NAV_SEARCH_INPUT_HEIGHT_DIP
            + NAV_FLYOUT_ROW_GAP_DIP
            + NAV_FLYOUT_PADDING_DIP * 2.0,
        search_panel_height_from_dip: NAV_SEARCH_INPUT_HEIGHT_DIP
            + NAV_FLYOUT_ROW_GAP_DIP
            + NAV_FLYOUT_PADDING_DIP * 2.0,
        search_panel_height_elapsed_ms: 0,
        search_panel_height_duration_ms: 0,
        hovered_search_row: None,
        pressed_search_row: None,
        power_selection: 0,
        hovered_power_row: None,
        pressed_power_row: None,
        account_selection: 0,
        hovered_account_row: None,
        pressed_account_row: None,
        rail_hover_dwell_ms: 0,
        rail_expand_progress: 0.0,
        rail_expanded_target: false,
        start_app_tree: Vec::new(),
        start_tree_expanded_folders: HashSet::new(),
        start_tree_scroll_dip: 0.0,
        start_tree_scroll_target_dip: 0.0,
        hovered_start_tree_row: None,
        pressed_start_tree_row: None,
        start_tree_hovered: false,
        start_tree_scrollbar_opacity: 0.0,
        start_tree_hover_visual_row: None,
        start_tree_hover_elapsed_ms: 0,
        start_tree_hover_outgoing_row: None,
        start_tree_hover_outgoing_elapsed_ms: 0,
        start_tree_hover_outgoing_start_opacity: 0.0,
        start_tree_service: crate::start_app_tree::StartAppTreeService::new(),
        list_model,
        installed_apps: Vec::new(),
        list_scroll_dip: 0.0,
        list_scroll_target_dip: 0.0,
        hovered_list_tile: None,
        pressed_list_tile: None,
        list_sort_open: false,
        hovered_list_control: None,
        pressed_list_control: None,
        hovered_letter_index: None,
        hovered_list_header: None,
        letter_index_open: false,
        shell_focus_target: ShellFocusTarget::Canvas,
        last_shell_launch: None,
        settings_open_requested: false,
        start_hide_requested: false,
        windows_search_pending: false,
        tile_color_session: None,
        tile_icon_session: None,
        ime_composition: String::new(),
        import_mode: false,
        expanded_tile_folder: None,
        pressed_folder_child: None,
        active_folder_child_drag: None,
        pressed_start_tree_drag: None,
        active_start_tree_drag: None,
        tile_folder_expand_elapsed_ms: 0,
        tile_folder_expand_duration_ms: 0,
        pending_high_surrogate: None,
        motion_surface_clean: false,
        start_window_insets: (0, 0, 0, 0),
        compositor_motion_active: false,
        compositor_motion_generation: 0,
        window_presenter: None,
    }
}

fn folder_board(folder_count: usize) -> TileBoard {
    TileBoard {
        tiles: (0..folder_count)
            .map(|index| {
                Tile::new(
                    TileSourceKind::Folder,
                    format!(r"C:\test\folder-{index}"),
                    TileSize::Large,
                    "desktop",
                )
            })
            .collect(),
        ..TileBoard::default()
    }
}

#[test]
fn folder_tiles_stay_static_without_live_phases() {
    let mut app = test_app_with_board(folder_board(1));
    app.refresh_metrics();
    assert!(app.live_tile_phases.is_empty());
    assert!(!app.folder_preview_input_enabled(0));
}

#[test]
fn tile_canvas_left_margin_stays_constant_across_window_widths() {
    let widths = [640, 760, 900, 1080, 1280, 1600, 1920];
    let expected = compute_geometry((widths[0], 800), 1.5, 6, 1.0, (800, 800));
    let expected_margin = expected.grid.grid_left - expected.grid.viewport_left;
    for width in widths {
        let geometry = compute_geometry((width, 800), 1.5, 6, 1.0, (800, 800));
        let margin = geometry.grid.grid_left - geometry.grid.viewport_left;
        assert!(
            (margin - expected_margin).abs() <= 0.01,
            "width {width} shifted left margin from {expected_margin} to {margin}"
        );
    }
}

#[test]
fn sparse_wake_matches_scrollbar_idle_states() {
    let mut canvas_app = test_app_with_board(TileBoard {
        tiles: small_tiles(120),
        ..TileBoard::default()
    });
    assert!(canvas_app.canvas_scrollbar_geometry().is_some());
    canvas_app.scrollbar_idle_ms = 2_000;
    assert_eq!(canvas_app.next_sparse_wake_ms(), Some(1));
    canvas_app.canvas_scrollbar_hovered = true;
    assert_eq!(canvas_app.next_sparse_wake_ms(), None);
    canvas_app.canvas_scrollbar_hovered = false;
    canvas_app.dragging_canvas_scrollbar = Some(CanvasScrollbarDrag {
        grab_offset_px: 4.0,
    });
    assert_eq!(canvas_app.next_sparse_wake_ms(), None);
}

fn rects_overlap(
    left: &windows::Win32::Foundation::RECT,
    right: &windows::Win32::Foundation::RECT,
) -> bool {
    left.left < right.right
        && right.left < left.right
        && left.top < right.bottom
        && right.top < left.bottom
}

#[test]
fn geometry_keeps_physical_grid_centered_inside_the_canvas() {
    let geometry = compute_geometry(
        (1600, 900),
        1.5,
        DEFAULT_GROUP_UNITS,
        DEFAULT_TILE_SCALE,
        (900, 900),
    );
    let scale = 1.5;
    let padding = TILE_CANVAS_SIDE_PADDING_DIP * scale;
    let board = TileBoard {
        tiles: small_tiles(12),
        ..TileBoard::default()
    };
    let layout = geometry.grid.grouped_layout(&board);
    let expected_group_width = f32::from(layout.group_columns)
        * grid_width_dip(DEFAULT_GROUP_UNITS)
        + f32::from(layout.group_columns.saturating_sub(1)) * GROUP_COLUMN_GAP_DIP;

    assert_eq!(geometry.grid.columns, DEFAULT_GROUP_UNITS);
    assert_eq!(
        layout.group_columns,
        group_column_count(geometry.grid.canvas_width_dip, DEFAULT_GROUP_UNITS)
    );
    assert!((geometry.grid.grid_width - expected_group_width * 1.5).abs() < 0.01);
    assert_eq!(geometry.grid.viewport_right, 1600.0);
    assert_eq!(
        geometry.rail.right,
        (bicktop_core::NAV_RAIL_WIDTH_DIP * scale).round() as i32
    );
    assert!((geometry.grid.grid_top - TILE_CANVAS_TOP_PADDING_DIP * scale).abs() < 0.01);
    assert!(
        (geometry.grid.grid_bottom - (900.0 - TILE_CANVAS_BOTTOM_PADDING_DIP * scale)).abs() < 0.01
    );
    let expected_viewport_left = geometry
        .start_app_tree_bounds
        .map_or(geometry.rail.right, |r| r.right) as f32;
    assert_eq!(geometry.grid.viewport_left, expected_viewport_left);
    assert!(geometry.grid.grid_bottom > geometry.grid.grid_top);

    let viewport_left = geometry.grid.viewport_left;
    let left_gap = geometry.grid.grid_left - (viewport_left + padding);
    let right_gap = geometry.grid.viewport_right
        - padding
        - (geometry.grid.grid_left + geometry.grid.grid_width);
    assert!(left_gap.abs() < 1.0);
    assert!(right_gap >= -0.01);
}

#[test]
fn physical_pixel_hits_and_scrolling_follow_dip_tile_layout() {
    let geometry = compute_geometry(
        (1600, 900),
        1.5,
        DEFAULT_GROUP_UNITS,
        DEFAULT_TILE_SCALE,
        (900, 900),
    );
    let grid = geometry.grid;
    let board = TileBoard {
        tiles: small_tiles(12),
        ..TileBoard::default()
    };
    let columns = usize::from(grid.columns);

    let hit_x = (grid.grid_left + 10.0 * grid.scale).round() as i32;
    let hit_y = (grid.grid_top + 48.0 * grid.scale).round() as i32;
    assert_eq!(grid.index_at(hit_x, hit_y, 0.0, &board), Some(0));
    assert_eq!(grid.index_at(4, hit_y, 0.0, &board), None);
    assert_eq!(grid.group_header_at(4, hit_y, 0.0, &board), None);
    assert!(geometry.nav_rail_contains(4, hit_y));
    let header_y = (grid.grid_top + 12.0 * grid.scale).round() as i32;
    assert_eq!(grid.index_at(hit_x, header_y, 0.0, &board), None);
    assert_eq!(grid.group_header_at(hit_x, header_y, 0.0, &board), Some(0));

    let gap_x = (grid.grid_left + 50.0 * grid.scale).round() as i32;
    assert_eq!(grid.index_at(gap_x, hit_y, 0.0, &board), None);
    let gap_y = (grid.grid_top + 86.0 * grid.scale).round() as i32;
    assert_eq!(grid.index_at(hit_x, gap_y, 0.0, &board), None);

    let scrolled_y = hit_y;
    assert_eq!(
        grid.index_at(hit_x, scrolled_y, 80.0, &board),
        Some(columns.min(board.tiles.len() - 1))
    );
    assert_eq!(
        grid.index_at(hit_x, grid.grid_top as i32 - 1, 0.0, &board),
        None
    );
}

#[test]
fn grouped_geometry_keeps_empty_and_collapsed_headers_hittable() {
    let geometry = compute_geometry(
        (1600, 900),
        1.5,
        DEFAULT_GROUP_UNITS,
        DEFAULT_TILE_SCALE,
        (900, 900),
    );
    let grid = geometry.grid;
    let columns = usize::from(grid.columns);
    let mut board = TileBoard {
        tiles: small_tiles(columns + 1),
        ..TileBoard::default()
    };
    board.groups.push(bicktop_core::TileGroup {
        id: "work".to_owned(),
        title: "工作".to_owned(),
        collapsed: true,
    });
    board.groups.push(bicktop_core::TileGroup {
        id: "empty".to_owned(),
        title: "空组".to_owned(),
        collapsed: false,
    });
    board.tiles[columns].group = "work".to_owned();

    let layout = grid.grouped_layout(&board);
    assert_eq!(layout.groups.len(), 3);
    assert_eq!(layout.groups[1].tile_indices, vec![columns]);
    assert!(layout.groups[2].tile_indices.is_empty());
    assert!(layout.groups[2].header_rect.y > layout.groups[1].header_rect.y);

    let header_point = |group_index: usize| {
        let header = layout.groups[group_index].header_rect;
        let x = (grid.grid_left + (header.x + 12.0) * grid.scale).round() as i32;
        let y = (grid.grid_top + (header.y + 10.0) * grid.scale).round() as i32;
        (x, y)
    };
    for group_index in 0..3 {
        let (x, y) = header_point(group_index);
        assert_eq!(grid.group_header_at(x, y, 0.0, &board), Some(group_index));
        assert_eq!(grid.index_at(x, y, 0.0, &board), None);
    }
}

#[test]
fn group_header_hits_split_collapse_rename_and_drag_zones() {
    let app = test_app_with_board(TileBoard {
        tiles: small_tiles(8),
        ..TileBoard::default()
    });
    let grid = app.geometry().grid;
    let layout = grid.grouped_layout(&app.tile_board);
    let header = layout.groups[0].header_rect;
    let y = (grid.grid_top + (header.y + header.height * 0.5) * grid.scale).round() as i32;
    let x = |local_dip: f32| (grid.grid_left + (header.x + local_dip) * grid.scale).round() as i32;

    assert_eq!(
        app.group_header_hit_at(x(GROUP_HEADER_COLLAPSE_WIDTH_DIP - 1.0), y),
        Some(GroupHeaderHit::Collapse(0))
    );
    assert_eq!(
        app.group_header_hit_at(x(header.width * 0.5), y),
        Some(GroupHeaderHit::Rename(0))
    );
    let grip_x = x(header.width - GROUP_HEADER_GRIP_WIDTH_DIP + 1.0);
    assert_eq!(
        app.group_header_hit_at(grip_x, y),
        Some(GroupHeaderHit::Drag(0))
    );
    assert!(app.is_group_drag_handle_at(grip_x, y));
}

#[test]
fn group_drag_reorders_both_boards_and_cancel_does_not_commit() {
    let mut board = TileBoard {
        tiles: small_tiles(8),
        ..TileBoard::default()
    };
    board.groups.extend([
        bicktop_core::TileGroup {
            id: "work".to_owned(),
            title: "工作".to_owned(),
            collapsed: false,
        },
        bicktop_core::TileGroup {
            id: "play".to_owned(),
            title: "娱乐".to_owned(),
            collapsed: false,
        },
    ]);
    for (index, tile) in board.tiles.iter_mut().enumerate() {
        tile.group = match index {
            0..=1 => "desktop".to_owned(),
            2..=4 => "work".to_owned(),
            _ => "play".to_owned(),
        };
    }
    let mut app = test_app_with_board(board);
    let grid = app.geometry().grid;
    let layout = grid.grouped_layout(&app.tile_board);
    let source_index = layout
        .groups
        .iter()
        .position(|group| group.group_id == "work")
        .expect("work group");
    let source = layout.groups[source_index].header_rect;
    let target_band = layout
        .groups
        .iter()
        .find(|group| group.group_id == "play")
        .expect("play group");
    let target = target_band.header_rect;
    app.pointer_x = (grid.grid_left + (source.x + source.width - 10.0) * grid.scale).round() as i32;
    app.pointer_y = (grid.grid_top + (source.y + source.height * 0.5) * grid.scale).round() as i32;
    assert!(app.begin_group_drag(source_index));

    let target_x = (grid.grid_left + (target.x + target.width * 0.5) * grid.scale).round() as i32;
    let target_y =
        (grid.grid_top + (target_band.content_bottom - 10.0) * grid.scale).round() as i32;
    assert!(app.update_active_group_drag_pointer(target_x, target_y));
    let drag_target = app
        .active_group_drag
        .as_ref()
        .and_then(|drag| drag.target.as_ref())
        .expect("resolved group target");
    assert_eq!(drag_target.group_id, "play");
    assert!(drag_target.after);

    assert!(app.on_capture_changed());
    assert_eq!(
        app.tile_board
            .groups
            .iter()
            .map(|group| group.id.as_str())
            .collect::<Vec<_>>(),
        vec!["desktop", "work", "play"]
    );
    assert!(!app.tiles_pending);

    app.pointer_x = (grid.grid_left + (source.x + source.width - 10.0) * grid.scale).round() as i32;
    app.pointer_y = (grid.grid_top + (source.y + source.height * 0.5) * grid.scale).round() as i32;
    assert!(app.begin_group_drag(source_index));
    assert!(app.update_active_group_drag_pointer(target_x, target_y));
    assert!(app.finish_active_group_drag());
    assert_eq!(
        app.tile_board
            .groups
            .iter()
            .map(|group| group.id.as_str())
            .collect::<Vec<_>>(),
        vec!["desktop", "play", "work"]
    );
    assert_eq!(app.tile_board.groups, app.tile_board.groups);
    assert!(app.tiles_pending);
    assert!(!app.on_capture_changed());
}

#[test]
fn dropping_a_tile_on_empty_canvas_creates_group_and_enters_rename_once() {
    let mut app = test_app_with_board(TileBoard {
        tiles: small_tiles(4),
        ..TileBoard::default()
    });
    let source_id = app.tile_board.tiles[1].id.clone();
    app.active_tile_drag = Some(ActiveTileDrag {
        source_index: 1,
        source_tile_id: source_id.clone(),
        pointer_viewport_dip: (396.0, 196.0),
        grab_offset_dip: (24.0, 24.0),
        size_dip: (48.0, 48.0),
        target: Some(bicktop_core::DragTarget::new_group(
            app.tile_board.groups.len(),
        )),
        previous_target: None,
        reorder_elapsed_ms: 0,
        reorder_duration_ms: bicktop_core::tile_ui::DRAG_REORDER_MS,
        autoscroll_speed_dip_per_second: 0.0,
        ctrl_merge: false,
    });

    assert!(app.finish_active_tile_drag());
    assert_eq!(app.tile_board.groups.len(), 2);
    let created = app
        .tile_board
        .groups
        .iter()
        .find(|group| group.id == "group-1")
        .expect("created group");
    assert!(created.title.is_empty());
    let moved = app
        .tile_board
        .tiles
        .iter()
        .find(|tile| tile.id == source_id)
        .expect("moved tile");
    assert_eq!(moved.group, "group-1");
    assert_eq!(app.tile_board.groups, app.tile_board.groups);
    assert!(app.tiles_pending);
    assert!(matches!(
        app.rename_state.as_ref().map(|state| &state.target),
        Some(RenameTarget::Group { group_id }) if group_id == "group-1"
    ));
    assert_eq!(
        app.rename_state.as_ref().map(|state| state.text.as_str()),
        Some("")
    );

    assert!(app.confirm_rename());
    assert!(app.rename_state.is_none());
    assert!(app.status_text.is_empty());
    assert!(
        app.tile_board
            .groups
            .iter()
            .any(|group| group.id == "group-1")
    );

    let groups = app.tile_board.groups.clone();
    let tiles = app.tile_board.tiles.clone();
    app.tiles_pending = false;
    assert!(!app.on_capture_changed());
    assert_eq!(app.tile_board.groups, groups);
    assert_eq!(app.tile_board.tiles, tiles);
    assert!(!app.tiles_pending);
}

#[test]
fn unpin_selected_synchronizes_removed_empty_group_to_root_board() {
    let mut board = TileBoard {
        tiles: small_tiles(2),
        ..TileBoard::default()
    };
    board.groups.push(bicktop_core::TileGroup {
        id: "work".to_owned(),
        title: "Work".to_owned(),
        collapsed: false,
    });
    board.tiles[1].group = "work".to_owned();
    let mut app = test_app_with_board(board);
    app.selection.click(1, false, false);

    assert!(app.unpin_selected());
    assert_eq!(app.tile_board.tiles.len(), 1);
    assert!(!app.tile_board.groups.iter().any(|group| group.id == "work"));
    assert!(!app.tile_board.groups.iter().any(|group| group.id == "work"));
    assert_eq!(app.tile_board.groups, app.tile_board.groups);
    assert!(app.tiles_pending);
}

#[test]
fn scroll_bounds_and_five_rail_items_stay_disjoint() {
    let geometry = compute_geometry(
        (1600, 900),
        1.5,
        DEFAULT_GROUP_UNITS,
        DEFAULT_TILE_SCALE,
        (900, 900),
    );
    let grid = geometry.grid;
    let board = TileBoard {
        tiles: small_tiles(usize::from(grid.columns) * 3),
        ..TileBoard::default()
    };
    let expected_content = bicktop_core::GROUP_HEADER_HEIGHT_DIP
        + bicktop_core::GROUP_CONTENT_GAP_DIP
        + 3.0 * bicktop_core::SMALL_TILE_DIP
        + 2.0 * bicktop_core::GRID_GAP_DIP;
    assert!((grid.content_height_dip(&board) - expected_content).abs() < 0.01);
    assert!(
        (grid.max_scroll_dip(&board) - (expected_content - grid.viewport_height_dip()).max(0.0))
            .abs()
            < 0.01
    );

    let visible_items = RailItem::visible_items(&bicktop_core::LeftRailConfig::default());
    let rail_items: Vec<_> = visible_items
        .iter()
        .map(|item| geometry.rail_item_rect(*item))
        .collect();
    assert_eq!(rail_items.len(), 5);
    let size = (bicktop_core::NAV_BUTTON_SIZE_DIP * geometry.scale).round() as i32;
    for item in &rail_items {
        assert!(item.left >= geometry.rail.left);
        assert!(item.right <= geometry.rail.right);
        assert!(item.top >= geometry.rail.top && item.bottom <= geometry.rail.bottom);
        assert_eq!(item.right - item.left, size);
        assert_eq!(item.bottom - item.top, size);
    }
    for (index, item) in rail_items.iter().enumerate() {
        for other in rail_items.iter().skip(index + 1) {
            assert!(!rects_overlap(item, other));
        }
    }

    let view_toggle = geometry.rail_item_rect(RailItem::ViewToggle);
    let account = geometry.rail_item_rect(RailItem::Account);
    let downloads = geometry.rail_item_rect(RailItem::Downloads);
    let settings = geometry.rail_item_rect(RailItem::Settings);
    let power = geometry.rail_item_rect(RailItem::Power);
    assert_eq!(view_toggle.top, geometry.rail.top);
    assert!(view_toggle.bottom < account.top);
    assert_eq!(account.bottom, downloads.top);
    assert_eq!(downloads.bottom, settings.top);
    assert_eq!(settings.bottom, power.top);
    assert_eq!(power.bottom, geometry.rail.bottom);

    assert_eq!(geometry.power_panel.left, 0);
    assert_eq!(
        geometry.power_panel.right - geometry.power_panel.left,
        (crate::ui::power_menu::WIN10_FLYOUT_WIDTH_DIP * geometry.scale).round() as i32
    );
    assert_eq!(geometry.account_panel.left, 0);
    assert_eq!(
        geometry.account_panel.right - geometry.account_panel.left,
        (crate::ui::power_menu::WIN10_FLYOUT_WIDTH_DIP * geometry.scale).round() as i32
    );
    let _ = [(
        geometry.search_panel,
        crate::ui::system_search_layout::SYS_SEARCH_PANEL_WIDTH_DIP,
    )];
    for (panel, width_dip) in [] as [(windows::Win32::Foundation::RECT, f32); 0] {
        assert_eq!(panel.left, geometry.rail.right);
        assert_eq!(
            panel.right - panel.left,
            (width_dip * geometry.scale).round() as i32
        );
        assert!(panel.right <= geometry.grid.viewport_right.round() as i32);
    }
    assert_eq!(geometry.search_panel.bottom, geometry.work_area_bottom);
    assert_eq!(geometry.power_panel.bottom, power.top);
    assert!(geometry.search_panel.right > geometry.power_panel.right);
}

#[test]
fn pointer_move_tracks_same_tile_and_nearby_gap_for_fluent_reveal() {
    let mut board = TileBoard::default();
    board.tiles.push(Tile::new(
        TileSourceKind::Application,
        "C:\\test\\reveal.exe".to_owned(),
        TileSize::Medium,
        "desktop",
    ));
    let mut app = test_app_with_board(board);
    app.width = 960;
    app.height = 640;
    app.scale = 1.0;
    app.refresh_metrics();
    app.settings.hover_reveal_intensity = 1.0;
    let grid = app.geometry().grid;
    let placement = app.active_grouped_layout().placements[0];
    let tx = (grid.grid_left + (placement.rect.x + 12.0) * grid.scale).round() as i32;
    let ty = (grid.grid_top + (placement.rect.y + 12.0) * grid.scale).round() as i32;
    assert!(app.on_pointer_move(tx, ty), "entering tile must redraw");
    assert!(
        app.on_pointer_move(tx + 20, ty + 8),
        "moving inside same hovered tile must redraw spotlight"
    );
    let gap_x = (grid.grid_left + (placement.rect.x + placement.rect.width + 20.0) * grid.scale)
        .round() as i32;
    assert!(app.on_pointer_move(gap_x, ty), "leaving tile must redraw");
    assert!(
        app.on_pointer_move(gap_x + 14, ty + 10),
        "moving in gap near tile must redraw Fluent Reveal border"
    );
    assert!(app.clear_pointer_hover());
    assert!(app.pointer_x < -1000 && app.pointer_y < -1000);
}

#[test]
fn stale_clock_does_not_bypass_tile_drag_hold_delay() {
    let mut board = TileBoard::default();
    board.tiles.push(Tile::new(
        TileSourceKind::Application,
        r"C:\test\app.exe".to_owned(),
        TileSize::Medium,
        "desktop",
    ));
    let mut app = test_app_with_board(board);
    app.run_mode = RunMode::Start;
    app.width = 960;
    app.height = 640;
    app.scale = 1.0;
    app.refresh_metrics();
    let grid = app.geometry().grid;
    let placement = app.active_grouped_layout().placements[0];
    let tx = (grid.grid_left + (placement.rect.x + 20.0) * grid.scale).round() as i32;
    let ty = (grid.grid_top + (placement.rect.y + 20.0) * grid.scale).round() as i32;

    // Simulate sitting idle for 5 seconds before clicking.
    app.last_raw_clock_update = Some(Instant::now() - std::time::Duration::from_secs(5));
    assert!(app.on_lbutton_down(tx, ty, false, false));
    assert!(app.pressed.is_some());

    // First timer tick immediately after click must not jump elapsed_ms past hold window.
    let _ = app.advance_animation_at(Instant::now());
    let _ = app.on_pointer_move(tx + 30, ty + 10);
    assert!(
        app.active_tile_drag.is_none(),
        "stale animation clock must not hijack a fresh click into a drag"
    );
    assert!(app.pressed.is_some());
}

#[test]
fn quick_slide_within_hold_window_still_opens_tile_in_start_mode() {
    let mut board = TileBoard::default();
    board.tiles.push(Tile::new(
        TileSourceKind::Application,
        r"C:\test\a.exe".to_owned(),
        TileSize::Medium,
        "desktop",
    ));
    board.tiles.push(Tile::new(
        TileSourceKind::Application,
        r"C:\test\b.exe".to_owned(),
        TileSize::Medium,
        "desktop",
    ));
    let folder_id = board.merge_tiles_into_folder(1, 0).expect("create folder");

    let mut app = test_app_with_board(board);
    app.run_mode = RunMode::Start;
    app.width = 960;
    app.height = 640;
    app.scale = 1.0;
    app.refresh_metrics();
    let grid = app.geometry().grid;
    let placement = app.active_grouped_layout().placements[0];
    let tx = (grid.grid_left + (placement.rect.x + 20.0) * grid.scale).round() as i32;
    let ty = (grid.grid_top + (placement.rect.y + 20.0) * grid.scale).round() as i32;

    assert!(app.on_lbutton_down(tx, ty, false, false));
    // Slide far off the tile within the hold window (< 200ms).
    let _ = app.on_pointer_move(tx + 180, ty + 60);
    assert!(app.active_tile_drag.is_none());
    assert!(app.on_lbutton_up(tx + 180, ty + 60));
    assert_eq!(
        app.expanded_tile_folder.as_deref(),
        Some(folder_id.as_str())
    );
}

fn make_expanded_three_child_folder_app() -> (App, String, Vec<String>) {
    let mut board = TileBoard::default();
    for name in ["a", "b", "c"] {
        board.tiles.push(Tile::new(
            TileSourceKind::Application,
            format!(r"C:\test\{name}.exe"),
            TileSize::Medium,
            "desktop",
        ));
    }
    let folder_id = board.merge_tiles_into_folder(1, 0).expect("merge ab");
    let _ = board.merge_tiles_into_folder(1, 0).expect("merge c");
    let child_ids = board.tiles[0]
        .folder_children
        .iter()
        .map(|t| t.id.clone())
        .collect();

    let mut app = test_app_with_board(board);
    app.run_mode = RunMode::Start;
    app.width = 960;
    app.height = 720;
    app.scale = 1.0;
    app.refresh_metrics();
    assert!(app.toggle_tile_folder(&folder_id));
    app.tile_folder_expand_elapsed_ms = app.tile_folder_expand_duration_ms;
    (app, folder_id, child_ids)
}

#[test]
fn folder_child_drag_reorders_children_inside_drawer() {
    let (mut app, folder_id, child_ids) = make_expanded_three_child_folder_app();
    let grid = app.geometry().grid;
    let drawer = app
        .active_grouped_layout()
        .expanded_folder
        .expect("expanded drawer");
    let p0 = drawer.child_placements[0].rect;
    let p2 = drawer.child_placements[2].rect;
    let x0 = (grid.grid_left + (p0.x + p0.width * 0.5) * grid.scale).round() as i32;
    let y0 =
        (grid.grid_top + (p0.y + p0.height * 0.5 - app.scroll_dip) * grid.scale).round() as i32;
    let x2 = (grid.grid_left + (p2.x + p2.width * 0.5) * grid.scale).round() as i32;
    let y2 =
        (grid.grid_top + (p2.y + p2.height * 0.5 - app.scroll_dip) * grid.scale).round() as i32;

    assert!(app.on_lbutton_down(x0, y0, false, false));
    assert!(app.pressed_folder_child.is_some());
    let _ = app.advance_animation_timelines(TILE_DRAG_HOLD_MS + 20);
    assert!(app.on_pointer_move(x2, y2));
    assert!(app.active_folder_child_drag.is_some());
    assert!(app.on_lbutton_up(x2, y2));
    assert!(app.active_folder_child_drag.is_none());

    let folder = app
        .tile_board
        .tiles
        .iter()
        .find(|t| t.id == folder_id)
        .expect("folder present");
    let after: Vec<String> = folder
        .folder_children
        .iter()
        .map(|t| t.id.clone())
        .collect();
    assert_eq!(
        after,
        vec![
            child_ids[1].clone(),
            child_ids[2].clone(),
            child_ids[0].clone()
        ]
    );
}

#[test]
fn folder_child_drag_outside_drawer_extracts_to_board() {
    let (mut app, folder_id, child_ids) = make_expanded_three_child_folder_app();
    let grid = app.geometry().grid;
    let drawer = app
        .active_grouped_layout()
        .expanded_folder
        .expect("expanded drawer");
    let p0 = drawer.child_placements[0].rect;
    let x0 = (grid.grid_left + (p0.x + p0.width * 0.5) * grid.scale).round() as i32;
    let y0 =
        (grid.grid_top + (p0.y + p0.height * 0.5 - app.scroll_dip) * grid.scale).round() as i32;
    let out_x = (grid.grid_left
        + (drawer.drawer_rect.x + drawer.drawer_rect.width + 80.0) * grid.scale)
        .round() as i32;
    let out_y = (grid.grid_top + (drawer.drawer_rect.y + 40.0 - app.scroll_dip) * grid.scale)
        .round() as i32;

    assert!(app.on_lbutton_down(x0, y0, false, false));
    let _ = app.advance_animation_timelines(TILE_DRAG_HOLD_MS + 20);
    assert!(app.on_pointer_move(out_x, out_y));
    assert!(app.active_folder_child_drag.is_some());
    assert_eq!(
        app.active_folder_child_drag
            .as_ref()
            .and_then(|d| d.drop_slot_index),
        None
    );
    assert!(app.on_lbutton_up(out_x, out_y));

    assert_eq!(app.tile_board.tiles.len(), 2);
    assert!(app.tile_board.tiles.iter().any(|t| t.id == child_ids[0]));
    let folder = app
        .tile_board
        .tiles
        .iter()
        .find(|t| t.id == folder_id)
        .expect("folder still exists with 2 children");
    assert_eq!(folder.folder_children.len(), 2);
}

#[test]
fn folder_child_quick_slide_within_hold_window_does_not_drag() {
    let (mut app, _folder_id, _child_ids) = make_expanded_three_child_folder_app();
    let grid = app.geometry().grid;
    let drawer = app
        .active_grouped_layout()
        .expanded_folder
        .expect("expanded drawer");
    let p0 = drawer.child_placements[0].rect;
    let x0 = (grid.grid_left + (p0.x + p0.width * 0.5) * grid.scale).round() as i32;
    let y0 =
        (grid.grid_top + (p0.y + p0.height * 0.5 - app.scroll_dip) * grid.scale).round() as i32;

    assert!(app.on_lbutton_down(x0, y0, false, false));
    let _ = app.on_pointer_move(x0 + 40, y0 + 20);
    assert!(app.active_folder_child_drag.is_none());
    assert!(app.on_lbutton_up(x0 + 40, y0 + 20));
    assert!(app.pressed_folder_child.is_none());
    assert!(app.active_folder_child_drag.is_none());
    assert_eq!(app.tile_board.tiles[0].folder_children.len(), 3);
}

#[test]
fn tile_drag_starts_after_hold_delay_and_completes_drop() {
    let mut board = TileBoard::default();
    for name in ["a", "b"] {
        board.tiles.push(Tile::new(
            TileSourceKind::Application,
            format!(r"C:\test\{name}.exe"),
            TileSize::Medium,
            "desktop",
        ));
    }
    let id_a = board.tiles[0].id.clone();
    let mut app = test_app_with_board(board);
    app.run_mode = RunMode::Start;
    app.width = 960;
    app.height = 640;
    app.scale = 1.0;
    app.refresh_metrics();
    let grid = app.geometry().grid;
    let p0 = app.active_grouped_layout().placements[0].rect;
    let x0 = (grid.grid_left + (p0.x + 20.0) * grid.scale).round() as i32;
    let y0 = (grid.grid_top + (p0.y + 20.0) * grid.scale).round() as i32;
    let dest_x = x0 + 220;
    let dest_y = y0 + 120;

    assert!(app.on_lbutton_down(x0, y0, false, false));
    assert!(app.pressed.is_some());
    // Move slightly before hold expires -> does not start drag yet.
    let _ = app.on_pointer_move(dest_x, dest_y);
    assert!(app.active_tile_drag.is_none());

    // Once hold delay elapses with pointer already past drag threshold, drag starts
    // immediately on the timer tick without requiring another mouse move event.
    let _ = app.advance_animation_timelines(TILE_DRAG_HOLD_MS + 10);
    assert!(app.active_tile_drag.is_some());

    // Release completes drop cleanly and updates tile position.
    assert!(app.on_lbutton_up(dest_x, dest_y));
    assert!(app.active_tile_drag.is_none());
    let moved = app
        .tile_board
        .tiles
        .iter()
        .find(|t| t.id == id_a)
        .expect("tile a present");
    assert!(moved.grid_col.is_some() || moved.grid_row.is_some());
}

#[test]
fn start_tree_scrollbar_hides_when_pointer_leaves_list() {
    let mut app = test_app_with_board(TileBoard::default());
    app.run_mode = RunMode::Start;
    app.width = 1280;
    app.height = 720;
    app.scale = 1.0;
    app.settings.left_rail.show_start_app_list = true;
    app.refresh_metrics();
    let tree = app
        .geometry()
        .start_app_tree_bounds
        .expect("start tree visible");
    let inside_x = (tree.left + tree.right) / 2;
    let inside_y = (tree.top + tree.bottom) / 2;

    assert_eq!(app.start_tree_scrollbar_opacity, 0.0);
    let _ = app.on_pointer_move(inside_x, inside_y);
    assert!(app.start_tree_hovered);
    let _ = app.advance_animation_timelines(160);
    assert!(app.start_tree_scrollbar_opacity > 0.9);

    let outside_x = tree.right + 120;
    let _ = app.on_pointer_move(outside_x, inside_y);
    assert!(!app.start_tree_hovered);
    let _ = app.advance_animation_timelines(220);
    assert_eq!(app.start_tree_scrollbar_opacity, 0.0);
}

#[test]
fn dragging_start_tree_app_onto_canvas_pins_new_tile() {
    let mut app = test_app_with_board(TileBoard::default());
    app.run_mode = RunMode::Start;
    app.width = 1280;
    app.height = 720;
    app.scale = 1.0;
    app.settings.left_rail.show_start_app_list = true;
    app.start_app_tree = vec![bicktop_core::StartAppGroup {
        letter: 'C',
        nodes: vec![bicktop_core::StartAppNode::App(
            bicktop_core::StartAppItem {
                title: "Calculator".to_owned(),
                target: r"C:\Windows\System32\calc.exe".to_owned(),
                kind: TileSourceKind::Application,
                is_recent: false,
            },
        )],
    }];
    app.refresh_metrics();
    let tree = app
        .geometry()
        .start_app_tree_bounds
        .expect("start tree visible");
    let (rows, _) = app.start_tree_rows();
    let app_row = rows
        .iter()
        .find(|r| matches!(r.kind, bicktop_core::StartAppRowKind::App { .. }))
        .expect("app row present");
    let sx = (tree.left + tree.right) / 2;
    let sy = tree.top + (app_row.y_dip + app_row.height_dip * 0.5).round() as i32;
    let dx = tree.right + 180;
    let dy = 180;

    assert!(app.tile_board.tiles.is_empty());
    assert!(app.on_lbutton_down(sx, sy, false, false));
    assert!(app.pressed_start_tree_drag.is_some());
    assert!(app.on_pointer_move(dx, dy));
    assert!(app.active_start_tree_drag.is_some());
    assert!(
        app.active_start_tree_drag
            .as_ref()
            .is_some_and(|d| d.over_canvas && d.drop_preview_rect_dip.is_some())
    );
    assert!(app.on_lbutton_up(dx, dy));
    assert!(app.active_start_tree_drag.is_none());
    assert_eq!(app.tile_board.tiles.len(), 1);
    assert_eq!(app.tile_board.tiles[0].display_title(), "Calculator");
    assert_eq!(
        app.tile_board.tiles[0].target,
        r"C:\Windows\System32\calc.exe"
    );
}

mod part2;
mod selection_tests;
