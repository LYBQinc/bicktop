use bicktop_core::{
    ANIMATION_SPEED_LIMITS, BACKGROUND_TRANSPARENCY_LIMITS, BLUR_SIGMA_LIMITS,
    DEFAULT_ANIMATION_SPEED, DEFAULT_BACKGROUND_TRANSPARENCY, DEFAULT_BLUR_SIGMA,
    DEFAULT_GLASS_TINT_OPACITY, DEFAULT_GROUP_GAP_DIP, DEFAULT_GROUP_UNITS,
    DEFAULT_HOVER_REVEAL_INTENSITY, DEFAULT_PANEL_RADIUS_DIP, DEFAULT_REFRACTION_STRENGTH,
    DEFAULT_TILE_CORNER_RADIUS_DIP, DEFAULT_TILE_GAP_DIP, DEFAULT_TILE_OPACITY, DEFAULT_TILE_SCALE,
    DEFAULT_WALLPAPER_BRIGHTNESS, GLASS_TINT_OPACITY_LIMITS, GROUP_GAP_LIMITS, GROUP_UNITS_MAX,
    GROUP_UNITS_MIN, HOVER_REVEAL_INTENSITY_LIMITS, PANEL_RADIUS_LIMITS,
    REFRACTION_STRENGTH_LIMITS, Settings, TILE_CORNER_RADIUS_LIMITS, TILE_GAP_LIMITS,
    TILE_OPACITY_LIMITS, TILE_SCALE_LIMITS, search_initials,
};

use super::layout::{SettingsControlId, SettingsPage};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettingsSearchItem {
    pub title: &'static str,
    pub keywords: &'static str,
    pub page: SettingsPage,
}

