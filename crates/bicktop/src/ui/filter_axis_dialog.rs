//! Interactive Optical Filter Axis Studio for Liquid Glass backplate layers.
//!
//! Layout follows the user's Filter Axis sketch:
//! - Top stage (`滤镜轴`): Eye → glowing cyan optical ray → draggable slanted glass
//!   filter slices → Background plane. Drag cards up from the bottom bar or drag
//!   existing slices horizontally to reorder.
//! - Middle panel (`滤镜参数设置`): Corner mask modes, color swatches, interactive
//!   4-channel 5-knot cubic tone curve editor, and per-filter sliders.
//! - Bottom dock (`滤镜种类` + `滤镜栏`): 6 category tabs + draggable/clickable filter cards.

use std::cell::RefCell;
use std::ffi::c_void;
use std::time::{Duration, Instant};

use bicktop_core::{
    DEFAULT_IDENTITY_CURVE, GLASS_BEVEL_DIP_LIMITS, GLASS_BLUR_SIGMA_LIMITS,
    GLASS_DISPERSION_LIMITS, GLASS_GLARE_INTENSITY_LIMITS, GlassFilterCategory, GlassFilterKind,
    GlassFilterLayer, GlassFilterStack, LIQUID_GLASS_RADIUS_LIMITS, MAX_GLASS_FILTER_LAYERS,
    REFRACTION_STRENGTH_LIMITS, RgbColor, SETTINGS_CONTENT_RGB, Settings, SettingsStore,
    WindowCornerMask,
};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1RenderTarget};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
    GetWindowRect, IDC_ARROW, IsWindow, LoadCursorW, PostMessageW, RegisterClassW, SW_SHOWNORMAL,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_PAINT,
    WM_RBUTTONUP, WNDCLASSW, WS_CAPTION, WS_EX_DLGMODALFRAME, WS_EX_TOOLWINDOW, WS_POPUP,
    WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use crate::gfx::ComGuard;
use crate::gfx::d2d::RenderSurface;
use crate::gfx::text::{HAlign, TextRenderer, TextStyle, VAlign, WEIGHT_NORMAL, WEIGHT_SEMI_BOLD};
use crate::render::Frame;
use crate::window::WM_APP_SETTINGS_CHANGED;

use super::tile_color_dialog::blit_bgra;

const WM_MOUSELEAVE_ID: u32 = 0x02A3;
const CLASS_NAME: PCWSTR = w!("Bicktop.FilterAxisStudio");
const WIDTH_DIP: f32 = 920.0;
const HEIGHT_DIP: f32 = 680.0;

const STAGE_RECT: (f32, f32, f32, f32) = (20.0, 18.0, 880.0, 214.0);
const PARAMS_RECT: (f32, f32, f32, f32) = (20.0, 246.0, 880.0, 240.0);
const TABS_Y: f32 = 500.0;
const DOCK_RECT: (f32, f32, f32, f32) = (20.0, 538.0, 880.0, 124.0);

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
enum CurveChannel {
    Master,
    Red,
    Green,
    Blue,
}

impl CurveChannel {
    const ALL: [Self; 4] = [Self::Master, Self::Red, Self::Green, Self::Blue];

