//! Stackable Liquid Glass optical filter pipeline, corner masks, and tone curves.

use serde::{Deserialize, Serialize};

use crate::settings::{
    DEFAULT_GLASS_BEVEL_DIP, DEFAULT_GLASS_BLUR_SIGMA, DEFAULT_GLASS_DISPERSION,
    DEFAULT_GLASS_GLARE_INTENSITY, DEFAULT_GLASS_TINT_COLOR, DEFAULT_GLASS_TINT_OPACITY,
    DEFAULT_LIQUID_GLASS_RADIUS_DIP, DEFAULT_REFRACTION_STRENGTH, GLASS_BEVEL_DIP_LIMITS,
    GLASS_BLUR_SIGMA_LIMITS, GLASS_DISPERSION_LIMITS, GLASS_GLARE_INTENSITY_LIMITS,
    GLASS_TINT_OPACITY_LIMITS, LIQUID_GLASS_RADIUS_LIMITS, REFRACTION_STRENGTH_LIMITS, RgbColor,
    parse_hex_color,
};

pub const MAX_GLASS_FILTER_LAYERS: usize = 7;
pub const DEFAULT_IDENTITY_CURVE: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// Corner geometry mask for the Liquid Glass backplate window.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WindowCornerMask {
    Sharp,
    Rounded,
    #[default]
    Squircle,
    Chamfer,
}

impl WindowCornerMask {
    pub const ALL: [Self; 4] = [Self::Sharp, Self::Rounded, Self::Squircle, Self::Chamfer];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sharp => "无圆角",
            Self::Rounded => "常规圆角",
            Self::Squircle => "自然圆角",
            Self::Chamfer => "斜切",
        }
    }

    #[must_use]
    pub const fn shader_code(self) -> f32 {
        match self {
            Self::Sharp => 0.0,
            Self::Rounded => 1.0,
            Self::Squircle => 2.0,
            Self::Chamfer => 3.0,
        }
    }
}

/// Top-level filter categories shown in the Filter Axis studio bottom bar.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GlassFilterCategory {
    #[default]
    Mask,
    Comprehensive,
    Basic,
    Optical,
    Volumetric,
    Custom,
}

impl GlassFilterCategory {
    pub const ALL: [Self; 6] = [
        Self::Mask,
        Self::Comprehensive,
        Self::Basic,
        Self::Optical,
        Self::Volumetric,
        Self::Custom,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mask => "遮罩",
            Self::Comprehensive => "综合",
            Self::Basic => "基础",
            Self::Optical => "光学",
            Self::Volumetric => "体积",
            Self::Custom => "自定义",
        }
    }

    #[must_use]
    pub fn kinds(self) -> &'static [GlassFilterKind] {
        match self {
            Self::Mask => &[GlassFilterKind::ShapeMask, GlassFilterKind::EdgeBevel],
            Self::Comprehensive => &[
                GlassFilterKind::LookVintage,
                GlassFilterKind::LookBlueHour,
                GlassFilterKind::LookRoseViolet,
                GlassFilterKind::LookWarmGold,
                GlassFilterKind::LookMonoFilm,
                GlassFilterKind::LookTealCinema,
            ],
            Self::Basic => &[
                GlassFilterKind::Tint,
                GlassFilterKind::Dimming,
                GlassFilterKind::ScreenBright,
                GlassFilterKind::ColorBalance,
            ],
            Self::Optical => &[
                GlassFilterKind::FrostedBlur,
                GlassFilterKind::MistHaze,
                GlassFilterKind::MicroScratch,
                GlassFilterKind::GlareHighlight,
            ],
            Self::Volumetric => &[
                GlassFilterKind::OpticalMosaic,
                GlassFilterKind::PebbleRipple,
                GlassFilterKind::MacroLens,
            ],
            Self::Custom => &[GlassFilterKind::ToneCurve],
        }
    }
}

/// All 20 stackable Liquid Glass optical filter kinds.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GlassFilterKind {
    // Mask
    ShapeMask,
    EdgeBevel,
    // Comprehensive (iOS-style looks)
    LookVintage,
    LookBlueHour,
    LookRoseViolet,
    LookWarmGold,
    LookMonoFilm,
    LookTealCinema,
    // Basic
    Tint,
    Dimming,
    ScreenBright,
    ColorBalance,
    // Optical
    FrostedBlur,
    MistHaze,
    MicroScratch,
    GlareHighlight,
    // Volumetric (refraction-affecting)
    OpticalMosaic,
    PebbleRipple,
    MacroLens,
    // Custom
    ToneCurve,
}

