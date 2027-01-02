use super::*;
use bicktop_core::{ANIMATION_SPEED_LIMITS, HOVER_REVEAL_INTENSITY_LIMITS, LIST_SORT_MODES};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_mode_and_summon(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    settings: &Settings,
    accent_rgb: [u8; 3],
    expanded_sections: u64,
    recording_hotkey: bool,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
    editing: Option<(SettingsControlId, &str)>,
) {
    use crate::ui::settings_window::layout::{LeftRailOption, SettingsSectionId};
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::SystemRunMode,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for mode in bicktop_core::RunMode::ALL {
            choice(
                draw,
                text,
                layout,
                settings.run_mode == mode,
                SettingsControlId::RunMode(mode),
                mode.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::SystemStartupAndSummon,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::LaunchOnStartupSwitch,
            settings.launch_on_startup,
            hovered,
            pressed,
            accent_rgb,
        );
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::StartWinKeySwitch,
            settings.start_win_key_enabled,
            hovered,
            pressed,
            accent_rgb,
        );
        let label = if recording_hotkey {
            "请按下组合键（Esc 清除）…".to_owned()
        } else {
            settings.custom_start_hotkey.label()
        };
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::HotkeyRecorder,
            &label,
            recording_hotkey,
            hovered,
            pressed,
            accent_rgb,
        );
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::SystemWindowForm,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::StartFullscreenSwitch,
            settings.start_fullscreen,
            hovered,
            pressed,
            accent_rgb,
        );
        draw_slider(
            draw,
            text,
            layout,
            SettingsControlId::StartWidthSlider,
            settings.start_width_dip,
            (640.0, 2560.0),
            &format!("{} px", settings.start_width_dip.round() as i32),
            hovered,
            pressed,
            accent_rgb,
            editing,
        );
        draw_slider(
            draw,
            text,
            layout,
            SettingsControlId::StartHeightSlider,
            settings.start_height_dip,
            (480.0, 1440.0),
            &format!("{} px", settings.start_height_dip.round() as i32),
            hovered,
            pressed,
            accent_rgb,
            editing,
        );
        for anchor in bicktop_core::StartAnchor::ALL {
            choice(
                draw,
                text,
                layout,
                settings.start_anchor == anchor,
                SettingsControlId::StartAnchor(anchor),
                anchor.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::SystemContextMenu,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for scope in bicktop_core::ContextMenuScope::ALL {
            choice(
                draw,
                text,
                layout,
                settings.context_menu_scope == scope,
                SettingsControlId::ContextMenuScope(scope),
                scope.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::SystemLeftRail,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for opt in LeftRailOption::ALL {
            switch_ctrl(
                draw,
                layout,
                SettingsControlId::LeftRailToggle(opt),
                opt.get(&settings.left_rail),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_motion(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    settings: &Settings,
    accent_rgb: [u8; 3],
    expanded_sections: u64,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
    editing: Option<(SettingsControlId, &str)>,
) {
    use crate::ui::settings_window::layout::SettingsSectionId;
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::MotionPreferences,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::ReduceMotionSwitch,
            settings.reduce_motion,
            hovered,
            pressed,
            accent_rgb,
        );
        draw_slider(
            draw,
            text,
            layout,
            SettingsControlId::AnimationSpeedSlider,
            settings.animation_speed,
            ANIMATION_SPEED_LIMITS,
            &format!("{:.2}x", settings.animation_speed),
            hovered,
            pressed,
            accent_rgb,
            editing,
        );
        if super::liquid_glass::draw_section_header(
            draw,
            text,
            layout,
            SettingsSectionId::MotionSubSpeeds,
            expanded_sections,
            hovered,
            pressed,
            accent_rgb,
        ) {
            draw_slider(
                draw,
                text,
                layout,
                SettingsControlId::StartMotionSpeedSlider,
                settings.start_motion_speed,
                ANIMATION_SPEED_LIMITS,
                &format!("{:.2}x", settings.start_motion_speed),
                hovered,
                pressed,
                accent_rgb,
                editing,
            );
            draw_slider(
                draw,
                text,
                layout,
                SettingsControlId::TileRevealSpeedSlider,
                settings.tile_reveal_speed,
                ANIMATION_SPEED_LIMITS,
                &format!("{:.2}x", settings.tile_reveal_speed),
                hovered,
                pressed,
                accent_rgb,
                editing,
            );
            draw_slider(
                draw,
                text,
                layout,
                SettingsControlId::ViewSwitchSpeedSlider,
                settings.view_switch_speed,
                ANIMATION_SPEED_LIMITS,
                &format!("{:.2}x", settings.view_switch_speed),
                hovered,
                pressed,
                accent_rgb,
                editing,
            );
            draw_slider(
                draw,
                text,
                layout,
                SettingsControlId::UiMotionSpeedSlider,
                settings.ui_motion_speed,
                ANIMATION_SPEED_LIMITS,
                &format!("{:.2}x", settings.ui_motion_speed),
                hovered,
                pressed,
                accent_rgb,
                editing,
            );
        }
        draw_slider(
            draw,
            text,
            layout,
            SettingsControlId::HoverRevealSlider,
            settings.hover_reveal_intensity,
            HOVER_REVEAL_INTENSITY_LIMITS,
            &format!(
                "{}%",
                (settings.hover_reveal_intensity * 100.0).round() as i32
            ),
            hovered,
            pressed,
            accent_rgb,
            editing,
        );
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::MotionTileReveal,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for mode in bicktop_core::TileRevealMode::ALL {
            choice(
                draw,
                text,
                layout,
                settings.tile_reveal_mode == mode,
                SettingsControlId::TileRevealMode(mode),
                mode.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::MotionRefreshAdapt,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for mode in bicktop_core::AnimationRefreshMode::ALL {
            choice(
                draw,
                text,
                layout,
                settings.animation_refresh_mode == mode,
                SettingsControlId::AnimationRefreshMode(mode),
                mode.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
        if let Some(rect) = layout.control(SettingsControlId::DeviceAdaptationSummary) {
            let summary = crate::window::adaptation_summary_text(
                windows::Win32::Foundation::HWND::default(),
                settings.animation_refresh_mode,
            );
            draw.text(text, &summary, rect, 12.5, WEIGHT_NORMAL, white(0.68));
        }
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::MotionStartAnimation,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for animation in bicktop_core::StartAnimation::ALL {
            let enabled = !animation.is_liquid_only()
                || settings.background_effect == bicktop_core::BackgroundEffect::Liquid;
            let id = SettingsControlId::StartAnimation(animation);
            if let Some(rect) = layout.control(id) {
                draw_choice_row(
                    draw,
                    text,
                    rect,
                    animation.label(),
                    enabled && settings.start_animation == animation,
                    hovered == Some(id),
                    pressed == Some(id),
                    accent_rgb,
                    enabled,
                );
            }
        }
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::PreviewAnimation,
            "预览动画",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_list(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    settings: &Settings,
    accent_rgb: [u8; 3],
    expanded_sections: u64,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
) {
    use crate::ui::settings_window::layout::SettingsSectionId;
    if !super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::ListSort,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        return;
    }
    for mode in LIST_SORT_MODES {
        choice(
            draw,
            text,
            layout,
            settings.list_sort_mode == mode,
            SettingsControlId::SortMode(mode),
            mode.label(),
            hovered,
            pressed,
            accent_rgb,
        );
    }
    switch_ctrl(
        draw,
        layout,
        SettingsControlId::SortDescendingSwitch,
        settings.list_sort_descending,
        hovered,
        pressed,
        accent_rgb,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_config_and_sync(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    settings: &Settings,
    accent_rgb: [u8; 3],
    expanded_sections: u64,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
    presets: &[bicktop_core::ConfigPreset],
    preset_name_draft: &str,
    preset_name_focused: bool,
) {
    use crate::ui::settings_window::layout::SettingsSectionId;
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::ConfigPresets,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        let builtin_labels = [
            (bicktop_core::BackgroundEffect::Acrylic, "亚克力预设"),
            (bicktop_core::BackgroundEffect::Liquid, "液态玻璃预设"),
            (bicktop_core::BackgroundEffect::Custom, "自定义预设"),
        ];
        for (effect, label) in builtin_labels {
            button_ctrl(
                draw,
                text,
                layout,
                SettingsControlId::ApplyBuiltinPreset(effect),
                label,
                settings.background_effect == effect,
                hovered,
                pressed,
                accent_rgb,
            );
        }
        if let Some(input_rect) = layout.control(SettingsControlId::PresetNameInput) {
            let stroke = if preset_name_focused {
                rgba(accent_rgb, 0.90)
            } else if hovered == Some(SettingsControlId::PresetNameInput) {
                white(0.32)
            } else {
                white(0.16)
            };
            draw.rounded(input_rect, 4.0, rgba([24, 28, 34], 0.95), Some(stroke));
            let (display, alpha) = if preset_name_draft.is_empty() {
                ("输入预设名称（留空自动命名）", 0.45)
            } else {
                (preset_name_draft, 0.94)
            };
            draw.text(
                text,
                display,
                DipRect::new(
                    input_rect.x + 12.0,
                    input_rect.y + 10.0,
                    (input_rect.width - 24.0).max(1.0),
                    20.0,
                ),
                13.0,
                WEIGHT_NORMAL,
                white(alpha),
            );
        }
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::SaveCurrentPreset,
            "保存当前配置",
            true,
            hovered,
            pressed,
            accent_rgb,
        );
        for (i, preset) in presets.iter().enumerate() {
            let apply_id = SettingsControlId::ApplyUserPreset(i);
            let del_id = SettingsControlId::DeleteUserPreset(i);
            if let Some(apply_rect) = layout.control(apply_id) {
                let label_w = (apply_rect.x - layout.content_x - 12.0).max(60.0);
                let row_bg = DipRect::new(
                    layout.content_x,
                    apply_rect.y,
                    layout.content_width,
                    apply_rect.height,
                );
                draw.rounded(row_bg, 4.0, rgba([32, 36, 44], 0.72), Some(white(0.08)));
                let summary = format!(
                    "{}  ·  {}（面板圆角 {} / 磁贴圆角 {}）",
                    preset.name,
                    preset.settings.background_effect.label(),
                    if preset.settings.background_effect == bicktop_core::BackgroundEffect::Liquid {
                        preset.settings.liquid_glass_radius_dip.round() as i32
                    } else {
                        preset.settings.panel_radius_dip.round() as i32
                    },
                    preset.settings.tile_corner_radius_dip.round() as i32
                );
                draw.text(
                    text,
                    &summary,
                    DipRect::new(layout.content_x + 12.0, apply_rect.y + 8.0, label_w, 20.0),
                    12.5,
                    WEIGHT_NORMAL,
                    white(0.90),
                );
            }
            button_ctrl(
                draw, text, layout, apply_id, "应用", false, hovered, pressed, accent_rgb,
            );
            button_ctrl(
                draw, text, layout, del_id, "删除", false, hovered, pressed, accent_rgb,
            );
        }
    }

    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::ConfigSync,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::ResyncDesktop,
            "重新同步桌面磁贴",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::SyncPinnedStartSwitch,
            settings.sync_pinned_start_on_launch,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::SyncPinnedStartNow,
            "立即同步开始固定项",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::SyncUserStartMenu,
            "从当前用户开始菜单同步",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::ManualChooseStartItems,
            "手动选择开始菜单项",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::ConfigStorage,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        let current_location = crate::config_dir::current_storage_location();
        for location in crate::config_dir::ConfigStorageLocation::ALL {
            choice(
                draw,
                text,
                layout,
                current_location == location,
                SettingsControlId::ConfigStorage(location),
                location.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::ConfigBackup,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::ExportBackup,
            "导出配置备份 (.json)",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::ImportBackup,
            "导入恢复配置 (.json)",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::ResetDefaults,
            "恢复默认设置",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_taskbar_host(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    settings: &Settings,
    accent_rgb: [u8; 3],
    expanded_sections: u64,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
) {
    use crate::ui::settings_window::layout::SettingsSectionId;
    switch_ctrl(
        draw,
        layout,
        SettingsControlId::TaskbarStartButtonSwitch,
        settings.taskbar_start_button_enabled,
        hovered,
        pressed,
        accent_rgb,
    );
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::TaskbarStartStyle,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for style in bicktop_core::TaskbarStartStyle::ALL {
            choice(
                draw,
                text,
                layout,
                settings.taskbar_start_style == style,
                SettingsControlId::TaskbarStartStyle(style),
                style.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
    if settings.taskbar_start_style.supports_custom_color()
        && super::liquid_glass::draw_section_header(
            draw,
            text,
            layout,
            SettingsSectionId::TaskbarStartColor,
            expanded_sections,
            hovered,
            pressed,
            accent_rgb,
        )
    {
        for mode in bicktop_core::TaskbarStartColorMode::ALL {
            choice(
                draw,
                text,
                layout,
                settings.taskbar_start_color_mode == mode,
                SettingsControlId::TaskbarStartColorMode(mode),
                mode.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
        if settings.taskbar_start_color_mode == bicktop_core::TaskbarStartColorMode::Custom {
            let selected = settings.taskbar_start_custom_color.channels();
            for (index, preset) in bicktop_core::SETTINGS_THEME_COLOR_PRESETS
                .iter()
                .enumerate()
            {
                let id = SettingsControlId::TaskbarStartSwatch(index);
                if let Some(rect) = layout.control(id) {
                    let outline = if *preset == selected {
                        white(0.95)
                    } else if hovered == Some(id) {
                        white(0.65)
                    } else {
                        white(0.20)
                    };
                    draw.rounded(rect, 4.0, rgba(*preset, 1.0), Some(outline));
                }
            }
            button_ctrl(
                draw,
                text,
                layout,
                SettingsControlId::CustomColor(ColorPickerTarget::TaskbarStart),
                "自定义颜色...",
                false,
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::TaskbarAppearance,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        for appearance in bicktop_core::TaskbarAppearance::ALL {
            choice(
                draw,
                text,
                layout,
                settings.taskbar_appearance == appearance,
                SettingsControlId::TaskbarAppearance(appearance),
                appearance.label(),
                hovered,
                pressed,
                accent_rgb,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_about(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    settings: &Settings,
    accent_rgb: [u8; 3],
    expanded_sections: u64,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
) {
    use crate::ui::settings_window::layout::SettingsSectionId;
    let _ = super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::AboutInfo,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    );
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::AboutUpdatePrefs,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::AutoCheckUpdatesSwitch,
            settings.auto_check_updates,
            hovered,
            pressed,
            accent_rgb,
        );
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::ShowChangelogAfterUpdateSwitch,
            settings.show_changelog_after_update,
            hovered,
            pressed,
            accent_rgb,
        );
        switch_ctrl(
            draw,
            layout,
            SettingsControlId::ShowTutorialAfterUpdateSwitch,
            settings.show_tutorial_after_update,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::CheckForUpdates,
            "检查更新",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::OpenChangelog,
            "查看当前版本更新日志",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
    }
    if super::liquid_glass::draw_section_header(
        draw,
        text,
        layout,
        SettingsSectionId::AboutDirectories,
        expanded_sections,
        hovered,
        pressed,
        accent_rgb,
    ) {
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::OpenConfigDir,
            "打开配置目录",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::OpenLogsDir,
            "打开日志目录",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
        button_ctrl(
            draw,
            text,
            layout,
            SettingsControlId::OpenOnboarding,
            "重新打开初次配置与教程",
            false,
            hovered,
            pressed,
            accent_rgb,
        );
    }
}
