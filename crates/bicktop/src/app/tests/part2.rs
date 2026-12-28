use super::*;
use crate::app::bootstrap::{frame_size_from_client, work_area_metrics_in_frame};

#[test]
fn popup_hit_helpers_use_half_open_rectangles_and_skip_separator_rows() {
    let row = GridRect {
        x: 4.0,
        y: 8.0,
        width: 40.0,
        height: 20.0,
    };
    assert!(grid_rect_contains(row, 4.0, 8.0));
    assert!(grid_rect_contains(row, 43.99, 27.99));
    assert!(!grid_rect_contains(row, 44.0, 20.0));
    assert!(!grid_rect_contains(row, 10.0, 28.0));

    let rows = [None, Some(row), None];
    assert_eq!(menu_row_at(&rows, 10.0, 12.0), Some(1));
    assert_eq!(menu_row_at(&rows, 10.0, 4.0), None);
    assert_eq!(menu_row_at(&rows, 50.0, 12.0), None);
}

#[test]
fn utf16_decoder_combines_pairs_and_drops_orphans() {
    let mut pending = None;
    assert_eq!(decode_utf16_unit(&mut pending, 0xD83D), None);
    assert_eq!(pending, Some(0xD83D));
    assert_eq!(decode_utf16_unit(&mut pending, 0xDE00), Some('😀'));
    assert_eq!(pending, None);

    assert_eq!(decode_utf16_unit(&mut pending, 0xDE00), None);
    assert_eq!(pending, None);
    assert_eq!(decode_utf16_unit(&mut pending, 0xD83D), None);
    assert_eq!(decode_utf16_unit(&mut pending, u16::from(b'A')), Some('A'));
    assert_eq!(pending, None);
}

#[test]
fn utf16_backspace_cancels_a_pending_high_surrogate_first() {
    let mut pending = Some(0xD83D);
    let mut text = String::from("ab");
    assert!(backspace_rename_text(&mut pending, &mut text));
    assert_eq!(pending, None);
    assert_eq!(text, "ab");
    assert!(backspace_rename_text(&mut pending, &mut text));
    assert_eq!(text, "a");
}

