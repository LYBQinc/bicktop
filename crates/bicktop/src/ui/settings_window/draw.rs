use bicktop_core::{
    SETTINGS_CONTENT_RGB, SETTINGS_NAV_RGB, SETTINGS_NAV_WIDTH_DIP, SETTINGS_PAGE_TITLE_FONT_DIP,
    Settings,
};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1RenderTarget,
    ID2D1SolidColorBrush,
};

use crate::gfx::d2d::RenderSurface;
use crate::gfx::text::{TextStyle, WEIGHT_NORMAL, WEIGHT_SEMI_BOLD};
use crate::gfx::{ComGuard, text::TextRenderer};
use crate::render::Frame;

use super::layout::{
    ColorPickerTarget, DipRect, SettingsControlId, SettingsLayout, SettingsPage, SettingsTextStyle,
};

mod widgets;

use widgets::{draw_button, draw_choice_row, draw_slider_control, draw_switch};

const WHITE_RGB: [u8; 3] = [255, 255, 255];
const TEXT_SECONDARY_ALPHA: f32 = 0.72;
const TEXT_MUTED_ALPHA: f32 = 0.55;
const HOVER_ALPHA: f32 = 0.10;
const PRESSED_ALPHA: f32 = 0.06;
const SURFACE_STROKE_ALPHA: f32 = 0.14;

#[derive(Clone, Copy)]
struct Drawing<'a> {
    target: &'a ID2D1RenderTarget,
    brush: &'a ID2D1SolidColorBrush,
    scale: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SettingsRenderState<'a> {
    pub scroll_dip: f32,
    pub hovered: Option<SettingsControlId>,
    pub pressed: Option<SettingsControlId>,
    pub search_query: &'a str,
    pub search_focused: bool,
    pub editing_slider: Option<(SettingsControlId, &'a str)>,
    pub expanded_sections: u64,
    pub recording_hotkey: bool,
    pub presets: &'a [bicktop_core::ConfigPreset],
    pub preset_name_draft: &'a str,
    pub preset_name_focused: bool,
    pub filter_axis: Option<&'a super::filter_axis::EmbeddedFilterAxisState>,
}

impl<'a> Drawing<'a> {
    fn px(self, value: f32) -> f32 {
        (value * self.scale).round()
    }

    fn rect(self, rect: DipRect) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.px(rect.x),
            top: self.px(rect.y),
            right: self.px(rect.right()),
            bottom: self.px(rect.bottom()),
        }
    }

    fn fill_rect(self, rect: DipRect, color: D2D1_COLOR_F) {
        let bounds = self.rect(rect);
        if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            return;
        }
        unsafe {
            self.brush.SetColor(&color);
            self.target.FillRectangle(&bounds, self.brush);
        }
    }

    fn rounded(
        self,
        rect: DipRect,
        radius: f32,
        fill: D2D1_COLOR_F,
        outline: Option<D2D1_COLOR_F>,
    ) {
        let bounds = self.rect(rect);
        if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            return;
        }
        let rounded = D2D1_ROUNDED_RECT {
            rect: bounds,
            radiusX: self.px(radius),
            radiusY: self.px(radius),
        };
        unsafe {
            self.brush.SetColor(&fill);
            self.target.FillRoundedRectangle(&rounded, self.brush);
            if let Some(outline) = outline {
                self.brush.SetColor(&outline);
                self.target.DrawRoundedRectangle(
                    &rounded,
                    self.brush,
                    self.px(1.0).max(1.0),
                    None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
                );
            }
        }
    }

    fn circle(self, center: (f32, f32), radius: f32, color: D2D1_COLOR_F) {
        let ellipse = D2D1_ELLIPSE {
            point: Vector2 {
                x: self.px(center.0),
                y: self.px(center.1),
            },
            radiusX: self.px(radius),
            radiusY: self.px(radius),
        };
        unsafe {
            self.brush.SetColor(&color);
            self.target.FillEllipse(&ellipse, self.brush);
        }
    }

    fn line(self, start: (f32, f32), end: (f32, f32), color: D2D1_COLOR_F, width: f32) {
        unsafe {
            self.brush.SetColor(&color);
            self.target.DrawLine(
                Vector2 {
                    x: self.px(start.0),
                    y: self.px(start.1),
                },
                Vector2 {
                    x: self.px(end.0),
                    y: self.px(end.1),
                },
                self.brush,
                self.px(width).max(1.0),
                None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
            );
        }
    }

    fn text(
        self,
        renderer: &TextRenderer,
        value: &str,
        rect: DipRect,
        size: f32,
        weight: u16,
        color: D2D1_COLOR_F,
    ) {
        let style = TextStyle::ui(size * self.scale, weight, color);
        let _ = renderer.draw(
            self.target,
            self.brush,
            value,
            &style,
            self.px(rect.x),
            self.px(rect.y),
            self.px(rect.width).max(1.0),
            self.px(rect.height).max(1.0),
        );
    }
}

