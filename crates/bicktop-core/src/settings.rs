use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::background::{BackgroundEffect, BackgroundFit, BackgroundSource};
use crate::glass_filters::{GlassFilterStack, WindowCornerMask};
use crate::list_view::ListSortMode;
use crate::run_mode::{
    AnimationRefreshMode, ContextMenuScope, CustomHotkey, LeftRailConfig, RunMode, StartAnchor,
    StartAnimation, StartHotkey, clamp_start_size,
};
use crate::tile_board::TileSize;

pub use crate::tile_style::{
    DEFAULT_GROUP_GAP_DIP, DEFAULT_GROUP_UNITS, DEFAULT_HOVER_REVEAL_INTENSITY,
    DEFAULT_TILE_CORNER_RADIUS_DIP, DEFAULT_TILE_GAP_DIP, DEFAULT_TILE_OPACITY, DEFAULT_TILE_SCALE,
    GROUP_GAP_MAX_DIP, GROUP_GAP_MIN_DIP, GROUP_UNIT_OPTIONS, GROUP_UNITS_MAX, GROUP_UNITS_MIN,
    HOVER_REVEAL_INTENSITY_MAX, HOVER_REVEAL_INTENSITY_MIN, TILE_CORNER_RADIUS_MAX_DIP,
    TILE_CORNER_RADIUS_MIN_DIP, TILE_GAP_MAX_DIP, TILE_GAP_MIN_DIP, TILE_OPACITY_MAX,
    TILE_OPACITY_MIN, TILE_SCALE_MAX, TILE_SCALE_MIN, TileColorMode,
};

pub const CURRENT_SCHEMA_VERSION: u32 = 4;
pub const DEFAULT_ANIMATION_SPEED: f32 = 1.0;
pub const ANIMATION_SPEED_LIMITS: (f32, f32) = (0.0, 3.0);
pub const DEFAULT_REDUCE_MOTION: bool = false;
pub const TILE_CORNER_RADIUS_LIMITS: (f32, f32) =
    (TILE_CORNER_RADIUS_MIN_DIP, TILE_CORNER_RADIUS_MAX_DIP);
pub const TILE_SCALE_LIMITS: (f32, f32) = (TILE_SCALE_MIN, TILE_SCALE_MAX);
pub const TILE_GAP_LIMITS: (f32, f32) = (TILE_GAP_MIN_DIP, TILE_GAP_MAX_DIP);
pub const GROUP_GAP_LIMITS: (f32, f32) = (GROUP_GAP_MIN_DIP, GROUP_GAP_MAX_DIP);
pub const TILE_OPACITY_LIMITS: (f32, f32) = (TILE_OPACITY_MIN, TILE_OPACITY_MAX);
pub const HOVER_REVEAL_INTENSITY_LIMITS: (f32, f32) =
    (HOVER_REVEAL_INTENSITY_MIN, HOVER_REVEAL_INTENSITY_MAX);

pub const DEFAULT_BLUR_SIGMA: f32 = 20.0;
pub const BLUR_SIGMA_LIMITS: (f32, f32) = (0.0, 64.0);
pub const DEFAULT_TINT_COLOR: &str = "#0B0F14";
pub const DEFAULT_TINT_OPACITY: f32 = 0.60;
pub const TINT_OPACITY_LIMITS: (f32, f32) = (0.0, 1.0);
pub const DEFAULT_WALLPAPER_BRIGHTNESS: f32 = -0.35;
pub const WALLPAPER_BRIGHTNESS_LIMITS: (f32, f32) = (-1.0, 0.0);
pub const DEFAULT_WALLPAPER_SATURATION: f32 = 1.0;
pub const WALLPAPER_SATURATION_LIMITS: (f32, f32) = (0.0, 2.0);
pub const DEFAULT_NOISE: f32 = 0.0;
pub const NOISE_LIMITS: (f32, f32) = (0.0, 0.08);
pub const DEFAULT_AUTO_CONTRAST: bool = true;
pub const DEFAULT_TRANSPARENCY_ENABLED: bool = true;
pub const DEFAULT_FOLLOW_SYSTEM_THEME: bool = false;
pub const DEFAULT_THEME_COLOR: &str = "#0078D4";
pub const DEFAULT_TILE_SIZE: TileSize = TileSize::Medium;
pub const DEFAULT_LIST_SORT_DESCENDING: bool = false;
pub const DEFAULT_BACKGROUND_SOLID_COLOR: &str = "#14181F";
pub const DEFAULT_SYNC_PINNED_START_ON_LAUNCH: bool = false;
pub const DEFAULT_LIQUID_GLASS_RADIUS_DIP: f32 = 16.0;
pub const LIQUID_GLASS_RADIUS_LIMITS: (f32, f32) = (0.0, 120.0);
pub const DEFAULT_PANEL_RADIUS_DIP: f32 = 12.0;
pub const PANEL_RADIUS_LIMITS: (f32, f32) = (0.0, 32.0);
pub const DEFAULT_BACKGROUND_TRANSPARENCY: f32 = 0.40;
pub const BACKGROUND_TRANSPARENCY_LIMITS: (f32, f32) = (0.0, 1.0);
pub const DEFAULT_GLASS_TINT_COLOR: &str = "#BFE6FF";
pub const DEFAULT_GLASS_TINT_OPACITY: f32 = 0.18;
pub const GLASS_TINT_OPACITY_LIMITS: (f32, f32) = (0.0, 1.0);
pub const DEFAULT_REFRACTION_STRENGTH: f32 = 1.0;
pub const REFRACTION_STRENGTH_LIMITS: (f32, f32) = (0.0, 4.0);
pub const DEFAULT_GLASS_DISPERSION: f32 = 0.85;
pub const GLASS_DISPERSION_LIMITS: (f32, f32) = (0.0, 10.0);
pub const DEFAULT_GLASS_BLUR_SIGMA: f32 = 2.0;
pub const GLASS_BLUR_SIGMA_LIMITS: (f32, f32) = (0.0, 40.0);
pub const DEFAULT_GLASS_BEVEL_DIP: f32 = 24.0;
pub const GLASS_BEVEL_DIP_LIMITS: (f32, f32) = (4.0, 120.0);
pub const DEFAULT_GLASS_GLARE_INTENSITY: f32 = 1.0;
pub const GLASS_GLARE_INTENSITY_LIMITS: (f32, f32) = (0.0, 3.0);
pub const DEFAULT_TILE_LIQUID_GLASS: bool = false;
pub const DEFAULT_TILE_GLASS_TENSION: bool = true;
pub const DEFAULT_TILE_DRAG_AVOIDANCE: bool = true;
pub const DEFAULT_TILE_GLASS_REFRACTION: f32 = 1.25;
pub const TILE_GLASS_REFRACTION_LIMITS: (f32, f32) = (0.0, 4.0);
pub const DEFAULT_TILE_GLASS_DISPERSION: f32 = 1.20;
pub const TILE_GLASS_DISPERSION_LIMITS: (f32, f32) = (0.0, 10.0);
pub const DEFAULT_TILE_GLASS_BEVEL_DIP: f32 = 14.0;
pub const TILE_GLASS_BEVEL_DIP_LIMITS: (f32, f32) = (4.0, 80.0);
pub const DEFAULT_TILE_GLASS_BLUR_SIGMA: f32 = 0.0;
pub const TILE_GLASS_BLUR_SIGMA_LIMITS: (f32, f32) = (0.0, 40.0);
pub const DEFAULT_TILE_GLASS_GLARE_INTENSITY: f32 = 1.10;
pub const TILE_GLASS_GLARE_INTENSITY_LIMITS: (f32, f32) = (0.0, 3.0);
pub const DEFAULT_TILE_GLASS_TINT_OPACITY: f32 = 0.18;
pub const TILE_GLASS_TINT_OPACITY_LIMITS: (f32, f32) = (0.0, 1.0);
pub const DEFAULT_START_WIDTH_DIP: f32 = 960.0;
pub const DEFAULT_START_HEIGHT_DIP: f32 = 640.0;
pub const DEFAULT_SHOW_TILE_LABELS: bool = true;
pub const DEFAULT_HOT_CORNER_ENABLED: bool = false;
pub const DEFAULT_CONTEXT_MENU_ENABLED: bool = false;
pub const DEFAULT_HIDE_TRAY_ICON: bool = false;
pub const DEFAULT_ICON_SCALE: f32 = 1.0;
pub const ICON_SCALE_LIMITS: (f32, f32) = (0.50, 2.00);
pub const DEFAULT_TASKBAR_START_BUTTON_ENABLED: bool = true;
pub const DEFAULT_TASKBAR_START_CUSTOM_COLOR: &str = "#0078D4";
pub const DEFAULT_AUTO_CHECK_UPDATES: bool = true;
pub const DEFAULT_SHOW_CHANGELOG_AFTER_UPDATE: bool = true;
pub const DEFAULT_SHOW_TUTORIAL_AFTER_UPDATE: bool = true;

/// Entrance animation style for grid tiles.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TileRevealMode {
    #[default]
    Staggered,
    Simplified,
}

impl TileRevealMode {
    pub const ALL: [Self; 2] = [Self::Staggered, Self::Simplified];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Staggered => "交错入场（逐个延迟）",
            Self::Simplified => "简化入场（同步快速）",
        }
    }
}

/// Vector icon style for the hosted taskbar Start button overlay.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskbarStartStyle {
    Win10Perspective,
    Win11Default,
    Win11SharpWhite,
    #[default]
    BicktopLogo,
    NativeClickOnly,
}

