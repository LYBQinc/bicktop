//! Drawing helpers for collapsible Settings sections and Liquid Glass optics.

use bicktop_core::{
    Settings, TILE_CORNER_RADIUS_LIMITS, TILE_GLASS_BEVEL_DIP_LIMITS, TILE_GLASS_BLUR_SIGMA_LIMITS,
    TILE_GLASS_DISPERSION_LIMITS, TILE_GLASS_GLARE_INTENSITY_LIMITS, TILE_GLASS_REFRACTION_LIMITS,
    TILE_GLASS_TINT_OPACITY_LIMITS,
};

use super::pages::draw_slider;
use super::widgets::draw_collapsible_header;
use super::{Drawing, SettingsControlId, SettingsLayout, TextRenderer};
use crate::ui::settings_window::layout::SettingsSectionId;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_section_header(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    section: SettingsSectionId,
    expanded_sections: u64,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
    accent_rgb: [u8; 3],
) -> bool {
    let id = SettingsControlId::SectionToggle(section);
    let expanded = (expanded_sections & section.bit()) != 0;
    if let Some(rect) = layout.control(id) {
        draw_collapsible_header(
            draw,
            text,
            rect,
            section.title(),
            expanded,
            hovered == Some(id),
            pressed == Some(id),
            accent_rgb,
        );
    }
    expanded
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tile_liquid_controls(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    settings: &Settings,
    accent_rgb: [u8; 3],
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
    editing: Option<(SettingsControlId, &str)>,
) {
    draw_slider(
        draw,
        text,
        layout,
        SettingsControlId::CornerSlider,
        settings.tile_corner_radius_dip,
        TILE_CORNER_RADIUS_LIMITS,
        &format!("{} px", settings.tile_corner_radius_dip.round() as i32),
        hovered,
        pressed,
        accent_rgb,
        editing,
    );
    draw_slider(
        draw,
        text,
        layout,
        SettingsControlId::TileGlassBevelSlider,
        settings.tile_glass_bevel_dip,
        TILE_GLASS_BEVEL_DIP_LIMITS,
        &format!("{} px", settings.tile_glass_bevel_dip.round() as i32),
        hovered,
        pressed,
        accent_rgb,
        editing,
    );
    draw_slider(
        draw,
        text,
        layout,
        SettingsControlId::TileGlassRefractionSlider,
        settings.tile_glass_refraction,
        TILE_GLASS_REFRACTION_LIMITS,
        &format!("{:.2}", settings.tile_glass_refraction),
        hovered,
        pressed,
        accent_rgb,
        editing,
    );
    draw_slider(
        draw,
        text,
        layout,
        SettingsControlId::TileGlassDispersionSlider,
        settings.tile_glass_dispersion,
        TILE_GLASS_DISPERSION_LIMITS,
        &format!("{:.2}", settings.tile_glass_dispersion),
        hovered,
        pressed,
        accent_rgb,
        editing,
    );
    draw_slider(
        draw,
        text,
        layout,
        SettingsControlId::TileGlassBlurSlider,
        settings.tile_glass_blur_sigma,
        TILE_GLASS_BLUR_SIGMA_LIMITS,
        &format!("{} px", settings.tile_glass_blur_sigma.round() as i32),
        hovered,
        pressed,
        accent_rgb,
        editing,
    );
    draw_slider(
        draw,
        text,
        layout,
        SettingsControlId::TileGlassGlareSlider,
        settings.tile_glass_glare_intensity,
        TILE_GLASS_GLARE_INTENSITY_LIMITS,
        &format!("{:.2}", settings.tile_glass_glare_intensity),
        hovered,
        pressed,
        accent_rgb,
        editing,
    );
    draw_slider(
        draw,
        text,
        layout,
        SettingsControlId::TileGlassTintOpacitySlider,
        settings.tile_glass_tint_opacity,
        TILE_GLASS_TINT_OPACITY_LIMITS,
        &format!(
            "{}%",
            (settings.tile_glass_tint_opacity * 100.0).round() as i32
        ),
        hovered,
        pressed,
        accent_rgb,
        editing,
    );
}
