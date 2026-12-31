use std::path::PathBuf;

use bicktop_core::{
    BackgroundEffect, SETTINGS_WINDOW_DEFAULT_HEIGHT_DIP, SETTINGS_WINDOW_DEFAULT_WIDTH_DIP,
    Settings,
};

use crate::gfx::offscreen;

use super::draw::{SettingsRenderState, render_settings_frame};
use super::layout::SettingsPage;

pub fn write_settings_page_png(
    path: &std::path::Path,
    page: SettingsPage,
    scroll_dip: f32,
    effect: Option<BackgroundEffect>,
    expanded_sections: u64,
) -> Result<(), String> {
    let mut settings = Settings::default();
    if let Some(effect) = effect {
        settings.select_background_effect(effect);
    }
    let frame = render_settings_frame(
        &settings,
        page,
        (
            SETTINGS_WINDOW_DEFAULT_WIDTH_DIP as u32,
            SETTINGS_WINDOW_DEFAULT_HEIGHT_DIP as u32,
        ),
        1.0,
        SettingsRenderState {
            scroll_dip,
            expanded_sections,
            ..SettingsRenderState::default()
        },
    )?;
    offscreen::write_png(&frame, path)
}

pub fn run_png_cli_from_args() -> Option<Result<(), String>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(argument) = args
        .iter()
        .position(|value| value == "--render-filter-axis-png")
    {
        let path = args
            .get(argument + 1)
            .filter(|value| !value.starts_with("--"))
            .map(PathBuf::from);
        let Some(path) = path else {
            return Some(Err("--render-filter-axis-png 需要一个输出路径".to_owned()));
        };
        return Some(
            crate::ui::filter_axis_dialog::render_filter_axis_png(&path).map(|()| {
                println!("已写出滤镜轴 PNG：{}", path.display());
            }),
        );
    }
    if let Some(argument) = args
        .iter()
        .position(|value| value == "--render-color-picker-png")
    {
        let path = args
            .get(argument + 1)
            .filter(|value| !value.starts_with("--"))
            .map(PathBuf::from);
        let Some(path) = path else {
            return Some(Err("--render-color-picker-png 需要一个输出路径".to_owned()));
        };
        return Some(write_color_picker_png(&path));
    }
    let index = args
        .iter()
        .position(|argument| argument == "--render-settings-png")?;
    let path = args
        .get(index + 1)
        .filter(|value| !value.starts_with("--"))
        .map(PathBuf::from);
    if path.is_none() {
        return Some(Err("--render-settings-png 需要一个输出路径".to_owned()));
    }
    let page = match args.iter().position(|argument| argument == "--page") {
        Some(page_index) => match args
            .get(page_index + 1)
            .and_then(|value| SettingsPage::parse(value))
        {
            Some(page) => page,
            None => {
                return Some(Err(
                    "未知设置页；可用值：general、appearance、background、tiles、list、about"
                        .to_owned(),
                ));
            }
        },
        None => SettingsPage::Theme,
    };
    let scroll_dip = match args.iter().position(|argument| argument == "--scroll") {
        Some(scroll_index) => match args
            .get(scroll_index + 1)
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|value| value.is_finite() && *value >= 0.0)
        {
            Some(value) => value,
            None => return Some(Err("--scroll 需要非负有限数值".to_owned())),
        },
        None => 0.0,
    };
    let effect = match args.iter().position(|argument| argument == "--effect") {
        Some(effect_index) => match args
            .get(effect_index + 1)
            .and_then(|value| BackgroundEffect::parse(value))
        {
            Some(effect) => Some(effect),
            None => return Some(Err("未知背景效果；可用 custom、acrylic、liquid".to_owned())),
        },
        None => None,
    };
    let expanded_sections = if args.iter().any(|a| a == "--expanded") {
        u64::MAX
    } else {
        0
    };
    let path = path.expect("validated above");
    Some(
        write_settings_page_png(&path, page, scroll_dip, effect, expanded_sections).map(|()| {
            println!(
                "已写出设置页 PNG：{} page={} class=Bicktop.Settings",
                path.display(),
                page.slug()
            );
        }),
    )
}

fn write_color_picker_png(path: &std::path::Path) -> Result<(), String> {
    let recent = vec![
        bicktop_core::RgbColor::new(0x4C, 0xC2, 0xFF),
        bicktop_core::RgbColor::new(0x00, 0x78, 0xD4),
        bicktop_core::RgbColor::new(0x8E, 0x8E, 0x93),
        bicktop_core::RgbColor::new(0xE3, 0x00, 0x8C),
        bicktop_core::RgbColor::new(0xFF, 0xB9, 0x00),
        bicktop_core::RgbColor::new(0x00, 0xCC, 0x6A),
    ];
    let frame = super::color_picker::render_preview_frame(
        (480, 520),
        1.0,
        bicktop_core::RgbColor::new(0x20, 0x20, 0x22),
        bicktop_core::RgbColor::new(0x2B, 0x88, 0xC8),
        recent,
    )?;
    offscreen::write_png(&frame, path)?;
    println!("已写出取色器 PNG：{}", path.display());
    Ok(())
}