impl TaskbarStartStyle {
    pub const ALL: [Self; 5] = [
        Self::Win10Perspective,
        Self::Win11Default,
        Self::Win11SharpWhite,
        Self::BicktopLogo,
        Self::NativeClickOnly,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Win10Perspective => "Win10 经典斜透视",
            Self::Win11Default => "Win11 默认（蓝渐变）",
            Self::Win11SharpWhite => "Win11 无圆角纯白",
            Self::BicktopLogo => "Bicktop 专属徽标",
            Self::NativeClickOnly => "保留原图标（仅托管点击）",
        }
    }

    #[must_use]
    pub const fn supports_custom_color(self) -> bool {
        !matches!(self, Self::Win11Default | Self::NativeClickOnly)
    }
}

/// Color mode for customizable hosted taskbar Start button styles.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskbarStartColorMode {
    #[default]
    FollowTheme,
    AutoMonochrome,
    Custom,
}

impl TaskbarStartColorMode {
    pub const ALL: [Self; 3] = [Self::FollowTheme, Self::AutoMonochrome, Self::Custom];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::FollowTheme => "同步主题色",
            Self::AutoMonochrome => "自动纯白 / 深灰",
            Self::Custom => "自定义颜色",
        }
    }
}

/// Native taskbar surface style applied without DLL injection.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskbarAppearance {
    #[default]
    System,
    Transparent,
    Acrylic,
}

impl TaskbarAppearance {
    pub const ALL: [Self; 3] = [Self::System, Self::Transparent, Self::Acrylic];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::Transparent => "完全透明",
            Self::Acrylic => "亚克力磨砂",
        }
    }
}

/// Outer hardware shadow level for non-fullscreen Start mode.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowShadowLevel {
    None,
    Soft,
    #[default]
    Standard,
    Deep,
}

impl WindowShadowLevel {
    pub const ALL: [Self; 4] = [Self::None, Self::Soft, Self::Standard, Self::Deep];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "无",
            Self::Soft => "柔和",
            Self::Standard => "标准",
            Self::Deep => "深邃",
        }
    }

    #[must_use]
    pub const fn blur_radius_dip(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Soft => 14.0,
            Self::Standard => 24.0,
            Self::Deep => 36.0,
        }
    }
}

/// An sRGB color serialized as `#RRGGBB` for human-editable settings files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    #[must_use]
    pub const fn channels(self) -> [u8; 3] {
        [self.r, self.g, self.b]
    }

    #[must_use]
    pub fn mix(self, other: Self, amount: f32) -> Self {
        let amount = amount.clamp(0.0, 1.0);
        let inv = 1.0 - amount;
        Self::new(
            (f32::from(self.r) * inv + f32::from(other.r) * amount).round() as u8,
            (f32::from(self.g) * inv + f32::from(other.g) * amount).round() as u8,
            (f32::from(self.b) * inv + f32::from(other.b) * amount).round() as u8,
        )
    }

    #[must_use]
    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl fmt::Display for RgbColor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Parses `#RRGGBB` (and tolerates a leading/trailing space or missing `#`).
pub fn parse_hex_color(value: &str) -> Result<RgbColor, String> {
    let value = value.trim().strip_prefix('#').unwrap_or(value.trim());
    if value.len() != 6 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("颜色必须为 #RRGGBB：{value}"));
    }
    let red = u8::from_str_radix(&value[0..2], 16).map_err(|error| error.to_string())?;
    let green = u8::from_str_radix(&value[2..4], 16).map_err(|error| error.to_string())?;
    let blue = u8::from_str_radix(&value[4..6], 16).map_err(|error| error.to_string())?;
    Ok(RgbColor::new(red, green, blue))
}

impl Serialize for RgbColor {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for RgbColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        parse_hex_color(&value).map_err(serde::de::Error::custom)
    }
}

/// User settings persisted as JSON. All fields have defaults so adding fields
/// remains forward compatible for older settings files.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    pub animation_speed: f32,
    pub reduce_motion: bool,
    pub tile_corner_radius_dip: f32,
    pub group_units: u16,
    pub tile_scale: f32,
    pub tile_gap_dip: f32,
    pub group_gap_dip: f32,
    pub tile_opacity: f32,
    pub show_tile_labels: bool,
    pub default_tile_size: TileSize,
    pub tile_color_mode: TileColorMode,
    pub window_shadow: WindowShadowLevel,
    pub hover_reveal_intensity: f32,
    pub hot_corner_enabled: bool,
    pub transparency_enabled: bool,
    pub blur_sigma: f32,
    pub theme_color: RgbColor,
    pub follow_system_theme: bool,
    pub tint_color: RgbColor,
    pub tint_opacity: f32,
    pub recent_custom_colors: Vec<RgbColor>,
    pub wallpaper_brightness: f32,
    pub wallpaper_saturation: f32,
    pub noise: f32,
    pub auto_contrast: bool,
    pub background_source: BackgroundSource,
    pub background_effect: BackgroundEffect,
    pub background_image_path: String,
    pub background_fit: BackgroundFit,
    pub background_solid_color: RgbColor,
    pub liquid_glass_radius_dip: f32,
    pub panel_radius_dip: f32,
    pub background_transparency: f32,
    pub glass_tint_color: RgbColor,
    pub glass_tint_opacity: f32,
    pub refraction_strength: f32,
    #[serde(default = "default_glass_dispersion")]
    pub glass_dispersion: f32,
    #[serde(default = "default_glass_blur_sigma")]
    pub glass_blur_sigma: f32,
    #[serde(default = "default_glass_bevel_dip")]
    pub glass_bevel_dip: f32,
    #[serde(default = "default_glass_glare_intensity")]
    pub glass_glare_intensity: f32,
    #[serde(default)]
    pub glass_filters: GlassFilterStack,
    #[serde(default)]
    pub tile_liquid_glass: bool,
    #[serde(default = "default_tile_glass_tension")]
    pub tile_glass_tension: bool,
    #[serde(default = "default_tile_drag_avoidance")]
    pub tile_drag_avoidance: bool,
    #[serde(default = "default_tile_glass_refraction")]
    pub tile_glass_refraction: f32,
    #[serde(default = "default_tile_glass_dispersion")]
    pub tile_glass_dispersion: f32,
    #[serde(default = "default_tile_glass_bevel_dip")]
    pub tile_glass_bevel_dip: f32,
    #[serde(default = "default_tile_glass_blur_sigma")]
    pub tile_glass_blur_sigma: f32,
    #[serde(default = "default_tile_glass_glare_intensity")]
    pub tile_glass_glare_intensity: f32,
    #[serde(default = "default_tile_glass_tint_opacity")]
    pub tile_glass_tint_opacity: f32,
    pub sync_pinned_start_on_launch: bool,
    pub list_sort_mode: ListSortMode,
    pub list_sort_descending: bool,
    pub run_mode: RunMode,
    pub launch_on_startup: bool,
    #[serde(default)]
    pub context_menu_enabled: bool,
    #[serde(default)]
    pub context_menu_scope: ContextMenuScope,
    #[serde(default)]
    pub hide_tray_icon: bool,
    #[serde(default = "default_icon_scale")]
    pub icon_scale: f32,
    #[serde(default)]
    pub onboarding_completed: bool,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default = "default_show_changelog_after_update")]
    pub show_changelog_after_update: bool,
    #[serde(default = "default_show_tutorial_after_update")]
    pub show_tutorial_after_update: bool,
    #[serde(default)]
    pub last_seen_version: String,
    #[serde(default)]
    pub taskbar_start_button_enabled: bool,
    #[serde(default)]
    pub taskbar_start_style: TaskbarStartStyle,
    #[serde(default)]
    pub taskbar_start_color_mode: TaskbarStartColorMode,
    #[serde(default = "default_taskbar_start_custom_color")]
    pub taskbar_start_custom_color: RgbColor,
    #[serde(default)]
    pub taskbar_appearance: TaskbarAppearance,
    pub start_win_key_enabled: bool,
    pub start_hotkey: StartHotkey,
    #[serde(default)]
    pub custom_start_hotkey: CustomHotkey,
    #[serde(default = "default_animation_speed")]
    pub start_motion_speed: f32,
    #[serde(default = "default_animation_speed")]
    pub tile_reveal_speed: f32,
    #[serde(default = "default_animation_speed")]
    pub view_switch_speed: f32,
    #[serde(default = "default_animation_speed")]
    pub ui_motion_speed: f32,
    #[serde(default)]
    pub left_rail: LeftRailConfig,
    pub start_fullscreen: bool,
    pub start_width_dip: f32,
    pub start_height_dip: f32,
    pub start_anchor: StartAnchor,
    pub start_animation: StartAnimation,
    #[serde(default)]
    pub tile_reveal_mode: TileRevealMode,
    #[serde(default)]
    pub animation_refresh_mode: AnimationRefreshMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            animation_speed: DEFAULT_ANIMATION_SPEED,
            reduce_motion: DEFAULT_REDUCE_MOTION,
            tile_corner_radius_dip: DEFAULT_TILE_CORNER_RADIUS_DIP,
            group_units: DEFAULT_GROUP_UNITS,
            tile_scale: DEFAULT_TILE_SCALE,
            tile_gap_dip: DEFAULT_TILE_GAP_DIP,
            group_gap_dip: DEFAULT_GROUP_GAP_DIP,
            tile_opacity: DEFAULT_TILE_OPACITY,
            show_tile_labels: DEFAULT_SHOW_TILE_LABELS,
            default_tile_size: DEFAULT_TILE_SIZE,
            tile_color_mode: TileColorMode::IconDerived,
            window_shadow: WindowShadowLevel::default(),
            hover_reveal_intensity: DEFAULT_HOVER_REVEAL_INTENSITY,
            hot_corner_enabled: DEFAULT_HOT_CORNER_ENABLED,
            transparency_enabled: DEFAULT_TRANSPARENCY_ENABLED,
            blur_sigma: DEFAULT_BLUR_SIGMA,
            theme_color: parse_hex_color(DEFAULT_THEME_COLOR).expect("static default color"),
            follow_system_theme: DEFAULT_FOLLOW_SYSTEM_THEME,
            tint_color: parse_hex_color(DEFAULT_TINT_COLOR).expect("static default color"),
            tint_opacity: DEFAULT_TINT_OPACITY,
            recent_custom_colors: Vec::new(),
            wallpaper_brightness: DEFAULT_WALLPAPER_BRIGHTNESS,
            wallpaper_saturation: DEFAULT_WALLPAPER_SATURATION,
            noise: DEFAULT_NOISE,
            auto_contrast: DEFAULT_AUTO_CONTRAST,
            background_source: BackgroundSource::Desktop,
            background_effect: BackgroundEffect::Acrylic,
            background_image_path: String::new(),
            background_fit: BackgroundFit::Fill,
            background_solid_color: parse_hex_color(DEFAULT_BACKGROUND_SOLID_COLOR)
                .expect("static default color"),
            liquid_glass_radius_dip: DEFAULT_LIQUID_GLASS_RADIUS_DIP,
            panel_radius_dip: DEFAULT_PANEL_RADIUS_DIP,
            background_transparency: DEFAULT_BACKGROUND_TRANSPARENCY,
            glass_tint_color: parse_hex_color(DEFAULT_GLASS_TINT_COLOR)
                .expect("static default color"),
            glass_tint_opacity: DEFAULT_GLASS_TINT_OPACITY,
            refraction_strength: DEFAULT_REFRACTION_STRENGTH,
            glass_dispersion: DEFAULT_GLASS_DISPERSION,
            glass_blur_sigma: DEFAULT_GLASS_BLUR_SIGMA,
            glass_bevel_dip: DEFAULT_GLASS_BEVEL_DIP,
            glass_glare_intensity: DEFAULT_GLASS_GLARE_INTENSITY,
            glass_filters: GlassFilterStack::from_legacy_params(
                WindowCornerMask::Squircle,
                DEFAULT_LIQUID_GLASS_RADIUS_DIP,
                DEFAULT_GLASS_BEVEL_DIP,
                DEFAULT_REFRACTION_STRENGTH,
                DEFAULT_GLASS_DISPERSION,
                DEFAULT_GLASS_BLUR_SIGMA,
                DEFAULT_GLASS_GLARE_INTENSITY,
                parse_hex_color(DEFAULT_GLASS_TINT_COLOR).expect("static default color"),
                DEFAULT_GLASS_TINT_OPACITY,
            ),
            tile_liquid_glass: DEFAULT_TILE_LIQUID_GLASS,
            tile_glass_tension: DEFAULT_TILE_GLASS_TENSION,
            tile_drag_avoidance: DEFAULT_TILE_DRAG_AVOIDANCE,
            tile_glass_refraction: DEFAULT_TILE_GLASS_REFRACTION,
            tile_glass_dispersion: DEFAULT_TILE_GLASS_DISPERSION,
            tile_glass_bevel_dip: DEFAULT_TILE_GLASS_BEVEL_DIP,
            tile_glass_blur_sigma: DEFAULT_TILE_GLASS_BLUR_SIGMA,
            tile_glass_glare_intensity: DEFAULT_TILE_GLASS_GLARE_INTENSITY,
            tile_glass_tint_opacity: DEFAULT_TILE_GLASS_TINT_OPACITY,
            sync_pinned_start_on_launch: DEFAULT_SYNC_PINNED_START_ON_LAUNCH,
            list_sort_mode: ListSortMode::NameInitial,
            list_sort_descending: DEFAULT_LIST_SORT_DESCENDING,
            run_mode: RunMode::default(),
            launch_on_startup: false,
            context_menu_enabled: ContextMenuScope::default().is_enabled(),
            context_menu_scope: ContextMenuScope::default(),
            hide_tray_icon: DEFAULT_HIDE_TRAY_ICON,
            icon_scale: DEFAULT_ICON_SCALE,
            onboarding_completed: false,
            auto_check_updates: DEFAULT_AUTO_CHECK_UPDATES,
            show_changelog_after_update: DEFAULT_SHOW_CHANGELOG_AFTER_UPDATE,
            show_tutorial_after_update: DEFAULT_SHOW_TUTORIAL_AFTER_UPDATE,
            last_seen_version: String::new(),
            taskbar_start_button_enabled: DEFAULT_TASKBAR_START_BUTTON_ENABLED,
            taskbar_start_style: TaskbarStartStyle::default(),
            tile_reveal_mode: TileRevealMode::default(),
            animation_refresh_mode: AnimationRefreshMode::default(),
            taskbar_start_color_mode: TaskbarStartColorMode::default(),
            taskbar_start_custom_color: default_taskbar_start_custom_color(),
            taskbar_appearance: TaskbarAppearance::default(),
            start_win_key_enabled: true,
            start_hotkey: StartHotkey::default(),
            custom_start_hotkey: CustomHotkey::default(),
            start_motion_speed: DEFAULT_ANIMATION_SPEED,
            tile_reveal_speed: DEFAULT_ANIMATION_SPEED,
            view_switch_speed: DEFAULT_ANIMATION_SPEED,
            ui_motion_speed: DEFAULT_ANIMATION_SPEED,
            left_rail: LeftRailConfig::default(),
            start_fullscreen: false,
            start_width_dip: DEFAULT_START_WIDTH_DIP,
            start_height_dip: DEFAULT_START_HEIGHT_DIP,
            start_anchor: StartAnchor::default(),
            start_animation: StartAnimation::default(),
        }
    }
}

