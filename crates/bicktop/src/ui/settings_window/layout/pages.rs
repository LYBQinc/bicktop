use super::*;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SettingsSectionId {
    // 系统设置
    SystemRunMode,
    SystemStartupAndSummon,
    SystemWindowForm,
    SystemContextMenu,
    SystemLeftRail,
    // 主题
    ThemeAccent,
    ThemeBackdrop,
    ThemeTiles,
    // 磁贴行为
    TilesGrid,
    TilesInteraction,
    TilesDefaultSize,
    // 动效
    MotionPreferences,
    MotionSubSpeeds,
    MotionTileReveal,
    MotionRefreshAdapt,
    MotionStartAnimation,
    // 列表视图
    ListSort,
    // 配置与同步
    ConfigPresets,
    ConfigSync,
    ConfigStorage,
    ConfigBackup,
    // 任务栏托管
    TaskbarStartButton,
    TaskbarAppearance,
    // 关于
    AboutInfo,
    AboutUpdatePrefs,
    AboutDirectories,
}

impl SettingsSectionId {
    #[must_use]
    pub const fn bit(self) -> u64 {
        1_u64 << (self as u32)
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::SystemRunMode => "运行模式",
            Self::SystemStartupAndSummon => "启动与呼出",
            Self::SystemWindowForm => "窗口形态",
            Self::SystemContextMenu => "资源管理器右键「导入至 Bicktop」",
            Self::SystemLeftRail => "左栏快捷按钮与开始列表",
            Self::ThemeAccent => "强调色",
            Self::ThemeBackdrop => "背板主题",
            Self::ThemeTiles => "磁贴主题",
            Self::TilesGrid => "网格与布局",
            Self::TilesInteraction => "拖动、避让与张力",
            Self::TilesDefaultSize => "默认磁贴尺寸",
            Self::MotionPreferences => "动效偏好",
            Self::MotionSubSpeeds => "分项动画速度",
            Self::MotionTileReveal => "磁贴入场动画",
            Self::MotionRefreshAdapt => "刷新率与设备适配",
            Self::MotionStartAnimation => "开始菜单动画",
            Self::ListSort => "排序与分组",
            Self::ConfigPresets => "配置预设",
            Self::ConfigSync => "桌面与开始屏幕同步",
            Self::ConfigStorage => "配置文件位置",
            Self::ConfigBackup => "配置备份与重置",
            Self::TaskbarStartButton => "开始按钮托管与样式",
            Self::TaskbarAppearance => "任务栏背景外观",
            Self::AboutInfo => "关于 Bicktop",
            Self::AboutUpdatePrefs => "更新与弹窗设置",
            Self::AboutDirectories => "目录快捷入口",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsPage {
    ModeAndSummon,
    Theme,
    TilesAndLayout,
    Motion,
    ListView,
    ConfigAndSync,
    TaskbarHost,
    About,
}

impl SettingsPage {
    pub const ALL: [Self; 8] = [
        Self::ModeAndSummon,
        Self::Theme,
        Self::TilesAndLayout,
        Self::Motion,
        Self::ListView,
        Self::ConfigAndSync,
        Self::TaskbarHost,
        Self::About,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ModeAndSummon => "系统设置",
            Self::Theme => "主题",
            Self::TilesAndLayout => "磁贴行为",
            Self::Motion => "动效",
            Self::ListView => "列表视图",
            Self::ConfigAndSync => "配置与同步",
            Self::TaskbarHost => "任务栏托管",
            Self::About => "关于",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "mode" | "general" | "system" | "常规" | "模式与呼出" | "基本设置" | "系统设置" => {
                Some(Self::ModeAndSummon)
            }
            "theme"
            | "backdrop"
            | "appearance"
            | "appearance-background"
            | "外观"
            | "外观与背景"
            | "背景与材质"
            | "主题" => Some(Self::Theme),
            "tiles" | "磁贴" | "磁贴与布局" | "磁贴行为" => Some(Self::TilesAndLayout),
            "motion" | "动效" | "动效与反馈" => Some(Self::Motion),
            "list" | "list-view" | "列表视图" | "列表与数据" => Some(Self::ListView),
            "config" | "sync" | "data" | "配置与同步" | "配置" | "同步" => {
                Some(Self::ConfigAndSync)
            }
            "taskbar" | "taskbar-host" | "任务栏" | "任务栏托管" => Some(Self::TaskbarHost),
            "about" | "关于" => Some(Self::About),
            _ => None,
        }
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::ModeAndSummon => "system",
            Self::Theme => "theme",
            Self::TilesAndLayout => "tiles",
            Self::Motion => "motion",
            Self::ListView => "list",
            Self::ConfigAndSync => "config",
            Self::TaskbarHost => "taskbar",
            Self::About => "about",
        }
    }
}