pub const SETTINGS_SEARCH_CATALOG: &[SettingsSearchItem] = &[
    SettingsSearchItem {
        title: "运行模式（替换桌面 / 开始菜单）",
        keywords: "run mode desktop start 桌面 开始菜单 模式",
        page: SettingsPage::ModeAndSummon,
    },
    SettingsSearchItem {
        title: "开机自启",
        keywords: "startup boot launch 开机 自启 启动",
        page: SettingsPage::ModeAndSummon,
    },
    SettingsSearchItem {
        title: "资源管理器右键菜单（添加至 Bicktop）",
        keywords: "context menu explorer right click 右键菜单 添加至 bicktop 资源管理器",
        page: SettingsPage::ModeAndSummon,
    },
    SettingsSearchItem {
        title: "Win 键触发与自定义快捷键",
        keywords: "win key hotkey shortcut 快捷键 呼出",
        page: SettingsPage::ModeAndSummon,
    },
    SettingsSearchItem {
        title: "托管任务栏开始按钮（Win10 风格 / Win11 样式）",
        keywords: "taskbar start button win10 win11 任务栏 开始按钮 托管 样式 配色",
        page: SettingsPage::TaskbarHost,
    },
    SettingsSearchItem {
        title: "任务栏背景外观（透明 / 亚克力）",
        keywords: "taskbar transparent acrylic 任务栏 透明 亚克力",
        page: SettingsPage::TaskbarHost,
    },
    SettingsSearchItem {
        title: "开始菜单全屏、窗口宽高与停靠位置",
        keywords: "fullscreen width height anchor 窗口 尺寸 停靠 全屏",
        page: SettingsPage::ModeAndSummon,
    },
    SettingsSearchItem {
        title: "强调色与跟随系统强调色",
        keywords: "theme color accent follow system 主题 强调色 颜色 系统",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "背景方案（自定义 / 亚克力 / 液态玻璃）",
        keywords: "background effect acrylic liquid custom 亚克力 液态玻璃 背景 材质 主题",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "面板圆角、透明度与模糊强度",
        keywords: "radius transparency blur sigma 圆角 透明 模糊",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "液态玻璃圆角、折射、色散、边缘厚度、磨砂模糊与高光",
        keywords: "glass tint refraction dispersion bevel blur glare radius 折射 色散 边缘 高光 圆角 磨砂 色调 玻璃",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "窗口边缘阴影",
        keywords: "shadow drop shadow 阴影 边缘",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "磁贴缩放、间距与分组列宽",
        keywords: "tile scale gap group units 磁贴 缩放 间距 列宽 分组",
        page: SettingsPage::TilesAndLayout,
    },
    SettingsSearchItem {
        title: "图标整体缩放",
        keywords: "icon scale size 图标 大小 缩放",
        page: SettingsPage::TilesAndLayout,
    },
    SettingsSearchItem {
        title: "拖动时磁贴避让（关闭则重叠弹回原处）",
        keywords: "drag avoid collision swap 拖动 避让 碰撞 交换 重叠 弹回",
        page: SettingsPage::TilesAndLayout,
    },
    SettingsSearchItem {
        title: "左栏快捷按钮与开始应用列表",
        keywords: "left rail sidebar explorer documents downloads music pictures videos network account 左栏 快捷 按钮 资源管理器 文档 下载 音乐 图片 视频 网络 账户 应用列表",
        page: SettingsPage::ModeAndSummon,
    },
    SettingsSearchItem {
        title: "磁贴主题（亚克力磁贴 / 液态玻璃磁贴）",
        keywords: "tile theme liquid glass acrylic refraction dispersion bevel blur glare 磁贴 主题 液态玻璃 亚克力 折射 色散 高光 模糊 色调",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "磁贴圆角、不透明度与标签显示",
        keywords: "corner opacity label 磁贴 圆角 透明 标签 标题",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "自动对比度",
        keywords: "contrast 对比度",
        page: SettingsPage::Theme,
    },
    SettingsSearchItem {
        title: "默认新磁贴尺寸",
        keywords: "default tile size 小 中 宽 大 尺寸",
        page: SettingsPage::TilesAndLayout,
    },
    SettingsSearchItem {
        title: "减弱动效、整体与分项动画速度",
        keywords: "reduce motion animation speed sub speed 动效 动画 速度 分项 开始 磁贴 切换 界面",
        page: SettingsPage::Motion,
    },
    SettingsSearchItem {
        title: "磁贴入场动画（交错 / 简化）",
        keywords: "tile reveal stagger simplified 交错 简化 入场 延迟",
        page: SettingsPage::Motion,
    },
    SettingsSearchItem {
        title: "动画刷新率与设备适配",
        keywords: "刷新率 帧率 fps hz 60 120 省电 显卡 设备 适配 refresh rate",
        page: SettingsPage::Motion,
    },
    SettingsSearchItem {
        title: "开始菜单动画与预览（含弹性滑入 / 流入）",
        keywords: "start animation slide fade scale spring elastic flow wave 滑入 淡入 缩放 弹性 弹性滑入 流入 波浪 液态 预览",
        page: SettingsPage::Motion,
    },
    SettingsSearchItem {
        title: "磁贴液态玻璃与张力（排斥 / 融合）",
        keywords: "tile liquid glass tension repel merge metaball 磁贴 液态 玻璃 张力 排斥 融合",
        page: SettingsPage::TilesAndLayout,
    },
    SettingsSearchItem {
        title: "资源管理器右键「导入至 Bicktop」",
        keywords: "context menu explorer import 右键 导入 资源管理器 快捷方式 exe",
        page: SettingsPage::ModeAndSummon,
    },
    SettingsSearchItem {
        title: "悬停光效（Hover Reveal）强度",
        keywords: "hover reveal glow 悬停 光效",
        page: SettingsPage::Motion,
    },
    SettingsSearchItem {
        title: "列表默认排序与降序",
        keywords: "list sort order 列表 排序 降序",
        page: SettingsPage::ListView,
    },
    SettingsSearchItem {
        title: "同步桌面与开始菜单固定项",
        keywords: "sync desktop start pins 同步 桌面 开始菜单",
        page: SettingsPage::ConfigAndSync,
    },
    SettingsSearchItem {
        title: "从当前用户开始菜单同步快捷方式",
        keywords: "start menu shortcut lnk url sync 开始菜单 快捷方式 同步",
        page: SettingsPage::ConfigAndSync,
    },
    SettingsSearchItem {
        title: "配置文件存储位置（AppData / 程序当前目录便携模式）",
        keywords: "config storage portable appdata 目录 便携 配置",
        page: SettingsPage::ConfigAndSync,
    },
    SettingsSearchItem {
        title: "配置预设（保存当前自定义配置 / 切换内置预设）",
        keywords: "preset save config liquid acrylic custom 预设 保存 配置 液态 亚克力 自定义",
        page: SettingsPage::ConfigAndSync,
    },
    SettingsSearchItem {
        title: "导出 / 导入配置备份与恢复默认",
        keywords: "export import backup reset 导出 导入 备份 重置 恢复默认",
        page: SettingsPage::ConfigAndSync,
    },
    SettingsSearchItem {
        title: "关于 Bicktop、配置目录与日志目录",
        keywords: "about version config log exit 关于 版本 目录 日志 退出",
        page: SettingsPage::About,
    },
    SettingsSearchItem {
        title: "检查更新与自动检查更新",
        keywords: "update check auto upgrade 更新 检查 自动 升级",
        page: SettingsPage::About,
    },
    SettingsSearchItem {
        title: "更新后自动弹出更新窗口、更新日志与教程",
        keywords: "changelog whats new tutorial popup 更新窗口 更新日志 教程 弹出",
        page: SettingsPage::About,
    },
];