impl Settings {
    /// Repair values that could otherwise make the UI unusable.
    pub fn sanitize(&mut self) -> bool {
        let before = self.clone();
        self.schema_version = CURRENT_SCHEMA_VERSION;
        self.animation_speed = sanitize_f32(
            self.animation_speed,
            DEFAULT_ANIMATION_SPEED,
            ANIMATION_SPEED_LIMITS,
        );
        self.tile_corner_radius_dip = sanitize_f32(
            self.tile_corner_radius_dip,
            DEFAULT_TILE_CORNER_RADIUS_DIP,
            TILE_CORNER_RADIUS_LIMITS,
        );
        self.group_units = self.group_units.clamp(GROUP_UNITS_MIN, GROUP_UNITS_MAX);
        self.tile_scale = sanitize_f32(self.tile_scale, DEFAULT_TILE_SCALE, TILE_SCALE_LIMITS);
        self.icon_scale = sanitize_f32(self.icon_scale, DEFAULT_ICON_SCALE, ICON_SCALE_LIMITS);
        self.tile_gap_dip = sanitize_f32(self.tile_gap_dip, DEFAULT_TILE_GAP_DIP, TILE_GAP_LIMITS);
        self.group_gap_dip =
            sanitize_f32(self.group_gap_dip, DEFAULT_GROUP_GAP_DIP, GROUP_GAP_LIMITS);
        self.tile_opacity =
            sanitize_f32(self.tile_opacity, DEFAULT_TILE_OPACITY, TILE_OPACITY_LIMITS);
        self.hover_reveal_intensity = sanitize_f32(
            self.hover_reveal_intensity,
            DEFAULT_HOVER_REVEAL_INTENSITY,
            HOVER_REVEAL_INTENSITY_LIMITS,
        );
        self.hot_corner_enabled = false;
        self.default_tile_size = self.default_tile_size.normalized();
        self.blur_sigma = sanitize_f32(self.blur_sigma, DEFAULT_BLUR_SIGMA, BLUR_SIGMA_LIMITS);
        self.tint_opacity =
            sanitize_f32(self.tint_opacity, DEFAULT_TINT_OPACITY, TINT_OPACITY_LIMITS);
        self.wallpaper_brightness = sanitize_f32(
            self.wallpaper_brightness,
            DEFAULT_WALLPAPER_BRIGHTNESS,
            WALLPAPER_BRIGHTNESS_LIMITS,
        );
        self.wallpaper_saturation = sanitize_f32(
            self.wallpaper_saturation,
            DEFAULT_WALLPAPER_SATURATION,
            WALLPAPER_SATURATION_LIMITS,
        );
        self.noise = sanitize_f32(self.noise, DEFAULT_NOISE, NOISE_LIMITS);
        if self.background_image_path.contains('\0') {
            self.background_image_path.clear();
        }
        let trimmed_ver = self.last_seen_version.trim();
        if trimmed_ver.contains('\0') || trimmed_ver.len() > 32 {
            self.last_seen_version.clear();
        } else if trimmed_ver != self.last_seen_version {
            self.last_seen_version = trimmed_ver.to_owned();
        }
        self.liquid_glass_radius_dip = sanitize_f32(
            self.liquid_glass_radius_dip,
            DEFAULT_LIQUID_GLASS_RADIUS_DIP,
            LIQUID_GLASS_RADIUS_LIMITS,
        );
        self.panel_radius_dip = sanitize_f32(
            self.panel_radius_dip,
            DEFAULT_PANEL_RADIUS_DIP,
            PANEL_RADIUS_LIMITS,
        );
        self.background_transparency = sanitize_f32(
            self.background_transparency,
            DEFAULT_BACKGROUND_TRANSPARENCY,
            BACKGROUND_TRANSPARENCY_LIMITS,
        );
        self.glass_tint_opacity = sanitize_f32(
            self.glass_tint_opacity,
            DEFAULT_GLASS_TINT_OPACITY,
            GLASS_TINT_OPACITY_LIMITS,
        );
        self.refraction_strength = sanitize_f32(
            self.refraction_strength,
            DEFAULT_REFRACTION_STRENGTH,
            REFRACTION_STRENGTH_LIMITS,
        );
        self.glass_dispersion = sanitize_f32(
            self.glass_dispersion,
            DEFAULT_GLASS_DISPERSION,
            GLASS_DISPERSION_LIMITS,
        );
        self.glass_blur_sigma = sanitize_f32(
            self.glass_blur_sigma,
            DEFAULT_GLASS_BLUR_SIGMA,
            GLASS_BLUR_SIGMA_LIMITS,
        );
        self.glass_bevel_dip = sanitize_f32(
            self.glass_bevel_dip,
            DEFAULT_GLASS_BEVEL_DIP,
            GLASS_BEVEL_DIP_LIMITS,
        );
        self.glass_glare_intensity = sanitize_f32(
            self.glass_glare_intensity,
            DEFAULT_GLASS_GLARE_INTENSITY,
            GLASS_GLARE_INTENSITY_LIMITS,
        );
        if self.glass_filters.is_empty() {
            self.glass_filters = GlassFilterStack::from_legacy_params(
                WindowCornerMask::Squircle,
                self.liquid_glass_radius_dip,
                self.glass_bevel_dip,
                self.refraction_strength,
                self.glass_dispersion,
                self.glass_blur_sigma,
                self.glass_glare_intensity,
                self.glass_tint_color,
                self.glass_tint_opacity,
            );
        } else {
            self.glass_filters.sanitize();
        }
        self.tile_glass_refraction = sanitize_f32(
            self.tile_glass_refraction,
            DEFAULT_TILE_GLASS_REFRACTION,
            TILE_GLASS_REFRACTION_LIMITS,
        );
        self.tile_glass_dispersion = sanitize_f32(
            self.tile_glass_dispersion,
            DEFAULT_TILE_GLASS_DISPERSION,
            TILE_GLASS_DISPERSION_LIMITS,
        );
        self.tile_glass_bevel_dip = sanitize_f32(
            self.tile_glass_bevel_dip,
            DEFAULT_TILE_GLASS_BEVEL_DIP,
            TILE_GLASS_BEVEL_DIP_LIMITS,
        );
        self.tile_glass_blur_sigma = sanitize_f32(
            self.tile_glass_blur_sigma,
            DEFAULT_TILE_GLASS_BLUR_SIGMA,
            TILE_GLASS_BLUR_SIGMA_LIMITS,
        );
        self.tile_glass_glare_intensity = sanitize_f32(
            self.tile_glass_glare_intensity,
            DEFAULT_TILE_GLASS_GLARE_INTENSITY,
            TILE_GLASS_GLARE_INTENSITY_LIMITS,
        );
        self.tile_glass_tint_opacity = sanitize_f32(
            self.tile_glass_tint_opacity,
            DEFAULT_TILE_GLASS_TINT_OPACITY,
            TILE_GLASS_TINT_OPACITY_LIMITS,
        );
        self.start_motion_speed = sanitize_f32(
            self.start_motion_speed,
            DEFAULT_ANIMATION_SPEED,
            ANIMATION_SPEED_LIMITS,
        );
        self.tile_reveal_speed = sanitize_f32(
            self.tile_reveal_speed,
            DEFAULT_ANIMATION_SPEED,
            ANIMATION_SPEED_LIMITS,
        );
        self.view_switch_speed = sanitize_f32(
            self.view_switch_speed,
            DEFAULT_ANIMATION_SPEED,
            ANIMATION_SPEED_LIMITS,
        );
        self.ui_motion_speed = sanitize_f32(
            self.ui_motion_speed,
            DEFAULT_ANIMATION_SPEED,
            ANIMATION_SPEED_LIMITS,
        );
        let (start_width, start_height) =
            clamp_start_size(self.start_width_dip, self.start_height_dip);
        self.start_width_dip = start_width;
        self.start_height_dip = start_height;
        let mut recent = Vec::new();
        for color in self.recent_custom_colors.drain(..) {
            if !recent.contains(&color) && recent.len() < 8 {
                recent.push(color);
            }
        }
        self.recent_custom_colors = recent;

        *self != before
    }

