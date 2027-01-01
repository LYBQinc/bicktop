use super::*;
use crate::app::WallpaperCache;

pub(super) fn render_png_cli(cli: PngCli) -> Result<(), String> {
    let render_scale = cli.scale.max(0.75);
    let background = (cli.background_sigma.is_some()
        || cli.background_tint_opacity.is_some()
        || cli.background_noise.is_some()
        || cli.effect.is_some()
        || cli.liquid_radius.is_some())
    .then_some(PngBackgroundOverrides {
        sigma: cli.background_sigma,
        tint_opacity: cli.background_tint_opacity,
        noise: cli.background_noise,
        effect: cli.effect,
        liquid_radius: cli.liquid_radius,
    });
    let model = synthetic_render_model_with_options(
        cli.scenario,
        cli.progress,
        cli.width,
        cli.height,
        render_scale,
        background,
    );
    let frame = Frame::render_model(&model)?;
    offscreen::write_png(&frame, &cli.path)?;
    println!(
        "已写出 PNG：{}x{} · scenario={} · scale={:.2} · t={:.2}",
        cli.width,
        cli.height,
        cli.scenario.name(),
        cli.scale,
        cli.progress
    );
    println!(
        "geometry={{\"search_top\":{},\"search_bottom\":{},\"search_left\":{},\"search_right\":{},\"rail_right\":{},\"work_bottom\":{},\"power_top\":{},\"power_bottom\":{},\"power_button_top\":{}}}",
        model.geometry.search_panel.top,
        model.geometry.search_panel.bottom,
        model.geometry.search_panel.left,
        model.geometry.search_panel.right,
        model.geometry.rail.right,
        model.geometry.work_area_bottom,
        model.geometry.power_panel.top,
        model.geometry.power_panel.bottom,
        model.geometry.power_button.top
    );
    Ok(())
}

pub(super) fn synthetic_render_model<'a>(
    scenario: PngScenario,
    progress: f32,
    width: u32,
    height: u32,
    render_scale: f32,
) -> RenderModel<'a> {
    synthetic_render_model_with_options(scenario, progress, width, height, render_scale, None)
}