/// Cross-page settings search supporting case-insensitive substring and pinyin initials.
#[must_use]
pub fn search_settings(query: &str) -> Vec<&'static SettingsSearchItem> {
    let trimmed = query.trim().to_lowercase();
    if trimmed.is_empty() {
        return Vec::new();
    }
    SETTINGS_SEARCH_CATALOG
        .iter()
        .filter(|item| {
            let title_lower = item.title.to_lowercase();
            let kw_lower = item.keywords.to_lowercase();
            let initials = search_initials(item.title);
            title_lower.contains(&trimmed)
                || kw_lower.contains(&trimmed)
                || initials.contains(&trimmed)
        })
        .collect()
}

/// Format a slider's current value for inline numeric editing.
#[must_use]
pub fn slider_edit_seed(settings: &Settings, id: SettingsControlId) -> String {
    match id {
        SettingsControlId::StartWidthSlider => {
            format!("{}", settings.start_width_dip.round() as i32)
        }
        SettingsControlId::StartHeightSlider => {
            format!("{}", settings.start_height_dip.round() as i32)
        }
        SettingsControlId::PanelRadiusSlider => {
            format!("{}", settings.panel_radius_dip.round() as i32)
        }
        SettingsControlId::TransparencySlider => {
            format!(
                "{}",
                (settings.background_transparency * 100.0).round() as i32
            )
        }
        SettingsControlId::BlurSlider => format!("{}", settings.blur_sigma.round() as i32),
        SettingsControlId::TintOpacitySlider => {
            format!("{}", (settings.glass_tint_opacity * 100.0).round() as i32)
        }
        SettingsControlId::RefractionSlider => format!("{:.2}", settings.refraction_strength),
        SettingsControlId::LiquidRadiusSlider => {
            format!("{}", settings.liquid_glass_radius_dip.round() as i32)
        }
        SettingsControlId::GlassDispersionSlider => format!("{:.2}", settings.glass_dispersion),
        SettingsControlId::GlassBevelSlider => {
            format!("{}", settings.glass_bevel_dip.round() as i32)
        }
        SettingsControlId::GlassBlurSlider => {
            format!("{}", settings.glass_blur_sigma.round() as i32)
        }
        SettingsControlId::GlassGlareSlider => format!("{:.2}", settings.glass_glare_intensity),
        SettingsControlId::TileGlassRefractionSlider => {
            format!("{:.2}", settings.tile_glass_refraction)
        }
        SettingsControlId::TileGlassDispersionSlider => {
            format!("{:.2}", settings.tile_glass_dispersion)
        }
        SettingsControlId::TileGlassBevelSlider => {
            format!("{}", settings.tile_glass_bevel_dip.round() as i32)
        }
        SettingsControlId::TileGlassBlurSlider => {
            format!("{}", settings.tile_glass_blur_sigma.round() as i32)
        }
        SettingsControlId::TileGlassGlareSlider => {
            format!("{:.2}", settings.tile_glass_glare_intensity)
        }
        SettingsControlId::TileGlassTintOpacitySlider => {
            format!(
                "{}",
                (settings.tile_glass_tint_opacity * 100.0).round() as i32
            )
        }
        SettingsControlId::BrightnessSlider => {
            format!(
                "{}",
                ((-settings.wallpaper_brightness) * 100.0).round() as i32
            )
        }
        SettingsControlId::TileScaleSlider => format!("{:.2}", settings.tile_scale),
        SettingsControlId::IconScaleSlider => {
            format!("{}", (settings.icon_scale * 100.0).round() as i32)
        }
        SettingsControlId::TileGapSlider => format!("{}", settings.tile_gap_dip.round() as i32),
        SettingsControlId::GroupUnitsSlider => format!("{}", settings.group_units),
        SettingsControlId::GroupGapSlider => format!("{}", settings.group_gap_dip.round() as i32),
        SettingsControlId::CornerSlider => {
            format!("{}", settings.tile_corner_radius_dip.round() as i32)
        }
        SettingsControlId::TileOpacitySlider => {
            format!("{}", (settings.tile_opacity * 100.0).round() as i32)
        }
        SettingsControlId::AnimationSpeedSlider => format!("{:.2}", settings.animation_speed),
        SettingsControlId::StartMotionSpeedSlider => {
            format!("{:.2}", settings.start_motion_speed)
        }
        SettingsControlId::TileRevealSpeedSlider => {
            format!("{:.2}", settings.tile_reveal_speed)
        }
        SettingsControlId::ViewSwitchSpeedSlider => {
            format!("{:.2}", settings.view_switch_speed)
        }
        SettingsControlId::UiMotionSpeedSlider => {
            format!("{:.2}", settings.ui_motion_speed)
        }
        SettingsControlId::HoverRevealSlider => {
            format!(
                "{}",
                (settings.hover_reveal_intensity * 100.0).round() as i32
            )
        }
        _ => String::new(),
    }
}

