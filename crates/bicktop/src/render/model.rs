use super::cache::{RENDER_CACHE, RenderCache};
use super::*;

impl Frame {
    pub(crate) fn from_bgra(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, String> {
        if width == 0
            || height == 0
            || width > MAX_RENDER_DIMENSION
            || height > MAX_RENDER_DIMENSION
        {
            return Err(format!(
                "渲染尺寸无效：{width}x{height}（上限 {MAX_RENDER_DIMENSION}）"
            ));
        }
        let expected = usize::try_from(width)
            .ok()
            .and_then(|width| {
                usize::try_from(height)
                    .ok()
                    .and_then(|height| width.checked_mul(height))
            })
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| "渲染像素数量溢出".to_owned())?;
        if pixels.len() != expected {
            return Err(format!(
                "渲染像素长度无效：收到 {}，应为 {expected}",
                pixels.len()
            ));
        }
        Ok(Self {
            width,
            height,
            pixels,
            backdrop_motion: BackdropMotion::IDENTITY,
            motion_baked_into_pixels: false,
        })
    }

    pub fn render(app: &App) -> Option<Self> {
        let model = RenderModel::from_app(app);
        let frame = Self::render_model(&model).ok()?;
        capture_motion_frame(&frame);
        Some(frame)
    }

    pub fn render_live(app: &App, gpu_window_motion: bool) -> Option<Self> {
        let mut model = RenderModel::from_app(app);
        model.gpu_window_motion = gpu_window_motion && !frame_trace_enabled();
        let frame = Self::render_model(&model).ok()?;
        capture_motion_frame(&frame);
        Some(frame)
    }

    pub fn recycle(self) {
        if self.pixels.capacity() == 0
            || self.pixels.capacity() > super::cache::MAX_RECYCLED_FRAME_BYTES
        {
            return;
        }
        RENDER_CACHE.with(|slot| {
            if let Some(cache) = slot.borrow_mut().as_mut()
                && self.pixels.capacity() >= cache.recycled_pixels.capacity()
            {
                cache.recycled_pixels = self.pixels;
            }
        });
    }

    pub(super) fn render_model(model: &RenderModel<'_>) -> Result<Self, String> {
        if model.width == 0
            || model.height == 0
            || model.width > MAX_RENDER_DIMENSION
            || model.height > MAX_RENDER_DIMENSION
        {
            return Err(format!(
                "渲染尺寸无效：{}x{}（上限 {MAX_RENDER_DIMENSION}）",
                model.width, model.height
            ));
        }

        let backdrop_motion = backdrop_motion(model);
        RENDER_CACHE.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot
                .as_ref()
                .is_some_and(|cache| cache.surface.dimensions() != (model.width, model.height))
            {
                *slot = None;
            }
            if slot.is_none() {
                *slot = Some(RenderCache::new(model.width, model.height)?);
            }
            let cache = slot.as_mut().expect("render cache was initialized");
            let wallpaper_sync = cache
                .resources
                .sync_wallpaper(cache.surface.target(), model);
            cache.surface.begin_draw();
            let draw_result = wallpaper_sync.and_then(|()| {
                let mut painter =
                    Painter::new(cache.surface.target(), &cache.text, &cache.resources, model);
                painter.draw(model)
            });
            let mut pixels = std::mem::take(&mut cache.recycled_pixels);
            let pixels_result = cache.surface.finish_into(&mut pixels);
            let result = match (draw_result, pixels_result) {
                (Err(error), _) => Err(error),
                (Ok(()), Ok(())) => {
                    super::shape_mask::apply_window_shape_mask(&mut pixels, model);
                    Ok(Self {
                        width: model.width,
                        height: model.height,
                        pixels,
                        backdrop_motion,
                        motion_baked_into_pixels: !model.gpu_window_motion,
                    })
                }
                (Ok(()), Err(error)) => Err(error),
            };
            if result.is_err() {
                *slot = None;
            }
            result
        })
    }

    /// Produces the isolated P0 high-contrast checkerboard without touching
    /// the filesystem, loading DLLs, or constructing an App.
    #[cfg(test)]
    pub(crate) fn spike_pattern(width: u32, height: u32) -> Option<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let byte_len = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?
            .checked_mul(4)?;
        let mut pixels = vec![0_u8; byte_len];
        let dark = [55_u8, 43, 20, 255];
        let light = [112_u8, 86, 40, 255];
        let width_usize = width as usize;
        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = index % width_usize;
            let y = index / width_usize;
            let source = if ((x / 240) + (y / 160)).is_multiple_of(2) {
                dark
            } else {
                light
            };
            pixel.copy_from_slice(&source);
        }
        Some(Self {
            width,
            height,
            pixels,
            backdrop_motion: BackdropMotion::IDENTITY,
            motion_baked_into_pixels: false,
        })
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub(crate) const fn backdrop_motion(&self) -> BackdropMotion {
        self.backdrop_motion
    }

    #[must_use]
    pub fn motion_baked_into_pixels(&self) -> bool {
        self.motion_baked_into_pixels
    }
}

