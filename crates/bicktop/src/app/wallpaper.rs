use bicktop_core::background::PixelRect;
use bicktop_core::{BackgroundEffect, RunMode, Settings};

use crate::gfx::wallpaper::{
    DecodedWallpaper, WallpaperPanelSpec, WallpaperRuntime, WallpaperSource, WallpaperSourceConfig,
    WallpaperSourceKey, synthetic_scenic_desktop, wallpaper_source_for_settings,
};

use super::*;

use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_WALLPAPER_GENERATION: AtomicU64 = AtomicU64::new(1);

/// Cached premultiplied BGRA background. Transparent start materials retain
/// alpha so DirectComposition composites them over the live screen below.
#[derive(Clone, Debug)]
pub struct WallpaperBackground {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub underlay_pixels: Vec<u8>,
    pub liquid_glass_active: bool,
}

#[derive(Clone, Copy)]
pub(super) struct WallpaperViewport {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) origin_x: i32,
    pub(super) origin_y: i32,
    pub(super) scale: f32,
}

impl WallpaperViewport {
    pub(super) fn new(width: u32, height: u32, geometry: &UiGeometry, origin: (i32, i32)) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            origin_x: origin.0,
            origin_y: origin.1,
            scale: geometry.scale.max(0.75),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct WallpaperCacheKey {
    source: WallpaperSourceKey,
    width: u32,
    height: u32,
    origin_x: i32,
    origin_y: i32,
    scale_bits: u32,
    run_mode: RunMode,
    effect: BackgroundEffect,
    source_kind: bicktop_core::BackgroundSource,
    fit: bicktop_core::BackgroundFit,
    image: String,
    solid: [u8; 3],
    radius_bits: u32,
    transparency_bits: u32,
    blur_bits: u32,
    tint: [u8; 3],
    tint_opacity_bits: u32,
    glass: [u8; 3],
    glass_opacity_bits: u32,
    refraction_bits: u32,
    dim_bits: u32,
}

#[derive(Default)]
pub struct WallpaperCache {
    runtime: Option<WallpaperRuntime>,
    source: Option<WallpaperSource>,
    source_key: Option<WallpaperSourceKey>,
    source_config: Option<WallpaperSourceConfig>,
    decoded: Option<DecodedWallpaper>,
    key: Option<WallpaperCacheKey>,
    rendered: Option<WallpaperBackground>,
}

impl WallpaperCache {
    #[must_use]
    pub fn background(&self) -> Option<&WallpaperBackground> {
        self.rendered.as_ref()
    }

    pub fn clear_rendered(&mut self) {
        self.rendered = None;
        self.key = None;
    }

    #[must_use]
    pub const fn is_transitioning(&self) -> bool {
        false
    }

    pub const fn advance(&mut self, _delta_ms: u32) -> bool {
        false
    }

    pub(super) fn refresh_desktop(
        &mut self,
        viewport: WallpaperViewport,
        settings: &Settings,
        force_source: bool,
        _transition_duration_ms: u32,
    ) -> Result<bool, String> {
        let desktop_size =
            bicktop_core::PixelSize::new(viewport.width as f32, viewport.height as f32);
        let source_config = WallpaperSourceConfig::from(settings);
        let source = if force_source
            || self.source.is_none()
            || self.source_config.as_ref() != Some(&source_config)
        {
            self.source_config = Some(source_config);
            let source = wallpaper_source_for_settings(settings, desktop_size);
            if source.warning().is_some() {
                crate::logging::event("wallpaper.fallback", &[]);
            }
            source
        } else {
            self.source.clone().expect("cached wallpaper source")
        };
        let source_key = source.key();
        let runtime = self.runtime.get_or_insert_with_attempt()?;
        if self.source_key.as_ref() != Some(&source_key) || self.decoded.is_none() {
            self.decoded = Some(runtime.decode(&source)?);
            self.source_key = Some(source_key.clone());
        }
        let key = cache_key(source_key, viewport, settings);
        if self.key.as_ref() == Some(&key) && self.rendered.is_some() {
            self.source = Some(source);
            return Ok(false);
        }
        let downsampled = self
            .decoded
            .as_ref()
            .expect("decoded wallpaper")
            .downsample(2);
        let background = render_background(runtime, &downsampled, settings, viewport, 2)?;
        self.source = Some(source);
        self.key = Some(key);
        self.rendered = Some(background);
        Ok(true)
    }

