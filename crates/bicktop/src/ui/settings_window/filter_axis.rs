//! Studio-grade embedded Optical Filter Axis editor rendered directly inside
//! Bicktop Settings (`主题 → 背板主题 → 液态玻璃滤镜轴`).

use std::time::{Duration, Instant};

use bicktop_core::{
    DEFAULT_IDENTITY_CURVE, GLASS_BEVEL_DIP_LIMITS, GLASS_BLUR_SIGMA_LIMITS,
    GLASS_DISPERSION_LIMITS, GLASS_GLARE_INTENSITY_LIMITS, GlassFilterCategory, GlassFilterKind,
    GlassFilterLayer, GlassFilterStack, LIQUID_GLASS_RADIUS_LIMITS, MAX_GLASS_FILTER_LAYERS,
    REFRACTION_STRENGTH_LIMITS, RgbColor, Settings, WindowCornerMask,
};
use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, ID2D1Geometry, ID2D1LinearGradientBrush, ID2D1PathGeometry,
    ID2D1RenderTarget,
};
use windows::core::Interface;

use crate::gfx::ComGuard;
use crate::gfx::d2d::RenderSurface;
use crate::gfx::text::{HAlign, TextRenderer, TextStyle, VAlign, WEIGHT_NORMAL, WEIGHT_SEMI_BOLD};
use crate::render::Frame;

use super::layout::DipRect;

pub const STUDIO_HEIGHT_DIP: f32 = 744.0;
const HEADER_H: f32 = 34.0;
const STAGE_H: f32 = 220.0;
const INSPECTOR_H: f32 = 228.0;
const DOCK_TABS_H: f32 = 30.0;
const DOCK_CARDS_H: f32 = 204.0;
const GAP: f32 = 8.0;

const SCREEN_SWATCH_COLORS: [RgbColor; 12] = [
    RgbColor::new(0xE8, 0x3B, 0x3B), // Red
    RgbColor::new(0xFF, 0x7A, 0x26), // Orange
    RgbColor::new(0xFF, 0xB8, 0x1C), // Amber
    RgbColor::new(0xF5, 0xE2, 0x2E), // Yellow
    RgbColor::new(0x8C, 0xD8, 0x2A), // Lime
    RgbColor::new(0x28, 0xB8, 0x5A), // Green
    RgbColor::new(0x18, 0xB5, 0x9F), // Teal
    RgbColor::new(0x1C, 0xC6, 0xE8), // Cyan
    RgbColor::new(0x2E, 0x90, 0xFF), // Azure
    RgbColor::new(0x41, 0x58, 0xF5), // Blue
    RgbColor::new(0x9B, 0x59, 0xF5), // Violet
    RgbColor::new(0x90, 0x96, 0xA0), // Neutral gray (desaturate all)
];

const SWATCH_COLORS: [RgbColor; 12] = [
    RgbColor::new(0xBF, 0xE6, 0xFF),
    RgbColor::new(0x0B, 0x0F, 0x14),
    RgbColor::new(0xFF, 0xFF, 0xFF),
    RgbColor::new(0x4C, 0xC2, 0xFF),
    RgbColor::new(0x00, 0x78, 0xD4),
    RgbColor::new(0xC5, 0x8A, 0xF9),
    RgbColor::new(0xFF, 0x7A, 0x90),
    RgbColor::new(0xFF, 0xB9, 0x00),
    RgbColor::new(0x6C, 0xCB, 0x5F),
    RgbColor::new(0x1E, 0x3A, 0x5F),
    RgbColor::new(0x3A, 0x1F, 0x3D),
    RgbColor::new(0x2B, 0x2E, 0x35),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CurveChannel {
    Master,
    Red,
    Green,
    Blue,
}

impl CurveChannel {
    const ALL: [Self; 4] = [Self::Master, Self::Red, Self::Green, Self::Blue];

    const fn label(self) -> &'static str {
        match self {
            Self::Master => "主",
            Self::Red => "R",
            Self::Green => "G",
            Self::Blue => "B",
        }
    }

    const fn color(self) -> [u8; 3] {
        match self {
            Self::Master => [0xF0, 0xF5, 0xFA],
            Self::Red => [0xFF, 0x6B, 0x6B],
            Self::Green => [0x6C, 0xCB, 0x5F],
            Self::Blue => [0x4C, 0xC2, 0xFF],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Hit {
    None,
    Preset(usize),
    ResetAll,
    Slice(usize),
    SliceRemove(usize),
    ToggleEnabled,
    MoveLeft,
    MoveRight,
    ResetLayer,
    DeleteLayer,
    MaskMode(usize),
    Swatch(usize),
    CurveTab(usize),
    CurvePreset(usize),
    CurveKnot(usize),
    Slider(u8),
    CategoryTab(usize),
    DockCard(usize),
}

#[derive(Clone, Copy, Debug)]
enum DragKind {
    Slider {
        slot: u8,
    },
    CurveKnot {
        knot: usize,
    },
    Reorder {
        from: usize,
    },
    DockAdd {
        kind: GlassFilterKind,
        start_x: f32,
        start_y: f32,
        cur_x: f32,
        cur_y: f32,
        dragging: bool,
    },
}

#[derive(Debug)]
pub struct EmbeddedFilterAxisState {
    pub selected_idx: Option<usize>,
    pub active_category: GlassFilterCategory,
    pub curve_channel: CurveChannel,
    hover: Hit,
    drag: Option<DragKind>,
    drop_insert_idx: Option<usize>,
    last_emit: Option<Instant>,
}

impl Default for EmbeddedFilterAxisState {
    fn default() -> Self {
        Self {
            selected_idx: Some(0),
            active_category: GlassFilterCategory::Volumetric,
            curve_channel: CurveChannel::Master,
            hover: Hit::None,
            drag: None,
            drop_insert_idx: None,
            last_emit: None,
        }
    }
}

impl EmbeddedFilterAxisState {
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.drop_insert_idx = None;
    }

    fn ensure_selection(&mut self, stack: &GlassFilterStack) {
        if stack.layers.is_empty() {
            self.selected_idx = None;
        } else if self.selected_idx.is_none_or(|i| i >= stack.layers.len()) {
            self.selected_idx = Some(stack.layers.len() - 1);
        }
    }

    /// Returns `(changed, should_persist_now, wants_capture)`.
    pub fn on_lbutton_down(
        &mut self,
        bounds: DipRect,
        x: f32,
        y: f32,
        settings: &mut Settings,
    ) -> (bool, bool, bool) {
        self.ensure_selection(&settings.glass_filters);
        let hit = hit_test(self, bounds, &settings.glass_filters, x, y);
        match hit {
            Hit::None => (false, false, false),
            Hit::Preset(idx) => {
                apply_optical_preset(idx, settings);
                self.selected_idx = (!settings.glass_filters.layers.is_empty())
                    .then_some(settings.glass_filters.layers.len() - 1);
                (true, true, false)
            }
            Hit::ResetAll => {
                settings.reset_glass_filters();
                self.ensure_selection(&settings.glass_filters);
                (true, true, false)
            }
            Hit::SliceRemove(i) => {
                if i < settings.glass_filters.layers.len() {
                    settings.glass_filters.layers.remove(i);
                    self.ensure_selection(&settings.glass_filters);
                    settings.sync_legacy_from_glass_filters();
                    (true, true, false)
                } else {
                    (false, false, false)
                }
            }
            Hit::Slice(i) => {
                self.selected_idx = Some(i);
                self.drag = Some(DragKind::Reorder { from: i });
                (true, false, true)
            }
            Hit::ToggleEnabled => {
                if let Some(l) = self
                    .selected_idx
                    .and_then(|i| settings.glass_filters.layers.get_mut(i))
                {
                    l.enabled = !l.enabled;
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
                }
                (false, false, false)
            }
            Hit::MoveLeft => {
                if let Some(i) = self.selected_idx
                    && i > 0
                {
                    settings.glass_filters.layers.swap(i, i - 1);
                    self.selected_idx = Some(i - 1);
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
                }
                (false, false, false)
            }
            Hit::MoveRight => {
                if let Some(i) = self.selected_idx
                    && i + 1 < settings.glass_filters.layers.len()
                {
                    settings.glass_filters.layers.swap(i, i + 1);
                    self.selected_idx = Some(i + 1);
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
                }
                (false, false, false)
            }
            Hit::ResetLayer => {
                if let Some(l) = self
                    .selected_idx
                    .and_then(|i| settings.glass_filters.layers.get_mut(i))
                {
                    *l = GlassFilterLayer::default_for(l.kind);
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
                }
                (false, false, false)
            }
            Hit::DeleteLayer => {
                if let Some(i) = self.selected_idx
                    && i < settings.glass_filters.layers.len()
                {
                    settings.glass_filters.layers.remove(i);
                    self.ensure_selection(&settings.glass_filters);
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
                }
                (false, false, false)
            }
            Hit::MaskMode(i) => {
                if let Some(mode) = WindowCornerMask::ALL.get(i)
                    && let Some(l) = self
                        .selected_idx
                        .and_then(|idx| settings.glass_filters.layers.get_mut(idx))
                {
                    l.mask_style = *mode;
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
                }
                (false, false, false)
            }
            Hit::Swatch(i) => {
                if let Some(l) = self
                    .selected_idx
                    .and_then(|idx| settings.glass_filters.layers.get_mut(idx))
                {
                    let palette = if l.kind == GlassFilterKind::ScreenBright {
                        &SCREEN_SWATCH_COLORS
                    } else {
                        &SWATCH_COLORS
                    };
                    if let Some(sw) = palette.get(i) {
                        l.color = *sw;
                        settings.sync_legacy_from_glass_filters();
                        return (true, true, false);
                    }
                }
                (false, false, false)
            }
            Hit::CurveTab(i) => {
                if let Some(ch) = CurveChannel::ALL.get(i) {
                    self.curve_channel = *ch;
                    return (true, false, false);
                }
                (false, false, false)
            }
            Hit::CurvePreset(i) => {
                let curve = match i {
                    0 => DEFAULT_IDENTITY_CURVE,
                    1 => [0.0, 0.16, 0.50, 0.84, 1.0], // S-contrast
                    2 => [0.06, 0.34, 0.62, 0.84, 1.0], // Soft lift
                    _ => [0.04, 0.18, 0.42, 0.72, 0.94], // Matte film
                };
                if let Some(l) = self
                    .selected_idx
                    .and_then(|idx| settings.glass_filters.layers.get_mut(idx))
                {
                    *channel_curve_mut(l, self.curve_channel) = curve;
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
                }
                (false, false, false)
            }
            Hit::CurveKnot(k) => {
                self.drag = Some(DragKind::CurveKnot { knot: k });
                (true, false, true)
            }
            Hit::Slider(slot) => {
                if let Some(l) = self
                    .selected_idx
                    .and_then(|idx| settings.glass_filters.layers.get_mut(idx))
                    && let Some((row, _)) = slider_specs(l)
                        .iter()
                        .enumerate()
                        .find(|(_, sp)| sp.slot == slot)
                {
                    let sr = slider_rect(bounds, l.kind, row);
                    apply_slider(l, slot, (x - sr.x) / sr.width.max(1.0));
                    settings.sync_legacy_from_glass_filters();
                }
                self.drag = Some(DragKind::Slider { slot });
                (true, true, true)
            }
            Hit::CategoryTab(i) => {
                if let Some(cat) = GlassFilterCategory::ALL.get(i) {
                    self.active_category = *cat;
                    return (true, false, false);
                }
                (false, false, false)
            }
            Hit::DockCard(i) => {
                if let Some(&kind) = self.active_category.kinds().get(i) {
                    if kind.is_unique()
                        && let Some(existing) = settings
                            .glass_filters
                            .layers
                            .iter()
                            .position(|l| l.kind == kind)
                    {
                        self.selected_idx = Some(existing);
                        return (true, false, false);
                    }
                    if settings.glass_filters.layers.len() >= MAX_GLASS_FILTER_LAYERS {
                        return (false, false, false);
                    }
                    self.drag = Some(DragKind::DockAdd {
                        kind,
                        start_x: x,
                        start_y: y,
                        cur_x: x,
                        cur_y: y,
                        dragging: false,
                    });
                    return (true, false, true);
                }
                (false, false, false)
            }
        }
    }

    /// Returns `(changed, should_persist_now)`.
    pub fn on_pointer_move(
        &mut self,
        bounds: DipRect,
        x: f32,
        y: f32,
        settings: &mut Settings,
    ) -> (bool, bool) {
        if let Some(drag) = self.drag {
            match drag {
                DragKind::Slider { slot } => {
                    if let Some(l) = self
                        .selected_idx
                        .and_then(|idx| settings.glass_filters.layers.get_mut(idx))
                        && let Some((row, _)) = slider_specs(l)
                            .iter()
                            .enumerate()
                            .find(|(_, sp)| sp.slot == slot)
                    {
                        let sr = slider_rect(bounds, l.kind, row);
                        apply_slider(l, slot, (x - sr.x) / sr.width.max(1.0));
                        settings.sync_legacy_from_glass_filters();
                        let emit = self.throttle_emit();
                        return (true, emit);
                    }
                    return (false, false);
                }
                DragKind::CurveKnot { knot } => {
                    let cb = curve_box_rect(bounds);
                    let val = 1.0 - ((y - (cb.y + 10.0)) / (cb.height - 20.0)).clamp(0.0, 1.0);
                    if let Some(l) = self
                        .selected_idx
                        .and_then(|idx| settings.glass_filters.layers.get_mut(idx))
                    {
                        channel_curve_mut(l, self.curve_channel)[knot] = val;
                        settings.sync_legacy_from_glass_filters();
                        let emit = self.throttle_emit();
                        return (true, emit);
                    }
                    return (false, false);
                }
                DragKind::Reorder { from } => {
                    let st = stage_rect(bounds);
                    self.drop_insert_idx =
                        Some(insertion_index(st, settings.glass_filters.layers.len(), x));
                    self.drag = Some(DragKind::Reorder { from });
                    return (true, false);
                }
                DragKind::DockAdd {
                    kind,
                    start_x,
                    start_y,
                    dragging,
                    ..
                } => {
                    let now_drag = dragging || (x - start_x).hypot(y - start_y) > 7.0;
                    self.drag = Some(DragKind::DockAdd {
                        kind,
                        start_x,
                        start_y,
                        cur_x: x,
                        cur_y: y,
                        dragging: now_drag,
                    });
                    let st = stage_rect(bounds);
                    let blocked = settings.glass_filters.layers.len() >= MAX_GLASS_FILTER_LAYERS
                        || (kind.is_unique() && settings.glass_filters.contains_kind(kind));
                    self.drop_insert_idx = if now_drag && !blocked && st.contains(x, y) {
                        Some(insertion_index(st, settings.glass_filters.layers.len(), x))
                    } else {
                        None
                    };
                    return (true, false);
                }
            }
        }
        let next_hover = if bounds.contains(x, y) {
            hit_test(self, bounds, &settings.glass_filters, x, y)
        } else {
            Hit::None
        };
        if next_hover != self.hover {
            self.hover = next_hover;
            (true, false)
        } else {
            (false, false)
        }
    }

    /// Returns `(changed, should_persist_now)`.
    pub fn on_lbutton_up(&mut self, settings: &mut Settings) -> (bool, bool) {
        let Some(drag) = self.drag.take() else {
            return (false, false);
        };
        let mut persist = false;
        match drag {
            DragKind::Slider { .. } | DragKind::CurveKnot { .. } => {
                self.last_emit = None;
                persist = true;
            }
            DragKind::Reorder { from } => {
                if let Some(ins) = self.drop_insert_idx.take() {
                    let len = settings.glass_filters.layers.len();
                    if from < len {
                        let target = if ins > from { ins - 1 } else { ins }.min(len - 1);
                        if target != from {
                            let item = settings.glass_filters.layers.remove(from);
                            settings.glass_filters.layers.insert(target, item);
                            self.selected_idx = Some(target);
                            settings.sync_legacy_from_glass_filters();
                            persist = true;
                        }
                    }
                }
            }
            DragKind::DockAdd { kind, dragging, .. } => {
                let ins = self.drop_insert_idx.take();
                let should_add = !dragging || ins.is_some();
                let blocked = settings.glass_filters.layers.len() >= MAX_GLASS_FILTER_LAYERS
                    || (kind.is_unique() && settings.glass_filters.contains_kind(kind));
                if should_add && !blocked {
                    let pos = ins
                        .unwrap_or(settings.glass_filters.layers.len())
                        .min(settings.glass_filters.layers.len());
                    settings
                        .glass_filters
                        .layers
                        .insert(pos, GlassFilterLayer::default_for(kind));
                    self.selected_idx = Some(pos);
                    settings.sync_legacy_from_glass_filters();
                    persist = true;
                }
            }
        }
        self.drop_insert_idx = None;
        (true, persist)
    }

    pub fn on_rbutton_up(
        &mut self,
        bounds: DipRect,
        x: f32,
        y: f32,
        settings: &mut Settings,
    ) -> (bool, bool) {
        if let Hit::Slice(i) = hit_test(self, bounds, &settings.glass_filters, x, y) {
            settings.glass_filters.layers.remove(i);
            self.ensure_selection(&settings.glass_filters);
            settings.sync_legacy_from_glass_filters();
            return (true, true);
        }
        (false, false)
    }

    fn throttle_emit(&mut self) -> bool {
        let now = Instant::now();
        if self
            .last_emit
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(16))
        {
            false
        } else {
            self.last_emit = Some(now);
            true
        }
    }
}

fn apply_optical_preset(idx: usize, settings: &mut Settings) {
    match idx {
        0 => {
            // 清透液态
            settings.reset_glass_filters();
        }
        1 => {
            // 光学马赛克
            settings.reset_glass_filters();
            settings
                .glass_filters
                .layers
                .push(GlassFilterLayer::default_for(
                    GlassFilterKind::OpticalMosaic,
                ));
        }
        2 => {
            // 鹅卵石水波
            settings.reset_glass_filters();
            settings
                .glass_filters
                .layers
                .push(GlassFilterLayer::default_for(GlassFilterKind::PebbleRipple));
            settings
                .glass_filters
                .layers
                .push(GlassFilterLayer::default_for(GlassFilterKind::MistHaze));
        }
        _ => {
            // 胶片蓝调
            settings.reset_glass_filters();
            settings
                .glass_filters
                .layers
                .push(GlassFilterLayer::default_for(GlassFilterKind::LookBlueHour));
            let mut curve = GlassFilterLayer::default_for(GlassFilterKind::ToneCurve);
            curve.curve_master = [0.04, 0.19, 0.50, 0.82, 0.96];
            settings.glass_filters.layers.push(curve);
        }
    }
    settings.sync_legacy_from_glass_filters();
}

// Geometry layout relative to `bounds`
fn header_rect(b: DipRect) -> DipRect {
    DipRect::new(b.x, b.y, b.width, HEADER_H)
}
fn stage_rect(b: DipRect) -> DipRect {
    DipRect::new(b.x, b.y + HEADER_H + 4.0, b.width, STAGE_H)
}
fn inspector_rect(b: DipRect) -> DipRect {
    DipRect::new(
        b.x,
        b.y + HEADER_H + 4.0 + STAGE_H + GAP,
        b.width,
        INSPECTOR_H,
    )
}
fn tabs_y(b: DipRect) -> f32 {
    b.y + HEADER_H + 4.0 + STAGE_H + GAP + INSPECTOR_H + GAP + 2.0
}
fn dock_rect(b: DipRect) -> DipRect {
    DipRect::new(b.x, tabs_y(b) + DOCK_TABS_H + 6.0, b.width, DOCK_CARDS_H)
}
fn preset_btn_rect(b: DipRect, idx: usize) -> DipRect {
    let presets = 4usize;
    let btn_w = 72.0_f32;
    let gap = 5.0_f32;
    let reset_w = 64.0_f32;
    let total_w = presets as f32 * (btn_w + gap) + reset_w;
    let start_x = (b.right() - total_w).max(b.x + 150.0);
    if idx >= presets {
        DipRect::new(
            start_x + presets as f32 * (btn_w + gap),
            b.y + 4.0,
            reset_w,
            26.0,
        )
    } else {
        DipRect::new(start_x + idx as f32 * (btn_w + gap), b.y + 4.0, btn_w, 26.0)
    }
}
fn slice_rects(st: DipRect, count: usize) -> Vec<DipRect> {
    let left = st.x + 82.0;
    let right = st.right() - 104.0;
    let span = (right - left).max(100.0);
    if count == 0 {
        return Vec::new();
    }
    let slice_w = (span / count as f32).clamp(34.0, 68.0) - 6.0;
    let step = if count == 1 {
        0.0
    } else {
        (span - slice_w) / (count - 1) as f32
    };
    (0..count)
        .map(|i| {
            let x = if count == 1 {
                left + (span - slice_w) * 0.5
            } else {
                left + i as f32 * step
            };
            DipRect::new(x, st.y + 42.0, slice_w, 128.0)
        })
        .collect()
}
fn slice_remove_rect(r: DipRect) -> DipRect {
    DipRect::new(r.right() - 18.0, r.y + 4.0, 14.0, 14.0)
}
fn insertion_index(st: DipRect, count: usize, x: f32) -> usize {
    for (i, r) in slice_rects(st, count).iter().enumerate() {
        if x < r.x + r.width * 0.5 {
            return i;
        }
    }
    count
}
fn action_btn_rect(ins: DipRect, slot: usize) -> DipRect {
    let widths = [64.0, 32.0, 32.0, 44.0, 44.0];
    let gap = 6.0;
    let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
    let mut x = ins.right() - 16.0 - total;
    for (i, w) in widths.iter().enumerate() {
        if i == slot {
            return DipRect::new(x, ins.y + 12.0, *w, 26.0);
        }
        x += *w + gap;
    }
    DipRect::new(0.0, 0.0, 0.0, 0.0)
}
fn mask_card_rect(ins: DipRect, idx: usize) -> DipRect {
    let gap = 10.0;
    let inner_w = (ins.width - 32.0).max(200.0);
    let w = (inner_w - gap * 3.0) / 4.0;
    DipRect::new(ins.x + 16.0 + idx as f32 * (w + gap), ins.y + 62.0, w, 66.0)
}
fn swatch_rect(ins: DipRect, kind: GlassFilterKind, idx: usize) -> DipRect {
    let inner_w = (ins.width - 32.0).max(200.0);
    let step = (inner_w / 12.0).min(42.0);
    let size = (step - 8.0).clamp(24.0, 34.0);
    let y = if kind == GlassFilterKind::ScreenBright {
        ins.y + 162.0
    } else {
        ins.y + 144.0
    };
    DipRect::new(ins.x + 16.0 + idx as f32 * step, y, size, size)
}
fn curve_box_rect(b: DipRect) -> DipRect {
    let ins = inspector_rect(b);
    DipRect::new(ins.x + 16.0, ins.y + 82.0, 232.0, 130.0)
}
fn curve_tab_rect(ins: DipRect, idx: usize) -> DipRect {
    DipRect::new(ins.x + 16.0 + idx as f32 * 40.0, ins.y + 52.0, 36.0, 23.0)
}
fn curve_preset_rect(ins: DipRect, idx: usize) -> DipRect {
    DipRect::new(ins.x + 186.0 + idx as f32 * 52.0, ins.y + 52.0, 48.0, 23.0)
}
fn slider_rect(b: DipRect, kind: GlassFilterKind, row: usize) -> DipRect {
    let ins = inspector_rect(b);
    if kind == GlassFilterKind::ToneCurve {
        let sx = ins.x + 272.0;
        let sw = (ins.right() - 80.0 - sx).max(90.0);
        return DipRect::new(sx, ins.y + 132.0, sw, 26.0);
    }
    let sx = ins.x + 132.0;
    let sw = (ins.right() - 78.0 - sx).max(120.0);
    let sy = if kind == GlassFilterKind::ShapeMask {
        ins.y + 148.0
    } else {
        ins.y + 66.0 + row as f32 * 36.0
    };
    DipRect::new(sx, sy, sw, 26.0)
}
fn category_tab_rect(b: DipRect, idx: usize) -> DipRect {
    let y = tabs_y(b);
    let start_x = b.x + 62.0;
    let avail = (b.right() - start_x).max(200.0);
    let gap = 6.0;
    let w = ((avail - gap * 5.0) / 6.0).min(86.0);
    DipRect::new(start_x + idx as f32 * (w + gap), y, w, DOCK_TABS_H)
}
fn dock_card_rect(b: DipRect, idx: usize, total: usize) -> DipRect {
    const ASPECT: f32 = 1.60; // Exact 16:10 ratio matching 480×300 real previews
    let dk = dock_rect(b);
    let pad = 12.0;
    let gap = 10.0;
    let avail_w = (dk.width - pad * 2.0).max(160.0);
    let avail_h = (dk.height - pad * 2.0).max(80.0);
    let count = total.max(1);
    let (rows, cols) = if count <= 4 || avail_w >= count as f32 * 144.0 + (count - 1) as f32 * gap {
        (1usize, count)
    } else {
        (2usize, count.div_ceil(2))
    };
    let max_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).min(224.0);
    let max_h = ((avail_h - gap * (rows as f32 - 1.0)) / rows as f32).min(140.0);
    let card_h = max_h.min(max_w / ASPECT).max(40.0);
    let card_w = card_h * ASPECT;
    let total_h = rows as f32 * card_h + (rows as f32 - 1.0) * gap;
    let start_y = dk.y + (dk.height - total_h) * 0.5;
    let col = idx % cols;
    let row = idx / cols;
    DipRect::new(
        dk.x + pad + col as f32 * (card_w + gap),
        start_y + row as f32 * (card_h + gap),
        card_w,
        card_h,
    )
}