pub(crate) fn current_window_motion(app: &App) -> BackdropMotion {
    compute_window_motion(
        app.animation_kind,
        app.animation_progress(),
        app.settings.start_animation,
        app.settings.run_mode,
        app.height.max(1) as u32,
    )
}

pub(crate) fn target_window_motion(app: &App) -> BackdropMotion {
    compute_window_motion(
        app.animation_kind,
        1.0,
        app.settings.start_animation,
        app.settings.run_mode,
        app.height.max(1) as u32,
    )
}

pub(super) fn start_window_motion(model: &RenderModel<'_>) -> BackdropMotion {
    compute_window_motion(
        model.animation_kind,
        model.animation_progress,
        model.settings.start_animation,
        model.settings.run_mode,
        model.height,
    )
}

fn compute_window_motion(
    animation_kind: AnimationKind,
    animation_progress: f32,
    start_animation: bicktop_core::StartAnimation,
    run_mode: bicktop_core::RunMode,
    height: u32,
) -> BackdropMotion {
    if !matches!(
        animation_kind,
        AnimationKind::StartOpen | AnimationKind::StartClose
    ) {
        if run_mode == bicktop_core::RunMode::Start && crate::start_mode::is_exit_pending() {
            return BackdropMotion {
                offset_y: 0.0,
                scale: 1.0,
                opacity: 0.0,
            };
        }
        return BackdropMotion::IDENTITY;
    }
    let t = animation_progress.clamp(0.0, 1.0);
    let (eased, opacity) = match animation_kind {
        AnimationKind::StartOpen => {
            let inv = 1.0 - t;
            (1.0 - inv * inv * inv * inv, 1.0 - inv * inv * inv)
        }
        AnimationKind::StartClose => {
            let inv = 1.0 - t;
            (1.0 - t * t * t, inv * inv)
        }
        _ => (1.0, 1.0),
    };
    match start_animation {
        bicktop_core::StartAnimation::Slide => BackdropMotion {
            offset_y: (1.0 - eased) * (height as f32 * 0.14).clamp(48.0, 140.0),
            scale: 1.0,
            opacity,
        },
        bicktop_core::StartAnimation::Fade => BackdropMotion {
            offset_y: 0.0,
            scale: 1.0,
            opacity,
        },
        bicktop_core::StartAnimation::Scale => BackdropMotion {
            offset_y: 0.0,
            scale: 0.88 + 0.12 * eased,
            opacity,
        },
        bicktop_core::StartAnimation::Spring => {
            let spring = if animation_kind == AnimationKind::StartOpen {
                // Damped spring overshoot (~1.05 peak) for crisp open feel.
                1.0 - (-6.5 * t).exp() * (9.0 * t).cos()
            } else {
                eased
            };
            BackdropMotion {
                offset_y: (1.0 - spring) * 32.0,
                scale: 0.90 + 0.10 * spring,
                opacity,
            }
        }
        bicktop_core::StartAnimation::None => BackdropMotion::IDENTITY,
    }
}

