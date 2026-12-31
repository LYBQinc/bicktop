use super::*;
use std::collections::HashSet;

fn parse(arguments: &[&str]) -> Result<PngCli, String> {
    let owned: Vec<String> = arguments.iter().map(|value| (*value).to_owned()).collect();
    parse_png_cli(&owned)
}

fn temp_png(label: &str) -> PathBuf {
    offscreen::unique_temp_png(label)
}

#[test]
fn png_cli_accepts_any_order_and_defaults_progress_to_one() {
    let parsed = parse(&[
        "--size",
        "840x560",
        "--scale",
        "1.25",
        "--scenario",
        "motion",
        "--render-png",
        "artifacts/order.png",
    ])
    .expect("valid arguments");
    assert_eq!(parsed.path, PathBuf::from("artifacts/order.png"));
    assert_eq!(parsed.scenario, PngScenario::Motion);
    assert_eq!((parsed.width, parsed.height), (840, 560));
    assert!((parsed.scale - 1.25).abs() < f32::EPSILON);
    assert!((parsed.progress - 1.0).abs() < f32::EPSILON);

    let explicit = parse(&[
        "--render-png",
        "motion.png",
        "--scenario",
        "motion",
        "--size",
        "640x480",
        "--scale",
        "0.5",
        "--t",
        "0.5",
    ])
    .expect("explicit progress");
    assert!((explicit.progress - 0.5).abs() < f32::EPSILON);
}

#[test]
fn png_cli_rejects_malformed_and_duplicate_arguments() {
    let invalid: &[&[&str]] = &[
        &["--wat", "x"],
        &["--render-png", "a.png", "--render-png", "b.png"],
        &["--render-png", "a.png", "--scenario"],
        &["--render-png", "--scenario", "main"],
        &["--render-png", "a.png", "--scenario", "unknown"],
        &["--render-png", "a.png", "--size", "1920"],
        &["--render-png", "a.png", "--size", "0x1080"],
        &["--render-png", "a.png", "--size", "20000x1080"],
        &["--render-png", "a.png", "--scale", "0"],
        &["--render-png", "a.png", "--scale", "NaN"],
        &["--render-png", "a.png", "--t", "-0.1"],
        &["--render-png", "a.png", "--t", "1.1"],
        &["--render-png", "a.png", "--t", "NaN"],
        &["--render-png", "a.png", "--effect", "unknown"],
        &[
            "--render-png",
            "a.png",
            "--effect",
            "acrylic",
            "--effect",
            "liquid",
        ],
    ];
    for arguments in invalid {
        assert!(parse(arguments).is_err(), "should reject {arguments:?}");
    }
}

#[test]
fn png_cli_parses_all_background_effect_names() {
    for (name, expected) in [
        ("acrylic", bicktop_core::BackgroundEffect::Acrylic),
        ("custom", bicktop_core::BackgroundEffect::Custom),
        ("liquid", bicktop_core::BackgroundEffect::Liquid),
    ] {
        let parsed = parse(&[
            "--render-png",
            "effect.png",
            "--scenario",
            "background",
            "--size",
            "640x480",
            "--scale",
            "1",
            "--effect",
            name,
        ])
        .expect("valid effect");
        assert_eq!(parsed.effect, Some(expected));
    }
}