#[derive(Clone, Copy)]
struct SliderSpec {
    slot: u8,
    label: &'static str,
    value: f32,
    min: f32,
    max: f32,
    unit: &'static str,
    is_percent: bool,
}

fn filter_description(kind: GlassFilterKind) -> &'static str {
    match kind {
        GlassFilterKind::ShapeMask => "控制液态玻璃外框几何形状与圆角 / 斜切尺寸",
        GlassFilterKind::EdgeBevel => "沿边缘模拟球面玻璃折射与色散彩虹棱光",
        GlassFilterKind::LookVintage => "温暖褪色胶片矩阵，柔化暗部并提升复古氛围",
        GlassFilterKind::LookBlueHour => "冷调钴蓝阴影与清透高光，呈黄昏蓝调质感",
        GlassFilterKind::LookRoseViolet => "轻盈粉紫柔光滤镜，柔和人像与浅色壁纸",
        GlassFilterKind::LookWarmGold => "暖金琥珀色温辉光，营造日落玻璃折射感",
        GlassFilterKind::LookMonoFilm => "经典黑白胶片亮度映射与轻微 S 曲线反差",
        GlassFilterKind::LookTealCinema => "青色暗部配暖橙高光的电影级调色",
        GlassFilterKind::Tint => "叠加半透明晶体色釉，可配合预设色板快速调节",
        GlassFilterKind::Dimming => "压暗背板并加入径向暗角晕影，增强前景可读性",
        GlassFilterKind::ScreenBright => "滤除选定色相的颜色，将对应色彩区域转为黑白",
        GlassFilterKind::ColorBalance => "统一调节饱和度、对比度与冷暖色温偏移",
        GlassFilterKind::FrostedBlur => "光学高斯磨砂模糊，柔化底层细节",
        GlassFilterKind::MistHaze => "叠加细腻雾面颗粒与柔和乳白散射",
        GlassFilterKind::MicroScratch => "添加细微定向光学发丝刮痕与反光",
        GlassFilterKind::GlareHighlight => "增强双侧菲涅尔掠射与镜面高光强度",
        GlassFilterKind::OpticalMosaic => "将背板划分为微型折射玻璃砖阵列",
        GlassFilterKind::PebbleRipple => "生成自然圆润鹅卵石凹凸起伏折射纹路",
        GlassFilterKind::MacroLens => "覆盖整个开始菜单的球面凹凸透镜，可自由调节光学中心位置",
        GlassFilterKind::ToneCurve => "四通道五节点 Catmull-Rom 专业调色曲线",
    }
}

