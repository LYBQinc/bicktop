use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bicktop_core::{
    ANIMATION_SPEED_LIMITS, BACKGROUND_TRANSPARENCY_LIMITS, BLUR_SIGMA_LIMITS, BackgroundEffect,
    BackgroundSource, GLASS_TINT_OPACITY_LIMITS, GROUP_GAP_LIMITS, GROUP_UNITS_MAX,
    GROUP_UNITS_MIN, HOVER_REVEAL_INTENSITY_LIMITS, LIST_SORT_MODES, PANEL_RADIUS_LIMITS,
    REFRACTION_STRENGTH_LIMITS, RgbColor, SETTINGS_BACKGROUND_COLOR_PRESETS,
    SETTINGS_THEME_COLOR_PRESETS, SETTINGS_TINT_COLOR_PRESETS, Settings, TILE_CORNER_RADIUS_LIMITS,
    TILE_GAP_LIMITS, TILE_OPACITY_LIMITS, TILE_SCALE_LIMITS,
};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FileOpenDialog, FileSaveDialog,
    IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_CLOSE};
use windows::core::{PCWSTR, w};

use super::super::layout::SettingsControlId;
use super::super::search::{
    apply_slider_numeric_text, reset_slider_to_default, search_settings, slider_edit_seed,
};
use super::{SettingsWindowState, window};

