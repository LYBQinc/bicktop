use super::super::search::{
    apply_slider_numeric_text, nudge_slider, reset_slider_to_default, search_settings,
};
use super::*;
use bicktop_core::{BackgroundEffect, RunMode};

fn assert_no_overlap(layout: &SettingsLayout) {
    for (index, control) in layout.controls.iter().enumerate() {
        for other in layout.controls.iter().skip(index + 1) {
            assert!(
                !control.rect.overlaps(other.rect),
                "controls overlap: {:?} and {:?}",
                control.id,
                other.id
            );
        }
    }
}

#[test]
fn eight_settings_pages_never_overlap_across_sizes_and_dpis() {
    assert_eq!(SettingsPage::ALL.len(), 8);
    let sizes = [
        (640, 480, 1.0),
        (920, 640, 1.0),
        (960, 720, 1.5),
        (1280, 960, 2.0),
        (1600, 900, 1.5),
        (1920, 1080, 2.0),
    ];
    for (width, height, scale) in sizes {
        for page in SettingsPage::ALL {
            for effect in BackgroundEffect::ALL {
                let settings = Settings {
                    run_mode: RunMode::Start,
                    background_effect: effect,
                    start_fullscreen: false,
                    ..Settings::default()
                };
                let layout =
                    SettingsLayout::new_with_settings(page, width, height, scale, 0.0, &settings);
                assert_no_overlap(&layout);
                assert!(layout.content_width > 0.0);
                assert!(layout.control(SettingsControlId::SearchBox).is_some());
                assert!(
                    layout
                        .controls
                        .iter()
                        .any(|control| matches!(control.id, SettingsControlId::Nav(_)))
                );
            }
        }
        let search_layout = SettingsLayout::new_with_search(
            SettingsPage::ModeAndSummon,
            width,
            height,
            scale,
            0.0,
            &Settings::default(),
            "透明",
        );
        assert_no_overlap(&search_layout);
        assert!(
            search_layout
                .control(SettingsControlId::SearchResult(0))
                .is_some()
        );
    }
}

fn backdrop(settings: Settings) -> SettingsLayout {
    SettingsLayout::new_with_state(
        SettingsPage::Theme,
        1280,
        900,
        1.0,
        0.0,
        &settings,
        "",
        u64::MAX,
    )
}

#[test]
fn desktop_exposes_only_custom_background_parameters() {
    let layout = backdrop(Settings {
        run_mode: RunMode::Desktop,
        background_effect: BackgroundEffect::Liquid,
        background_source: bicktop_core::BackgroundSource::Image,
        ..Settings::default()
    });
    assert!(
        layout
            .control(SettingsControlId::PanelRadiusSlider)
            .is_some()
    );
    assert!(
        layout
            .control(SettingsControlId::ChooseBackgroundImage)
            .is_some()
    );
    assert!(
        layout
            .control(SettingsControlId::BrightnessSlider)
            .is_some()
    );
    assert!(
        !layout
            .controls
            .iter()
            .any(|control| matches!(control.id, SettingsControlId::BackgroundEffect(_)))
    );
    assert!(
        layout
            .control(SettingsControlId::TransparencySlider)
            .is_none()
    );
    assert!(layout.control(SettingsControlId::BlurSlider).is_none());
    assert!(
        layout
            .control(SettingsControlId::FilterAxisStudio)
            .is_none()
    );
}

#[test]
fn start_materials_expose_only_their_documented_secondary_parameters() {
    let custom = backdrop(Settings {
        run_mode: RunMode::Start,
        background_effect: BackgroundEffect::Custom,
        background_source: bicktop_core::BackgroundSource::Solid,
        start_fullscreen: false,
        ..Settings::default()
    });
    assert!(
        custom
            .control(SettingsControlId::PanelRadiusSlider)
            .is_some()
    );
    assert!(
        custom
            .control(SettingsControlId::BackgroundSolidSwatch(0))
            .is_some()
    );
    assert!(
        custom
            .control(SettingsControlId::WindowShadow(
                bicktop_core::WindowShadowLevel::Standard
            ))
            .is_some()
    );
    assert!(
        custom
            .control(SettingsControlId::TransparencySlider)
            .is_none()
    );
    assert!(custom.control(SettingsControlId::BlurSlider).is_none());
    assert!(
        custom
            .control(SettingsControlId::FilterAxisStudio)
            .is_none()
    );

    let acrylic = backdrop(Settings {
        run_mode: RunMode::Start,
        background_effect: BackgroundEffect::Acrylic,
        ..Settings::default()
    });
    assert!(
        acrylic
            .control(SettingsControlId::PanelRadiusSlider)
            .is_some()
    );
    assert!(
        acrylic
            .control(SettingsControlId::TransparencySlider)
            .is_some()
    );
    assert!(acrylic.control(SettingsControlId::BlurSlider).is_some());
    assert!(acrylic.control(SettingsControlId::TintSwatch(0)).is_some());
    assert!(
        acrylic
            .control(SettingsControlId::FilterAxisStudio)
            .is_none()
    );

    let liquid = backdrop(Settings {
        run_mode: RunMode::Start,
        background_effect: BackgroundEffect::Liquid,
        ..Settings::default()
    });
    assert!(
        liquid
            .control(SettingsControlId::PanelRadiusSlider)
            .is_none()
    );
    assert!(
        liquid
            .control(SettingsControlId::TransparencySlider)
            .is_none()
    );
    assert!(liquid.control(SettingsControlId::BlurSlider).is_none());
    assert!(
        liquid
            .control(SettingsControlId::FilterAxisStudio)
            .is_some()
    );
}