#[test]
fn png_cli_requires_required_parameters_and_accepts_tile_scenarios() {
    let missing_path = parse(&["--scenario", "main", "--size", "840x560", "--scale", "1.0"])
        .expect_err("missing output path");
    assert!(missing_path.contains("--render-png"));

    let missing_size = parse(&[
        "--render-png",
        "a.png",
        "--scenario",
        "main",
        "--scale",
        "1.0",
    ])
    .expect_err("missing size");
    assert!(missing_size.contains("--size"));

    for (scenario, expected) in [
        ("tiles-small", PngScenario::TilesSmall),
        ("tiles-medium", PngScenario::TilesMedium),
        ("tiles-wide", PngScenario::TilesWide),
        ("tiles-large", PngScenario::TilesLarge),
        ("tiles-mixed", PngScenario::TilesMixed),
        ("win10-reference", PngScenario::Win10Reference),
        ("tiles-drag", PngScenario::TilesDrag),
        ("tiles-settle", PngScenario::TilesSettle),
        ("tiles-reveal", PngScenario::TilesReveal),
        ("tiles-hover", PngScenario::TilesHover),
        ("tiles-press", PngScenario::TilesPress),
        ("tiles-live", PngScenario::TilesLive),
        ("tiles-folder-large", PngScenario::TilesFolderLarge),
        ("tiles-folder-wide", PngScenario::TilesFolderWide),
        ("tiles-scroll", PngScenario::TilesScroll),
        ("tiles-resize", PngScenario::TilesResize),
        ("tiles-new-group", PngScenario::TilesNewGroup),
        ("tiles-group-drag", PngScenario::TilesGroupDrag),
    ] {
        let parsed = parse(&[
            "--render-png",
            "a.png",
            "--scenario",
            scenario,
            "--size",
            "840x560",
            "--scale",
            "1.0",
        ])
        .expect("tile scenario is enabled in P2");
        assert_eq!(parsed.scenario, expected);
        assert_eq!(parsed.scenario.name(), scenario);
    }
}

#[test]
fn tile_scenarios_round_trip_through_wic_and_are_visually_distinct() {
    let scenarios = [
        PngScenario::TilesSmall,
        PngScenario::TilesMedium,
        PngScenario::TilesWide,
        PngScenario::TilesLarge,
        PngScenario::TilesMixed,
        PngScenario::Win10Reference,
    ];
    let mut pixel_frames = Vec::new();
    for scenario in scenarios {
        let path = temp_png(&format!("p2-{}", scenario.name()));
        let frame = Frame::render_model(&sample_model(scenario, 1.0, 1280, 720))
            .expect("render tile scenario");
        offscreen::write_png(&frame, &path).expect("write tile png");
        let decoded = offscreen::read_png(&path).expect("read tile png");
        let _ = std::fs::remove_file(&path);
        assert_eq!((decoded.width, decoded.height), (1280, 720));
        assert!(!part2::is_uniform(&decoded));
        let colors: HashSet<[u8; 4]> = decoded
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
            .collect();
        assert!(
            colors.len() >= 64,
            "{} should contain rich anti-aliased UI colors, got {}",
            scenario.name(),
            colors.len()
        );
        pixel_frames.push((scenario.name(), frame.pixels().to_vec()));
    }
    for left in 0..pixel_frames.len() {
        for right in left + 1..pixel_frames.len() {
            assert!(
                pixel_frames[left].1 != pixel_frames[right].1,
                "{} and {} must differ",
                pixel_frames[left].0,
                pixel_frames[right].0
            );
        }
    }
}

fn render_scenario_frame(scenario: PngScenario, progress: f32) -> Frame {
    render_scenario_frame_at(scenario, progress, 1280, 720)
}

fn render_scenario_frame_at(
    scenario: PngScenario,
    progress: f32,
    width: u32,
    height: u32,
) -> Frame {
    Frame::render_model(&sample_model(scenario, progress, width, height))
        .unwrap_or_else(|error| panic!("render {}: {error}", scenario.name()))
}

fn bgra_at(frame: &Frame, x: usize, y: usize) -> [u8; 4] {
    let width = frame.width() as usize;
    let offset = (y * width + x) * 4;
    let pixel = &frame.pixels()[offset..offset + 4];
    [pixel[0], pixel[1], pixel[2], pixel[3]]
}

fn color_distance(left: [u8; 4], right: [u8; 4]) -> u32 {
    left[..3]
        .iter()
        .zip(&right[..3])
        .map(|(left, right)| left.abs_diff(*right) as u32)
        .sum()
}