    /// Selects a material while preserving every option's independent values.
    pub fn select_background_effect(&mut self, effect: BackgroundEffect) {
        self.background_effect = effect;
    }

    /// Applies a curated built-in material preset modeled after the author's
    /// tuned configuration while keeping machine/lifecycle preferences intact.
    pub fn apply_material_preset(&mut self, effect: BackgroundEffect) {
        self.background_effect = effect;
        self.tile_scale = 1.15;
        self.tile_gap_dip = 6.0;
        self.group_gap_dip = 42.0;
        self.group_units = 6;
        self.default_tile_size = TileSize::Small;
        self.tile_color_mode = TileColorMode::ThemeGray;
        self.window_shadow = WindowShadowLevel::Soft;
        self.hover_reveal_intensity = 0.5;
        self.follow_system_theme = true;
        self.theme_color = parse_hex_color("#BFBFBF").expect("static color");
        self.start_animation = StartAnimation::Spring;
        self.tile_reveal_mode = TileRevealMode::Simplified;
        self.tile_drag_avoidance = true;
        self.taskbar_start_style = TaskbarStartStyle::BicktopLogo;
        self.taskbar_start_color_mode = TaskbarStartColorMode::AutoMonochrome;

        match effect {
            BackgroundEffect::Liquid => {
                self.liquid_glass_radius_dip = 15.0;
                self.panel_radius_dip = 0.0;
                self.tile_corner_radius_dip = 8.0;
                self.tile_opacity = 0.60;
                self.glass_tint_color = parse_hex_color("#0B0F14").expect("static color");
                self.glass_tint_opacity = 0.11;
                self.refraction_strength = 2.5;
                self.glass_dispersion = 2.0;
                self.glass_blur_sigma = 3.0;
                self.glass_bevel_dip = 100.0;
                self.glass_glare_intensity = 0.05;
                self.glass_filters = GlassFilterStack::from_legacy_params(
                    WindowCornerMask::Squircle,
                    self.liquid_glass_radius_dip,
                    self.glass_bevel_dip,
                    self.refraction_strength,
                    self.glass_dispersion,
                    self.glass_blur_sigma,
                    self.glass_glare_intensity,
                    self.glass_tint_color,
                    self.glass_tint_opacity,
                );
                self.tile_liquid_glass = true;
                self.tile_glass_tension = true;
                self.tile_glass_refraction = 4.0;
                self.tile_glass_dispersion = 1.0;
                self.tile_glass_bevel_dip = 80.0;
                self.tile_glass_blur_sigma = 14.0;
                self.tile_glass_glare_intensity = 0.15;
                self.tile_glass_tint_opacity = 1.0;
            }
            BackgroundEffect::Acrylic => {
                self.start_animation = StartAnimation::Slide;
                self.panel_radius_dip = 0.0;
                self.tile_corner_radius_dip = 0.0;
                self.tile_liquid_glass = false;
                self.tile_opacity = 0.60;
                self.background_transparency = 0.47;
                self.blur_sigma = 0.0;
                self.tint_color = parse_hex_color("#14181E").expect("static color");
                self.tint_opacity = 0.18;
            }
            BackgroundEffect::Custom => {
                self.panel_radius_dip = 0.0;
                self.tile_corner_radius_dip = 0.0;
                self.tile_liquid_glass = false;
                self.background_source = if self.run_mode == RunMode::Desktop {
                    BackgroundSource::Desktop
                } else {
                    BackgroundSource::Solid
                };
                self.background_solid_color = parse_hex_color("#1B1F28").expect("static color");
                self.wallpaper_brightness = -0.15;
                self.tile_opacity = 0.78;
            }
        }
        self.sanitize();
    }

