use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::time::Instant;

use bicktop_core::{
    BackgroundEffect, DEFAULT_GROUP_UNITS, DEFAULT_TILE_SCALE, DESKTOP_GROUP_ID, DragTarget,
    Easing, FolderEntry, FolderSnapshot, GridRect, GroupedLayout, LIVE_TILE_TRANSITION_MS,
    ListSortMode, ListViewModel, MENU_CHECK_COLUMN_DIP, MENU_CORNER_RADIUS_DIP,
    MENU_HORIZONTAL_PADDING_DIP, MENU_ROW_HEIGHT_DIP, MENU_SEPARATOR_HEIGHT_DIP,
    MENU_VERTICAL_PADDING_DIP, MenuEntry, NAV_ACCENT_BAR_WIDTH_DIP, NAV_FLYOUT_RADIUS_DIP,
    NAV_FLYOUT_RGB, NAV_FOCUS_RGB, NAV_FOCUS_RING_DIP, NAV_HOVER_OVERLAY_ALPHA, NAV_HOVER_RGB,
    NAV_ICON_RGB, NAV_LIST_FONT_DIP, NAV_LIST_ICON_DIP, NAV_LIST_SURFACE_RGB, NAV_MUTED_RGB,
    NAV_OUTLINE_RGB, NAV_PRESS_OVERLAY_ALPHA, NAV_PRESSED_RGB, NAV_RAIL_HOVER_MS,
    NAV_RAIL_PRESS_MS, NAV_RAIL_RGB, NAV_SECTION_RGB, NAV_VIEW_EXIT_MS, NAV_VIEW_TRANSITION_MS,
    PRESS_ENTER_MS, PowerCommand, RailItem, RevealItem, RevealTimeline, RunMode, SearchResults,
    Settings, SizeTransitionState, SizeTransitionVisual, TILE_PRESS_SCALE, Tile, TileBoard,
    TileColorMode, TileGroup, TileSelection, TileSize, TileSourceKind, ViewMode, apply_drag_target,
    apply_group_drag_target, build_list_view, nav_control_progress, nav_panel_enter_offset_dip,
    nav_panel_enter_opacity, nav_panel_exit_offset_dip, nav_panel_exit_opacity,
    nav_power_enter_offset_dip, nav_pressed_scale, nav_view_enter_offset_dip,
    nav_view_enter_progress, nav_view_exit_opacity, pack, pack_grouped, press_rebound_duration_ms,
    relative_luminance, resolve_group_drag_target, scrollbar_opacity,
    tile_press_rebound_scale_from,
};
use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    ID2D1Bitmap, ID2D1Factory, ID2D1Geometry, ID2D1Layer, ID2D1LinearGradientBrush,
    ID2D1RadialGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
};
use windows::core::Interface;
use windows::core::w;

#[cfg(test)]
use crate::app::compute_geometry;
use crate::app::{
    ActiveGroupDrag, ActiveTileDrag, AnimationKind, App, CanvasScrollbarGeometry, ContextMenuState,
    FolderRowSelection, FolderScrollbarDrag, GridGeometry, ListToolbarControl, NavPanel,
    RenameTarget, ShellFocusTarget, TileDragSettle, TileReboundState, TileRevealState, UiGeometry,
    WallpaperBackground, canvas_scrollbar_geometry,
};
use crate::gfx::icons::{
    IconPixels, IconService, LARGE_HEADER_ICON_DIP, LARGE_ICON_DIP, MEDIUM_ICON_DIP,
    SMALL_ICON_DIP, WIDE_ICON_DIP, icon_pixel_bucket,
};
use crate::gfx::offscreen;
use crate::gfx::text::{
    FontFamily, HAlign, TextRenderer, TextStyle, VAlign, WEIGHT_BOLD, WEIGHT_NORMAL,
    WEIGHT_SEMI_BOLD,
};
use crate::gfx::{ComGuard, d2d::RenderSurface};
use crate::presenter::Presenter;
use crate::ui::list_view::{ListViewGeometry, PixelBounds, clean_scroll};
use crate::ui::search_flyout::{SearchVisualKind, layout_search_rows};