fn unique_color_count(frame: &Frame) -> usize {
    frame
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
        .collect::<HashSet<_>>()
        .len()
}

#[test]
fn synthetic_wide_board_uses_204_by_100_geometry() {
    let board = synthetic_tile_board(TilePreview::Wide);
    assert_eq!(board.tiles.len(), 8);
    assert!(board.tiles.iter().all(|tile| tile.size == TileSize::Wide));
    let placements = pack(&board.tiles, 6);
    assert_eq!(placements.len(), board.tiles.len());
    assert!(
        placements
            .iter()
            .all(|placement| placement.rect.width == 204.0 && placement.rect.height == 100.0)
    );
    assert_eq!((placements[0].rect.x, placements[0].rect.y), (0.0, 0.0));
    assert_eq!((placements[1].rect.x, placements[1].rect.y), (0.0, 104.0));
}

#[test]
fn win10_reference_has_expected_four_size_geometry_and_pixel_gaps() {
    let model = sample_model(PngScenario::Win10Reference, 1.0, 1920, 1080);
    let board = model.tile_board.as_ref();
    let count = |size| board.tiles.iter().filter(|tile| tile.size == size).count();
    assert_eq!(count(TileSize::Medium), 3);
    assert_eq!(count(TileSize::Wide), 1);
    assert_eq!(count(TileSize::Large), 1);
    assert_eq!(count(TileSize::Small), 4);

    let layout = pack_grouped(board, 6, model.geometry.grid.canvas_width_dip);
    assert_eq!(layout.groups.len(), 1);
    assert_eq!(layout.groups[0].header_rect.width, 308.0);
    assert_eq!(layout.groups[0].header_rect.y, 0.0);
    assert_eq!(layout.placements.len(), 9);
    assert_eq!(
        model.geometry.rail.right - model.geometry.rail.left,
        bicktop_core::NAV_RAIL_WIDTH_DIP.round() as i32
    );
    assert_eq!(
        model.geometry.grid.grid_top,
        bicktop_core::TILE_CANVAS_TOP_PADDING_DIP
    );
    assert!(model.geometry.grid.grid_left > model.geometry.rail.right as f32);
    let frame = Frame::render_model(&model).expect("render Win10 reference");
    let background_x = (model.geometry.grid.grid_left - 8.0).max(1.0) as usize;

    let selected = model.geometry.rail_item_rect(RailItem::ViewToggle);
    assert!(selected.bottom > selected.top);
    let _ = selected;

    for placement in &layout.placements {
        let bounds = grid_rect_to_window(model.geometry.grid, placement.rect, model.scroll);
        let sample_x = (bounds.left + 3.0).round() as usize;
        let sample_y = (bounds.top + 3.0).round() as usize;
        let tile_pixel = bgra_at(&frame, sample_x, sample_y);
        let background = bgra_at(&frame, background_x, sample_y);
        assert!(
            color_distance(tile_pixel, background) > 24,
            "tile {} interior should use its tile color at ({sample_x}, {sample_y})",
            placement.tile_index
        );
    }

    let wide = layout
        .placements
        .iter()
        .find(|placement| board.tiles[placement.tile_index].size == TileSize::Wide)
        .expect("wide placement");
    let large = layout
        .placements
        .iter()
        .find(|placement| board.tiles[placement.tile_index].size == TileSize::Large)
        .expect("large placement");
    assert!(
        (large.rect.y - (wide.rect.y + wide.rect.height) - bicktop_core::GRID_GAP_DIP).abs() < 0.01
    );
    let gap_y = (model.geometry.grid.grid_top
        + (wide.rect.y + wide.rect.height + 2.0) * model.geometry.grid.scale)
        .round() as usize;
    let gap_x = (model.geometry.grid.grid_left + (wide.rect.x + 20.0) * model.geometry.grid.scale)
        .round() as usize;
    assert_eq!(
        bgra_at(&frame, gap_x, gap_y),
        bgra_at(&frame, background_x, gap_y),
        "the 4 DIP gap between wide and large tiles must remain canvas background"
    );
}