fn synthetic_render_model_with_options<'a>(
    scenario: PngScenario,
    progress: f32,
    width: u32,
    height: u32,
    render_scale: f32,
    background: Option<PngBackgroundOverrides>,
) -> RenderModel<'a> {
    let progress = progress.clamp(0.0, 1.0);
    let run_mode = match scenario {
        PngScenario::DesktopMode => RunMode::Desktop,
        PngScenario::MainLiquidScenic => RunMode::Start,
        PngScenario::StartFullscreen | PngScenario::StartPartial | PngScenario::StartAnimation => {
            RunMode::Start
        }
        _ => RunMode::Desktop,
    };
    let geometry = crate::app::compute_geometry_for_mode(
        (width as i32, height as i32),
        render_scale,
        DEFAULT_GROUP_UNITS,
        DEFAULT_TILE_SCALE,
        (height as i32, height as i32),
        run_mode,
    );
    let tile_preview = scenario.tile_preview();
    let (tile_board, active_tile_drag, tile_drag_settle, active_group_drag) =
        synthetic_scenario_tile_state(scenario, progress, geometry.grid.canvas_width_dip);
    let search_results = bicktop_core::search_tiles(&tile_board, "");
    let list_model = build_list_view(&tile_board, ListSortMode::Type, false, 1_700_000_000_000);
    let size_transition = (scenario == PngScenario::TilesResize)
        .then(|| synthetic_resize_transition(&geometry.grid, &tile_board, progress))
        .flatten();
    let canvas_scrollbar = canvas_scrollbar_geometry(
        &geometry.grid,
        geometry.grid.content_height_dip(&tile_board),
    );
    let mut selection = TileSelection::default();
    let selection_index = match scenario {
        PngScenario::List
        | PngScenario::SearchOpen
        | PngScenario::SearchEmpty
        | PngScenario::Power
        | PngScenario::ViewTransition
        | PngScenario::RailHover
        | PngScenario::Background
        | PngScenario::BackgroundUnderlay
        | PngScenario::DesktopMode
        | PngScenario::StartFullscreen
        | PngScenario::StartPartial
        | PngScenario::StartAnimation
        | PngScenario::TilesReveal
        | PngScenario::TilesResize
        | PngScenario::TilesNewGroup
        | PngScenario::TilesGroupDrag
        | PngScenario::Win10Reference => None,
        PngScenario::TilesLive | PngScenario::TilesFolderLarge | PngScenario::TilesFolderWide => {
            Some(0)
        }
        _ => tile_board
            .tiles
            .len()
            .checked_sub(1)
            .map(|last| 1.min(last)),
    };
    if let Some(index) = selection_index {
        selection.click(index, false, false);
    }

    let default_hovered = tile_board
        .tiles
        .len()
        .checked_sub(1)
        .map(|last| 2.min(last));
    let hovered = match scenario {
        PngScenario::List
        | PngScenario::SearchOpen
        | PngScenario::SearchEmpty
        | PngScenario::Power
        | PngScenario::ViewTransition
        | PngScenario::RailHover
        | PngScenario::TilesReveal
        | PngScenario::TilesPress
        | PngScenario::TilesLive
        | PngScenario::TilesFolderLarge
        | PngScenario::TilesFolderWide
        | PngScenario::TilesScroll
        | PngScenario::TilesResize
        | PngScenario::TilesNewGroup
        | PngScenario::TilesGroupDrag => None,
        PngScenario::Win10Reference => Some(1),
        _ => default_hovered,
    };

    let (pressed_tile_id, rebound) = synthetic_press_state(scenario, progress, &tile_board);
    let pressed_tile_elapsed_ms = if pressed_tile_id.is_some() {
        ((progress / 0.2).clamp(0.0, 1.0) * PRESS_ENTER_MS as f32).round() as u32
    } else {
        0
    };
    let reveal_enabled = matches!(
        scenario,
        PngScenario::Motion
            | PngScenario::TilesSmall
            | PngScenario::TilesMedium
            | PngScenario::TilesWide
            | PngScenario::TilesLarge
            | PngScenario::TilesMixed
            | PngScenario::TilesReveal
    );
    let reveal_timeline = RevealTimeline::new(if reveal_enabled { 1.0 } else { 0.0 });
    let reveal_elapsed_ms = (reveal_timeline.total_duration_ms() as f32 * progress).round() as u32;

    let (animation_kind, animation_progress) = match scenario {
        PngScenario::Motion
        | PngScenario::TilesSmall
        | PngScenario::TilesMedium
        | PngScenario::TilesWide
        | PngScenario::TilesLarge
        | PngScenario::TilesMixed => (AnimationKind::Navigation, progress),
        _ => (AnimationKind::None, 1.0),
    };
    let status = "";

    let mut folder_snapshots = HashMap::new();
    let mut folder_list_scroll = HashMap::new();
    let mut folder_scrollbar_idle_ms = HashMap::new();
    let mut folder_scrollbar_hovered_key: Option<String> = None;
    let mut selected_folder_row: Option<FolderRowSelection> = None;
    let mut hovered_folder_row: Option<(usize, usize)> = None;
    let mut folder_scrollbar_drag: Option<FolderScrollbarDrag> = None;
    let mut live_tile_phases = HashMap::new();
    let mut live_clock_ms = 0u64;
    let mut live_transition_ms = 0u32;
    let mut scroll = 0.0f32;
    let mut canvas_scrollbar_opacity = 1.0f32;
    let mut canvas_scrollbar_expanded = false;
    let mut pointer_x = -64i32;
    let mut pointer_y = -64i32;
    let mut hovered_group_header = None;

    match scenario {
        PngScenario::TilesLive => {
            let live_folder_indices: Vec<usize> = tile_board
                .tiles
                .iter()
                .enumerate()
                .filter_map(|(index, tile)| {
                    (tile.live_enabled
                        && tile.kind == TileSourceKind::Folder
                        && matches!(
                            tile.size,
                            TileSize::Medium | TileSize::Wide | TileSize::Large
                        ))
                    .then_some(index)
                })
                .collect();
            for (position, index) in live_folder_indices.into_iter().enumerate() {
                let Some(tile) = tile_board.tiles.get(index) else {
                    continue;
                };
                let phase = match position {
                    0 | 2 => Some(0),
                    1 => Some(5_810),
                    _ => None,
                };
                live_tile_phases.insert(tile.id.clone(), phase);
                folder_snapshots.insert(
                    folder_snapshot_key(&tile.target),
                    synthetic_folder_snapshot(&tile.target, 28),
                );
            }
            live_clock_ms = (progress * LIVE_TILE_TRANSITION_MS as f32).round() as u64;
            live_transition_ms = LIVE_TILE_TRANSITION_MS;
        }
        PngScenario::TilesFolderLarge | PngScenario::TilesFolderWide => {
            if let Some(tile) = tile_board.tiles.first() {
                let key = folder_snapshot_key(&tile.target);
                let snapshot = synthetic_folder_snapshot(&tile.target, 36);
                let base_scroll = if scenario == PngScenario::TilesFolderWide {
                    44.0
                } else {
                    128.0
                };
                let list_scroll = base_scroll + progress * 96.0;
                let selected_row = if scenario == PngScenario::TilesFolderWide {
                    (list_scroll / bicktop_core::FOLDER_LIST_ROW_DIP).floor() as usize
                } else {
                    12
                };
                let selected_entry = snapshot
                    .entries
                    .get(selected_row)
                    .map(|entry| entry.path.to_string_lossy().into_owned());
                folder_snapshots.insert(key.clone(), snapshot);
                folder_list_scroll.insert(key.clone(), list_scroll);
                folder_scrollbar_idle_ms.insert(key.clone(), 0);
                folder_scrollbar_hovered_key = Some(key);
                selected_folder_row = selected_entry.map(|entry_target| FolderRowSelection {
                    tile_index: 0,
                    entry_target,
                });
                hovered_folder_row = Some((
                    0,
                    if scenario == PngScenario::TilesFolderWide {
                        selected_row + 1
                    } else {
                        7 + (progress * 3.0).round() as usize
                    },
                ));
                folder_scrollbar_drag = Some(FolderScrollbarDrag {
                    tile_index: 0,
                    grab_offset_dip: 2.0,
                });
                live_tile_phases.insert(tile.id.clone(), Some(0));
                live_clock_ms = 1_000;
                live_transition_ms = LIVE_TILE_TRANSITION_MS;
            }
        }
        PngScenario::TilesNewGroup => {
            if let Some(drag) = active_tile_drag.as_ref() {
                let grid = geometry.grid;
                pointer_x =
                    (grid.grid_left + drag.pointer_viewport_dip.0 * grid.scale).round() as i32;
                pointer_y =
                    (grid.grid_top + drag.pointer_viewport_dip.1 * grid.scale).round() as i32;
            }
        }
        PngScenario::TilesGroupDrag => {
            if let Some(drag) = active_group_drag.as_ref() {
                let grid = geometry.grid;
                pointer_x =
                    (grid.grid_left + drag.pointer_viewport_dip.0 * grid.scale).round() as i32;
                pointer_y =
                    (grid.grid_top + drag.pointer_viewport_dip.1 * grid.scale).round() as i32;
            }
        }
        PngScenario::TilesScroll => {
            if let Some(scrollbar) = canvas_scrollbar {
                scroll = progress * scrollbar.max_scroll_dip();
                canvas_scrollbar_expanded = progress >= 0.35;
                if progress > 0.6 {
                    let fade_progress = ((progress - 0.6) / 0.4).clamp(0.0, 1.0);
                    let idle_ms = bicktop_core::tile_ui::SCROLLBAR_IDLE_FADE_MS
                        + (fade_progress * bicktop_core::tile_ui::SCROLLBAR_FADE_DURATION_MS as f32)
                            .round() as u32;
                    canvas_scrollbar_opacity = scrollbar_opacity(idle_ms, false);
                }
            }
        }
        PngScenario::TilesHover => {
            if let Some(index) = hovered
                && let Some((x, y)) = synthetic_tile_center(&geometry, &tile_board, index, scroll)
            {
                pointer_x = x;
                pointer_y = y;
            }
        }
        PngScenario::Win10Reference => {
            hovered_group_header = Some(0);
            if let Some((x, y)) = synthetic_tile_center(&geometry, &tile_board, 1, scroll) {
                pointer_x = x;
                pointer_y = y;
            }
        }
        _ => {}
    }

    let _ = (
        folder_snapshots,
        folder_list_scroll,
        folder_scrollbar_idle_ms,
        folder_scrollbar_hovered_key,
        selected_folder_row,
        hovered_folder_row,
        folder_scrollbar_drag,
        live_tile_phases,
        live_clock_ms,
        live_transition_ms,
    );

    let mut model = RenderModel {
        width,
        height,
        scale: geometry.scale,
        wallpaper: None,
        system_material: false,
        geometry,
        tile_board: Cow::Owned(tile_board),
        installed_apps: &[],
        size_transition: size_transition.map(Cow::Owned),
        tile_preview,

        selection,
        active_tile_drag,
        active_tile_resize: None,
        active_group_drag,
        active_marquee: None,
        tile_drag_settle,
        icons: None,
        hovered,
        hover_progress: if hovered.is_some() { progress } else { 0.0 },
        hover_visual_tile: hovered,
        hover_outgoing_tile: None,
        hover_outgoing_opacity: 0.0,
        pressed_tile_id: pressed_tile_id.map(Cow::Owned),
        pressed_tile_elapsed_ms,
        press_enter_duration_ms: PRESS_ENTER_MS,
        rebound: rebound.map(Cow::Owned),
        reveal: RevealSource::Synthetic {
            timeline: reveal_timeline,
            elapsed_ms: reveal_elapsed_ms,
        },
        hovered_group_header,
        scroll,
        canvas_scrollbar,
        canvas_scrollbar_opacity,
        canvas_scrollbar_expanded,
        status_text: Cow::Borrowed(status),
        status_opacity: 1.0,
        nav_panel: NavPanel::Closed,
        closing_nav_panel: None,
        hovered_rail_item: None,
        pressed_rail_item: None,
        nav_hover_elapsed_ms: 0,
        nav_hover_duration_ms: 0,
        nav_press_elapsed_ms: 0,
        nav_press_duration_ms: 0,
        nav_hover_visual_item: None,
        nav_hover_outgoing_item: None,
        nav_hover_outgoing_opacity: 0.0,
        nav_press_visual_item: None,
        nav_press_outgoing_item: None,
        nav_press_outgoing_opacity: 0.0,
        nav_press_outgoing_scale: 1.0,
        nav_panel_elapsed_ms: 0,
        nav_panel_duration_ms: 0,
        view_mode: ViewMode::Tiles,
        previous_view: None,
        view_transition_elapsed_ms: 0,
        view_transition_duration_ms: 0,
        view_transition_old_opacity: 1.0,
        search_query: Cow::Borrowed(""),
        ime_composition: Cow::Borrowed(""),
        import_mode: false,
        expanded_tile_folder: None,
        folder_child_drag: None,
        start_tree_drag: None,
        tile_folder_expand_progress: 1.0,
        search_results: Cow::Owned(search_results),
        search_selection: None,
        search_scroll_dip: 0.0,
        hovered_search_row: None,
        pressed_search_row: None,
        sys_search_results: Cow::Owned(bicktop_core::SysSearchResults::default()),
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
        settings: Cow::Owned(Settings::default()),
        power_selection: 0,
        hovered_power_row: None,
        pressed_power_row: None,
        account_selection: 0,
        hovered_account_row: None,
        pressed_account_row: None,
        rail_expand_progress: 0.0,
        start_app_tree: &[],
        start_tree_expanded_folders: {
            static EMPTY_SET: std::sync::LazyLock<std::collections::HashSet<String>> =
                std::sync::LazyLock::new(std::collections::HashSet::new);
            &EMPTY_SET
        },
        start_tree_scroll_dip: 0.0,
        pressed_start_tree_row: None,
        start_tree_scrollbar_opacity: 0.0,
        start_tree_hover_visual_row: None,
        start_tree_hover_progress: 0.0,
        start_tree_hover_outgoing_row: None,
        start_tree_hover_outgoing_opacity: 0.0,
        user_display_name: "Tester",
        list_model: Cow::Owned(list_model),
        list_scroll_dip: 0.0,
        hovered_list_tile: None,
        pressed_list_tile: None,
        list_sort_open: false,
        hovered_list_control: None,
        pressed_list_control: None,
        hovered_letter_index: None,
        hovered_list_header: None,
        letter_index_open: false,
        shell_focus_target: ShellFocusTarget::Canvas,
        keyboard_focus_visible: false,
        pointer_x,
        pointer_y,

        animation_kind,
        animation_progress,
        rename_tile: None,
        rename_group: (scenario == PngScenario::TilesNewGroup).then_some("group-1"),
        rename_text: (scenario == PngScenario::TilesNewGroup).then_some(""),
        tile_corner_radius_dip: bicktop_core::DEFAULT_TILE_CORNER_RADIUS_DIP,
        tile_color_mode: TileColorMode::IconDerived,
        context_menu: None,
        closing_context_menu: None,
        context_menu_enter_duration_ms: 0,
        context_menu_exit_elapsed_ms: 0,
        context_menu_exit_duration_ms: 0,
        gpu_window_motion: false,
        gpu_liquid_rendered: false,
    };
    apply_synthetic_p3_5_scenario(&mut model, scenario, progress, width, height, background);
    model
}