impl GlassFilterKind {
    pub const ALL: [Self; 20] = [
        Self::ShapeMask,
        Self::EdgeBevel,
        Self::LookVintage,
        Self::LookBlueHour,
        Self::LookRoseViolet,
        Self::LookWarmGold,
        Self::LookMonoFilm,
        Self::LookTealCinema,
        Self::Tint,
        Self::Dimming,
        Self::ScreenBright,
        Self::ColorBalance,
        Self::FrostedBlur,
        Self::MistHaze,
        Self::MicroScratch,
        Self::GlareHighlight,
        Self::OpticalMosaic,
        Self::PebbleRipple,
        Self::MacroLens,
        Self::ToneCurve,
    ];

    #[must_use]
    pub const fn category(self) -> GlassFilterCategory {
        match self {
            Self::ShapeMask | Self::EdgeBevel => GlassFilterCategory::Mask,
            Self::LookVintage
            | Self::LookBlueHour
            | Self::LookRoseViolet
            | Self::LookWarmGold
            | Self::LookMonoFilm
            | Self::LookTealCinema => GlassFilterCategory::Comprehensive,
            Self::Tint | Self::Dimming | Self::ScreenBright | Self::ColorBalance => {
                GlassFilterCategory::Basic
            }
            Self::FrostedBlur | Self::MistHaze | Self::MicroScratch | Self::GlareHighlight => {
                GlassFilterCategory::Optical
            }
            Self::OpticalMosaic | Self::PebbleRipple | Self::MacroLens => {
                GlassFilterCategory::Volumetric
            }
            Self::ToneCurve => GlassFilterCategory::Custom,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ShapeMask => "窗口遮罩",
            Self::EdgeBevel => "边缘折射",
            Self::LookVintage => "复古",
            Self::LookBlueHour => "蓝调",
            Self::LookRoseViolet => "粉紫",
            Self::LookWarmGold => "暖金",
            Self::LookMonoFilm => "胶片黑白",
            Self::LookTealCinema => "青橙电影",
            Self::Tint => "色调",
            Self::Dimming => "遮光",
            Self::ScreenBright => "滤色",
            Self::ColorBalance => "饱和与对比",
            Self::FrostedBlur => "磨砂",
            Self::MistHaze => "雾面",
            Self::MicroScratch => "刮痕",
            Self::GlareHighlight => "高光",
            Self::OpticalMosaic => "光学马赛克",
            Self::PebbleRipple => "鹅卵石纹路",
            Self::MacroLens => "凹凸透镜",
            Self::ToneCurve => "调色曲线",
        }
    }

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ShapeMask => "遮罩",
            Self::EdgeBevel => "折射",
            Self::LookVintage => "复古",
            Self::LookBlueHour => "蓝调",
            Self::LookRoseViolet => "粉紫",
            Self::LookWarmGold => "暖金",
            Self::LookMonoFilm => "黑白",
            Self::LookTealCinema => "青橙",
            Self::Tint => "色调",
            Self::Dimming => "遮光",
            Self::ScreenBright => "滤色",
            Self::ColorBalance => "调色",
            Self::FrostedBlur => "磨砂",
            Self::MistHaze => "雾面",
            Self::MicroScratch => "刮痕",
            Self::GlareHighlight => "高光",
            Self::OpticalMosaic => "马赛克",
            Self::PebbleRipple => "纹路",
            Self::MacroLens => "透镜",
            Self::ToneCurve => "曲线",
        }
    }

    #[must_use]
    pub const fn accent_rgb(self) -> [u8; 3] {
        match self.category() {
            GlassFilterCategory::Mask => [0x4C, 0xC2, 0xFF],
            GlassFilterCategory::Comprehensive => [0xC5, 0x8A, 0xF9],
            GlassFilterCategory::Basic => [0x6C, 0xCB, 0x5F],
            GlassFilterCategory::Optical => [0xA8, 0xD8, 0xEA],
            GlassFilterCategory::Volumetric => [0xFF, 0xB9, 0x00],
            GlassFilterCategory::Custom => [0xFF, 0x7A, 0x90],
        }
    }

    #[must_use]
    pub const fn intensity_limits(self) -> (f32, f32) {
        match self {
            Self::GlareHighlight => GLASS_GLARE_INTENSITY_LIMITS,
            Self::LookVintage
            | Self::LookBlueHour
            | Self::LookRoseViolet
            | Self::LookWarmGold
            | Self::LookMonoFilm
            | Self::LookTealCinema
            | Self::FrostedBlur
            | Self::EdgeBevel => (0.0, 1.5),
            Self::ColorBalance => (0.0, 2.0),
            _ => (0.0, 1.0),
        }
    }

    /// Returns `true` for structural or volumetric filters where only one
    /// instance may sit on the optical bench at a time.
    #[must_use]
    pub const fn is_unique(self) -> bool {
        matches!(
            self,
            Self::ShapeMask
                | Self::EdgeBevel
                | Self::GlareHighlight
                | Self::ScreenBright
                | Self::MicroScratch
                | Self::OpticalMosaic
                | Self::PebbleRipple
                | Self::MacroLens
                | Self::ToneCurve
        )
    }

    #[must_use]
    pub const fn is_singleton_preferred(self) -> bool {
        self.is_unique()
    }
}