/// Parse user-typed numeric text, clamp to valid limits, and apply to settings.
pub fn apply_slider_numeric_text(
    settings: &mut Settings,
    id: SettingsControlId,
    raw: &str,
) -> bool {
    let cleaned = raw
        .trim()
        .trim_end_matches('%')
        .trim_end_matches("px")
        .trim_end_matches("DIP")
        .trim_end_matches('×')
        .trim_end_matches('x')
        .trim();
    let Ok(val) = cleaned.parse::<f32>() else {
        return false;
    };
    if !val.is_finite() {
        return false;
    }
    match id {
        SettingsControlId::StartWidthSlider => {
            let (w, _) = bicktop_core::clamp_start_size(val, settings.start_height_dip);
            settings.start_width_dip = w;
        }
        SettingsControlId::StartHeightSlider => {
            let (_, h) = bicktop_core::clamp_start_size(settings.start_width_dip, val);
            settings.start_height_dip = h;
        }
        SettingsControlId::PanelRadiusSlider => {
            settings.panel_radius_dip = val.clamp(PANEL_RADIUS_LIMITS.0, PANEL_RADIUS_LIMITS.1);
        }
        SettingsControlId::TransparencySlider => {
            let frac = if val > 1.0 { val / 100.0 } else { val };
            settings.background_transparency = frac.clamp(
                BACKGROUND_TRANSPARENCY_LIMITS.0,
                BACKGROUND_TRANSPARENCY_LIMITS.1,
            );
        }
        SettingsControlId::BlurSlider => {
            settings.blur_sigma = val.clamp(BLUR_SIGMA_LIMITS.0, BLUR_SIGMA_LIMITS.1);
        }
        SettingsControlId::TintOpacitySlider => {
            let frac = if val > 1.0 { val / 100.0 } else { val };
            settings.glass_tint_opacity =
                frac.clamp(GLASS_TINT_OPACITY_LIMITS.0, GLASS_TINT_OPACITY_LIMITS.1);
        }
        SettingsControlId::RefractionSlider => {
            settings.refraction_strength =
                val.clamp(REFRACTION_STRENGTH_LIMITS.0, REFRACTION_STRENGTH_LIMITS.1);
        }
        SettingsControlId::LiquidRadiusSlider => {
            let (lo, hi) = bicktop_core::LIQUID_GLASS_RADIUS_LIMITS;
            settings.liquid_glass_radius_dip = val.clamp(lo, hi);
        }
        SettingsControlId::GlassDispersionSlider => {
            let (lo, hi) = bicktop_core::GLASS_DISPERSION_LIMITS;
            settings.glass_dispersion = val.clamp(lo, hi);
        }
        SettingsControlId::GlassBevelSlider => {
            let (lo, hi) = bicktop_core::GLASS_BEVEL_DIP_LIMITS;
            settings.glass_bevel_dip = val.clamp(lo, hi);
        }
        SettingsControlId::GlassBlurSlider => {
            let (lo, hi) = bicktop_core::GLASS_BLUR_SIGMA_LIMITS;
            settings.glass_blur_sigma = val.clamp(lo, hi);
        }
        SettingsControlId::GlassGlareSlider => {
            let (lo, hi) = bicktop_core::GLASS_GLARE_INTENSITY_LIMITS;
            settings.glass_glare_intensity = val.clamp(lo, hi);
        }
        SettingsControlId::TileGlassRefractionSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_REFRACTION_LIMITS;
            settings.tile_glass_refraction = val.clamp(lo, hi);
        }
        SettingsControlId::TileGlassDispersionSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_DISPERSION_LIMITS;
            settings.tile_glass_dispersion = val.clamp(lo, hi);
        }
        SettingsControlId::TileGlassBevelSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_BEVEL_DIP_LIMITS;
            settings.tile_glass_bevel_dip = val.clamp(lo, hi);
        }
        SettingsControlId::TileGlassBlurSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_BLUR_SIGMA_LIMITS;
            settings.tile_glass_blur_sigma = val.clamp(lo, hi);
        }
        SettingsControlId::TileGlassGlareSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_GLARE_INTENSITY_LIMITS;
            settings.tile_glass_glare_intensity = val.clamp(lo, hi);
        }
        SettingsControlId::TileGlassTintOpacitySlider => {
            let frac = if val > 1.0 { val / 100.0 } else { val };
            let (lo, hi) = bicktop_core::TILE_GLASS_TINT_OPACITY_LIMITS;
            settings.tile_glass_tint_opacity = frac.clamp(lo, hi);
        }
        SettingsControlId::BrightnessSlider => {
            let frac = if val > 1.0 { val / 100.0 } else { val.abs() };
            settings.wallpaper_brightness = -frac.clamp(0.0, 1.0);
        }
        SettingsControlId::TileScaleSlider => {
            settings.tile_scale = val.clamp(TILE_SCALE_LIMITS.0, TILE_SCALE_LIMITS.1);
        }
        SettingsControlId::IconScaleSlider => {
            let frac = if val > 2.5 { val / 100.0 } else { val };
            settings.icon_scale = frac.clamp(
                bicktop_core::ICON_SCALE_LIMITS.0,
                bicktop_core::ICON_SCALE_LIMITS.1,
            );
        }
        SettingsControlId::TileGapSlider => {
            settings.tile_gap_dip = val.clamp(TILE_GAP_LIMITS.0, TILE_GAP_LIMITS.1);
        }
        SettingsControlId::GroupUnitsSlider => {
            settings.group_units = (val.round() as u16).clamp(GROUP_UNITS_MIN, GROUP_UNITS_MAX);
        }
        SettingsControlId::GroupGapSlider => {
            settings.group_gap_dip = val.clamp(GROUP_GAP_LIMITS.0, GROUP_GAP_LIMITS.1);
        }
        SettingsControlId::CornerSlider => {
            settings.tile_corner_radius_dip =
                val.clamp(TILE_CORNER_RADIUS_LIMITS.0, TILE_CORNER_RADIUS_LIMITS.1);
        }
        SettingsControlId::TileOpacitySlider => {
            let frac = if val > 1.0 { val / 100.0 } else { val };
            settings.tile_opacity = frac.clamp(TILE_OPACITY_LIMITS.0, TILE_OPACITY_LIMITS.1);
        }
        SettingsControlId::AnimationSpeedSlider => {
            settings.animation_speed =
                val.clamp(ANIMATION_SPEED_LIMITS.0, ANIMATION_SPEED_LIMITS.1);
        }
        SettingsControlId::StartMotionSpeedSlider => {
            settings.start_motion_speed =
                val.clamp(ANIMATION_SPEED_LIMITS.0, ANIMATION_SPEED_LIMITS.1);
        }
        SettingsControlId::TileRevealSpeedSlider => {
            settings.tile_reveal_speed =
                val.clamp(ANIMATION_SPEED_LIMITS.0, ANIMATION_SPEED_LIMITS.1);
        }
        SettingsControlId::ViewSwitchSpeedSlider => {
            settings.view_switch_speed =
                val.clamp(ANIMATION_SPEED_LIMITS.0, ANIMATION_SPEED_LIMITS.1);
        }
        SettingsControlId::UiMotionSpeedSlider => {
            settings.ui_motion_speed =
                val.clamp(ANIMATION_SPEED_LIMITS.0, ANIMATION_SPEED_LIMITS.1);
        }
        SettingsControlId::HoverRevealSlider => {
            let frac = if val > 1.0 { val / 100.0 } else { val };
            settings.hover_reveal_intensity = frac.clamp(
                HOVER_REVEAL_INTENSITY_LIMITS.0,
                HOVER_REVEAL_INTENSITY_LIMITS.1,
            );
        }
        _ => return false,
    }
    true
}