pub(super) fn apply_synthetic_p3_5_scenario(
    model: &mut RenderModel<'_>,
    scenario: PngScenario,
    progress: f32,
    width: u32,
    height: u32,
    background_overrides: Option<PngBackgroundOverrides>,
) {
    let elapsed = |duration: u32| (duration as f32 * progress.clamp(0.0, 1.0)).round() as u32;
    if let Some(overrides) = background_overrides {
        let mut settings = model.settings.as_ref().clone();
        if let Some(effect) = overrides.effect {
            settings.select_background_effect(effect);
        }
        if let Some(sigma) = overrides.sigma {
            settings.blur_sigma = sigma;
        }
        if let Some(opacity) = overrides.tint_opacity {
            settings.tint_opacity = opacity;
        }
        if let Some(noise) = overrides.noise {
            settings.noise = noise;
        }
        if let Some(radius) = overrides.liquid_radius {
            settings.liquid_glass_radius_dip = radius;
        }
        model.settings = Cow::Owned(settings);
    }
    match scenario {
        PngScenario::List => {
            model.view_mode = ViewMode::List;
            model.selection = TileSelection::default();
            model.list_model = Cow::Owned(build_list_view(
                model.tile_board.as_ref(),
                model.settings.list_sort_mode,
                model.settings.list_sort_descending,
                1_700_000_000_000,
            ));
            let entry_count = model.list_model.entry_count();
            let hover_entry = entry_count
                .checked_sub(1)
                .map(|last| 2.min(last))
                .and_then(|entry_index| {
                    model
                        .list_model
                        .groups
                        .iter()
                        .flat_map(|group| group.entries.iter())
                        .nth(entry_index)
                })
                .map(|entry| entry.tile_index);
            model.hovered_list_tile = hover_entry;
            model.pressed_list_tile = None;
            model.list_scroll_dip = 0.0;
            model.letter_index_open = false;
        }
        PngScenario::SearchOpen => {
            let query = "Design";
            let results = bicktop_core::search_tiles(model.tile_board.as_ref(), query);
            let sys_results = bicktop_core::query_system_search(
                &bicktop_core::builtin_settings_items(),
                model.tile_board.as_ref(),
                &bicktop_core::RecentSearchHistory::default(),
                query,
                bicktop_core::SysSearchCategory::All,
                0,
            );
            let sys_count = sys_results.count();
            let result_count = results.result_count();
            model.nav_panel = NavPanel::Search;
            model.hovered_rail_item = None;
            model.nav_panel_duration_ms = bicktop_core::NAV_PANEL_ENTER_MS;
            model.nav_panel_elapsed_ms = elapsed(bicktop_core::NAV_PANEL_ENTER_MS);
            model.search_query = Cow::Owned(query.to_owned());
            model.search_results = Cow::Owned(results);
            model.search_selection = (result_count > 0).then_some(0);
            model.hovered_search_row = (result_count > 1).then_some(1);
            model.search_scroll_dip = 0.0;
            model.sys_search_results = Cow::Owned(sys_results);
            model.sys_search_selected = (sys_count > 0).then_some(0);
            model.sys_search_hovered_row = (sys_count > 1).then_some(1);
            model.sys_search_scroll_dip = 0.0;
            model.shell_focus_target = ShellFocusTarget::SearchInput;
            model.keyboard_focus_visible = true;
        }
        PngScenario::SearchEmpty => {
            let query = "zzzz-no-match";
            let results = bicktop_core::search_tiles(model.tile_board.as_ref(), query);
            let sys_results = bicktop_core::query_system_search(
                &bicktop_core::builtin_settings_items(),
                model.tile_board.as_ref(),
                &bicktop_core::RecentSearchHistory::default(),
                query,
                bicktop_core::SysSearchCategory::All,
                0,
            );
            let sys_count = sys_results.count();
            model.nav_panel = NavPanel::Search;
            model.hovered_rail_item = None;
            model.nav_panel_duration_ms = bicktop_core::NAV_PANEL_ENTER_MS;
            model.nav_panel_elapsed_ms = elapsed(bicktop_core::NAV_PANEL_ENTER_MS);
            model.search_query = Cow::Owned(query.to_owned());
            model.search_results = Cow::Owned(results);
            model.search_selection = None;
            model.hovered_search_row = None;
            model.search_scroll_dip = 0.0;
            model.sys_search_results = Cow::Owned(sys_results);
            model.sys_search_selected = (sys_count > 0).then_some(0);
            model.sys_search_hovered_row = None;
            model.sys_search_scroll_dip = 0.0;
            model.shell_focus_target = ShellFocusTarget::SearchInput;
            model.keyboard_focus_visible = true;
        }
        PngScenario::Power => {
            model.nav_panel = NavPanel::Power;
            model.hovered_rail_item = Some(RailItem::Power);
            model.nav_panel_duration_ms = bicktop_core::NAV_POWER_ENTER_MS;
            model.nav_panel_elapsed_ms = elapsed(bicktop_core::NAV_POWER_ENTER_MS);
            model.power_selection = 1;
            model.hovered_power_row = Some(2);
            model.shell_focus_target = ShellFocusTarget::PowerRow(1);
            model.keyboard_focus_visible = true;
        }
        PngScenario::ViewTransition => {
            model.view_mode = ViewMode::List;
            model.list_model = Cow::Owned(build_list_view(
                model.tile_board.as_ref(),
                model.settings.list_sort_mode,
                model.settings.list_sort_descending,
                1_700_000_000_000,
            ));
            model.previous_view = Some(ViewMode::Tiles);
            model.view_transition_duration_ms = NAV_VIEW_TRANSITION_MS;
            model.view_transition_elapsed_ms = elapsed(NAV_VIEW_TRANSITION_MS);
            model.view_transition_old_opacity = 1.0;
            model.selection = TileSelection::default();
            model.selection.click(0, false, false);
        }
        PngScenario::RailHover => {
            model.hovered_rail_item = Some(RailItem::Downloads);
            model.nav_hover_duration_ms = NAV_RAIL_HOVER_MS;
            model.nav_hover_elapsed_ms = elapsed(NAV_RAIL_HOVER_MS);
            let rail_item = model.geometry.rail_item_rect(RailItem::Downloads);
            model.pointer_x =
                ((rail_item.left + rail_item.right) / 2).min(width.saturating_sub(1) as i32);
            model.pointer_y =
                ((rail_item.top + rail_item.bottom) / 2).min(height.saturating_sub(1) as i32);
        }
        PngScenario::Background => {
            inject_synthetic_wallpaper(model, width, height, false);
        }
        PngScenario::BackgroundUnderlay => {
            inject_synthetic_wallpaper(model, width, height, true);
        }
        PngScenario::MainLiquidScenic => {
            model.settings.to_mut().run_mode = RunMode::Start;
            model
                .settings
                .to_mut()
                .select_background_effect(BackgroundEffect::Liquid);
            inject_synthetic_scenic_wallpaper(model, width, height);
        }
        PngScenario::DesktopMode => {
            model.settings.to_mut().run_mode = RunMode::Desktop;
            inject_synthetic_wallpaper(model, width, height, false);
        }
        PngScenario::StartFullscreen => {
            model.settings.to_mut().run_mode = RunMode::Start;
            model.settings.to_mut().start_fullscreen = true;
            model.nav_panel = NavPanel::Search;
            model.nav_panel_duration_ms = 300;
            model.nav_panel_elapsed_ms = 300;
        }
        PngScenario::StartPartial => {
            model.settings.to_mut().run_mode = RunMode::Start;
            model.settings.to_mut().start_fullscreen = false;
            model.nav_panel = NavPanel::Search;
            model.nav_panel_duration_ms = 300;
            model.nav_panel_elapsed_ms = 300;
        }
        PngScenario::StartAnimation => {
            model.settings.to_mut().run_mode = RunMode::Start;
            model.settings.to_mut().start_fullscreen = false;
            model.nav_panel = NavPanel::Search;
            model.nav_panel_duration_ms = 300;
            model.nav_panel_elapsed_ms = 300;
            model.settings.to_mut().start_animation = bicktop_core::StartAnimation::Slide;
            model.animation_kind = AnimationKind::StartOpen;
            model.animation_progress = progress;
            inject_synthetic_wallpaper(model, width, height, false);
        }
        _ => {}
    }
    model.nav_hover_visual_item = model.hovered_rail_item;
    model.nav_press_visual_item = model.pressed_rail_item;
    if background_overrides.is_some()
        && matches!(
            scenario,
            PngScenario::Main | PngScenario::SearchOpen | PngScenario::StartPartial
        )
    {
        inject_synthetic_wallpaper(model, width, height, false);
    }
}