    const fn label(self) -> &'static str {
        match self {
            Self::Master => "主曲线",
            Self::Red => "红 R",
            Self::Green => "绿 G",
            Self::Blue => "蓝 B",
        }
    }

    const fn color(self) -> [u8; 3] {
        match self {
            Self::Master => [0xF0, 0xF4, 0xF8],
            Self::Red => [0xFF, 0x6B, 0x6B],
            Self::Green => [0x6C, 0xCB, 0x5F],
            Self::Blue => [0x4C, 0xC2, 0xFF],
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SliderSpec {
    slot: u8,
    label: &'static str,
    value: f32,
    min: f32,
    max: f32,
    unit: &'static str,
    is_percent: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HitTarget {
    None,
    ResetAll,
    CloseBtn,
    AxisSlice(usize),
    ToggleEnabled,
    MoveLeft,
    MoveRight,
    ResetLayer,
    DeleteLayer,
    MaskMode(usize),
    Slider(u8),
    Swatch(usize),
    CurveTab(usize),
    CurveReset,
    CurveKnot(usize),
    CategoryTab(usize),
    DockCard(usize),
}

#[derive(Clone, Copy, Debug)]
enum ActiveDrag {
    Slider {
        slot: u8,
    },
    CurveKnot {
        knot: usize,
    },
    ReorderSlice {
        from: usize,
    },
    DockAdd {
        kind: GlassFilterKind,
        start_x: f32,
        start_y: f32,
        cursor_x: f32,
        cursor_y: f32,
        dragging: bool,
    },
}

struct StudioView {
    stack: GlassFilterStack,
    selected_idx: Option<usize>,
    active_category: GlassFilterCategory,
    curve_channel: CurveChannel,
    hover: HitTarget,
    active_drag: Option<ActiveDrag>,
    drop_insert_idx: Option<usize>,
    accent_rgb: [u8; 3],
}

impl StudioView {
    fn selected_layer(&self) -> Option<&GlassFilterLayer> {
        self.selected_idx.and_then(|i| self.stack.layers.get(i))
    }

    fn selected_layer_mut(&mut self) -> Option<&mut GlassFilterLayer> {
        self.selected_idx.and_then(|i| self.stack.layers.get_mut(i))
    }

    fn ensure_selection(&mut self) {
        if self.stack.layers.is_empty() {
            self.selected_idx = None;
        } else if self
            .selected_idx
            .is_none_or(|i| i >= self.stack.layers.len())
        {
            self.selected_idx = Some(0);
        }
    }
}

struct State {
    hwnd: HWND,
    parent: HWND,
    store: SettingsStore,
    settings: Settings,
    scale: f32,
    view: StudioView,
    last_emit: Option<Instant>,
    tracking_leave: bool,
    surface: Option<RenderSurface>,
    text: Option<TextRenderer>,
    _com: ComGuard,
}

thread_local! {
    static ACTIVE_HWND: RefCell<isize> = const { RefCell::new(0) };
}

pub(crate) fn window_handle() -> Option<HWND> {
    let raw = ACTIVE_HWND.with(|s| *s.borrow());
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut c_void);
    if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        Some(hwnd)
    } else {
        ACTIVE_HWND.with(|s| *s.borrow_mut() = 0);
        None
    }
}

pub(crate) fn close_all() {
    if let Some(hwnd) = window_handle() {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub(crate) fn open(parent: HWND, settings: Settings, store: SettingsStore) -> Result<(), String> {
    if let Some(existing) = window_handle() {
        unsafe {
            let _ = ShowWindow(existing, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(existing);
        }
        return Ok(());
    }

    let instance = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let hinst = HINSTANCE(instance.0);
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst,
        hCursor: cursor,
        lpszClassName: CLASS_NAME,
        ..WNDCLASSW::default()
    };
    unsafe { RegisterClassW(&wc) };

    let dpi = unsafe { GetDpiForWindow(parent) }.max(96);
    let scale = dpi as f32 / 96.0;
    let mut outer = RECT {
        left: 0,
        top: 0,
        right: (WIDTH_DIP * scale).round() as i32,
        bottom: (HEIGHT_DIP * scale).round() as i32,
    };
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let ex_style = WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME;
    let _ = unsafe { AdjustWindowRectExForDpi(&mut outer, style, false, ex_style, dpi) };
    let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
    let mut pr = RECT::default();
    let _ = unsafe { GetWindowRect(parent, &mut pr) };
    let x = (pr.left + ((pr.right - pr.left) - w) / 2).max(20);
    let y = (pr.top + ((pr.bottom - pr.top) - h) / 2).max(20);

    let accent_rgb = settings.theme_color.channels();
    let mut view = StudioView {
        stack: settings.glass_filters.clone(),
        selected_idx: (!settings.glass_filters.is_empty()).then_some(0),
        active_category: GlassFilterCategory::Volumetric,
        curve_channel: CurveChannel::Master,
        hover: HitTarget::None,
        active_drag: None,
        drop_insert_idx: None,
        accent_rgb,
    };
    view.ensure_selection();

    let raw_ptr = Box::into_raw(Box::new(State {
        hwnd: HWND::default(),
        parent,
        store,
        settings,
        scale,
        view,
        last_emit: None,
        tracking_leave: false,
        surface: None,
        text: None,
        _com: ComGuard::new(),
    }));
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            CLASS_NAME,
            w!("液态玻璃滤镜轴编辑器"),
            style,
            x,
            y,
            w,
            h,
            Some(parent),
            None,
            Some(hinst),
            Some(raw_ptr.cast()),
        )
    };
    let hwnd = match hwnd {
        Ok(hwnd) => hwnd,
        Err(error) => {
            unsafe { drop(Box::from_raw(raw_ptr)) };
            return Err(format!("创建滤镜轴窗口失败：{error}"));
        }
    };
    unsafe {
        (*raw_ptr).hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    ACTIVE_HWND.with(|s| *s.borrow_mut() = hwnd.0 as isize);
    Ok(())
}

/// Renders a standalone preview PNG for visual inspection and CLI verification.
pub fn render_filter_axis_png(path: &std::path::Path) -> Result<(), String> {
    let mut settings = Settings::default();
    let mut mosaic = GlassFilterLayer::default_for(GlassFilterKind::OpticalMosaic);
    mosaic.intensity = 0.72;
    let mut curve = GlassFilterLayer::default_for(GlassFilterKind::ToneCurve);
    curve.curve_master = [0.0, 0.18, 0.56, 0.84, 1.0];
    settings.glass_filters.layers.push(mosaic);
    settings.glass_filters.layers.push(curve);
    settings
        .glass_filters
        .layers
        .push(GlassFilterLayer::default_for(GlassFilterKind::LookBlueHour));

    let view = StudioView {
        stack: settings.glass_filters.clone(),
        selected_idx: Some(settings.glass_filters.layers.len() - 2),
        active_category: GlassFilterCategory::Volumetric,
        curve_channel: CurveChannel::Master,
        hover: HitTarget::None,
        active_drag: None,
        drop_insert_idx: None,
        accent_rgb: [0x4C, 0xC2, 0xFF],
    };

    let (w, h) = (WIDTH_DIP as u32, HEIGHT_DIP as u32);
    let _com = ComGuard::new();
    let surface = RenderSurface::new(w, h)?;
    let text = TextRenderer::new()?;
    surface.begin_draw();
    paint_studio(surface.target(), &text, &view, 1.0);
    let pixels = surface.finish()?;
    let frame = Frame::from_bgra(w, h, pixels)?;
    crate::gfx::offscreen::write_png(&frame, path)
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
                label: "马赛克尺寸",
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

fn apply_slider_value(layer: &mut GlassFilterLayer, slot: u8, frac: f32) {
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

// Geometry helpers (in DIP)
fn reset_all_rect() -> (f32, f32, f32, f32) {
    (
        STAGE_RECT.0 + STAGE_RECT.2 - 196.0,
        STAGE_RECT.1 + 12.0,
        86.0,
        28.0,
    )
}
fn close_btn_rect() -> (f32, f32, f32, f32) {
    (
        STAGE_RECT.0 + STAGE_RECT.2 - 100.0,
        STAGE_RECT.1 + 12.0,
        86.0,
        28.0,
    )
}
fn axis_slice_rects(count: usize) -> Vec<(f32, f32, f32, f32)> {
    let left = STAGE_RECT.0 + 112.0;
    let right = STAGE_RECT.0 + STAGE_RECT.2 - 108.0;
    let span = (right - left).max(120.0);
    if count == 0 {
        return Vec::new();
    }
    let slice_w = (span / count as f32).clamp(38.0, 82.0) - 8.0;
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
            (x, STAGE_RECT.1 + 58.0, slice_w, 128.0)
        })
        .collect()
}
fn insertion_index_for_x(count: usize, x: f32) -> usize {
    let rects = axis_slice_rects(count);
    for (i, r) in rects.iter().enumerate() {
        if x < r.0 + r.2 * 0.5 {
            return i;
        }
    }
    count
}
fn action_btn_rect(slot: usize) -> (f32, f32, f32, f32) {
    // slots: 0=Enable, 1=Left, 2=Right, 3=Reset, 4=Delete
    let widths = [78.0, 56.0, 56.0, 56.0, 56.0];
    let mut x = PARAMS_RECT.0 + PARAMS_RECT.2 - 20.0;
    for w in widths.iter().rev() {
        x -= *w + 8.0;
    }
    let mut cur = x + 8.0;
    for (i, w) in widths.iter().enumerate() {
        if i == slot {
            return (cur, PARAMS_RECT.1 + 14.0, *w, 28.0);
        }
        cur += *w + 8.0;
    }
    (0.0, 0.0, 0.0, 0.0)
}
fn slider_row_rect(layer_kind: GlassFilterKind, idx: usize) -> (f32, f32, f32, f32) {
    let x = if layer_kind == GlassFilterKind::ToneCurve {
        PARAMS_RECT.0 + 360.0
    } else {
        PARAMS_RECT.0 + 180.0
    };
    let w = if layer_kind == GlassFilterKind::ToneCurve {
        390.0
    } else {
        560.0
    };
    let y = if layer_kind == GlassFilterKind::ShapeMask {
        PARAMS_RECT.1 + 114.0
    } else {
        PARAMS_RECT.1 + 66.0 + idx as f32 * 40.0
    };
    (x, y, w, 28.0)
}
fn mask_btn_rect(i: usize) -> (f32, f32, f32, f32) {
    (
        PARAMS_RECT.0 + 24.0 + i as f32 * 136.0,
        PARAMS_RECT.1 + 62.0,
        124.0,
        34.0,
    )
}
fn swatch_rect(i: usize) -> (f32, f32, f32, f32) {
    let col = i % 12;
    (
        PARAMS_RECT.0 + 24.0 + col as f32 * 52.0,
        PARAMS_RECT.1 + 132.0,
        38.0,
        38.0,
    )
}
fn curve_box_rect() -> (f32, f32, f32, f32) {
    (PARAMS_RECT.0 + 24.0, PARAMS_RECT.1 + 88.0, 292.0, 134.0)
}
fn curve_tab_rect(i: usize) -> (f32, f32, f32, f32) {
    (
        PARAMS_RECT.0 + 24.0 + i as f32 * 64.0,
        PARAMS_RECT.1 + 54.0,
        58.0,
        26.0,
    )
}
fn curve_reset_rect() -> (f32, f32, f32, f32) {
    (PARAMS_RECT.0 + 286.0, PARAMS_RECT.1 + 54.0, 54.0, 26.0)
}
fn category_tab_rect(i: usize) -> (f32, f32, f32, f32) {
    (DOCK_RECT.0 + 112.0 + i as f32 * 102.0, TABS_Y, 94.0, 30.0)
}
fn dock_card_rect(i: usize) -> (f32, f32, f32, f32) {
    (
        DOCK_RECT.0 + 14.0 + i as f32 * 142.0,
        DOCK_RECT.1 + 14.0,
        130.0,
        96.0,
    )
}
fn hit_rect(r: (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

fn hit_test(view: &StudioView, x: f32, y: f32) -> HitTarget {
    if hit_rect(reset_all_rect(), x, y) {
        return HitTarget::ResetAll;
    }
    if hit_rect(close_btn_rect(), x, y) {
        return HitTarget::CloseBtn;
    }
    for (i, r) in axis_slice_rects(view.stack.layers.len())
        .iter()
        .enumerate()
        .rev()
    {
        if hit_rect(*r, x, y) {
            return HitTarget::AxisSlice(i);
        }
    }
    if let Some(layer) = view.selected_layer() {
        if hit_rect(action_btn_rect(0), x, y) {
            return HitTarget::ToggleEnabled;
        }
        if hit_rect(action_btn_rect(1), x, y) {
            return HitTarget::MoveLeft;
        }
        if hit_rect(action_btn_rect(2), x, y) {
            return HitTarget::MoveRight;
        }
        if hit_rect(action_btn_rect(3), x, y) {
            return HitTarget::ResetLayer;
        }
        if hit_rect(action_btn_rect(4), x, y) {
            return HitTarget::DeleteLayer;
        }
        if layer.kind == GlassFilterKind::ShapeMask {
            for i in 0..WindowCornerMask::ALL.len() {
                if hit_rect(mask_btn_rect(i), x, y) {
                    return HitTarget::MaskMode(i);
                }
            }
        }
        if matches!(
            layer.kind,
            GlassFilterKind::Tint | GlassFilterKind::ScreenBright
        ) {
            for i in 0..SWATCH_COLORS.len() {
                if hit_rect(swatch_rect(i), x, y) {
                    return HitTarget::Swatch(i);
                }
            }
        }
        if layer.kind == GlassFilterKind::ToneCurve {
            for i in 0..CurveChannel::ALL.len() {
                if hit_rect(curve_tab_rect(i), x, y) {
                    return HitTarget::CurveTab(i);
                }
            }
            if hit_rect(curve_reset_rect(), x, y) {
                return HitTarget::CurveReset;
            }
            let cb = curve_box_rect();
            let pts = channel_curve(layer, view.curve_channel);
            for (k, &yv) in pts.iter().enumerate() {
                let kx = cb.0 + 10.0 + (cb.2 - 20.0) * (k as f32 / 4.0);
                let ky = cb.1 + cb.3 - 10.0 - (cb.3 - 20.0) * yv;
                if (x - kx).hypot(y - ky) <= 13.0 {
                    return HitTarget::CurveKnot(k);
                }
            }
        }
        for (i, spec) in slider_specs(layer).iter().enumerate() {
            if hit_rect(slider_row_rect(layer.kind, i), x, y) {
                return HitTarget::Slider(spec.slot);
            }
        }
    }
    for i in 0..GlassFilterCategory::ALL.len() {
        if hit_rect(category_tab_rect(i), x, y) {
            return HitTarget::CategoryTab(i);
        }
    }
    for i in 0..view.active_category.kinds().len() {
        if hit_rect(dock_card_rect(i), x, y) {
            return HitTarget::DockCard(i);
        }
    }
    HitTarget::None
}

// Drawing helpers
fn c_rgba(rgb: [u8; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(rgb[0]) / 255.0,
        g: f32::from(rgb[1]) / 255.0,
        b: f32::from(rgb[2]) / 255.0,
        a,
    }
}
fn c_white(a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a,
    }
}
fn drect(r: (f32, f32, f32, f32), s: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.0 * s,
        top: r.1 * s,
        right: (r.0 + r.2) * s,
        bottom: (r.1 + r.3) * s,
    }
}
fn fill_round(
    t: &ID2D1RenderTarget,
    r: (f32, f32, f32, f32),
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
#[allow(clippy::too_many_arguments)]
fn draw_text(
    t: &ID2D1RenderTarget,
    text: &TextRenderer,
    label: &str,
    r: (f32, f32, f32, f32),
    size_dip: f32,
    weight: u16,
    halign: HAlign,
    col: D2D1_COLOR_F,
    s: f32,
) {
    if let Ok(b) = unsafe { t.CreateSolidColorBrush(&col, None) } {
        let style = TextStyle::ui(size_dip * s, weight, col)
            .align(halign)
            .valign(VAlign::Center);
        let _ = text.draw(t, &b, label, &style, r.0 * s, r.1 * s, r.2 * s, r.3 * s);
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

fn paint_studio(t: &ID2D1RenderTarget, text: &TextRenderer, view: &StudioView, s: f32) {
    let bg = c_rgba(
        [
            SETTINGS_CONTENT_RGB[0],
            SETTINGS_CONTENT_RGB[1],
            SETTINGS_CONTENT_RGB[2],
        ],
        1.0,
    );
    unsafe { t.Clear(Some(&bg)) };

    // --- 1. TOP STAGE: OPTICAL FILTER AXIS ---
    fill_round(
        t,
        STAGE_RECT,
        8.0,
        c_rgba([0x14, 0x17, 0x1D], 1.0),
        Some((c_rgba([0xE0, 0x52, 0x52], 0.45), 1.2)),
        s,
    );
    draw_text(
        t,
        text,
        "滤镜轴 · 从背景穿过各层滤镜到达眼睛（拖入添加，左右拖动排序）",
        (STAGE_RECT.0 + 16.0, STAGE_RECT.1 + 12.0, 620.0, 26.0),
        13.0,
        WEIGHT_SEMI_BOLD,
        HAlign::Left,
        c_white(0.94),
        s,
    );
    let draw_btn =
        |r: (f32, f32, f32, f32), label: &str, active: bool, hovered: bool, danger: bool| {
            let fill = if active {
                c_rgba(view.accent_rgb, 0.28)
            } else if danger && hovered {
                c_rgba([0xD1, 0x34, 0x38], 0.42)
            } else if hovered {
                c_white(0.14)
            } else {
                c_white(0.07)
            };
            let stroke = if active {
                c_rgba(view.accent_rgb, 0.85)
            } else if danger {
                c_rgba([0xE8, 0x5A, 0x5E], 0.45)
            } else {
                c_white(0.16)
            };
            fill_round(t, r, 5.0, fill, Some((stroke, 1.0)), s);
            draw_text(
                t,
                text,
                label,
                r,
                11.5,
                WEIGHT_NORMAL,
                HAlign::Center,
                c_white(0.92),
                s,
            );
        };
    draw_btn(
        reset_all_rect(),
        "重置默认",
        false,
        view.hover == HitTarget::ResetAll,
        false,
    );
    draw_btn(
        close_btn_rect(),
        "完成并关闭",
        true,
        view.hover == HitTarget::CloseBtn,
        false,
    );

    // Eye glyph (left)
    let eye_x = STAGE_RECT.0 + 54.0;
    let ray_y = STAGE_RECT.1 + 122.0;
    draw_line(
        t,
        (eye_x - 24.0, ray_y),
        (eye_x, ray_y - 14.0),
        c_white(0.9),
        2.0,
        s,
    );
    draw_line(
        t,
        (eye_x - 24.0, ray_y),
        (eye_x, ray_y + 14.0),
        c_white(0.9),
        2.0,
        s,
    );
    draw_line(
        t,
        (eye_x, ray_y - 14.0),
        (eye_x + 22.0, ray_y),
        c_white(0.9),
        2.0,
        s,
    );
    draw_line(
        t,
        (eye_x, ray_y + 14.0),
        (eye_x + 22.0, ray_y),
        c_white(0.9),
        2.0,
        s,
    );
    draw_circle(t, eye_x - 1.0, ray_y, 5.5, c_rgba(view.accent_rgb, 0.95), s);
    draw_text(
        t,
        text,
        "观察者",
        (eye_x - 32.0, ray_y + 22.0, 64.0, 20.0),
        11.0,
        WEIGHT_NORMAL,
        HAlign::Center,
        c_white(0.65),
        s,
    );

    // Background plane (right)
    let bg_plane_x = STAGE_RECT.0 + STAGE_RECT.2 - 64.0;
    fill_round(
        t,
        (bg_plane_x, STAGE_RECT.1 + 52.0, 12.0, 140.0),
        3.0,
        c_rgba([0x4C, 0xC2, 0xFF], 0.25),
        Some((c_rgba([0x4C, 0xC2, 0xFF], 0.85), 1.4)),
        s,
    );
    draw_text(
        t,
        text,
        "背景",
        (bg_plane_x - 20.0, STAGE_RECT.1 + 190.0, 52.0, 20.0),
        11.0,
        WEIGHT_NORMAL,
        HAlign::Center,
        c_rgba([0x4C, 0xC2, 0xFF], 0.95),
        s,
    );

    // Continuous cyan optical ray
    draw_line(
        t,
        (eye_x + 22.0, ray_y),
        (bg_plane_x, ray_y),
        c_rgba([0x4C, 0xC2, 0xFF], 0.35),
        4.0,
        s,
    );
    draw_line(
        t,
        (eye_x + 22.0, ray_y),
        (bg_plane_x, ray_y),
        c_rgba([0x80, 0xE5, 0xFF], 0.92),
        1.6,
        s,
    );

    // Glass filter slices
    let slice_rects = axis_slice_rects(view.stack.layers.len());
    for (i, (layer, r)) in view.stack.layers.iter().zip(slice_rects.iter()).enumerate() {
        let selected = view.selected_idx == Some(i);
        let hovered = view.hover == HitTarget::AxisSlice(i);
        let accent = layer.kind.accent_rgb();
        let alpha = if layer.enabled { 0.22 } else { 0.06 };
        let stroke = if selected {
            c_rgba(accent, 1.0)
        } else if hovered {
            c_white(0.65)
        } else {
            c_rgba(accent, if layer.enabled { 0.55 } else { 0.22 })
        };
        fill_round(
            t,
            *r,
            6.0,
            c_rgba(accent, alpha),
            Some((stroke, if selected { 2.2 } else { 1.1 })),
            s,
        );
        // Slanted inner optical sheen bar
        draw_line(
            t,
            (r.0 + r.2 * 0.24, r.1 + 14.0),
            (r.0 + r.2 * 0.76, r.1 + r.3 - 14.0),
            c_white(if layer.enabled { 0.22 } else { 0.05 }),
            1.6,
            s,
        );
        draw_text(
            t,
            text,
            &format!("#{}", i + 1),
            (r.0, r.1 + 6.0, r.2, 18.0),
            10.5,
            WEIGHT_SEMI_BOLD,
            HAlign::Center,
            c_rgba(accent, if layer.enabled { 0.95 } else { 0.40 }),
            s,
        );
        fill_round(
            t,
            (r.0 + 4.0, r.1 + 50.0, r.2 - 8.0, 26.0),
            4.0,
            c_rgba([0x14, 0x17, 0x1D], if layer.enabled { 0.86 } else { 0.65 }),
            None,
            s,
        );
        draw_text(
            t,
            text,
            layer.kind.short_label(),
            (r.0 + 2.0, r.1 + 52.0, r.2 - 4.0, 24.0),
            12.0,
            WEIGHT_SEMI_BOLD,
            HAlign::Center,
            c_white(if layer.enabled { 0.95 } else { 0.40 }),
            s,
        );
        let badge = if !layer.enabled {
            "关闭".to_owned()
        } else if layer.kind == GlassFilterKind::ShapeMask {
            layer.mask_style.label().to_owned()
        } else {
            format!("{}%", (layer.intensity * 100.0).round() as i32)
        };
        draw_text(
            t,
            text,
            &badge,
            (r.0 + 2.0, r.1 + r.3 - 26.0, r.2 - 4.0, 18.0),
            10.0,
            WEIGHT_NORMAL,
            HAlign::Center,
            c_white(if layer.enabled { 0.78 } else { 0.32 }),
            s,
        );
    }

    // Insertion guide line during drag
    if let Some(ins) = view.drop_insert_idx {
        let gx = if view.stack.layers.is_empty() {
            STAGE_RECT.0 + STAGE_RECT.2 * 0.5
        } else if ins == 0 {
            slice_rects[0].0 - 6.0
        } else if ins >= slice_rects.len() {
            let last = slice_rects.last().unwrap();
            last.0 + last.2 + 6.0
        } else {
            (slice_rects[ins - 1].0 + slice_rects[ins - 1].2 + slice_rects[ins].0) * 0.5
        };
        draw_line(
            t,
            (gx, STAGE_RECT.1 + 48.0),
            (gx, STAGE_RECT.1 + 194.0),
            c_rgba([0x4C, 0xC2, 0xFF], 1.0),
            3.0,
            s,
        );
    }

    // --- 2. MIDDLE PANEL: SELECTED FILTER PARAMETERS ---
    fill_round(
        t,
        PARAMS_RECT,
        8.0,
        c_rgba([0x1B, 0x1E, 0x25], 1.0),
        Some((c_rgba([0x6C, 0xCB, 0x5F], 0.40), 1.2)),
        s,
    );
    if let Some(layer) = view.selected_layer() {
        let accent = layer.kind.accent_rgb();
        draw_text(
            t,
            text,
            &format!(
                "{}  ·  {}",
                layer.kind.label(),
                layer.kind.category().label()
            ),
            (PARAMS_RECT.0 + 24.0, PARAMS_RECT.1 + 14.0, 380.0, 28.0),
            15.0,
            WEIGHT_SEMI_BOLD,
            HAlign::Left,
            c_rgba(accent, 1.0),
            s,
        );
        draw_btn(
            action_btn_rect(0),
            if layer.enabled {
                "已启用"
            } else {
                "已停用"
            },
            layer.enabled,
            view.hover == HitTarget::ToggleEnabled,
            false,
        );
        draw_btn(
            action_btn_rect(1),
            "左移",
            false,
            view.hover == HitTarget::MoveLeft,
            false,
        );
        draw_btn(
            action_btn_rect(2),
            "右移",
            false,
            view.hover == HitTarget::MoveRight,
            false,
        );
        draw_btn(
            action_btn_rect(3),
            "重置",
            false,
            view.hover == HitTarget::ResetLayer,
            false,
        );
        draw_btn(
            action_btn_rect(4),
            "删除",
            false,
            view.hover == HitTarget::DeleteLayer,
            true,
        );

        if layer.kind == GlassFilterKind::ShapeMask {
            for (i, mode) in WindowCornerMask::ALL.iter().enumerate() {
                draw_btn(
                    mask_btn_rect(i),
                    mode.label(),
                    layer.mask_style == *mode,
                    view.hover == HitTarget::MaskMode(i),
                    false,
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
                "预设色调",
                (PARAMS_RECT.0 + 24.0, PARAMS_RECT.1 + 106.0, 120.0, 20.0),
                12.0,
                WEIGHT_NORMAL,
                HAlign::Left,
                c_white(0.75),
                s,
            );
            for (i, sw) in SWATCH_COLORS.iter().enumerate() {
                let r = swatch_rect(i);
                let sel = *sw == layer.color;
                fill_round(
                    t,
                    r,
                    6.0,
                    c_rgba(sw.channels(), 1.0),
                    Some((
                        if sel { c_white(1.0) } else { c_white(0.24) },
                        if sel { 2.4 } else { 1.0 },
                    )),
                    s,
                );
            }
        }
        if layer.kind == GlassFilterKind::ToneCurve {
            for (i, ch) in CurveChannel::ALL.iter().enumerate() {
                draw_btn(
                    curve_tab_rect(i),
                    ch.label(),
                    view.curve_channel == *ch,
                    view.hover == HitTarget::CurveTab(i),
                    false,
                );
            }
            draw_btn(
                curve_reset_rect(),
                "重置",
                false,
                view.hover == HitTarget::CurveReset,
                false,
            );
            let cb = curve_box_rect();
            fill_round(
                t,
                cb,
                6.0,
                c_rgba([0x10, 0x12, 0x17], 1.0),
                Some((c_white(0.18), 1.0)),
                s,
            );
            for g in 1..4 {
                let gx = cb.0 + cb.2 * (g as f32 / 4.0);
                let gy = cb.1 + cb.3 * (g as f32 / 4.0);
                draw_line(t, (gx, cb.1), (gx, cb.1 + cb.3), c_white(0.08), 1.0, s);
                draw_line(t, (cb.0, gy), (cb.0 + cb.2, gy), c_white(0.08), 1.0, s);
            }
            draw_line(
                t,
                (cb.0 + 10.0, cb.1 + cb.3 - 10.0),
                (cb.0 + cb.2 - 10.0, cb.1 + 10.0),
                c_white(0.16),
                1.0,
                s,
            );
            let pts = channel_curve(layer, view.curve_channel);
            let cc = view.curve_channel.color();
            let steps = 36;
            let mut prev = (0.0_f32, 0.0_f32);
            for st in 0..=steps {
                let u = st as f32 / steps as f32;
                let v = eval_curve_cpu(u, pts);
                let px = cb.0 + 10.0 + (cb.2 - 20.0) * u;
                let py = cb.1 + cb.3 - 10.0 - (cb.3 - 20.0) * v;
                if st > 0 {
                    draw_line(t, prev, (px, py), c_rgba(cc, 0.95), 2.2, s);
                }
                prev = (px, py);
            }
            for (k, &yv) in pts.iter().enumerate() {
                let kx = cb.0 + 10.0 + (cb.2 - 20.0) * (k as f32 / 4.0);
                let ky = cb.1 + cb.3 - 10.0 - (cb.3 - 20.0) * yv;
                draw_circle(t, kx, ky, 6.0, c_rgba(cc, 1.0), s);
                draw_circle(t, kx, ky, 2.5, c_rgba([0x10, 0x12, 0x17], 1.0), s);
            }
        }
        // Parameter sliders
        for (i, spec) in slider_specs(layer).iter().enumerate() {
            let sr = slider_row_rect(layer.kind, i);
            let label_x = if layer.kind == GlassFilterKind::ToneCurve {
                sr.0 - 16.0
            } else {
                PARAMS_RECT.0 + 24.0
            };
            if layer.kind == GlassFilterKind::ToneCurve {
                draw_text(
                    t,
                    text,
                    spec.label,
                    (sr.0, sr.1 - 24.0, 260.0, 20.0),
                    12.0,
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
                    (label_x, sr.1, 148.0, sr.3),
                    12.5,
                    WEIGHT_NORMAL,
                    HAlign::Left,
                    c_white(0.86),
                    s,
                );
            }
            let frac = ((spec.value - spec.min) / (spec.max - spec.min).max(1e-4)).clamp(0.0, 1.0);
            let cy = sr.1 + sr.3 * 0.5;
            fill_round(t, (sr.0, cy - 2.5, sr.2, 5.0), 2.5, c_white(0.18), None, s);
            fill_round(
                t,
                (sr.0, cy - 2.5, sr.2 * frac, 5.0),
                2.5,
                c_rgba(accent, 0.95),
                None,
                s,
            );
            let tx = sr.0 + sr.2 * frac;
            draw_circle(t, tx, cy, 8.0, c_rgba(accent, 1.0), s);
            draw_circle(t, tx, cy, 3.0, c_white(1.0), s);
            let val_txt = if spec.is_percent {
                format!("{}%", (spec.value * 100.0).round() as i32)
            } else if spec.unit == "px" || spec.unit == "°" {
                format!("{}{}", spec.value.round() as i32, spec.unit)
            } else {
                format!("{:.2}", spec.value)
            };
            draw_text(
                t,
                text,
                &val_txt,
                (sr.0 + sr.2 + 16.0, sr.1, 88.0, sr.3),
                12.0,
                WEIGHT_NORMAL,
                HAlign::Left,
                c_white(0.78),
                s,
            );
        }
    } else {
        draw_text(
            t,
            text,
            "当前滤镜轴为空，请从下方滤镜栏点击或拖入滤镜",
            PARAMS_RECT,
            13.5,
            WEIGHT_NORMAL,
            HAlign::Center,
            c_white(0.55),
            s,
        );
    }

    // --- 3. BOTTOM DOCK: CATEGORY TABS + FILTER CARDS ---
    draw_text(
        t,
        text,
        "滤镜种类",
        (DOCK_RECT.0 + 12.0, TABS_Y, 90.0, 30.0),
        13.0,
        WEIGHT_SEMI_BOLD,
        HAlign::Left,
        c_white(0.90),
        s,
    );
    for (i, cat) in GlassFilterCategory::ALL.iter().enumerate() {
        let r = category_tab_rect(i);
        let active = view.active_category == *cat;
        let hov = view.hover == HitTarget::CategoryTab(i);
        fill_round(
            t,
            r,
            6.0,
            if active {
                c_rgba(view.accent_rgb, 0.25)
            } else if hov {
                c_white(0.12)
            } else {
                c_white(0.05)
            },
            Some((
                if active {
                    c_rgba(view.accent_rgb, 0.90)
                } else {
                    c_white(0.14)
                },
                1.0,
            )),
            s,
        );
        draw_text(
            t,
            text,
            cat.label(),
            r,
            12.0,
            WEIGHT_SEMI_BOLD,
            HAlign::Center,
            c_white(if active { 0.98 } else { 0.78 }),
            s,
        );
    }
    fill_round(
        t,
        DOCK_RECT,
        8.0,
        c_rgba([0x10, 0x12, 0x16], 1.0),
        Some((c_white(0.16), 1.2)),
        s,
    );
    for (i, kind) in view.active_category.kinds().iter().enumerate() {
        let r = dock_card_rect(i);
        let hov = view.hover == HitTarget::DockCard(i);
        let accent = kind.accent_rgb();
        fill_round(
            t,
            r,
            6.0,
            if hov { c_white(0.12) } else { c_white(0.05) },
            Some((
                if hov {
                    c_rgba(accent, 0.90)
                } else {
                    c_white(0.14)
                },
                1.1,
            )),
            s,
        );
        fill_round(
            t,
            (r.0 + 10.0, r.1 + 10.0, r.2 - 20.0, 4.0),
            2.0,
            c_rgba(accent, 0.92),
            None,
            s,
        );
        draw_text(
            t,
            text,
            kind.label(),
            (r.0 + 6.0, r.1 + 30.0, r.2 - 12.0, 26.0),
            13.0,
            WEIGHT_SEMI_BOLD,
            HAlign::Center,
            c_white(0.95),
            s,
        );
        draw_text(
            t,
            text,
            "拖入或点击添加",
            (r.0 + 6.0, r.1 + 64.0, r.2 - 12.0, 20.0),
            10.0,
            WEIGHT_NORMAL,
            HAlign::Center,
            c_white(0.55),
            s,
        );
    }

    // Floating ghost card while dragging from dock onto axis
    if let Some(ActiveDrag::DockAdd {
        kind,
        cursor_x,
        cursor_y,
        dragging: true,
        ..
    }) = view.active_drag
    {
        let ghost = (cursor_x - 56.0, cursor_y - 30.0, 112.0, 60.0);
        fill_round(
            t,
            ghost,
            6.0,
            c_rgba(kind.accent_rgb(), 0.35),
            Some((c_white(0.90), 1.4)),
            s,
        );
        draw_text(
            t,
            text,
            kind.short_label(),
            ghost,
            12.5,
            WEIGHT_SEMI_BOLD,
            HAlign::Center,
            c_white(1.0),
            s,
        );
    }
}

fn emit_settings(state: &mut State, force: bool) {
    let now = Instant::now();
    if !force
        && state
            .last_emit
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(16))
    {
        return;
    }
    state.last_emit = Some(now);
    state.view.stack.sanitize();
    state.settings.glass_filters = state.view.stack.clone();
    state.settings.sync_legacy_from_glass_filters();
    let _ = state.store.save(&state.settings);
    unsafe {
        let _ = PostMessageW(
            Some(state.parent),
            WM_APP_SETTINGS_CHANGED,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

fn redraw(state: &mut State) {
    let _ = unsafe { InvalidateRect(Some(state.hwnd), None, false) };
}

fn client_xy_dip(state: &State, lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32 / state.scale.max(0.5);
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / state.scale.max(0.5);
    (x, y)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut State;
    if raw.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *raw };
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let cw = ((WIDTH_DIP * state.scale).round() as u32).max(1);
            let ch = ((HEIGHT_DIP * state.scale).round() as u32).max(1);
            if state
                .surface
                .as_ref()
                .is_none_or(|surf| surf.dimensions() != (cw, ch))
            {
                state.surface = RenderSurface::new(cw, ch).ok();
            }
            if state.text.is_none() {
                state.text = TextRenderer::new().ok();
            }
            let drawn = if let (Some(surface), Some(text)) =
                (state.surface.as_ref(), state.text.as_ref())
            {
                surface.begin_draw();
                paint_studio(surface.target(), text, &state.view, state.scale);
                surface.finish().ok()
            } else {
                None
            };
            let _ = unsafe { EndPaint(hwnd, &ps) };
            if let Some(pixels) = drawn {
                blit_bgra(hwnd, cw, ch, &pixels);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = unsafe { TrackMouseEvent(&mut tme) };
                state.tracking_leave = true;
            }
            let (x, y) = client_xy_dip(state, lparam);
            if let Some(drag) = state.view.active_drag {
                match drag {
                    ActiveDrag::Slider { slot } => {
                        if let Some(layer) = state.view.selected_layer_mut()
                            && let Some((i, _)) = slider_specs(layer)
                                .iter()
                                .enumerate()
                                .find(|(_, sp)| sp.slot == slot)
                        {
                            let sr = slider_row_rect(layer.kind, i);
                            let frac = (x - sr.0) / sr.2.max(1.0);
                            apply_slider_value(layer, slot, frac);
                            emit_settings(state, false);
                        }
                    }
                    ActiveDrag::CurveKnot { knot } => {
                        let cb = curve_box_rect();
                        let val = 1.0 - ((y - (cb.1 + 10.0)) / (cb.3 - 20.0)).clamp(0.0, 1.0);
                        let ch = state.view.curve_channel;
                        if let Some(layer) = state.view.selected_layer_mut() {
                            channel_curve_mut(layer, ch)[knot] = val;
                            emit_settings(state, false);
                        }
                    }
                    ActiveDrag::ReorderSlice { from } => {
                        state.view.drop_insert_idx =
                            Some(insertion_index_for_x(state.view.stack.layers.len(), x));
                        state.view.active_drag = Some(ActiveDrag::ReorderSlice { from });
                    }
                    ActiveDrag::DockAdd {
                        kind,
                        start_x,
                        start_y,
                        dragging,
                        ..
                    } => {
                        let now_drag = dragging || (x - start_x).hypot(y - start_y) > 8.0;
                        state.view.active_drag = Some(ActiveDrag::DockAdd {
                            kind,
                            start_x,
                            start_y,
                            cursor_x: x,
                            cursor_y: y,
                            dragging: now_drag,
                        });
                        state.view.drop_insert_idx = if now_drag && hit_rect(STAGE_RECT, x, y) {
                            Some(insertion_index_for_x(state.view.stack.layers.len(), x))
                        } else {
                            None
                        };
                    }
                }
                redraw(state);
            } else {
                let h = hit_test(&state.view, x, y);
                if h != state.view.hover {
                    state.view.hover = h;
                    redraw(state);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_ID => {
            state.tracking_leave = false;
            if state.view.hover != HitTarget::None {
                state.view.hover = HitTarget::None;
                redraw(state);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = client_xy_dip(state, lparam);
            match hit_test(&state.view, x, y) {
                HitTarget::ResetAll => {
                    state.settings.reset_glass_filters();
                    state.view.stack = state.settings.glass_filters.clone();
                    state.view.ensure_selection();
                    emit_settings(state, true);
                }
                HitTarget::CloseBtn => {
                    emit_settings(state, true);
                    let _ = unsafe { DestroyWindow(hwnd) };
                    return LRESULT(0);
                }
                HitTarget::AxisSlice(i) => {
                    state.view.selected_idx = Some(i);
                    state.view.active_drag = Some(ActiveDrag::ReorderSlice { from: i });
                    unsafe { SetCapture(hwnd) };
                }
                HitTarget::ToggleEnabled => {
                    if let Some(l) = state.view.selected_layer_mut() {
                        l.enabled = !l.enabled;
                        emit_settings(state, true);
                    }
                }
                HitTarget::MoveLeft => {
                    if let Some(i) = state.view.selected_idx
                        && i > 0
                    {
                        state.view.stack.layers.swap(i, i - 1);
                        state.view.selected_idx = Some(i - 1);
                        emit_settings(state, true);
                    }
                }
                HitTarget::MoveRight => {
                    if let Some(i) = state.view.selected_idx
                        && i + 1 < state.view.stack.layers.len()
                    {
                        state.view.stack.layers.swap(i, i + 1);
                        state.view.selected_idx = Some(i + 1);
                        emit_settings(state, true);
                    }
                }
                HitTarget::ResetLayer => {
                    if let Some(l) = state.view.selected_layer_mut() {
                        *l = GlassFilterLayer::default_for(l.kind);
                        emit_settings(state, true);
                    }
                }
                HitTarget::DeleteLayer => {
                    if let Some(i) = state.view.selected_idx {
                        state.view.stack.layers.remove(i);
                        state.view.ensure_selection();
                        emit_settings(state, true);
                    }
                }
                HitTarget::MaskMode(i) => {
                    if let Some(mode) = WindowCornerMask::ALL.get(i)
                        && let Some(l) = state.view.selected_layer_mut()
                    {
                        l.mask_style = *mode;
                        emit_settings(state, true);
                    }
                }
                HitTarget::Swatch(i) => {
                    if let Some(sw) = SWATCH_COLORS.get(i)
                        && let Some(l) = state.view.selected_layer_mut()
                    {
                        l.color = *sw;
                        emit_settings(state, true);
                    }
                }
                HitTarget::CurveTab(i) => {
                    if let Some(ch) = CurveChannel::ALL.get(i) {
                        state.view.curve_channel = *ch;
                    }
                }
                HitTarget::CurveReset => {
                    let ch = state.view.curve_channel;
                    if let Some(l) = state.view.selected_layer_mut() {
                        *channel_curve_mut(l, ch) = DEFAULT_IDENTITY_CURVE;
                        emit_settings(state, true);
                    }
                }
                HitTarget::CurveKnot(k) => {
                    state.view.active_drag = Some(ActiveDrag::CurveKnot { knot: k });
                    unsafe { SetCapture(hwnd) };
                }
                HitTarget::Slider(slot) => {
                    if let Some(l) = state.view.selected_layer_mut()
                        && let Some((i, _)) = slider_specs(l)
                            .iter()
                            .enumerate()
                            .find(|(_, sp)| sp.slot == slot)
                    {
                        let sr = slider_row_rect(l.kind, i);
                        apply_slider_value(l, slot, (x - sr.0) / sr.2.max(1.0));
                        emit_settings(state, true);
                    }
                    state.view.active_drag = Some(ActiveDrag::Slider { slot });
                    unsafe { SetCapture(hwnd) };
                }
                HitTarget::CategoryTab(i) => {
                    if let Some(cat) = GlassFilterCategory::ALL.get(i) {
                        state.view.active_category = *cat;
                    }
                }
                HitTarget::DockCard(i) => {
                    if let Some(&kind) = state.view.active_category.kinds().get(i) {
                        state.view.active_drag = Some(ActiveDrag::DockAdd {
                            kind,
                            start_x: x,
                            start_y: y,
                            cursor_x: x,
                            cursor_y: y,
                            dragging: false,
                        });
                        unsafe { SetCapture(hwnd) };
                    }
                }
                HitTarget::None => {}
            }
            redraw(state);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(drag) = state.view.active_drag.take() {
                let _ = unsafe { ReleaseCapture() };
                match drag {
                    ActiveDrag::Slider { .. } | ActiveDrag::CurveKnot { .. } => {
                        emit_settings(state, true);
                    }
                    ActiveDrag::ReorderSlice { from } => {
                        if let Some(ins) = state.view.drop_insert_idx.take() {
                            let len = state.view.stack.layers.len();
                            if from < len {
                                let target = if ins > from { ins - 1 } else { ins }.min(len - 1);
                                if target != from {
                                    let item = state.view.stack.layers.remove(from);
                                    state.view.stack.layers.insert(target, item);
                                    state.view.selected_idx = Some(target);
                                    emit_settings(state, true);
                                }
                            }
                        }
                    }
                    ActiveDrag::DockAdd { kind, dragging, .. } => {
                        let ins = state.view.drop_insert_idx.take();
                        let should_add = !dragging || ins.is_some();
                        if should_add && state.view.stack.layers.len() < MAX_GLASS_FILTER_LAYERS {
                            let pos = ins.unwrap_or(state.view.stack.layers.len());
                            let clamped = pos.min(state.view.stack.layers.len());
                            state
                                .view
                                .stack
                                .layers
                                .insert(clamped, GlassFilterLayer::default_for(kind));
                            state.view.selected_idx = Some(clamped);
                            emit_settings(state, true);
                        }
                    }
                }
                state.view.drop_insert_idx = None;
                redraw(state);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = client_xy_dip(state, lparam);
            if let HitTarget::AxisSlice(i) = hit_test(&state.view, x, y) {
                state.view.stack.layers.remove(i);
                state.view.ensure_selection();
                emit_settings(state, true);
                redraw(state);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            state.view.active_drag = None;
            state.view.drop_insert_idx = None;
            redraw(state);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == 0x1B {
                // VK_ESCAPE
                let _ = unsafe { DestroyWindow(hwnd) };
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            ACTIVE_HWND.with(|s| *s.borrow_mut() = 0);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(raw));
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
