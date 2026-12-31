use std::path::PathBuf;

use bicktop_core::{RailItem, SettingsStore, TileBoard, TileBoardStore};

use crate::app::{settings_path, tiles_path};

/// Stable, headless text representation of the main window state used by the
/// P3.5 acceptance script. It never opens a window or invokes shell actions.
pub fn run_from_args() -> Option<Result<(), String>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.iter().any(|argument| argument == "--dump-text") {
        return None;
    }

    Some(run(&args))
}

fn run(args: &[String]) -> Result<(), String> {
    let settings_store = SettingsStore::new(settings_path());
    let loaded = settings_store
        .load()
        .unwrap_or_else(|error| bicktop_core::LoadOutcome {
            settings: bicktop_core::Settings::default(),
            recovered: true,
            warning: Some(format!("读取设置失败，已使用默认值：{error}")),
            field_errors: Vec::new(),
        });
    let run_mode = args
        .windows(2)
        .find(|pair| pair[0] == "--mode")
        .map(|pair| {
            bicktop_core::RunMode::parse(&pair[1])
                .ok_or_else(|| format!("未知运行模式：{}", pair[1]))
        })
        .transpose()?
        .unwrap_or(loaded.settings.run_mode);
    let board = load_board(tiles_path());
    let requested_view = args
        .windows(2)
        .find(|pair| pair[0] == "--view")
        .map_or("tiles", |pair| pair[1].as_str());
    let view_mode = match requested_view {
        "tiles" => "tiles",
        "list" => "list",
        other => return Err(format!("未知视图：{other}（可用值：tiles、list）")),
    };

    println!("view_mode={view_mode}");
    println!("run_mode={}", run_mode.slug());
    println!(
        "desktop_mode={}",
        run_mode == bicktop_core::RunMode::Desktop
    );
    println!("right_pane_text=");
    let visible_rail = RailItem::visible_items(&loaded.settings.left_rail);
    println!("rail_count={}", visible_rail.len());
    for (index, item) in visible_rail.iter().enumerate() {
        println!("rail[{index}]={}", item.label());
    }
    let rail_names: Vec<&str> = visible_rail.iter().map(|i| i.label()).collect();
    println!("rail_layout={}", rail_names.join(","));
    println!("list_sort_mode={}", loaded.settings.list_sort_mode.slug());
    println!(
        "list_sort_descending={}",
        loaded.settings.list_sort_descending
    );
    println!("tile_count={}", board.tiles.len());
    println!(
        "folder_count={}",
        board
            .tiles
            .iter()
            .filter(|tile| tile.kind == bicktop_core::TileSourceKind::Folder)
            .count()
    );
    if let Some(warning) = loaded.warning {
        eprintln!("warning={warning}");
    }
    Ok(())
}

fn load_board(path: PathBuf) -> TileBoard {
    TileBoardStore::new(path)
        .load()
        .map(|outcome| outcome.board)
        .unwrap_or_default()
}