/// One configurable layer placed on the optical Filter Axis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassFilterLayer {
    pub kind: GlassFilterKind,
    pub enabled: bool,
    pub intensity: f32,
    pub color: RgbColor,
    pub param1: f32,
    pub param2: f32,
    pub param3: f32,
    pub mask_style: WindowCornerMask,
    pub curve_master: [f32; 5],
    pub curve_r: [f32; 5],
    pub curve_g: [f32; 5],
    pub curve_b: [f32; 5],
}

impl Default for GlassFilterLayer {
    fn default() -> Self {
        Self::default_for(GlassFilterKind::Tint)
    }
}

impl GlassFilterLayer {
    #[must_use]
    pub fn default_for(kind: GlassFilterKind) -> Self {
        let default_tint =
            parse_hex_color(DEFAULT_GLASS_TINT_COLOR).unwrap_or(RgbColor::new(0xBF, 0xE6, 0xFF));
        let mut layer = Self {
            kind,
            enabled: true,
            intensity: 1.0,
            color: default_tint,
            param1: 0.0,
            param2: 0.0,
            param3: 0.0,
            mask_style: WindowCornerMask::Squircle,
            curve_master: DEFAULT_IDENTITY_CURVE,
            curve_r: DEFAULT_IDENTITY_CURVE,
            curve_g: DEFAULT_IDENTITY_CURVE,
            curve_b: DEFAULT_IDENTITY_CURVE,
        };
        match kind {
            GlassFilterKind::ShapeMask => {
                layer.intensity = 1.0;
                layer.mask_style = WindowCornerMask::Squircle;
                layer.param1 = DEFAULT_LIQUID_GLASS_RADIUS_DIP;
            }
            GlassFilterKind::EdgeBevel => {
                layer.intensity = 1.0;
                layer.param1 = DEFAULT_GLASS_BEVEL_DIP;
                layer.param2 = DEFAULT_REFRACTION_STRENGTH;
                layer.param3 = DEFAULT_GLASS_DISPERSION;
            }
            GlassFilterKind::LookVintage
            | GlassFilterKind::LookBlueHour
            | GlassFilterKind::LookRoseViolet
            | GlassFilterKind::LookWarmGold
            | GlassFilterKind::LookMonoFilm
            | GlassFilterKind::LookTealCinema => {
                layer.intensity = 0.72;
            }
            GlassFilterKind::Tint => {
                layer.color = default_tint;
                layer.intensity = DEFAULT_GLASS_TINT_OPACITY;
            }
            GlassFilterKind::Dimming => {
                layer.intensity = 0.25;
                layer.param1 = 0.35; // vignette
            }
            GlassFilterKind::ScreenBright => {
                // Selective color removal ("滤色"): desaturates the target hue to grayscale.
                layer.color = RgbColor::new(0x2E, 0x90, 0xFF);
                layer.intensity = 0.85;
                layer.param1 = 0.22; // hue tolerance (0.08..=0.50)
            }
            GlassFilterKind::ColorBalance => {
                layer.intensity = 1.0;
                layer.param1 = 1.12; // saturation
                layer.param2 = 1.05; // contrast
                layer.param3 = 0.0; // temperature (-1..1)
            }
            GlassFilterKind::FrostedBlur => {
                layer.intensity = 1.0;
                layer.param1 = DEFAULT_GLASS_BLUR_SIGMA;
            }
            GlassFilterKind::MistHaze => {
                layer.intensity = 0.35;
                layer.param1 = 0.35; // grain / softness
            }
            GlassFilterKind::MicroScratch => {
                layer.intensity = 0.30;
                layer.param1 = 1.0; // density
                layer.param2 = 28.0; // angle deg
            }
            GlassFilterKind::GlareHighlight => {
                layer.intensity = DEFAULT_GLASS_GLARE_INTENSITY;
            }
            GlassFilterKind::OpticalMosaic => {
                layer.intensity = 0.85;
                layer.param1 = 36.0; // cell size dip
                layer.param2 = 0.24; // cell bevel ratio
                layer.param3 = 0.90; // refraction
            }
            GlassFilterKind::PebbleRipple => {
                layer.intensity = 0.80;
                layer.param1 = 96.0; // scale dip
                layer.param2 = 0.80; // depth
                layer.param3 = 0.65; // smoothness
            }
            GlassFilterKind::MacroLens => {
                layer.intensity = 0.85;
                layer.param1 = 0.75; // curvature (-1.5 concave .. +1.5 convex)
                layer.param2 = 0.0; // optical center X (-1.0 .. +1.0)
                layer.param3 = 0.0; // optical center Y (-1.0 .. +1.0)
            }
            GlassFilterKind::ToneCurve => {
                layer.intensity = 1.0;
                layer.curve_master = [0.0, 0.22, 0.50, 0.78, 1.0];
            }
        }
        layer
    }