fn rgba(rgb: [u8; 3], alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(rgb[0]) / 255.0,
        g: f32::from(rgb[1]) / 255.0,
        b: f32::from(rgb[2]) / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

fn white(alpha: f32) -> D2D1_COLOR_F {
    rgba(WHITE_RGB, alpha)
}

pub fn render_settings_frame(
    settings: &Settings,
    page: SettingsPage,
    size: (u32, u32),
    scale: f32,
    state: SettingsRenderState<'_>,
) -> Result<Frame, String> {
    let (width, height) = size;
    if width == 0 || height == 0 {
        return Err("设置窗口尺寸无效".to_owned());
    }
    let scale = scale.max(0.5);
    let layout = SettingsLayout::new_with_presets(
        page,
        width,
        height,
        scale,
        state.scroll_dip,
        settings,
        state.search_query,
        state.expanded_sections,
        state.presets,
    );
    let _com = ComGuard::new();
    let surface = RenderSurface::new(width, height)?;
    let text = TextRenderer::new()?;
    surface.begin_draw();
    let target = surface.target();
    let initial = white(1.0);
    let brush = unsafe { target.CreateSolidColorBrush(&initial, None) }
        .map_err(|error| format!("创建设置窗口画刷失败：{error}"))?;
    let draw = Drawing {
        target,
        brush: &brush,
        scale,
    };
    let accent_rgb = crate::render::resolved_accent_rgb(settings);
    let accent = rgba(accent_rgb, 1.0);

    let clear = rgba(SETTINGS_CONTENT_RGB, 1.0);
    unsafe {
        target.Clear(Some(&clear));
    }
    draw.fill_rect(
        DipRect::new(0.0, 0.0, SETTINGS_NAV_WIDTH_DIP, layout.height_dip),
        rgba(SETTINGS_NAV_RGB, 1.0),
    );
    draw_navigation(&draw, &text, &layout, accent, state, settings);
    let page_heading = if !state.search_query.trim().is_empty() {
        "搜索设置"
    } else {
        layout.page.label()
    };
    draw.text(
        &text,
        page_heading,
        layout.page_title_rect(),
        SETTINGS_PAGE_TITLE_FONT_DIP,
        300,
        white(0.96),
    );

    let clip = D2D_RECT_F {
        left: draw.px(SETTINGS_NAV_WIDTH_DIP),
        top: draw.px(80.0),
        right: width as f32,
        bottom: height as f32,
    };
    unsafe {
        target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    draw_text_blocks(&draw, &text, &layout);
    if !state.search_query.trim().is_empty() {
        draw_search_results(&draw, &text, &layout, accent_rgb, state);
    } else {
        draw_controls(
            &draw,
            &text,
            &layout,
            settings,
            accent_rgb,
            state.expanded_sections,
            state.recording_hotkey,
            state.hovered,
            state.pressed,
            state.editing_slider,
            state.presets,
            state.preset_name_draft,
            state.preset_name_focused,
            state.filter_axis,
        );
    }
    unsafe {
        target.PopAxisAlignedClip();
    }

    let pixels = surface.finish()?;
    Frame::from_bgra(width, height, pixels)
}

fn draw_text_blocks(draw: &Drawing<'_>, text: &TextRenderer, layout: &SettingsLayout) {
    for block in &layout.texts {
        let (size, weight, alpha) = match block.style {
            SettingsTextStyle::Section => (16.0, WEIGHT_SEMI_BOLD, 0.96),
            SettingsTextStyle::Label => (14.0, WEIGHT_NORMAL, 0.90),
            SettingsTextStyle::Description => (12.0, WEIGHT_NORMAL, TEXT_MUTED_ALPHA),
            SettingsTextStyle::Body => (14.0, WEIGHT_NORMAL, 0.80),
        };
        draw.text(text, block.text, block.rect, size, weight, white(alpha));
    }
}

fn draw_search_results(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    accent_rgb: [u8; 3],
    state: SettingsRenderState<'_>,
) {
    let matches = super::search::search_settings(state.search_query);
    for (index, item) in matches.into_iter().enumerate() {
        let id = SettingsControlId::SearchResult(index);
        if let Some(rect) = layout.control(id) {
            let label = format!("{}  ·  {}", item.title, item.page.label());
            draw_choice_row(
                draw,
                text,
                rect,
                &label,
                false,
                state.hovered == Some(id),
                state.pressed == Some(id),
                accent_rgb,
                true,
            );
        }
    }
}

fn draw_navigation(
    draw: &Drawing<'_>,
    text: &TextRenderer,
    layout: &SettingsLayout,
    accent: D2D1_COLOR_F,
    state: SettingsRenderState<'_>,
    settings: &Settings,
) {
    if let Some(box_rect) = layout.control(SettingsControlId::SearchBox) {
        let outline = if state.search_focused {
            accent
        } else {
            white(0.18)
        };
        draw.rounded(box_rect, 4.0, white(0.06), Some(outline));
        let display = if state.search_query.is_empty() {
            if state.search_focused {
                "|".to_owned()
            } else {
                "搜索设置...".to_owned()
            }
        } else if state.search_focused {
            format!("{}|", state.search_query)
        } else {
            state.search_query.to_owned()
        };
        let alpha = if state.search_query.is_empty() && !state.search_focused {
            TEXT_MUTED_ALPHA
        } else {
            0.94
        };
        draw.text(
            text,
            &display,
            DipRect::new(
                box_rect.x + 10.0,
                box_rect.y + 8.0,
                box_rect.width - 20.0,
                20.0,
            ),
            13.0,
            WEIGHT_NORMAL,
            white(alpha),
        );
    }
    for page in SettingsPage::ALL {
        let Some(rect) = layout.control(SettingsControlId::Nav(page)) else {
            continue;
        };
        let selected = state.search_query.trim().is_empty() && page == layout.page;
        if selected {
            draw.fill_rect(rect, white(0.08));
            draw.fill_rect(DipRect::new(0.0, rect.y + 6.0, 2.0, 20.0), accent);
        } else if state.hovered == Some(SettingsControlId::Nav(page)) {
            draw.fill_rect(rect, white(0.04));
        }
        draw_page_icon(draw, page, rect.x + 20.0, rect.y + 8.0, white(0.92));
        draw.text(
            text,
            page.label(),
            DipRect::new(rect.x + 56.0, rect.y + 6.0, 160.0, 20.0),
            14.0,
            if selected {
                WEIGHT_SEMI_BOLD
            } else {
                WEIGHT_NORMAL
            },
            white(if selected { 0.96 } else { 0.80 }),
        );
    }
    if let Some(upd_rect) = layout.control(SettingsControlId::SidebarCheckUpdates) {
        draw.line(
            (16.0, upd_rect.y - 10.0),
            (SETTINGS_NAV_WIDTH_DIP - 16.0, upd_rect.y - 10.0),
            white(0.10),
            1.0,
        );
        let hovered = state.hovered == Some(SettingsControlId::SidebarCheckUpdates);
        let pressed = state.pressed == Some(SettingsControlId::SidebarCheckUpdates);
        let bg = if pressed {
            white(0.06)
        } else if hovered {
            white(0.12)
        } else {
            white(0.05)
        };
        draw.rounded(upd_rect, 4.0, bg, Some(white(0.14)));
        draw.text(
            text,
            "检查更新",
            DipRect::new(
                upd_rect.x + 12.0,
                upd_rect.y + 5.0,
                upd_rect.width - 24.0,
                18.0,
            ),
            12.5,
            WEIGHT_NORMAL,
            white(0.90),
        );
    }
    if let Some(ob_rect) = layout.control(SettingsControlId::SidebarOnboarding) {
        let hovered = state.hovered == Some(SettingsControlId::SidebarOnboarding);
        let pressed = state.pressed == Some(SettingsControlId::SidebarOnboarding);
        let bg = if pressed {
            white(0.06)
        } else if hovered {
            white(0.12)
        } else {
            white(0.05)
        };
        draw.rounded(ob_rect, 4.0, bg, Some(white(0.14)));
        draw.text(
            text,
            "配置与教程",
            DipRect::new(
                ob_rect.x + 12.0,
                ob_rect.y + 5.0,
                ob_rect.width - 24.0,
                18.0,
            ),
            12.5,
            WEIGHT_NORMAL,
            white(0.90),
        );
    }
    if let Some(tray_rect) = layout.control(SettingsControlId::ToggleTrayIcon) {
        let hovered = state.hovered == Some(SettingsControlId::ToggleTrayIcon);
        let pressed = state.pressed == Some(SettingsControlId::ToggleTrayIcon);
        let bg = if pressed {
            white(0.06)
        } else if hovered {
            white(0.12)
        } else {
            white(0.05)
        };
        draw.rounded(tray_rect, 4.0, bg, Some(white(0.14)));
        let label = if settings.hide_tray_icon {
            "显示托盘图标"
        } else {
            "隐藏托盘图标"
        };
        draw.text(
            text,
            label,
            DipRect::new(
                tray_rect.x + 12.0,
                tray_rect.y + 5.0,
                tray_rect.width - 24.0,
                18.0,
            ),
            12.5,
            WEIGHT_NORMAL,
            white(0.90),
        );
    }
    if let Some(exit_rect) = layout.control(SettingsControlId::Exit) {
        let hovered = state.hovered == Some(SettingsControlId::Exit);
        let pressed = state.pressed == Some(SettingsControlId::Exit);
        let bg = if pressed {
            rgba([196, 43, 28], 0.55)
        } else if hovered {
            rgba([196, 43, 28], 0.40)
        } else {
            rgba([196, 43, 28], 0.16)
        };
        draw.rounded(exit_rect, 4.0, bg, Some(rgba([232, 92, 78], 0.45)));
        draw.text(
            text,
            "关闭软件",
            DipRect::new(
                exit_rect.x + 12.0,
                exit_rect.y + 5.0,
                exit_rect.width - 24.0,
                18.0,
            ),
            12.5,
            WEIGHT_SEMI_BOLD,
            white(0.95),
        );
    }
    draw.line(
        (SETTINGS_NAV_WIDTH_DIP - 1.0, 0.0),
        (SETTINGS_NAV_WIDTH_DIP - 1.0, layout.height_dip),
        white(0.08),
        1.0,
    );
}

fn draw_page_icon(draw: &Drawing<'_>, page: SettingsPage, x: f32, y: f32, color: D2D1_COLOR_F) {
    match page {
        SettingsPage::ModeAndSummon => {
            draw.rounded(DipRect::new(x + 1.0, y + 1.0, 14.0, 14.0), 3.0, color, None);
            draw.circle((x + 8.0, y + 8.0), 3.0, rgba(SETTINGS_NAV_RGB, 1.0));
        }
        SettingsPage::Theme => {
            draw.circle((x + 8.0, y + 8.0), 7.0, color);
            draw.circle((x + 8.0, y + 8.0), 3.0, rgba(SETTINGS_NAV_RGB, 1.0));
        }
        SettingsPage::TilesAndLayout => {
            draw.rounded(DipRect::new(x, y, 6.0, 6.0), 1.0, color, None);
            draw.rounded(DipRect::new(x + 9.0, y, 6.0, 6.0), 1.0, color, None);
            draw.rounded(DipRect::new(x, y + 9.0, 6.0, 6.0), 1.0, color, None);
            draw.rounded(DipRect::new(x + 9.0, y + 9.0, 6.0, 6.0), 1.0, color, None);
        }
        SettingsPage::Motion => {
            draw.circle((x + 4.0, y + 12.0), 2.5, color);
            draw.circle((x + 11.0, y + 5.0), 4.0, color);
        }
        SettingsPage::ListView => {
            for row in 0..3 {
                draw.circle((x + 1.5, y + 3.0 + row as f32 * 5.5), 1.2, color);
                draw.rounded(
                    DipRect::new(x + 5.0, y + 2.0 + row as f32 * 5.5, 10.0, 2.0),
                    1.0,
                    color,
                    None,
                );
            }
        }
        SettingsPage::ConfigAndSync => {
            draw.rounded(DipRect::new(x + 1.0, y + 2.0, 14.0, 12.0), 2.0, color, None);
            draw.rounded(
                DipRect::new(x + 3.0, y + 4.0, 10.0, 8.0),
                1.0,
                rgba(SETTINGS_NAV_RGB, 1.0),
                None,
            );
            draw.rounded(DipRect::new(x + 5.0, y + 7.0, 6.0, 2.0), 0.5, color, None);
        }
        SettingsPage::TaskbarHost => {
            draw.rounded(DipRect::new(x, y + 10.0, 16.0, 4.0), 1.0, color, None);
            draw.rounded(DipRect::new(x + 1.0, y + 3.0, 5.0, 5.0), 0.0, color, None);
            draw.rounded(DipRect::new(x + 7.0, y + 3.0, 5.0, 5.0), 0.0, color, None);
        }
        SettingsPage::About => {
            draw.circle((x + 8.0, y + 8.0), 7.5, color);
            draw.circle((x + 8.0, y + 8.0), 5.7, rgba(SETTINGS_NAV_RGB, 1.0));
            draw.circle((x + 8.0, y + 4.0), 1.0, color);
            draw.rounded(DipRect::new(x + 7.0, y + 7.0, 2.0, 6.0), 1.0, color, None);
        }
    }
}

mod liquid_glass;
mod pages;
mod pages_extra;
use pages::draw_controls;
use pages::{button_ctrl, choice, draw_slider, switch_ctrl};