    /// Applies visual/theme/tile/motion settings from a saved preset while
    /// keeping machine-local lifecycle preferences unchanged.
    pub fn apply_preset_settings(&mut self, preset: &Settings) {
        let keep_onboarding = self.onboarding_completed;
        let keep_last_seen = self.last_seen_version.clone();
        let keep_auto_update = self.auto_check_updates;
        let keep_show_changelog = self.show_changelog_after_update;
        let keep_show_tutorial = self.show_tutorial_after_update;
        let keep_startup = self.launch_on_startup;
        let keep_ctx_scope = self.context_menu_scope;
        let keep_ctx_enabled = self.context_menu_enabled;
        let keep_hide_tray = self.hide_tray_icon;
        let keep_run_mode = self.run_mode;
        let keep_win_key = self.start_win_key_enabled;
        let keep_hotkey = self.start_hotkey;
        let keep_custom_hotkey = self.custom_start_hotkey;
        let keep_left_rail = self.left_rail;
        let keep_taskbar_btn = self.taskbar_start_button_enabled;

        *self = preset.clone();

        self.onboarding_completed = keep_onboarding;
        self.last_seen_version = keep_last_seen;
        self.auto_check_updates = keep_auto_update;
        self.show_changelog_after_update = keep_show_changelog;
        self.show_tutorial_after_update = keep_show_tutorial;
        self.launch_on_startup = keep_startup;
        self.context_menu_scope = keep_ctx_scope;
        self.context_menu_enabled = keep_ctx_enabled;
        self.hide_tray_icon = keep_hide_tray;
        self.run_mode = keep_run_mode;
        self.start_win_key_enabled = keep_win_key;
        self.start_hotkey = keep_hotkey;
        self.custom_start_hotkey = keep_custom_hotkey;
        self.left_rail = keep_left_rail;
        self.taskbar_start_button_enabled = keep_taskbar_btn;
        self.sanitize();
    }
    /// Mirrors key legacy flat fields from the active `glass_filters` stack so
    /// older callers and presets stay coherent.
    pub fn sync_legacy_from_glass_filters(&mut self) {
        let compiled = self.glass_filters.compile(1.0);
        self.liquid_glass_radius_dip = compiled.corner_radius_px;
        self.glass_bevel_dip = compiled.bevel_px;
        self.refraction_strength = compiled.refraction;
        self.glass_dispersion = compiled.dispersion;
        self.glass_blur_sigma = compiled.blur_sigma_px;
        self.glass_glare_intensity = compiled.glare_intensity;
        self.glass_tint_opacity = compiled.tint_opacity;
        self.glass_tint_color = RgbColor::new(
            (compiled.tint_rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (compiled.tint_rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (compiled.tint_rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        );
    }

    /// Resets `glass_filters` to match the default baseline stack.
    pub fn reset_glass_filters(&mut self) {
        self.glass_filters = GlassFilterStack::from_legacy_params(
            WindowCornerMask::Squircle,
            DEFAULT_LIQUID_GLASS_RADIUS_DIP,
            DEFAULT_GLASS_BEVEL_DIP,
            DEFAULT_REFRACTION_STRENGTH,
            DEFAULT_GLASS_DISPERSION,
            DEFAULT_GLASS_BLUR_SIGMA,
            DEFAULT_GLASS_GLARE_INTENSITY,
            parse_hex_color(DEFAULT_GLASS_TINT_COLOR).expect("static default color"),
            DEFAULT_GLASS_TINT_OPACITY,
        );
        self.sync_legacy_from_glass_filters();
    }

    /// Effective animation-time multiplier. The operating system or the
    /// explicit reduce-motion preference can disable motion entirely.
    #[must_use]
    pub fn animation_time_scale(&self, system_animations_enabled: bool) -> f32 {
        if !system_animations_enabled || self.reduce_motion {
            0.0
        } else {
            self.animation_speed
                .clamp(ANIMATION_SPEED_LIMITS.0, ANIMATION_SPEED_LIMITS.1)
        }
    }

    fn category_time_scale(&self, system_animations_enabled: bool, category_speed: f32) -> f32 {
        let base = self.animation_time_scale(system_animations_enabled);
        if base <= 0.0 || category_speed <= 0.0 {
            0.0
        } else {
            (base * category_speed).clamp(0.25, 4.0)
        }
    }

    #[must_use]
    pub fn start_motion_time_scale(&self, system_animations_enabled: bool) -> f32 {
        self.category_time_scale(system_animations_enabled, self.start_motion_speed)
    }

    #[must_use]
    pub fn tile_reveal_time_scale(&self, system_animations_enabled: bool) -> f32 {
        self.category_time_scale(system_animations_enabled, self.tile_reveal_speed)
    }

    #[must_use]
    pub fn view_switch_time_scale(&self, system_animations_enabled: bool) -> f32 {
        self.category_time_scale(system_animations_enabled, self.view_switch_speed)
    }

    #[must_use]
    pub fn ui_motion_time_scale(&self, system_animations_enabled: bool) -> f32 {
        self.category_time_scale(system_animations_enabled, self.ui_motion_speed)
    }
}

fn default_animation_speed() -> f32 {
    DEFAULT_ANIMATION_SPEED
}

fn default_icon_scale() -> f32 {
    DEFAULT_ICON_SCALE
}

fn default_glass_dispersion() -> f32 {
    DEFAULT_GLASS_DISPERSION
}

fn default_glass_blur_sigma() -> f32 {
    DEFAULT_GLASS_BLUR_SIGMA
}

fn default_glass_bevel_dip() -> f32 {
    DEFAULT_GLASS_BEVEL_DIP
}

fn default_glass_glare_intensity() -> f32 {
    DEFAULT_GLASS_GLARE_INTENSITY
}

fn default_tile_drag_avoidance() -> bool {
    DEFAULT_TILE_DRAG_AVOIDANCE
}

fn default_tile_glass_tension() -> bool {
    DEFAULT_TILE_GLASS_TENSION
}

fn default_tile_glass_refraction() -> f32 {
    DEFAULT_TILE_GLASS_REFRACTION
}

fn default_tile_glass_dispersion() -> f32 {
    DEFAULT_TILE_GLASS_DISPERSION
}

fn default_tile_glass_bevel_dip() -> f32 {
    DEFAULT_TILE_GLASS_BEVEL_DIP
}

fn default_tile_glass_blur_sigma() -> f32 {
    DEFAULT_TILE_GLASS_BLUR_SIGMA
}

fn default_tile_glass_glare_intensity() -> f32 {
    DEFAULT_TILE_GLASS_GLARE_INTENSITY
}

fn default_tile_glass_tint_opacity() -> f32 {
    DEFAULT_TILE_GLASS_TINT_OPACITY
}

fn default_auto_check_updates() -> bool {
    DEFAULT_AUTO_CHECK_UPDATES
}

fn default_show_changelog_after_update() -> bool {
    DEFAULT_SHOW_CHANGELOG_AFTER_UPDATE
}

fn default_show_tutorial_after_update() -> bool {
    DEFAULT_SHOW_TUTORIAL_AFTER_UPDATE
}

fn default_taskbar_start_custom_color() -> RgbColor {
    parse_hex_color(DEFAULT_TASKBAR_START_CUSTOM_COLOR).expect("static default color")
}

fn sanitize_f32(value: f32, default: f32, limits: (f32, f32)) -> f32 {
    if value.is_finite() {
        value.clamp(limits.0, limits.1)
    } else {
        default
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsFieldError {
    pub field: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadOutcome {
    pub settings: Settings,
    pub recovered: bool,
    pub warning: Option<String>,
    pub field_errors: Vec<SettingsFieldError>,
}

impl LoadOutcome {
    #[must_use]
    pub fn with_warning(mut self, warning: impl Into<String>) -> Self {
        self.recovered = true;
        self.warning = Some(warning.into());
        self
    }

    #[must_use]
    pub fn field_names(&self) -> Vec<&str> {
        self.field_errors
            .iter()
            .map(|issue| issue.field.as_str())
            .collect()
    }
}

/// Atomic JSON settings store. Writes go to a sibling temporary file and are
/// renamed into place so a crash cannot leave a half-written settings file.
#[derive(Clone, Debug)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> io::Result<LoadOutcome> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(LoadOutcome {
                    settings: Settings::default(),
                    recovered: false,
                    warning: None,
                    field_errors: Vec::new(),
                });
            }
            Err(error) => return Err(error),
        };

        let outcome = parse_settings_bytes(&bytes);
        let source_schema = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|value| value.get("schema_version")?.as_u64());
        if source_schema.is_some_and(|version| version < u64::from(CURRENT_SCHEMA_VERSION))
            && !outcome.recovered
        {
            // Old files may contain preferences that were hidden from their
            // UI. Persist the same sanitized migration returned to the app so
            // subsequent launches do not revisit the trap.
            let _ = self.save(&outcome.settings);
        }
        Ok(outcome)
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let mut clean = settings.clone();
        clean.sanitize();
        let parent = self.path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "settings path has no parent")
        })?;
        fs::create_dir_all(parent)?;

        let mut bytes = serde_json::to_vec_pretty(&clean)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        bytes.push(b'\n');

        let file_name = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("settings.json");
        let temporary = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}