pub(super) fn build_theme(builder: &mut LayoutBuilder, settings: &Settings) {
    if builder.collapsible_section(SettingsSectionId::ThemeAccent) {
        builder.switch_row(
            SettingsControlId::FollowSystemSwitch,
            "跟随系统强调色",
            Some("实时读取 Windows 系统个性化强调色"),
        );
        builder.swatch_grid(false, SETTINGS_THEME_COLOR_PRESETS.len());
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::ThemeBackdrop) {
        let desktop = settings.run_mode == RunMode::Desktop;
        if !desktop {
            builder.section("背板材质");
            for effect in BackgroundEffect::ALL {
                builder.choice_row(SettingsControlId::BackgroundEffect(effect), effect.label());
            }
            builder.sub_gap();
        }
        let effect = if desktop {
            BackgroundEffect::Custom
        } else {
            settings.background_effect
        };
        if !(effect == BackgroundEffect::Custom
            && settings.run_mode == RunMode::Start
            && settings.start_fullscreen)
            && matches!(effect, BackgroundEffect::Custom | BackgroundEffect::Acrylic)
        {
            builder.slider_row(SettingsControlId::PanelRadiusSlider, "面板圆角");
        }
        match effect {
            BackgroundEffect::Custom => {
                builder.section("背景类型");
                for source in BackgroundSource::ALL {
                    if settings.run_mode == RunMode::Start && source == BackgroundSource::Desktop {
                        continue;
                    }
                    builder.choice_row(SettingsControlId::BackgroundSource(source), source.label());
                }
                if settings.background_source == BackgroundSource::Image {
                    builder.sub_gap();
                    builder.image_picker_block();
                    builder.sub_gap();
                    for fit in BackgroundFit::ALL {
                        builder.choice_row(SettingsControlId::BackgroundFit(fit), fit.label());
                    }
                } else if settings.background_source == BackgroundSource::Solid {
                    builder.sub_gap();
                    builder.background_swatch_grid(SETTINGS_BACKGROUND_COLOR_PRESETS.len());
                }
                if settings.background_source != BackgroundSource::Solid {
                    builder.sub_gap();
                    builder.slider_row(SettingsControlId::BrightnessSlider, "背景压暗度");
                }
            }
            BackgroundEffect::Acrylic => {
                builder.slider_row(SettingsControlId::TransparencySlider, "透明度");
                builder.slider_row(SettingsControlId::BlurSlider, "模糊强度");
                builder.sub_gap();
                builder.section("亚克力底色");
                builder.swatch_grid(true, SETTINGS_TINT_COLOR_PRESETS.len());
            }
            BackgroundEffect::Liquid => {
                if !(settings.run_mode == RunMode::Start && settings.start_fullscreen) {
                    builder.slider_row(SettingsControlId::LiquidRadiusSlider, "玻璃圆角");
                }
                builder.slider_row(SettingsControlId::GlassBevelSlider, "折射厚度");
                builder.slider_row(SettingsControlId::RefractionSlider, "折射系数");
                builder.slider_row(SettingsControlId::GlassDispersionSlider, "色散增益");
                builder.slider_row(SettingsControlId::GlassBlurSlider, "磨砂模糊");
                builder.slider_row(SettingsControlId::GlassGlareSlider, "高光强度");
                builder.slider_row(SettingsControlId::TintOpacitySlider, "色调浓度");
                builder.sub_gap();
                builder.section("玻璃色调");
                builder.swatch_grid(true, SETTINGS_TINT_COLOR_PRESETS.len());
            }
        }
        if settings.run_mode == RunMode::Start && !settings.start_fullscreen {
            builder.sub_gap();
            builder.section("窗口边缘阴影");
            for level in WindowShadowLevel::ALL {
                builder.choice_row(SettingsControlId::WindowShadow(level), level.label());
            }
        }
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::ThemeTiles) {
        builder.choice_row(SettingsControlId::TileTheme(false), "亚克力磁贴");
        builder.choice_row(SettingsControlId::TileTheme(true), "液态玻璃磁贴");
        builder.sub_gap();
        if !settings.tile_liquid_glass {
            builder.slider_row(SettingsControlId::TileOpacitySlider, "磁贴不透明度");
            builder.slider_row(SettingsControlId::CornerSlider, "磁贴圆角");
        } else {
            builder.slider_row(SettingsControlId::CornerSlider, "磁贴圆角");
            builder.slider_row(SettingsControlId::TileGlassBevelSlider, "磁贴折射厚度");
            builder.slider_row(SettingsControlId::TileGlassRefractionSlider, "磁贴折射系数");
            builder.slider_row(SettingsControlId::TileGlassDispersionSlider, "磁贴色散增益");
            builder.slider_row(SettingsControlId::TileGlassBlurSlider, "磁贴磨砂模糊");
            builder.slider_row(SettingsControlId::TileGlassGlareSlider, "磁贴高光强度");
            builder.slider_row(
                SettingsControlId::TileGlassTintOpacitySlider,
                "磁贴色调浓度",
            );
        }
        builder.sub_gap();
        builder.switch_row(
            SettingsControlId::ShowTileLabelsSwitch,
            "显示磁贴标签",
            Some("关闭后隐藏磁贴左下角标题文字"),
        );
        builder.switch_row(
            SettingsControlId::AutoContrastSwitch,
            "自动文字对比度",
            None,
        );
        builder.end_group();
    }
}