#[test]
fn context_menu_models_gate_commands_and_show_checked_values() {
    let mut application = small_tiles(1).remove(0);
    application.size = TileSize::Medium;
    application.color_override = Some(3);
    let entries = build_tile_context_menu(&application, true);
    assert!(entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::Open,
            enabled: true,
            ..
        }
    )));
    assert!(entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::RunAsAdministrator,
            enabled: true,
            ..
        }
    )));
    assert!(entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::CopyPath,
            enabled: true,
            ..
        }
    )));
    assert!(entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::Unpin,
            label,
            enabled: true,
            ..
        } if label == "取消固定（保留文件）"
    )));
    let Some(MenuEntry::Submenu {
        children: resize_children,
        ..
    }) = entries
        .iter()
        .find(|entry| matches!(entry, MenuEntry::Submenu { label, .. } if label == "调整大小"))
    else {
        panic!("resize submenu missing");
    };
    assert!(resize_children.len() >= 4);
    assert!(resize_children.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::Resize(TileSize::Medium),
            checked: true,
            ..
        }
    )));
    let Some(MenuEntry::Submenu {
        children: personalize_children,
        ..
    }) = entries
        .iter()
        .find(|entry| matches!(entry, MenuEntry::Submenu { label, .. } if label == "个性化"))
    else {
        panic!("personalize submenu missing");
    };
    let has_cmd = |cmd: MenuCommand| {
        personalize_children.iter().any(
            |e| matches!(e, MenuEntry::Action { command, enabled: true, .. } if *command == cmd),
        )
    };
    assert!(has_cmd(MenuCommand::OpenTileColorPicker));
    assert!(has_cmd(MenuCommand::OpenTileIconAdjust));
    assert!(has_cmd(MenuCommand::ChooseCustomIcon));

    let mut wide = application.clone();
    wide.size = TileSize::Wide;
    let wide_entries = build_tile_context_menu(&wide, true);
    let Some(MenuEntry::Submenu { children, .. }) = wide_entries
        .iter()
        .find(|entry| matches!(entry, MenuEntry::Submenu { label, .. } if label == "调整大小"))
    else {
        panic!("wide resize submenu missing");
    };
    assert!(children.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::Resize(TileSize::Wide),
            checked: true,
            ..
        }
    )));

    let folder = Tile::new(
        TileSourceKind::Folder,
        r"C:\test\folder".to_owned(),
        TileSize::Small,
        "desktop",
    );
    let folder_entries = build_tile_context_menu(&folder, false);
    assert!(folder_entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::Open,
            label,
            enabled: true,
            ..
        } if label == "打开"
    )));
    assert!(!folder_entries.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::RunAsAdministrator,
            ..
        }
    )));

    let canvas = build_canvas_context_menu(ViewMode::Tiles, true);
    assert!(canvas.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::ToggleImportMode,
            checked: true,
            ..
        }
    )));
    assert!(!canvas.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::ToggleMode,
            ..
        }
    )));
    let folder_tile = Tile::new(
        TileSourceKind::TileFolder,
        "bicktop:folder:test",
        TileSize::Medium,
        "desktop",
    );
    let tf_menu = build_tile_context_menu(&folder_tile, true);
    assert!(tf_menu.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::ToggleTileFolder,
            ..
        }
    )));
    assert!(tf_menu.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::DissolveTileFolder,
            ..
        }
    )));
    assert!(canvas.iter().any(|entry| matches!(
        entry,
        MenuEntry::Submenu { label, .. } if label == "新建磁贴"
    )));
    assert!(canvas.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::CreateGroup,
            ..
        }
    )));
    let group = build_group_context_menu(true, false);
    assert!(!group.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::ToggleMode,
            ..
        }
    )));
    assert!(group.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::ToggleGroupCollapsed,
            label,
            ..
        } if label == "展开分组"
    )));
    assert!(group.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::UnpinGroup,
            ..
        }
    )));

    let application_row = build_folder_row_context_menu(TileSourceKind::Application);
    assert!(application_row.iter().any(|entry| matches!(
        entry,
        MenuEntry::Action {
            command: MenuCommand::CopyPath,
            ..
        }
    )));
    assert!(matches!(
        application_row.get(1),
        Some(MenuEntry::Action {
            command: MenuCommand::RunAsAdministrator,
            enabled: true,
            ..
        })
    ));
    assert!(matches!(
        application_row.get(5),
        Some(MenuEntry::Action {
            command: MenuCommand::Properties,
            enabled: true,
            ..
        })
    ));

    let folder_row = build_folder_row_context_menu(TileSourceKind::Folder);
    assert!(matches!(
        folder_row.get(1),
        Some(MenuEntry::Action {
            command: MenuCommand::RunAsAdministrator,
            enabled: false,
            ..
        })
    ));
}
fn rect_center(bounds: &windows::Win32::Foundation::RECT) -> (i32, i32) {
    (
        (bounds.left + bounds.right) / 2,
        (bounds.top + bounds.bottom) / 2,
    )
}

#[test]
fn five_rail_items_switch_views_and_open_actions() {
    let mut app = test_app_with_board(TileBoard {
        tiles: small_tiles(4),
        ..TileBoard::default()
    });
    let geometry = app.geometry();
    assert_eq!(app.view_mode, ViewMode::Tiles);

    let (search_x, search_y) = rect_center(&geometry.rail_item_rect(RailItem::Search));
    assert!(app.on_lbutton_down(search_x, search_y, false, false));
    assert!(app.on_lbutton_up(search_x, search_y));
    assert!(!app.windows_search_pending);
    assert_eq!(app.nav_panel, NavPanel::Search);
    assert!(app.on_lbutton_down(search_x, search_y, false, false));
    assert!(app.on_lbutton_up(search_x, search_y));
    assert_eq!(app.nav_panel, NavPanel::Closed);

    {
        let (item, panel) = (RailItem::Power, NavPanel::Power);
        let rect = geometry.rail_item_rect(item);
        let (x, y) = rect_center(&rect);
        assert!(app.on_lbutton_down(x, y, false, false));
        assert!(app.on_lbutton_up(x, y));
        assert_eq!(app.nav_panel, panel);

        assert!(app.on_lbutton_down(x, y, false, false));
        assert!(app.on_lbutton_up(x, y));
        assert_eq!(app.nav_panel, NavPanel::Closed);
    }

    let settings_rect = geometry.rail_item_rect(RailItem::Settings);
    let (settings_x, settings_y) = rect_center(&settings_rect);
    assert!(app.on_lbutton_down(settings_x, settings_y, false, false));
    assert!(app.on_lbutton_up(settings_x, settings_y));
    assert!(app.settings_open_requested);
    assert_eq!(app.nav_panel, NavPanel::Closed);
    app.settings_open_requested = false;

    for (item, mode) in [
        (RailItem::List, ViewMode::List),
        (RailItem::Tiles, ViewMode::Tiles),
    ] {
        let rect = geometry.rail_item_rect(item);
        let (x, y) = rect_center(&rect);
        assert!(app.on_lbutton_down(x, y, false, false));
        assert!(app.on_lbutton_up(x, y));
        assert_eq!(app.view_mode, mode);
        assert_eq!(app.nav_panel, NavPanel::Closed);
    }
}
#[test]
fn clicking_outside_an_open_navigation_panel_closes_it_without_selection_leak() {
    let mut app = test_app_with_board(TileBoard {
        tiles: small_tiles(12),
        ..TileBoard::default()
    });
    let geometry = app.geometry();
    let click_x = geometry.grid.viewport_right.round() as i32 - 24;
    let click_y = (geometry.grid.grid_top + 24.0 * geometry.grid.scale).round() as i32;
    let (power_x, power_y) = rect_center(&geometry.rail_item_rect(RailItem::Power));
    assert!(app.on_lbutton_down(power_x, power_y, false, false));
    assert!(app.on_lbutton_up(power_x, power_y));
    assert_eq!(app.nav_panel, NavPanel::Power);

    assert!(app.on_lbutton_down(click_x, click_y, false, false));
    assert_eq!(app.nav_panel, NavPanel::Closed);
    assert!(app.selection.is_empty());
}