fn inject_synthetic_wallpaper(
    model: &mut RenderModel<'_>,
    width: u32,
    height: u32,
    underlay_only: bool,
) {
    let _com = crate::gfx::ComGuard::new();
    let mut cache = WallpaperCache::default();
    match cache.refresh_synthetic(
        width,
        height,
        &model.geometry,
        model.settings.as_ref(),
        0x5044_4C33,
    ) {
        Ok(mut background) => {
            if underlay_only {
                background.pixels.clone_from(&background.underlay_pixels);
            }
            model.wallpaper = Some(Cow::Owned(background));
        }
        Err(error) => eprintln!("synthetic wallpaper injection failed: {error}"),
    }
}

fn inject_synthetic_scenic_wallpaper(model: &mut RenderModel<'_>, width: u32, height: u32) {
    let _com = crate::gfx::ComGuard::new();
    let mut cache = WallpaperCache::default();
    match cache.refresh_synthetic_scenic(width, height, &model.geometry, model.settings.as_ref()) {
        Ok(background) => model.wallpaper = Some(Cow::Owned(background)),
        Err(error) => eprintln!("scenic synthetic wallpaper injection failed: {error}"),
    }
}
pub(super) fn synthetic_press_state(
    scenario: PngScenario,
    progress: f32,
    board: &TileBoard,
) -> (Option<String>, Option<TileReboundState>) {
    if scenario != PngScenario::TilesPress {
        return (None, None);
    }
    let Some(tile) = board.tiles.get(1).or_else(|| board.tiles.first()) else {
        return (None, None);
    };
    let tile_id = tile.id.clone();
    if progress <= 0.2 {
        return (Some(tile_id), None);
    }
    let duration_ms = press_rebound_duration_ms();
    let release_progress = ((progress - 0.2) / 0.8).clamp(0.0, 1.0);
    let elapsed_ms = (release_progress * duration_ms as f32).round() as u32;
    (
        None,
        Some(TileReboundState {
            tile_id,
            elapsed_ms: elapsed_ms.min(duration_ms),
            duration_ms,
            start_scale: TILE_PRESS_SCALE,
        }),
    )
}

