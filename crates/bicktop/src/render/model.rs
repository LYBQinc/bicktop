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
        })
    }

    pub fn render(app: &App) -> Option<Self> {
        let model = RenderModel::from_app(app);
        let frame = Self::render_model(&model).ok()?;
        capture_motion_frame(&frame);
        Some(frame)
    }

    pub fn render_live(app: &App, gpu_window_motion: bool) -> Option<Self> {
        let model = build_live_model(app, gpu_window_motion);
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
            cache.surface.begin_draw();
            let draw_result = draw_model_to_target(
                cache.surface.target(),
                &cache.text,
                &mut cache.resources,
                model,
                false,
            );
            let mut pixels = std::mem::take(&mut cache.recycled_pixels);
            let pixels_result = cache.surface.finish_into(&mut pixels);
            let result = match (draw_result, pixels_result) {
                (Err(error), _) => Err(error),
                (Ok(_), Ok(())) => {
                    super::shape_mask::apply_window_shape_mask(&mut pixels, model);
                    Ok(Self {
                        width: model.width,
                        height: model.height,
                        pixels,
                        backdrop_motion,
                    })
                }
                (Ok(_), Err(error)) => Err(error),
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
}

pub(crate) fn build_live_model(app: &App, gpu_window_motion: bool) -> RenderModel<'_> {
    let mut model = RenderModel::from_app(app);
    model.gpu_window_motion = gpu_window_motion && !frame_trace_enabled();
    model
}

/// Renders `model` onto an arbitrary live Direct2D render target (WIC or GPU
/// swap chain back buffer). When `apply_gpu_shape_mask` is true, Start-mode
/// rounded corners are applied on the GPU via a cached geometric layer mask.
pub(crate) fn draw_model_to_target(
    target: &ID2D1RenderTarget,
    text: &TextRenderer,
    resources: &mut cache::RenderResources,
    model: &RenderModel<'_>,
    apply_gpu_shape_mask: bool,
) -> Result<BackdropMotion, String> {
    resources.sync_wallpaper(target, model)?;
    let mask_radius = if apply_gpu_shape_mask {
        super::shape_mask::window_corner_radius_px(model)
    } else {
        0.0
    };
    let mask_geom = if mask_radius > 0.5 {
        Some(resources.window_mask_geometry(model.width, model.height, mask_radius)?)
    } else {
        None
    };
    let mask_pushed = if let Some(geom) = mask_geom.as_ref() {
        let mask: ID2D1Geometry = geom
            .cast()
            .map_err(|error| format!("转换窗口圆角遮罩失败：{error}"))?;
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: rect(0.0, 0.0, model.width as f32, model.height as f32),
            geometricMask: ManuallyDrop::new(Some(mask)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        // SAFETY: `target` is inside BeginDraw/EndDraw and the layer belongs to it.
        unsafe {
            target.PushLayer(&params, &resources.window_mask_layer);
            let _ = ManuallyDrop::into_inner(params.geometricMask);
            let _ = ManuallyDrop::into_inner(params.opacityBrush);
        }
        true
    } else {
        false
    };
    let motion = backdrop_motion(model);
    let flow_clip = motion.flow.active && motion.flow.front_u < 0.999;
    let flow_pushed = if flow_clip {
        let h = model.height as f32;
        let front_y = (1.0 - motion.flow.front_u) * h;
        let fade_px = (36.0 * model.scale.max(0.75)).max(8.0);
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: fade(color(255, 255, 255), 0.0),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color(255, 255, 255),
            },
        ];
        let brush = unsafe {
            target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .and_then(|collection| {
                    target.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: Vector2::new(0.0, front_y),
                            endPoint: Vector2::new(0.0, front_y + fade_px),
                        },
                        None,
                        &collection,
                    )
                })
        }
        .map_err(|error| format!("创建流入渐变遮罩失败：{error}"))?;
        let opacity_brush: windows::Win32::Graphics::Direct2D::ID2D1Brush = brush
            .cast()
            .map_err(|error| format!("转换流入渐变遮罩失败：{error}"))?;
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: rect(0.0, (front_y - 4.0).max(0.0), model.width as f32, h),
            geometricMask: ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: ManuallyDrop::new(Some(opacity_brush)),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        // SAFETY: `target` is inside BeginDraw/EndDraw and `flow_mask_layer` is distinct from `window_mask_layer`.
        unsafe {
            target.PushLayer(&params, &resources.flow_mask_layer);
            let _ = ManuallyDrop::into_inner(params.geometricMask);
            let _ = ManuallyDrop::into_inner(params.opacityBrush);
        }
        true
    } else {
        false
    };
    let carry_y = if flow_pushed {
        (1.0 - motion.flow.front_u) * 14.0 * model.scale.max(0.75)
    } else {
        0.0
    };
    if carry_y.abs() > 0.01 {
        unsafe {
            target.SetTransform(&Matrix3x2::translation(0.0, carry_y));
        }
    }
    let draw_result = {
        let mut painter = Painter::new(target, text, resources, model);
        painter.draw(model)
    };
    if carry_y.abs() > 0.01 {
        unsafe {
            target.SetTransform(&Matrix3x2::identity());
        }
    }
    if flow_pushed {
        // SAFETY: Balances the flow PushLayer call above on every path.
        unsafe { target.PopLayer() };
    }
    if mask_pushed {
        // SAFETY: Balances the PushLayer call above on every path.
        unsafe { target.PopLayer() };
    }
    draw_result?;
    Ok(motion)
}