    pub fn sanitize(&mut self) {
        let limits = self.kind.intensity_limits();
        self.intensity = sanitize_range(self.intensity, 1.0, limits);
        match self.kind {
            GlassFilterKind::ShapeMask => {
                self.param1 = sanitize_range(
                    self.param1,
                    DEFAULT_LIQUID_GLASS_RADIUS_DIP,
                    LIQUID_GLASS_RADIUS_LIMITS,
                );
            }
            GlassFilterKind::EdgeBevel => {
                self.param1 =
                    sanitize_range(self.param1, DEFAULT_GLASS_BEVEL_DIP, GLASS_BEVEL_DIP_LIMITS);
                self.param2 = sanitize_range(
                    self.param2,
                    DEFAULT_REFRACTION_STRENGTH,
                    REFRACTION_STRENGTH_LIMITS,
                );
                self.param3 = sanitize_range(
                    self.param3,
                    DEFAULT_GLASS_DISPERSION,
                    GLASS_DISPERSION_LIMITS,
                );
            }
            GlassFilterKind::Dimming => {
                self.param1 = sanitize_range(self.param1, 0.35, (0.0, 1.0));
            }
            GlassFilterKind::ScreenBright => {
                self.param1 = sanitize_range(self.param1, 0.22, (0.08, 0.50));
            }
            GlassFilterKind::ColorBalance => {
                self.param1 = sanitize_range(self.param1, 1.0, (0.0, 2.0));
                self.param2 = sanitize_range(self.param2, 1.0, (0.2, 2.5));
                self.param3 = sanitize_range(self.param3, 0.0, (-1.0, 1.0));
            }
            GlassFilterKind::FrostedBlur => {
                self.param1 = sanitize_range(
                    self.param1,
                    DEFAULT_GLASS_BLUR_SIGMA,
                    GLASS_BLUR_SIGMA_LIMITS,
                );
            }
            GlassFilterKind::MistHaze => {
                self.param1 = sanitize_range(self.param1, 0.35, (0.0, 1.0));
            }
            GlassFilterKind::MicroScratch => {
                self.param1 = sanitize_range(self.param1, 1.0, (0.2, 2.5));
                self.param2 = sanitize_range(self.param2, 28.0, (0.0, 180.0));
            }
            GlassFilterKind::OpticalMosaic => {
                self.param1 = sanitize_range(self.param1, 36.0, (12.0, 120.0));
                self.param2 = sanitize_range(self.param2, 0.24, (0.05, 0.50));
                self.param3 = sanitize_range(self.param3, 0.90, (0.0, 2.5));
            }
            GlassFilterKind::PebbleRipple => {
                self.param1 = sanitize_range(self.param1, 96.0, (24.0, 240.0));
                self.param2 = sanitize_range(self.param2, 0.80, (0.0, 2.5));
                self.param3 = sanitize_range(self.param3, 0.65, (0.0, 1.0));
            }
            GlassFilterKind::MacroLens => {
                self.param1 = sanitize_range(self.param1, 0.75, (-1.5, 1.5));
                self.param2 = sanitize_range(self.param2, 0.0, (-1.0, 1.0));
                self.param3 = sanitize_range(self.param3, 0.0, (-1.0, 1.0));
            }
            _ => {}
        }
        for c in [
            &mut self.curve_master,
            &mut self.curve_r,
            &mut self.curve_g,
            &mut self.curve_b,
        ] {
            for (idx, val) in c.iter_mut().enumerate() {
                *val = sanitize_range(*val, DEFAULT_IDENTITY_CURVE[idx], (0.0, 1.0));
            }
        }
    }
}

/// Ordered optical filter stack rendered along the ray from Background → Eye.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlassFilterStack {
    pub layers: Vec<GlassFilterLayer>,
}

impl GlassFilterStack {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    #[must_use]
    pub fn contains_kind(&self, kind: GlassFilterKind) -> bool {
        self.layers.iter().any(|l| l.kind == kind)
    }