mod cache;
mod canvas;
mod canvas_drag;
mod color;
pub(crate) use color::resolved_accent_rgb;
mod context_menu;
mod footer;
mod foundation;
mod liquid_surface;
mod list;
mod model;
mod navigation;
mod preview;
mod shape_mask;
mod tile;
mod tile_folder_drawer;

pub(crate) use cache::shutdown_render_cache;
pub(crate) use color::*;
pub(crate) use model::{current_window_motion, frame_trace_enabled, target_window_motion};

const BG_LEFT_TOP: D2D1_COLOR_F = color(15, 21, 29);
const BG_LEFT_BOTTOM: D2D1_COLOR_F = color(8, 12, 18);
const SURFACE: D2D1_COLOR_F = color(17, 25, 35);
const SURFACE_SELECTED: D2D1_COLOR_F = color(25, 43, 56);
const OUTLINE: D2D1_COLOR_F = color(33, 48, 65);
const OUTLINE_HOVER: D2D1_COLOR_F = color(52, 76, 98);
const TEXT_PRIMARY: D2D1_COLOR_F = color(235, 243, 251);
const TEXT_SECONDARY: D2D1_COLOR_F = color(144, 163, 184);
const TEXT_MUTED: D2D1_COLOR_F = color(92, 111, 131);
const ERROR: D2D1_COLOR_F = color(244, 117, 126);
const NAV_RAIL: D2D1_COLOR_F = rgb_color(NAV_RAIL_RGB);

fn folder_snapshot_key(path: &str) -> String {
    let mut key = path.replace('/', "\\");
    while key.len() > 3 && key.ends_with('\\') {
        key.pop();
    }
    key.to_lowercase()
}

const fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

fn rect_from_win(bounds: windows::Win32::Foundation::RECT) -> D2D_RECT_F {
    rect(
        bounds.left as f32,
        bounds.top as f32,
        bounds.right as f32,
        bounds.bottom as f32,
    )
}

fn menu_rect_px(bounds: bicktop_core::GridRect, scale: f32) -> D2D_RECT_F {
    rect(
        bounds.x * scale,
        bounds.y * scale,
        (bounds.x + bounds.width) * scale,
        (bounds.y + bounds.height) * scale,
    )
}

#[derive(Clone, Copy)]
pub(crate) struct TextSpec {
    family: FontFamily,
    size: f32,
    weight: u16,
    italic: bool,
}

impl TextSpec {
    const fn ui(size: f32, weight: u16) -> Self {
        Self {
            family: FontFamily::Ui,
            size,
            weight,
            italic: false,
        }
    }

    const fn icon(size: f32, weight: u16) -> Self {
        Self {
            family: FontFamily::Icon,
            size,
            weight,
            italic: false,
        }
    }
}

/// A completed top-down, premultiplied BGRA frame owned on the CPU.
///
/// Direct2D and DirectWrite render into a WIC bitmap; the resulting bytes are
/// uploaded by the DXGI presenter. No GDI window DC or DIB section is involved.
#[derive(Clone, Debug)]
pub struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    backdrop_motion: BackdropMotion,
    motion_baked_into_pixels: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BackdropMotion {
    pub(crate) offset_y: f32,
    pub(crate) scale: f32,
    pub(crate) opacity: f32,
}

impl BackdropMotion {
    pub(crate) const IDENTITY: Self = Self {
        offset_y: 0.0,
        scale: 1.0,
        opacity: 1.0,
    };
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TilePreview {
    Small,
    Medium,
    Wide,
    Large,
    Mixed,
}

#[derive(Clone, Copy)]
struct CanvasTileVisual<'a> {
    bounds: D2D_RECT_F,
    draw_surface: bool,
    draw_content: bool,
    draw_icon: bool,
    selected: bool,
    focused: bool,
    hovered: bool,
    hover_progress: f32,
    icons: Option<&'a IconService>,
    corner_radius_dip: f32,
    tile_color_mode: TileColorMode,
    tile_opacity: f32,
    global_icon_scale: f32,
    show_tile_labels: bool,
    hover_reveal_intensity: f32,
    pointer_x: i32,
    pointer_y: i32,
}