pub(super) fn build_tiles(builder: &mut LayoutBuilder, _settings: &Settings) {
    if builder.collapsible_section(SettingsSectionId::TilesGrid) {
        builder.slider_row(SettingsControlId::TileScaleSlider, "整体缩放");
        builder.slider_row(SettingsControlId::IconScaleSlider, "图标整体缩放");
        builder.slider_row(SettingsControlId::TileGapSlider, "磁贴间距");
        builder.slider_row(SettingsControlId::GroupUnitsSlider, "分组列宽");
        builder.slider_row(SettingsControlId::GroupGapSlider, "分组间距");
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::TilesInteraction) {
        builder.switch_row(
            SettingsControlId::TileDragAvoidanceSwitch,
            "拖动时磁贴避让",
            Some("关闭后拖动到其他磁贴上方不会挤开对方，无空位时将回到原处"),
        );
        builder.switch_row(
            SettingsControlId::TileGlassTensionSwitch,
            "液态张力（排斥 / 融合）",
            Some("液态玻璃磁贴拖动靠近时排斥形变，按住 Ctrl 叠合时融合为文件夹"),
        );
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::TilesDefaultSize) {
        builder.default_size_block();
        builder.end_group();
    }
}

pub(super) fn build_list(builder: &mut LayoutBuilder) {
    if builder.collapsible_section(SettingsSectionId::ListSort) {
        builder.section("默认排序");
        for mode in LIST_SORT_MODES {
            builder.choice_row(SettingsControlId::SortMode(mode), mode.label());
        }
        builder.sub_gap();
        builder.switch_row(
            SettingsControlId::SortDescendingSwitch,
            "倒序排列",
            Some("开启后按所选分组顺序反向排列"),
        );
        builder.end_group();
    }
}