    /// Builds a baseline filter stack matching legacy flat Liquid Glass settings.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn from_legacy_params(
        corner_mask: WindowCornerMask,
        corner_radius_dip: f32,
        bevel_dip: f32,
        refraction: f32,
        dispersion: f32,
        blur_sigma: f32,
        glare_intensity: f32,
        tint_color: RgbColor,
        tint_opacity: f32,
    ) -> Self {
        let mut mask = GlassFilterLayer::default_for(GlassFilterKind::ShapeMask);
        mask.mask_style = corner_mask;
        mask.param1 = corner_radius_dip;

        let mut bevel = GlassFilterLayer::default_for(GlassFilterKind::EdgeBevel);
        bevel.param1 = bevel_dip;
        bevel.param2 = refraction;
        bevel.param3 = dispersion;

        let mut blur = GlassFilterLayer::default_for(GlassFilterKind::FrostedBlur);
        blur.param1 = blur_sigma;

        let mut tint = GlassFilterLayer::default_for(GlassFilterKind::Tint);
        tint.color = tint_color;
        tint.intensity =
            tint_opacity.clamp(GLASS_TINT_OPACITY_LIMITS.0, GLASS_TINT_OPACITY_LIMITS.1);

        let mut glare = GlassFilterLayer::default_for(GlassFilterKind::GlareHighlight);
        glare.intensity = glare_intensity;

        let mut stack = Self {
            layers: vec![mask, bevel, blur, tint, glare],
        };
        stack.sanitize();
        stack
    }

    pub fn sanitize(&mut self) {
        let mut seen_unique = Vec::new();
        self.layers.retain(|layer| {
            if layer.kind.is_unique() {
                if seen_unique.contains(&layer.kind) {
                    return false;
                }
                seen_unique.push(layer.kind);
            }
            true
        });
        if self.layers.len() > MAX_GLASS_FILTER_LAYERS {
            self.layers.truncate(MAX_GLASS_FILTER_LAYERS);
        }
        for layer in &mut self.layers {
            layer.sanitize();
        }
    }

    #[must_use]
    pub fn summary_label(&self) -> String {
        let active: Vec<&str> = self
            .layers
            .iter()
            .filter(|l| l.enabled)
            .map(|l| l.kind.short_label())
            .collect();
        if active.is_empty() {
            return "无启用滤镜（直通背景）".to_owned();
        }
        let preview = if active.len() <= 5 {
            active.join(" · ")
        } else {
            format!("{} 等 {} 项", active[..5].join(" · "), active.len())
        };
        format!(
            "已启用 {}/{} 层：{}",
            active.len(),
            self.layers.len(),
            preview
        )
    }

    #[must_use]
    pub fn effective_corner_mask(&self) -> (WindowCornerMask, f32) {
        for layer in self.layers.iter().rev() {
            if layer.enabled && layer.kind == GlassFilterKind::ShapeMask {
                let radius = if layer.mask_style == WindowCornerMask::Sharp {
                    0.0
                } else {
                    layer.param1
                };
                return (layer.mask_style, radius);
            }
        }
        (WindowCornerMask::Squircle, 0.0)
    }

    /// Compiles the ordered stack into flat GPU-ready parameters scaled by DPI.
    #[must_use]
    pub fn compile(&self, scale: f32) -> CompiledGlassFilters {
        let s = scale.max(0.5);
        let mut out = CompiledGlassFilters::default();
        let mut has_shape_mask = false;
        let mut has_bevel = false;
        let mut has_glare = false;

        for layer in &self.layers {
            if !layer.enabled {
                continue;
            }
            match layer.kind {
                GlassFilterKind::ShapeMask => {
                    has_shape_mask = true;
                    out.corner_mask = layer.mask_style;
                    out.corner_radius_px = if layer.mask_style == WindowCornerMask::Sharp {
                        0.0
                    } else {
                        layer.param1.max(0.0) * s
                    };
                }
                GlassFilterKind::EdgeBevel => {
                    has_bevel = true;
                    let k = layer.intensity.max(0.0);
                    out.bevel_px = layer.param1.max(4.0) * s;
                    out.refraction = (layer.param2 * k).max(0.0);
                    out.dispersion = (layer.param3 * k).max(0.0);
                }
                GlassFilterKind::LookVintage => out.look_weights_1[0] += layer.intensity,
                GlassFilterKind::LookBlueHour => out.look_weights_1[1] += layer.intensity,
                GlassFilterKind::LookRoseViolet => out.look_weights_1[2] += layer.intensity,
                GlassFilterKind::LookWarmGold => out.look_weights_1[3] += layer.intensity,
                GlassFilterKind::LookMonoFilm => out.look_weights_2[0] += layer.intensity,
                GlassFilterKind::LookTealCinema => out.look_weights_2[1] += layer.intensity,
                GlassFilterKind::Tint => {
                    let a = layer.intensity.clamp(0.0, 1.0);
                    let rgb = rgb_norm(layer.color);
                    let total = (out.tint_opacity + a * (1.0 - out.tint_opacity)).clamp(0.0, 1.0);
                    if total > 1e-4 {
                        let w = a / total;
                        for c in 0..3 {
                            out.tint_rgb[c] = out.tint_rgb[c] * (1.0 - w) + rgb[c] * w;
                        }
                    }
                    out.tint_opacity = total;
                }
                GlassFilterKind::Dimming => {
                    out.dimming =
                        (out.dimming + layer.intensity * (1.0 - out.dimming)).clamp(0.0, 1.0);
                    out.vignette = (out.vignette + layer.param1 * layer.intensity).clamp(0.0, 1.0);
                }
                GlassFilterKind::ScreenBright => {
                    let a = layer.intensity.clamp(0.0, 1.0);
                    let rgb = rgb_norm(layer.color);
                    let total =
                        (out.screen_opacity + a * (1.0 - out.screen_opacity)).clamp(0.0, 1.0);
                    if total > 1e-4 {
                        let w = a / total;
                        for c in 0..3 {
                            out.screen_rgb[c] = out.screen_rgb[c] * (1.0 - w) + rgb[c] * w;
                        }
                    }
                    out.screen_opacity = total;
                    out.screen_tolerance = layer.param1.clamp(0.08, 0.50);
                }
                GlassFilterKind::ColorBalance => {
                    let k = layer.intensity.clamp(0.0, 2.0);
                    out.saturation *= 1.0 + (layer.param1 - 1.0) * k;
                    out.contrast *= 1.0 + (layer.param2 - 1.0) * k;
                    out.temperature = (out.temperature + layer.param3 * k).clamp(-1.5, 1.5);
                }
                GlassFilterKind::FrostedBlur => {
                    out.blur_sigma_px = (out.blur_sigma_px
                        + layer.param1.max(0.0) * layer.intensity.max(0.0) * s)
                        .min(64.0 * s);
                }
                GlassFilterKind::MistHaze => {
                    out.mist_amount = (out.mist_amount + layer.intensity * (1.0 - out.mist_amount))
                        .clamp(0.0, 1.0);
                    out.mist_softness = out.mist_softness.max(layer.param1.clamp(0.0, 1.0));
                }
                GlassFilterKind::MicroScratch => {
                    out.scratch_amount = (out.scratch_amount + layer.intensity).clamp(0.0, 1.0);
                    out.scratch_density = layer.param1.clamp(0.2, 2.5);
                    out.scratch_angle_rad = layer.param2.to_radians();
                }
                GlassFilterKind::GlareHighlight => {
                    has_glare = true;
                    out.glare_intensity = layer.intensity.clamp(0.0, 3.0);
                }
                GlassFilterKind::OpticalMosaic => {
                    out.mosaic_strength = (out.mosaic_strength + layer.intensity).clamp(0.0, 1.0);
                    out.mosaic_cell_px = (layer.param1.clamp(12.0, 120.0) * s).max(12.0);
                    out.mosaic_bevel_ratio = layer.param2.clamp(0.05, 0.50);
                    out.mosaic_refraction = layer.param3.clamp(0.0, 2.5);
                }
                GlassFilterKind::PebbleRipple => {
                    out.pebble_strength = (out.pebble_strength + layer.intensity).clamp(0.0, 1.0);
                    out.pebble_scale_px = (layer.param1.clamp(24.0, 240.0) * s).max(20.0);
                    out.pebble_depth = layer.param2.clamp(0.0, 2.5);
                    out.pebble_smoothness = layer.param3.clamp(0.0, 1.0);
                }
                GlassFilterKind::MacroLens => {
                    out.lens_strength = (out.lens_strength + layer.intensity).clamp(0.0, 1.0);
                    out.lens_curvature = layer.param1.clamp(-1.5, 1.5);
                    out.lens_center_x = layer.param2.clamp(-1.0, 1.0);
                    out.lens_center_y = layer.param3.clamp(-1.0, 1.0);
                }
                GlassFilterKind::ToneCurve => {
                    out.curve_active = layer.intensity.clamp(0.0, 1.0);
                    out.curve_master = layer.curve_master;
                    out.curve_r = layer.curve_r;
                    out.curve_g = layer.curve_g;
                    out.curve_b = layer.curve_b;
                }
            }
        }

        if !has_shape_mask {
            out.corner_mask = WindowCornerMask::Sharp;
            out.corner_radius_px = 0.0;
        }
        if !has_bevel {
            out.bevel_px = 4.0 * s;
            out.refraction = 0.0;
            out.dispersion = 0.0;
        }
        if !has_glare {
            out.glare_intensity = 0.0;
        }
        out.saturation = out.saturation.clamp(0.0, 3.0);
        out.contrast = out.contrast.clamp(0.2, 3.0);
        out.look_weights_1 = out.look_weights_1.map(|w| w.clamp(0.0, 1.5));
        out.look_weights_2 = out.look_weights_2.map(|w| w.clamp(0.0, 1.5));
        out
    }
}