fn slider_specs(layer: &GlassFilterLayer) -> Vec<SliderSpec> {
    match layer.kind {
        GlassFilterKind::ShapeMask => vec![SliderSpec {
            slot: 0,
            label: "圆角 / 斜切尺寸",
            value: layer.param1,
            min: LIQUID_GLASS_RADIUS_LIMITS.0,
            max: LIQUID_GLASS_RADIUS_LIMITS.1,
            unit: "px",
            is_percent: false,
        }],
        GlassFilterKind::EdgeBevel => vec![
            SliderSpec {
                slot: 0,
                label: "整体折射倍率",
                value: layer.intensity,
                min: 0.0,
                max: 1.5,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "边缘厚度",
                value: layer.param1,
                min: GLASS_BEVEL_DIP_LIMITS.0,
                max: GLASS_BEVEL_DIP_LIMITS.1,
                unit: "px",
                is_percent: false,
            },
            SliderSpec {
                slot: 2,
                label: "折射系数",
                value: layer.param2,
                min: REFRACTION_STRENGTH_LIMITS.0,
                max: REFRACTION_STRENGTH_LIMITS.1,
                unit: "",
                is_percent: false,
            },
            SliderSpec {
                slot: 3,
                label: "色散增益",
                value: layer.param3,
                min: GLASS_DISPERSION_LIMITS.0,
                max: GLASS_DISPERSION_LIMITS.1,
                unit: "",
                is_percent: false,
            },
        ],
        GlassFilterKind::Tint => vec![SliderSpec {
            slot: 0,
            label: "色调浓度",
            value: layer.intensity,
            min: 0.0,
            max: 1.0,
            unit: "",
            is_percent: true,
        }],
        GlassFilterKind::ScreenBright => vec![
            SliderSpec {
                slot: 0,
                label: "滤色强度",
                value: layer.intensity,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "色相容差",
                value: layer.param1,
                min: 0.08,
                max: 0.50,
                unit: "",
                is_percent: true,
            },
        ],
        GlassFilterKind::Dimming => vec![
            SliderSpec {
                slot: 0,
                label: "遮光强度",
                value: layer.intensity,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "暗角晕影",
                value: layer.param1,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
        ],
        GlassFilterKind::ColorBalance => vec![
            SliderSpec {
                slot: 0,
                label: "总强度",
                value: layer.intensity,
                min: 0.0,
                max: 2.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "饱和度",
                value: layer.param1,
                min: 0.0,
                max: 2.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 2,
                label: "对比度",
                value: layer.param2,
                min: 0.2,
                max: 2.5,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 3,
                label: "色温偏移",
                value: layer.param3,
                min: -1.0,
                max: 1.0,
                unit: "",
                is_percent: false,
            },
        ],
        GlassFilterKind::FrostedBlur => vec![
            SliderSpec {
                slot: 0,
                label: "总强度",
                value: layer.intensity,
                min: 0.0,
                max: 1.5,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "磨砂半径",
                value: layer.param1,
                min: GLASS_BLUR_SIGMA_LIMITS.0,
                max: GLASS_BLUR_SIGMA_LIMITS.1,
                unit: "px",
                is_percent: false,
            },
        ],
        GlassFilterKind::MistHaze => vec![
            SliderSpec {
                slot: 0,
                label: "雾面浓度",
                value: layer.intensity,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "颗粒柔化",
                value: layer.param1,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
        ],
        GlassFilterKind::MicroScratch => vec![
            SliderSpec {
                slot: 0,
                label: "刮痕强度",
                value: layer.intensity,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "刮痕密度",
                value: layer.param1,
                min: 0.2,
                max: 2.5,
                unit: "",
                is_percent: false,
            },
            SliderSpec {
                slot: 2,
                label: "刮痕角度",
                value: layer.param2,
                min: 0.0,
                max: 180.0,
                unit: "°",
                is_percent: false,
            },
        ],
        GlassFilterKind::GlareHighlight => vec![SliderSpec {
            slot: 0,
            label: "高光强度",
            value: layer.intensity,
            min: GLASS_GLARE_INTENSITY_LIMITS.0,
            max: GLASS_GLARE_INTENSITY_LIMITS.1,
            unit: "",
            is_percent: false,
        }],
        GlassFilterKind::OpticalMosaic => vec![
            SliderSpec {
                slot: 0,
                label: "混合强度",
                value: layer.intensity,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "砖格尺寸",
                value: layer.param1,
                min: 12.0,
                max: 120.0,
                unit: "px",
                is_percent: false,
            },
            SliderSpec {
                slot: 2,
                label: "棱边厚度比",
                value: layer.param2,
                min: 0.05,
                max: 0.50,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 3,
                label: "单元折射率",
                value: layer.param3,
                min: 0.0,
                max: 2.5,
                unit: "",
                is_percent: false,
            },
        ],
        GlassFilterKind::PebbleRipple => vec![
            SliderSpec {
                slot: 0,
                label: "混合强度",
                value: layer.intensity,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "纹路尺度",
                value: layer.param1,
                min: 24.0,
                max: 240.0,
                unit: "px",
                is_percent: false,
            },
            SliderSpec {
                slot: 2,
                label: "凹凸深度",
                value: layer.param2,
                min: 0.0,
                max: 2.5,
                unit: "",
                is_percent: false,
            },
            SliderSpec {
                slot: 3,
                label: "圆润光滑度",
                value: layer.param3,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
        ],
        GlassFilterKind::MacroLens => vec![
            SliderSpec {
                slot: 0,
                label: "混合强度",
                value: layer.intensity,
                min: 0.0,
                max: 1.0,
                unit: "",
                is_percent: true,
            },
            SliderSpec {
                slot: 1,
                label: "曲率（负凹/正凸）",
                value: layer.param1,
                min: -1.5,
                max: 1.5,
                unit: "",
                is_percent: false,
            },
            SliderSpec {
                slot: 2,
                label: "中心 X",
                value: layer.param2,
                min: -1.0,
                max: 1.0,
                unit: "",
                is_percent: false,
            },
            SliderSpec {
                slot: 3,
                label: "中心 Y",
                value: layer.param3,
                min: -1.0,
                max: 1.0,
                unit: "",
                is_percent: false,
            },
        ],
        GlassFilterKind::ToneCurve => vec![SliderSpec {
            slot: 0,
            label: "曲线混合强度",
            value: layer.intensity,
            min: 0.0,
            max: 1.0,
            unit: "",
            is_percent: true,
        }],
        _ => vec![SliderSpec {
            slot: 0,
            label: "滤镜强度",
            value: layer.intensity,
            min: layer.kind.intensity_limits().0,
            max: layer.kind.intensity_limits().1,
            unit: "",
            is_percent: true,
        }],
    }
}

fn apply_slider(layer: &mut GlassFilterLayer, slot: u8, frac: f32) {
    let f = frac.clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32| a + (b - a) * f;
    match (layer.kind, slot) {
        (GlassFilterKind::ShapeMask, 0) => {
            layer.param1 = lerp(LIQUID_GLASS_RADIUS_LIMITS.0, LIQUID_GLASS_RADIUS_LIMITS.1).round();
        }
        (GlassFilterKind::EdgeBevel, 0) => layer.intensity = lerp(0.0, 1.5),
        (GlassFilterKind::EdgeBevel, 1) => {
            layer.param1 = lerp(GLASS_BEVEL_DIP_LIMITS.0, GLASS_BEVEL_DIP_LIMITS.1).round();
        }
        (GlassFilterKind::EdgeBevel, 2) => {
            layer.param2 = lerp(REFRACTION_STRENGTH_LIMITS.0, REFRACTION_STRENGTH_LIMITS.1);
        }
        (GlassFilterKind::EdgeBevel, 3) => {
            layer.param3 = lerp(GLASS_DISPERSION_LIMITS.0, GLASS_DISPERSION_LIMITS.1);
        }
        (GlassFilterKind::Tint, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::ScreenBright, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::ScreenBright, 1) => layer.param1 = lerp(0.08, 0.50),
        (GlassFilterKind::Dimming, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::Dimming, 1) => layer.param1 = lerp(0.0, 1.0),
        (GlassFilterKind::ColorBalance, 0) => layer.intensity = lerp(0.0, 2.0),
        (GlassFilterKind::ColorBalance, 1) => layer.param1 = lerp(0.0, 2.0),
        (GlassFilterKind::ColorBalance, 2) => layer.param2 = lerp(0.2, 2.5),
        (GlassFilterKind::ColorBalance, 3) => layer.param3 = lerp(-1.0, 1.0),
        (GlassFilterKind::FrostedBlur, 0) => layer.intensity = lerp(0.0, 1.5),
        (GlassFilterKind::FrostedBlur, 1) => {
            layer.param1 = lerp(GLASS_BLUR_SIGMA_LIMITS.0, GLASS_BLUR_SIGMA_LIMITS.1).round();
        }
        (GlassFilterKind::MistHaze, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::MistHaze, 1) => layer.param1 = lerp(0.0, 1.0),
        (GlassFilterKind::MicroScratch, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::MicroScratch, 1) => layer.param1 = lerp(0.2, 2.5),
        (GlassFilterKind::MicroScratch, 2) => layer.param2 = lerp(0.0, 180.0).round(),
        (GlassFilterKind::GlareHighlight, 0) => {
            layer.intensity = lerp(
                GLASS_GLARE_INTENSITY_LIMITS.0,
                GLASS_GLARE_INTENSITY_LIMITS.1,
            );
        }
        (GlassFilterKind::OpticalMosaic, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::OpticalMosaic, 1) => layer.param1 = lerp(12.0, 120.0).round(),
        (GlassFilterKind::OpticalMosaic, 2) => layer.param2 = lerp(0.05, 0.50),
        (GlassFilterKind::OpticalMosaic, 3) => layer.param3 = lerp(0.0, 2.5),
        (GlassFilterKind::PebbleRipple, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::PebbleRipple, 1) => layer.param1 = lerp(24.0, 240.0).round(),
        (GlassFilterKind::PebbleRipple, 2) => layer.param2 = lerp(0.0, 2.5),
        (GlassFilterKind::PebbleRipple, 3) => layer.param3 = lerp(0.0, 1.0),
        (GlassFilterKind::MacroLens, 0) => layer.intensity = lerp(0.0, 1.0),
        (GlassFilterKind::MacroLens, 1) => layer.param1 = lerp(-1.5, 1.5),
        (GlassFilterKind::MacroLens, 2) => layer.param2 = lerp(-1.0, 1.0),
        (GlassFilterKind::MacroLens, 3) => layer.param3 = lerp(-1.0, 1.0),
        (GlassFilterKind::ToneCurve, 0) => layer.intensity = lerp(0.0, 1.0),
        (_, 0) => {
            let (lo, hi) = layer.kind.intensity_limits();
            layer.intensity = lerp(lo, hi);
        }
        _ => {}
    }
    layer.sanitize();
}

fn channel_curve(layer: &GlassFilterLayer, ch: CurveChannel) -> &[f32; 5] {
    match ch {
        CurveChannel::Master => &layer.curve_master,
        CurveChannel::Red => &layer.curve_r,
        CurveChannel::Green => &layer.curve_g,
        CurveChannel::Blue => &layer.curve_b,
    }
}

fn channel_curve_mut(layer: &mut GlassFilterLayer, ch: CurveChannel) -> &mut [f32; 5] {
    match ch {
        CurveChannel::Master => &mut layer.curve_master,
        CurveChannel::Red => &mut layer.curve_r,
        CurveChannel::Green => &mut layer.curve_g,
        CurveChannel::Blue => &mut layer.curve_b,
    }
}

fn hit_test(
    state: &EmbeddedFilterAxisState,
    bounds: DipRect,
    stack: &GlassFilterStack,
    x: f32,
    y: f32,
) -> Hit {
    if !bounds.contains(x, y) {
        return Hit::None;
    }
    for i in 0..4 {
        if preset_btn_rect(bounds, i).contains(x, y) {
            return Hit::Preset(i);
        }
    }
    if preset_btn_rect(bounds, 4).contains(x, y) {
        return Hit::ResetAll;
    }
    let st = stage_rect(bounds);
    for (i, r) in slice_rects(st, stack.layers.len()).iter().enumerate().rev() {
        let lifted = if state.selected_idx == Some(i) {
            DipRect::new(r.x, r.y - 5.0, r.width, r.height)
        } else {
            *r
        };
        if slice_remove_rect(lifted).contains(x, y) {
            return Hit::SliceRemove(i);
        }
        if lifted.contains(x, y) {
            return Hit::Slice(i);
        }
    }
    let ins = inspector_rect(bounds);
    if let Some(layer) = state.selected_idx.and_then(|i| stack.layers.get(i)) {
        if action_btn_rect(ins, 0).contains(x, y) {
            return Hit::ToggleEnabled;
        }
        if action_btn_rect(ins, 1).contains(x, y) {
            return Hit::MoveLeft;
        }
        if action_btn_rect(ins, 2).contains(x, y) {
            return Hit::MoveRight;
        }
        if action_btn_rect(ins, 3).contains(x, y) {
            return Hit::ResetLayer;
        }
        if action_btn_rect(ins, 4).contains(x, y) {
            return Hit::DeleteLayer;
        }
        if layer.kind == GlassFilterKind::ShapeMask {
            for i in 0..WindowCornerMask::ALL.len() {
                if mask_card_rect(ins, i).contains(x, y) {
                    return Hit::MaskMode(i);
                }
            }
        }
        if matches!(
            layer.kind,
            GlassFilterKind::Tint | GlassFilterKind::ScreenBright
        ) {
            for i in 0..SWATCH_COLORS.len() {
                if swatch_rect(ins, layer.kind, i).contains(x, y) {
                    return Hit::Swatch(i);
                }
            }
        }
        if layer.kind == GlassFilterKind::ToneCurve {
            for i in 0..CurveChannel::ALL.len() {
                if curve_tab_rect(ins, i).contains(x, y) {
                    return Hit::CurveTab(i);
                }
            }
            for i in 0..4 {
                if curve_preset_rect(ins, i).contains(x, y) {
                    return Hit::CurvePreset(i);
                }
            }
            let cb = curve_box_rect(bounds);
            let pts = channel_curve(layer, state.curve_channel);
            for (k, &yv) in pts.iter().enumerate() {
                let kx = cb.x + 10.0 + (cb.width - 20.0) * (k as f32 / 4.0);
                let ky = cb.y + cb.height - 10.0 - (cb.height - 20.0) * yv;
                if (x - kx).hypot(y - ky) <= 12.0 {
                    return Hit::CurveKnot(k);
                }
            }
        }
        for (row, spec) in slider_specs(layer).iter().enumerate() {
            if slider_rect(bounds, layer.kind, row).contains(x, y) {
                return Hit::Slider(spec.slot);
            }
        }
    }
    for i in 0..GlassFilterCategory::ALL.len() {
        if category_tab_rect(bounds, i).contains(x, y) {
            return Hit::CategoryTab(i);
        }
    }
    let kinds = state.active_category.kinds();
    for i in 0..kinds.len() {
        if dock_card_rect(bounds, i, kinds.len()).contains(x, y) {
            return Hit::DockCard(i);
        }
    }
    Hit::None
}

// Drawing helpers
fn c_rgba(rgb: [u8; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(rgb[0]) / 255.0,
        g: f32::from(rgb[1]) / 255.0,
        b: f32::from(rgb[2]) / 255.0,
        a: a.clamp(0.0, 1.0),
    }
}
fn c_white(a: f32) -> D2D1_COLOR_F {
    c_rgba([255, 255, 255], a)
}
fn drect(r: DipRect, s: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x * s,
        top: r.y * s,
        right: r.right() * s,
        bottom: r.bottom() * s,
    }
}
fn fill_round(
    t: &ID2D1RenderTarget,
    r: DipRect,
    rad: f32,
    fill: D2D1_COLOR_F,
    stroke: Option<(D2D1_COLOR_F, f32)>,
    s: f32,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: drect(r, s),
        radiusX: rad * s,
        radiusY: rad * s,
    };
    if let Ok(b) = unsafe { t.CreateSolidColorBrush(&fill, None) } {
        unsafe { t.FillRoundedRectangle(&rr, &b) };
    }
    if let Some((sc, sw)) = stroke
        && let Ok(b) = unsafe { t.CreateSolidColorBrush(&sc, None) }
    {
        unsafe { t.DrawRoundedRectangle(&rr, &b, sw * s, None) };
    }
}
fn draw_line(
    t: &ID2D1RenderTarget,
    p0: (f32, f32),
    p1: (f32, f32),
    col: D2D1_COLOR_F,
    w: f32,
    s: f32,
) {
    if let Ok(b) = unsafe { t.CreateSolidColorBrush(&col, None) } {
        unsafe {
            t.DrawLine(
                Vector2 {
                    x: p0.0 * s,
                    y: p0.1 * s,
                },
                Vector2 {
                    x: p1.0 * s,
                    y: p1.1 * s,
                },
                &b,
                w * s,
                None,
            );
        }
    }
}
fn draw_circle(t: &ID2D1RenderTarget, cx: f32, cy: f32, r: f32, fill: D2D1_COLOR_F, s: f32) {
    if let Ok(b) = unsafe { t.CreateSolidColorBrush(&fill, None) } {
        unsafe {
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        x: cx * s,
                        y: cy * s,
                    },
                    radiusX: r * s,
                    radiusY: r * s,
                },
                &b,
            );
        }
    }
}
fn stroke_circle(
    t: &ID2D1RenderTarget,
    cx: f32,
    cy: f32,
    r: f32,
    col: D2D1_COLOR_F,
    w: f32,
    s: f32,
) {
    if let Ok(b) = unsafe { t.CreateSolidColorBrush(&col, None) } {
        unsafe {
            t.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        x: cx * s,
                        y: cy * s,
                    },
                    radiusX: r * s,
                    radiusY: r * s,
                },
                &b,
                w * s,
                None,
            );
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn draw_text(
    t: &ID2D1RenderTarget,
    text: &TextRenderer,
    label: &str,
    r: DipRect,
    size_dip: f32,
    weight: u16,
    align: HAlign,
    col: D2D1_COLOR_F,
    s: f32,
) {
    if let Ok(b) = unsafe { t.CreateSolidColorBrush(&col, None) } {
        let style = TextStyle::ui(size_dip * s, weight, col)
            .align(align)
            .valign(VAlign::Center);
        let _ = text.draw(
            t,
            &b,
            label,
            &style,
            r.x * s,
            r.y * s,
            r.width.max(1.0) * s,
            r.height.max(1.0) * s,
        );
    }
}

fn make_linear_brush(
    t: &ID2D1RenderTarget,
    p0: (f32, f32),
    p1: (f32, f32),
    stops: &[(f32, D2D1_COLOR_F)],
    s: f32,
) -> Option<ID2D1LinearGradientBrush> {
    let gs: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
        .collect();
    let coll =
        unsafe { t.CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
            .ok()?;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2 {
            x: p0.0 * s,
            y: p0.1 * s,
        },
        endPoint: Vector2 {
            x: p1.0 * s,
            y: p1.1 * s,
        },
    };
    unsafe { t.CreateLinearGradientBrush(&props, None, &coll) }.ok()
}