#[test]
fn start_canvas_click_passes_through_power_panel_and_opens_on_release() {
    let mut app = test_app_with_board(TileBoard {
        tiles: small_tiles(1),
        ..TileBoard::default()
    });
    app.run_mode = RunMode::Start;
    app.settings.run_mode = RunMode::Start;
    app.open_nav_panel(NavPanel::Power);
    let geometry = app.geometry();
    let placement = geometry
        .grid
        .grouped_layout(&app.tile_board)
        .placements
        .into_iter()
        .next()
        .expect("tile placement");
    let x = (geometry.grid.grid_left
        + (placement.rect.x + placement.rect.width * 0.5) * geometry.grid.scale)
        .round() as i32;
    let y = (geometry.grid.grid_top
        + (placement.rect.y + placement.rect.height * 0.5) * geometry.grid.scale)
        .round() as i32;
    assert!(app.on_lbutton_down(x, y, false, false));
    assert_eq!(app.nav_panel, NavPanel::Closed);
    assert!(app.selection.is_selected(0));
    assert!(app.last_shell_launch.is_none());
    assert!(app.on_lbutton_up(x, y));
    assert!(
        app.last_shell_launch.is_some(),
        "start click opens on release"
    );
    assert!(!app.start_hide_requested, "local rebound plays first");
    assert_eq!(app.start_hide_delay_elapsed_ms, Some(0));
    assert!(app.advance_animation_timelines(96));
    assert!(app.start_hide_requested);
    assert_eq!(app.start_hide_delay_elapsed_ms, None);
}

#[test]
fn folder_tile_click_opens_explorer_and_keeps_one_level_board() {
    let temp = TempDir::new("one-level");
    let folder = temp.path().join("资料");
    std::fs::create_dir_all(&folder).expect("create folder fixture");
    let tile = Tile::new(
        TileSourceKind::Folder,
        folder.to_string_lossy(),
        TileSize::Large,
        "desktop",
    );
    let original_target = tile.target.clone();
    let mut app = test_app_with_board(TileBoard {
        tiles: vec![tile],
        ..TileBoard::default()
    });
    let geometry = app.geometry();
    let placement = geometry
        .grid
        .grouped_layout(&app.tile_board)
        .placements
        .into_iter()
        .next()
        .expect("folder placement");
    let click_x = (geometry.grid.grid_left
        + (placement.rect.x + placement.rect.width * 0.5) * geometry.grid.scale)
        .round() as i32;
    let click_y = (geometry.grid.grid_top
        + (placement.rect.y + placement.rect.height * 0.5) * geometry.grid.scale)
        .round() as i32;

    assert!(app.on_lbutton_down(click_x, click_y, false, false));
    assert!(app.on_lbutton_up(click_x, click_y));

    assert_eq!(
        app.last_shell_launch, None,
        "desktop single-click selects only"
    );
    assert!(app.selection.is_selected(0));
    app.on_double_click(click_x, click_y, false);
    let launch = app.last_shell_launch.as_ref().expect("folder launch");
    assert_eq!(launch.verb, "open");
    assert_eq!(launch.file, "explorer.exe");
    assert!(
        launch
            .parameters
            .as_deref()
            .is_some_and(|parameters| parameters.contains("资料"))
    );
    assert_eq!(app.view_mode, ViewMode::Tiles);
    assert_eq!(app.tile_board.tiles.len(), 1);
    assert_eq!(app.tile_board.tiles[0].target, original_target);
    assert_eq!(app.tile_board.groups.len(), 1);
}