/// Flat GPU-ready compiled filter pipeline state packed directly into `GlassParamsCbuf`.
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledGlassFilters {
    pub corner_mask: WindowCornerMask,
    pub corner_radius_px: f32,
    pub bevel_px: f32,
    pub refraction: f32,
    pub dispersion: f32,
    pub blur_sigma_px: f32,
    pub glare_intensity: f32,
    pub tint_rgb: [f32; 3],
    pub tint_opacity: f32,
    pub dimming: f32,
    pub vignette: f32,
    pub screen_rgb: [f32; 3],
    pub screen_opacity: f32,
    pub screen_tolerance: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub temperature: f32,
    pub mist_amount: f32,
    pub mist_softness: f32,
    pub scratch_amount: f32,
    pub scratch_density: f32,
    pub scratch_angle_rad: f32,
    /// `[vintage, blue_hour, rose_violet, warm_gold]`
    pub look_weights_1: [f32; 4],
    /// `[mono_film, teal_cinema, reserved, reserved]`
    pub look_weights_2: [f32; 4],
    pub mosaic_strength: f32,
    pub mosaic_cell_px: f32,
    pub mosaic_bevel_ratio: f32,
    pub mosaic_refraction: f32,
    pub pebble_strength: f32,
    pub pebble_scale_px: f32,
    pub pebble_depth: f32,
    pub pebble_smoothness: f32,
    pub lens_strength: f32,
    pub lens_curvature: f32,
    pub lens_center_x: f32,
    pub lens_center_y: f32,
    pub curve_active: f32,
    pub curve_master: [f32; 5],
    pub curve_r: [f32; 5],
    pub curve_g: [f32; 5],
    pub curve_b: [f32; 5],
}