impl SettingsWindowState {
    pub(super) fn set_slider_value(&mut self, id: SettingsControlId, x_px: i32) {
        let Some(layout) = self.layout() else { return };
        let Some(rect) = layout.control(id) else {
            return;
        };
        let x_dip = x_px as f32 / layout.scale.max(0.5);
        let track_left = rect.x + 10.0;
        let track_width = (rect.width - 20.0).max(1.0);
        let fraction = ((x_dip - track_left) / track_width).clamp(0.0, 1.0);
        match id {
            SettingsControlId::StartWidthSlider => {
                let (w, _) = bicktop_core::clamp_start_size(
                    window::lerp_limits(640.0, 2560.0, fraction).round(),
                    self.settings.start_height_dip,
                );
                self.settings.start_width_dip = w;
            }
            SettingsControlId::StartHeightSlider => {
                let (_, h) = bicktop_core::clamp_start_size(
                    self.settings.start_width_dip,
                    window::lerp_limits(480.0, 1440.0, fraction).round(),
                );
                self.settings.start_height_dip = h;
            }
            SettingsControlId::AnimationSpeedSlider => {
                self.settings.animation_speed = window::lerp_limits(
                    ANIMATION_SPEED_LIMITS.0,
                    ANIMATION_SPEED_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::StartMotionSpeedSlider => {
                self.settings.start_motion_speed = window::lerp_limits(
                    ANIMATION_SPEED_LIMITS.0,
                    ANIMATION_SPEED_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::TileRevealSpeedSlider => {
                self.settings.tile_reveal_speed = window::lerp_limits(
                    ANIMATION_SPEED_LIMITS.0,
                    ANIMATION_SPEED_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::ViewSwitchSpeedSlider => {
                self.settings.view_switch_speed = window::lerp_limits(
                    ANIMATION_SPEED_LIMITS.0,
                    ANIMATION_SPEED_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::UiMotionSpeedSlider => {
                self.settings.ui_motion_speed = window::lerp_limits(
                    ANIMATION_SPEED_LIMITS.0,
                    ANIMATION_SPEED_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::HoverRevealSlider => {
                self.settings.hover_reveal_intensity = window::lerp_limits(
                    HOVER_REVEAL_INTENSITY_LIMITS.0,
                    HOVER_REVEAL_INTENSITY_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::CornerSlider => {
                self.settings.tile_corner_radius_dip = window::lerp_limits(
                    TILE_CORNER_RADIUS_LIMITS.0,
                    TILE_CORNER_RADIUS_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::BlurSlider => {
                self.settings.blur_sigma =
                    window::lerp_limits(BLUR_SIGMA_LIMITS.0, BLUR_SIGMA_LIMITS.1, fraction);
            }
            SettingsControlId::BrightnessSlider => {
                self.settings.wallpaper_brightness = -window::lerp_limits(0.0, 1.0, fraction);
            }
            SettingsControlId::PanelRadiusSlider => {
                self.settings.panel_radius_dip =
                    window::lerp_limits(PANEL_RADIUS_LIMITS.0, PANEL_RADIUS_LIMITS.1, fraction);
            }
            SettingsControlId::TransparencySlider => {
                self.settings.background_transparency = window::lerp_limits(
                    BACKGROUND_TRANSPARENCY_LIMITS.0,
                    BACKGROUND_TRANSPARENCY_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::TintOpacitySlider => {
                self.settings.glass_tint_opacity = window::lerp_limits(
                    GLASS_TINT_OPACITY_LIMITS.0,
                    GLASS_TINT_OPACITY_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::RefractionSlider => {
                self.settings.refraction_strength = window::lerp_limits(
                    REFRACTION_STRENGTH_LIMITS.0,
                    REFRACTION_STRENGTH_LIMITS.1,
                    fraction,
                );
            }
            SettingsControlId::LiquidRadiusSlider => {
                let (lo, hi) = bicktop_core::LIQUID_GLASS_RADIUS_LIMITS;
                self.settings.liquid_glass_radius_dip =
                    window::lerp_limits(lo, hi, fraction).round();
            }
            SettingsControlId::GlassDispersionSlider => {
                let (lo, hi) = bicktop_core::GLASS_DISPERSION_LIMITS;
                self.settings.glass_dispersion = window::lerp_limits(lo, hi, fraction);
            }
            SettingsControlId::GlassBevelSlider => {
                let (lo, hi) = bicktop_core::GLASS_BEVEL_DIP_LIMITS;
                self.settings.glass_bevel_dip = window::lerp_limits(lo, hi, fraction).round();
            }
            SettingsControlId::GlassBlurSlider => {
                let (lo, hi) = bicktop_core::GLASS_BLUR_SIGMA_LIMITS;
                self.settings.glass_blur_sigma = window::lerp_limits(lo, hi, fraction).round();
            }
            SettingsControlId::GlassGlareSlider => {
                let (lo, hi) = bicktop_core::GLASS_GLARE_INTENSITY_LIMITS;
                self.settings.glass_glare_intensity = window::lerp_limits(lo, hi, fraction);
            }
            SettingsControlId::TileGlassRefractionSlider => {
                let (lo, hi) = bicktop_core::TILE_GLASS_REFRACTION_LIMITS;
                self.settings.tile_glass_refraction = window::lerp_limits(lo, hi, fraction);
            }
            SettingsControlId::TileGlassDispersionSlider => {
                let (lo, hi) = bicktop_core::TILE_GLASS_DISPERSION_LIMITS;
                self.settings.tile_glass_dispersion = window::lerp_limits(lo, hi, fraction);
            }
            SettingsControlId::TileGlassBevelSlider => {
                let (lo, hi) = bicktop_core::TILE_GLASS_BEVEL_DIP_LIMITS;
                self.settings.tile_glass_bevel_dip = window::lerp_limits(lo, hi, fraction).round();
            }
            SettingsControlId::TileGlassBlurSlider => {
                let (lo, hi) = bicktop_core::TILE_GLASS_BLUR_SIGMA_LIMITS;
                self.settings.tile_glass_blur_sigma = window::lerp_limits(lo, hi, fraction).round();
            }
            SettingsControlId::TileGlassGlareSlider => {
                let (lo, hi) = bicktop_core::TILE_GLASS_GLARE_INTENSITY_LIMITS;
                self.settings.tile_glass_glare_intensity = window::lerp_limits(lo, hi, fraction);
            }
            SettingsControlId::TileGlassTintOpacitySlider => {
                let (lo, hi) = bicktop_core::TILE_GLASS_TINT_OPACITY_LIMITS;
                self.settings.tile_glass_tint_opacity = window::lerp_limits(lo, hi, fraction);
            }
            SettingsControlId::TileScaleSlider => {
                self.settings.tile_scale =
                    window::lerp_limits(TILE_SCALE_LIMITS.0, TILE_SCALE_LIMITS.1, fraction);
            }
            SettingsControlId::IconScaleSlider => {
                let (lo, hi) = bicktop_core::ICON_SCALE_LIMITS;
                self.settings.icon_scale = window::lerp_limits(lo, hi, fraction);
            }
            SettingsControlId::TileGapSlider => {
                self.settings.tile_gap_dip =
                    window::lerp_limits(TILE_GAP_LIMITS.0, TILE_GAP_LIMITS.1, fraction).round();
            }
            SettingsControlId::GroupUnitsSlider => {
                let raw = window::lerp_limits(
                    f32::from(GROUP_UNITS_MIN),
                    f32::from(GROUP_UNITS_MAX),
                    fraction,
                )
                .round() as u16;
                self.settings.group_units = raw.clamp(GROUP_UNITS_MIN, GROUP_UNITS_MAX);
            }
            SettingsControlId::GroupGapSlider => {
                self.settings.group_gap_dip =
                    window::lerp_limits(GROUP_GAP_LIMITS.0, GROUP_GAP_LIMITS.1, fraction).round();
            }
            SettingsControlId::TileOpacitySlider => {
                self.settings.tile_opacity =
                    window::lerp_limits(TILE_OPACITY_LIMITS.0, TILE_OPACITY_LIMITS.1, fraction);
            }
            _ => return,
        }
        let now = Instant::now();
        if self
            .last_slider_emit
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(16))
        {
            self.last_slider_emit = Some(now);
            self.save_and_notify();
        }
    }

    pub(super) fn begin_slider_edit(&mut self, id: SettingsControlId) {
        self.search_focused = false;
        self.editing_slider = Some((id, slider_edit_seed(&self.settings, id)));
    }

    pub(super) fn commit_slider_edit(&mut self) {
        if let Some((id, buf)) = self.editing_slider.take()
            && apply_slider_numeric_text(&mut self.settings, id, &buf)
        {
            self.save_and_notify();
        }
    }

    pub(super) fn reset_slider(&mut self, id: SettingsControlId) -> bool {
        if reset_slider_to_default(&mut self.settings, id) {
            self.editing_slider = None;
            self.save_and_notify();
            true
        } else {
            false
        }
    }

    pub(super) fn activate_control(&mut self, id: SettingsControlId) {
        match id {
            SettingsControlId::SearchBox => {
                self.commit_slider_edit();
                self.search_focused = true;
            }
            SettingsControlId::SearchResult(index) => {
                let target = search_settings(&self.search_query)
                    .get(index)
                    .map(|item| (item.page, item.title));
                if let Some((page, title)) = target {
                    if title.contains("液态玻璃") {
                        self.expanded_sections = u64::MAX;
                    }
                    self.search_query.clear();
                    self.search_focused = false;
                    self.set_page(page);
                }
            }
            SettingsControlId::SectionToggle(section) => {
                self.expanded_sections ^= section.bit();
                self.clamp_scroll();
            }
            SettingsControlId::Nav(page) => {
                self.search_query.clear();
                self.search_focused = false;
                self.set_page(page);
            }
            id if id.is_slider() => {}
            SettingsControlId::FollowSystemSwitch => {
                self.settings.follow_system_theme = !self.settings.follow_system_theme;
                self.save_and_notify();
            }
            SettingsControlId::AutoContrastSwitch => {
                self.settings.auto_contrast = !self.settings.auto_contrast;
                self.save_and_notify();
            }
            SettingsControlId::TileTheme(liquid) => {
                if self.settings.tile_liquid_glass != liquid {
                    self.settings.tile_liquid_glass = liquid;
                    self.clamp_scroll();
                    self.save_and_notify();
                }
            }
            SettingsControlId::TileGlassTensionSwitch => {
                self.settings.tile_glass_tension = !self.settings.tile_glass_tension;
                self.save_and_notify();
            }
            SettingsControlId::TileDragAvoidanceSwitch => {
                self.settings.tile_drag_avoidance = !self.settings.tile_drag_avoidance;
                self.save_and_notify();
            }
            SettingsControlId::ShowTileLabelsSwitch => {
                self.settings.show_tile_labels = !self.settings.show_tile_labels;
                self.save_and_notify();
            }
            SettingsControlId::WindowShadow(level) => {
                self.settings.window_shadow = level;
                self.save_and_notify();
            }
            SettingsControlId::Swatch(index) => {
                if let Some(color) = SETTINGS_THEME_COLOR_PRESETS.get(index) {
                    self.settings.follow_system_theme = false;
                    self.settings.theme_color = RgbColor::new(color[0], color[1], color[2]);
                    self.save_and_notify();
                }
            }
            SettingsControlId::TintSwatch(index) => {
                if let Some(color) = SETTINGS_TINT_COLOR_PRESETS.get(index) {
                    let color = RgbColor::new(color[0], color[1], color[2]);
                    if self.settings.background_effect == BackgroundEffect::Liquid {
                        self.settings.glass_tint_color = color;
                    } else {
                        self.settings.tint_color = color;
                    }
                    self.save_and_notify();
                }
            }
            SettingsControlId::BackgroundEffect(effect) => {
                self.settings.select_background_effect(effect);
                self.save_and_notify();
            }
            SettingsControlId::BackgroundSource(source) => {
                self.settings.background_source = source;
                self.save_and_notify();
            }
            SettingsControlId::ChooseBackgroundImage => {
                if self.settings.background_source == BackgroundSource::Image {
                    self.choose_background_image();
                }
            }
            SettingsControlId::BackgroundFit(fit) => {
                if self.settings.background_source == BackgroundSource::Image {
                    self.settings.background_fit = fit;
                    self.save_and_notify();
                }
            }
            SettingsControlId::BackgroundSolidSwatch(index) => {
                if self.settings.background_source == BackgroundSource::Solid
                    && let Some(color) = SETTINGS_BACKGROUND_COLOR_PRESETS.get(index)
                {
                    self.settings.background_solid_color =
                        RgbColor::new(color[0], color[1], color[2]);
                    self.save_and_notify();
                }
            }
            SettingsControlId::CustomColor(target) => self.open_custom_color_picker(target),
            SettingsControlId::SyncPinnedStartSwitch => {
                self.settings.sync_pinned_start_on_launch =
                    !self.settings.sync_pinned_start_on_launch;
                self.save_and_notify();
            }
            SettingsControlId::SyncPinnedStartNow => {
                self.post_parent(crate::window::WM_APP_SYNC_START_PINS);
            }
            SettingsControlId::SyncUserStartMenu => {
                self.post_parent(crate::window::WM_APP_SYNC_USER_START_MENU);
                self.set_title("Bicktop 设置 · 已同步开始菜单快捷方式");
            }
            SettingsControlId::ManualChooseStartItems => {
                self.post_parent(crate::window::WM_APP_IMPORT_START_PINS);
            }
            SettingsControlId::ApplyBuiltinPreset(effect) => {
                self.settings.apply_material_preset(effect);
                self.save_and_notify();
                self.set_title(&format!("Bicktop 设置 · 已应用{}预设", effect.label()));
            }
            SettingsControlId::PresetNameInput => {
                self.search_focused = false;
                self.preset_name_focused = true;
            }
            SettingsControlId::SaveCurrentPreset => {
                let store = bicktop_core::ConfigPresetStore::new(self.presets_path());
                match store.add_or_replace(&self.preset_name_draft, &self.settings) {
                    Ok(updated) => {
                        self.presets = updated;
                        self.preset_name_draft.clear();
                        self.preset_name_focused = false;
                        self.clamp_scroll();
                        self.set_title("Bicktop 设置 · 已保存当前配置为预设");
                    }
                    Err(error) => {
                        self.set_title(&format!("Bicktop 设置 · 保存预设失败：{error}"));
                    }
                }
            }
            SettingsControlId::ApplyUserPreset(index) => {
                if let Some(preset) = self.presets.get(index).cloned() {
                    self.settings.apply_preset_settings(&preset.settings);
                    self.save_and_notify();
                    self.set_title(&format!("Bicktop 设置 · 已应用预设「{}」", preset.name));
                }
            }
            SettingsControlId::DeleteUserPreset(index) => {
                if let Some(id) = self.presets.get(index).map(|p| p.id.clone()) {
                    let store = bicktop_core::ConfigPresetStore::new(self.presets_path());
                    match store.delete(&id) {
                        Ok(updated) => {
                            self.presets = updated;
                            self.clamp_scroll();
                            self.set_title("Bicktop 设置 · 已删除预设");
                        }
                        Err(error) => {
                            self.set_title(&format!("Bicktop 设置 · 删除预设失败：{error}"));
                        }
                    }
                }
            }
            SettingsControlId::ResyncDesktop => {
                self.post_parent(crate::window::WM_APP_SYNC_START_PINS);
            }
            SettingsControlId::ConfigStorage(target) => {
                if target != crate::config_dir::current_storage_location() {
                    match crate::config_dir::switch_storage_location(target, &self.settings) {
                        Ok(new_dir) => {
                            self.store =
                                bicktop_core::SettingsStore::new(new_dir.join("settings.json"));
                            self.presets =
                                bicktop_core::ConfigPresetStore::new(new_dir.join("presets.json"))
                                    .load();
                            self.set_title("Bicktop 设置 · 已切换配置目录");
                            self.post_parent(crate::window::WM_APP_SETTINGS_CHANGED);
                        }
                        Err(error) => {
                            self.set_title(&format!("Bicktop 设置 · 切换目录失败：{error}"));
                        }
                    }
                }
            }
            SettingsControlId::ExportBackup => self.export_backup(),
            SettingsControlId::ImportBackup => self.import_backup(),
            SettingsControlId::ResetDefaults => {
                self.settings = Settings::default();
                self.save_and_notify();
            }
            SettingsControlId::DefaultTileSize(size) => {
                self.settings.default_tile_size = size;
                self.save_and_notify();
            }
            SettingsControlId::SortMode(mode) => {
                if LIST_SORT_MODES.contains(&mode) {
                    self.settings.list_sort_mode = mode;
                    self.save_and_notify();
                }
            }
            SettingsControlId::SortDescendingSwitch => {
                self.settings.list_sort_descending = !self.settings.list_sort_descending;
                self.save_and_notify();
            }
            SettingsControlId::RunMode(mode) => {
                self.settings.run_mode = mode;
                self.save_and_notify();
            }
            SettingsControlId::ReduceMotionSwitch => {
                self.settings.reduce_motion = !self.settings.reduce_motion;
                self.save_and_notify();
            }
            SettingsControlId::LaunchOnStartupSwitch => {
                self.settings.launch_on_startup = !self.settings.launch_on_startup;
                self.save_and_notify();
            }
            SettingsControlId::ContextMenuScope(scope) => {
                self.settings.context_menu_scope = scope;
                self.settings.context_menu_enabled = scope.is_enabled();
                self.save_and_notify();
            }
            SettingsControlId::StartWinKeySwitch => {
                self.settings.start_win_key_enabled = !self.settings.start_win_key_enabled;
                self.save_and_notify();
            }
            SettingsControlId::TaskbarStartButtonSwitch => {
                self.settings.taskbar_start_button_enabled =
                    !self.settings.taskbar_start_button_enabled;
                self.save_and_notify();
            }
            SettingsControlId::TaskbarStartStyle(style) => {
                self.settings.taskbar_start_style = style;
                self.save_and_notify();
            }
            SettingsControlId::TaskbarStartColorMode(mode) => {
                self.settings.taskbar_start_color_mode = mode;
                self.save_and_notify();
            }
            SettingsControlId::TaskbarStartSwatch(index) => {
                if let Some(color) = SETTINGS_THEME_COLOR_PRESETS.get(index) {
                    self.settings.taskbar_start_color_mode =
                        bicktop_core::TaskbarStartColorMode::Custom;
                    self.settings.taskbar_start_custom_color =
                        RgbColor::new(color[0], color[1], color[2]);
                    self.save_and_notify();
                }
            }
            SettingsControlId::TaskbarAppearance(appearance) => {
                self.settings.taskbar_appearance = appearance;
                self.save_and_notify();
            }
            SettingsControlId::ToggleTrayIcon => {
                self.settings.hide_tray_icon = !self.settings.hide_tray_icon;
                self.save_and_notify();
            }
            SettingsControlId::AutoCheckUpdatesSwitch => {
                self.settings.auto_check_updates = !self.settings.auto_check_updates;
                self.save_and_notify();
            }
            SettingsControlId::ShowChangelogAfterUpdateSwitch => {
                self.settings.show_changelog_after_update =
                    !self.settings.show_changelog_after_update;
                self.save_and_notify();
            }
            SettingsControlId::ShowTutorialAfterUpdateSwitch => {
                self.settings.show_tutorial_after_update =
                    !self.settings.show_tutorial_after_update;
                self.save_and_notify();
            }
            SettingsControlId::CheckForUpdates => {
                self.post_parent(crate::window::WM_APP_CHECK_UPDATES);
            }
            SettingsControlId::OpenChangelog => {
                self.post_parent(crate::window::WM_APP_OPEN_CHANGELOG);
            }
            SettingsControlId::OpenOnboarding => {
                self.post_parent(crate::window::WM_APP_OPEN_ONBOARDING);
            }
            SettingsControlId::HotkeyRecorder => {
                self.recording_hotkey = !self.recording_hotkey;
            }
            SettingsControlId::LeftRailToggle(opt) => {
                opt.toggle(&mut self.settings.left_rail);
                self.save_and_notify();
            }
            SettingsControlId::SidebarCheckUpdates => {
                self.post_parent(crate::window::WM_APP_CHECK_UPDATES);
            }
            SettingsControlId::SidebarOnboarding => {
                self.post_parent(crate::window::WM_APP_OPEN_ONBOARDING);
            }
            SettingsControlId::StartFullscreenSwitch => {
                self.settings.start_fullscreen = !self.settings.start_fullscreen;
                self.save_and_notify();
            }
            SettingsControlId::StartAnchor(anchor) => {
                self.settings.start_anchor = anchor;
                self.save_and_notify();
            }
            SettingsControlId::TileRevealMode(mode) => {
                self.settings.tile_reveal_mode = mode;
                self.save_and_notify();
            }
            SettingsControlId::AnimationRefreshMode(mode) => {
                self.settings.animation_refresh_mode = mode;
                self.save_and_notify();
            }
            SettingsControlId::StartAnimation(animation) => {
                if animation.is_liquid_only()
                    && self.settings.background_effect != BackgroundEffect::Liquid
                {
                    self.set_title("Bicktop 设置 · 「流入」动画仅适用于液态玻璃材质");
                    return;
                }
                self.settings.start_animation = animation;
                self.save_and_notify();
            }
            SettingsControlId::PreviewAnimation => {
                self.post_parent(crate::window::WM_APP_START_TOGGLE);
            }
            SettingsControlId::OpenConfigDir => {
                let dir = crate::config_dir::active_config_dir();
                open_directory_in_explorer(self.hwnd, &dir.to_string_lossy());
            }
            SettingsControlId::OpenLogsDir => {
                let logs = crate::config_dir::active_config_dir().join("logs");
                let _ = fs::create_dir_all(&logs);
                open_directory_in_explorer(self.hwnd, &logs.to_string_lossy());
            }
            SettingsControlId::Exit => {
                self.post_parent(WM_CLOSE);
            }
            _ => {}
        }
    }

    fn presets_path(&self) -> PathBuf {
        self.store
            .path()
            .parent()
            .map(|p| p.join("presets.json"))
            .unwrap_or_else(|| PathBuf::from("presets.json"))
    }

    fn post_parent(&self, msg: u32) {
        if !self.parent.0.is_null() {
            // SAFETY: Posting to the live parent HWND on UI thread.
            let _ = unsafe { PostMessageW(Some(self.parent), msg, WPARAM(0), LPARAM(0)) };
        }
    }

    fn export_backup(&mut self) {
        let Some(dest) = pick_json_path(self.hwnd, true) else {
            return;
        };
        let tiles_path = self
            .store
            .path()
            .parent()
            .map(|p| p.join("tiles.json"))
            .unwrap_or_else(|| PathBuf::from("tiles.json"));
        let tiles_val: serde_json::Value = fs::read(&tiles_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(serde_json::Value::Null);
        let bundle = serde_json::json!({
            "settings": &self.settings,
            "tiles": tiles_val,
        });
        match serde_json::to_vec_pretty(&bundle)
            .and_then(|bytes| fs::write(&dest, bytes).map_err(serde_json::Error::io))
        {
            Ok(()) => self.set_title("Bicktop 设置 · 已导出配置备份"),
            Err(error) => self.set_title(&format!("Bicktop 设置 · 导出失败：{error}")),
        }
    }

    fn import_backup(&mut self) {
        let Some(src) = pick_json_path(self.hwnd, false) else {
            return;
        };
        let Ok(bytes) = fs::read(&src) else {
            self.set_title("Bicktop 设置 · 读取备份失败");
            return;
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            self.set_title("Bicktop 设置 · 备份 JSON 无效");
            return;
        };
        if let Some(settings_val) = value.get("settings")
            && let Ok(parsed) = serde_json::from_value::<Settings>(settings_val.clone())
        {
            self.settings = parsed;
            self.save_and_notify();
        }
        if let Some(tiles_val) = value.get("tiles")
            && !tiles_val.is_null()
            && let Some(dir) = self.store.path().parent()
            && let Ok(bytes) = serde_json::to_vec_pretty(tiles_val)
        {
            let _ = fs::write(dir.join("tiles.json"), bytes);
        }
        self.set_title("Bicktop 设置 · 已导入配置备份");
    }
}

fn open_directory_in_explorer(hwnd: windows::Win32::Foundation::HWND, path: &str) {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: NUL-terminated UTF-16 buffer lives through ShellExecuteW.
    unsafe {
        let _ = ShellExecuteW(
            Some(hwnd),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn pick_json_path(owner: windows::Win32::Foundation::HWND, save: bool) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let filters = [COMDLG_FILTERSPEC {
            pszName: w!("Bicktop 配置备份 (*.json)"),
            pszSpec: w!("*.json"),
        }];
        if save {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let _ = dialog.SetOptions(FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST);
            let _ = dialog.SetFileTypes(&filters);
            let _ = dialog.SetDefaultExtension(w!("json"));
            let _ = dialog.SetFileName(w!("bicktop-backup.json"));
            dialog.Show(Some(owner)).ok()?;
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let text = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0.cast()));
            text.map(PathBuf::from)
        } else {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let _ = dialog.SetOptions(FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST);
            let _ = dialog.SetFileTypes(&filters);
            dialog.Show(Some(owner)).ok()?;
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let text = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0.cast()));
            text.map(PathBuf::from)
        }
    }
}