pub(super) fn synthetic_tile_center(
    geometry: &UiGeometry,
    board: &TileBoard,
    tile_index: usize,
    scroll_dip: f32,
) -> Option<(i32, i32)> {
    let layout = pack_grouped(board, geometry.grid.columns, geometry.grid.canvas_width_dip);
    let placement = layout
        .placements
        .iter()
        .find(|placement| placement.tile_index == tile_index)?;
    let bounds = grid_rect_to_window(geometry.grid, placement.rect, scroll_dip);
    Some((
        ((bounds.left + bounds.right) * 0.5).round() as i32,
        ((bounds.top + bounds.bottom) * 0.5).round() as i32,
    ))
}

pub(super) fn synthetic_folder_snapshot(target: &str, count: usize) -> FolderSnapshot {
    let entries = (0..count)
        .map(|index| {
            let is_folder = index % 4 == 0;
            let name = if is_folder {
                format!("Module-{:02}", index / 4 + 1)
            } else {
                let extension = match index % 4 {
                    1 => "txt",
                    2 => "png",
                    _ => "json",
                };
                format!("item-{index:02}.{extension}")
            };
            FolderEntry {
                name: name.clone(),
                path: PathBuf::from(target).join(name),
                kind: if is_folder {
                    TileSourceKind::Folder
                } else {
                    TileSourceKind::File
                },
                size_bytes: (!is_folder).then_some((index as u64 + 3) * 16_384),
                modified: None,
            }
        })
        .collect();
    FolderSnapshot {
        path: PathBuf::from(target),
        entries,
        total_hint: count,
        plus_count: 0,
        issue: None,
    }
}