impl Default for CompiledGlassFilters {
    fn default() -> Self {
        Self {
            corner_mask: WindowCornerMask::Squircle,
            corner_radius_px: 0.0,
            bevel_px: 24.0,
            refraction: 0.0,
            dispersion: 0.0,
            blur_sigma_px: 0.0,
            glare_intensity: 0.0,
            tint_rgb: [0.75, 0.90, 1.0],
            tint_opacity: 0.0,
            dimming: 0.0,
            vignette: 0.0,
            screen_rgb: [0x2E as f32 / 255.0, 0x90 as f32 / 255.0, 1.0],
            screen_opacity: 0.0,
            screen_tolerance: 0.22,
            saturation: 1.0,
            contrast: 1.0,
            temperature: 0.0,
            mist_amount: 0.0,
            mist_softness: 0.35,
            scratch_amount: 0.0,
            scratch_density: 1.0,
            scratch_angle_rad: 28.0_f32.to_radians(),
            look_weights_1: [0.0; 4],
            look_weights_2: [0.0; 4],
            mosaic_strength: 0.0,
            mosaic_cell_px: 36.0,
            mosaic_bevel_ratio: 0.24,
            mosaic_refraction: 0.90,
            pebble_strength: 0.0,
            pebble_scale_px: 96.0,
            pebble_depth: 0.80,
            pebble_smoothness: 0.65,
            lens_strength: 0.0,
            lens_curvature: 0.75,
            lens_center_x: 0.0,
            lens_center_y: 0.0,
            curve_active: 0.0,
            curve_master: DEFAULT_IDENTITY_CURVE,
            curve_r: DEFAULT_IDENTITY_CURVE,
            curve_g: DEFAULT_IDENTITY_CURVE,
            curve_b: DEFAULT_IDENTITY_CURVE,
        }
    }
}

fn sanitize_range(value: f32, default: f32, limits: (f32, f32)) -> f32 {
    if value.is_finite() {
        value.clamp(limits.0, limits.1)
    } else {
        default
    }
}