#[test]
fn hot_reload_applies_valid_fields_and_isolates_invalid_fields() {
    let temp = TempDir::new("hot-reload");
    let settings_path = temp.path().join("settings.json");
    let tiles_path = temp.path().join("tiles.json");
    let mut app = test_app_with_paths(TileBoard::default(), settings_path.clone(), tiles_path);

    let saved = Settings {
        blur_sigma: 42.0,
        tint_opacity: 0.8,
        ..Settings::default()
    };
    std::fs::write(
        &settings_path,
        serde_json::to_vec(&saved).expect("serialize settings"),
    )
    .expect("write valid settings");
    assert!(app.reload_settings_if_changed());
    assert_eq!(app.settings.blur_sigma, 42.0);
    assert_eq!(app.settings.tint_opacity, 0.8);

    std::fs::write(
        &settings_path,
        br#"{"blur_sigma":"not-a-number","tint_opacity":0.25}"#,
    )
    .expect("write partially invalid settings");
    assert!(app.reload_settings_if_changed());
    assert_eq!(app.settings.blur_sigma, 20.0);
    assert_eq!(app.settings.tint_opacity, 0.25);
    assert!(app.status_is_error);
    assert!(app.status_text.contains("blur_sigma"));
}

#[test]
fn rail_and_panel_consume_wheel_input_without_scrolling_the_canvas() {
    let mut app = test_app_with_board(TileBoard {
        tiles: small_tiles(240),
        ..TileBoard::default()
    });
    assert!(app.geometry().grid.max_scroll_dip(&app.tile_board) > 0.0);
    let before = app.scroll_target_dip;
    assert!(app.on_wheel(8, 300, -120));
    assert_eq!(app.scroll_target_dip, before);

    let geometry = app.geometry();
    app.open_nav_panel(NavPanel::Search);
    let (panel_x, panel_y) = rect_center(&geometry.search_panel);
    assert!(app.on_wheel(panel_x, panel_y, -120));
    assert_eq!(app.scroll_target_dip, before);
    assert_eq!(app.nav_panel, NavPanel::Search);
}

#[test]
fn regular_status_clear_preserves_actionable_errors() {
    let mut app = test_app_with_board(TileBoard::default());
    app.status_text = "保存失败".to_owned();
    app.status_is_error = true;
    app.clear_regular_status();
    assert_eq!(app.status_text, "保存失败");

    app.status_is_error = false;
    app.status_text = "正在处理".to_owned();
    app.clear_regular_status();
    assert!(app.status_text.is_empty());
}

#[test]
fn dropped_paths_add_valid_items_to_root_board_and_skip_invalid_paths() {
    let temp = TempDir::new("valid");
    let folder = temp.path().join("资料文件夹");
    let file = temp.path().join("报告 2026.txt");
    let missing = temp.path().join("不存在.txt");
    std::fs::create_dir_all(&folder).expect("create dropped folder");
    std::fs::write(&file, b"dropped file").expect("create dropped file");

    let mut app = test_app_with_board(TileBoard::default());
    assert!(app.import_dropped_paths(vec![folder.clone(), file.clone(), missing]));

    assert_eq!(app.tile_board.tiles.len(), 2);
    assert_eq!(app.tile_board.tiles.len(), 2);
    assert!(app.tiles_pending);
    assert!(!app.status_is_error);
    assert!(app.status_text.is_empty());
    assert!(
        app.tile_board.tiles.iter().any(|tile| {
            tile.kind == TileSourceKind::Folder && Path::new(&tile.target) == folder
        })
    );
    assert!(
        app.tile_board
            .tiles
            .iter()
            .any(|tile| { tile.kind == TileSourceKind::File && Path::new(&tile.target) == file })
    );
}