#[allow(clippy::too_many_arguments)]
fn fill_round_grad(
    t: &ID2D1RenderTarget,
    r: DipRect,
    rad: f32,
    p0: (f32, f32),
    p1: (f32, f32),
    stops: &[(f32, D2D1_COLOR_F)],
    stroke: Option<(D2D1_COLOR_F, f32)>,
    s: f32,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: drect(r, s),
        radiusX: rad * s,
        radiusY: rad * s,
    };
    if let Some(b) = make_linear_brush(t, p0, p1, stops, s) {
        unsafe { t.FillRoundedRectangle(&rr, &b) };
    }
    if let Some((sc, sw)) = stroke
        && let Ok(b) = unsafe { t.CreateSolidColorBrush(&sc, None) }
    {
        unsafe { t.DrawRoundedRectangle(&rr, &b, sw * s, None) };
    }
}

fn draw_minimalist_eye(t: &ID2D1RenderTarget, eye_x: f32, ray_y: f32, s: f32) {
    let col = c_white(0.86);
    // Clean two-line `<` eyelid silhouette
    draw_line(
        t,
        (eye_x - 16.0, ray_y),
        (eye_x + 11.0, ray_y - 10.5),
        col,
        1.6,
        s,
    );
    draw_line(
        t,
        (eye_x - 16.0, ray_y),
        (eye_x + 11.0, ray_y + 10.5),
        col,
        1.6,
        s,
    );
    // Single flat curved cornea arc + minimalist pupil dot
    if let Ok(factory) = unsafe { t.GetFactory() }
        && let Ok(geo) = unsafe { factory.CreatePathGeometry() }
        && let Ok(sink) = unsafe { geo.Open() }
    {
        let pt = |x: f32, y: f32| Vector2 { x: x * s, y: y * s };
        unsafe {
            sink.BeginFigure(pt(eye_x + 5.5, ray_y - 8.2), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: pt(eye_x + 10.2, ray_y - 3.6),
                point2: pt(eye_x + 10.2, ray_y + 3.6),
                point3: pt(eye_x + 5.5, ray_y + 8.2),
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
        }
        if let Ok(b) = unsafe { t.CreateSolidColorBrush(&c_white(0.72), None) } {
            unsafe { t.DrawGeometry(&geo, &b, 1.4 * s, None) };
        }
    }
    draw_circle(t, eye_x + 6.4, ray_y, 2.7, col, s);
}

#[allow(clippy::too_many_arguments)]
fn draw_chrome_post_and_carriage(
    t: &ID2D1RenderTarget,
    cx: f32,
    top_y: f32,
    rail_y: f32,
    base_w: f32,
    enabled: bool,
    selected: bool,
    hov: bool,
    acc: [u8; 3],
    frac: f32,
    s: f32,
) {
    let post_a = if enabled { 1.0_f32 } else { 0.42_f32 };
    // Cylindrical brushed chrome rod (horizontal metallic highlight gradient)
    let post = DipRect::new(cx - 2.4, top_y, 4.8, (rail_y + 1.0 - top_y).max(6.0));
    fill_round_grad(
        t,
        post,
        1.0,
        (post.x, post.y),
        (post.right(), post.y),
        &[
            (0.0, c_rgba([0x3E, 0x45, 0x50], post_a)),
            (0.32, c_rgba([0xDA, 0xE2, 0xEC], post_a)),
            (0.55, c_rgba([0x96, 0xA2, 0xB2], post_a)),
            (1.0, c_rgba([0x34, 0x3A, 0x44], post_a)),
        ],
        None,
        s,
    );
    // Collar clamp ring right above carriage
    let collar = DipRect::new(cx - 6.0, rail_y - 8.5, 12.0, 5.2);
    fill_round_grad(
        t,
        collar,
        1.6,
        (collar.x, collar.y),
        (collar.x, collar.bottom()),
        &[
            (0.0, c_rgba([0x5A, 0x62, 0x70], 1.0)),
            (0.5, c_rgba([0x2B, 0x31, 0x3A], 1.0)),
            (1.0, c_rgba([0x18, 0x1C, 0x22], 1.0)),
        ],
        Some((c_white(0.22), 0.7)),
        s,
    );
    // Sliding anodized aluminum carriage block
    let base_rect = DipRect::new(cx - base_w * 0.5, rail_y - 3.5, base_w, 17.5);
    fill_round_grad(
        t,
        base_rect,
        2.6,
        (base_rect.x, base_rect.y),
        (base_rect.x, base_rect.bottom()),
        &[
            (
                0.0,
                if selected {
                    c_rgba([0x46, 0x52, 0x66], 1.0)
                } else {
                    c_rgba([0x3E, 0x45, 0x52], 1.0)
                },
            ),
            (0.45, c_rgba([0x23, 0x28, 0x31], 1.0)),
            (1.0, c_rgba([0x14, 0x17, 0x1D], 1.0)),
        ],
        Some((
            if selected {
                c_rgba(acc, 0.96)
            } else if hov {
                c_white(0.52)
            } else {
                c_white(0.20)
            },
            if selected { 1.4 } else { 0.9 },
        )),
        s,
    );
    // Knurled locking thumbscrew knob on carriage side
    let knob = DipRect::new(base_rect.right() - 1.0, rail_y + 1.5, 4.2, 6.2);
    fill_round_grad(
        t,
        knob,
        1.2,
        (knob.x, knob.y),
        (knob.x, knob.bottom()),
        &[
            (0.0, c_rgba([0xB4, 0xBF, 0xCC], 1.0)),
            (0.5, c_rgba([0x5D, 0x66, 0x74], 1.0)),
            (1.0, c_rgba([0x2C, 0x32, 0x3B], 1.0)),
        ],
        None,
        s,
    );
    // Subtle recessed strength bar
    let gauge_bg = DipRect::new(
        base_rect.x + 3.5,
        base_rect.bottom() - 4.8,
        (base_rect.width - 7.0).max(6.0),
        2.2,
    );
    fill_round(t, gauge_bg, 1.1, c_rgba([0x0A, 0x0C, 0x10], 0.85), None, s);
    if enabled {
        fill_round(
            t,
            DipRect::new(gauge_bg.x, gauge_bg.y, gauge_bg.width * frac, 2.2),
            1.1,
            c_rgba(acc, 0.92),
            None,
            s,
        );
    }
    draw_circle(
        t,
        cx,
        base_rect.y + 4.8,
        1.7,
        if selected {
            c_rgba(acc, 1.0)
        } else {
            c_white(0.42)
        },
        s,
    );
}

/// Approximate studio key-light wrap along a horizontal metal cylinder (`0.0` top → `1.0` bottom).
fn metal_light(y_norm: f32) -> f32 {
    let t = y_norm.clamp(0.0, 1.0);
    let primary = (-((t - 0.25) / 0.14).powi(2)).exp();
    let bounce = (-((t - 0.85) / 0.15).powi(2)).exp() * 0.42;
    let ambient = 0.16;
    (ambient + primary * 0.88 + bounce).clamp(0.12, 1.0)
}

#[inline]
fn scale_rgb(rgb: [u8; 3], k: f32) -> [u8; 3] {
    [
        (f32::from(rgb[0]) * k).clamp(0.0, 255.0).round() as u8,
        (f32::from(rgb[1]) * k).clamp(0.0, 255.0).round() as u8,
        (f32::from(rgb[2]) * k).clamp(0.0, 255.0).round() as u8,
    ]
}

#[inline]
fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let f = t.clamp(0.0, 1.0);
    [
        (f32::from(a[0]) * (1.0 - f) + f32::from(b[0]) * f)
            .clamp(0.0, 255.0)
            .round() as u8,
        (f32::from(a[1]) * (1.0 - f) + f32::from(b[1]) * f)
            .clamp(0.0, 255.0)
            .round() as u8,
        (f32::from(a[2]) * (1.0 - f) + f32::from(b[2]) * f)
            .clamp(0.0, 255.0)
            .round() as u8,
    ]
}

fn barrel_alloy(cat: GlassFilterCategory) -> ([u8; 3], [u8; 3]) {
    // Returns `(mid_alloy_rgb, specular_highlight_rgb)`
    match cat {
        GlassFilterCategory::Mask => ([0x5E, 0x67, 0x74], [0xD4, 0xDF, 0xEC]), // Gunmetal titanium
        GlassFilterCategory::Comprehensive => ([0xC8, 0x9B, 0x3C], [0xFF, 0xEC, 0xA8]), // Brass gold
        GlassFilterCategory::Basic => ([0xA6, 0xB0, 0xBC], [0xF2, 0xF6, 0xFC]), // Brushed silver alu
        GlassFilterCategory::Optical => ([0x8A, 0x9D, 0xB0], [0xE4, 0xF2, 0xFF]), // Nickel-steel
        GlassFilterCategory::Volumetric => ([0xB8, 0x7D, 0x4E], [0xFF, 0xD8, 0xB4]), // Warm bronze
        GlassFilterCategory::Custom => ([0x2E, 0x33, 0x3C], [0xB8, 0xC6, 0xD8]), // Black titanium
    }
}

fn metallic_cylinder_stops(cat: GlassFilterCategory, alpha: f32) -> Vec<(f32, D2D1_COLOR_F)> {
    let (mid, hi) = barrel_alloy(cat);
    let dark = scale_rgb(mid, 0.24);
    let deep = scale_rgb(mid, 0.42);
    let bounce = mix_rgb(mid, hi, 0.34);
    vec![
        (0.00, c_rgba(dark, alpha)),
        (0.11, c_rgba(deep, alpha)),
        (0.25, c_rgba(hi, alpha)),
        (0.41, c_rgba(mid, alpha)),
        (0.67, c_rgba(scale_rgb(mid, 0.28), alpha)),
        (0.85, c_rgba(bounce, alpha)),
        (1.00, c_rgba(dark, alpha)),
    ]
}

/// Builds the exact 3/4 oblique cylindrical barrel outer crescent connecting the
/// front right half-ellipse to the back right half-ellipse using cubic Beziers.
fn make_barrel_band_geometry(
    t: &ID2D1RenderTarget,
    front_cx: f32,
    back_cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    s: f32,
) -> Option<ID2D1PathGeometry> {
    const K: f32 = 0.552_284_8;
    let factory = unsafe { t.GetFactory() }.ok()?;
    let geo = unsafe { factory.CreatePathGeometry() }.ok()?;
    let sink = unsafe { geo.Open() }.ok()?;
    let pt = |x: f32, y: f32| Vector2 { x: x * s, y: y * s };
    let kx = rx * K;
    let ky = ry * K;
    unsafe {
        sink.BeginFigure(pt(back_cx, cy - ry), D2D1_FIGURE_BEGIN_FILLED);
        // Back right half-ellipse: top -> right -> bottom
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(back_cx + kx, cy - ry),
            point2: pt(back_cx + rx, cy - ky),
            point3: pt(back_cx + rx, cy),
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(back_cx + rx, cy + ky),
            point2: pt(back_cx + kx, cy + ry),
            point3: pt(back_cx, cy + ry),
        });
        // Bottom edge forward
        sink.AddLine(pt(front_cx, cy + ry));
        // Front right half-ellipse: bottom -> right -> top
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(front_cx + kx, cy + ry),
            point2: pt(front_cx + rx, cy + ky),
            point3: pt(front_cx + rx, cy),
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(front_cx + rx, cy - ky),
            point2: pt(front_cx + kx, cy - ry),
            point3: pt(front_cx, cy - ry),
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close().ok()?;
    }
    Some(geo)
}