/// Reset a slider control back to its default value (double-click or right-click).
pub fn reset_slider_to_default(settings: &mut Settings, id: SettingsControlId) -> bool {
    match id {
        SettingsControlId::StartWidthSlider => {
            settings.start_width_dip = bicktop_core::settings::DEFAULT_START_WIDTH_DIP;
        }
        SettingsControlId::StartHeightSlider => {
            settings.start_height_dip = bicktop_core::settings::DEFAULT_START_HEIGHT_DIP;
        }
        SettingsControlId::PanelRadiusSlider => {
            settings.panel_radius_dip = DEFAULT_PANEL_RADIUS_DIP
        }
        SettingsControlId::TransparencySlider => {
            settings.background_transparency = DEFAULT_BACKGROUND_TRANSPARENCY;
        }
        SettingsControlId::BlurSlider => settings.blur_sigma = DEFAULT_BLUR_SIGMA,
        SettingsControlId::TintOpacitySlider => {
            settings.glass_tint_opacity = DEFAULT_GLASS_TINT_OPACITY;
        }
        SettingsControlId::RefractionSlider => {
            settings.refraction_strength = DEFAULT_REFRACTION_STRENGTH;
        }
        SettingsControlId::LiquidRadiusSlider => {
            settings.liquid_glass_radius_dip = bicktop_core::DEFAULT_LIQUID_GLASS_RADIUS_DIP;
        }
        SettingsControlId::GlassDispersionSlider => {
            settings.glass_dispersion = bicktop_core::DEFAULT_GLASS_DISPERSION;
        }
        SettingsControlId::GlassBevelSlider => {
            settings.glass_bevel_dip = bicktop_core::DEFAULT_GLASS_BEVEL_DIP;
        }
        SettingsControlId::GlassBlurSlider => {
            settings.glass_blur_sigma = bicktop_core::DEFAULT_GLASS_BLUR_SIGMA;
        }
        SettingsControlId::GlassGlareSlider => {
            settings.glass_glare_intensity = bicktop_core::DEFAULT_GLASS_GLARE_INTENSITY;
        }
        SettingsControlId::TileGlassRefractionSlider => {
            settings.tile_glass_refraction = bicktop_core::DEFAULT_TILE_GLASS_REFRACTION;
        }
        SettingsControlId::TileGlassDispersionSlider => {
            settings.tile_glass_dispersion = bicktop_core::DEFAULT_TILE_GLASS_DISPERSION;
        }
        SettingsControlId::TileGlassBevelSlider => {
            settings.tile_glass_bevel_dip = bicktop_core::DEFAULT_TILE_GLASS_BEVEL_DIP;
        }
        SettingsControlId::TileGlassBlurSlider => {
            settings.tile_glass_blur_sigma = bicktop_core::DEFAULT_TILE_GLASS_BLUR_SIGMA;
        }
        SettingsControlId::TileGlassGlareSlider => {
            settings.tile_glass_glare_intensity = bicktop_core::DEFAULT_TILE_GLASS_GLARE_INTENSITY;
        }
        SettingsControlId::TileGlassTintOpacitySlider => {
            settings.tile_glass_tint_opacity = bicktop_core::DEFAULT_TILE_GLASS_TINT_OPACITY;
        }
        SettingsControlId::BrightnessSlider => {
            settings.wallpaper_brightness = DEFAULT_WALLPAPER_BRIGHTNESS;
        }
        SettingsControlId::TileScaleSlider => settings.tile_scale = DEFAULT_TILE_SCALE,
        SettingsControlId::IconScaleSlider => {
            settings.icon_scale = bicktop_core::DEFAULT_ICON_SCALE;
        }
        SettingsControlId::TileGapSlider => settings.tile_gap_dip = DEFAULT_TILE_GAP_DIP,
        SettingsControlId::GroupUnitsSlider => settings.group_units = DEFAULT_GROUP_UNITS,
        SettingsControlId::GroupGapSlider => settings.group_gap_dip = DEFAULT_GROUP_GAP_DIP,
        SettingsControlId::CornerSlider => {
            settings.tile_corner_radius_dip = DEFAULT_TILE_CORNER_RADIUS_DIP;
        }
        SettingsControlId::TileOpacitySlider => settings.tile_opacity = DEFAULT_TILE_OPACITY,
        SettingsControlId::AnimationSpeedSlider => {
            settings.animation_speed = DEFAULT_ANIMATION_SPEED;
        }
        SettingsControlId::StartMotionSpeedSlider => {
            settings.start_motion_speed = DEFAULT_ANIMATION_SPEED;
        }
        SettingsControlId::TileRevealSpeedSlider => {
            settings.tile_reveal_speed = DEFAULT_ANIMATION_SPEED;
        }
        SettingsControlId::ViewSwitchSpeedSlider => {
            settings.view_switch_speed = DEFAULT_ANIMATION_SPEED;
        }
        SettingsControlId::UiMotionSpeedSlider => {
            settings.ui_motion_speed = DEFAULT_ANIMATION_SPEED;
        }
        SettingsControlId::HoverRevealSlider => {
            settings.hover_reveal_intensity = DEFAULT_HOVER_REVEAL_INTENSITY;
        }
        _ => return false,
    }
    true
}