#[test]
fn dropped_paths_keep_existing_tiles_and_report_duplicates() {
    let temp = TempDir::new("duplicates");
    let file = temp.path().join("日记.txt");
    std::fs::write(&file, b"text").expect("create dropped file");
    let mut app = test_app_with_board(TileBoard::default());

    assert!(app.import_dropped_paths(vec![file.clone()]));
    app.tiles_pending = false;
    assert!(!app.import_dropped_paths(vec![file.clone(), file]));

    assert_eq!(app.tile_board.tiles.len(), 1);
    assert!(!app.tiles_pending);
    assert!(!app.status_is_error);
    assert!(app.status_text.is_empty());
}

#[test]
fn empty_or_unavailable_drops_leave_the_board_unchanged() {
    let temp = TempDir::new("invalid");
    let missing = temp.path().join("missing.bin");
    let mut app = test_app_with_board(TileBoard::default());

    assert!(!app.import_dropped_paths(Vec::new()));
    assert!(app.tile_board.tiles.is_empty());
    assert!(!app.status_is_error);
    assert!(app.status_text.is_empty());

    assert!(!app.import_dropped_paths(vec![missing]));
    assert!(app.tile_board.tiles.is_empty());
    assert!(!app.tiles_pending);
    assert!(app.status_is_error);
    assert!(app.status_text.contains("路径不可用"));
}

#[test]
fn corrupt_tile_store_rejects_dropped_paths_without_marking_pending() {
    let temp = TempDir::new("corrupt");
    let dropped = temp.path().join("valid.txt");
    std::fs::write(&dropped, b"valid").expect("create dropped file");
    let mut app = test_app_with_board(TileBoard::default());
    app.tile_load_state = TileLoadState::Corrupt;

    assert!(!app.import_dropped_paths(vec![dropped]));

    assert!(app.tile_board.tiles.is_empty());
    assert!(!app.tiles_pending);
    assert!(app.status_is_error);
    assert!(app.status_text.contains("损坏保护"));
}

#[test]
fn submenu_survives_diagonal_travel_and_closes_after_system_delay() {
    let mut app = test_app_with_board(TileBoard::default());
    app.width = 1000;
    app.height = 700;
    app.scale = 1.0;
    let model = ContextMenuModel::new(vec![
        MenuEntry::submenu(
            "调整大小",
            true,
            vec![
                MenuEntry::action(MenuCommand::Resize(TileSize::Small), "小", true, false),
                MenuEntry::action(MenuCommand::Resize(TileSize::Medium), "中", true, true),
                MenuEntry::action(MenuCommand::Resize(TileSize::Large), "大", true, false),
                MenuEntry::action(MenuCommand::Unpin, "移除", true, false),
            ],
        ),
        MenuEntry::action(MenuCommand::Properties, "属性", true, false),
    ]);
    app.context_menu = Some(ContextMenuState {
        model,
        anchor_dip: (100.0, 100.0),
        target: ContextMenuTarget::Canvas,
        pending_hover: None,
        safe_triangle: None,
        last_pointer_dip: None,
        submenu_leave_started_at: None,
        age_ms: 0,
    });
    let geometry = app.context_menu_geometry().expect("menu geometry");
    let parent_row = geometry.root_rows[0].expect("parent row");
    let start = (parent_row.x + 40.0, parent_row.y + parent_row.height * 0.5);
    let origin = Instant::now();
    assert!(app.handle_context_menu_pointer_move_at(
        start.0.round() as i32,
        start.1.round() as i32,
        origin
    ));
    let geometry = app.context_menu_geometry().expect("open submenu geometry");
    let submenu = geometry.submenu.expect("submenu geometry");
    let last_row = submenu
        .rows
        .iter()
        .flatten()
        .last()
        .copied()
        .expect("last row");
    let end = (last_row.x + 30.0, last_row.y + last_row.height * 0.5);
    for step in 1..=24 {
        let progress = step as f32 / 24.0;
        let x = start.0 + (end.0 - start.0) * progress;
        let y = start.1 + (end.1 - start.1) * progress;
        let _ = app.handle_context_menu_pointer_move_at(
            x.round() as i32,
            y.round() as i32,
            origin + std::time::Duration::from_millis((step as u64) * 8),
        );
        assert_eq!(
            app.context_menu
                .as_ref()
                .and_then(|state| state.model.open_submenu()),
            Some(0),
            "submenu closed during diagonal travel at step {step}"
        );
    }

    let leave_at = origin + std::time::Duration::from_millis(500);
    assert!(app.handle_context_menu_pointer_move_at(900, 650, leave_at));
    let state = app.context_menu.as_ref().expect("context menu");
    // Moving outside the safe triangle closes the submenu immediately instead of sticking.
    assert_eq!(state.model.open_submenu(), None);
    assert!(state.pending_hover.is_none());

    // Moving vertically onto another root row immediately shifts highlight and closes submenu.
    let geometry = app.context_menu_geometry().expect("menu geometry");
    let parent_row = geometry.root_rows[0].expect("parent row");
    let next_row = geometry.root_rows[1].expect("adjacent root row");
    assert!(app.handle_context_menu_pointer_move_at(
        (parent_row.x + 40.0).round() as i32,
        (parent_row.y + parent_row.height * 0.5).round() as i32,
        leave_at + std::time::Duration::from_millis(10),
    ));
    assert_eq!(
        app.context_menu
            .as_ref()
            .and_then(|s| s.model.open_submenu()),
        Some(0)
    );
    assert!(app.handle_context_menu_pointer_move_at(
        (next_row.x + 40.0).round() as i32,
        (next_row.y + next_row.height * 0.5).round() as i32,
        leave_at + std::time::Duration::from_millis(20),
    ));
    assert_eq!(
        app.context_menu
            .as_ref()
            .and_then(|s| s.model.open_submenu()),
        None
    );
}

