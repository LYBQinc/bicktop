//! Shared backdrop material types and physical 3D squircle SDF optics.
//!
//! Modeled after Liquid Glass Studio (`iyinchao/liquid-glass-studio`):
//! - Uses a squircle thickness profile `h(t) = (1 - (1 - t)^4)^(1/4)` across
//!   a customizable bevel width (`bevel_px`).
//! - Evaluates Snell's law (IOR = 1.50) and ray-plane deflection
//!   `depth * tan(theta_i - theta_t)` so the outer rim bends live backdrop
//!   pixels smoothly with C² decay into a crystal-clear flat interior.
//! - Supports `corner_radius_px = 0.0` (sharp 45° mitered square prisms) and
//!   per-tile convex lens metadata passed to the GPU HLSL shader.

/// Physical pixel rectangle of a Liquid Glass tile passed to the GPU shader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TileLensRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius_px: f32,
}

/// Physical pixel rectangle and surface-tension parameters for the actively
/// dragged Liquid Glass tile passed to the GPU shader.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DragGlassLens {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius_px: f32,
    /// 0.0 = plain floating lens, 1.0 = repel deformation, 2.0 = tension -> metaball fusion
    pub tension_mode: f32,
    /// Smoothing radius in px for repel/fusion interaction
    pub smooth_k_px: f32,
    /// Extra merge boost [0.0..1.0] when over a valid folder-merge target
    pub merge_active: f32,
}

/// Complete live backdrop material parameters shared across `Presenter`,
/// `LiveLiquidGlassRenderer`, and `Windows.UI.Composition`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BackdropMaterial {
    pub is_liquid: bool,
    pub blur_sigma: f32,
    pub refraction: f32,
    pub dispersion: f32,
    pub bevel_px: f32,
    pub corner_radius_px: f32,
    pub glare_intensity: f32,
    pub tint_rgb: [f32; 3],
    pub tint_opacity: f32,
    pub tile_bevel_px: f32,
    pub tile_refraction: f32,
    pub tile_dispersion: f32,
    pub tile_blur_sigma: f32,
    pub tile_glare_intensity: f32,
    pub tile_tint_opacity: f32,
    pub tile_glass_alpha: f32,
    pub tile_lenses: Vec<TileLensRect>,
    pub drag_glass: Option<DragGlassLens>,
    pub compiled_filters: bicktop_core::CompiledGlassFilters,
}

/// Exact signed distance to a centered rounded rectangle.
/// Works seamlessly down to `r = 0.0` (sharp square corners).
/// Negative inside, zero on boundary, positive outside.
#[inline]
pub(crate) fn rounded_rect_sdf(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    hx: f32,
    hy: f32,
    r: f32,
) -> f32 {
    let r = r.clamp(0.0, hx.min(hy));
    let qx = (px - cx).abs() - hx + r;
    let qy = (py - cy).abs() - hy + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

/// Physical 3D squircle surface height `h(t)` and Snell ray deflection magnitude.
/// Returns `(deflection_mag in [0, 1], nz in [0, 1])` where `t = 0` is the outer
/// rim and `t = 1` is where the curved bevel joins the flat interior.
#[inline]
pub(crate) fn squircle_bezel_optics(t: f32) -> (f32, f32) {
    if t >= 1.0 {
        return (0.0, 1.0);
    }
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    let u3 = u * u * u;
    let u4 = u * u3;
    let inner = (1.0 - u4).max(0.004);
    let h = inner.powf(0.25);
    let slope = (u3 / inner.powf(0.75)).min(12.0);
    let theta_i = (slope * 1.15).atan();
    let nz = theta_i.cos().clamp(0.0, 1.0);
    let sin_t = (theta_i.sin() / 1.50_f32).clamp(-0.999, 0.999);
    let delta = theta_i - sin_t.asin();
    let depth = 0.35 + 0.65 * h;
    let mag = (depth * delta.tan() / 1.4).clamp(0.0, 1.0);
    (mag, nz)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rect_sdf_handles_zero_and_positive_radii() {
        assert!((rounded_rect_sdf(50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 0.0) + 50.0).abs() < 1e-3);
        assert!(rounded_rect_sdf(0.5, 0.5, 50.0, 50.0, 50.0, 50.0, 0.0) < 0.0);
        assert!(rounded_rect_sdf(0.5, 0.5, 50.0, 50.0, 50.0, 50.0, 20.0) > 0.0);
        assert!(rounded_rect_sdf(50.0, 0.0, 50.0, 50.0, 50.0, 50.0, 20.0).abs() < 1e-3);
    }

    #[test]
    fn squircle_optics_strongest_at_rim_and_flat_inside() {
        let (rim_mag, rim_nz) = squircle_bezel_optics(0.02);
        let (mid_mag, mid_nz) = squircle_bezel_optics(0.5);
        let (flat_mag, flat_nz) = squircle_bezel_optics(1.0);
        assert!(rim_mag > mid_mag && mid_mag > flat_mag);
        assert_eq!(flat_mag, 0.0);
        assert_eq!(flat_nz, 1.0);
        assert!(rim_nz < mid_nz && mid_nz < flat_nz);
    }
}
