//! Studio-grade embedded Optical Filter Axis editor rendered directly inside
//! Bicktop Settings (`主题 → 背板主题 → 液态玻璃滤镜轴`).

use std::time::{Duration, Instant};

use bicktop_core::{
    DEFAULT_IDENTITY_CURVE, GLASS_BEVEL_DIP_LIMITS, GLASS_BLUR_SIGMA_LIMITS,
    GLASS_DISPERSION_LIMITS, GLASS_GLARE_INTENSITY_LIMITS, GlassFilterCategory, GlassFilterKind,
    GlassFilterLayer, GlassFilterStack, LIQUID_GLASS_RADIUS_LIMITS, MAX_GLASS_FILTER_LAYERS,
    REFRACTION_STRENGTH_LIMITS, RgbColor, Settings, WindowCornerMask,
};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1RenderTarget};

use crate::gfx::ComGuard;
use crate::gfx::d2d::RenderSurface;
use crate::gfx::text::{HAlign, TextRenderer, TextStyle, VAlign, WEIGHT_NORMAL, WEIGHT_SEMI_BOLD};
use crate::render::Frame;

use super::layout::DipRect;

pub const STUDIO_HEIGHT_DIP: f32 = 708.0;
const HEADER_H: f32 = 34.0;
const STAGE_H: f32 = 212.0;
const INSPECTOR_H: f32 = 228.0;
const DOCK_TABS_H: f32 = 30.0;
const DOCK_CARDS_H: f32 = 176.0;
const GAP: f32 = 8.0;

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
    TogglePreviewCalibration,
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
    pub show_preview_calibration: bool,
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
            show_preview_calibration: true,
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
                if let Some(sw) = SWATCH_COLORS.get(i)
                    && let Some(l) = self
                        .selected_idx
                        .and_then(|idx| settings.glass_filters.layers.get_mut(idx))
                {
                    l.color = *sw;
                    settings.sync_legacy_from_glass_filters();
                    return (true, true, false);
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
            Hit::TogglePreviewCalibration => {
                self.show_preview_calibration = !self.show_preview_calibration;
                (true, false, false)
            }
            Hit::DockCard(i) => {
                if let Some(&kind) = self.active_category.kinds().get(i) {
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
                    self.drop_insert_idx = if now_drag && st.contains(x, y) {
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
                if should_add && settings.glass_filters.layers.len() < MAX_GLASS_FILTER_LAYERS {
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
fn swatch_rect(ins: DipRect, idx: usize) -> DipRect {
    let inner_w = (ins.width - 32.0).max(200.0);
    let step = (inner_w / 12.0).min(42.0);
    let size = (step - 8.0).clamp(24.0, 34.0);
    DipRect::new(ins.x + 16.0 + idx as f32 * step, ins.y + 144.0, size, size)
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
fn calibration_toggle_rect(b: DipRect) -> DipRect {
    let y = tabs_y(b);
    let w = 78.0_f32;
    DipRect::new(b.right() - w, y + 2.0, w, DOCK_TABS_H - 4.0)
}
fn category_tab_rect(b: DipRect, idx: usize) -> DipRect {
    let y = tabs_y(b);
    let start_x = b.x + 62.0;
    let right_limit = calibration_toggle_rect(b).x - 8.0;
    let avail = (right_limit - start_x).max(200.0);
    let gap = 5.0;
    let w = ((avail - gap * 5.0) / 6.0).min(78.0);
    DipRect::new(start_x + idx as f32 * (w + gap), y, w, DOCK_TABS_H)
}
fn dock_card_rect(b: DipRect, idx: usize, total: usize) -> DipRect {
    let dk = dock_rect(b);
    let cols = 4usize.min(total.max(1));
    let rows = if total > 4 { 2 } else { 1 };
    let pad = 12.0;
    let gap = 10.0;
    let avail_w = (dk.width - pad * 2.0).max(160.0);
    let avail_h = (dk.height - pad * 2.0).max(60.0);
    let card_w = (avail_w - gap * (cols as f32 - 1.0)) / cols as f32;
    let card_h = (avail_h - gap * (rows as f32 - 1.0)) / rows as f32;
    let col = idx % cols;
    let row = idx / cols;
    DipRect::new(
        dk.x + pad + col as f32 * (card_w + gap),
        dk.y + pad + row as f32 * (card_h + gap),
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
        GlassFilterKind::ScreenBright => "使用滤色混合提亮玻璃底层画面",
        GlassFilterKind::ColorBalance => "统一调节饱和度、对比度与冷暖色温偏移",
        GlassFilterKind::FrostedBlur => "光学高斯磨砂模糊，柔化底层细节",
        GlassFilterKind::MistHaze => "叠加细腻雾面颗粒与柔和乳白散射",
        GlassFilterKind::MicroScratch => "添加细微定向光学发丝刮痕与反光",
        GlassFilterKind::GlareHighlight => "增强双侧菲涅尔掠射与镜面高光强度",
        GlassFilterKind::OpticalMosaic => "将背板划分为微型折射玻璃砖阵列",
        GlassFilterKind::PebbleRipple => "生成自然圆润鹅卵石凹凸起伏折射纹路",
        GlassFilterKind::MacroLens => "中心大尺度凸透镜放大或凹透镜微缩畸变",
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
        GlassFilterKind::Tint | GlassFilterKind::ScreenBright => vec![SliderSpec {
            slot: 0,
            label: if layer.kind == GlassFilterKind::Tint {
                "色调浓度"
            } else {
                "滤色强度"
            },
            value: layer.intensity,
            min: 0.0,
            max: 1.0,
            unit: "",
            is_percent: true,
        }],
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
                label: "透镜半径",
                value: layer.param2,
                min: 0.25,
                max: 1.50,
                unit: "",
                is_percent: true,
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
        (GlassFilterKind::Tint | GlassFilterKind::ScreenBright, 0) => {
            layer.intensity = lerp(0.0, 1.0)
        }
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
        (GlassFilterKind::MacroLens, 2) => layer.param2 = lerp(0.25, 1.50),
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
                if swatch_rect(ins, i).contains(x, y) {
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
    if calibration_toggle_rect(bounds).contains(x, y) {
        return Hit::TogglePreviewCalibration;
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

fn draw_optical_element(
    t: &ID2D1RenderTarget,
    layer: &GlassFilterLayer,
    r: DipRect,
    selected: bool,
    hov: bool,
    s: f32,
) {
    let acc = layer.kind.accent_rgb();
    let en = if layer.enabled { 1.0_f32 } else { 0.30_f32 };
    let border_col = if selected {
        c_rgba(acc, 1.0)
    } else if hov {
        c_white(0.86)
    } else {
        c_rgba(acc, 0.72 * en)
    };
    let border_w = if selected { 1.9 } else { 1.2 };
    let cx = r.x + r.width * 0.5;
    let cy = r.y + r.height * 0.5;

    match layer.kind {
        GlassFilterKind::MacroLens => {
            // Round physical glass lens (convex/concave) in metallic ring
            let rx = (r.width * 0.44).clamp(10.0, 18.0);
            let ry = (r.height * 0.44).clamp(22.0, 38.0);
            if let Ok(b) = unsafe { t.CreateSolidColorBrush(&c_rgba(acc, 0.24 * en), None) } {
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
                        &b,
                    );
                }
            }
            if let Ok(b) = unsafe { t.CreateSolidColorBrush(&border_col, None) } {
                unsafe {
                    t.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                x: cx * s,
                                y: cy * s,
                            },
                            radiusX: rx * s,
                            radiusY: ry * s,
                        },
                        &b,
                        (border_w + 0.4) * s,
                        None,
                    );
                }
            }
            // Curved optical highlight inside lens (convex vs concave feel)
            let curve_dx = if layer.param1 >= 0.0 {
                -rx * 0.35
            } else {
                rx * 0.30
            };
            draw_line(
                t,
                (cx + curve_dx, cy - ry * 0.55),
                (cx + curve_dx * 0.6, cy + ry * 0.15),
                c_white(0.55 * en),
                1.5,
                s,
            );
            draw_circle(
                t,
                cx + curve_dx * 0.55,
                cy + ry * 0.34,
                1.3,
                c_white(0.50 * en),
                s,
            );
        }
        GlassFilterKind::ShapeMask => {
            // Dark matte aperture frame with corner-mask cutout matching `layer.mask_style`
            fill_round(
                t,
                r,
                3.0,
                c_rgba([0x1A, 0x1E, 0x26], 0.94 * en),
                Some((border_col, border_w)),
                s,
            );
            let cut_r = match layer.mask_style {
                WindowCornerMask::Sharp => 0.0,
                WindowCornerMask::Rounded => 6.0,
                WindowCornerMask::Squircle => 9.0,
                WindowCornerMask::Chamfer => 2.0,
            };
            let inner = DipRect::new(r.x + 5.0, r.y + 8.0, r.width - 10.0, r.height - 16.0);
            fill_round(
                t,
                inner,
                cut_r,
                c_rgba([0x4C, 0xC2, 0xFF], 0.22 * en),
                Some((c_white(0.75 * en), 1.1)),
                s,
            );
        }
        GlassFilterKind::EdgeBevel => {
            // Thick prismatic chamfered crystal plate
            fill_round(
                t,
                DipRect::new(r.x + 3.5, r.y - 2.0, r.width, r.height),
                4.0,
                c_rgba([0xB4, 0x6C, 0xFF], 0.18 * en),
                Some((c_rgba([0x80, 0xE5, 0xFF], 0.50 * en), 1.0)),
                s,
            );
            fill_round(
                t,
                r,
                4.0,
                c_rgba([0x4C, 0xC2, 0xFF], 0.22 * en),
                Some((border_col, border_w)),
                s,
            );
            draw_line(
                t,
                (r.x + 4.0, r.y + 10.0),
                (r.right() - 4.0, r.bottom() - 16.0),
                c_white(0.45 * en),
                1.4,
                s,
            );
            draw_line(
                t,
                (r.x + 6.0, r.y + 20.0),
                (r.right() - 6.0, r.bottom() - 6.0),
                c_rgba([0x80, 0xE5, 0xFF], 0.40 * en),
                1.0,
                s,
            );
        }
        GlassFilterKind::OpticalMosaic => {
            // 3x3 etched microlens array plate
            fill_round(
                t,
                r,
                3.5,
                c_rgba(acc, 0.18 * en),
                Some((border_col, border_w)),
                s,
            );
            let cols = 3usize;
            let rows = 5usize;
            let cw = (r.width - 8.0) / cols as f32;
            let ch = (r.height - 10.0) / rows as f32;
            for gy in 0..rows {
                for gx in 0..cols {
                    let cell = DipRect::new(
                        r.x + 4.0 + gx as f32 * cw + 0.8,
                        r.y + 5.0 + gy as f32 * ch + 0.8,
                        (cw - 1.6).max(2.0),
                        (ch - 1.6).max(2.0),
                    );
                    let shade = if (gx + gy) % 2 == 0 { 0.42 } else { 0.16 };
                    fill_round(
                        t,
                        cell,
                        1.0,
                        c_rgba(acc, shade * en),
                        Some((c_white(0.35 * en), 0.6)),
                        s,
                    );
                }
            }
        }
        GlassFilterKind::PebbleRipple => {
            // Undulating wave-textured pebble glass plate
            fill_round(
                t,
                r,
                5.0,
                c_rgba(acc, 0.22 * en),
                Some((border_col, border_w)),
                s,
            );
            for k in 0..4 {
                let y0 = r.y + 16.0 + k as f32 * (r.height - 30.0) / 3.0;
                draw_line(
                    t,
                    (r.x + 4.0, y0 + 4.0),
                    (cx, y0 - 4.0),
                    c_white(0.42 * en),
                    1.2,
                    s,
                );
                draw_line(
                    t,
                    (cx, y0 - 4.0),
                    (r.right() - 4.0, y0 + 3.0),
                    c_white(0.30 * en),
                    1.2,
                    s,
                );
            }
        }
        GlassFilterKind::Tint | GlassFilterKind::ScreenBright => {
            // Colored optical gel plate matching `layer.color` (Sketch 2 yellow plate)
            let gel = layer.color.channels();
            fill_round(
                t,
                DipRect::new(r.x + 3.0, r.y - 1.5, r.width, r.height),
                3.0,
                c_rgba(gel, 0.25 * en),
                Some((c_rgba(gel, 0.55 * en), 0.9)),
                s,
            );
            fill_round(
                t,
                r,
                3.0,
                c_rgba(gel, 0.62 * en),
                Some((border_col, border_w)),
                s,
            );
            draw_line(
                t,
                (r.x + 5.0, r.y + 8.0),
                (r.right() - 5.0, r.bottom() - 12.0),
                c_white(0.34 * en),
                1.3,
                s,
            );
        }
        GlassFilterKind::FrostedBlur | GlassFilterKind::MistHaze => {
            // Satin milky frosted diffuser glass
            fill_round(
                t,
                r,
                4.0,
                c_white(0.34 * en),
                Some((border_col, border_w)),
                s,
            );
            fill_round(
                t,
                DipRect::new(r.x + 3.0, r.y + 4.0, r.width - 6.0, r.height - 8.0),
                2.5,
                c_rgba([0xDC, 0xE8, 0xF5], 0.24 * en),
                None,
                s,
            );
        }
        GlassFilterKind::MicroScratch => {
            fill_round(
                t,
                r,
                3.0,
                c_rgba([0x90, 0xA8, 0xC0], 0.16 * en),
                Some((border_col, border_w)),
                s,
            );
            draw_line(
                t,
                (r.x + 3.0, r.y + 16.0),
                (r.right() - 3.0, r.y + 38.0),
                c_white(0.60 * en),
                1.0,
                s,
            );
            draw_line(
                t,
                (r.x + 4.0, r.y + 48.0),
                (r.right() - 4.0, r.y + 32.0),
                c_white(0.50 * en),
                0.9,
                s,
            );
            draw_line(
                t,
                (r.x + 3.0, r.bottom() - 16.0),
                (r.right() - 3.0, r.bottom() - 30.0),
                c_white(0.45 * en),
                0.9,
                s,
            );
        }
        GlassFilterKind::GlareHighlight => {
            fill_round(
                t,
                r,
                3.0,
                c_rgba(acc, 0.20 * en),
                Some((border_col, border_w)),
                s,
            );
            draw_line(
                t,
                (r.x + 3.0, r.y + 22.0),
                (r.right() - 3.0, r.bottom() - 26.0),
                c_white(0.70 * en),
                3.6,
                s,
            );
            draw_line(
                t,
                (r.x + 4.0, r.y + 14.0),
                (r.right() - 4.0, r.bottom() - 34.0),
                c_white(0.45 * en),
                1.2,
                s,
            );
        }
        GlassFilterKind::Dimming => {
            fill_round(
                t,
                r,
                3.0,
                c_rgba([0x0A, 0x0C, 0x10], 0.80 * en),
                Some((border_col, border_w)),
                s,
            );
            draw_line(
                t,
                (r.x + 4.0, r.y + 12.0),
                (r.right() - 4.0, r.bottom() - 14.0),
                c_white(0.18 * en),
                1.2,
                s,
            );
        }
        GlassFilterKind::ColorBalance => {
            fill_round(
                t,
                r,
                3.5,
                c_rgba([0x18, 0x1D, 0x26], 0.72 * en),
                Some((border_col, border_w)),
                s,
            );
            let sw = (r.width - 6.0) / 3.0;
            for (ci, rgb) in [[0xFF, 0x5E, 0x5E], [0x5E, 0xE0, 0x7A], [0x55, 0xB6, 0xFF]]
                .iter()
                .enumerate()
            {
                fill_round(
                    t,
                    DipRect::new(r.x + 3.0 + ci as f32 * sw, r.y + 6.0, sw, r.height - 12.0),
                    1.0,
                    c_rgba(*rgb, 0.50 * en),
                    None,
                    s,
                );
            }
        }
        GlassFilterKind::ToneCurve => {
            // Live miniature tone-curve calibration plate
            fill_round(
                t,
                r,
                3.5,
                c_rgba([0x10, 0x14, 0x1C], 0.90 * en),
                Some((border_col, border_w)),
                s,
            );
            let mut prev = (0.0_f32, 0.0_f32);
            for k in 0..=10 {
                let u = k as f32 / 10.0;
                let v = eval_curve_cpu(u, &layer.curve_master);
                let px = r.x + 4.0 + (r.width - 8.0) * u;
                let py = r.bottom() - 12.0 - (r.height - 24.0) * v;
                if k > 0 {
                    draw_line(t, prev, (px, py), c_rgba(acc, 0.96 * en), 1.6, s);
                }
                prev = (px, py);
            }
        }
        _ => {
            // Cinematic Look plates
            fill_round(
                t,
                r,
                3.5,
                c_rgba(acc, 0.42 * en),
                Some((border_col, border_w)),
                s,
            );
            draw_line(
                t,
                (r.x + 4.0, r.y + 10.0),
                (r.right() - 4.0, r.bottom() - 16.0),
                c_white(0.32 * en),
                1.3,
                s,
            );
        }
    }

    if !layer.enabled {
        draw_line(
            t,
            (r.x + 3.0, r.y + 3.0),
            (r.right() - 3.0, r.bottom() - 3.0),
            c_rgba([0xFF, 0x5E, 0x5E], 0.72),
            1.4,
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
    let enabled_count = stack.layers.iter().filter(|l| l.enabled).count();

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
    draw_text(
        t,
        text,
        &format!("光学滤镜轴  ({enabled_count}/{})", stack.layers.len()),
        DipRect::new(hdr.x, hdr.y, 180.0, hdr.height),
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

    // --- 1. SKEUOMORPHIC PHYSICS OPTICAL BENCH STAGE ---
    let st = stage_rect(bounds);
    fill_round(
        t,
        st,
        8.0,
        c_rgba([0x0D, 0x11, 0x17], 1.0),
        Some((c_rgba([0x4C, 0xC2, 0xFF], 0.30), 1.2)),
        s,
    );
    draw_text(
        t,
        text,
        "物理实验光具座 · 背景光线穿过滤镜到达观察者 · 拖入卡片添加，左右拖动排序，右键或 × 删除",
        DipRect::new(st.x + 14.0, st.y + 6.0, st.width - 28.0, 18.0),
        10.5,
        WEIGHT_NORMAL,
        HAlign::Left,
        c_white(0.56),
        s,
    );

    // Metallic horizontal optical bench guide rail + groove + ruler ticks + feet
    let rail_y = st.bottom() - 28.0;
    let rail_l = st.x + 18.0;
    let rail_r = st.right() - 18.0;
    let rail_w = (rail_r - rail_l).max(60.0);
    // Support feet
    for fx in [rail_l + 6.0, rail_r - 22.0] {
        fill_round(
            t,
            DipRect::new(fx, rail_y + 10.0, 16.0, 10.0),
            2.0,
            c_rgba([0x1E, 0x24, 0x2E], 1.0),
            Some((c_white(0.18), 0.9)),
            s,
        );
    }
    // Main brushed gunmetal rail body
    fill_round(
        t,
        DipRect::new(rail_l, rail_y, rail_w, 12.0),
        2.5,
        c_rgba([0x2A, 0x31, 0x3C], 1.0),
        Some((c_white(0.24), 1.0)),
        s,
    );
    // Top specular highlight bevel
    draw_line(
        t,
        (rail_l + 2.0, rail_y + 1.4),
        (rail_r - 2.0, rail_y + 1.4),
        c_white(0.32),
        1.1,
        s,
    );
    // Recessed sliding groove
    fill_round(
        t,
        DipRect::new(rail_l + 4.0, rail_y + 4.5, rail_w - 8.0, 3.0),
        1.0,
        c_rgba([0x0D, 0x10, 0x15], 1.0),
        None,
        s,
    );
    // Millimeter/centimeter graduation ruler ticks
    let tick_count = 40;
    for i in 1..tick_count {
        let tx = rail_l + 8.0 + (rail_w - 16.0) * (i as f32 / tick_count as f32);
        let major = i % 5 == 0;
        let th = if major { 6.5 } else { 3.5 };
        draw_line(
            t,
            (tx, rail_y + 12.0),
            (tx, rail_y + 12.0 + th),
            c_white(if major { 0.34 } else { 0.14 }),
            if major { 1.1 } else { 0.8 },
            s,
        );
    }

    // Left end: Physics-textbook observer eye (`观察者`)
    let eye_x = st.x + 42.0;
    let ray_y = st.y + 100.0;
    draw_line(
        t,
        (eye_x - 19.0, ray_y),
        (eye_x + 16.0, ray_y - 14.0),
        c_white(0.90),
        1.7,
        s,
    );
    draw_line(
        t,
        (eye_x - 19.0, ray_y),
        (eye_x + 16.0, ray_y + 14.0),
        c_white(0.90),
        1.7,
        s,
    );
    // Lash / cornea cap ticks matching Sketch 2
    draw_line(
        t,
        (eye_x + 14.0, ray_y - 13.0),
        (eye_x + 19.0, ray_y - 17.0),
        c_white(0.75),
        1.3,
        s,
    );
    draw_line(
        t,
        (eye_x + 14.0, ray_y + 13.0),
        (eye_x + 19.0, ray_y + 17.0),
        c_white(0.75),
        1.3,
        s,
    );
    stroke_circle(t, eye_x + 2.0, ray_y, 9.5, c_white(0.65), 1.3, s);
    draw_circle(t, eye_x + 4.5, ray_y, 5.2, c_rgba(accent_rgb, 0.92), s);
    draw_circle(
        t,
        eye_x + 5.8,
        ray_y,
        2.5,
        c_rgba([0x0A, 0x0E, 0x14], 1.0),
        s,
    );
    draw_circle(t, eye_x + 6.8, ray_y - 1.8, 1.3, c_white(0.96), s);
    draw_text(
        t,
        text,
        "观察者",
        DipRect::new(eye_x - 24.0, ray_y + 20.0, 52.0, 16.0),
        10.0,
        WEIGHT_NORMAL,
        HAlign::Center,
        c_white(0.66),
        s,
    );

    // Right end: Tilted 3D Demo Background Screen mounted on a rail carriage
    let scr_cx = st.right() - 56.0;
    let scr_rect = DipRect::new(scr_cx - 34.0, st.y + 42.0, 68.0, 112.0);
    // Stand stem + rail clamp
    draw_line(
        t,
        (scr_cx, scr_rect.bottom()),
        (scr_cx, rail_y + 2.0),
        c_rgba([0x9A, 0xA8, 0xB8], 0.90),
        3.2,
        s,
    );
    fill_round(
        t,
        DipRect::new(scr_cx - 10.0, rail_y - 3.0, 20.0, 16.0),
        2.5,
        c_rgba([0x39, 0x42, 0x50], 1.0),
        Some((c_white(0.32), 1.0)),
        s,
    );
    draw_circle(t, scr_cx, rail_y + 5.0, 2.2, c_white(0.65), s);
    // Outer bezel + slight 3D rear edge
    fill_round(
        t,
        DipRect::new(
            scr_rect.x + 3.0,
            scr_rect.y + 2.0,
            scr_rect.width,
            scr_rect.height,
        ),
        4.0,
        c_rgba([0x19, 0x22, 0x2E], 0.95),
        Some((c_rgba([0x4C, 0xC2, 0xFF], 0.35), 1.0)),
        s,
    );
    let landscape = super::filter_axis_preview::base_landscape_bgra();
    super::filter_axis_preview::draw_bgra_bitmap(
        t,
        scr_rect,
        super::filter_axis_preview::PREVIEW_W,
        super::filter_axis_preview::PREVIEW_H,
        &landscape,
        4.0,
        s,
    );
    fill_round(
        t,
        scr_rect,
        4.0,
        c_rgba([0, 0, 0], 0.0),
        Some((c_rgba([0x80, 0xE5, 0xFF], 0.85), 1.4)),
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

    // Luminous optical axis ray passing through all elements from screen to observer
    draw_line(
        t,
        (eye_x + 16.0, ray_y),
        (scr_rect.x, ray_y),
        c_rgba([0x4C, 0xC2, 0xFF], 0.24),
        6.0,
        s,
    );
    draw_line(
        t,
        (eye_x + 16.0, ray_y),
        (scr_rect.x, ray_y),
        c_rgba([0x96, 0xED, 0xFF], 0.95),
        1.6,
        s,
    );

    // Characteristic physical optical elements mounted on sliding carriages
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
        let elem_h = (elem_bottom - elem_top).max(52.0);
        let elem_w = (lifted.width - 8.0).clamp(22.0, 44.0);
        let elem_rect = DipRect::new(cx - elem_w * 0.5, elem_top, elem_w, elem_h);

        // Vertical stainless steel post + sliding rail carriage base
        draw_line(
            t,
            (cx, elem_bottom),
            (cx, rail_y + 1.0),
            c_rgba([0x9A, 0xA8, 0xB8], if layer.enabled { 0.88 } else { 0.35 }),
            2.6,
            s,
        );
        let base_w = (lifted.width * 0.62).clamp(20.0, 32.0);
        let base_rect = DipRect::new(cx - base_w * 0.5, rail_y - 3.5, base_w, 16.5);
        fill_round(
            t,
            base_rect,
            2.5,
            if selected {
                c_rgba([0x28, 0x35, 0x46], 1.0)
            } else {
                c_rgba([0x26, 0x2D, 0x38], 1.0)
            },
            Some((
                if selected {
                    c_rgba(acc, 0.96)
                } else if hov {
                    c_white(0.55)
                } else {
                    c_white(0.22)
                },
                if selected { 1.5 } else { 1.0 },
            )),
            s,
        );
        // Tiny carriage intensity bar / LED dot
        let frac = (layer.intensity / layer.kind.intensity_limits().1.max(0.01)).clamp(0.0, 1.0);
        let gauge_bg = DipRect::new(
            base_rect.x + 3.0,
            base_rect.bottom() - 5.0,
            base_rect.width - 6.0,
            2.5,
        );
        fill_round(t, gauge_bg, 1.2, c_white(0.14), None, s);
        if layer.enabled {
            fill_round(
                t,
                DipRect::new(gauge_bg.x, gauge_bg.y, gauge_bg.width * frac, 2.5),
                1.2,
                c_rgba(acc, 0.95),
                None,
                s,
            );
        }
        draw_circle(
            t,
            cx,
            base_rect.y + 5.2,
            2.0,
            if selected {
                c_rgba(acc, 1.0)
            } else {
                c_white(0.45)
            },
            s,
        );

        // Selection aura
        if selected {
            fill_round(
                t,
                DipRect::new(
                    elem_rect.x - 4.0,
                    elem_rect.y - 4.0,
                    elem_rect.width + 8.0,
                    elem_rect.height + 8.0,
                ),
                8.0,
                c_rgba(acc, 0.14),
                None,
                s,
            );
        }

        // Physical optical element shape per GlassFilterKind
        draw_optical_element(t, layer, elem_rect, selected, hov, s);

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
            draw_text(
                t,
                text,
                &format!("预设色板  {}", layer.color.hex()),
                DipRect::new(ins.x + 16.0, ins.y + 116.0, 200.0, 20.0),
                11.5,
                WEIGHT_NORMAL,
                HAlign::Left,
                c_white(0.76),
                s,
            );
            for (i, sw) in SWATCH_COLORS.iter().enumerate() {
                let r = swatch_rect(ins, i);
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

    // --- 3. FILTER LIBRARY DOCK (live scenic preview cards + calibration toggle) ---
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
    btn(
        calibration_toggle_rect(bounds),
        if state.show_preview_calibration {
            "标尺: 开"
        } else {
            "标尺: 关"
        },
        state.show_preview_calibration,
        state.hover == Hit::TogglePreviewCalibration,
        false,
    );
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
        let preview = super::filter_axis_preview::render_filter_preview_bgra(
            *kind,
            state.show_preview_calibration,
        );
        super::filter_axis_preview::draw_bgra_bitmap(
            t,
            r,
            super::filter_axis_preview::PREVIEW_W,
            super::filter_axis_preview::PREVIEW_H,
            &preview,
            6.0,
            s,
        );
        // Bottom translucent scrim so label & badge read crisply over any landscape area
        let scrim_h = if kinds.len() > 4 { 24.0 } else { 28.0 };
        let scrim = DipRect::new(r.x, r.bottom() - scrim_h, r.width, scrim_h);
        fill_round(t, scrim, 5.0, c_rgba([0x0A, 0x0D, 0x12], 0.72), None, s);
        // Bottom-left filter name
        draw_text(
            t,
            text,
            kind.label(),
            DipRect::new(r.x + 8.0, scrim.y, r.width - 38.0, scrim.height),
            if kinds.len() > 4 { 11.0 } else { 11.8 },
            WEIGHT_SEMI_BOLD,
            HAlign::Left,
            c_white(0.96),
            s,
        );
        // Bottom-right circular filter glyph badge
        let badge_r = if kinds.len() > 4 { 10.0 } else { 11.5 };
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
        let mut prev_xf = windows::Foundation::Numerics::Matrix3x2::identity();
        unsafe { t.GetTransform(&mut prev_xf) };
        let g_scale = if kinds.len() > 4 { 0.50 } else { 0.56 };
        let gx = badge_cx * s;
        let gy = badge_cy * s;
        let xf = windows::Foundation::Numerics::Matrix3x2::translation(-gx, -gy)
            * windows::Foundation::Numerics::Matrix3x2::scale(g_scale, g_scale)
            * windows::Foundation::Numerics::Matrix3x2::translation(gx, gy);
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
    let mut lens = GlassFilterLayer::default_for(GlassFilterKind::MacroLens);
    lens.param1 = 0.65;
    let mut mosaic = GlassFilterLayer::default_for(GlassFilterKind::OpticalMosaic);
    mosaic.intensity = 0.72;
    let mut curve = GlassFilterLayer::default_for(GlassFilterKind::ToneCurve);
    curve.curve_master = [0.0, 0.17, 0.54, 0.85, 1.0];
    settings.glass_filters.layers.push(lens);
    settings.glass_filters.layers.push(mosaic);
    settings.glass_filters.layers.push(curve);
    settings
        .glass_filters
        .layers
        .push(GlassFilterLayer::default_for(GlassFilterKind::LookBlueHour));

    let state = EmbeddedFilterAxisState {
        selected_idx: Some(settings.glass_filters.layers.len() - 2),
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