#[test]
fn start_animation_resets_the_clock_and_reverses_without_jumping() {
    let mut app = test_app_with_board(TileBoard::default());
    let t0 = Instant::now();
    app.begin_animation_at(AnimationKind::StartOpen, 200, t0);
    assert_eq!(app.last_raw_clock_update, Some(t0));
    let first_tick = t0 + std::time::Duration::from_millis(16);
    assert!(app.advance_animation_at(first_tick));
    assert_eq!(app.animation_elapsed_ms, 16);

    // Re-beginning in the same direction is a fresh open animation rather
    // than a continuation of the previous elapsed clock.
    let reopened = first_tick + std::time::Duration::from_millis(24);
    app.begin_animation_at(AnimationKind::StartOpen, 200, reopened);
    assert_eq!(app.animation_elapsed_ms, 0);
    let close_started = reopened + std::time::Duration::from_millis(100);
    app.advance_animation_at(close_started);
    let visible_before_close = app.animation_progress_at(close_started);
    assert!((visible_before_close - 0.5).abs() < 0.001);

    app.begin_animation_at(AnimationKind::StartClose, 150, close_started);
    let visible_after_close = 1.0 - app.animation_progress_at(close_started);
    assert!((visible_after_close - visible_before_close).abs() < 0.001);
    let close_mid = close_started + std::time::Duration::from_millis(30);
    app.advance_animation_at(close_mid);
    let visible_mid_close = 1.0 - app.animation_progress_at(close_mid);
    assert!(visible_mid_close < visible_after_close);
    assert!(visible_mid_close > 0.0);

    app.begin_animation_at(AnimationKind::StartOpen, 200, close_mid);
    let visible_after_reverse = app.animation_progress_at(close_mid);
    assert!((visible_after_reverse - visible_mid_close).abs() < 0.01);
    let reverse_tick = close_mid + std::time::Duration::from_millis(20);
    app.advance_animation_at(reverse_tick);
    assert!(app.animation_progress_at(reverse_tick) > visible_after_reverse);
    assert!(app.animation_progress_at(reverse_tick) < 1.0);
}

#[test]
fn compositor_motion_generations_are_nonzero_and_strictly_increment() {
    let mut app = test_app_with_board(TileBoard::default());
    let first = app.allocate_compositor_motion_generation();
    let second = app.allocate_compositor_motion_generation();
    assert_ne!(first, 0);
    assert_eq!(second, first + 1);
}

#[test]
fn compositor_motion_activity_is_owned_by_batch_completion() {
    let mut app = test_app_with_board(TileBoard::default());
    let t0 = Instant::now();
    app.begin_animation_at(AnimationKind::StartOpen, 240, t0);
    let generation = app.allocate_compositor_motion_generation();
    app.mark_compositor_motion_started(generation, t0);
    assert!(app.compositor_motion_active());
    // Natural springs can outlive the nominal duration. The App must keep the
    // retained visual in charge until the composition batch reports completion.
    assert!(!app.animation_active_at(t0 + std::time::Duration::from_millis(500)));
    assert!(app.compositor_motion_active());
    assert!(app.is_pure_window_motion());
    assert!(app.finish_compositor_motion(generation));
    assert!(!app.compositor_motion_active());
}

