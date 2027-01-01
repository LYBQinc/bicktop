use super::*;
use bicktop_core::ExpandedTileFolderBand;

impl<'a> Painter<'a> {
    /// Renders the Win10-style expanded tile folder drawer beneath its folder
    /// tile with an upward notch, harmonized material surface, header title,
    /// collapse chevron, and interactive child tiles.
    pub(super) fn draw_expanded_tile_folder_drawer(
        &self,
        model: &RenderModel<'_>,
        grid: GridGeometry,
        drawer: &ExpandedTileFolderBand,
    ) -> Result<(), String> {
        let Some(folder) = model.tile_board.tiles.get(drawer.folder_tile_index) else {
            return Ok(());
        };
        let bounds = grid_rect_to_window(grid, drawer.drawer_rect, model.scroll);
        if bounds.bottom <= grid.grid_top || bounds.top >= grid.grid_bottom {
            return Ok(());
        }
        let radius = self.px(6.0);
        // Upward pointer notch connecting the drawer to its parent folder tile.
        let notch_x = grid.grid_left + drawer.notch_center_x * grid.scale;
        let notch_size = self.px(7.0);
        let notch_rect = rect(
            notch_x - notch_size,
            bounds.top - notch_size * 0.5,
            notch_x + notch_size,
            bounds.top + notch_size * 0.5,
        );
        self.fill_rect(notch_rect, fade(self.accent, 0.45));

        self.draw_panel_material_surface(model, bounds, radius)?;

        // SAFETY: Clip children neatly inside the animating drawer height.
        unsafe {
            self.target
                .PushAxisAlignedClip(&bounds, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let header = grid_rect_to_window(grid, drawer.header_rect, model.scroll);
        let collapse = grid_rect_to_window(grid, drawer.collapse_rect, model.scroll);
        let active_drag = model
            .folder_child_drag
            .filter(|drag| drag.folder_id == drawer.folder_tile_id);
        let result = (|| -> Result<(), String> {
            self.text_left(
                &drawer.title,
                TextSpec::ui(13.0, WEIGHT_SEMI_BOLD),
                TEXT_PRIMARY,
                rect(
                    header.left + self.px(10.0),
                    header.top,
                    (collapse.left - self.px(4.0)).max(header.left + self.px(20.0)),
                    header.bottom,
                ),
            )?;
            // Upward collapse chevron (▲)
            let cx = (collapse.left + collapse.right) * 0.5;
            let cy = (collapse.top + collapse.bottom) * 0.5;
            let half = self.px(4.5);
            self.line(
                cx - half,
                cy + half * 0.4,
                cx,
                cy - half * 0.4,
                TEXT_PRIMARY,
                self.px(1.5),
            );
            self.line(
                cx,
                cy - half * 0.4,
                cx + half,
                cy + half * 0.4,
                TEXT_PRIMARY,
                self.px(1.5),
            );

            if folder.folder_children.is_empty() {
                self.text_center(
                    "将磁贴拖入此处以添加",
                    SMALL,
                    TEXT_MUTED,
                    rect(bounds.left, header.bottom, bounds.right, bounds.bottom),
                )?;
            } else {
                for placement in &drawer.child_placements {
                    let Some(child) = folder.folder_children.get(placement.tile_index) else {
                        continue;
                    };
                    let child_bounds = grid_rect_to_window(grid, placement.rect, model.scroll);
                    let is_drag_source = active_drag
                        .is_some_and(|drag| drag.source_child_index == placement.tile_index);
                    let is_drop_slot = active_drag.is_some_and(|drag| {
                        drag.drop_slot_index == Some(placement.tile_index)
                            && drag.source_child_index != placement.tile_index
                    });
                    if is_drop_slot {
                        self.round_rect(
                            child_bounds,
                            self.px(model.settings.tile_corner_radius_dip),
                            fade(self.accent, 0.22),
                            fade(self.accent, 0.90),
                            self.px(1.8).max(1.5),
                        );
                    }
                    let visual =
                        self.canvas_tile_visual(model, child, usize::MAX, child_bounds, false);
                    if is_drag_source {
                        if let Ok(layer) = unsafe { self.target.CreateLayer(None) } {
                            let params = D2D1_LAYER_PARAMETERS {
                                contentBounds: child_bounds,
                                geometricMask: ManuallyDrop::new(None),
                                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: Matrix3x2::identity(),
                                opacity: 0.25,
                                opacityBrush: ManuallyDrop::new(None),
                                layerOptions: D2D1_LAYER_OPTIONS_NONE,
                            };
                            // SAFETY: Paired with PopLayer below before leaving scope.
                            unsafe { self.target.PushLayer(&params, &layer) };
                            let _ = ManuallyDrop::into_inner(params.geometricMask);
                            let _ = ManuallyDrop::into_inner(params.opacityBrush);
                            let drawn =
                                self.draw_canvas_tile(child, placement.tile_index, visual, 1.0);
                            unsafe { self.target.PopLayer() };
                            drawn?;
                        } else {
                            self.draw_canvas_tile(child, placement.tile_index, visual, 0.96)?;
                        }
                    } else {
                        self.draw_canvas_tile(child, placement.tile_index, visual, 1.0)?;
                    }
                }
            }
            Ok(())
        })();
        unsafe {
            self.target.PopAxisAlignedClip();
        }
        result?;

        // Draw floating dragged child outside the drawer clip so it tracks smoothly
        // both inside the folder and when dragged out onto the main tile board.
        if let Some(drag) = active_drag
            && let Some(child) = folder.folder_children.get(drag.source_child_index)
        {
            let floating_grid = GridRect {
                x: drag.pointer_content_dip.0 - drag.grab_offset_dip.0,
                y: drag.pointer_content_dip.1 - drag.grab_offset_dip.1,
                width: drag.size_dip.0,
                height: drag.size_dip.1,
            };
            let floating_bounds = grid_rect_to_window(grid, floating_grid, model.scroll);
            let tile_radius = self.px(model.settings.tile_corner_radius_dip);
            let shadow = rect(
                floating_bounds.left + self.px(2.0),
                floating_bounds.top + self.px(6.0),
                floating_bounds.right + self.px(2.0),
                floating_bounds.bottom + self.px(6.0),
            );
            self.round_rect(
                shadow,
                tile_radius,
                fade(color(0, 0, 0), 0.34),
                fade(color(0, 0, 0), 0.0),
                0.0,
            );
            let visual = self.canvas_tile_visual(model, child, usize::MAX, floating_bounds, false);
            if let Ok(layer) = unsafe { self.target.CreateLayer(None) } {
                let pad = self.px(8.0);
                let layer_bounds = rect(
                    floating_bounds.left - pad,
                    floating_bounds.top - pad,
                    floating_bounds.right + pad,
                    floating_bounds.bottom + pad,
                );
                let params = D2D1_LAYER_PARAMETERS {
                    contentBounds: layer_bounds,
                    geometricMask: ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 0.95,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                // SAFETY: Paired with PopLayer below.
                unsafe { self.target.PushLayer(&params, &layer) };
                let _ = ManuallyDrop::into_inner(params.geometricMask);
                let _ = ManuallyDrop::into_inner(params.opacityBrush);
                let drawn = self.draw_canvas_tile(child, drag.source_child_index, visual, 1.04);
                unsafe { self.target.PopLayer() };
                drawn?;
            } else {
                self.draw_canvas_tile(child, drag.source_child_index, visual, 1.04)?;
            }
            if drag.drop_slot_index.is_none() {
                let outline = rect(
                    floating_bounds.left - self.px(2.0),
                    floating_bounds.top - self.px(2.0),
                    floating_bounds.right + self.px(2.0),
                    floating_bounds.bottom + self.px(2.0),
                );
                self.round_rect(
                    outline,
                    tile_radius,
                    fade(color(0, 0, 0), 0.0),
                    fade(self.accent, 0.92),
                    self.px(1.8).max(1.5),
                );
            }
        }
        Ok(())
    }

    /// Renders a subtle banner at the top of the canvas when Import Mode is active.
    pub(super) fn draw_import_mode_banner(&self, grid: GridGeometry) -> Result<(), String> {
        let banner_h = self.px(28.0);
        let center_x = (grid.viewport_left + grid.viewport_right) * 0.5;
        let width = self
            .px(390.0)
            .min((grid.viewport_right - grid.viewport_left - 24.0).max(160.0));
        let bounds = rect(
            center_x - width * 0.5,
            grid.grid_top + self.px(4.0),
            center_x + width * 0.5,
            grid.grid_top + self.px(4.0) + banner_h,
        );
        self.round_rect(
            bounds,
            banner_h * 0.5,
            fade(self.accent, 0.28),
            fade(self.accent, 0.85),
            self.px(1.0).max(1.0),
        );
        self.text_center(
            "固定模式已开启 · 可拖入多个文件 · 按 Win 键退出",
            SMALL_BOLD,
            TEXT_PRIMARY,
            bounds,
        )
    }
}
