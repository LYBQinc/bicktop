#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config_dir;
mod context_menu_registry;
mod desktop;
mod desktop_tiles;
mod drop_target;
mod dryrun;
mod dump_text;
mod folders;
mod gfx;
mod logging;
mod logo;
mod power;
mod presenter;
mod render;
mod search_actions;
mod search_service;
mod singleton;
mod start_app_tree;
mod start_mode;

#[cfg(test)]
mod p4_7_tests;
mod start_pin_sync;
mod startup_registry;
mod ui;
mod updater;
mod window;

fn main() {
    if let Some(result) = run_context_menu_cli_from_args() {
        match result {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Bicktop 右键菜单操作失败：{error}");
                std::process::exit(1);
            }
        }
    }

    if let Some(result) = logo::run_cli_from_args() {
        match result {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Bicktop 图标导出失败：{error}");
                std::process::exit(1);
            }
        }
    }

    if let Some(result) = render::run_bench_cli_from_args() {
        render::shutdown_render_cache();
        match result {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Bicktop 性能基准失败：{error}");
                std::process::exit(1);
            }
        }
    }

    if let Some(result) = render::run_png_cli_from_args() {
        render::shutdown_render_cache();
        match result {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Bicktop PNG 渲染失败：{error}");
                std::process::exit(1);
            }
        }
    }

    if let Some(result) = ui::settings_window::run_png_cli_from_args() {
        render::shutdown_render_cache();
        match result {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Bicktop 设置页 PNG 渲染失败：{error}");
                std::process::exit(1);
            }
        }
    }

    if let Some(result) = start_pin_sync::run_cli_from_args() {
        match result {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Bicktop 开始固定项同步失败：{error}");
                std::process::exit(1);
            }
        }
    }

    if let Some(result) = dump_text::run_from_args() {
        match result {
            Ok(()) => return,
            Err(error) => {
                eprintln!("Bicktop 文本导出失败：{error}");
                std::process::exit(1);
            }
        }
    }

    let window_result = window::run();
    render::shutdown_render_cache();
    if let Err(error) = window_result {
        eprintln!("Bicktop 启动失败：{error}");
        let message: Vec<u16> = format!("Bicktop 启动失败：\n{error}\0")
            .encode_utf16()
            .collect();
        // SAFETY: Both strings are live NUL-terminated UTF-16 buffers.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                None,
                windows::core::PCWSTR(message.as_ptr()),
                windows::core::w!("Bicktop"),
                windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR
                    | windows::Win32::UI::WindowsAndMessaging::MB_OK,
            );
        }
        std::process::exit(1);
    }
}

fn run_context_menu_cli_from_args() -> Option<Result<(), String>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--register-context-menu") {
        return Some(context_menu_registry::sync_context_menu(
            bicktop_core::ContextMenuScope::AllFiles,
        ));
    }
    if args.iter().any(|arg| arg == "--unregister-context-menu") {
        return Some(context_menu_registry::sync_context_menu(
            bicktop_core::ContextMenuScope::Off,
        ));
    }
    if let Some(index) = args.iter().position(|arg| arg == "--add-tile") {
        let Some(raw_path) = args.get(index + 1) else {
            return Some(Err("参数 --add-tile 缺少文件路径".to_owned()));
        };
        let path = std::path::PathBuf::from(raw_path);
        return Some(add_tile_from_cli(&path));
    }
    None
}

fn add_tile_from_cli(path: &std::path::Path) -> Result<(), String> {
    if std::fs::metadata(path).is_err() {
        return Err(format!("目标路径不存在：{}", path.display()));
    }
    if singleton::forward_add_tile(path) {
        return Ok(());
    }
    let store = bicktop_core::TileBoardStore::new(app::tiles_path());
    let mut board = match store.load() {
        Ok(outcome) => outcome.board,
        Err(error) => return Err(format!("读取 tiles.json 失败：{error}")),
    };
    let candidate = bicktop_core::DesktopTileCandidate::new(
        path.to_string_lossy().into_owned(),
        desktop_tiles::classify_desktop_target(path),
        None,
    );
    let report = bicktop_core::merge_desktop_tiles(&mut board, &[candidate]);
    if report.added > 0 {
        store
            .save(&board)
            .map_err(|error| format!("保存 tiles.json 失败：{error}"))?;
    }
    Ok(())
}