#[test]
fn clearing_the_presenter_settles_retained_motion_state() {
    let mut app = test_app_with_board(TileBoard::default());
    let t0 = Instant::now();
    app.begin_animation_at(AnimationKind::StartOpen, 240, t0);
    let generation = app.allocate_compositor_motion_generation();
    app.mark_compositor_motion_started(generation, t0);
    app.clear_window_presenter();
    assert!(!app.compositor_motion_active());
    assert_eq!(app.compositor_motion_active_generation, None);
    assert_eq!(app.compositor_motion_started_at, None);
}

#[test]
fn compositor_motion_ignores_stale_completion_and_settles_current_generation() {
    let mut app = test_app_with_board(TileBoard::default());
    let t0 = Instant::now();
    app.begin_animation_at(AnimationKind::StartOpen, 240, t0);
    let current = app.allocate_compositor_motion_generation();
    let stale = app.allocate_compositor_motion_generation();
    app.mark_compositor_motion_started(current, t0);
    assert!(!app.finish_compositor_motion(stale));
    assert_eq!(app.compositor_motion_active_generation, Some(current));
    assert!(app.finish_compositor_motion(current));
    assert_eq!(app.compositor_motion_active_generation, None);
    assert_eq!(app.compositor_motion_started_at, None);
    assert_eq!(app.animation_kind, AnimationKind::None);
    assert_eq!(app.animation_elapsed_ms, app.animation_duration_ms);
}

#[test]
fn compositor_motion_reverse_handoff_preserves_the_visible_value() {
    let mut app = test_app_with_board(TileBoard::default());
    let t0 = Instant::now();
    app.begin_animation_at(AnimationKind::StartOpen, 400, t0);
    let advanced = t0 + std::time::Duration::from_millis(100);
    app.advance_animation_at(advanced);
    let generation = app.allocate_compositor_motion_generation();
    app.mark_compositor_motion_started(generation, advanced);

    let reverse_at = advanced + std::time::Duration::from_millis(50);
    let visible_before = app.animation_progress_at(reverse_at);
    assert!((visible_before - 0.375).abs() < 0.001);
    app.begin_animation_at(AnimationKind::StartClose, 300, reverse_at);
    let visible_after = 1.0 - app.animation_progress_at(reverse_at);
    assert_eq!(app.compositor_motion_active_generation, None);
    assert_eq!(app.compositor_motion_started_at, None);
    assert!((visible_after - visible_before).abs() < 0.01);
}

#[test]
fn canceling_compositor_motion_banks_elapsed_time_before_handoff() {
    let mut app = test_app_with_board(TileBoard::default());
    let t0 = Instant::now();
    app.begin_animation_at(AnimationKind::StartOpen, 400, t0);
    let generation = app.allocate_compositor_motion_generation();
    app.mark_compositor_motion_started(generation, t0);
    let canceled_at = t0 + std::time::Duration::from_millis(125);
    assert_eq!(
        app.cancel_compositor_motion_at(canceled_at),
        Some(generation)
    );
    assert_eq!(app.animation_elapsed_ms, 125);
    assert_eq!(app.compositor_motion_active_generation, None);
    assert_eq!(app.compositor_motion_started_at, None);
}

#[test]
fn compositor_motion_suppresses_continuous_cpu_frames() {
    let mut app = test_app_with_board(TileBoard::default());
    app.begin_animation_at(AnimationKind::StartOpen, 10_000, Instant::now());
    let generation = app.allocate_compositor_motion_generation();
    app.mark_compositor_motion_started(generation, Instant::now());
    assert!(!app.needs_continuous_frames());
}

#[test]
fn settling_start_animation_clears_composition_state_and_animation_kind() {
    let mut app = test_app_with_board(TileBoard::default());
    app.begin_animation_at(AnimationKind::StartClose, 190, Instant::now());
    let generation = app.allocate_compositor_motion_generation();
    app.mark_compositor_motion_started(generation, Instant::now());
    app.settle_start_animation();
    assert_eq!(app.compositor_motion_active_generation, None);
    assert_eq!(app.compositor_motion_started_at, None);
    assert_eq!(app.animation_kind, AnimationKind::None);
    assert_eq!(app.animation_elapsed_ms, app.animation_duration_ms);
}