fn backdrop_motion(model: &RenderModel<'_>) -> BackdropMotion {
    start_window_motion(model)
}

pub(crate) fn frame_trace_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("BICKTOP_FRAME_TRACE_DIR").is_some())
}

fn capture_motion_frame(frame: &Frame) {
    if !frame_trace_enabled() {
        return;
    }
    let Some(directory) = std::env::var_os("BICKTOP_FRAME_TRACE_DIR") else {
        return;
    };
    static NEXT_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let maximum = std::env::var("BICKTOP_FRAME_TRACE_MAX")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(180);
    let index = NEXT_FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if index >= maximum {
        return;
    }
    let path = std::path::PathBuf::from(directory).join(format!("frame-{index:06}.png"));
    if crate::gfx::offscreen::write_png(frame, &path).is_err() {
        crate::logging::event("motion-trace.write.failed", &[("code", 1)]);
    }
}

impl<'a> RenderModel<'a> {
    pub(super) fn from_app(app: &'a App) -> Self {
        let geometry = app.geometry();
        Self {
            width: app.width.max(1) as u32,
            height: app.height.max(1) as u32,
            scale: geometry.scale,
            wallpaper: (app.run_mode != bicktop_core::RunMode::Start
                || app.settings.background_effect == bicktop_core::BackgroundEffect::Custom)
                .then(|| app.wallpaper.background().map(Cow::Borrowed))
                .flatten(),
            system_material: app.uses_system_material(),
            geometry,
            tile_board: Cow::Borrowed(&app.tile_board),
            size_transition: app.size_transition.as_ref().map(Cow::Borrowed),
            tile_preview: None,
            selection: app.selection.clone(),
            active_tile_drag: app.active_tile_drag.clone(),
            active_tile_resize: app.active_tile_resize,
            active_group_drag: app.active_group_drag.clone(),
            active_marquee: app.active_marquee.as_ref().map(|m| m.content_rect()),
            tile_drag_settle: app.tile_drag_settle.clone(),
            icons: Some(&app.icons),
            hovered: app.hovered,
            hover_progress: app.hover_progress(),
            hover_visual_tile: if app.animation_scale() <= 0.0 {
                app.hovered
            } else {
                app.hover_visual_tile
            },
            hover_outgoing_tile: (app.animation_scale() > 0.0)
                .then_some(app.hover_outgoing_tile)
                .flatten(),
            hover_outgoing_opacity: if app.animation_scale() > 0.0 {
                app.hover_outgoing_start_opacity
                    * (1.0
                        - Easing::EaseInQuad.apply_clamped(
                            app.hover_outgoing_elapsed_ms as f32
                                / app
                                    .scaled_animation_duration(
                                        bicktop_core::tile_ui::HOVER_REVEAL_MS,
                                    )
                                    .max(1) as f32,
                        ))
            } else {
                0.0
            },
            pressed_tile_id: app.pressed_tile_id().map(Cow::Borrowed),
            pressed_tile_elapsed_ms: app.pressed_tile_elapsed_ms(),
            press_enter_duration_ms: app.scaled_animation_duration(PRESS_ENTER_MS),
            rebound: app.rebound.as_ref().map(Cow::Borrowed),
            reveal: RevealSource::App(&app.tile_reveal),
            hovered_group_header: app.hovered_group_header,
            scroll: app.scroll_dip,
            canvas_scrollbar: app.canvas_scrollbar_geometry(),
            canvas_scrollbar_opacity: app.canvas_scrollbar_opacity(),
            canvas_scrollbar_expanded: app.canvas_scrollbar_hovered
                || app.dragging_canvas_scrollbar.is_some(),
            status_text: Cow::Borrowed(app.status_text.as_str()),
            status_opacity: app.status_opacity,
            nav_panel: app.nav_panel,
            closing_nav_panel: app.closing_nav_panel,
            hovered_rail_item: app.hovered_rail_item,
            pressed_rail_item: app.pressed_rail_item,
            nav_hover_elapsed_ms: app.nav_hover_elapsed_ms,
            nav_hover_duration_ms: app.scaled_animation_duration(NAV_RAIL_HOVER_MS),
            nav_press_elapsed_ms: app.nav_press_elapsed_ms,
            nav_press_duration_ms: app.scaled_animation_duration(NAV_RAIL_PRESS_MS),
            nav_hover_visual_item: if app.animation_scale() <= 0.0 {
                app.hovered_rail_item
            } else {
                app.nav_hover_visual_item
            },
            nav_hover_outgoing_item: (app.animation_scale() > 0.0)
                .then_some(app.nav_hover_outgoing_item)
                .flatten(),
            nav_hover_outgoing_opacity: app.nav_hover_outgoing_start_opacity
                * (1.0
                    - Easing::EaseInQuad.apply_clamped(
                        app.nav_hover_outgoing_elapsed_ms as f32
                            / app.scaled_animation_duration(NAV_RAIL_HOVER_MS).max(1) as f32,
                    )),
            nav_press_visual_item: if app.animation_scale() <= 0.0 {
                app.pressed_rail_item
            } else {
                app.nav_press_visual_item
            },
            nav_press_outgoing_item: (app.animation_scale() > 0.0)
                .then_some(app.nav_press_outgoing_item)
                .flatten(),
            nav_press_outgoing_opacity: app.nav_press_outgoing_start_opacity
                * (1.0
                    - Easing::EaseInQuad.apply_clamped(
                        app.nav_press_outgoing_elapsed_ms as f32
                            / app.scaled_animation_duration(NAV_RAIL_PRESS_MS).max(1) as f32,
                    )),
            nav_press_outgoing_scale: app.nav_press_outgoing_start_scale
                + (1.0 - app.nav_press_outgoing_start_scale)
                    * nav_control_progress(
                        app.nav_press_outgoing_elapsed_ms,
                        app.scaled_animation_duration(NAV_RAIL_PRESS_MS),
                    ),
            nav_panel_elapsed_ms: app.nav_panel_elapsed_ms,
            nav_panel_duration_ms: app.nav_panel_duration_ms,
            view_mode: app.view_mode,
            previous_view: app.previous_view,
            view_transition_elapsed_ms: app.view_transition_elapsed_ms,
            view_transition_duration_ms: app.view_transition_duration_ms,
            view_transition_old_opacity: app.view_transition_old_opacity,
            search_query: Cow::Borrowed(app.search_input.query()),
            ime_composition: Cow::Borrowed(&app.ime_composition),
            import_mode: app.import_mode,
            expanded_tile_folder: app.expanded_tile_folder.as_deref(),
            tile_folder_expand_progress: if app.tile_folder_expand_duration_ms == 0 {
                1.0
            } else {
                Easing::EaseOutCubic.apply_clamped(
                    app.tile_folder_expand_elapsed_ms as f32
                        / app.tile_folder_expand_duration_ms as f32,
                )
            },
            search_results: Cow::Borrowed(&app.search_results),
            search_selection: app.search_selection,
            search_scroll_dip: app.search_scroll_dip,
            hovered_search_row: app.hovered_search_row,
            pressed_search_row: app.pressed_search_row,
            sys_search_results: Cow::Borrowed(&app.sys_search_results),
            sys_search_selected: app.sys_search_selected,
            sys_search_hovered_row: app.sys_search_hovered_row,
            sys_search_hover_category: app.sys_search_hover_category,
            sys_search_hover_clear_query: app.sys_search_hover_clear_query,
            sys_search_hover_clear_history: app.sys_search_hover_clear_history,
            sys_search_hover_open: app.sys_search_hover_open,
            sys_search_hover_options: app.sys_search_hover_options,
            sys_search_menu_open: app.sys_search_menu_open,
            sys_search_menu_anchor: app.sys_search_menu_anchor,
            sys_search_menu_hovered: app.sys_search_menu_hovered,
            sys_search_scroll_dip: app.sys_search_scroll_dip,
            settings: Cow::Borrowed(&app.settings),
            power_selection: app.power_selection,
            hovered_power_row: app.hovered_power_row,
            pressed_power_row: app.pressed_power_row,
            list_model: Cow::Borrowed(&app.list_model),
            list_scroll_dip: app.list_scroll_dip,
            hovered_list_tile: app.hovered_list_tile,
            pressed_list_tile: app.pressed_list_tile,
            list_sort_open: app.list_sort_open,
            hovered_list_control: app.hovered_list_control,
            pressed_list_control: app.pressed_list_control,
            hovered_letter_index: app.hovered_letter_index,
            hovered_list_header: app.hovered_list_header,
            letter_index_open: app.letter_index_open,
            shell_focus_target: app.shell_focus_target,
            keyboard_focus_visible: app.keyboard_focus_visible,
            pointer_x: app.pointer_x,
            pointer_y: app.pointer_y,
            animation_kind: app.animation_kind,
            animation_progress: app.animation_progress(),
            rename_tile: app
                .rename_state
                .as_ref()
                .and_then(|state| match state.target {
                    RenameTarget::Tile { index } => Some(index),
                    RenameTarget::Group { .. } => None,
                }),
            rename_group: app
                .rename_state
                .as_ref()
                .and_then(|state| match &state.target {
                    RenameTarget::Group { group_id } => Some(group_id.as_str()),
                    RenameTarget::Tile { .. } => None,
                }),
            rename_text: app.rename_state.as_ref().map(|state| state.text.as_str()),
            tile_corner_radius_dip: app.settings.tile_corner_radius_dip.clamp(0.0, 8.0),
            tile_color_mode: app.settings.tile_color_mode,
            context_menu: app.context_menu.as_ref(),
            closing_context_menu: app.closing_context_menu.as_ref(),
            context_menu_enter_duration_ms: app.scaled_animation_duration(150),
            context_menu_exit_elapsed_ms: app.context_menu_exit_elapsed_ms,
            context_menu_exit_duration_ms: app.scaled_animation_duration(110),
            gpu_window_motion: false,
        }
    }