/// Nudge a slider by `steps` (positive = up, negative = down).
#[cfg(test)]
pub fn nudge_slider(settings: &mut Settings, id: SettingsControlId, steps: f32) -> bool {
    match id {
        SettingsControlId::StartWidthSlider => {
            let (w, _) = bicktop_core::clamp_start_size(
                settings.start_width_dip + steps * 20.0,
                settings.start_height_dip,
            );
            settings.start_width_dip = w;
        }
        SettingsControlId::StartHeightSlider => {
            let (_, h) = bicktop_core::clamp_start_size(
                settings.start_width_dip,
                settings.start_height_dip + steps * 20.0,
            );
            settings.start_height_dip = h;
        }
        SettingsControlId::PanelRadiusSlider => {
            settings.panel_radius_dip = (settings.panel_radius_dip + steps * 2.0)
                .clamp(PANEL_RADIUS_LIMITS.0, PANEL_RADIUS_LIMITS.1);
        }
        SettingsControlId::TransparencySlider => {
            settings.background_transparency = (settings.background_transparency + steps * 0.05)
                .clamp(
                    BACKGROUND_TRANSPARENCY_LIMITS.0,
                    BACKGROUND_TRANSPARENCY_LIMITS.1,
                );
        }
        SettingsControlId::BlurSlider => {
            settings.blur_sigma =
                (settings.blur_sigma + steps * 2.0).clamp(BLUR_SIGMA_LIMITS.0, BLUR_SIGMA_LIMITS.1);
        }
        SettingsControlId::TintOpacitySlider => {
            settings.glass_tint_opacity = (settings.glass_tint_opacity + steps * 0.05)
                .clamp(GLASS_TINT_OPACITY_LIMITS.0, GLASS_TINT_OPACITY_LIMITS.1);
        }
        SettingsControlId::RefractionSlider => {
            settings.refraction_strength = (settings.refraction_strength + steps * 0.1)
                .clamp(REFRACTION_STRENGTH_LIMITS.0, REFRACTION_STRENGTH_LIMITS.1);
        }
        SettingsControlId::LiquidRadiusSlider => {
            let (lo, hi) = bicktop_core::LIQUID_GLASS_RADIUS_LIMITS;
            settings.liquid_glass_radius_dip =
                (settings.liquid_glass_radius_dip + steps * 2.0).clamp(lo, hi);
        }
        SettingsControlId::GlassDispersionSlider => {
            let (lo, hi) = bicktop_core::GLASS_DISPERSION_LIMITS;
            settings.glass_dispersion = (settings.glass_dispersion + steps * 0.1).clamp(lo, hi);
        }
        SettingsControlId::GlassBevelSlider => {
            let (lo, hi) = bicktop_core::GLASS_BEVEL_DIP_LIMITS;
            settings.glass_bevel_dip = (settings.glass_bevel_dip + steps * 2.0).clamp(lo, hi);
        }
        SettingsControlId::GlassBlurSlider => {
            let (lo, hi) = bicktop_core::GLASS_BLUR_SIGMA_LIMITS;
            settings.glass_blur_sigma = (settings.glass_blur_sigma + steps * 1.0).clamp(lo, hi);
        }
        SettingsControlId::GlassGlareSlider => {
            let (lo, hi) = bicktop_core::GLASS_GLARE_INTENSITY_LIMITS;
            settings.glass_glare_intensity =
                (settings.glass_glare_intensity + steps * 0.1).clamp(lo, hi);
        }
        SettingsControlId::TileGlassRefractionSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_REFRACTION_LIMITS;
            settings.tile_glass_refraction =
                (settings.tile_glass_refraction + steps * 0.1).clamp(lo, hi);
        }
        SettingsControlId::TileGlassDispersionSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_DISPERSION_LIMITS;
            settings.tile_glass_dispersion =
                (settings.tile_glass_dispersion + steps * 0.2).clamp(lo, hi);
        }
        SettingsControlId::TileGlassBevelSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_BEVEL_DIP_LIMITS;
            settings.tile_glass_bevel_dip =
                (settings.tile_glass_bevel_dip + steps * 2.0).clamp(lo, hi);
        }
        SettingsControlId::TileGlassBlurSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_BLUR_SIGMA_LIMITS;
            settings.tile_glass_blur_sigma =
                (settings.tile_glass_blur_sigma + steps * 1.0).clamp(lo, hi);
        }
        SettingsControlId::TileGlassGlareSlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_GLARE_INTENSITY_LIMITS;
            settings.tile_glass_glare_intensity =
                (settings.tile_glass_glare_intensity + steps * 0.1).clamp(lo, hi);
        }
        SettingsControlId::TileGlassTintOpacitySlider => {
            let (lo, hi) = bicktop_core::TILE_GLASS_TINT_OPACITY_LIMITS;
            settings.tile_glass_tint_opacity =
                (settings.tile_glass_tint_opacity + steps * 0.05).clamp(lo, hi);
        }
        SettingsControlId::BrightnessSlider => {
            let dim = (-settings.wallpaper_brightness + steps * 0.05).clamp(0.0, 1.0);
            settings.wallpaper_brightness = -dim;
        }
        SettingsControlId::TileScaleSlider => {
            settings.tile_scale = (settings.tile_scale + steps * 0.05)
                .clamp(TILE_SCALE_LIMITS.0, TILE_SCALE_LIMITS.1);
        }
        SettingsControlId::IconScaleSlider => {
            settings.icon_scale = (settings.icon_scale + steps * 0.05).clamp(
                bicktop_core::ICON_SCALE_LIMITS.0,
                bicktop_core::ICON_SCALE_LIMITS.1,
            );
        }
        SettingsControlId::TileGapSlider => {
            settings.tile_gap_dip =
                (settings.tile_gap_dip + steps * 1.0).clamp(TILE_GAP_LIMITS.0, TILE_GAP_LIMITS.1);
        }
        SettingsControlId::GroupUnitsSlider => {
            let next = (i32::from(settings.group_units) + steps.round() as i32)
                .clamp(i32::from(GROUP_UNITS_MIN), i32::from(GROUP_UNITS_MAX));
            settings.group_units = next as u16;
        }
        SettingsControlId::GroupGapSlider => {
            settings.group_gap_dip = (settings.group_gap_dip + steps * 4.0)
                .clamp(GROUP_GAP_LIMITS.0, GROUP_GAP_LIMITS.1);
        }
        SettingsControlId::CornerSlider => {
            settings.tile_corner_radius_dip = (settings.tile_corner_radius_dip + steps * 1.0)
                .clamp(TILE_CORNER_RADIUS_LIMITS.0, TILE_CORNER_RADIUS_LIMITS.1);
        }
        SettingsControlId::TileOpacitySlider => {
            settings.tile_opacity = (settings.tile_opacity + steps * 0.05)
                .clamp(TILE_OPACITY_LIMITS.0, TILE_OPACITY_LIMITS.1);
        }
        SettingsControlId::AnimationSpeedSlider => {
            settings.animation_speed = (settings.animation_speed + steps * 0.1)
                .clamp(ANIMATION_SPEED_LIMITS.0, ANIMATION_SPEED_LIMITS.1);
        }
        SettingsControlId::HoverRevealSlider => {
            settings.hover_reveal_intensity = (settings.hover_reveal_intensity + steps * 0.05)
                .clamp(
                    HOVER_REVEAL_INTENSITY_LIMITS.0,
                    HOVER_REVEAL_INTENSITY_LIMITS.1,
                );
        }
        _ => return false,
    }
    true
}