#[test]
fn p3_scenarios_round_trip_through_wic_and_are_visually_distinct() {
    let scenarios = [
        PngScenario::TilesReveal,
        PngScenario::TilesHover,
        PngScenario::TilesPress,
        PngScenario::TilesLive,
        PngScenario::TilesFolderLarge,
        PngScenario::TilesFolderWide,
        PngScenario::TilesScroll,
        PngScenario::TilesResize,
        PngScenario::TilesNewGroup,
        PngScenario::TilesGroupDrag,
    ];
    let mut pixel_frames = Vec::new();
    for scenario in scenarios {
        let path = temp_png(&format!("p3-{}", scenario.name()));
        let frame = render_scenario_frame(scenario, 0.5);
        offscreen::write_png(&frame, &path).expect("write P3 tile png");
        let decoded = offscreen::read_png(&path).expect("read P3 tile png");
        let _ = std::fs::remove_file(&path);
        assert_eq!((decoded.width, decoded.height), (1280, 720));
        assert!(!part2::is_uniform(&decoded));
        let colors: HashSet<[u8; 4]> = decoded
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel[3]])
            .collect();
        assert!(
            colors.len() >= 64,
            "{} should contain rich anti-aliased UI colors, got {}",
            scenario.name(),
            colors.len()
        );
        pixel_frames.push((scenario.name(), frame.pixels().to_vec()));
    }
    for left in 0..pixel_frames.len() {
        for right in left + 1..pixel_frames.len() {
            assert!(
                pixel_frames[left].1 != pixel_frames[right].1,
                "{} and {} must differ",
                pixel_frames[left].0,
                pixel_frames[right].0
            );
        }
    }
}

#[test]
fn navigation_panels_render_over_the_tile_canvas_without_replacing_rail() {
    let baseline_model = sample_model(PngScenario::Win10Reference, 1.0, 1280, 720);
    let baseline = Frame::render_model(&baseline_model).expect("closed navigation frame");

    let mut open_model = sample_model(PngScenario::SearchOpen, 1.0, 1280, 720);
    {
        let s = open_model.settings.to_mut();
        s.run_mode = bicktop_core::RunMode::Desktop;
        s.background_effect = bicktop_core::BackgroundEffect::Custom;
    }
    open_model.hovered_rail_item = None;
    let content = open_model
        .geometry
        .nav_panel_content_viewport(NavPanel::Search)
        .expect("search content viewport");
    open_model.pointer_x = (content.left + content.right) / 2;
    open_model.pointer_y = content.top + 20;
    let open = Frame::render_model(&open_model).expect("open navigation frame");

    let changed = frame_difference(&baseline, &open);
    assert!(
        changed > 8_000,
        "search panel should visibly cover the canvas, changed {changed} pixels"
    );
    let panel = open_model.geometry.search_panel;
    let panel_pixel = bgra_at(&open, (panel.left + 8) as usize, (panel.top + 8) as usize);
    let expected = [
        bicktop_core::NAV_FLYOUT_RGB[2],
        bicktop_core::NAV_FLYOUT_RGB[1],
        bicktop_core::NAV_FLYOUT_RGB[0],
        255,
    ];
    assert!(
        color_distance(panel_pixel, expected) < 24,
        "panel interior should use the navigation surface color, got {panel_pixel:?}"
    );
    let list_rect = open_model.geometry.rail_item_rect(RailItem::ViewToggle);
    let rail_pixel = bgra_at(
        &open,
        (open_model.geometry.rail.right / 2) as usize,
        (list_rect.bottom + 24) as usize,
    );
    assert!(
        color_distance(
            rail_pixel,
            [
                bicktop_core::NAV_RAIL_RGB[2],
                bicktop_core::NAV_RAIL_RGB[1],
                bicktop_core::NAV_RAIL_RGB[0],
                255
            ]
        ) < 30,
        "rail should stay visually distinct beside the panel, got {rail_pixel:?}"
    );
}