    pub fn refresh_synthetic(
        &mut self,
        width: u32,
        height: u32,
        geometry: &UiGeometry,
        settings: &Settings,
        seed: u64,
    ) -> Result<WallpaperBackground, String> {
        let runtime = self.runtime.get_or_insert_with_attempt()?;
        let source = WallpaperSource::synthetic(seed, width.max(1), height.max(1));
        let decoded = runtime.decode(&source)?;
        let downsampled = decoded.downsample(2);
        render_background(
            runtime,
            &downsampled,
            settings,
            WallpaperViewport::new(width, height, geometry, (0, 0)),
            2,
        )
    }

    pub fn refresh_synthetic_scenic(
        &mut self,
        width: u32,
        height: u32,
        geometry: &UiGeometry,
        settings: &Settings,
    ) -> Result<WallpaperBackground, String> {
        let runtime = self.runtime.get_or_insert_with_attempt()?;
        let decoded = synthetic_scenic_desktop(width.max(1), height.max(1));
        let downsampled = decoded.downsample(2);
        render_background(
            runtime,
            &downsampled,
            settings,
            WallpaperViewport::new(width, height, geometry, (0, 0)),
            2,
        )
    }
}

trait WallpaperRuntimeExt {
    fn get_or_insert_with_attempt(&mut self) -> Result<&mut WallpaperRuntime, String>;
}

impl WallpaperRuntimeExt for Option<WallpaperRuntime> {
    fn get_or_insert_with_attempt(&mut self) -> Result<&mut WallpaperRuntime, String> {
        if self.is_none() {
            *self = Some(WallpaperRuntime::new()?);
        }
        Ok(self.as_mut().expect("wallpaper runtime initialized"))
    }
}

fn cache_key(
    source: WallpaperSourceKey,
    viewport: WallpaperViewport,
    settings: &Settings,
) -> WallpaperCacheKey {
    WallpaperCacheKey {
        source,
        width: viewport.width,
        height: viewport.height,
        origin_x: viewport.origin_x,
        origin_y: viewport.origin_y,
        scale_bits: viewport.scale.to_bits(),
        run_mode: settings.run_mode,
        effect: settings.background_effect,
        source_kind: settings.background_source,
        fit: settings.background_fit,
        image: settings.background_image_path.clone(),
        solid: settings.background_solid_color.channels(),
        radius_bits: settings.panel_radius_dip.to_bits(),
        transparency_bits: settings.background_transparency.to_bits(),
        blur_bits: settings.blur_sigma.to_bits(),
        tint: settings.tint_color.channels(),
        tint_opacity_bits: settings.tint_opacity.to_bits(),
        glass: settings.glass_tint_color.channels(),
        glass_opacity_bits: settings.glass_tint_opacity.to_bits(),
        refraction_bits: settings.refraction_strength.to_bits(),
        dim_bits: settings.wallpaper_brightness.to_bits(),
    }
}

fn render_background(
    runtime: &WallpaperRuntime,
    decoded: &DecodedWallpaper,
    settings: &Settings,
    viewport: WallpaperViewport,
    buffer_divisor: u32,
) -> Result<WallpaperBackground, String> {
    let divisor = buffer_divisor.max(1);
    let width = viewport.width.div_ceil(divisor).max(1);
    let height = viewport.height.div_ceil(divisor).max(1);
    let buffer_scale = viewport.scale / divisor as f32;
    let desktop = settings.run_mode == RunMode::Desktop;
    let effect = if desktop {
        BackgroundEffect::Custom
    } else {
        settings.background_effect
    };
    let radius_dip = match effect {
        BackgroundEffect::Custom if desktop => 0.0,
        BackgroundEffect::Custom if settings.start_fullscreen => 0.0,
        BackgroundEffect::Custom | BackgroundEffect::Acrylic => settings.panel_radius_dip,
        BackgroundEffect::Liquid => bicktop_core::DEFAULT_LIQUID_GLASS_RADIUS_DIP,
    };
    let radius = radius_dip * buffer_scale;
    let (sigma, tint, tint_opacity) = match effect {
        BackgroundEffect::Custom => (
            0.0,
            bicktop_core::RgbColor::new(0, 0, 0),
            settings.wallpaper_brightness.abs().clamp(0.0, 0.8),
        ),
        BackgroundEffect::Acrylic => (
            settings.blur_sigma,
            settings.tint_color,
            (1.0 - settings.background_transparency).clamp(0.1, 0.9),
        ),
        BackgroundEffect::Liquid => (8.0, settings.glass_tint_color, settings.glass_tint_opacity),
    };
    let underlay_origin_x = viewport.origin_x.div_euclid(divisor as i32);
    let underlay_origin_y = viewport.origin_y.div_euclid(divisor as i32);
    let underlay_pixels =
        decoded.cropped_viewport_bgra(underlay_origin_x, underlay_origin_y, width, height);
    let mut pixels = runtime.render_panel(
        decoded,
        settings,
        PixelRect::new(
            underlay_origin_x as f32,
            underlay_origin_y as f32,
            width as f32,
            height as f32,
        ),
        WallpaperPanelSpec {
            sigma,
            pixel_scale: buffer_scale,
            tint,
            tint_opacity,
            seed: 0x5633_0001,
            radius,
            refraction_strength: settings.refraction_strength,
        },
    )?;
    let interior_opacity = if effect == BackgroundEffect::Acrylic && !desktop {
        (1.0 - settings.background_transparency).clamp(0.1, 0.9)
    } else {
        1.0
    };
    // The physical-glass reference and D3D11 shader already return
    // premultiplied pixels with rounded coverage. Applying that mask again
    // would square the edge alpha and darken the antialiased boundary.
    if effect != BackgroundEffect::Liquid {
        apply_rounded_alpha(&mut pixels, width, height, radius, interior_opacity)?;
    }
    Ok(WallpaperBackground {
        generation: NEXT_WALLPAPER_GENERATION.fetch_add(1, Ordering::Relaxed),
        width,
        height,
        pixels,
        underlay_pixels,
        liquid_glass_active: effect == BackgroundEffect::Liquid && !runtime.liquid_fallback(),
    })
}

fn apply_rounded_alpha(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    radius: f32,
    interior_opacity: f32,
) -> Result<(), String> {
    let expected = width as usize * height as usize * 4;
    if pixels.len() != expected {
        return Err(format!(
            "背景像素长度无效：{}，应为 {expected}",
            pixels.len()
        ));
    }
    let radius = radius.clamp(0.0, width.min(height) as f32 * 0.5);
    let half = (width as f32 * 0.5, height as f32 * 0.5);
    let interior_opacity = interior_opacity.clamp(0.0, 1.0);
    for y in 0..height {
        for x in 0..width {
            let coverage = if radius <= 0.0 {
                1.0
            } else {
                let px = x as f32 + 0.5 - half.0;
                let py = y as f32 + 0.5 - half.1;
                let qx = px.abs() - (half.0 - radius);
                let qy = py.abs() - (half.1 - radius);
                let distance = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                (0.5 - distance).clamp(0.0, 1.0)
            };
            let alpha = (coverage * interior_opacity * 255.0).round() as u8;
            let index = (y as usize * width as usize + x as usize) * 4;
            for channel in &mut pixels[index..index + 3] {
                *channel = ((u16::from(*channel) * u16::from(alpha) + 127) / 255) as u8;
            }
            pixels[index + 3] = alpha;
        }
    }
    Ok(())
}

impl App {
    pub fn refresh_background(&mut self, force_source: bool) -> bool {
        if self.uses_system_material() {
            // Acrylic and liquid glass are composed by Windows from the live
            // host backdrop. The application must not retain or decode an
            // image source in these modes; the UI frame contains only the
            // translucent material and controls.
            self.wallpaper.clear_rendered();
            return true;
        }
        self.refresh_wallpaper(force_source)
    }