pub(super) fn build_config_and_sync(
    builder: &mut LayoutBuilder,
    presets: &[bicktop_core::ConfigPreset],
) {
    if builder.collapsible_section(SettingsSectionId::ConfigPresets) {
        builder.body("内置预设会应用推荐外观与布局（亚克力与自定义均无圆角）");
        let gap = 8.0_f32;
        let btn_w = ((builder.content_width - gap * 2.0) / 3.0).max(80.0);
        let effects = [
            BackgroundEffect::Acrylic,
            BackgroundEffect::Liquid,
            BackgroundEffect::Custom,
        ];
        for (i, eff) in effects.into_iter().enumerate() {
            builder.push_control(
                SettingsControlId::ApplyBuiltinPreset(eff),
                DipRect::new(
                    builder.x + i as f32 * (btn_w + gap),
                    builder.y,
                    btn_w,
                    CONTROL_HEIGHT_DIP,
                ),
            );
        }
        builder.y += CONTROL_HEIGHT_DIP + ROW_GAP_DIP + 4.0;

        let save_w = 132.0_f32.min(builder.content_width * 0.4);
        let input_w = (builder.content_width - save_w - gap).max(120.0);
        builder.push_control(
            SettingsControlId::PresetNameInput,
            DipRect::new(builder.x, builder.y, input_w, CONTROL_HEIGHT_DIP),
        );
        builder.push_control(
            SettingsControlId::SaveCurrentPreset,
            DipRect::new(
                builder.x + input_w + gap,
                builder.y,
                save_w,
                CONTROL_HEIGHT_DIP,
            ),
        );
        builder.y += CONTROL_HEIGHT_DIP + ROW_GAP_DIP;

        if !presets.is_empty() {
            builder.sub_gap();
            let action_w = 64.0_f32;
            for (i, _) in presets.iter().enumerate() {
                let del_x = builder.right - action_w;
                let apply_x = del_x - gap - action_w;
                builder.push_control(
                    SettingsControlId::ApplyUserPreset(i),
                    DipRect::new(apply_x, builder.y, action_w, 34.0),
                );
                builder.push_control(
                    SettingsControlId::DeleteUserPreset(i),
                    DipRect::new(del_x, builder.y, action_w, 34.0),
                );
                builder.y += 34.0 + ROW_GAP_DIP;
            }
        }
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::ConfigSync) {
        builder.right_button(SettingsControlId::ResyncDesktop, "重新同步桌面磁贴");
        builder.switch_row(
            SettingsControlId::SyncPinnedStartSwitch,
            "启动时同步开始屏幕固定项",
            Some("只读系统开始布局，不修改系统内容"),
        );
        builder.sub_gap();
        builder.right_button(SettingsControlId::SyncPinnedStartNow, "立即同步开始固定项");
        builder.right_button(
            SettingsControlId::SyncUserStartMenu,
            "从当前用户开始菜单同步",
        );
        builder.right_button(
            SettingsControlId::ManualChooseStartItems,
            "手动选择开始菜单项",
        );
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::ConfigStorage) {
        for location in crate::config_dir::ConfigStorageLocation::ALL {
            builder.choice_row(SettingsControlId::ConfigStorage(location), location.label());
        }
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::ConfigBackup) {
        builder.right_button(SettingsControlId::ExportBackup, "导出配置备份 (.json)");
        builder.right_button(SettingsControlId::ImportBackup, "导入恢复配置 (.json)");
        builder.right_button(SettingsControlId::ResetDefaults, "恢复默认设置");
        builder.end_group();
    }
}

pub(super) fn build_taskbar_host(builder: &mut LayoutBuilder, settings: &Settings) {
    if builder.collapsible_section(SettingsSectionId::TaskbarStartButton) {
        builder.switch_row(
            SettingsControlId::TaskbarStartButtonSwitch,
            "托管左下角 Windows 开始按钮",
            Some("直接替换左下角原生开始图标；左键呼出 Bicktop，右键保留系统 Win+X"),
        );
        builder.sub_gap();
        builder.section("开始按钮样式");
        for style in TaskbarStartStyle::ALL {
            builder.choice_row(SettingsControlId::TaskbarStartStyle(style), style.label());
        }
        if settings.taskbar_start_style.supports_custom_color() {
            builder.sub_gap();
            builder.section("开始按钮配色");
            for mode in TaskbarStartColorMode::ALL {
                builder.choice_row(SettingsControlId::TaskbarStartColorMode(mode), mode.label());
            }
            if settings.taskbar_start_color_mode == TaskbarStartColorMode::Custom {
                builder.sub_gap();
                builder.taskbar_start_swatch_grid(SETTINGS_THEME_COLOR_PRESETS.len());
            }
        }
        builder.end_group();
    }

    if builder.collapsible_section(SettingsSectionId::TaskbarAppearance) {
        for appearance in TaskbarAppearance::ALL {
            builder.choice_row(
                SettingsControlId::TaskbarAppearance(appearance),
                appearance.label(),
            );
        }
        builder.end_group();
    }
}
