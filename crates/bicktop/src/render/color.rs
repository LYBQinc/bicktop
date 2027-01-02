use super::*;

pub(crate) fn resolved_accent_rgb(settings: &Settings) -> [u8; 3] {
    if settings.follow_system_theme
        && let Some(accent) = system_accent_color()
    {
        return accent;
    }
    settings.theme_color.channels()
}

pub(crate) fn resolved_accent(settings: &Settings) -> D2D1_COLOR_F {
    rgb_color(resolved_accent_rgb(settings))
}

pub(crate) fn system_accent_color() -> Option<[u8; 3]> {
    // Prefer HKCU\Software\Microsoft\Windows\DWM\AccentColor (ABGR DWORD), which
    // matches the exact color shown in Windows Personalization Settings.
    let mut accent = 0_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: Output buffer matches RRF_RT_REG_DWORD and strings are static.
    let status = unsafe {
        windows::Win32::System::Registry::RegGetValueW(
            windows::Win32::System::Registry::HKEY_CURRENT_USER,
            windows::core::w!(r"Software\Microsoft\Windows\DWM"),
            windows::core::w!("AccentColor"),
            windows::Win32::System::Registry::RRF_RT_REG_DWORD,
            None,
            Some((&mut accent as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if status.is_ok() && accent != 0 {
        return Some([
            (accent & 0xFF) as u8,
            ((accent >> 8) & 0xFF) as u8,
            ((accent >> 16) & 0xFF) as u8,
        ]);
    }
    let mut colorization = 0_u32;
    let mut opaque_blend = windows::core::BOOL(0);
    // SAFETY: Both pointers are valid writable out parameters for this call.
    unsafe {
        windows::Win32::Graphics::Dwm::DwmGetColorizationColor(&mut colorization, &mut opaque_blend)
    }
    .ok()?;
    Some([
        ((colorization >> 16) & 0xFF) as u8,
        ((colorization >> 8) & 0xFF) as u8,
        (colorization & 0xFF) as u8,
    ])
}
pub(crate) const NAV_HOVER: D2D1_COLOR_F = rgb_color(NAV_HOVER_RGB);
pub(crate) const NAV_FLYOUT: D2D1_COLOR_F = rgb_color(NAV_FLYOUT_RGB);
pub(crate) const NAV_OUTLINE: D2D1_COLOR_F = rgb_color(NAV_OUTLINE_RGB);
pub(crate) const NAV_ICON: D2D1_COLOR_F = rgb_color(NAV_ICON_RGB);
pub(crate) const NAV_MUTED: D2D1_COLOR_F = rgb_color(NAV_MUTED_RGB);
#[allow(dead_code)]
pub(crate) const NAV_PRESSED: D2D1_COLOR_F = rgb_color(NAV_PRESSED_RGB);
pub(crate) const NAV_FOCUS: D2D1_COLOR_F = rgb_color(NAV_FOCUS_RGB);
pub(crate) const NAV_LIST_SURFACE: D2D1_COLOR_F = rgb_color(NAV_LIST_SURFACE_RGB);
pub(crate) const NAV_SECTION: D2D1_COLOR_F = rgb_color(NAV_SECTION_RGB);

pub(crate) const MAX_RENDER_DIMENSION: u32 = 16_384;
pub(crate) const HOVER_BRIGHTNESS: f32 = bicktop_core::tile_style::HOVER_INTERNAL_BRIGHTNESS;
pub(crate) const HOVER_BORDER_ALPHA: f32 = 0.35;
#[allow(dead_code)]
pub(crate) const HOVER_SPOTLIGHT_RADIUS_DIP: f32 =
    bicktop_core::tile_style::HOVER_REVEAL_RADIUS_DIP;
#[allow(dead_code)]
pub(crate) const HOVER_SPOTLIGHT_ALPHA: f32 = bicktop_core::tile_style::HOVER_REVEAL_PEAK_ALPHA;
#[allow(dead_code)]
pub(crate) const HOVER_EDGE_HIGHLIGHT_ALPHA: f32 =
    bicktop_core::tile_style::HOVER_REVEAL_PEAK_ALPHA;
#[allow(dead_code)]
pub(crate) const HOVER_EDGE_HIGHLIGHT_WIDTH_DIP: f32 =
    bicktop_core::tile_style::HOVER_REVEAL_BORDER_DIP;
pub(crate) const PRESS_SHADOW_STRENGTH: f32 = 0.18;

pub(crate) const QUIET_HEADING: TextSpec = TextSpec::ui(15.0, WEIGHT_SEMI_BOLD);
pub(crate) const BODY_BOLD: TextSpec = TextSpec::ui(14.0, WEIGHT_SEMI_BOLD);
pub(crate) const BODY: TextSpec = TextSpec::ui(13.0, WEIGHT_NORMAL);
pub(crate) const SMALL: TextSpec = TextSpec::ui(11.5, WEIGHT_NORMAL);
pub(crate) const SMALL_BOLD: TextSpec = TextSpec::ui(11.0, WEIGHT_SEMI_BOLD);

pub(crate) const fn color(red: u8, green: u8, blue: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: red as f32 / 255.0,
        g: green as f32 / 255.0,
        b: blue as f32 / 255.0,
        a: 1.0,
    }
}

pub(crate) const fn rgb_color(rgb: [u8; 3]) -> D2D1_COLOR_F {
    color(rgb[0], rgb[1], rgb[2])
}

pub(crate) fn fade(mut color: D2D1_COLOR_F, opacity: f32) -> D2D1_COLOR_F {
    color.a *= opacity.clamp(0.0, 1.0);
    color
}

pub(crate) fn mix_color(left: D2D1_COLOR_F, right: D2D1_COLOR_F, amount: f32) -> D2D1_COLOR_F {
    let amount = amount.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: left.r + (right.r - left.r) * amount,
        g: left.g + (right.g - left.g) * amount,
        b: left.b + (right.b - left.b) * amount,
        a: left.a + (right.a - left.a) * amount,
    }
}

pub(crate) fn tile_palette(index: usize) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    const ACCENTS: [([u8; 3], [u8; 3]); 8] = [
        ([18, 75, 115], [124, 206, 244]),
        ([18, 94, 85], [107, 219, 195]),
        ([61, 55, 120], [157, 151, 247]),
        ([88, 48, 100], [216, 156, 241]),
        ([105, 59, 34], [239, 169, 118]),
        ([43, 82, 48], [139, 214, 149]),
        ([97, 39, 66], [238, 151, 194]),
        ([43, 63, 86], [158, 195, 235]),
    ];
    let preset = bicktop_core::tile_ui::TILE_COLOR_PRESETS[index % 8];
    let accent = ACCENTS[index % ACCENTS.len()].1;
    (
        color(preset[0], preset[1], preset[2]),
        color(accent[0], accent[1], accent[2]),
    )
}

pub(crate) fn resolve_tile_palette(
    mode: TileColorMode,
    tile: &Tile,
    index: usize,
    icon_accent: Option<D2D1_COLOR_F>,
    theme_accent: D2D1_COLOR_F,
) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    if let Some(custom) = tile.custom_color {
        let base = color(custom.r, custom.g, custom.b);
        let accent = mix_color(base, TEXT_PRIMARY, 0.55);
        return (base, accent);
    }
    if let Some(preset_index) = tile.color_override {
        let (base, _) = tile_palette(usize::from(preset_index));
        let preset = bicktop_core::tile_ui::TILE_COLOR_PRESETS
            [usize::from(preset_index) % bicktop_core::tile_ui::TILE_COLOR_PRESETS.len()];
        let accent = mix_color(color(preset[0], preset[1], preset[2]), TEXT_PRIMARY, 0.55);
        return (base, accent);
    }
    match mode {
        TileColorMode::IconDerived => icon_accent.map_or_else(
            || tile_palette(index),
            |accent| (tile_base_from_accent(accent), accent),
        ),
        TileColorMode::Accent => (tile_base_from_accent(theme_accent), theme_accent),
        TileColorMode::ThemeGray => (
            mix_color(BG_LEFT_TOP, TEXT_PRIMARY, 0.12),
            mix_color(TEXT_PRIMARY, theme_accent, 0.35),
        ),
    }
}