#[test]
fn p3_reveal_keyframes_stagger_tiles_into_view() {
    let frames: Vec<Frame> = [0.0, 0.5, 1.0]
        .into_iter()
        .map(|progress| render_scenario_frame(PngScenario::TilesReveal, progress))
        .collect();
    assert!(frame_difference(&frames[0], &frames[1]) > 500);
    assert!(frame_difference(&frames[1], &frames[2]) > 500);
    assert!(frame_difference(&frames[0], &frames[2]) > 1_000);
    for frame in frames {
        assert!(!frame.pixels().is_empty());
    }
}

#[test]
fn p3_hover_keyframes_animate_reveal_and_spotlight() {
    let frames: Vec<Frame> = [0.0, 0.5, 1.0]
        .into_iter()
        .map(|progress| render_scenario_frame(PngScenario::TilesHover, progress))
        .collect();
    assert!(frame_difference(&frames[0], &frames[1]) > 20);
    assert!(frame_difference(&frames[1], &frames[2]) > 20);
    assert!(frame_difference(&frames[0], &frames[2]) > 50);

    let model = sample_model(PngScenario::TilesHover, 1.0, 1280, 720);
    let hovered = model.hovered.expect("hover target");
    let center = synthetic_tile_center(&model.geometry, model.tile_board.as_ref(), hovered, 0.0)
        .expect("tile center");
    assert_eq!((model.pointer_x, model.pointer_y), center);
}

#[test]
fn p3_press_keyframes_cover_compression_and_rebound_overshoot() {
    let models = [0.0_f32, 0.2, 0.5, 1.0]
        .map(|progress| synthetic_render_model(PngScenario::TilesPress, progress, 1280, 720, 1.0));
    let target = models[0].tile_board.tiles[1].id.clone();
    let scales = models.map(|model| model.press_scale_for_tile(&target).0);
    assert!((scales[0] - 1.0).abs() < 0.0001, "press starts at rest");
    assert!((scales[1] - TILE_PRESS_SCALE).abs() < 0.0001);
    assert!(scales[2] > 1.0 && scales[2] <= 1.016);
    assert!((scales[3] - 1.0).abs() < 0.0001);

    let frames: Vec<Frame> = [0.0, 0.2, 0.5, 1.0]
        .into_iter()
        .map(|progress| render_scenario_frame(PngScenario::TilesPress, progress))
        .collect();
    assert!(frame_difference(&frames[0], &frames[1]) > 50);
    assert!(frame_difference(&frames[1], &frames[2]) > 50);
    assert!(frame_difference(&frames[2], &frames[3]) > 50);
    assert!(frame_difference(&frames[0], &frames[3]) < 50);
}

#[test]
fn folder_tiles_render_statically_without_live_face_swaps() {
    let frames: Vec<Frame> = [0.0, 0.5, 1.0]
        .into_iter()
        .map(|progress| render_scenario_frame(PngScenario::TilesLive, progress))
        .collect();
    assert_eq!(frame_difference(&frames[0], &frames[1]), 0);
    assert_eq!(frame_difference(&frames[1], &frames[2]), 0);
}

mod part2;
mod part3;

fn frame_difference(left: &Frame, right: &Frame) -> usize {
    left.pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(right.pixels().as_chunks::<4>().0)
        .filter(|(left, right)| left != right)
        .count()
}

fn sample_model<'a>(
    scenario: PngScenario,
    progress: f32,
    width: u32,
    height: u32,
) -> RenderModel<'a> {
    synthetic_render_model(scenario, progress, width, height, 1.0)
}