fn push_geometry_mask(
    t: &ID2D1RenderTarget,
    geom: &ID2D1Geometry,
    bounds: D2D_RECT_F,
    opacity: f32,
) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Layer> {
    let layer = unsafe { t.CreateLayer(None) }.ok()?;
    let mut params = D2D1_LAYER_PARAMETERS {
        contentBounds: bounds,
        geometricMask: std::mem::ManuallyDrop::new(Some(geom.clone())),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: opacity.clamp(0.0, 1.0),
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS_NONE,
    };
    unsafe {
        t.PushLayer(&params, &layer);
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
    Some(layer)
}

#[allow(clippy::too_many_arguments)]
fn draw_barrel_texture(
    t: &ID2D1RenderTarget,
    cat: GlassFilterCategory,
    front_cx: f32,
    depth: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    en: f32,
    s: f32,
) {
    let top_y = cy - ry;
    let h = ry * 2.0;
    let right_x_at = |cx: f32, y_norm: f32| -> f32 {
        let ny = (y_norm * 2.0 - 1.0).clamp(-1.0, 1.0);
        cx + rx * (1.0 - ny * ny).max(0.0).sqrt()
    };

    match cat {
        GlassFilterCategory::Mask => {
            // 无纹饰 · Turned satin gunmetal + crisp twin chamfered rim rings
            for u in [0.22_f32, 0.78] {
                let mut prev = (0.0_f32, 0.0_f32);
                let steps = 18;
                for k in 0..=steps {
                    let yn = k as f32 / steps as f32;
                    let x = right_x_at(front_cx + depth * u, yn);
                    let y = top_y + h * yn;
                    if k > 0 {
                        let lum = metal_light(yn);
                        draw_line(t, prev, (x, y), c_white(lum * 0.42 * en), 0.75, s);
                    }
                    prev = (x, y);
                }
            }
        }
        GlassFilterCategory::Comprehensive => {
            // 密集竖纹 · Dense vertical flutes wrapping along curved brass barrel
            let flute_count = 6usize;
            let steps = 18usize;
            for f in 0..flute_count {
                let u = (f as f32 + 0.5) / flute_count as f32;
                let mut prev = (0.0_f32, 0.0_f32);
                for k in 0..=steps {
                    let yn = k as f32 / steps as f32;
                    let x = right_x_at(front_cx + depth * u, yn);
                    let y = top_y + h * yn;
                    if k > 0 {
                        let lum = metal_light(yn);
                        draw_line(
                            t,
                            (prev.0 - 0.55, prev.1),
                            (x - 0.55, y),
                            c_rgba([0x1A, 0x10, 0x04], 0.58 * en),
                            0.95,
                            s,
                        );
                        draw_line(
                            t,
                            (prev.0 + 0.55, prev.1),
                            (x + 0.55, y),
                            c_rgba([0xFF, 0xF2, 0xC0], lum * 0.72 * en),
                            0.85,
                            s,
                        );
                    }
                    prev = (x, y);
                }
            }
        }
        GlassFilterCategory::Basic => {
            // 横纹 · 15 precision horizontal lathe grooves
            let count = 15usize;
            for k in 1..count {
                let yn = k as f32 / count as f32;
                let y = top_y + h * yn;
                let x0 = right_x_at(front_cx, yn) - 0.5;
                let x1 = x0 + depth + 1.0;
                let lum = metal_light(yn);
                draw_line(
                    t,
                    (x0, y - 0.55),
                    (x1, y - 0.55),
                    c_rgba([0x10, 0x14, 0x1A], 0.52 * en),
                    0.85,
                    s,
                );
                draw_line(
                    t,
                    (x0, y + 0.55),
                    (x1, y + 0.55),
                    c_white(lum * 0.74 * en),
                    0.75,
                    s,
                );
            }
        }
        GlassFilterCategory::Optical => {
            // 细密斜纹 · Diagonal machined diamond knurling cuts
            let cuts = 14isize;
            for k in -2..cuts {
                let y_start = top_y + h * (k as f32 / (cuts - 2) as f32);
                let y_end = y_start + depth * 0.92;
                let yn_mid = ((y_start + y_end) * 0.5 - top_y) / h.max(1.0);
                let lum = metal_light(yn_mid);
                let x0 = front_cx + rx * 0.25;
                let x1 = front_cx + rx + depth + 1.0;
                draw_line(
                    t,
                    (x0, y_start),
                    (x1, y_end),
                    c_rgba([0x0E, 0x14, 0x1C], 0.44 * en),
                    0.85,
                    s,
                );
                draw_line(
                    t,
                    (x0, y_start + 0.85),
                    (x1, y_end + 0.85),
                    c_rgba([0xE8, 0xF6, 0xFF], lum * 0.64 * en),
                    0.72,
                    s,
                );
            }
        }
        GlassFilterCategory::Volumetric => {
            // 波浪纹 · Smooth sinusoidal vertical wave ridges wrapping along bronze barrel
            let ridge_count = 5usize;
            let steps = 24usize;
            for f in 0..ridge_count {
                let u = (f as f32 + 0.5) / ridge_count as f32;
                let mut prev = (0.0_f32, 0.0_f32);
                for k in 0..=steps {
                    let yn = k as f32 / steps as f32;
                    let wave = (yn * std::f32::consts::PI * 6.0).sin() * 1.45;
                    let x = right_x_at(front_cx + depth * u, yn) + wave;
                    let y = top_y + h * yn;
                    if k > 0 {
                        let lum = metal_light(yn);
                        draw_line(
                            t,
                            (prev.0 - 0.65, prev.1),
                            (x - 0.65, y),
                            c_rgba([0x24, 0x10, 0x06], 0.54 * en),
                            1.0,
                            s,
                        );
                        draw_line(
                            t,
                            (prev.0 + 0.65, prev.1),
                            (x + 0.65, y),
                            c_rgba([0xFF, 0xE2, 0xBE], lum * 0.78 * en),
                            0.9,
                            s,
                        );
                    }
                    prev = (x, y);
                }
            }
        }
        GlassFilterCategory::Custom => {
            // 精密刻度环 · Laser-etched silver micrometer Vernier ticks on black titanium
            let ticks = 19usize;
            for k in 1..ticks {
                let yn = k as f32 / ticks as f32;
                let y = top_y + h * yn;
                let major = k % 3 == 0;
                let x_edge = right_x_at(front_cx, yn);
                let len = if major { depth * 0.72 } else { depth * 0.40 };
                let lum = metal_light(yn);
                draw_line(
                    t,
                    (x_edge + 1.0, y),
                    (x_edge + 1.0 + len, y),
                    c_rgba([0xDC, 0xE8, 0xF8], (0.34 + lum * 0.56) * en),
                    if major { 0.95 } else { 0.68 },
                    s,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glass_face_interior(
    t: &ID2D1RenderTarget,
    layer: &GlassFilterLayer,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    en: f32,
    s: f32,
) {
    let base_rect = DipRect::new(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
    // Base optical glass fill per filter kind
    let stops: Vec<(f32, D2D1_COLOR_F)> = match layer.kind {
        GlassFilterKind::ShapeMask => vec![
            (0.0, c_rgba([0x20, 0x24, 0x2B], 0.96 * en)),
            (1.0, c_rgba([0x0D, 0x10, 0x15], 0.98 * en)),
        ],
        GlassFilterKind::EdgeBevel => vec![
            (0.0, c_rgba([0xB8, 0xE8, 0xFF], 0.80 * en)),
            (0.55, c_rgba([0x3A, 0x8A, 0xC4], 0.62 * en)),
            (1.0, c_rgba([0x1B, 0x42, 0x70], 0.82 * en)),
        ],
        GlassFilterKind::MacroLens => vec![
            (0.0, c_rgba([0xD4, 0xF2, 0xFF], 0.82 * en)),
            (0.45, c_rgba([0x54, 0xA2, 0xDA], 0.66 * en)),
            (1.0, c_rgba([0x1A, 0x4C, 0x80], 0.82 * en)),
        ],
        GlassFilterKind::OpticalMosaic => vec![
            (0.0, c_rgba([0xA8, 0xD2, 0xEE], 0.78 * en)),
            (0.5, c_rgba([0x4C, 0x7A, 0xA2], 0.68 * en)),
            (1.0, c_rgba([0x24, 0x3C, 0x56], 0.80 * en)),
        ],
        GlassFilterKind::PebbleRipple => vec![
            (0.0, c_rgba([0xAE, 0xEA, 0xF6], 0.78 * en)),
            (0.5, c_rgba([0x3C, 0x8E, 0xAA], 0.66 * en)),
            (1.0, c_rgba([0x18, 0x46, 0x5A], 0.80 * en)),
        ],
        GlassFilterKind::FrostedBlur | GlassFilterKind::MistHaze => vec![
            (0.0, c_rgba([0xF2, 0xF6, 0xFA], 0.84 * en)),
            (0.55, c_rgba([0xC2, 0xCE, 0xDC], 0.74 * en)),
            (1.0, c_rgba([0x8E, 0x9E, 0xB2], 0.82 * en)),
        ],
        GlassFilterKind::GlareHighlight => vec![
            (0.0, c_rgba([0xB6, 0xF5, 0xE6], 0.74 * en)),
            (0.45, c_rgba([0x3E, 0xA2, 0xB8], 0.66 * en)),
            (1.0, c_rgba([0x5A, 0x56, 0xB2], 0.80 * en)),
        ],
        GlassFilterKind::Tint => {
            let gel = layer.color.channels();
            vec![
                (0.0, c_rgba(mix_rgb(gel, [255, 255, 255], 0.30), 0.88 * en)),
                (0.55, c_rgba(gel, 0.84 * en)),
                (1.0, c_rgba(scale_rgb(gel, 0.44), 0.92 * en)),
            ]
        }
        GlassFilterKind::ScreenBright => {
            let gel = layer.color.channels();
            vec![
                (0.0, c_rgba(mix_rgb(gel, [255, 255, 255], 0.25), 0.90 * en)),
                (0.5, c_rgba(gel, 0.88 * en)),
                (1.0, c_rgba([0x66, 0x6C, 0x74], 0.92 * en)),
            ]
        }
        GlassFilterKind::Dimming => vec![
            (0.0, c_rgba([0x3C, 0x42, 0x4C], 0.90 * en)),
            (0.55, c_rgba([0x14, 0x17, 0x1C], 0.94 * en)),
            (1.0, c_rgba([0x0A, 0x0C, 0x10], 0.96 * en)),
        ],
        GlassFilterKind::ColorBalance => vec![
            (0.0, c_rgba([0xFF, 0x7E, 0x9C], 0.82 * en)),
            (0.5, c_rgba([0x5C, 0xD8, 0xA2], 0.78 * en)),
            (1.0, c_rgba([0x4C, 0x98, 0xF8], 0.84 * en)),
        ],
        GlassFilterKind::ToneCurve => vec![
            (0.0, c_rgba([0x1D, 0x22, 0x2E], 0.94 * en)),
            (1.0, c_rgba([0x0C, 0x0F, 0x16], 0.96 * en)),
        ],
        GlassFilterKind::LookVintage => vec![
            (0.0, c_rgba([0xF2, 0xD2, 0x9E], 0.82 * en)),
            (0.55, c_rgba([0xA6, 0x72, 0x3C], 0.80 * en)),
            (1.0, c_rgba([0x42, 0x26, 0x14], 0.88 * en)),
        ],
        GlassFilterKind::LookBlueHour => vec![
            (0.0, c_rgba([0x7A, 0xC8, 0xFF], 0.84 * en)),
            (0.55, c_rgba([0x28, 0x5C, 0xB8], 0.84 * en)),
            (1.0, c_rgba([0x14, 0x24, 0x5E], 0.92 * en)),
        ],
        GlassFilterKind::LookRoseViolet => vec![
            (0.0, c_rgba([0xFF, 0xBC, 0xDC], 0.84 * en)),
            (0.55, c_rgba([0xB4, 0x54, 0xB8], 0.82 * en)),
            (1.0, c_rgba([0x48, 0x1C, 0x68], 0.90 * en)),
        ],
        GlassFilterKind::LookWarmGold => vec![
            (0.0, c_rgba([0xFF, 0xE6, 0x96], 0.86 * en)),
            (0.55, c_rgba([0xD4, 0x8E, 0x28], 0.82 * en)),
            (1.0, c_rgba([0x5A, 0x34, 0x0E], 0.90 * en)),
        ],
        GlassFilterKind::LookMonoFilm => vec![
            (0.0, c_rgba([0xDC, 0xE0, 0xE6], 0.86 * en)),
            (0.55, c_rgba([0x68, 0x6E, 0x76], 0.86 * en)),
            (1.0, c_rgba([0x1E, 0x22, 0x28], 0.92 * en)),
        ],
        GlassFilterKind::LookTealCinema => vec![
            (0.0, c_rgba([0x66, 0xD8, 0xD2], 0.84 * en)),
            (0.52, c_rgba([0x1C, 0x6C, 0x78], 0.84 * en)),
            (1.0, c_rgba([0xC8, 0x74, 0x32], 0.86 * en)),
        ],
        GlassFilterKind::MicroScratch => vec![
            (0.0, c_rgba([0xB8, 0xD4, 0xEC], 0.72 * en)),
            (0.55, c_rgba([0x4E, 0x6A, 0x88], 0.66 * en)),
            (1.0, c_rgba([0x24, 0x36, 0x4C], 0.78 * en)),
        ],
    };
    if let Some(gb) = make_linear_brush(
        t,
        (base_rect.x, base_rect.y),
        (base_rect.right(), base_rect.bottom()),
        &stops,
        s,
    ) {
        unsafe {
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        x: cx * s,
                        y: cy * s,
                    },
                    radiusX: rx * s,
                    radiusY: ry * s,
                },
                &gb,
            );
        }
    }

    // Filter-specific optical interior motifs
    match layer.kind {
        GlassFilterKind::ShapeMask => {
            let cut_r = match layer.mask_style {
                WindowCornerMask::Sharp => 0.0,
                WindowCornerMask::Rounded => 4.0,
                WindowCornerMask::Squircle => 5.5,
                WindowCornerMask::Chamfer => 1.5,
            };
            let win = DipRect::new(cx - rx * 0.50, cy - ry * 0.50, rx, ry);
            fill_round_grad(
                t,
                win,
                cut_r,
                (win.x, win.y),
                (win.right(), win.bottom()),
                &[
                    (0.0, c_rgba([0x96, 0xDC, 0xFF], 0.52 * en)),
                    (1.0, c_rgba([0x1C, 0x46, 0x6C], 0.34 * en)),
                ],
                Some((c_white(0.75 * en), 0.9)),
                s,
            );
        }
        GlassFilterKind::EdgeBevel => {
            if let Ok(b) =
                unsafe { t.CreateSolidColorBrush(&c_rgba([0xA8, 0xEE, 0xFF], 0.55 * en), None) }
            {
                unsafe {
                    t.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                x: cx * s,
                                y: cy * s,
                            },
                            radiusX: (rx - 2.2) * s,
                            radiusY: (ry - 2.8) * s,
                        },
                        &b,
                        1.8 * s,
                        None,
                    );
                }
            }
            draw_line(
                t,
                (cx - rx * 0.65, cy + ry * 0.45),
                (cx + rx * 0.72, cy - ry * 0.42),
                c_rgba([0xFF, 0xB8, 0x7A], 0.42 * en),
                1.0,
                s,
            );
        }
        GlassFilterKind::MacroLens => {
            // Curved convex/concave meniscus reflection arc
            if let Ok(factory) = unsafe { t.GetFactory() }
                && let Ok(geo) = unsafe { factory.CreatePathGeometry() }
                && let Ok(sink) = unsafe { geo.Open() }
            {
                let dir = if layer.param1 >= 0.0 { -1.0 } else { 1.0 };
                let pt = |x: f32, y: f32| Vector2 { x: x * s, y: y * s };
                unsafe {
                    sink.BeginFigure(
                        pt(cx + dir * rx * 0.12, cy - ry * 0.70),
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(cx + dir * rx * 0.68, cy - ry * 0.25),
                        point2: pt(cx + dir * rx * 0.68, cy + ry * 0.25),
                        point3: pt(cx + dir * rx * 0.12, cy + ry * 0.70),
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                }
                if let Ok(b) = unsafe { t.CreateSolidColorBrush(&c_white(0.55 * en), None) } {
                    unsafe { t.DrawGeometry(&geo, &b, 1.5 * s, None) };
                }
            }
        }
        GlassFilterKind::OpticalMosaic => {
            let cols = 3usize;
            let rows = 5usize;
            let cw = rx * 2.0 / cols as f32;
            let ch = ry * 2.0 / rows as f32;
            for gy in 0..rows {
                for gx in 0..cols {
                    let x0 = cx - rx + gx as f32 * cw;
                    let y0 = cy - ry + gy as f32 * ch;
                    if (gx + gy) % 2 == 0 {
                        fill_round(
                            t,
                            DipRect::new(x0 + 0.5, y0 + 0.5, cw - 1.0, ch - 1.0),
                            0.5,
                            c_white(0.14 * en),
                            None,
                            s,
                        );
                    }
                    draw_line(
                        t,
                        (x0, y0),
                        (x0 + cw, y0),
                        c_rgba([0x10, 0x20, 0x30], 0.28 * en),
                        0.6,
                        s,
                    );
                    draw_line(
                        t,
                        (x0, y0),
                        (x0, y0 + ch),
                        c_rgba([0x10, 0x20, 0x30], 0.24 * en),
                        0.6,
                        s,
                    );
                }
            }
        }
        GlassFilterKind::PebbleRipple => {
            for k in 0..4 {
                let y0 = cy - ry * 0.62 + k as f32 * ry * 0.42;
                if let Ok(factory) = unsafe { t.GetFactory() }
                    && let Ok(geo) = unsafe { factory.CreatePathGeometry() }
                    && let Ok(sink) = unsafe { geo.Open() }
                {
                    let pt = |x: f32, y: f32| Vector2 { x: x * s, y: y * s };
                    unsafe {
                        sink.BeginFigure(pt(cx - rx, y0 + 2.0), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                            point1: pt(cx - rx * 0.35, y0 - 5.0),
                            point2: pt(cx + rx * 0.35, y0 + 5.5),
                            point3: pt(cx + rx, y0 - 1.0),
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                    }
                    if let Ok(b) = unsafe { t.CreateSolidColorBrush(&c_white(0.45 * en), None) } {
                        unsafe { t.DrawGeometry(&geo, &b, 1.15 * s, None) };
                    }
                }
            }
        }
        GlassFilterKind::ScreenBright => {
            // Crisp diagonal split: upper-left colored tint vs lower-right grayscale
            if let Ok(factory) = unsafe { t.GetFactory() }
                && let Ok(geo) = unsafe { factory.CreatePathGeometry() }
                && let Ok(sink) = unsafe { geo.Open() }
            {
                let pt = |x: f32, y: f32| Vector2 { x: x * s, y: y * s };
                unsafe {
                    sink.BeginFigure(pt(cx - rx * 1.1, cy + ry * 0.7), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(cx + rx * 1.1, cy - ry * 0.7));
                    sink.AddLine(pt(cx + rx * 1.2, cy + ry * 1.2));
                    sink.AddLine(pt(cx - rx * 1.2, cy + ry * 1.2));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                }
                if let Ok(b) =
                    unsafe { t.CreateSolidColorBrush(&c_rgba([0x72, 0x78, 0x80], 0.88 * en), None) }
                {
                    unsafe { t.FillGeometry(&geo, &b, None) };
                }
            }
            draw_line(
                t,
                (cx - rx, cy + ry * 0.62),
                (cx + rx, cy - ry * 0.62),
                c_white(0.68 * en),
                0.9,
                s,
            );
        }
        GlassFilterKind::MicroScratch => {
            draw_line(
                t,
                (cx - rx * 0.7, cy - ry * 0.45),
                (cx + rx * 0.7, cy + ry * 0.08),
                c_white(0.68 * en),
                0.85,
                s,
            );
            draw_line(
                t,
                (cx - rx * 0.6, cy + ry * 0.35),
                (cx + rx * 0.8, cy - ry * 0.12),
                c_white(0.54 * en),
                0.75,
                s,
            );
            draw_line(
                t,
                (cx - rx * 0.5, cy + ry * 0.60),
                (cx + rx * 0.6, cy + ry * 0.28),
                c_white(0.42 * en),
                0.7,
                s,
            );
        }
        GlassFilterKind::ToneCurve => {
            let mut prev = (0.0_f32, 0.0_f32);
            for k in 0..=14 {
                let u = k as f32 / 14.0;
                let v = eval_curve_cpu(u, &layer.curve_master);
                let px = cx - rx * 0.78 + rx * 1.56 * u;
                let py = cy + ry * 0.66 - ry * 1.32 * v;
                if k > 0 {
                    draw_line(
                        t,
                        prev,
                        (px, py),
                        c_rgba(layer.kind.accent_rgb(), 0.98 * en),
                        1.5,
                        s,
                    );
                }
                prev = (px, py);
            }
        }
        GlassFilterKind::FrostedBlur | GlassFilterKind::MistHaze => {
            draw_circle(
                t,
                cx - rx * 0.2,
                cy - ry * 0.2,
                rx * 0.75,
                c_white(0.20 * en),
                s,
            );
            draw_circle(
                t,
                cx + rx * 0.25,
                cy + ry * 0.3,
                rx * 0.62,
                c_white(0.14 * en),
                s,
            );
        }
        GlassFilterKind::GlareHighlight => {
            draw_circle(
                t,
                cx - rx * 0.18,
                cy - ry * 0.28,
                2.4,
                c_white(0.90 * en),
                s,
            );
            draw_line(
                t,
                (cx - rx * 0.18 - 6.0, cy - ry * 0.28),
                (cx - rx * 0.18 + 6.0, cy - ry * 0.28),
                c_white(0.75 * en),
                0.9,
                s,
            );
            draw_line(
                t,
                (cx - rx * 0.18, cy - ry * 0.28 - 8.0),
                (cx - rx * 0.18, cy - ry * 0.28 + 8.0),
                c_white(0.75 * en),
                0.9,
                s,
            );
        }
        _ => {}
    }

    // Sharp multi-band diagonal studio glass reflection (inspired by schematic!)
    if let Ok(factory) = unsafe { t.GetFactory() }
        && let Ok(geo) = unsafe { factory.CreatePathGeometry() }
        && let Ok(sink) = unsafe { geo.Open() }
    {
        let pt = |x: f32, y: f32| Vector2 { x: x * s, y: y * s };
        unsafe {
            // Primary angled light reflection band
            sink.BeginFigure(pt(cx - rx * 1.15, cy + ry * 0.20), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(cx + rx * 0.90, cy - ry * 0.98));
            sink.AddLine(pt(cx + rx * 1.15, cy - ry * 0.62));
            sink.AddLine(pt(cx - rx * 0.72, cy + ry * 0.62));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            // Secondary crisp thin highlight ribbon
            sink.BeginFigure(pt(cx - rx * 0.55, cy + ry * 0.72), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(cx + rx * 1.05, cy - ry * 0.36));
            sink.AddLine(pt(cx + rx * 1.15, cy - ry * 0.16));
            sink.AddLine(pt(cx - rx * 0.42, cy + ry * 0.92));
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
        }
        if let Some(refl_brush) = make_linear_brush(
            t,
            (cx - rx, cy - ry),
            (cx + rx, cy + ry),
            &[
                (0.0, c_white(0.42 * en)),
                (0.5, c_rgba([0xD4, 0xF4, 0xFF], 0.26 * en)),
                (1.0, c_white(0.10 * en)),
            ],
            s,
        ) {
            unsafe { t.FillGeometry(&geo, &refl_brush, None) };
        }
    }
}

fn draw_optical_element(
    t: &ID2D1RenderTarget,
    layer: &GlassFilterLayer,
    r: DipRect,
    selected: bool,
    hov: bool,
    s: f32,
) {
    let cat = layer.kind.category();
    let acc = layer.kind.accent_rgb();
    let en = if layer.enabled { 1.0_f32 } else { 0.34_f32 };
    let post_x = r.x + r.width * 0.5;
    let cy = r.y + r.height * 0.5;
    let ry = (r.height * 0.48).clamp(28.0, 42.0);
    let rx = (ry * 0.45).clamp(13.0, 19.0);
    let depth = (rx * 0.72).clamp(10.0, 14.5);
    let front_cx = post_x - depth * 0.44;
    let back_cx = front_cx + depth;
    let bbox = D2D_RECT_F {
        left: (front_cx - rx - 4.0) * s,
        top: (cy - ry - 4.0) * s,
        right: (back_cx + rx + 4.0) * s,
        bottom: (cy + ry + 4.0) * s,
    };

    // Soft elliptical selection halo matching the round lens silhouette
    if selected && let Ok(hb) = unsafe { t.CreateSolidColorBrush(&c_rgba(acc, 0.18), None) } {
        unsafe {
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        x: (post_x + 0.5) * s,
                        y: cy * s,
                    },
                    radiusX: (rx + depth * 0.58 + 3.5) * s,
                    radiusY: (ry + 3.5) * s,
                },
                &hb,
            );
        }
    }

    // Machined dark cradle saddle clamp gripping the bottom of the lens barrel
    let saddle_y = cy + ry - 3.0;
    fill_round_grad(
        t,
        DipRect::new(post_x - 8.5, saddle_y, 17.0, 6.2),
        2.0,
        (post_x, saddle_y),
        (post_x, saddle_y + 6.2),
        &[
            (0.0, c_rgba([0x5A, 0x62, 0x70], en)),
            (0.45, c_rgba([0x24, 0x2A, 0x33], en)),
            (1.0, c_rgba([0x10, 0x13, 0x18], en)),
        ],
        Some((c_white(0.24 * en), 0.7)),
        s,
    );

    // 1. Cylindrical outer metallic barrel band + category-specific machined texture
    let metal_stops = metallic_cylinder_stops(cat, en);
    if let Some(band_geo) = make_barrel_band_geometry(t, front_cx, back_cx, cy, rx, ry, s) {
        if let Some(mb) =
            make_linear_brush(t, (front_cx, cy - ry), (front_cx, cy + ry), &metal_stops, s)
        {
            unsafe { t.FillGeometry(&band_geo, &mb, None) };
        }
        if let Ok(mask) = band_geo.cast::<ID2D1Geometry>()
            && let Some(_layer) = push_geometry_mask(t, &mask, bbox, 1.0)
        {
            draw_barrel_texture(t, cat, front_cx, depth, cy, rx, ry, en, s);
            unsafe { t.PopLayer() };
        }
        // Crisp dark AO contour + metallic outer highlight
        if let Ok(ao) = unsafe { t.CreateSolidColorBrush(&c_rgba([0x08, 0x0A, 0x0E], 0.65), None) }
        {
            unsafe { t.DrawGeometry(&band_geo, &ao, 1.0 * s, None) };
        }
    }

    // 2. Front metallic bezel ring (ellipse sharing the same anisotropic alloy gradient)
    let front_ell = D2D1_ELLIPSE {
        point: Vector2 {
            x: front_cx * s,
            y: cy * s,
        },
        radiusX: rx * s,
        radiusY: ry * s,
    };
    if let Some(fb) =
        make_linear_brush(t, (front_cx, cy - ry), (front_cx, cy + ry), &metal_stops, s)
    {
        unsafe { t.FillEllipse(&front_ell, &fb) };
    }
    let rim_col = if selected {
        c_rgba(acc, 0.98)
    } else if hov {
        c_white(0.90)
    } else {
        c_rgba(barrel_alloy(cat).1, 0.56 * en)
    };
    if let Ok(rb) = unsafe { t.CreateSolidColorBrush(&rim_col, None) } {
        unsafe {
            t.DrawEllipse(
                &front_ell,
                &rb,
                (if selected { 1.45 } else { 0.95 }) * s,
                None,
            )
        };
    }

    // 3. Recessed dark threaded retaining flange ring
    let flange_rx = (rx - 1.9).max(6.0);
    let flange_ry = (ry - 2.1).max(12.0);
    if let Ok(flange_b) =
        unsafe { t.CreateSolidColorBrush(&c_rgba([0x0E, 0x11, 0x16], 0.90 * en), None) }
    {
        unsafe {
            t.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        x: front_cx * s,
                        y: cy * s,
                    },
                    radiusX: flange_rx * s,
                    radiusY: flange_ry * s,
                },
                &flange_b,
            );
        }
    }

    // 4. Optical glass lens face clipped strictly inside the recessed metal ring
    let glass_rx = (rx - 2.7).max(5.0);
    let glass_ry = (ry - 3.0).max(10.0);
    let glass_ell = D2D1_ELLIPSE {
        point: Vector2 {
            x: front_cx * s,
            y: cy * s,
        },
        radiusX: glass_rx * s,
        radiusY: glass_ry * s,
    };
    if let Ok(factory) = unsafe { t.GetFactory() }
        && let Ok(eg) = unsafe { factory.CreateEllipseGeometry(&glass_ell) }
        && let Ok(mask) = eg.cast::<ID2D1Geometry>()
        && let Some(_layer) = push_geometry_mask(t, &mask, bbox, 1.0)
    {
        draw_glass_face_interior(t, layer, front_cx, cy, glass_rx, glass_ry, en, s);
        unsafe { t.PopLayer() };
    }
    // Fine inner meniscus rim glint
    if let Ok(gb) = unsafe { t.CreateSolidColorBrush(&c_white(0.36 * en), None) } {
        unsafe { t.DrawEllipse(&glass_ell, &gb, 0.75 * s, None) };
    }

    if !layer.enabled {
        draw_line(
            t,
            (front_cx - rx * 0.7, cy - ry * 0.7),
            (back_cx + rx * 0.5, cy + ry * 0.7),
            c_rgba([0xFF, 0x5E, 0x5E], 0.80),
            1.6,
            s,
        );
    }
}