pub(crate) fn tile_text_color(background: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let rgb = [
        (background.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (background.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (background.b.clamp(0.0, 1.0) * 255.0).round() as u8,
    ];
    let light = relative_luminance([235, 243, 251]);
    let dark = relative_luminance([12, 18, 25]);
    let background = relative_luminance(rgb);
    let light_contrast = (light.max(background) + 0.05) / (light.min(background) + 0.05);
    let dark_contrast = (dark.max(background) + 0.05) / (dark.min(background) + 0.05);
    if light_contrast >= dark_contrast {
        TEXT_PRIMARY
    } else {
        color(12, 18, 25)
    }
}

pub(crate) fn visible_icon<'a>(
    icons: Option<&'a IconService>,
    target: &str,
    kind: TileSourceKind,
    display_dip: f32,
    scale: f32,
) -> Option<&'a IconPixels> {
    icons?.get_nearest(target, kind, icon_pixel_bucket(display_dip, scale))
}

pub(crate) fn accent_from_icon(
    icons: Option<&IconService>,
    target: &str,
    kind: TileSourceKind,
    display_dip: f32,
    scale: f32,
    fallback: D2D1_COLOR_F,
) -> D2D1_COLOR_F {
    visible_icon(icons, target, kind, display_dip, scale)
        .map(|image| color(image.accent[0], image.accent[1], image.accent[2]))
        .unwrap_or(fallback)
}

pub(crate) fn tile_base_from_accent(accent: D2D1_COLOR_F) -> D2D1_COLOR_F {
    mix_color(color(10, 18, 27), accent, 0.30)
}

pub(crate) const fn preview_item_count(index: usize) -> usize {
    6 + (index * 7) % 19
}