pub(crate) fn current_window_motion(app: &App) -> BackdropMotion {
    compute_window_motion(
        app.animation_kind,
        app.animation_progress(),
        app.settings.start_animation,
        app.settings.background_effect,
        app.settings.run_mode,
        app.height.max(1) as u32,
    )
}

pub(crate) fn start_motion_at_zero(app: &App) -> BackdropMotion {
    compute_window_motion(
        AnimationKind::StartOpen,
        0.0,
        app.settings.start_animation,
        app.settings.background_effect,
        app.settings.run_mode,
        app.height.max(1) as u32,
    )
}

pub(crate) fn end_motion_for_close(app: &App) -> BackdropMotion {
    compute_window_motion(
        AnimationKind::StartClose,
        1.0,
        app.settings.start_animation,
        app.settings.background_effect,
        app.settings.run_mode,
        app.height.max(1) as u32,
    )
}

pub(crate) fn start_window_motion(model: &RenderModel<'_>) -> BackdropMotion {
    compute_window_motion(
        model.animation_kind,
        model.animation_progress,
        model.settings.start_animation,
        model.settings.background_effect,
        model.settings.run_mode,
        model.height,
    )
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn compute_flow_mean_g(front_u: f32, crest_u: f32, crest_sigma: f32) -> f32 {
    let hi = front_u.clamp(0.08, 1.0);
    let sigma = crest_sigma.max(0.06);
    let mut sum = 0.0_f32;
    const SAMPLES: usize = 9;
    for i in 0..SAMPLES {
        let frac = i as f32 / (SAMPLES - 1) as f32;
        let u = frac * hi;
        let z = (u - crest_u) / sigma;
        sum += (-0.5 * z * z).exp();
    }
    sum / SAMPLES as f32
}

fn compute_window_motion(
    animation_kind: AnimationKind,
    animation_progress: f32,
    start_animation: bicktop_core::StartAnimation,
    background_effect: bicktop_core::BackgroundEffect,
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
                scale_x: 1.0,
                scale_y: 1.0,
                opacity: 0.0,
                optical_boost: 0.0,
                pivot_y: 0.5,
                flow: FlowWaveMotion::INACTIVE,
            };
        }
        return BackdropMotion::IDENTITY;
    }
    let effective = start_animation.effective_for(background_effect);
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
    match effective {
        bicktop_core::StartAnimation::Slide => BackdropMotion {
            offset_y: (1.0 - eased) * (height as f32 * 0.14).clamp(48.0, 140.0),
            scale_x: 1.0,
            scale_y: 1.0,
            opacity,
            optical_boost: 0.0,
            pivot_y: 0.5,
            flow: FlowWaveMotion::INACTIVE,
        },
        bicktop_core::StartAnimation::Fade => BackdropMotion {
            offset_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            opacity,
            optical_boost: 0.0,
            pivot_y: 0.5,
            flow: FlowWaveMotion::INACTIVE,
        },
        bicktop_core::StartAnimation::Scale => {
            let s = 0.88 + 0.12 * eased;
            BackdropMotion {
                offset_y: 0.0,
                scale_x: s,
                scale_y: s,
                opacity,
                optical_boost: 0.0,
                pivot_y: 0.5,
                flow: FlowWaveMotion::INACTIVE,
            }
        }
        bicktop_core::StartAnimation::Spring => {
            let slide_dist = (height as f32 * 0.16).clamp(60.0, 140.0);
            if animation_kind == AnimationKind::StartOpen {
                // Bottom-anchored 3-phase elastic slide: 冲入 (launch stretch) ->
                // 刹车 (braking compression) -> 回正 (elastic settle rebound).
                let u_arr = (t / 0.36).min(1.0);
                let offset_y = (1.0 - u_arr).powf(2.4) * slide_dist;
                let launch = 0.052 * (-((t - 0.17) / 0.108).powi(2)).exp();
                let brake = -0.038 * (-((t - 0.48) / 0.115).powi(2)).exp();
                let rebound = 0.009 * (-((t - 0.75) / 0.105).powi(2)).exp();
                let tail = 1.0 - smoothstep(0.86, 1.0, t);
                let strain = (launch + brake + rebound) * tail;
                let scale_y = 1.0 + strain;
                let scale_x = 1.0 / scale_y.sqrt();
                let op_u = (t / 0.22).min(1.0);
                let spring_opacity = 1.0 - (1.0 - op_u).powi(2);
                BackdropMotion {
                    offset_y,
                    scale_x,
                    scale_y,
                    opacity: spring_opacity,
                    optical_boost: (strain.abs() * 16.0).clamp(0.0, 1.0),
                    pivot_y: 1.0,
                    flow: FlowWaveMotion::INACTIVE,
                }
            } else {
                // Brief press-down anticipation, then downward whip stretch.
                let antic = -0.022 * (-((t - 0.12) / 0.085).powi(2)).exp();
                let u_down = ((t - 0.18) / 0.82).clamp(0.0, 1.0);
                let offset_y = u_down.powf(2.3) * slide_dist;
                let whip = 0.050 * u_down.powf(1.5);
                let strain = antic + whip;
                let scale_y = 1.0 + strain;
                let scale_x = 1.0 / scale_y.sqrt();
                let inv = 1.0 - t;
                BackdropMotion {
                    offset_y,
                    scale_x,
                    scale_y,
                    opacity: inv * inv,
                    optical_boost: (strain.abs() * 14.0).clamp(0.0, 1.0),
                    pivot_y: 1.0,
                    flow: FlowWaveMotion::INACTIVE,
                }
            }
        }
        bicktop_core::StartAnimation::Flow => {
            if animation_kind == AnimationKind::StartOpen {
                let (front_u, crest_u, crest_sigma, crest_amp, meniscus_amp) = if t <= 0.56 {
                    // Phase 1: wave surges upward and crest builds volume/height.
                    let f = (t / 0.56).clamp(0.0, 1.0);
                    let front_u = 1.0 - (1.0 - f).powf(2.35);
                    let crest_u = (front_u - 0.105 * f.sqrt()).max(0.0);
                    let crest_sigma = 0.125 + 0.015 * f;
                    let crest_amp = 0.22 + 0.78 * smoothstep(0.0, 0.54, t);
                    let meniscus_amp = 1.0 - smoothstep(0.76, 1.0, front_u);
                    (front_u, crest_u, crest_sigma, crest_amp, meniscus_amp)
                } else {
                    // Phase 2: crest hits top edge and spreads backward until flat.
                    let s = ((t - 0.56) / 0.44).clamp(0.0, 1.0);
                    let se = 1.0 - (1.0 - s).powf(2.15);
                    let crest_u = 0.895 - 0.46 * se;
                    let crest_sigma = 0.14 + 0.54 * se;
                    let crest_amp = (1.0 - se).powf(1.55) * (1.0 - smoothstep(0.90, 1.0, s));
                    (1.0, crest_u, crest_sigma, crest_amp, 0.0)
                };
                let mean_g = compute_flow_mean_g(front_u, crest_u, crest_sigma);
                BackdropMotion {
                    offset_y: 0.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    opacity: smoothstep(0.0, 0.10, t),
                    optical_boost: (crest_amp * 0.45).clamp(0.0, 1.0),
                    pivot_y: 1.0,
                    flow: FlowWaveMotion {
                        active: true,
                        front_u,
                        crest_u,
                        crest_sigma,
                        crest_amp,
                        mean_g,
                        meniscus_amp,
                        phase: t,
                    },
                }
            } else {
                // Reverse drain back into the taskbar with a modest trailing crest.
                let front_u = (1.0 - t.powf(1.85)).clamp(0.0, 1.0);
                let crest_u = (front_u - 0.09 * front_u).max(0.0);
                let crest_sigma = 0.14 + 0.08 * (1.0 - front_u);
                let crest_amp = 0.65 * (t * std::f32::consts::PI).sin().max(0.0);
                let meniscus_amp =
                    (1.0 - smoothstep(0.85, 1.0, front_u)) * smoothstep(0.0, 0.15, front_u);
                let mean_g = compute_flow_mean_g(front_u, crest_u, crest_sigma);
                BackdropMotion {
                    offset_y: 0.0,
                    scale_x: 1.0,
                    scale_y: 1.0,
                    opacity: (1.0 - smoothstep(0.70, 1.0, t)).clamp(0.0, 1.0),
                    optical_boost: (crest_amp * 0.35).clamp(0.0, 1.0),
                    pivot_y: 1.0,
                    flow: FlowWaveMotion {
                        active: true,
                        front_u,
                        crest_u,
                        crest_sigma,
                        crest_amp,
                        mean_g,
                        meniscus_amp,
                        phase: t,
                    },
                }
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
            folder_child_drag: app.active_folder_child_drag.as_ref(),
            start_tree_drag: app.active_start_tree_drag.as_ref(),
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
            account_selection: app.account_selection,
            hovered_account_row: app.hovered_account_row,
            pressed_account_row: app.pressed_account_row,
            rail_expand_progress: app.rail_expand_progress,
            start_app_tree: &app.start_app_tree,
            start_tree_expanded_folders: &app.start_tree_expanded_folders,
            start_tree_scroll_dip: app.start_tree_scroll_dip,
            pressed_start_tree_row: app.pressed_start_tree_row,
            start_tree_scrollbar_opacity: app.start_tree_scrollbar_opacity,
            start_tree_hover_visual_row: app.start_tree_hover_visual_row,
            start_tree_hover_progress: bicktop_core::hover_reveal_progress(
                app.start_tree_hover_elapsed_ms,
                app.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS),
            ),
            start_tree_hover_outgoing_row: app.start_tree_hover_outgoing_row,
            start_tree_hover_outgoing_opacity: app.start_tree_hover_outgoing_start_opacity
                * (1.0
                    - bicktop_core::hover_reveal_progress(
                        app.start_tree_hover_outgoing_elapsed_ms,
                        app.scaled_animation_duration(bicktop_core::tile_ui::HOVER_REVEAL_MS),
                    )),
            user_display_name: crate::power::current_user_display_name(),
            list_model: Cow::Borrowed(&app.list_model),
            installed_apps: &app.installed_apps,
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
            tile_corner_radius_dip: app.settings.tile_corner_radius_dip.clamp(
                bicktop_core::TILE_CORNER_RADIUS_MIN_DIP,
                bicktop_core::TILE_CORNER_RADIUS_MAX_DIP,
            ),
            tile_color_mode: app.settings.tile_color_mode,
            context_menu: app.context_menu.as_ref(),
            closing_context_menu: app.closing_context_menu.as_ref(),
            context_menu_enter_duration_ms: app.scaled_animation_duration(150),
            context_menu_exit_elapsed_ms: app.context_menu_exit_elapsed_ms,
            context_menu_exit_duration_ms: app.scaled_animation_duration(110),
            gpu_window_motion: false,
            gpu_liquid_rendered: false,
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

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn spring_open_is_bottom_anchored_with_launch_brake_rebound_settle() {
        let m_launch = compute_window_motion(
            AnimationKind::StartOpen,
            0.17,
            bicktop_core::StartAnimation::Spring,
            bicktop_core::BackgroundEffect::Acrylic,
            bicktop_core::RunMode::Start,
            720,
        );
        let m_brake = compute_window_motion(
            AnimationKind::StartOpen,
            0.48,
            bicktop_core::StartAnimation::Spring,
            bicktop_core::BackgroundEffect::Acrylic,
            bicktop_core::RunMode::Start,
            720,
        );
        let m_rebound = compute_window_motion(
            AnimationKind::StartOpen,
            0.75,
            bicktop_core::StartAnimation::Spring,
            bicktop_core::BackgroundEffect::Acrylic,
            bicktop_core::RunMode::Start,
            720,
        );
        let m_end = compute_window_motion(
            AnimationKind::StartOpen,
            1.0,
            bicktop_core::StartAnimation::Spring,
            bicktop_core::BackgroundEffect::Acrylic,
            bicktop_core::RunMode::Start,
            720,
        );
        assert_eq!(m_launch.pivot_y, 1.0);
        assert!(m_launch.scale_y > 1.03 && m_launch.scale_x < 0.99);
        assert!(m_brake.offset_y == 0.0);
        assert!(m_brake.scale_y < 0.98 && m_brake.scale_x > 1.01);
        assert!(m_rebound.scale_y > 1.003);
        assert!((m_end.offset_y).abs() < 1e-4);
        assert!((m_end.scale_x - 1.0).abs() < 1e-4);
        assert!((m_end.scale_y - 1.0).abs() < 1e-4);
        assert!((m_end.opacity - 1.0).abs() < 1e-4);
    }

    #[test]
    fn flow_wave_conserves_volume_grows_crest_then_spreads_backward_flat() {
        let p_early = compute_window_motion(
            AnimationKind::StartOpen,
            0.15,
            bicktop_core::StartAnimation::Flow,
            bicktop_core::BackgroundEffect::Liquid,
            bicktop_core::RunMode::Start,
            720,
        );
        let p_peak = compute_window_motion(
            AnimationKind::StartOpen,
            0.50,
            bicktop_core::StartAnimation::Flow,
            bicktop_core::BackgroundEffect::Liquid,
            bicktop_core::RunMode::Start,
            720,
        );
        let p_backwash = compute_window_motion(
            AnimationKind::StartOpen,
            0.80,
            bicktop_core::StartAnimation::Flow,
            bicktop_core::BackgroundEffect::Liquid,
            bicktop_core::RunMode::Start,
            720,
        );
        let p_end = compute_window_motion(
            AnimationKind::StartOpen,
            1.0,
            bicktop_core::StartAnimation::Flow,
            bicktop_core::BackgroundEffect::Liquid,
            bicktop_core::RunMode::Start,
            720,
        );
        assert!(p_early.flow.active && p_peak.flow.active && p_backwash.flow.active);
        assert!(p_peak.flow.front_u > p_early.flow.front_u);
        assert!(p_peak.flow.crest_amp > p_early.flow.crest_amp);
        assert!(p_backwash.flow.crest_u < p_peak.flow.crest_u);
        assert!(p_backwash.flow.crest_sigma > p_peak.flow.crest_sigma);
        assert_eq!(p_end.flow.crest_amp, 0.0);

        // Verify volume conservation integral over the wetted liquid region.
        for sample in [p_early.flow, p_peak.flow, p_backwash.flow] {
            let hi = sample.front_u.clamp(0.08, 1.0);
            let mut sum = 0.0_f32;
            for i in 0..9 {
                let u = (i as f32 / 8.0) * hi;
                let z = (u - sample.crest_u) / sample.crest_sigma.max(0.06);
                sum += (-0.5 * z * z).exp() - sample.mean_g;
            }
            assert!((sum / 9.0).abs() < 0.02);
        }

        // Non-liquid material gracefully falls back to Slide (no flow wave).
        let fallback = compute_window_motion(
            AnimationKind::StartOpen,
            0.40,
            bicktop_core::StartAnimation::Flow,
            bicktop_core::BackgroundEffect::Acrylic,
            bicktop_core::RunMode::Start,
            720,
        );
        assert!(!fallback.flow.active);
        assert_eq!(fallback.pivot_y, 0.5);
    }
}