/// Parses settings one field at a time. A malformed value is isolated to its
/// field so other valid edits remain visible during hot reload.
#[must_use]
pub fn parse_settings_bytes(bytes: &[u8]) -> LoadOutcome {
    let value = match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(value)) => value,
        Ok(_) => {
            return LoadOutcome {
                settings: Settings::default(),
                recovered: true,
                warning: Some("设置文件顶层必须是 JSON 对象，已使用默认值".to_owned()),
                field_errors: vec![SettingsFieldError {
                    field: "settings.json".to_owned(),
                    message: "顶层不是对象".to_owned(),
                }],
            };
        }
        Err(error) => {
            return LoadOutcome {
                settings: Settings::default(),
                recovered: true,
                warning: Some(format!("设置文件 JSON 损坏，已使用默认值：{error}")),
                field_errors: vec![SettingsFieldError {
                    field: "settings.json".to_owned(),
                    message: error.to_string(),
                }],
            };
        }
    };

    let source_schema = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let mut outcome = LoadOutcome {
        settings: Settings::default(),
        recovered: false,
        warning: None,
        field_errors: Vec::new(),
    };

    macro_rules! field {
        ($name:literal, $target:expr, $ty:ty) => {
            if let Some(value) = value.get($name) {
                match serde_json::from_value::<$ty>(value.clone()) {
                    Ok(parsed) => $target = parsed,
                    Err(error) => outcome.field_errors.push(SettingsFieldError {
                        field: $name.to_owned(),
                        message: error.to_string(),
                    }),
                }
            }
        };
    }

    field!("animation_speed", outcome.settings.animation_speed, f32);
    field!("reduce_motion", outcome.settings.reduce_motion, bool);
    field!(
        "tile_corner_radius_dip",
        outcome.settings.tile_corner_radius_dip,
        f32
    );
    field!("group_units", outcome.settings.group_units, u16);
    field!("tile_scale", outcome.settings.tile_scale, f32);
    field!("tile_gap_dip", outcome.settings.tile_gap_dip, f32);
    field!("group_gap_dip", outcome.settings.group_gap_dip, f32);
    field!("tile_opacity", outcome.settings.tile_opacity, f32);
    field!("show_tile_labels", outcome.settings.show_tile_labels, bool);
    field!(
        "window_shadow",
        outcome.settings.window_shadow,
        WindowShadowLevel
    );
    field!(
        "hover_reveal_intensity",
        outcome.settings.hover_reveal_intensity,
        f32
    );
    field!(
        "hot_corner_enabled",
        outcome.settings.hot_corner_enabled,
        bool
    );
    field!(
        "default_tile_size",
        outcome.settings.default_tile_size,
        TileSize
    );
    field!(
        "tile_color_mode",
        outcome.settings.tile_color_mode,
        TileColorMode
    );
    field!(
        "transparency_enabled",
        outcome.settings.transparency_enabled,
        bool
    );
    field!("blur_sigma", outcome.settings.blur_sigma, f32);
    field!("theme_color", outcome.settings.theme_color, RgbColor);
    field!(
        "follow_system_theme",
        outcome.settings.follow_system_theme,
        bool
    );
    field!("tint_color", outcome.settings.tint_color, RgbColor);
    field!("tint_opacity", outcome.settings.tint_opacity, f32);
    field!(
        "recent_custom_colors",
        outcome.settings.recent_custom_colors,
        Vec<RgbColor>
    );
    field!(
        "wallpaper_brightness",
        outcome.settings.wallpaper_brightness,
        f32
    );
    field!(
        "wallpaper_saturation",
        outcome.settings.wallpaper_saturation,
        f32
    );
    field!("noise", outcome.settings.noise, f32);
    field!("auto_contrast", outcome.settings.auto_contrast, bool);
    field!(
        "background_source",
        outcome.settings.background_source,
        BackgroundSource
    );
    field!(
        "background_effect",
        outcome.settings.background_effect,
        BackgroundEffect
    );
    field!(
        "background_image_path",
        outcome.settings.background_image_path,
        String
    );
    field!(
        "background_fit",
        outcome.settings.background_fit,
        BackgroundFit
    );
    field!(
        "background_solid_color",
        outcome.settings.background_solid_color,
        RgbColor
    );
    field!(
        "liquid_glass_radius_dip",
        outcome.settings.liquid_glass_radius_dip,
        f32
    );
    field!("panel_radius_dip", outcome.settings.panel_radius_dip, f32);
    field!(
        "background_transparency",
        outcome.settings.background_transparency,
        f32
    );
    field!(
        "glass_tint_color",
        outcome.settings.glass_tint_color,
        RgbColor
    );
    field!(
        "glass_tint_opacity",
        outcome.settings.glass_tint_opacity,
        f32
    );
    field!(
        "refraction_strength",
        outcome.settings.refraction_strength,
        f32
    );
    field!("glass_dispersion", outcome.settings.glass_dispersion, f32);
    field!("glass_blur_sigma", outcome.settings.glass_blur_sigma, f32);
    field!("glass_bevel_dip", outcome.settings.glass_bevel_dip, f32);
    field!(
        "glass_glare_intensity",
        outcome.settings.glass_glare_intensity,
        f32
    );
    if value.get("glass_filters").is_some() {
        field!(
            "glass_filters",
            outcome.settings.glass_filters,
            GlassFilterStack
        );
    } else {
        // Legacy settings file without `glass_filters`: seed from flat fields.
        outcome.settings.glass_filters = GlassFilterStack::default();
    }
    field!(
        "tile_liquid_glass",
        outcome.settings.tile_liquid_glass,
        bool
    );
    field!(
        "tile_glass_tension",
        outcome.settings.tile_glass_tension,
        bool
    );
    field!(
        "tile_drag_avoidance",
        outcome.settings.tile_drag_avoidance,
        bool
    );
    field!(
        "tile_glass_refraction",
        outcome.settings.tile_glass_refraction,
        f32
    );
    field!(
        "tile_glass_dispersion",
        outcome.settings.tile_glass_dispersion,
        f32
    );
    field!(
        "tile_glass_bevel_dip",
        outcome.settings.tile_glass_bevel_dip,
        f32
    );
    field!(
        "tile_glass_blur_sigma",
        outcome.settings.tile_glass_blur_sigma,
        f32
    );
    field!(
        "tile_glass_glare_intensity",
        outcome.settings.tile_glass_glare_intensity,
        f32
    );
    field!(
        "tile_glass_tint_opacity",
        outcome.settings.tile_glass_tint_opacity,
        f32
    );
    field!(
        "sync_pinned_start_on_launch",
        outcome.settings.sync_pinned_start_on_launch,
        bool
    );
    field!(
        "list_sort_mode",
        outcome.settings.list_sort_mode,
        ListSortMode
    );
    field!(
        "list_sort_descending",
        outcome.settings.list_sort_descending,
        bool
    );
    field!("run_mode", outcome.settings.run_mode, RunMode);
    field!(
        "launch_on_startup",
        outcome.settings.launch_on_startup,
        bool
    );
    field!(
        "context_menu_enabled",
        outcome.settings.context_menu_enabled,
        bool
    );
    if value.get("context_menu_scope").is_some() {
        field!(
            "context_menu_scope",
            outcome.settings.context_menu_scope,
            ContextMenuScope
        );
        outcome.settings.context_menu_enabled = outcome.settings.context_menu_scope.is_enabled();
    } else if value.get("context_menu_enabled").is_some() {
        outcome.settings.context_menu_scope = if outcome.settings.context_menu_enabled {
            ContextMenuScope::AllFiles
        } else {
            ContextMenuScope::Off
        };
    }
    field!("hide_tray_icon", outcome.settings.hide_tray_icon, bool);
    field!("icon_scale", outcome.settings.icon_scale, f32);
    if value.get("onboarding_completed").is_some() {
        field!(
            "onboarding_completed",
            outcome.settings.onboarding_completed,
            bool
        );
    } else {
        // Existing settings.json predates onboarding; do not interrupt upgrading users.
        outcome.settings.onboarding_completed = true;
    }
    field!(
        "auto_check_updates",
        outcome.settings.auto_check_updates,
        bool
    );
    field!(
        "show_changelog_after_update",
        outcome.settings.show_changelog_after_update,
        bool
    );
    field!(
        "show_tutorial_after_update",
        outcome.settings.show_tutorial_after_update,
        bool
    );
    field!(
        "last_seen_version",
        outcome.settings.last_seen_version,
        String
    );
    field!(
        "taskbar_start_button_enabled",
        outcome.settings.taskbar_start_button_enabled,
        bool
    );
    field!(
        "taskbar_start_style",
        outcome.settings.taskbar_start_style,
        TaskbarStartStyle
    );
    field!(
        "taskbar_start_color_mode",
        outcome.settings.taskbar_start_color_mode,
        TaskbarStartColorMode
    );
    field!(
        "taskbar_start_custom_color",
        outcome.settings.taskbar_start_custom_color,
        RgbColor
    );
    field!(
        "taskbar_appearance",
        outcome.settings.taskbar_appearance,
        TaskbarAppearance
    );
    field!(
        "start_win_key_enabled",
        outcome.settings.start_win_key_enabled,
        bool
    );
    field!("start_hotkey", outcome.settings.start_hotkey, StartHotkey);
    field!(
        "custom_start_hotkey",
        outcome.settings.custom_start_hotkey,
        CustomHotkey
    );
    field!(
        "start_motion_speed",
        outcome.settings.start_motion_speed,
        f32
    );
    field!("tile_reveal_speed", outcome.settings.tile_reveal_speed, f32);
    field!("view_switch_speed", outcome.settings.view_switch_speed, f32);
    field!("ui_motion_speed", outcome.settings.ui_motion_speed, f32);
    field!("left_rail", outcome.settings.left_rail, LeftRailConfig);
    field!("start_fullscreen", outcome.settings.start_fullscreen, bool);
    field!("start_width_dip", outcome.settings.start_width_dip, f32);
    field!("start_height_dip", outcome.settings.start_height_dip, f32);
    field!("start_anchor", outcome.settings.start_anchor, StartAnchor);
    field!(
        "start_animation",
        outcome.settings.start_animation,
        StartAnimation
    );
    field!(
        "tile_reveal_mode",
        outcome.settings.tile_reveal_mode,
        TileRevealMode
    );
    field!(
        "animation_refresh_mode",
        outcome.settings.animation_refresh_mode,
        AnimationRefreshMode
    );

    // V3 exposed neither motion preference in settings, so a persisted
    // reduce_motion=true was an invisible trap that disabled every timeline.
    // Migrate that stale value once; V4 exposes the switch and honors it.
    if source_schema < 4 {
        outcome.settings.reduce_motion = DEFAULT_REDUCE_MOTION;
    }

    let configured = outcome.settings.clone();
    outcome.settings.sanitize();
    for name in changed_setting_fields(&configured, &outcome.settings) {
        if !outcome.field_errors.iter().any(|issue| issue.field == name) {
            outcome.field_errors.push(SettingsFieldError {
                field: name.to_owned(),
                message: "值超出范围，已修复".to_owned(),
            });
        }
    }
    outcome.recovered = !outcome.field_errors.is_empty();
    if !outcome.field_errors.is_empty() {
        let fields = outcome
            .field_errors
            .iter()
            .map(|issue| issue.field.as_str())
            .collect::<Vec<_>>()
            .join("、");
        outcome.warning = Some(format!("设置字段无效，已恢复有效值：{fields}"));
    }
    outcome
}