    #[must_use]
    pub const fn uses_system_material(&self) -> bool {
        uses_system_material(self.run_mode, self.settings.background_effect)
    }

    pub fn refresh_wallpaper(&mut self, force_source: bool) -> bool {
        let geometry = self.geometry();
        let duration = self.scaled_animation_duration(300);
        let origin = client_origin_on_screen(self.hwnd).map_or((0, 0), |(x, y)| {
            if self.run_mode == bicktop_core::RunMode::Start {
                (
                    x + self.start_frame_margins_px.0,
                    y + self.start_frame_margins_px.1,
                )
            } else {
                (x, y)
            }
        });
        let viewport = WallpaperViewport::new(
            self.width.max(1) as u32,
            self.height.max(1) as u32,
            &geometry,
            origin,
        );
        match self
            .wallpaper
            .refresh_desktop(viewport, &self.settings, force_source, duration)
        {
            Ok(changed) => changed,
            Err(error) => {
                crate::logging::event("wallpaper.unavailable", &[("error", 1)]);
                let _ = error;
                false
            }
        }
    }
}

const fn uses_system_material(run_mode: RunMode, effect: BackgroundEffect) -> bool {
    matches!(run_mode, RunMode::Start) && !matches!(effect, BackgroundEffect::Custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_materials_never_consult_a_custom_image() {
        assert!(uses_system_material(
            RunMode::Start,
            BackgroundEffect::Acrylic
        ));
        assert!(uses_system_material(
            RunMode::Start,
            BackgroundEffect::Liquid
        ));
        assert!(!uses_system_material(
            RunMode::Start,
            BackgroundEffect::Custom
        ));
        assert!(!uses_system_material(
            RunMode::Desktop,
            BackgroundEffect::Acrylic
        ));
    }
}