enum RevealSource<'a> {
    App(&'a TileRevealState),
    Synthetic {
        timeline: RevealTimeline,
        elapsed_ms: u32,
    },
}

impl RevealSource<'_> {
    fn evaluate(&self, tile_id: &str, index: usize) -> RevealItem {
        match self {
            Self::App(state) => state.evaluate(tile_id),
            Self::Synthetic {
                timeline,
                elapsed_ms,
            } => timeline.evaluate(index, *elapsed_ms),
        }
    }
}

#[derive(Clone, Copy)]
struct IconDraw<'a> {
    target: &'a str,
    kind: TileSourceKind,
    title: &'a str,
    bounds: D2D_RECT_F,
    accent: D2D1_COLOR_F,
    display_dip: f32,
}

struct RenderModel<'a> {
    width: u32,
    height: u32,
    scale: f32,
    wallpaper: Option<Cow<'a, WallpaperBackground>>,
    system_material: bool,
    geometry: UiGeometry,
    tile_board: Cow<'a, TileBoard>,
    size_transition: Option<Cow<'a, SizeTransitionState>>,
    tile_preview: Option<TilePreview>,
    selection: TileSelection,
    active_tile_drag: Option<ActiveTileDrag>,
    active_tile_resize: Option<crate::app::ActiveTileResize>,
    active_group_drag: Option<ActiveGroupDrag>,
    active_marquee: Option<GridRect>,
    tile_drag_settle: Option<TileDragSettle>,
    icons: Option<&'a IconService>,
    hovered: Option<usize>,
    hover_progress: f32,
    hover_visual_tile: Option<usize>,
    hover_outgoing_tile: Option<usize>,
    hover_outgoing_opacity: f32,
    pressed_tile_id: Option<Cow<'a, str>>,
    pressed_tile_elapsed_ms: u32,
    press_enter_duration_ms: u32,
    rebound: Option<Cow<'a, TileReboundState>>,
    reveal: RevealSource<'a>,
    hovered_group_header: Option<usize>,
    scroll: f32,
    canvas_scrollbar: Option<CanvasScrollbarGeometry>,
    canvas_scrollbar_opacity: f32,
    canvas_scrollbar_expanded: bool,
    status_text: Cow<'a, str>,
    status_opacity: f32,
    nav_panel: NavPanel,
    closing_nav_panel: Option<NavPanel>,
    hovered_rail_item: Option<RailItem>,
    pressed_rail_item: Option<RailItem>,
    nav_hover_elapsed_ms: u32,
    nav_hover_duration_ms: u32,
    nav_press_elapsed_ms: u32,
    nav_press_duration_ms: u32,
    nav_hover_visual_item: Option<RailItem>,
    nav_hover_outgoing_item: Option<RailItem>,
    nav_hover_outgoing_opacity: f32,
    nav_press_visual_item: Option<RailItem>,
    nav_press_outgoing_item: Option<RailItem>,
    nav_press_outgoing_opacity: f32,
    nav_press_outgoing_scale: f32,
    nav_panel_elapsed_ms: u32,
    nav_panel_duration_ms: u32,
    view_mode: ViewMode,
    previous_view: Option<ViewMode>,
    view_transition_elapsed_ms: u32,
    view_transition_duration_ms: u32,
    view_transition_old_opacity: f32,
    search_query: Cow<'a, str>,
    ime_composition: Cow<'a, str>,
    import_mode: bool,
    expanded_tile_folder: Option<&'a str>,
    tile_folder_expand_progress: f32,
    search_results: Cow<'a, SearchResults>,
    search_selection: Option<usize>,
    search_scroll_dip: f32,
    hovered_search_row: Option<usize>,
    pressed_search_row: Option<usize>,
    sys_search_results: Cow<'a, bicktop_core::SysSearchResults>,
    sys_search_selected: Option<usize>,
    sys_search_hovered_row: Option<usize>,
    sys_search_hover_category: Option<bicktop_core::SysSearchCategory>,
    sys_search_hover_clear_query: bool,
    sys_search_hover_clear_history: bool,
    sys_search_hover_open: bool,
    sys_search_hover_options: bool,
    sys_search_menu_open: bool,
    sys_search_menu_anchor: Option<(f32, f32)>,
    sys_search_menu_hovered: Option<usize>,
    sys_search_scroll_dip: f32,
    settings: Cow<'a, Settings>,
    power_selection: usize,
    hovered_power_row: Option<usize>,
    pressed_power_row: Option<usize>,
    list_model: Cow<'a, ListViewModel>,
    list_scroll_dip: f32,
    hovered_list_tile: Option<usize>,
    pressed_list_tile: Option<usize>,
    list_sort_open: bool,
    hovered_list_control: Option<ListToolbarControl>,
    pressed_list_control: Option<ListToolbarControl>,
    hovered_letter_index: Option<usize>,
    hovered_list_header: Option<usize>,
    letter_index_open: bool,
    shell_focus_target: ShellFocusTarget,
    keyboard_focus_visible: bool,
    pointer_x: i32,
    pointer_y: i32,
    animation_kind: AnimationKind,
    animation_progress: f32,
    rename_tile: Option<usize>,
    rename_group: Option<&'a str>,
    rename_text: Option<&'a str>,
    tile_corner_radius_dip: f32,
    tile_color_mode: TileColorMode,
    context_menu: Option<&'a ContextMenuState>,
    closing_context_menu: Option<&'a ContextMenuState>,
    context_menu_enter_duration_ms: u32,
    context_menu_exit_elapsed_ms: u32,
    context_menu_exit_duration_ms: u32,
    gpu_window_motion: bool,
}