    pub(super) fn reveal_for(&self, tile_id: &str, index: usize) -> RevealItem {
        self.reveal.evaluate(tile_id, index)
    }

    pub(super) fn press_scale_for_tile(&self, tile_id: &str) -> (f32, f32) {
        if self.pressed_tile_id.as_deref() == Some(tile_id) {
            let progress = if self.press_enter_duration_ms == 0 {
                1.0
            } else {
                Easing::EaseOutCubic.apply_clamped(
                    self.pressed_tile_elapsed_ms as f32 / self.press_enter_duration_ms as f32,
                )
            };
            return (
                1.0 + (TILE_PRESS_SCALE - 1.0) * progress,
                PRESS_SHADOW_STRENGTH * progress,
            );
        }
        let Some(rebound) = self
            .rebound
            .as_deref()
            .filter(|rebound| rebound.tile_id == tile_id)
        else {
            return (1.0, 0.0);
        };
        let progress = if rebound.duration_ms == 0 {
            1.0
        } else {
            (rebound.elapsed_ms as f32 / rebound.duration_ms as f32).clamp(0.0, 1.0)
        };
        (
            tile_press_rebound_scale_from(
                rebound.start_scale,
                rebound.elapsed_ms,
                rebound.duration_ms,
            ),
            PRESS_SHADOW_STRENGTH * (1.0 - progress),
        )
    }
}