#[test]
fn fullscreen_custom_background_hides_radius_control() {
    let layout = backdrop(Settings {
        run_mode: RunMode::Start,
        background_effect: BackgroundEffect::Custom,
        start_fullscreen: true,
        ..Settings::default()
    });
    assert!(
        layout
            .control(SettingsControlId::PanelRadiusSlider)
            .is_none()
    );
}

#[test]
fn cross_page_settings_search_matches_chinese_english_and_initials() {
    assert!(!search_settings("亚克力").is_empty());
    assert!(!search_settings("shadow").is_empty());
    assert!(!search_settings("portable").is_empty());
    assert!(!search_settings("ct").is_empty());
    assert!(search_settings("   ").is_empty());
    let list = SettingsLayout::new_with_state(
        SettingsPage::ConfigAndSync,
        920,
        640,
        1.0,
        0.0,
        &Settings::default(),
        "",
        u64::MAX,
    );
    assert!(
        list.control(SettingsControlId::ConfigStorage(
            crate::config_dir::ConfigStorageLocation::AppData
        ))
        .is_some()
    );
    assert!(
        list.control(SettingsControlId::ConfigStorage(
            crate::config_dir::ConfigStorageLocation::Portable
        ))
        .is_some()
    );
}

#[test]
fn slider_inline_numeric_parse_clamp_reset_and_nudge_work() {
    let mut settings = Settings::default();
    assert!(apply_slider_numeric_text(
        &mut settings,
        SettingsControlId::BlurSlider,
        "0"
    ));
    assert_eq!(settings.blur_sigma, 0.0);
    assert!(apply_slider_numeric_text(
        &mut settings,
        SettingsControlId::TransparencySlider,
        "100%"
    ));
    assert_eq!(settings.background_transparency, 1.0);
    assert!(apply_slider_numeric_text(
        &mut settings,
        SettingsControlId::GroupUnitsSlider,
        "10"
    ));
    assert_eq!(settings.group_units, 10);
    assert!(!apply_slider_numeric_text(
        &mut settings,
        SettingsControlId::BlurSlider,
        "abc"
    ));
    assert!(nudge_slider(
        &mut settings,
        SettingsControlId::TileGapSlider,
        2.0
    ));
    assert_eq!(settings.tile_gap_dip, 6.0);
    assert!(reset_slider_to_default(
        &mut settings,
        SettingsControlId::TileGapSlider
    ));
    assert_eq!(settings.tile_gap_dip, bicktop_core::DEFAULT_TILE_GAP_DIP);
}

#[test]
fn liquid_tile_glass_pages_have_unique_control_ids() {
    let settings = Settings {
        run_mode: RunMode::Start,
        background_effect: BackgroundEffect::Liquid,
        tile_liquid_glass: true,
        start_fullscreen: false,
        ..Settings::default()
    };
    for page in SettingsPage::ALL {
        for expanded in [0_u64, u64::MAX] {
            let layout =
                SettingsLayout::new_with_state(page, 1280, 900, 1.0, 0.0, &settings, "", expanded);
            assert_no_overlap(&layout);
            for (i, control) in layout.controls.iter().enumerate() {
                for other in layout.controls.iter().skip(i + 1) {
                    assert_ne!(
                        control.id, other.id,
                        "duplicate control {:?} on page {:?} (expanded={expanded})",
                        control.id, page
                    );
                }
            }
        }
    }
}

#[test]
fn sidebar_nav_and_bottom_buttons_stay_clickable_on_short_collapsed_list_page() {
    let settings = Settings::default();
    let layout = SettingsLayout::new_with_state(
        SettingsPage::ListView,
        920,
        640,
        1.0,
        0.0,
        &settings,
        "",
        0,
    );
    assert!(
        layout.content_height_dip < 300.0,
        "collapsed ListView should be short enough to catch the old y > content_height bug"
    );
    for page in SettingsPage::ALL {
        let rect = layout
            .control(SettingsControlId::Nav(page))
            .expect("nav rect");
        let cx = (rect.x + rect.width * 0.5).round() as i32;
        let cy = (rect.y + rect.height * 0.5).round() as i32;
        assert_eq!(
            layout.control_at_px(cx, cy),
            Some(SettingsControlId::Nav(page)),
            "sidebar item {:?} must remain clickable on short collapsed ListView",
            page
        );
    }
    for id in [
        SettingsControlId::SidebarCheckUpdates,
        SettingsControlId::SidebarOnboarding,
        SettingsControlId::ToggleTrayIcon,
        SettingsControlId::Exit,
    ] {
        let rect = layout.control(id).expect("bottom sidebar button rect");
        let cx = (rect.x + rect.width * 0.5).round() as i32;
        let cy = (rect.y + rect.height * 0.5).round() as i32;
        assert_eq!(
            layout.control_at_px(cx, cy),
            Some(id),
            "bottom sidebar button {:?} must remain clickable on short collapsed ListView",
            id
        );
    }
}