struct Painter<'a> {
    target: &'a ID2D1RenderTarget,
    text: &'a TextRenderer,
    factory: &'a ID2D1Factory,
    solid: &'a ID2D1SolidColorBrush,
    left_bg: &'a ID2D1LinearGradientBrush,
    hover_spotlight: &'a ID2D1RadialGradientBrush,
    hover_layer: &'a ID2D1Layer,
    start_layer: &'a ID2D1Layer,
    background_bitmap: Option<&'a ID2D1Bitmap>,
    accent: D2D1_COLOR_F,
    scale: f32,
    opacity: Cell<f32>,
}

impl<'a> Painter<'a> {
    fn draw(&mut self, model: &RenderModel<'_>) -> Result<(), String> {
        if model.gpu_window_motion {
            return self.draw_scene(model);
        }
        let motion = model::start_window_motion(model);
        let width = model.width as f32;
        let height = model.height as f32;
        let opacity = motion.opacity.clamp(0.0, 1.0);
        let mut transform = Matrix3x2::identity();
        if (motion.scale - 1.0).abs() > 0.0005 {
            let center = Vector2::new(width * 0.5, height * 0.5);
            transform = Matrix3x2::translation(-center.x, -center.y)
                * Matrix3x2::scale(motion.scale, motion.scale)
                * Matrix3x2::translation(center.x, center.y);
        }
        if motion.offset_y.abs() > 0.05 {
            transform = transform * Matrix3x2::translation(0.0, motion.offset_y);
        }
        let fade = opacity < 0.999;
        let transformed = transform != Matrix3x2::identity();
        let mut previous = Matrix3x2::identity();
        // SAFETY: The target and reusable layer belong to this draw and are restored below.
        unsafe {
            if transformed {
                self.target.GetTransform(&mut previous);
                self.target.SetTransform(&transform);
            }
            if fade {
                let parameters = D2D1_LAYER_PARAMETERS {
                    contentBounds: rect(0.0, 0.0, width, height),
                    geometricMask: ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                self.target.PushLayer(&parameters, self.start_layer);
            }
        }
        let result = self.draw_scene(model);
        // SAFETY: Restores the exact target state pushed before draw_scene even on an error.
        unsafe {
            if fade {
                self.target.PopLayer();
            }
            if transformed {
                self.target.SetTransform(&previous);
            }
        }
        result
    }

    fn draw_scene(&mut self, model: &RenderModel<'_>) -> Result<(), String> {
        let left_right = model.width as f32;
        let width = model.width as f32;
        let height = model.height as f32;

        if model.wallpaper.is_some() || model.system_material {
            // SAFETY: The bitmap and target share this UI thread and bitmap
            // lifetime, and grayscale AA avoids coloured fringes over the
            // translucent wallpaper.
            unsafe {
                self.target
                    .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            }
        }
        if model.system_material {
            self.draw_system_material_surface(model, left_right, height)?;
        } else if let Some(bitmap) = self.background_bitmap {
            // SAFETY: bitmap was created from model.wallpaper and remains live.
            unsafe {
                self.target.DrawBitmap(
                    bitmap,
                    Some(&rect(0.0, 0.0, width, height)),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        } else {
            // SAFETY: Both gradient brushes were created by this render target
            // and are drawn before the target is ended.
            unsafe {
                self.target
                    .FillRectangle(&rect(0.0, 0.0, left_right, height), self.left_bg);
            }
        }

        self.draw_left(model, left_right)?;

        if let Some(menu) = model.closing_context_menu {
            self.draw_context_menu(model, menu, false)?;
        }
        if let Some(menu) = model.context_menu {
            self.draw_context_menu(model, menu, true)?;
        }
        Ok(())
    }

    fn draw_left(&self, model: &RenderModel<'_>, left_right: f32) -> Result<(), String> {
        if let Some(previous) = model
            .previous_view
            .filter(|_| model.view_transition_duration_ms > 0)
        {
            let exit_duration = ((model.view_transition_duration_ms as f32
                * NAV_VIEW_EXIT_MS as f32
                / NAV_VIEW_TRANSITION_MS as f32)
                .round() as u32)
                .max(1);
            let old_opacity = model.view_transition_old_opacity.clamp(0.0, 1.0)
                * nav_view_exit_opacity(model.view_transition_elapsed_ms, exit_duration);
            if old_opacity > 0.001 {
                self.with_opacity(old_opacity, || self.draw_view(model, previous, left_right))?;
            }

            let enter_opacity = nav_view_enter_progress(
                model.view_transition_elapsed_ms,
                model.view_transition_duration_ms,
            );
            if enter_opacity > 0.001 {
                let offset = nav_view_enter_offset_dip(
                    model.view_transition_elapsed_ms,
                    model.view_transition_duration_ms,
                ) * model.scale;
                self.draw_entering_view(model, enter_opacity, offset, left_right)?;
            }
        } else {
            self.draw_view(model, model.view_mode, left_right)?;
        }
        self.draw_footer(model, left_right)?;
        self.draw_nav_shell(model)
    }

    fn draw_view(
        &self,
        model: &RenderModel<'_>,
        mode: ViewMode,
        left_right: f32,
    ) -> Result<(), String> {
        if let Some(preview) = model.tile_preview {
            self.draw_tile_preview(model, preview, left_right)
        } else {
            match mode {
                ViewMode::Tiles => self.draw_tile_canvas(model, left_right),
                ViewMode::List => self.draw_list_view(model),
            }
        }
    }

    fn draw_entering_view(
        &self,
        model: &RenderModel<'_>,
        opacity: f32,
        offset_y: f32,
        left_right: f32,
    ) -> Result<(), String> {
        let grid = model.geometry.grid;
        let clip = rect(
            grid.viewport_left,
            grid.grid_top,
            grid.viewport_right,
            grid.grid_bottom,
        );
        // SAFETY: The clip is pushed at identity and popped before returning.
        unsafe {
            self.target
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let moved = offset_y.abs() > 0.01;
        let mut previous = Matrix3x2::identity();
        if moved {
            // SAFETY: The target is live and the out pointer is valid.
            unsafe {
                self.target.GetTransform(&mut previous);
            }
            let shift = Matrix3x2::translation(0.0, offset_y);
            let combined = shift * previous;
            // SAFETY: Direct2D transform state belongs to this single-threaded
            // target and is restored before this function returns.
            unsafe {
                self.target.SetTransform(&combined);
            }
        }
        let result = self.with_opacity(opacity, || {
            self.draw_view(model, model.view_mode, left_right)
        });
        if moved {
            // SAFETY: Restores the transform captured above even on error.
            unsafe {
                self.target.SetTransform(&previous);
            }
        }
        // SAFETY: Balances the successful PushAxisAlignedClip above.
        unsafe {
            self.target.PopAxisAlignedClip();
        }
        result
    }
}
fn gradient_brush(
    target: &ID2D1RenderTarget,
    top: D2D1_COLOR_F,
    bottom: D2D1_COLOR_F,
    height: f32,
) -> Result<ID2D1LinearGradientBrush, String> {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: top,
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: bottom,
        },
    ];
    // SAFETY: Stops are contiguous, the target is live, and the enum values
    // request standard sRGB interpolation with clamped endpoints.
    let collection = unsafe {
        target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
    }
    .map_err(|error| format!("创建 Direct2D 渐变停靠点失败：{error}"))?;
    let properties = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2 { x: 0.0, y: 0.0 },
        endPoint: Vector2 {
            x: 0.0,
            y: height.max(1.0),
        },
    };
    // SAFETY: Properties are initialized and `collection` outlives this call.
    unsafe { target.CreateLinearGradientBrush(&properties, None, &collection) }
        .map_err(|error| format!("创建 Direct2D 渐变画刷失败：{error}"))
}

fn board_for_drag_target(
    board: &TileBoard,
    source_index: usize,
    source_tile_id: &str,
    target: Option<&DragTarget>,
    columns: u16,
    tile_gap_dip: f32,
) -> TileBoard {
    let mut resolved = board.clone();
    let Some(target) = target else {
        return resolved;
    };
    let source = resolved
        .tiles
        .get(source_index)
        .filter(|tile| tile.id == source_tile_id)
        .map(|_| source_index)
        .or_else(|| {
            resolved
                .tiles
                .iter()
                .position(|tile| tile.id == source_tile_id)
        });
    if let Some(source) = source {
        let _ = bicktop_core::apply_drag_target_in_grid(
            &mut resolved,
            source,
            target,
            columns,
            tile_gap_dip,
        );
    }
    resolved
}

fn grouped_rects_by_tile_id(
    board: &TileBoard,
    layout: &GroupedLayout,
) -> HashMap<String, GridRect> {
    layout
        .placements
        .iter()
        .filter_map(|placement| {
            board
                .tiles
                .get(placement.tile_index)
                .map(|tile| (tile.id.clone(), placement.rect))
        })
        .collect()
}

fn interpolate_grid_rect(from: GridRect, to: GridRect, progress: f32) -> GridRect {
    let progress = progress.clamp(0.0, 1.0);
    GridRect {
        x: from.x + (to.x - from.x) * progress,
        y: from.y + (to.y - from.y) * progress,
        width: from.width + (to.width - from.width) * progress,
        height: from.height + (to.height - from.height) * progress,
    }
}

fn grid_rect_to_window(grid: GridGeometry, grid_rect: GridRect, scroll_dip: f32) -> D2D_RECT_F {
    rect(
        grid.grid_left + grid_rect.x * grid.scale,
        grid.grid_top + (grid_rect.y - scroll_dip) * grid.scale,
        grid.grid_left + (grid_rect.x + grid_rect.width) * grid.scale,
        grid.grid_top + (grid_rect.y + grid_rect.height - scroll_dip) * grid.scale,
    )
}
mod png_cli;
mod system_search;
pub(crate) use png_cli::{run_bench_cli_from_args, run_png_cli_from_args};