fn rgb_norm(c: RgbColor) -> [f32; 3] {
    [
        f32::from(c.r) / 255.0,
        f32::from(c.g) / 255.0,
        f32::from(c.b) / 255.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_stack_compiles_with_dpi_scaling() {
        let stack = GlassFilterStack::from_legacy_params(
            WindowCornerMask::Squircle,
            16.0,
            24.0,
            1.5,
            0.9,
            4.0,
            0.8,
            RgbColor::new(0x10, 0x20, 0x30),
            0.25,
        );
        let c = stack.compile(1.5);
        assert_eq!(c.corner_mask, WindowCornerMask::Squircle);
        assert!((c.corner_radius_px - 24.0).abs() < 1e-3);
        assert!((c.bevel_px - 36.0).abs() < 1e-3);
        assert!((c.refraction - 1.5).abs() < 1e-3);
        assert!((c.dispersion - 0.9).abs() < 1e-3);
        assert!((c.blur_sigma_px - 6.0).abs() < 1e-3);
        assert!((c.glare_intensity - 0.8).abs() < 1e-3);
        assert!((c.tint_opacity - 0.25).abs() < 1e-3);
    }

    #[test]
    fn volumetric_and_curve_layers_stack_and_disable_cleanly() {
        let mut stack = GlassFilterStack::from_legacy_params(
            WindowCornerMask::Chamfer,
            18.0,
            20.0,
            1.0,
            0.5,
            0.0,
            0.4,
            RgbColor::new(0xFF, 0xFF, 0xFF),
            0.0,
        );
        stack.layers.push(GlassFilterLayer::default_for(
            GlassFilterKind::OpticalMosaic,
        ));
        stack
            .layers
            .push(GlassFilterLayer::default_for(GlassFilterKind::PebbleRipple));
        stack
            .layers
            .push(GlassFilterLayer::default_for(GlassFilterKind::ToneCurve));
        let c = stack.compile(1.0);
        assert_eq!(c.corner_mask, WindowCornerMask::Chamfer);
        assert!(c.mosaic_strength > 0.5);
        assert!(c.pebble_strength > 0.5);
        assert!(c.curve_active > 0.5);

        stack.layers.last_mut().unwrap().enabled = false;
        assert_eq!(stack.compile(1.0).curve_active, 0.0);
    }

    #[test]
    fn json_round_trip_preserves_filter_stack() {
        let mut stack = GlassFilterStack::from_legacy_params(
            WindowCornerMask::Rounded,
            12.0,
            32.0,
            2.0,
            1.5,
            3.0,
            0.7,
            RgbColor::new(0xAA, 0xBB, 0xCC),
            0.3,
        );
        stack
            .layers
            .push(GlassFilterLayer::default_for(GlassFilterKind::LookBlueHour));
        let json = serde_json::to_string(&stack).expect("serialize");
        let parsed: GlassFilterStack = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, stack);
    }

    #[test]
    fn summary_label_reflects_enabled_layers() {
        let mut stack = GlassFilterStack::from_legacy_params(
            WindowCornerMask::Sharp,
            0.0,
            24.0,
            1.0,
            0.5,
            2.0,
            0.5,
            RgbColor::new(0, 0, 0),
            0.1,
        );
        assert!(stack.summary_label().contains("已启用 5/5 层"));
        for l in &mut stack.layers {
            l.enabled = false;
        }
        assert!(stack.summary_label().contains("无启用滤镜"));
    }

    #[test]
    fn sanitize_caps_layers_at_seven_and_deduplicates_unique_filters() {
        let mut stack = GlassFilterStack {
            layers: vec![
                GlassFilterLayer::default_for(GlassFilterKind::ShapeMask),
                GlassFilterLayer::default_for(GlassFilterKind::ShapeMask),
                GlassFilterLayer::default_for(GlassFilterKind::EdgeBevel),
                GlassFilterLayer::default_for(GlassFilterKind::LookVintage),
                GlassFilterLayer::default_for(GlassFilterKind::LookVintage),
                GlassFilterLayer::default_for(GlassFilterKind::LookBlueHour),
                GlassFilterLayer::default_for(GlassFilterKind::LookRoseViolet),
                GlassFilterLayer::default_for(GlassFilterKind::LookWarmGold),
                GlassFilterLayer::default_for(GlassFilterKind::LookMonoFilm),
                GlassFilterLayer::default_for(GlassFilterKind::LookTealCinema),
            ],
        };
        stack.sanitize();
        assert_eq!(stack.layers.len(), MAX_GLASS_FILTER_LAYERS);
        assert_eq!(MAX_GLASS_FILTER_LAYERS, 7);
        assert_eq!(
            stack
                .layers
                .iter()
                .filter(|l| l.kind == GlassFilterKind::ShapeMask)
                .count(),
            1
        );
        // Non-unique LookVintage may appear more than once.
        assert_eq!(
            stack
                .layers
                .iter()
                .filter(|l| l.kind == GlassFilterKind::LookVintage)
                .count(),
            2
        );
    }

    #[test]
    fn screen_bright_and_macro_lens_defaults_match_new_optics() {
        let sb = GlassFilterLayer::default_for(GlassFilterKind::ScreenBright);
        assert!((sb.param1 - 0.22).abs() < 1e-4);
        assert!(sb.kind.is_unique());
        let ml = GlassFilterLayer::default_for(GlassFilterKind::MacroLens);
        assert!((ml.param2 - 0.0).abs() < 1e-4);
        assert!((ml.param3 - 0.0).abs() < 1e-4);
        assert!(ml.kind.is_unique());
        let stack = GlassFilterStack {
            layers: vec![sb, ml],
        };
        let compiled = stack.compile(1.0);
        assert!((compiled.screen_tolerance - 0.22).abs() < 1e-4);
        assert!((compiled.lens_center_x - 0.0).abs() < 1e-4);
        assert!((compiled.lens_center_y - 0.0).abs() < 1e-4);
    }
}
