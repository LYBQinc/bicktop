use super::*;

impl<'a> Painter<'a> {
    pub(super) fn canvas_tile_visual<'m>(
        &self,
        model: &'m RenderModel<'_>,
        _tile: &Tile,
        tile_index: usize,
        bounds: D2D_RECT_F,
        allow_hover: bool,
    ) -> CanvasTileVisual<'m> {
        let incoming = allow_hover && model.hover_visual_tile == Some(tile_index);
        let outgoing = allow_hover && model.hover_outgoing_tile == Some(tile_index);
        let incoming_progress = if incoming {
            model.hover_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let outgoing_progress = if outgoing {
            model.hover_outgoing_opacity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let hover_progress = incoming_progress.max(outgoing_progress);
        CanvasTileVisual {
            bounds,
            draw_surface: true,
            draw_content: true,
            draw_icon: true,
            selected: model.selection.is_selected(tile_index),
            focused: model.selection.focused() == Some(tile_index),
            hovered: hover_progress > 0.0,
            hover_progress,
            icons: model.icons,
            corner_radius_dip: model.tile_corner_radius_dip,
            tile_color_mode: model.tile_color_mode,
            tile_opacity: model.settings.tile_opacity,
            global_icon_scale: model.settings.icon_scale,
            show_tile_labels: model.settings.show_tile_labels,
            hover_reveal_intensity: model.settings.hover_reveal_intensity,
            pointer_x: model.pointer_x,
            pointer_y: model.pointer_y,
            tile_glass: {
                let gpu_backed = model.system_material
                    && model.settings.background_effect == bicktop_core::BackgroundEffect::Liquid
                    && model.settings.tile_liquid_glass;
                let tension_dragging = gpu_backed
                    && model.settings.tile_glass_tension
                    && model.active_tile_drag.is_some();
                super::liquid_tile::TileGlassParams {
                    enabled: model.settings.tile_liquid_glass,
                    refraction: model.settings.tile_glass_refraction,
                    dispersion: model.settings.tile_glass_dispersion,
                    bevel_dip: model.settings.tile_glass_bevel_dip,
                    glare_intensity: model.settings.tile_glass_glare_intensity,
                    tint_opacity: model.settings.tile_glass_tint_opacity,
                    tint_rgb: model.settings.glass_tint_color.channels(),
                    gpu_backed,
                    tension_dragging,
                }
            },
        }
    }

    pub(super) fn draw_drag_insertion_indicator(&self, bounds: D2D_RECT_F) {
        let inset = self.px(3.0).max(1.0);
        let indicator = rect(
            bounds.left + inset,
            bounds.top + inset,
            bounds.right - inset,
            bounds.bottom - inset,
        );
        self.round_rect(
            indicator,
            self.px(4.0),
            fade(self.accent, 0.12),
            fade(self.accent, 0.90),
            self.px(2.0).max(1.0),
        );
    }

    pub(super) fn draw_accent_drop_bar(&self, bounds: D2D_RECT_F) {
        let height = self.px(4.0).max(1.0);
        let center_y = (bounds.top + bounds.bottom) * 0.5;
        self.fill_rect(
            rect(
                bounds.left,
                center_y - height * 0.5,
                bounds.right,
                center_y + height * 0.5,
            ),
            fade(self.accent, 0.96),
        );
    }

    pub(super) fn draw_tile_lift_shadow(&self, bounds: D2D_RECT_F, radius: f32, strength: f32) {
        let strength = strength.clamp(0.0, 1.0);
        if strength <= 0.001 {
            return;
        }
        for (expand, offset_y, opacity) in [(4.0, 7.0, 0.16), (2.0, 3.0, 0.24)] {
            let expand_px = self.px(expand);
            let shadow = rect(
                bounds.left - expand_px,
                bounds.top - expand_px + self.px(offset_y),
                bounds.right + expand_px,
                bounds.bottom + expand_px + self.px(offset_y),
            );
            self.round_rect(
                shadow,
                radius + expand_px,
                fade(color(0, 0, 0), opacity * strength * self.opacity.get()),
                color(0, 0, 0),
                0.0,
            );
        }
    }

    pub(super) fn draw_tile_hover_lighting(
        &self,
        visual: CanvasTileVisual<'_>,
        corner_radius: f32,
        outline_width: f32,
        transform_scale: f32,
    ) -> Result<(), String> {
        let intensity = visual.hover_reveal_intensity.clamp(0.0, 1.0);
        if intensity <= 0.001 || visual.pointer_x < -1000 || visual.pointer_y < -1000 {
            return Ok(());
        }
        let transform_scale = transform_scale.max(0.01);
        let center = Vector2::new(
            (visual.bounds.left + visual.bounds.right) * 0.5,
            (visual.bounds.top + visual.bounds.bottom) * 0.5,
        );
        let pointer = Vector2::new(visual.pointer_x as f32, visual.pointer_y as f32);
        let local_center = Vector2::new(
            center.x + (pointer.x - center.x) / transform_scale,
            center.y + (pointer.y - center.y) / transform_scale,
        );
        let nearest_x = pointer.x.clamp(visual.bounds.left, visual.bounds.right);
        let nearest_y = pointer.y.clamp(visual.bounds.top, visual.bounds.bottom);
        let dx = pointer.x - nearest_x;
        let dy = pointer.y - nearest_y;
        let dist_sq = dx * dx + dy * dy;
        let border_radius_dip = if visual.hovered { 88.0 } else { 76.0 };
        let reveal_border_radius = (self.px(border_radius_dip) / transform_scale).max(1.0);

        let inset = (outline_width * 0.5).max(self.px(0.75));
        let highlight = rect(
            visual.bounds.left + inset,
            visual.bounds.top + inset,
            visual.bounds.right - inset,
            visual.bounds.bottom - inset,
        );
        let highlight_rounded = D2D1_ROUNDED_RECT {
            rect: highlight,
            radiusX: (corner_radius - inset).max(0.0),
            radiusY: (corner_radius - inset).max(0.0),
        };
        let layer_alpha = self.opacity.get().clamp(0.0, 1.0);

        // 1. Hovered tile interior spotlight + subtle full-perimeter frame.
        if visual.hovered && visual.hover_progress > 0.001 {
            let progress = visual.hover_progress.clamp(0.0, 1.0) * intensity;
            let spotlight_radius = (self.px(105.0) / transform_scale).max(1.0);
            unsafe {
                self.hover_spotlight.SetCenter(local_center);
                self.hover_spotlight
                    .SetGradientOriginOffset(Vector2::new(0.0, 0.0));
                self.hover_spotlight.SetRadiusX(spotlight_radius);
                self.hover_spotlight.SetRadiusY(spotlight_radius);
                self.hover_spotlight
                    .SetOpacity((progress * 0.20 * layer_alpha).clamp(0.0, 1.0));
            }
            let rounded = D2D1_ROUNDED_RECT {
                rect: visual.bounds,
                radiusX: corner_radius.max(0.0),
                radiusY: corner_radius.max(0.0),
            };
            let mask = unsafe { self.factory.CreateRoundedRectangleGeometry(&rounded) }
                .map_err(|error| format!("创建磁贴悬停裁剪几何失败：{error}"))?;
            let mask: ID2D1Geometry = mask
                .cast()
                .map_err(|error| format!("转换磁贴悬停裁剪几何失败：{error}"))?;
            let mut parameters = D2D1_LAYER_PARAMETERS {
                contentBounds: visual.bounds,
                geometricMask: ManuallyDrop::new(Some(mask)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            unsafe {
                self.target.PushLayer(&parameters, self.hover_layer);
                ManuallyDrop::drop(&mut parameters.geometricMask);
                self.target
                    .FillRectangle(&visual.bounds, self.hover_spotlight);
            }
            self.round_rect(
                highlight,
                (corner_radius - inset).max(0.0),
                fade(TEXT_PRIMARY, 0.0),
                fade(TEXT_PRIMARY, 0.38 * progress),
                self.px(1.5).max(1.25),
            );
            unsafe {
                self.target.PopLayer();
            }
        }

        // 2. True Win10 Fluent Reveal radial border (hovered AND nearby tiles).
        if dist_sq < reveal_border_radius * reveal_border_radius {
            let border_opacity = if visual.hovered {
                0.85 * visual.hover_progress.clamp(0.0, 1.0) * intensity * layer_alpha
            } else {
                0.65 * intensity * layer_alpha
            };
            let border_w = if visual.hovered {
                self.px(1.5).max(1.25)
            } else {
                self.px(1.15).max(1.0)
            };
            unsafe {
                self.hover_spotlight.SetCenter(local_center);
                self.hover_spotlight
                    .SetGradientOriginOffset(Vector2::new(0.0, 0.0));
                self.hover_spotlight.SetRadiusX(reveal_border_radius);
                self.hover_spotlight.SetRadiusY(reveal_border_radius);
                self.hover_spotlight
                    .SetOpacity(border_opacity.clamp(0.0, 1.0));
                self.target.DrawRoundedRectangle(
                    &highlight_rounded,
                    self.hover_spotlight,
                    border_w,
                    None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
                );
            }
        }
        Ok(())
    }

    /// Reusable Win10 Acrylic/Fluent Reveal effect (radial spotlight + radial
    /// border illumination) shared by left-rail buttons, Start app list rows,
    /// and list-view items so the entire surface shares one unified interaction language.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_fluent_reveal_rect(
        &self,
        bounds: D2D_RECT_F,
        corner_radius: f32,
        hovered: bool,
        hover_progress: f32,
        pressed: bool,
        base_hover_alpha: f32,
        intensity: f32,
        pointer_x: i32,
        pointer_y: i32,
    ) -> Result<(), String> {
        let intensity = intensity.clamp(0.0, 1.0);
        if intensity <= 0.001 || pointer_x < -1000 || pointer_y < -1000 {
            return Ok(());
        }
        let pointer = Vector2::new(pointer_x as f32, pointer_y as f32);
        let nearest_x = pointer.x.clamp(bounds.left, bounds.right);
        let nearest_y = pointer.y.clamp(bounds.top, bounds.bottom);
        let dx = pointer.x - nearest_x;
        let dy = pointer.y - nearest_y;
        let dist_sq = dx * dx + dy * dy;
        let is_active = hovered || pressed;
        let reveal_border_radius = self.px(if is_active { 74.0 } else { 52.0 }).max(1.0);
        let progress = if pressed {
            hover_progress.clamp(0.0, 1.0).max(1.0)
        } else {
            hover_progress.clamp(0.0, 1.0)
        };
        let layer_alpha = self.opacity.get().clamp(0.0, 1.0);
        let inset = self.px(0.6).max(0.5);
        let highlight = rect(
            bounds.left + inset,
            bounds.top + inset,
            bounds.right - inset,
            bounds.bottom - inset,
        );
        let highlight_rounded = D2D1_ROUNDED_RECT {
            rect: highlight,
            radiusX: (corner_radius - inset).max(0.0),
            radiusY: (corner_radius - inset).max(0.0),
        };

        // 1. Interior radial spotlight (purely radial border below — no full static frame).
        if is_active && progress > 0.001 {
            let eff = progress * intensity;
            let press_fill = if pressed { 0.10 } else { 0.0 };
            let wash_alpha = (base_hover_alpha * progress + press_fill) * intensity * layer_alpha;
            if wash_alpha > 0.001 {
                self.round_rect(
                    bounds,
                    corner_radius.max(0.0),
                    fade(TEXT_PRIMARY, wash_alpha.clamp(0.0, 1.0)),
                    fade(TEXT_PRIMARY, 0.0),
                    0.0,
                );
            }
            let press_boost = if pressed { 0.14 } else { 0.0 };
            let spotlight_rx = self.px(140.0).max(1.0);
            let spotlight_ry = self.px(80.0).max(1.0);
            unsafe {
                self.hover_spotlight.SetCenter(pointer);
                self.hover_spotlight
                    .SetGradientOriginOffset(Vector2::new(0.0, 0.0));
                self.hover_spotlight.SetRadiusX(spotlight_rx);
                self.hover_spotlight.SetRadiusY(spotlight_ry);
                self.hover_spotlight
                    .SetOpacity(((0.24 + press_boost) * eff * layer_alpha).clamp(0.0, 1.0));
            }
            let rounded = D2D1_ROUNDED_RECT {
                rect: bounds,
                radiusX: corner_radius.max(0.0),
                radiusY: corner_radius.max(0.0),
            };
            if let Ok(mask) = unsafe { self.factory.CreateRoundedRectangleGeometry(&rounded) }
                && let Ok(mask_geom) = mask.cast::<ID2D1Geometry>()
            {
                let mut parameters = D2D1_LAYER_PARAMETERS {
                    contentBounds: bounds,
                    geometricMask: ManuallyDrop::new(Some(mask_geom)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                unsafe {
                    self.target.PushLayer(&parameters, self.hover_layer);
                    ManuallyDrop::drop(&mut parameters.geometricMask);
                    self.target.FillRectangle(&bounds, self.hover_spotlight);
                    self.target.PopLayer();
                }
            }
        }

        // 2. Purely radial border illumination (far side fades seamlessly to zero).
        if dist_sq < reveal_border_radius * reveal_border_radius {
            let border_opacity = if is_active {
                0.82 * progress * intensity * layer_alpha
            } else {
                0.42 * intensity * layer_alpha
            };
            let border_w = if is_active {
                self.px(1.2).max(1.0)
            } else {
                self.px(1.0).max(1.0)
            };
            unsafe {
                self.hover_spotlight.SetCenter(pointer);
                self.hover_spotlight
                    .SetGradientOriginOffset(Vector2::new(0.0, 0.0));
                self.hover_spotlight.SetRadiusX(reveal_border_radius);
                self.hover_spotlight.SetRadiusY(reveal_border_radius);
                self.hover_spotlight
                    .SetOpacity(border_opacity.clamp(0.0, 1.0));
                self.target.DrawRoundedRectangle(
                    &highlight_rounded,
                    self.hover_spotlight,
                    border_w,
                    None::<&windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle>,
                );
            }
        }
        Ok(())
    }

    pub(super) fn draw_lifted_canvas_tile(
        &self,
        tile: &Tile,
        index: usize,
        visual: CanvasTileVisual<'_>,
        scale_factor: f32,
        shadow_strength: f32,
    ) -> Result<(), String> {
        let scaled = (scale_factor - 1.0).abs() > 0.0001;
        let mut previous = Matrix3x2::identity();
        if scaled {
            // SAFETY: The render target is live and the out pointer is valid.
            unsafe {
                self.target.GetTransform(&mut previous);
            }
            let center = Vector2::new(
                (visual.bounds.left + visual.bounds.right) * 0.5,
                (visual.bounds.top + visual.bounds.bottom) * 0.5,
            );
            let scale_transform = Matrix3x2::scale_around(scale_factor, scale_factor, center);
            let combined = scale_transform * previous;
            // SAFETY: Direct2D transform state belongs to this single-threaded
            // target and is restored before this function returns.
            unsafe {
                self.target.SetTransform(&combined);
            }
        }
        self.draw_tile_lift_shadow(
            visual.bounds,
            self.px(visual.corner_radius_dip),
            shadow_strength,
        );
        let result = self.draw_canvas_tile(tile, index, visual, scale_factor);
        if scaled {
            // SAFETY: Restores the transform captured above even if drawing failed.
            unsafe {
                self.target.SetTransform(&previous);
            }
        }
        result
    }
}