#[test]
fn start_frame_layout_removes_motion_margins_from_client_size() {
    let margins = (12, 34, 56, 78);
    assert_eq!(
        frame_size_from_client(bicktop_core::RunMode::Start, margins, 800, 600),
        (732, 488)
    );
    assert_eq!(
        frame_size_from_client(bicktop_core::RunMode::Start, margins, 10, 10),
        (1, 1)
    );
    assert_eq!(
        frame_size_from_client(bicktop_core::RunMode::Desktop, margins, 800, 600),
        (800, 600)
    );
}

#[test]
fn start_work_area_metrics_remove_only_the_top_frame_margin() {
    let margins = (12, 34, 56, 78);
    assert_eq!(
        work_area_metrics_in_frame(bicktop_core::RunMode::Start, margins, 700, 680, 620,),
        (646, 620)
    );
    assert_eq!(
        work_area_metrics_in_frame(bicktop_core::RunMode::Start, margins, 700, 10, 620,),
        (0, 620)
    );
    assert_eq!(
        work_area_metrics_in_frame(bicktop_core::RunMode::Desktop, margins, 700, 680, 620,),
        (680, 620)
    );
}

#[test]
fn status_toast_fades_after_three_and_half_seconds_and_clears() {
    let mut app = test_app_with_board(TileBoard::default());
    let started = Instant::now();
    app.status_text = "无法打开：权限不足".to_owned();
    app.status_is_error = true;
    assert!(app.advance_status_toast(started));
    assert_eq!(app.status_opacity, 0.0);
    assert!(app.advance_status_toast(started + std::time::Duration::from_millis(75)));
    assert!(app.status_opacity > 0.0 && app.status_opacity < 1.0);
    assert!(app.advance_status_toast(started + std::time::Duration::from_millis(3_500)));
    assert_eq!(app.status_opacity, 1.0);
    assert!(app.advance_status_toast(started + std::time::Duration::from_millis(3_650)));
    assert!((app.status_opacity - 0.5).abs() < 0.01);
    assert!(app.advance_status_toast(started + std::time::Duration::from_millis(3_800)));
    assert!(app.status_text.is_empty());
    assert!(app.status_started_at.is_none());
    assert!(!app.status_is_error);
}

#[test]
fn tile_hover_crossfades_between_targets_and_fades_out_on_leave() {
    let mut app = test_app_with_board(TileBoard {
        tiles: small_tiles(3),
        ..TileBoard::default()
    });
    app.hovered = Some(0);
    assert!(app.needs_continuous_frames());
    assert!(app.advance_animation_timelines(60));
    let first_progress = app.hover_progress();
    assert!(first_progress > 0.0 && first_progress < 1.0);

    app.hovered = Some(1);
    assert!(app.advance_animation_timelines(0));
    assert_eq!(app.hover_outgoing_tile, Some(0));
    assert_eq!(app.hover_visual_tile, Some(1));
    assert!(app.hover_outgoing_start_opacity > 0.0);
    assert_eq!(app.hover_elapsed_ms, 0);

    app.hovered = None;
    assert!(app.advance_animation_timelines(0));
    assert_eq!(app.hover_outgoing_tile, Some(1));
    assert!(app.hover_animation_running());
    app.advance_animation_timelines(200);
    assert_eq!(app.hover_outgoing_tile, None);
}

#[test]
fn rail_hover_and_press_release_keep_a_visible_settle_timeline() {
    let mut app = test_app_with_board(TileBoard::default());
    app.hovered_rail_item = Some(RailItem::Search);
    assert!(app.needs_continuous_frames());
    assert!(app.advance_animation_timelines(42));
    assert!(app.nav_hover_elapsed_ms > 0);
    app.hovered_rail_item = None;
    assert!(app.advance_animation_timelines(0));
    assert_eq!(app.nav_hover_outgoing_item, Some(RailItem::Search));
    assert!(app.nav_hover_outgoing_start_opacity > 0.0);

    app.pressed_rail_item = Some(RailItem::Power);
    assert!(app.advance_animation_timelines(83));
    app.pressed_rail_item = None;
    assert!(app.advance_animation_timelines(0));
    assert_eq!(app.nav_press_outgoing_item, Some(RailItem::Power));
    assert!(app.nav_press_outgoing_start_opacity > 0.99);
    app.advance_animation_timelines(100);
    assert_eq!(app.nav_press_outgoing_item, None);
}