fn eval_curve_cpu(x: f32, pts: &[f32; 5]) -> f32 {
    let xc = x.clamp(0.0, 1.0) * 4.0;
    let cr = |p0: f32, p1: f32, p2: f32, p3: f32, t: f32| -> f32 {
        let t2 = t * t;
        let t3 = t2 * t;
        0.5 * ((2.0 * p1)
            + (-p0 + p2) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
    };
    let y = if xc < 1.0 {
        cr(pts[0] - (pts[1] - pts[0]), pts[0], pts[1], pts[2], xc)
    } else if xc < 2.0 {
        cr(pts[0], pts[1], pts[2], pts[3], xc - 1.0)
    } else if xc < 3.0 {
        cr(pts[1], pts[2], pts[3], pts[4], xc - 2.0)
    } else {
        cr(pts[2], pts[3], pts[4], pts[4] + (pts[4] - pts[3]), xc - 3.0)
    };
    y.clamp(0.0, 1.0)
}

fn draw_kind_glyph(t: &ID2D1RenderTarget, kind: GlassFilterKind, cx: f32, cy: f32, s: f32) {
    let col = c_rgba(kind.accent_rgb(), 0.95);
    match kind {
        GlassFilterKind::ShapeMask => {
            fill_round(
                t,
                DipRect::new(cx - 10.0, cy - 8.0, 20.0, 16.0),
                5.0,
                c_rgba(kind.accent_rgb(), 0.18),
                Some((col, 1.6)),
                s,
            );
        }
        GlassFilterKind::EdgeBevel => {
            fill_round(
                t,
                DipRect::new(cx - 10.0, cy - 8.0, 20.0, 16.0),
                3.0,
                c_rgba([0x4C, 0xC2, 0xFF], 0.16),
                Some((c_rgba([0x80, 0xE5, 0xFF], 0.9), 1.6)),
                s,
            );
            draw_line(
                t,
                (cx - 6.0, cy - 5.0),
                (cx + 6.0, cy + 5.0),
                c_white(0.75),
                1.4,
                s,
            );
        }
        GlassFilterKind::OpticalMosaic => {
            for r in 0..2 {
                for c in 0..2 {
                    fill_round(
                        t,
                        DipRect::new(
                            cx - 9.5 + c as f32 * 10.5,
                            cy - 8.5 + r as f32 * 9.5,
                            8.5,
                            7.5,
                        ),
                        1.5,
                        c_rgba(
                            kind.accent_rgb(),
                            if (r + c) % 2 == 0 { 0.40 } else { 0.18 },
                        ),
                        Some((col, 1.1)),
                        s,
                    );
                }
            }
        }
        GlassFilterKind::PebbleRipple => {
            stroke_circle(t, cx - 3.5, cy + 1.0, 6.0, col, 1.4, s);
            stroke_circle(
                t,
                cx + 4.5,
                cy - 2.0,
                4.5,
                c_rgba(kind.accent_rgb(), 0.72),
                1.3,
                s,
            );
            draw_circle(t, cx - 3.5, cy + 1.0, 2.0, c_white(0.55), s);
        }
        GlassFilterKind::MacroLens => {
            stroke_circle(t, cx, cy, 8.5, col, 1.6, s);
            draw_line(
                t,
                (cx - 5.0, cy - 3.0),
                (cx - 1.5, cy - 5.5),
                c_white(0.75),
                1.4,
                s,
            );
        }
        GlassFilterKind::ToneCurve => {
            draw_line(t, (cx - 9.0, cy + 7.0), (cx - 3.0, cy + 5.0), col, 1.6, s);
            draw_line(t, (cx - 3.0, cy + 5.0), (cx + 3.0, cy - 4.0), col, 1.6, s);
            draw_line(t, (cx + 3.0, cy - 4.0), (cx + 9.0, cy - 7.0), col, 1.6, s);
            draw_circle(t, cx - 3.0, cy + 5.0, 2.0, c_white(0.95), s);
            draw_circle(t, cx + 3.0, cy - 4.0, 2.0, c_white(0.95), s);
        }
        GlassFilterKind::FrostedBlur => {
            stroke_circle(t, cx, cy, 8.0, c_rgba(kind.accent_rgb(), 0.35), 1.8, s);
            stroke_circle(t, cx, cy, 4.5, c_rgba(kind.accent_rgb(), 0.65), 1.6, s);
            draw_circle(t, cx, cy, 2.0, c_white(0.85), s);
        }
        GlassFilterKind::MistHaze => {
            for (dx, dy) in [
                (-6.0, -3.0),
                (0.0, -5.0),
                (6.0, -1.0),
                (-4.0, 3.0),
                (3.0, 4.0),
            ] {
                draw_circle(t, cx + dx, cy + dy, 2.2, c_rgba(kind.accent_rgb(), 0.68), s);
            }
        }
        GlassFilterKind::MicroScratch => {
            draw_line(t, (cx - 9.0, cy + 6.0), (cx + 5.0, cy - 7.0), col, 1.3, s);
            draw_line(
                t,
                (cx - 4.0, cy + 7.0),
                (cx + 9.0, cy - 4.0),
                c_white(0.65),
                1.0,
                s,
            );
            draw_line(
                t,
                (cx - 8.0, cy - 2.0),
                (cx + 2.0, cy + 5.0),
                c_rgba(kind.accent_rgb(), 0.5),
                1.0,
                s,
            );
        }
        GlassFilterKind::GlareHighlight => {
            draw_line(t, (cx, cy - 9.0), (cx, cy + 9.0), c_white(0.92), 1.4, s);
            draw_line(t, (cx - 9.0, cy), (cx + 9.0, cy), c_white(0.92), 1.4, s);
            draw_circle(t, cx, cy, 2.8, col, s);
        }
        _ => {
            draw_circle(t, cx - 3.5, cy, 5.5, c_rgba(kind.accent_rgb(), 0.85), s);
            draw_circle(t, cx + 3.5, cy, 5.5, c_rgba([0xFF, 0xFF, 0xFF], 0.35), s);
        }
    }
}

fn draw_mask_preview_icon(
    t: &ID2D1RenderTarget,
    mode: WindowCornerMask,
    cx: f32,
    cy: f32,
    active: bool,
    s: f32,
) {
    let col = if active {
        c_rgba([0x4C, 0xC2, 0xFF], 1.0)
    } else {
        c_white(0.65)
    };
    let fill = if active {
        c_rgba([0x4C, 0xC2, 0xFF], 0.22)
    } else {
        c_white(0.06)
    };
    let r = DipRect::new(cx - 16.0, cy - 10.0, 32.0, 20.0);
    match mode {
        WindowCornerMask::Sharp => fill_round(t, r, 0.0, fill, Some((col, 1.5)), s),
        WindowCornerMask::Rounded => fill_round(t, r, 6.0, fill, Some((col, 1.5)), s),
        WindowCornerMask::Squircle => fill_round(t, r, 8.5, fill, Some((col, 1.6)), s),
        WindowCornerMask::Chamfer => {
            let cut = 5.5;
            let pts = [
                (r.x + cut, r.y),
                (r.right() - cut, r.y),
                (r.right(), r.y + cut),
                (r.right(), r.bottom() - cut),
                (r.right() - cut, r.bottom()),
                (r.x + cut, r.bottom()),
                (r.x, r.bottom() - cut),
                (r.x, r.y + cut),
            ];
            for i in 0..pts.len() {
                draw_line(t, pts[i], pts[(i + 1) % pts.len()], col, 1.5, s);
            }
        }
    }
}

pub fn draw_embedded_filter_axis(
    t: &ID2D1RenderTarget,
    text: &TextRenderer,
    bounds: DipRect,
    settings: &Settings,
    state: &EmbeddedFilterAxisState,
    accent_rgb: [u8; 3],
    s: f32,
) {
    let stack = &settings.glass_filters;

    let btn = |r: DipRect, label: &str, active: bool, hov: bool, danger: bool| {
        let fill = if active {
            c_rgba(accent_rgb, 0.28)
        } else if danger && hov {
            c_rgba([0xD1, 0x34, 0x38], 0.42)
        } else if hov {
            c_white(0.14)
        } else {
            c_white(0.06)
        };
        let stroke = if active {
            c_rgba(accent_rgb, 0.88)
        } else if danger {
            c_rgba([0xE8, 0x5A, 0x5E], 0.42)
        } else {
            c_white(0.15)
        };
        fill_round(t, r, 5.0, fill, Some((stroke, 1.0)), s);
        draw_text(
            t,
            text,
            label,
            r,
            11.0,
            WEIGHT_NORMAL,
            HAlign::Center,
            c_white(if active { 0.98 } else { 0.86 }),
            s,
        );
    };

    // --- 0. HEADER BAR ---
    let hdr = header_rect(bounds);
    let full_tag = if stack.layers.len() >= MAX_GLASS_FILTER_LAYERS {
        "（已满）"
    } else {
        ""
    };
    draw_text(
        t,
        text,
        &format!(
            "光学滤镜轴  ({}/{}){full_tag}",
            stack.layers.len(),
            MAX_GLASS_FILTER_LAYERS
        ),
        DipRect::new(hdr.x, hdr.y, 210.0, hdr.height),
        13.0,
        WEIGHT_SEMI_BOLD,
        HAlign::Left,
        c_white(0.94),
        s,
    );
    let preset_names = ["清透液态", "马赛克", "鹅卵石", "胶片蓝调", "重置默认"];
    for (i, label) in preset_names.iter().enumerate() {
        let is_hit = if i == 4 {
            state.hover == Hit::ResetAll
        } else {
            state.hover == Hit::Preset(i)
        };
        btn(preset_btn_rect(bounds, i), label, false, is_hit, false);
    }

    // --- 1. REALISTIC PHYSICS OPTICAL BENCH STAGE ---
    let st = stage_rect(bounds);
    fill_round_grad(
        t,
        st,
        8.0,
        (st.x, st.y),
        (st.x, st.bottom()),
        &[
            (0.0, c_rgba([0x14, 0x18, 0x20], 1.0)),
            (0.75, c_rgba([0x0D, 0x10, 0x16], 1.0)),
            (1.0, c_rgba([0x09, 0x0B, 0x10], 1.0)),
        ],
        Some((c_white(0.14), 1.0)),
        s,
    );
    draw_text(
        t,
        text,
        "物理实验光具座 · 上限 7 层，遮罩/透镜/马赛克等唯一 · 拖入添加，左右排序，右键或 × 删除",
        DipRect::new(st.x + 14.0, st.y + 6.0, st.width - 28.0, 18.0),
        10.5,
        WEIGHT_NORMAL,
        HAlign::Left,
        c_white(0.56),
        s,
    );

    // Anodized aluminum optical bench rail + machined end-blocks + rubber feet
    let rail_y = st.bottom() - 29.0;
    let rail_l = st.x + 18.0;
    let rail_r = st.right() - 18.0;
    let rail_w = (rail_r - rail_l).max(60.0);
    // Soft ambient shadow under the bench rail
    fill_round(
        t,
        DipRect::new(rail_l + 4.0, rail_y + 18.0, rail_w - 8.0, 5.0),
        2.5,
        c_rgba([0, 0, 0], 0.50),
        None,
        s,
    );
    // Machined end-blocks with rubber leveling feet
    for fx in [rail_l + 4.0, rail_r - 22.0] {
        fill_round_grad(
            t,
            DipRect::new(fx, rail_y + 11.0, 18.0, 9.0),
            2.0,
            (fx, rail_y + 11.0),
            (fx, rail_y + 20.0),
            &[
                (0.0, c_rgba([0x36, 0x3D, 0x48], 1.0)),
                (1.0, c_rgba([0x14, 0x17, 0x1E], 1.0)),
            ],
            Some((c_white(0.18), 0.8)),
            s,
        );
    }
    // Anodized aluminum rail body with vertical metallic sheen
    fill_round_grad(
        t,
        DipRect::new(rail_l, rail_y, rail_w, 13.0),
        2.6,
        (rail_l, rail_y),
        (rail_l, rail_y + 13.0),
        &[
            (0.0, c_rgba([0x5A, 0x64, 0x74], 1.0)),
            (0.20, c_rgba([0x36, 0x3E, 0x4B], 1.0)),
            (0.55, c_rgba([0x1E, 0x23, 0x2B], 1.0)),
            (1.0, c_rgba([0x2B, 0x31, 0x3B], 1.0)),
        ],
        Some((c_white(0.20), 0.9)),
        s,
    );
    // Crisp chamfered top bevel highlight
    draw_line(
        t,
        (rail_l + 2.0, rail_y + 1.2),
        (rail_r - 2.0, rail_y + 1.2),
        c_white(0.38),
        1.0,
        s,
    );
    // Dark recessed dovetail T-slot groove
    fill_round(
        t,
        DipRect::new(rail_l + 4.0, rail_y + 4.8, rail_w - 8.0, 3.4),
        1.0,
        c_rgba([0x0A, 0x0C, 0x11], 1.0),
        None,
        s,
    );
    // Etched Vernier ruler ticks along lower rail flange
    let tick_count = 44;
    for i in 1..tick_count {
        let tx = rail_l + 8.0 + (rail_w - 16.0) * (i as f32 / tick_count as f32);
        let major = i % 5 == 0;
        let th = if major { 6.5 } else { 3.5 };
        draw_line(
            t,
            (tx, rail_y + 13.0),
            (tx, rail_y + 13.0 + th),
            c_white(if major { 0.36 } else { 0.14 }),
            if major { 1.0 } else { 0.8 },
            s,
        );
    }

    // Left end: Flat minimalist side-view eye (`观察者`)
    let eye_x = st.x + 42.0;
    let ray_y = st.y + 104.0;
    draw_minimalist_eye(t, eye_x, ray_y, s);
    draw_text(
        t,
        text,
        "观察者",
        DipRect::new(eye_x - 24.0, ray_y + 18.0, 52.0, 16.0),
        10.0,
        WEIGHT_NORMAL,
        HAlign::Center,
        c_white(0.62),
        s,
    );

    // Right end: Illuminated target lightbox screen mounted on a rail carriage
    let scr_cx = st.right() - 56.0;
    let scr_rect = DipRect::new(scr_cx - 34.0, st.y + 42.0, 68.0, 114.0);
    draw_chrome_post_and_carriage(
        t,
        scr_cx,
        scr_rect.bottom(),
        rail_y,
        24.0,
        true,
        false,
        false,
        accent_rgb,
        1.0,
        s,
    );
    // Anodized bezel housing + 3D side edge
    fill_round_grad(
        t,
        DipRect::new(
            scr_rect.x + 3.0,
            scr_rect.y + 2.0,
            scr_rect.width,
            scr_rect.height,
        ),
        4.0,
        (scr_rect.x, scr_rect.y),
        (scr_rect.right(), scr_rect.bottom()),
        &[
            (0.0, c_rgba([0x28, 0x30, 0x3D], 1.0)),
            (1.0, c_rgba([0x0E, 0x12, 0x18], 1.0)),
        ],
        Some((c_white(0.24), 0.9)),
        s,
    );
    let landscape = super::filter_axis_preview::base_landscape_bgra();
    super::filter_axis_preview::draw_bgra_bitmap(
        t,
        scr_rect,
        super::filter_axis_preview::PREVIEW_W,
        super::filter_axis_preview::PREVIEW_H,
        landscape,
        4.0,
        s,
    );
    fill_round(
        t,
        scr_rect,
        4.0,
        c_rgba([0, 0, 0], 0.0),
        Some((c_rgba([0xA8, 0xDE, 0xF8], 0.72), 1.3)),
        s,
    );
    draw_text(
        t,
        text,
        "演示背景",
        DipRect::new(scr_rect.x, scr_rect.y + 2.0, scr_rect.width, 16.0),
        9.0,
        WEIGHT_SEMI_BOLD,
        HAlign::Center,
        c_white(0.92),
        s,
    );

    // Collimated optical axis ray passing through all elements from screen to eye
    draw_line(
        t,
        (eye_x + 11.0, ray_y),
        (scr_rect.x, ray_y),
        c_rgba([0x4C, 0xC2, 0xFF], 0.22),
        5.5,
        s,
    );
    draw_line(
        t,
        (eye_x + 11.0, ray_y),
        (scr_rect.x, ray_y),
        c_rgba([0xB4, 0xF2, 0xFF], 0.94),
        1.5,
        s,
    );

    // Realistic optical elements mounted on brushed-chrome posts & carriages
    let slices = slice_rects(st, stack.layers.len());
    for (i, (layer, r)) in stack.layers.iter().zip(slices.iter()).enumerate() {
        let selected = state.selected_idx == Some(i);
        let hov = state.hover == Hit::Slice(i) || state.hover == Hit::SliceRemove(i);
        let acc = layer.kind.accent_rgb();
        let lifted = if selected {
            DipRect::new(r.x, r.y - 4.0, r.width, r.height)
        } else {
            *r
        };
        let cx = lifted.x + lifted.width * 0.5;
        let elem_top = lifted.y + 10.0;
        let elem_bottom = lifted.bottom() - 28.0;
        let elem_h = (elem_bottom - elem_top).max(54.0);
        let elem_w = (lifted.width - 8.0).clamp(24.0, 44.0);
        let elem_rect = DipRect::new(cx - elem_w * 0.5, elem_top, elem_w, elem_h);

        let base_w = (lifted.width * 0.64).clamp(22.0, 34.0);
        let frac = (layer.intensity / layer.kind.intensity_limits().1.max(0.01)).clamp(0.0, 1.0);
        draw_chrome_post_and_carriage(
            t,
            cx,
            elem_bottom,
            rail_y,
            base_w,
            layer.enabled,
            selected,
            hov,
            acc,
            frac,
            s,
        );

        // Physical 3/4 circular metallic-barrel lens element
        draw_optical_element(t, layer, elem_rect, selected, hov, s);

        // Subtle bright glint where optical beam enters the curved glass lens face
        if layer.enabled {
            let ry_hit = (elem_rect.height * 0.48).clamp(28.0, 42.0);
            let rx_hit = (ry_hit * 0.45).clamp(13.0, 19.0);
            let depth_hit = (rx_hit * 0.72).clamp(10.0, 14.5);
            let front_cx = cx - depth_hit * 0.44;
            draw_circle(t, front_cx, ray_y, 2.0, c_rgba([0xD4, 0xF8, 0xFF], 0.85), s);
        }

        // Order index badge above top-left & short label pill below
        draw_text(
            t,
            text,
            &format!("#{}", i + 1),
            DipRect::new(lifted.x, lifted.y - 6.0, lifted.width - 14.0, 15.0),
            9.5,
            WEIGHT_SEMI_BOLD,
            HAlign::Left,
            c_rgba(acc, if layer.enabled { 0.95 } else { 0.38 }),
            s,
        );
        let pill = DipRect::new(lifted.x + 1.0, elem_bottom + 4.0, lifted.width - 2.0, 18.0);
        fill_round(
            t,
            pill,
            3.5,
            c_rgba([0x12, 0x17, 0x20], if layer.enabled { 0.90 } else { 0.65 }),
            Some((
                if selected {
                    c_rgba(acc, 0.72)
                } else {
                    c_white(0.10)
                },
                0.8,
            )),
            s,
        );
        draw_text(
            t,
            text,
            layer.kind.short_label(),
            pill,
            10.0,
            WEIGHT_SEMI_BOLD,
            HAlign::Center,
            c_white(if layer.enabled { 0.96 } else { 0.40 }),
            s,
        );

        if hov || selected {
            let rm = slice_remove_rect(lifted);
            let rm_hov = state.hover == Hit::SliceRemove(i);
            fill_round(
                t,
                rm,
                4.0,
                if rm_hov {
                    c_rgba([0xD1, 0x34, 0x38], 0.90)
                } else {
                    c_rgba([0x1A, 0x1F, 0x29], 0.90)
                },
                Some((c_white(0.24), 0.8)),
                s,
            );
            draw_text(
                t,
                text,
                "×",
                rm,
                10.5,
                WEIGHT_SEMI_BOLD,
                HAlign::Center,
                c_white(0.96),
                s,
            );
        }
    }

    // Insertion beam during drag
    if let Some(ins_idx) = state.drop_insert_idx {
        let gx = if slices.is_empty() {
            (eye_x + scr_rect.x) * 0.5
        } else if ins_idx == 0 {
            slices[0].x - 5.0
        } else if ins_idx >= slices.len() {
            slices.last().unwrap().right() + 5.0
        } else {
            (slices[ins_idx - 1].right() + slices[ins_idx].x) * 0.5
        };
        draw_line(
            t,
            (gx, st.y + 32.0),
            (gx, rail_y + 2.0),
            c_rgba([0x80, 0xE5, 0xFF], 1.0),
            3.0,
            s,
        );
    }

    // --- 2. SELECTED FILTER INSPECTOR ---
    let ins = inspector_rect(bounds);
    fill_round(
        t,
        ins,
        8.0,
        c_rgba([0x1A, 0x1D, 0x24], 1.0),
        Some((c_white(0.12), 1.0)),
        s,
    );
    if let Some(layer) = state.selected_idx.and_then(|i| stack.layers.get(i)) {
        let acc = layer.kind.accent_rgb();
        draw_circle(t, ins.x + 22.0, ins.y + 25.0, 5.0, c_rgba(acc, 1.0), s);
        draw_text(
            t,
            text,
            &format!(
                "{}  ·  {}",
                layer.kind.label(),
                layer.kind.category().label()
            ),
            DipRect::new(ins.x + 34.0, ins.y + 10.0, ins.width - 280.0, 22.0),
            13.5,
            WEIGHT_SEMI_BOLD,
            HAlign::Left,
            c_white(0.95),
            s,
        );
        draw_text(
            t,
            text,
            filter_description(layer.kind),
            DipRect::new(ins.x + 34.0, ins.y + 30.0, ins.width - 280.0, 16.0),
            10.5,
            WEIGHT_NORMAL,
            HAlign::Left,
            c_white(0.56),
            s,
        );
        btn(
            action_btn_rect(ins, 0),
            if layer.enabled {
                "已启用"
            } else {
                "已停用"
            },
            layer.enabled,
            state.hover == Hit::ToggleEnabled,
            false,
        );
        btn(
            action_btn_rect(ins, 1),
            "←",
            false,
            state.hover == Hit::MoveLeft,
            false,
        );
        btn(
            action_btn_rect(ins, 2),
            "→",
            false,
            state.hover == Hit::MoveRight,
            false,
        );
        btn(
            action_btn_rect(ins, 3),
            "重置",
            false,
            state.hover == Hit::ResetLayer,
            false,
        );
        btn(
            action_btn_rect(ins, 4),
            "删除",
            false,
            state.hover == Hit::DeleteLayer,
            true,
        );

        if layer.kind == GlassFilterKind::ShapeMask {
            for (i, mode) in WindowCornerMask::ALL.iter().enumerate() {
                let r = mask_card_rect(ins, i);
                let active = layer.mask_style == *mode;
                let hov = state.hover == Hit::MaskMode(i);
                fill_round(
                    t,
                    r,
                    6.0,
                    if active {
                        c_rgba([0x4C, 0xC2, 0xFF], 0.20)
                    } else if hov {
                        c_white(0.10)
                    } else {
                        c_white(0.04)
                    },
                    Some((
                        if active {
                            c_rgba([0x4C, 0xC2, 0xFF], 0.90)
                        } else {
                            c_white(0.14)
                        },
                        1.1,
                    )),
                    s,
                );
                draw_mask_preview_icon(t, *mode, r.x + r.width * 0.5, r.y + 24.0, active, s);
                draw_text(
                    t,
                    text,
                    mode.label(),
                    DipRect::new(r.x, r.y + 42.0, r.width, 18.0),
                    11.0,
                    WEIGHT_NORMAL,
                    HAlign::Center,
                    c_white(if active { 0.98 } else { 0.80 }),
                    s,
                );
            }
        }
        if matches!(
            layer.kind,
            GlassFilterKind::Tint | GlassFilterKind::ScreenBright
        ) {
            let (label, label_y, palette) = if layer.kind == GlassFilterKind::ScreenBright {
                (
                    format!("目标滤除色相  {}（灰色=全去色）", layer.color.hex()),
                    ins.y + 138.0,
                    &SCREEN_SWATCH_COLORS,
                )
            } else {
                (
                    format!("预设色板  {}", layer.color.hex()),
                    ins.y + 116.0,
                    &SWATCH_COLORS,
                )
            };
            draw_text(
                t,
                text,
                &label,
                DipRect::new(ins.x + 16.0, label_y, 280.0, 20.0),
                11.5,
                WEIGHT_NORMAL,
                HAlign::Left,
                c_white(0.76),
                s,
            );
            for (i, sw) in palette.iter().enumerate() {
                let r = swatch_rect(ins, layer.kind, i);
                let sel = *sw == layer.color;
                fill_round(
                    t,
                    r,
                    5.0,
                    c_rgba(sw.channels(), 1.0),
                    Some((
                        if sel { c_white(1.0) } else { c_white(0.24) },
                        if sel { 2.3 } else { 1.0 },
                    )),
                    s,
                );
            }
        }
        if layer.kind == GlassFilterKind::ToneCurve {
            for (i, ch) in CurveChannel::ALL.iter().enumerate() {
                btn(
                    curve_tab_rect(ins, i),
                    ch.label(),
                    state.curve_channel == *ch,
                    state.hover == Hit::CurveTab(i),
                    false,
                );
            }
            let cpresets = ["线性", "S 对比", "提亮", "暗调"];
            for (i, label) in cpresets.iter().enumerate() {
                btn(
                    curve_preset_rect(ins, i),
                    label,
                    false,
                    state.hover == Hit::CurvePreset(i),
                    false,
                );
            }
            let cb = curve_box_rect(bounds);
            fill_round(
                t,
                cb,
                6.0,
                c_rgba([0x0E, 0x11, 0x16], 1.0),
                Some((c_white(0.18), 1.0)),
                s,
            );
            for g in 1..4 {
                let gx = cb.x + cb.width * (g as f32 / 4.0);
                let gy = cb.y + cb.height * (g as f32 / 4.0);
                draw_line(t, (gx, cb.y), (gx, cb.bottom()), c_white(0.08), 1.0, s);
                draw_line(t, (cb.x, gy), (cb.right(), gy), c_white(0.08), 1.0, s);
            }
            draw_line(
                t,
                (cb.x + 10.0, cb.bottom() - 10.0),
                (cb.right() - 10.0, cb.y + 10.0),
                c_white(0.16),
                1.0,
                s,
            );
            let pts = channel_curve(layer, state.curve_channel);
            let cc = state.curve_channel.color();
            let mut prev = (0.0_f32, 0.0_f32);
            for st_i in 0..=36 {
                let u = st_i as f32 / 36.0;
                let v = eval_curve_cpu(u, pts);
                let px = cb.x + 10.0 + (cb.width - 20.0) * u;
                let py = cb.y + cb.height - 10.0 - (cb.height - 20.0) * v;
                if st_i > 0 {
                    draw_line(t, prev, (px, py), c_rgba(cc, 0.30), 4.0, s);
                    draw_line(t, prev, (px, py), c_rgba(cc, 0.98), 1.9, s);
                }
                prev = (px, py);
            }
            for (k, &yv) in pts.iter().enumerate() {
                let kx = cb.x + 10.0 + (cb.width - 20.0) * (k as f32 / 4.0);
                let ky = cb.y + cb.height - 10.0 - (cb.height - 20.0) * yv;
                draw_circle(t, kx, ky, 5.5, c_rgba(cc, 1.0), s);
                draw_circle(t, kx, ky, 2.2, c_rgba([0x0E, 0x11, 0x16], 1.0), s);
            }
        }
        // Sliders
        for (row, spec) in slider_specs(layer).iter().enumerate() {
            let sr = slider_rect(bounds, layer.kind, row);
            if layer.kind == GlassFilterKind::ToneCurve {
                draw_text(
                    t,
                    text,
                    spec.label,
                    DipRect::new(sr.x, sr.y - 24.0, sr.width, 18.0),
                    11.5,
                    WEIGHT_NORMAL,
                    HAlign::Left,
                    c_white(0.84),
                    s,
                );
            } else {
                draw_text(
                    t,
                    text,
                    spec.label,
                    DipRect::new(ins.x + 16.0, sr.y, 110.0, sr.height),
                    11.5,
                    WEIGHT_NORMAL,
                    HAlign::Left,
                    c_white(0.84),
                    s,
                );
            }
            let frac = ((spec.value - spec.min) / (spec.max - spec.min).max(1e-4)).clamp(0.0, 1.0);
            let cy = sr.y + sr.height * 0.5;
            fill_round(
                t,
                DipRect::new(sr.x, cy - 2.0, sr.width, 4.0),
                2.0,
                c_white(0.18),
                None,
                s,
            );
            fill_round(
                t,
                DipRect::new(sr.x, cy - 2.0, sr.width * frac, 4.0),
                2.0,
                c_rgba(acc, 0.95),
                None,
                s,
            );
            let tx = sr.x + sr.width * frac;
            draw_circle(t, tx, cy, 7.5, c_rgba(acc, 1.0), s);
            draw_circle(t, tx, cy, 2.8, c_white(1.0), s);
            let txt = if spec.is_percent {
                format!("{}%", (spec.value * 100.0).round() as i32)
            } else if spec.unit == "px" || spec.unit == "°" {
                format!("{}{}", spec.value.round() as i32, spec.unit)
            } else {
                format!("{:.2}", spec.value)
            };
            draw_text(
                t,
                text,
                &txt,
                DipRect::new(sr.right() + 12.0, sr.y, 58.0, sr.height),
                11.5,
                WEIGHT_NORMAL,
                HAlign::Left,
                c_white(0.76),
                s,
            );
        }
    } else {
        draw_text(
            t,
            text,
            "当前滤镜轴为空 · 点击下方滤镜卡片或直接拖入光学轴即可添加",
            ins,
            12.5,
            WEIGHT_NORMAL,
            HAlign::Center,
            c_white(0.55),
            s,
        );
    }

    // --- 3. FILTER LIBRARY DOCK (real HLSL 2:1 split previews, locked 16:10) ---
    let ty = tabs_y(bounds);
    draw_text(
        t,
        text,
        "滤镜库",
        DipRect::new(bounds.x + 2.0, ty, 54.0, DOCK_TABS_H),
        12.5,
        WEIGHT_SEMI_BOLD,
        HAlign::Left,
        c_white(0.90),
        s,
    );
    for (i, cat) in GlassFilterCategory::ALL.iter().enumerate() {
        let r = category_tab_rect(bounds, i);
        let active = state.active_category == *cat;
        let hov = state.hover == Hit::CategoryTab(i);
        btn(r, cat.label(), active, hov, false);
    }
    let dk = dock_rect(bounds);
    fill_round(
        t,
        dk,
        8.0,
        c_rgba([0x10, 0x13, 0x18], 1.0),
        Some((c_white(0.14), 1.0)),
        s,
    );
    let kinds = state.active_category.kinds();
    for (i, kind) in kinds.iter().enumerate() {
        let r = dock_card_rect(bounds, i, kinds.len());
        let hov = state.hover == Hit::DockCard(i);
        let acc = kind.accent_rgb();
        let already_added = kind.is_unique() && stack.contains_kind(*kind);
        let preview = super::filter_axis_preview::render_filter_preview_bgra(*kind);
        super::filter_axis_preview::draw_bgra_bitmap(
            t,
            r,
            super::filter_axis_preview::PREVIEW_W,
            super::filter_axis_preview::PREVIEW_H,
            &preview,
            6.0,
            s,
        );
        // Subtle top-right `已添加` pill for unique filters already on the bench
        if already_added {
            let tag = DipRect::new(r.right() - 48.0, r.y + 6.0, 42.0, 17.0);
            fill_round(
                t,
                tag,
                4.0,
                c_rgba([0x10, 0x14, 0x1B], 0.84),
                Some((c_rgba(acc, 0.82), 1.0)),
                s,
            );
            draw_text(
                t,
                text,
                "已添加",
                tag,
                9.0,
                WEIGHT_SEMI_BOLD,
                HAlign::Center,
                c_white(0.95),
                s,
            );
        }
        // Bottom translucent scrim so label & badge read crisply over any photo
        let scrim_h = if r.height < 86.0 { 22.0 } else { 26.0 };
        let scrim = DipRect::new(r.x, r.bottom() - scrim_h, r.width, scrim_h);
        fill_round(t, scrim, 5.0, c_rgba([0x0A, 0x0D, 0x12], 0.72), None, s);
        // Bottom-left filter name
        draw_text(
            t,
            text,
            kind.label(),
            DipRect::new(r.x + 8.0, scrim.y, (r.width - 36.0).max(24.0), scrim.height),
            if r.height < 86.0 { 10.5 } else { 11.4 },
            WEIGHT_SEMI_BOLD,
            HAlign::Left,
            c_white(0.96),
            s,
        );
        // Bottom-right circular filter glyph badge
        let badge_r = if r.height < 86.0 { 9.0 } else { 10.5 };
        let badge_cx = r.right() - badge_r - 6.0;
        let badge_cy = scrim.y + scrim.height * 0.5;
        draw_circle(
            t,
            badge_cx,
            badge_cy,
            badge_r,
            c_rgba([0x14, 0x18, 0x20], 0.86),
            s,
        );
        stroke_circle(
            t,
            badge_cx,
            badge_cy,
            badge_r,
            c_rgba(acc, if hov { 1.0 } else { 0.80 }),
            1.2,
            s,
        );
        let mut prev_xf = Matrix3x2::identity();
        unsafe { t.GetTransform(&mut prev_xf) };
        let g_scale = if r.height < 86.0 { 0.44 } else { 0.52 };
        let gx = badge_cx * s;
        let gy = badge_cy * s;
        let xf = Matrix3x2::translation(-gx, -gy)
            * Matrix3x2::scale(g_scale, g_scale)
            * Matrix3x2::translation(gx, gy);
        unsafe { t.SetTransform(&(xf * prev_xf)) };
        draw_kind_glyph(t, *kind, badge_cx, badge_cy, s);
        unsafe { t.SetTransform(&prev_xf) };

        // Card border (highlights on hover)
        fill_round(
            t,
            r,
            6.0,
            c_rgba([0, 0, 0], 0.0),
            Some((
                if hov {
                    c_rgba(acc, 0.96)
                } else {
                    c_white(0.22)
                },
                if hov { 1.8 } else { 1.0 },
            )),
            s,
        );
    }

    // Floating ghost card during drag from dock
    if let Some(DragKind::DockAdd {
        kind,
        cur_x,
        cur_y,
        dragging: true,
        ..
    }) = state.drag
    {
        let ghost = DipRect::new(cur_x - 50.0, cur_y - 26.0, 100.0, 52.0);
        fill_round(
            t,
            ghost,
            6.0,
            c_rgba(kind.accent_rgb(), 0.36),
            Some((c_white(0.95), 1.4)),
            s,
        );
        draw_text(
            t,
            text,
            kind.short_label(),
            ghost,
            12.0,
            WEIGHT_SEMI_BOLD,
            HAlign::Center,
            c_white(1.0),
            s,
        );
    }
}

/// Renders a standalone preview PNG for visual inspection and CLI verification.
pub fn render_standalone_png(path: &std::path::Path) -> Result<(), String> {
    let mut settings = Settings::default();
    let mut mask = GlassFilterLayer::default_for(GlassFilterKind::ShapeMask);
    mask.mask_style = WindowCornerMask::Squircle;
    let bevel = GlassFilterLayer::default_for(GlassFilterKind::EdgeBevel);
    let frost = GlassFilterLayer::default_for(GlassFilterKind::FrostedBlur);
    let screen = GlassFilterLayer::default_for(GlassFilterKind::ScreenBright);
    let mut lens = GlassFilterLayer::default_for(GlassFilterKind::MacroLens);
    lens.param1 = 0.85;
    let mut curve = GlassFilterLayer::default_for(GlassFilterKind::ToneCurve);
    curve.curve_master = [0.0, 0.17, 0.54, 0.85, 1.0];
    let look = GlassFilterLayer::default_for(GlassFilterKind::LookBlueHour);
    // Spans all 6 metallic barrel textures side by side.
    settings.glass_filters.layers = vec![mask, bevel, frost, screen, lens, curve, look];
    settings.glass_filters.sanitize();

    let state = EmbeddedFilterAxisState {
        selected_idx: Some(4),
        active_category: GlassFilterCategory::Volumetric,
        ..EmbeddedFilterAxisState::default()
    };

    let pad = 20.0;
    let bounds = DipRect::new(pad, pad, 620.0, STUDIO_HEIGHT_DIP);
    let w = (bounds.width + pad * 2.0) as u32;
    let h = (bounds.height + pad * 2.0) as u32;
    let _com = ComGuard::new();
    let surface = RenderSurface::new(w, h)?;
    let text = TextRenderer::new()?;
    surface.begin_draw();
    let bg = c_rgba(bicktop_core::SETTINGS_CONTENT_RGB, 1.0);
    unsafe { surface.target().Clear(Some(&bg)) };
    draw_embedded_filter_axis(
        surface.target(),
        &text,
        bounds,
        &settings,
        &state,
        [0x4C, 0xC2, 0xFF],
        1.0,
    );
    let pixels = surface.finish()?;
    let frame = Frame::from_bgra(w, h, pixels)?;
    crate::gfx::offscreen::write_png(&frame, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_cards_preserve_16_10_aspect_across_widths_and_categories() {
        for width in [620.0_f32, 960.0, 1280.0] {
            let bounds = DipRect::new(0.0, 0.0, width, STUDIO_HEIGHT_DIP);
            for cat in GlassFilterCategory::ALL {
                let total = cat.kinds().len();
                for i in 0..total {
                    let r = dock_card_rect(bounds, i, total);
                    let ratio = r.width / r.height.max(1.0);
                    assert!(
                        (ratio - 1.60).abs() < 0.02,
                        "card stretched at width={width} cat={cat:?} i={i}: {ratio}"
                    );
                    assert!(
                        r.right() <= dock_rect(bounds).right() + 0.5,
                        "card overflowed width={width} cat={cat:?} i={i}"
                    );
                }
            }
        }
    }
}