fn changed_setting_fields(before: &Settings, after: &Settings) -> Vec<&'static str> {
    let mut fields = Vec::new();
    macro_rules! changed {
        ($name:literal, $field:ident) => {
            if before.$field != after.$field {
                fields.push($name);
            }
        };
    }
    changed!("schema_version", schema_version);
    changed!("animation_speed", animation_speed);
    changed!("reduce_motion", reduce_motion);
    changed!("tile_corner_radius_dip", tile_corner_radius_dip);
    changed!("group_units", group_units);
    changed!("tile_scale", tile_scale);
    changed!("tile_gap_dip", tile_gap_dip);
    changed!("group_gap_dip", group_gap_dip);
    changed!("tile_opacity", tile_opacity);
    changed!("show_tile_labels", show_tile_labels);
    changed!("window_shadow", window_shadow);
    changed!("hover_reveal_intensity", hover_reveal_intensity);
    changed!("hot_corner_enabled", hot_corner_enabled);
    changed!("default_tile_size", default_tile_size);
    changed!("tile_color_mode", tile_color_mode);
    changed!("transparency_enabled", transparency_enabled);
    changed!("blur_sigma", blur_sigma);
    changed!("theme_color", theme_color);
    changed!("follow_system_theme", follow_system_theme);
    changed!("tint_color", tint_color);
    changed!("tint_opacity", tint_opacity);
    changed!("recent_custom_colors", recent_custom_colors);
    changed!("wallpaper_brightness", wallpaper_brightness);
    changed!("wallpaper_saturation", wallpaper_saturation);
    changed!("noise", noise);
    changed!("auto_contrast", auto_contrast);
    changed!("background_source", background_source);
    changed!("background_effect", background_effect);
    changed!("background_image_path", background_image_path);
    changed!("background_fit", background_fit);
    changed!("background_solid_color", background_solid_color);
    changed!("liquid_glass_radius_dip", liquid_glass_radius_dip);
    changed!("panel_radius_dip", panel_radius_dip);
    changed!("background_transparency", background_transparency);
    changed!("glass_tint_color", glass_tint_color);
    changed!("glass_tint_opacity", glass_tint_opacity);
    changed!("refraction_strength", refraction_strength);
    changed!("sync_pinned_start_on_launch", sync_pinned_start_on_launch);
    changed!("list_sort_mode", list_sort_mode);
    changed!("list_sort_descending", list_sort_descending);
    changed!("run_mode", run_mode);
    changed!("launch_on_startup", launch_on_startup);
    changed!("context_menu_enabled", context_menu_enabled);
    changed!("hide_tray_icon", hide_tray_icon);
    changed!("icon_scale", icon_scale);
    changed!("onboarding_completed", onboarding_completed);
    changed!("taskbar_start_button_enabled", taskbar_start_button_enabled);
    changed!("taskbar_start_style", taskbar_start_style);
    changed!("taskbar_start_color_mode", taskbar_start_color_mode);
    changed!("taskbar_start_custom_color", taskbar_start_custom_color);
    changed!("taskbar_appearance", taskbar_appearance);
    changed!("start_win_key_enabled", start_win_key_enabled);
    changed!("start_hotkey", start_hotkey);
    changed!("start_fullscreen", start_fullscreen);
    changed!("start_width_dip", start_width_dip);
    changed!("start_height_dip", start_height_dip);
    changed!("start_anchor", start_anchor);
    changed!("start_animation", start_animation);
    changed!("tile_reveal_mode", tile_reveal_mode);
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_defaults_use_only_two_modes_and_new_background_parameters() {
        let settings = Settings::default();
        assert_eq!(settings.schema_version, 4);
        assert_eq!(settings.run_mode, RunMode::Start);
        assert_eq!(settings.background_effect, BackgroundEffect::Acrylic);
        assert!(!settings.start_fullscreen);
        assert!(settings.start_win_key_enabled);
        assert_eq!(settings.background_source, BackgroundSource::Desktop);
        assert_eq!(settings.background_solid_color.hex(), "#14181F");
        assert_eq!(settings.panel_radius_dip, 12.0);
        assert_eq!(settings.background_transparency, 0.40);
        assert_eq!(settings.glass_tint_opacity, 0.18);
        assert_eq!(settings.refraction_strength, 1.0);
        assert_eq!(RunMode::ALL.len(), 2);
        assert_eq!(BackgroundEffect::ALL.len(), 3);
    }

    #[test]
    fn animation_refresh_mode_defaults_to_auto_and_round_trips() {
        let missing = parse_settings_bytes(br#"{"schema_version":4}"#);
        assert_eq!(
            missing.settings.animation_refresh_mode,
            AnimationRefreshMode::Auto
        );
        for mode in AnimationRefreshMode::ALL {
            let s = Settings {
                animation_refresh_mode: mode,
                ..Settings::default()
            };
            let bytes = serde_json::to_vec(&s).expect("serialize settings");
            let parsed = parse_settings_bytes(&bytes);
            assert_eq!(parsed.settings.animation_refresh_mode, mode);
            assert!(parsed.field_errors.is_empty());
        }
    }

    #[test]
    fn old_settings_fields_are_ignored_and_terminal_mode_maps_to_desktop() {
        let mut legacy = serde_json::Map::new();
        legacy.insert("schema_version".to_owned(), serde_json::json!(1));
        legacy.insert("run_mode".to_owned(), serde_json::json!("desktop-terminal"));
        legacy.insert(["split", "_ratio"].concat(), serde_json::json!(0.57));
        legacy.insert("cell_bg_opacity".to_owned(), serde_json::json!(0.8));
        legacy.insert("tint_scope".to_owned(), serde_json::json!("left"));
        let bytes = serde_json::to_vec(&serde_json::Value::Object(legacy)).expect("legacy JSON");
        let outcome = parse_settings_bytes(&bytes);
        assert_eq!(outcome.settings.run_mode, RunMode::Desktop);
        assert!(outcome.field_errors.is_empty());
        assert!(!outcome.recovered);
    }

    #[test]
    fn hidden_v3_reduce_motion_is_migrated_but_v4_preference_is_honored() {
        let v3 = parse_settings_bytes(
            br#"{
            "schema_version": 3,
            "reduce_motion": true,
            "animation_speed": 1.0
        }"#,
        );
        assert!(!v3.settings.reduce_motion);
        assert_eq!(v3.settings.animation_time_scale(true), 1.0);

        let v4 = parse_settings_bytes(
            br#"{
            "schema_version": 4,
            "reduce_motion": true,
            "animation_speed": 1.0
        }"#,
        );
        assert!(v4.settings.reduce_motion);
        assert_eq!(v4.settings.animation_time_scale(true), 0.0);
        assert_eq!(v4.settings.animation_time_scale(false), 0.0);
    }

    #[test]
    fn loading_v3_persists_the_reduce_motion_migration() {
        let root = std::env::temp_dir().join(format!(
            "bicktop-motion-migration-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let store = SettingsStore::new(root.join("settings.json"));
        fs::create_dir_all(&root).expect("create migration directory");
        fs::write(
            store.path(),
            br#"{"schema_version":3,"reduce_motion":true,"animation_speed":1.0}"#,
        )
        .expect("write v3 settings");

        let loaded = store.load().expect("load v3 settings");
        assert!(!loaded.settings.reduce_motion);
        let persisted: Value = serde_json::from_slice(&fs::read(store.path()).unwrap()).unwrap();
        assert_eq!(persisted["schema_version"], 4);
        assert_eq!(persisted["reduce_motion"], false);
    }

    #[test]
    fn v3_background_ranges_are_sanitized() {
        let outcome = parse_settings_bytes(
            br#"{
            "panel_radius_dip": 99.0,
            "background_transparency": -4.0,
            "glass_tint_opacity": 9.0,
            "refraction_strength": 8.0
        }"#,
        );
        assert_eq!(outcome.settings.panel_radius_dip, 32.0);
        assert_eq!(outcome.settings.background_transparency, 0.0);
        assert_eq!(outcome.settings.glass_tint_opacity, 1.0);
        assert_eq!(
            outcome.settings.refraction_strength,
            REFRACTION_STRENGTH_LIMITS.1
        );
        assert!(outcome.recovered);
    }

    #[test]
    fn v3_1_new_fields_default_sanitize_and_ignore_enable_wide_tile() {
        let outcome = parse_settings_bytes(
            br#"{
            "enable_wide_tile": true,
            "group_units": 99,
            "tile_gap_dip": -5.0,
            "group_gap_dip": 200.0,
            "tile_opacity": 0.01,
            "hover_reveal_intensity": 5.0,
            "show_tile_labels": false,
            "window_shadow": "deep",
            "hot_corner_enabled": true,
            "default_tile_size": "3x2"
        }"#,
        );
        assert_eq!(outcome.settings.group_units, 12);
        assert_eq!(outcome.settings.tile_gap_dip, 0.0);
        assert_eq!(outcome.settings.group_gap_dip, 64.0);
        assert_eq!(outcome.settings.tile_opacity, 0.20);
        assert_eq!(outcome.settings.hover_reveal_intensity, 1.0);
        assert!(!outcome.settings.show_tile_labels);
        assert_eq!(outcome.settings.window_shadow, WindowShadowLevel::Deep);
        assert!(!outcome.settings.hot_corner_enabled);
        assert_eq!(
            outcome.settings.default_tile_size,
            TileSize::Custom { cols: 3, rows: 2 }
        );
    }

    #[test]
    fn window_shadow_levels_expose_expected_blur_radii() {
        assert_eq!(WindowShadowLevel::None.blur_radius_dip(), 0.0);
        assert_eq!(WindowShadowLevel::Soft.blur_radius_dip(), 14.0);
        assert_eq!(WindowShadowLevel::Standard.blur_radius_dip(), 24.0);
        assert_eq!(WindowShadowLevel::Deep.blur_radius_dip(), 36.0);
    }

    #[test]
    fn settings_store_round_trips_v3_values() {
        let root = std::env::temp_dir().join(format!(
            "bicktop-v3-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let store = SettingsStore::new(root.join("settings.json"));
        let settings = Settings {
            run_mode: RunMode::Start,
            background_effect: BackgroundEffect::Liquid,
            start_hotkey: StartHotkey::CtrlShiftSpace,
            ..Settings::default()
        };
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap().settings, settings);
    }

    #[test]
    fn tile_reveal_mode_round_trips_through_parse_and_store() {
        let parsed = parse_settings_bytes(br#"{"tile_reveal_mode":"simplified"}"#);
        assert_eq!(parsed.settings.tile_reveal_mode, TileRevealMode::Simplified);
        assert!(parsed.field_errors.is_empty());
        assert!(!parsed.recovered);

        let root = std::env::temp_dir().join(format!(
            "bicktop-reveal-mode-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let store = SettingsStore::new(root.join("settings.json"));
        let settings = Settings {
            tile_reveal_mode: TileRevealMode::Simplified,
            ..Settings::default()
        };
        store.save(&settings).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.settings.tile_reveal_mode, TileRevealMode::Simplified);
        assert!(loaded.field_errors.is_empty());
        assert!(!loaded.recovered);

        let invalid = parse_settings_bytes(br#"{"tile_reveal_mode":"invalid"}"#);
        assert_eq!(invalid.settings.tile_reveal_mode, TileRevealMode::Staggered);
        assert!(
            invalid
                .field_errors
                .iter()
                .any(|error| error.field == "tile_reveal_mode")
        );
    }

    #[test]
    fn update_preferences_round_trip_and_default_safely() {
        let minimal = parse_settings_bytes(br#"{}"#);
        assert!(minimal.settings.auto_check_updates);
        assert!(minimal.settings.show_changelog_after_update);
        assert!(minimal.settings.show_tutorial_after_update);
        assert!(minimal.settings.last_seen_version.is_empty());

        let root = std::env::temp_dir().join(format!(
            "bicktop-update-prefs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let store = SettingsStore::new(root.join("settings.json"));
        let settings = Settings {
            auto_check_updates: false,
            show_changelog_after_update: false,
            show_tutorial_after_update: false,
            last_seen_version: "3.2.0".to_owned(),
            ..Settings::default()
        };
        store.save(&settings).unwrap();
        let loaded = store.load().unwrap();
        assert!(!loaded.settings.auto_check_updates);
        assert!(!loaded.settings.show_changelog_after_update);
        assert!(!loaded.settings.show_tutorial_after_update);
        assert_eq!(loaded.settings.last_seen_version, "3.2.0");
        assert!(loaded.field_errors.is_empty());
    }

    #[test]
    fn curated_material_presets_and_user_preset_store_round_trip() {
        let mut liquid = Settings::default();
        liquid.apply_material_preset(BackgroundEffect::Liquid);
        assert_eq!(liquid.background_effect, BackgroundEffect::Liquid);
        assert_eq!(liquid.start_animation, StartAnimation::Spring);
        assert_eq!(liquid.panel_radius_dip, 0.0);
        assert_eq!(liquid.tile_corner_radius_dip, 8.0);
        assert!(liquid.tile_liquid_glass);
        assert_eq!(liquid.glass_bevel_dip, 100.0);
        assert_eq!(liquid.tile_glass_refraction, 4.0);

        let mut acrylic = Settings::default();
        acrylic.apply_material_preset(BackgroundEffect::Acrylic);
        assert_eq!(acrylic.background_effect, BackgroundEffect::Acrylic);
        assert_eq!(acrylic.start_animation, StartAnimation::Slide);
        assert_eq!(acrylic.panel_radius_dip, 0.0);
        assert_eq!(acrylic.tile_corner_radius_dip, 0.0);
        assert!(!acrylic.tile_liquid_glass);
        assert_eq!(acrylic.blur_sigma, 0.0);

        let mut custom = Settings::default();
        custom.apply_material_preset(BackgroundEffect::Custom);
        assert_eq!(custom.background_effect, BackgroundEffect::Custom);
        assert_eq!(custom.panel_radius_dip, 0.0);
        assert_eq!(custom.tile_corner_radius_dip, 0.0);
        assert!(!custom.tile_liquid_glass);

        let root = std::env::temp_dir().join(format!(
            "bicktop-presets-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let store = ConfigPresetStore::new(root.join("presets.json"));
        let saved = store.add_or_replace("我的玻璃", &liquid).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "我的玻璃");
        assert_eq!(store.load().len(), 1);

        let mut target = Settings {
            onboarding_completed: true,
            last_seen_version: "3.2.0".to_owned(),
            launch_on_startup: true,
            run_mode: RunMode::Desktop,
            ..Settings::default()
        };
        target.apply_preset_settings(&saved[0].settings);
        assert!(target.onboarding_completed);
        assert_eq!(target.last_seen_version, "3.2.0");
        assert!(target.launch_on_startup);
        assert_eq!(target.run_mode, RunMode::Desktop);
        assert_eq!(target.background_effect, BackgroundEffect::Liquid);
        assert_eq!(target.tile_glass_refraction, 4.0);

        let after_del = store.delete(&saved[0].id).unwrap();
        assert!(after_del.is_empty());
    }

    #[test]
    fn v4_defaults_and_custom_hotkey_subspeeds_left_rail_round_trip() {
        let defaults = Settings::default();
        assert!(defaults.taskbar_start_button_enabled);
        assert_eq!(defaults.taskbar_start_style, TaskbarStartStyle::BicktopLogo);
        assert!(!defaults.custom_start_hotkey.is_enabled());
        assert_eq!(defaults.start_motion_speed, 1.0);
        assert_eq!(defaults.tile_reveal_speed, 1.0);
        assert_eq!(defaults.view_switch_speed, 1.0);
        assert_eq!(defaults.ui_motion_speed, 1.0);
        assert!(defaults.left_rail.show_account);
        assert!(defaults.left_rail.show_settings);
        assert!(defaults.left_rail.show_downloads);
        assert!(defaults.left_rail.show_start_app_list);

        let hk = CustomHotkey {
            ctrl: true,
            alt: true,
            shift: false,
            win: false,
            vk: 0x4B, // 'K'
        };
        assert_eq!(hk.label(), "Ctrl+Alt+K");
        let custom = Settings {
            custom_start_hotkey: hk,
            start_motion_speed: 1.5,
            tile_reveal_speed: 0.75,
            view_switch_speed: 2.0,
            ui_motion_speed: 1.25,
            left_rail: LeftRailConfig {
                show_explorer: true,
                show_documents: true,
                ..LeftRailConfig::default()
            },
            ..Settings::default()
        };
        let bytes = serde_json::to_vec(&custom).unwrap();
        let parsed = parse_settings_bytes(&bytes);
        assert_eq!(parsed.settings.custom_start_hotkey, hk);
        assert_eq!(parsed.settings.start_motion_speed, 1.5);
        assert_eq!(parsed.settings.tile_reveal_speed, 0.75);
        assert_eq!(parsed.settings.view_switch_speed, 2.0);
        assert_eq!(parsed.settings.ui_motion_speed, 1.25);
        assert!(parsed.settings.left_rail.show_explorer);
        assert!(parsed.settings.left_rail.show_documents);
    }
}

/// Named configuration preset saved by the user.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfigPreset {
    pub id: String,
    pub name: String,
    pub settings: Settings,
}

/// Atomic JSON persistence store for user-saved configuration presets.
#[derive(Clone, Debug)]
pub struct ConfigPresetStore {
    path: PathBuf,
}

impl ConfigPresetStore {
    pub const MAX_PRESETS: usize = 16;

    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn load(&self) -> Vec<ConfigPreset> {
        let Ok(bytes) = fs::read(&self.path) else {
            return Vec::new();
        };
        serde_json::from_slice::<Vec<ConfigPreset>>(&bytes).unwrap_or_default()
    }

    pub fn save_all(&self, presets: &[ConfigPreset]) -> io::Result<()> {
        let parent = self.path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "presets path has no parent")
        })?;
        fs::create_dir_all(parent)?;
        let mut bytes = serde_json::to_vec_pretty(presets)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        bytes.push(b'\n');
        let file_name = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("presets.json");
        let temporary = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
        fs::write(&temporary, bytes)?;
        fs::rename(&temporary, &self.path)?;
        Ok(())
    }

    pub fn add_or_replace(&self, name: &str, settings: &Settings) -> io::Result<Vec<ConfigPreset>> {
        let mut presets = self.load();
        let mut clean_settings = settings.clone();
        clean_settings.sanitize();
        let trimmed = name.trim();
        let final_name = if trimmed.is_empty() {
            format!("预设 {}", presets.len() + 1)
        } else {
            trimmed.chars().take(24).collect()
        };
        if let Some(existing) = presets.iter_mut().find(|p| p.name == final_name) {
            existing.settings = clean_settings;
        } else {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            presets.push(ConfigPreset {
                id: format!("preset-{stamp}"),
                name: final_name,
                settings: clean_settings,
            });
            if presets.len() > Self::MAX_PRESETS {
                presets.remove(0);
            }
        }
        self.save_all(&presets)?;
        Ok(presets)
    }

    pub fn delete(&self, id: &str) -> io::Result<Vec<ConfigPreset>> {
        let mut presets = self.load();
        presets.retain(|p| p.id != id);
        self.save_all(&presets)?;
        Ok(presets)
    }
}
