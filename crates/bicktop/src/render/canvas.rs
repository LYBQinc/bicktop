use super::*;

impl<'a> Painter<'a> {
    pub(super) fn draw_tile_canvas(
        &self,
        model: &RenderModel<'_>,
        _left_right: f32,
    ) -> Result<(), String> {
        let grid = model.geometry.grid;
        let tiles = &model.tile_board.tiles;
        let current_board: &TileBoard = model.tile_board.as_ref();
        let mut base_layout = grid.grouped_layout(current_board);
        if let Some(folder_id) = model.expanded_tile_folder {
            bicktop_core::apply_expanded_tile_folder(
                &mut base_layout,
                current_board,
                folder_id,
                model.tile_folder_expand_progress,
                grid.tile_gap_dip,
            );
        }
        let active_drag = model.active_tile_drag.as_ref().filter(|drag| {
            current_board
                .tiles
                .get(drag.source_index)
                .is_some_and(|tile| tile.id == drag.source_tile_id)
        });
        let active_group_drag = model
            .active_group_drag
            .as_ref()
            .filter(|_| active_drag.is_none())
            .filter(|drag| {
                current_board
                    .groups
                    .iter()
                    .any(|group| group.id == drag.source_group_id)
            });
        let mut drag_from_board: Option<TileBoard> = None;
        let mut drag_to_board: Option<TileBoard> = None;
        if let Some(drag) = active_drag {
            let avoid = model.settings.tile_drag_avoidance && !drag.ctrl_merge;
            drag_from_board = Some(board_for_drag_target(
                current_board,
                drag.source_index,
                &drag.source_tile_id,
                drag.previous_target.as_ref(),
                grid.columns,
                grid.tile_gap_dip,
                avoid,
            ));
            drag_to_board = Some(board_for_drag_target(
                current_board,
                drag.source_index,
                &drag.source_tile_id,
                drag.target.as_ref(),
                grid.columns,
                grid.tile_gap_dip,
                avoid,
            ));
        }
        if let Some(drag) = active_group_drag {
            let mut target_board = current_board.clone();
            if let Some(target) = drag.target.as_ref() {
                let _ = apply_group_drag_target(&mut target_board, &drag.source_group_id, target);
            }
            drag_to_board = Some(target_board);
        }
        let from_board = drag_from_board.as_ref().unwrap_or(current_board);
        let display_board = drag_to_board.as_ref().unwrap_or(current_board);
        let from_layout_owned = active_drag.map(|_| {
            bicktop_core::pack_grouped_preserving_bands(from_board, &base_layout, grid.tile_gap_dip)
        });
        let target_layout_owned = if active_drag.is_some() {
            Some(bicktop_core::pack_grouped_preserving_bands(
                display_board,
                &base_layout,
                grid.tile_gap_dip,
            ))
        } else if active_group_drag.is_some() {
            Some(grid.grouped_layout(display_board))
        } else {
            None
        };
        let from_layout = from_layout_owned.as_ref().unwrap_or(&base_layout);
        let layout = target_layout_owned.as_ref().unwrap_or(&base_layout);
        let reorder_progress = active_drag.map_or(1.0, |drag| {
            Easing::Standard.apply_clamped(drag.reorder_progress())
        });
        let from_rects = grouped_rects_by_tile_id(from_board, from_layout);
        let from_headers: HashMap<&str, GridRect> = from_layout
            .groups
            .iter()
            .map(|group| (group.group_id.as_str(), group.header_rect))
            .collect();
        let original_indices: HashMap<&str, usize> = current_board
            .tiles
            .iter()
            .enumerate()
            .map(|(index, tile)| (tile.id.as_str(), index))
            .collect();

        let clip = rect(
            grid.viewport_left,
            grid.grid_top,
            grid.viewport_right,
            grid.grid_bottom,
        );
        // SAFETY: The target is live and every PushAxisAlignedClip is paired
        // with PopAxisAlignedClip before returning, including error paths.
        unsafe {
            self.target
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let mut draw_result = Ok(());
        if let Some(drag) = active_drag
            && let Some(target) = drag.target.as_ref()
            && let Some((_, dest_row)) = target.grid_slot
            && let Some(group) = layout
                .groups
                .iter()
                .find(|group| group.group_id == target.group_id)
            && !group.collapsed
        {
            let stride = bicktop_core::tile_style::GRID_UNIT_DIP + grid.tile_gap_dip;
            let content_rows = ((group.content_bottom - group.content_top) / stride).ceil() as u16;
            let has_group_below = layout.groups.iter().any(|other| {
                other.group_id != group.group_id
                    && (other.header_rect.x - group.header_rect.x).abs() <= 1.0
                    && other.header_rect.y > group.header_rect.y
            });
            let guide_rows = if has_group_below {
                content_rows.max(1)
            } else {
                content_rows
                    .max(dest_row + 1)
                    .min(content_rows.saturating_add(2))
                    .min(64)
            };
            let guide_stroke = fade(TEXT_PRIMARY, 0.06);
            let clear = fade(TEXT_PRIMARY, 0.0);
            let radius = self.px(4.0);
            for r in 0..guide_rows {
                let gy = group.content_top + f32::from(r) * stride;
                let test_top = grid.grid_top + (gy - model.scroll) * grid.scale;
                let test_bottom = test_top + bicktop_core::tile_style::GRID_UNIT_DIP * grid.scale;
                if test_bottom < grid.grid_top || test_top > grid.grid_bottom {
                    continue;
                }
                for c in 0..layout.columns {
                    let cell = GridRect {
                        x: group.header_rect.x + f32::from(c) * stride,
                        y: gy,
                        width: bicktop_core::tile_style::GRID_UNIT_DIP,
                        height: bicktop_core::tile_style::GRID_UNIT_DIP,
                    };
                    self.round_rect(
                        grid_rect_to_window(grid, cell, model.scroll),
                        radius,
                        clear,
                        guide_stroke,
                        self.px(1.0).max(1.0),
                    );
                }
            }
        }
        for (group_index, group) in layout.groups.iter().enumerate() {
            let start_rect = from_headers
                .get(group.group_id.as_str())
                .copied()
                .unwrap_or(group.header_rect);
            let header_rect =
                interpolate_grid_rect(start_rect, group.header_rect, reorder_progress);
            let header = grid_rect_to_window(grid, header_rect, model.scroll);
            if header.bottom <= grid.grid_top || header.top >= grid.grid_bottom {
                continue;
            }
            let group_is_dragging =
                active_group_drag.is_some_and(|drag| drag.source_group_id == group.group_id);
            let header_opacity = if group_is_dragging { 0.46 } else { 1.0 };
            draw_result = self.with_opacity(header_opacity, || {
                self.draw_group_header(
                    group,
                    group_index,
                    header,
                    model.hovered_group_header == Some(group_index),
                    group_is_dragging || model.hovered_group_header == Some(group_index),
                )
            });
            if draw_result.is_ok() && model.rename_group == Some(group.group_id.as_str()) {
                draw_result = self.draw_rename_overlay(header, model.rename_text.unwrap_or(""));
            }
            if draw_result.is_err() {
                break;
            }
        }

        let settling_tile_id = model
            .tile_drag_settle
            .as_ref()
            .filter(|_| active_drag.is_none())
            .map(|settle| settle.tile_id.as_str());
        let tension_drag_ctx = active_drag
            .filter(|_| model.settings.tile_liquid_glass && model.settings.tile_glass_tension)
            .map(|drag| {
                let origin = drag.floating_viewport_origin_dip();
                let drag_bounds = rect(
                    grid.grid_left + origin.0 * grid.scale,
                    grid.grid_top + origin.1 * grid.scale,
                    grid.grid_left + (origin.0 + drag.size_dip.0) * grid.scale,
                    grid.grid_top + (origin.1 + drag.size_dip.1) * grid.scale,
                );
                let smooth_k_px = 30.0 * self.scale;
                let merge_active = drag.target.as_ref().is_some_and(|t| t.merge_into_folder);
                (drag_bounds, smooth_k_px, drag.ctrl_merge, merge_active)
            });
        let mut nearest_stationary_for_drag: Option<(f32, D2D_RECT_F)> = None;
        for placement in &layout.placements {
            if draw_result.is_err() {
                break;
            }
            let Some(display_tile) = display_board.tiles.get(placement.tile_index) else {
                continue;
            };
            let Some(&tile_index) = original_indices.get(display_tile.id.as_str()) else {
                continue;
            };
            let Some(tile) = tiles.get(tile_index) else {
                continue;
            };
            if active_drag.is_some_and(|drag| drag.source_tile_id == tile.id)
                || settling_tile_id == Some(tile.id.as_str())
            {
                continue;
            }
            let start_rect = from_rects
                .get(display_tile.id.as_str())
                .copied()
                .unwrap_or(placement.rect);
            let drag_rect = interpolate_grid_rect(start_rect, placement.rect, reorder_progress);
            let size_transition_visual = if active_drag.is_none() && active_group_drag.is_none() {
                model
                    .size_transition
                    .as_deref()
                    .map(|transition| transition.visual_for(&tile.id, placement.rect))
            } else {
                None
            };
            let placement_rect =
                size_transition_visual.map_or(drag_rect, |transition| transition.rect);
            let affected_transition = model
                .size_transition
                .as_deref()
                .filter(|transition| transition.affected_ids().contains(&tile.id))
                .zip(size_transition_visual);
            let reveal = model.reveal_for(&tile.id, tile_index);
            if reveal.opacity <= 0.001 {
                continue;
            }
            let mut bounds = grid_rect_to_window(grid, placement_rect, model.scroll);
            let reveal_offset = reveal.offset_dip * self.scale;
            bounds.top += reveal_offset;
            bounds.bottom += reveal_offset;
            if bounds.bottom <= grid.grid_top || bounds.top >= grid.grid_bottom {
                continue;
            }
            let visual = self.canvas_tile_visual(model, tile, tile_index, bounds, true);
            let is_merge_target = active_drag.is_some_and(|d| {
                d.target
                    .as_ref()
                    .is_some_and(|t| t.merge_into_folder && t.target_index == Some(tile_index))
            });
            let (press_scale, press_shadow) = model.press_scale_for_tile(&tile.id);
            let group_drag_opacity = if active_group_drag
                .is_some_and(|drag| drag.source_group_id == display_tile.group)
            {
                0.46
            } else {
                1.0
            };
            let tension_warp = tension_drag_ctx.and_then(
                |(drag_bounds, smooth_k_px, ctrl_merge, merge_active)| {
                    let gap = rect_edge_gap(bounds, drag_bounds);
                    if nearest_stationary_for_drag.is_none_or(|(best, _)| gap < best) {
                        nearest_stationary_for_drag = Some((gap, bounds));
                    }
                    compute_tension_warp(
                        bounds,
                        drag_bounds,
                        smooth_k_px,
                        ctrl_merge,
                        merge_active,
                        false,
                    )
                },
            );
            draw_result = self.with_opacity(reveal.opacity * group_drag_opacity, || {
                self.with_tension_warp(bounds, tension_warp, || {
                    if let Some((transition, size_visual)) = affected_transition {
                        let from_tile = transition.from_tile(&tile.id).unwrap_or(tile);
                        self.draw_canvas_tile_size_transition(
                            tile,
                            from_tile,
                            tile_index,
                            visual,
                            size_visual,
                        )
                    } else if is_merge_target && !model.settings.tile_liquid_glass {
                        let res =
                            self.draw_lifted_canvas_tile(tile, tile_index, visual, 1.08, 0.65);
                        if res.is_ok() {
                            let cx = (bounds.left + bounds.right) * 0.5;
                            let cy = (bounds.top + bounds.bottom) * 0.5;
                            let hw = (bounds.right - bounds.left) * 0.54;
                            let hh = (bounds.bottom - bounds.top) * 0.54;
                            self.round_rect(
                                rect(cx - hw, cy - hh, cx + hw, cy + hh),
                                self.px(model.tile_corner_radius_dip).max(self.px(4.0)),
                                fade(self.accent, 0.14),
                                fade(self.accent, 0.96),
                                self.px(2.5).max(2.0),
                            );
                        }
                        res
                    } else if (press_scale - 1.0).abs() > 0.0001 {
                        self.draw_lifted_canvas_tile(
                            tile,
                            tile_index,
                            visual,
                            press_scale,
                            press_shadow,
                        )
                    } else {
                        self.draw_canvas_tile(tile, tile_index, visual, 1.0)
                    }
                })
            });
            if draw_result.is_ok() && model.rename_tile == Some(tile_index) {
                draw_result = self.with_opacity(reveal.opacity, || {
                    self.draw_rename_overlay(bounds, model.rename_text.unwrap_or(""))
                });
            }
        }

        if draw_result.is_ok()
            && let Some(drag) = active_drag
            && let Some(target) = drag.target.as_ref()
        {
            if target.is_new_group() {
                if let Some(source_position) = display_board
                    .tiles
                    .iter()
                    .position(|tile| tile.id == drag.source_tile_id)
                    && let Some(group) = layout
                        .groups
                        .iter()
                        .find(|group| group.tile_indices.contains(&source_position))
                {
                    let bar = grid_rect_to_window(grid, group.header_rect, model.scroll);
                    self.draw_accent_drop_bar(bar);
                }
            } else {
                let indicator_grid = if target.merge_into_folder {
                    target.target_index.and_then(|target_idx| {
                        let target_id = current_board.tiles.get(target_idx)?.id.as_str();
                        layout.placements.iter().find_map(|placement| {
                            let tile = display_board.tiles.get(placement.tile_index)?;
                            (tile.id == target_id).then_some(placement.rect)
                        })
                    })
                } else {
                    layout
                        .placements
                        .iter()
                        .find_map(|placement| {
                            let tile = display_board.tiles.get(placement.tile_index)?;
                            (tile.id == drag.source_tile_id).then_some(placement.rect)
                        })
                        .or_else(|| {
                            layout
                                .groups
                                .iter()
                                .find(|group| group.group_id == target.group_id)
                                .map(|group| group.header_rect)
                        })
                };
                if let Some(indicator_grid) = indicator_grid {
                    let indicator = grid_rect_to_window(grid, indicator_grid, model.scroll);
                    if target.merge_into_folder {
                        let pill_w = self.px(88.0);
                        let pill_h = self.px(22.0);
                        let cx = (indicator.left + indicator.right) * 0.5;
                        let bottom = indicator.bottom - self.px(6.0);
                        let pill = rect(
                            cx - pill_w * 0.5,
                            bottom - pill_h,
                            cx + pill_w * 0.5,
                            bottom,
                        );
                        self.round_rect(
                            pill,
                            pill_h * 0.5,
                            fade(color(10, 16, 24), 0.84),
                            fade(self.accent, 0.92),
                            self.px(1.5).max(1.0),
                        );
                        let _ = self.text_center("合并为文件夹", SMALL_BOLD, TEXT_PRIMARY, pill);
                    } else {
                        self.draw_drag_insertion_indicator(indicator);
                    }
                }
            }
        }

        if draw_result.is_ok()
            && active_drag.is_none()
            && active_group_drag.is_none()
            && let Some(resize) = model.active_tile_resize
        {
            let stride = bicktop_core::tile_style::GRID_UNIT_DIP + grid.tile_gap_dip;
            let (cols, rows) = resize.preview_size.footprint();
            let ghost_grid = GridRect {
                x: resize.origin_dip.0,
                y: resize.origin_dip.1,
                width: resize.preview_size.width_dip_with_gap(grid.tile_gap_dip),
                height: resize.preview_size.height_dip_with_gap(grid.tile_gap_dip),
            };
            let guide_stroke = fade(TEXT_PRIMARY, 0.06);
            let clear = fade(TEXT_PRIMARY, 0.0);
            let guide_radius = self.px(4.0);
            for r in 0..rows {
                for c in 0..cols {
                    let cell = GridRect {
                        x: resize.origin_dip.0 + f32::from(c) * stride,
                        y: resize.origin_dip.1 + f32::from(r) * stride,
                        width: bicktop_core::tile_style::GRID_UNIT_DIP,
                        height: bicktop_core::tile_style::GRID_UNIT_DIP,
                    };
                    self.round_rect(
                        grid_rect_to_window(grid, cell, model.scroll),
                        guide_radius,
                        clear,
                        guide_stroke,
                        self.px(1.0).max(1.0),
                    );
                }
            }
            let ghost = grid_rect_to_window(grid, ghost_grid, model.scroll);
            let corner = self.px(model.tile_corner_radius_dip);
            self.round_rect(
                ghost,
                corner,
                fade(self.accent, 0.22),
                fade(self.accent, 0.92),
                self.px(2.0).max(1.5),
            );
            let inset = self.px(2.0).max(1.0);
            let inner = rect(
                ghost.left + inset,
                ghost.top + inset,
                ghost.right - inset,
                ghost.bottom - inset,
            );
            self.round_rect(
                inner,
                (corner - inset).max(0.0),
                clear,
                fade(TEXT_PRIMARY, 0.45),
                self.px(1.0).max(1.0),
            );
            let label = format!("{cols} × {rows}");
            let pill_w = self.px(52.0);
            let pill_h = self.px(22.0);
            let cx = (ghost.left + ghost.right) * 0.5;
            let cy = (ghost.top + ghost.bottom) * 0.5;
            let pill = rect(
                cx - pill_w * 0.5,
                cy - pill_h * 0.5,
                cx + pill_w * 0.5,
                cy + pill_h * 0.5,
            );
            self.round_rect(
                pill,
                pill_h * 0.5,
                fade(color(10, 16, 24), 0.78),
                fade(self.accent, 0.55),
                self.px(1.0).max(1.0),
            );
            draw_result = self.text_center(&label, SMALL_BOLD, TEXT_PRIMARY, pill);
        }

        if draw_result.is_ok()
            && active_drag.is_none()
            && active_group_drag.is_none()
            && let Some(drawer) = layout.expanded_folder.as_ref()
        {
            draw_result = self.draw_expanded_tile_folder_drawer(model, grid, drawer);
        }

        if draw_result.is_ok()
            && let Some(drag) = model.start_tree_drag
        {
            if let Some(drop_dip) = drag.drop_preview_rect_dip {
                let drop_bounds = grid_rect_to_window(grid, drop_dip, model.scroll);
                self.round_rect(
                    drop_bounds,
                    self.px(model.settings.tile_corner_radius_dip),
                    fade(self.accent, 0.22),
                    fade(self.accent, 0.92),
                    self.px(1.8).max(1.5),
                );
            }
            let pill_w = self.px(164.0);
            let pill_h = self.px(42.0);
            let px = drag.pointer_x as f32;
            let py = drag.pointer_y as f32;
            let pill = rect(
                px - self.px(20.0),
                py - pill_h * 0.5,
                px - self.px(20.0) + pill_w,
                py + pill_h * 0.5,
            );
            self.round_rect(
                rect(
                    pill.left + self.px(2.0),
                    pill.top + self.px(5.0),
                    pill.right + self.px(2.0),
                    pill.bottom + self.px(5.0),
                ),
                self.px(6.0),
                fade(color(0, 0, 0), 0.34),
                fade(color(0, 0, 0), 0.0),
                0.0,
            );
            self.round_rect(
                pill,
                self.px(6.0),
                fade(color(24, 28, 36), 0.90),
                if drag.over_canvas {
                    fade(self.accent, 0.94)
                } else {
                    fade(color(255, 255, 255), 0.28)
                },
                self.px(1.4).max(1.2),
            );
            let side = self.px(24.0);
            let icon_bounds = rect(
                pill.left + self.px(9.0),
                (pill.top + pill.bottom - side) * 0.5,
                pill.left + self.px(9.0) + side,
                (pill.top + pill.bottom + side) * 0.5,
            );
            let _ = self.draw_icon_or_fallback(
                model.icons,
                IconDraw {
                    target: &drag.target,
                    kind: drag.kind,
                    title: &drag.title,
                    bounds: icon_bounds,
                    accent: self.accent,
                    display_dip: 24.0,
                },
            );
            let text_right = if drag.over_canvas {
                pill.right - self.px(26.0)
            } else {
                pill.right - self.px(8.0)
            };
            let _ = self.text_left(
                &drag.title,
                BODY_BOLD,
                TEXT_PRIMARY,
                rect(
                    icon_bounds.right + self.px(8.0),
                    pill.top,
                    text_right,
                    pill.bottom,
                ),
            );
            if drag.over_canvas {
                let badge = rect(
                    pill.right - self.px(22.0),
                    (pill.top + pill.bottom - self.px(16.0)) * 0.5,
                    pill.right - self.px(6.0),
                    (pill.top + pill.bottom + self.px(16.0)) * 0.5,
                );
                self.round_rect(
                    badge,
                    self.px(8.0),
                    fade(self.accent, 0.92),
                    fade(self.accent, 0.0),
                    0.0,
                );
                let _ = self.text_center("+", SMALL_BOLD, TEXT_PRIMARY, badge);
            }
        }

        if draw_result.is_ok() && model.import_mode {
            draw_result = self.draw_import_mode_banner(grid);
        }

        if draw_result.is_ok()
            && let Some(drag) = active_group_drag
            && let Some(group) = layout
                .groups
                .iter()
                .find(|group| group.group_id == drag.source_group_id)
        {
            let band_bottom = if group.collapsed {
                group.header_rect.y + group.header_rect.height
            } else {
                group
                    .content_bottom
                    .max(group.header_rect.y + group.header_rect.height)
            };
            let landing_grid = GridRect {
                x: group.header_rect.x,
                y: group.header_rect.y,
                width: group.header_rect.width,
                height: (band_bottom - group.header_rect.y).max(group.header_rect.height),
            };
            let landing_px = grid_rect_to_window(grid, landing_grid, model.scroll);
            self.round_rect(
                landing_px,
                self.px(6.0),
                fade(self.accent, 0.12),
                fade(self.accent, 0.90),
                self.px(2.0).max(1.5),
            );
            let bar_grid = GridRect {
                x: group.header_rect.x,
                y: group.header_rect.y,
                width: group.header_rect.width,
                height: 0.0,
            };
            self.draw_accent_drop_bar(grid_rect_to_window(grid, bar_grid, model.scroll));
        }

        if draw_result.is_ok()
            && let Some(drag) = active_group_drag
        {
            let pointer_x = grid.grid_left + drag.pointer_viewport_dip.0 * grid.scale;
            let pointer_y = grid.grid_top + drag.pointer_viewport_dip.1 * grid.scale;
            let half_width = self.px(88.0);
            let half_height = self.px(16.0);
            let overlay = rect(
                pointer_x - half_width,
                pointer_y - half_height,
                pointer_x + half_width,
                pointer_y + half_height,
            );
            let title = current_board
                .groups
                .iter()
                .find(|group| group.id == drag.source_group_id)
                .map(|group| group.title.as_str())
                .filter(|title| !title.is_empty())
                .unwrap_or("命名组");
            let count = current_board
                .tiles
                .iter()
                .filter(|tile| tile.group == drag.source_group_id)
                .count();
            let badge = format!("{title} · {count} 项");
            self.round_rect(
                overlay,
                self.px(4.0),
                fade(color(20, 55, 67), 0.96),
                fade(self.accent, 0.92),
                self.px(1.5).max(1.0),
            );
            draw_result = self.text_center(&badge, SMALL_BOLD, TEXT_PRIMARY, overlay);
        }

        if draw_result.is_ok()
            && let Some(marquee) = model.active_marquee
            && (marquee.width > 1.0 || marquee.height > 1.0)
        {
            let raw = grid_rect_to_window(grid, marquee, model.scroll);
            let snapped = rect(
                raw.left.floor() + 0.5,
                raw.top.floor() + 0.5,
                raw.right.floor() - 0.5,
                raw.bottom.floor() - 0.5,
            );
            if snapped.right > snapped.left && snapped.bottom > snapped.top {
                self.round_rect(
                    snapped,
                    0.0,
                    fade(self.accent, 0.09),
                    fade(self.accent, 0.68),
                    1.0,
                );
            }
        }

        if draw_result.is_ok()
            && let Some(drag) = active_drag
            && let Some(&tile_index) = original_indices.get(drag.source_tile_id.as_str())
            && let Some(tile) = tiles.get(tile_index)
        {
            let origin = drag.floating_viewport_origin_dip();
            let bounds = rect(
                grid.grid_left + origin.0 * grid.scale,
                grid.grid_top + origin.1 * grid.scale,
                grid.grid_left + (origin.0 + drag.size_dip.0) * grid.scale,
                grid.grid_top + (origin.1 + drag.size_dip.1) * grid.scale,
            );
            if bounds.bottom > grid.grid_top
                && bounds.top < grid.grid_bottom
                && bounds.right > grid.grid_left
                && bounds.left < grid.viewport_right.max(grid.grid_left + grid.grid_width)
            {
                let visual = self.canvas_tile_visual(model, tile, tile_index, bounds, false);
                let gpu_tension_drag = model.system_material
                    && model.settings.background_effect == bicktop_core::BackgroundEffect::Liquid
                    && model.settings.tile_liquid_glass
                    && model.settings.tile_glass_tension;
                let (lift_scale, lift_shadow) = if gpu_tension_drag {
                    (1.0, 0.0)
                } else {
                    (1.05, 1.0)
                };
                let drag_warp =
                    tension_drag_ctx.and_then(|(_, smooth_k_px, ctrl_merge, merge_active)| {
                        let (_, nearest_bounds) = nearest_stationary_for_drag?;
                        compute_tension_warp(
                            bounds,
                            nearest_bounds,
                            smooth_k_px,
                            ctrl_merge,
                            merge_active,
                            true,
                        )
                    });
                draw_result = self.with_tension_warp(bounds, drag_warp, || {
                    self.draw_lifted_canvas_tile(tile, tile_index, visual, lift_scale, lift_shadow)
                });
            }
        }

        if draw_result.is_ok()
            && active_drag.is_none()
            && let Some(settle) = model.tile_drag_settle.as_ref()
            && let Some(&tile_index) = original_indices.get(settle.tile_id.as_str())
            && let Some(tile) = tiles.get(tile_index)
            && let Some(placement) = layout.placements.iter().find(|placement| {
                display_board
                    .tiles
                    .get(placement.tile_index)
                    .is_some_and(|candidate| candidate.id == settle.tile_id)
            })
        {
            let progress = Easing::Standard.apply_clamped(settle.progress());
            let destination = placement.rect;
            let start = GridRect {
                x: settle.from_origin_absolute_dip.0,
                y: settle.from_origin_absolute_dip.1,
                width: destination.width,
                height: destination.height,
            };
            let settle_rect = interpolate_grid_rect(start, destination, progress);
            let bounds = grid_rect_to_window(grid, settle_rect, model.scroll);
            if bounds.bottom > grid.grid_top && bounds.top < grid.grid_bottom {
                let visual = self.canvas_tile_visual(model, tile, tile_index, bounds, false);
                let scale_factor = 1.0 + (1.0 - progress) * 0.05;
                draw_result = self.draw_lifted_canvas_tile(
                    tile,
                    tile_index,
                    visual,
                    scale_factor,
                    1.0 - progress,
                );
            }
        }

        // SAFETY: Balances the successful PushAxisAlignedClip above.
        unsafe {
            self.target.PopAxisAlignedClip();
        }
        draw_result?;

        if tiles.is_empty() {
            let padding = self.px(22.0);
            let left = grid.viewport_left + padding;
            let right = (grid.viewport_right - padding).max(left + self.px(1.0));
            let center_top = grid.grid_top + (grid.grid_bottom - grid.grid_top) * 0.42;
            self.text_center(
                "暂无磁贴",
                QUIET_HEADING,
                TEXT_MUTED,
                rect(left, center_top, right, center_top + self.px(30.0)),
            )?;
        } else {
            self.draw_tile_scrollbar(model)?;
        }

        Ok(())
    }

    fn draw_tile_scrollbar(&self, model: &RenderModel<'_>) -> Result<(), String> {
        let Some(scrollbar) = model.canvas_scrollbar else {
            return Ok(());
        };
        let opacity = model.canvas_scrollbar_opacity.clamp(0.0, 1.0);
        if opacity <= 0.01 {
            return Ok(());
        }
        let width = if model.canvas_scrollbar_expanded {
            self.px(bicktop_core::SCROLLBAR_HOVER_WIDTH_DIP)
        } else {
            scrollbar.track_right - scrollbar.track_left
        }
        .max(2.0);
        let right = scrollbar.track_right;
        let left = (right - width).max(scrollbar.hit_left);
        let track = rect(left, scrollbar.track_top, right, scrollbar.track_bottom);
        let thumb_top = scrollbar.thumb_top_px(model.scroll);
        let thumb_bottom = thumb_top + scrollbar.thumb_height_px();
        let thumb = rect(left, thumb_top, right, thumb_bottom);
        let radius = width * 0.5;
        self.round_rect(
            track,
            radius,
            fade(TEXT_PRIMARY, 0.08 * opacity),
            fade(TEXT_PRIMARY, 0.0),
            0.0,
        );
        self.round_rect(
            thumb,
            radius,
            fade(
                if model.canvas_scrollbar_expanded {
                    self.accent
                } else {
                    TEXT_PRIMARY
                },
                (if model.canvas_scrollbar_expanded {
                    0.78
                } else {
                    0.42
                }) * opacity,
            ),
            fade(TEXT_PRIMARY, 0.0),
            0.0,
        );
        Ok(())
    }

    pub(super) fn draw_group_header(
        &self,
        group: &bicktop_core::GroupBand,
        group_index: usize,
        bounds: D2D_RECT_F,
        hovered: bool,
        show_grip: bool,
    ) -> Result<(), String> {
        if group.collapsed {
            self.round_rect(
                bounds,
                self.px(4.0),
                fade(SURFACE, if hovered { 0.82 } else { 0.62 }),
                fade(OUTLINE_HOVER, if hovered { 0.72 } else { 0.38 }),
                self.px(1.0),
            );
        }
        let center_y = (bounds.top + bounds.bottom) * 0.5;
        let chevron_x = bounds.left + self.px(13.0);
        if group.collapsed {
            self.line(
                chevron_x - self.px(2.0),
                center_y - self.px(4.0),
                chevron_x + self.px(3.0),
                center_y,
                TEXT_SECONDARY,
                self.px(1.5),
            );
            self.line(
                chevron_x + self.px(3.0),
                center_y,
                chevron_x - self.px(2.0),
                center_y + self.px(4.0),
                TEXT_SECONDARY,
                self.px(1.5),
            );
        } else {
            self.line(
                chevron_x - self.px(4.0),
                center_y - self.px(2.0),
                chevron_x,
                center_y + self.px(2.0),
                TEXT_SECONDARY,
                self.px(1.5),
            );
            self.line(
                chevron_x,
                center_y + self.px(2.0),
                chevron_x + self.px(4.0),
                center_y - self.px(2.0),
                TEXT_SECONDARY,
                self.px(1.5),
            );
        }
        let title_left = bounds.left + self.px(26.0);
        let title_right = bounds.right - self.px(if show_grip { 34.0 } else { 10.0 });
        let title = if group.title.is_empty() {
            if hovered { "命名组" } else { "" }
        } else {
            group.title.as_str()
        };
        let title_color = if group.collapsed && !hovered {
            fade(TEXT_PRIMARY, 0.54)
        } else {
            fade(
                TEXT_PRIMARY,
                bicktop_core::tile_style::GROUP_HEADER_TEXT_OPACITY,
            )
        };
        self.text_left(
            title,
            TextSpec::ui(
                bicktop_core::tile_style::GROUP_HEADER_FONT_DIP,
                WEIGHT_NORMAL,
            ),
            title_color,
            rect(
                title_left,
                bounds.top,
                title_right.max(title_left + self.px(24.0)),
                bounds.bottom,
            ),
        )?;
        if show_grip {
            let grip_left = bounds.right - self.px(25.0);
            let grip_right = bounds.right - self.px(9.0);
            for offset in [-3.5_f32, 3.5_f32] {
                let y = center_y + self.px(offset);
                self.line(
                    grip_left,
                    y,
                    grip_right,
                    y,
                    fade(TEXT_PRIMARY, 0.64),
                    self.px(1.5).max(1.0),
                );
            }
        }
        let _ = group_index;
        Ok(())
    }

    fn with_tension_warp<F>(
        &self,
        bounds: D2D_RECT_F,
        warp: Option<TensionWarp>,
        draw_fn: F,
    ) -> Result<(), String>
    where
        F: FnOnce() -> Result<(), String>,
    {
        let Some(warp) = warp else {
            return draw_fn();
        };
        let cx = (bounds.left + bounds.right) * 0.5;
        let cy = (bounds.top + bounds.bottom) * 0.5;
        let ds = warp.scale_parallel - warp.scale_perp;
        let m11 = warp.scale_perp + ds * warp.axis_x * warp.axis_x;
        let m12 = ds * warp.axis_x * warp.axis_y;
        let m21 = m12;
        let m22 = warp.scale_perp + ds * warp.axis_y * warp.axis_y;
        let m31 = cx + warp.shift_x - (cx * m11 + cy * m21);
        let m32 = cy + warp.shift_y - (cx * m12 + cy * m22);
        let warp_matrix = Matrix3x2 {
            m11,
            m12,
            m21,
            m22,
            m31,
            m32,
        };
        let mut previous = Matrix3x2::identity();
        // SAFETY: Direct2D transform belongs to this UI thread and is restored
        // before returning, including error paths.
        unsafe {
            self.target.GetTransform(&mut previous);
            self.target.SetTransform(&(warp_matrix * previous));
        }
        let result = draw_fn();
        unsafe {
            self.target.SetTransform(&previous);
        }
        result
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TensionWarp {
    shift_x: f32,
    shift_y: f32,
    axis_x: f32,
    axis_y: f32,
    scale_parallel: f32,
    scale_perp: f32,
}

#[inline]
fn smoothstep_f32(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-5 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn rect_edge_gap(a: D2D_RECT_F, b: D2D_RECT_F) -> f32 {
    let acx = (a.left + a.right) * 0.5;
    let acy = (a.top + a.bottom) * 0.5;
    let ahx = (a.right - a.left).max(0.0) * 0.5;
    let ahy = (a.bottom - a.top).max(0.0) * 0.5;
    let bcx = (b.left + b.right) * 0.5;
    let bcy = (b.top + b.bottom) * 0.5;
    let bhx = (b.right - b.left).max(0.0) * 0.5;
    let bhy = (b.bottom - b.top).max(0.0) * 0.5;
    let gx = ((acx - bcx).abs() - (ahx + bhx)).max(0.0);
    let gy = ((acy - bcy).abs() - (ahy + bhy)).max(0.0);
    gx.hypot(gy)
}

fn compute_tension_warp(
    tile_bounds: D2D_RECT_F,
    other_bounds: D2D_RECT_F,
    smooth_k_px: f32,
    ctrl_merge: bool,
    merge_active: bool,
    is_dragged: bool,
) -> Option<TensionWarp> {
    let k_px = smooth_k_px.max(6.0);
    let pair_gap = rect_edge_gap(tile_bounds, other_bounds);
    if pair_gap >= k_px * 1.4 {
        return None;
    }
    let tcx = (tile_bounds.left + tile_bounds.right) * 0.5;
    let tcy = (tile_bounds.top + tile_bounds.bottom) * 0.5;
    let ocx = (other_bounds.left + other_bounds.right) * 0.5;
    let ocy = (other_bounds.top + other_bounds.bottom) * 0.5;
    let dx = tcx - ocx;
    let dy = tcy - ocy;
    let center_dist = dx.hypot(dy);
    let (ux, uy) = if center_dist > 1e-3 {
        (dx / center_dist, dy / center_dist)
    } else {
        (1.0, 0.0)
    };
    let prox = smoothstep_f32(k_px * 1.35, -k_px * 0.15, pair_gap);
    if !ctrl_merge {
        let strength = prox * if is_dragged { 0.65 } else { 1.0 };
        let shift = strength * (k_px * 0.28);
        Some(TensionWarp {
            shift_x: ux * shift,
            shift_y: uy * shift,
            axis_x: ux,
            axis_y: uy,
            scale_parallel: 1.0 - 0.085 * strength,
            scale_perp: 1.0 + 0.045 * strength,
        })
    } else {
        let fuse_blend = (smoothstep_f32(k_px * 0.95, k_px * 0.15, pair_gap)
            + if merge_active { 0.85 } else { 0.0 })
        .clamp(0.0, 1.0);
        let repel_w = (1.0 - fuse_blend) * prox * if is_dragged { 0.70 } else { 1.0 };
        let overlap_damp = (center_dist / (k_px * 0.35)).clamp(0.0, 1.0);
        let pull_mag = fuse_blend * (if is_dragged { 0.16 } else { 0.24 }) * k_px * overlap_damp;
        let push_mag = repel_w * 0.14 * k_px;
        let net_shift = push_mag - pull_mag;
        Some(TensionWarp {
            shift_x: ux * net_shift,
            shift_y: uy * net_shift,
            axis_x: ux,
            axis_y: uy,
            scale_parallel: 1.0 - 0.05 * repel_w + 0.075 * fuse_blend,
            scale_perp: 1.0 + 0.025 * repel_w - 0.04 * fuse_blend,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tension_warp_repels_and_fuses_along_approach_axis() {
        let tile = rect(100.0, 100.0, 196.0, 196.0);
        let far = rect(300.0, 100.0, 396.0, 196.0);
        assert!(compute_tension_warp(tile, far, 30.0, false, false, false).is_none());

        // Horizontal approach from the left (`other` center < `tile` center -> +x axis).
        let near_left = rect(0.0, 100.0, 96.0, 196.0);
        let repel =
            compute_tension_warp(tile, near_left, 30.0, false, false, false).expect("repel warp");
        assert!(repel.shift_x > 0.0);
        assert!(repel.shift_y.abs() < 1e-4);
        assert!(repel.scale_parallel < 1.0);
        assert!(repel.scale_perp > 1.0);

        let fuse =
            compute_tension_warp(tile, near_left, 30.0, true, true, false).expect("fusion warp");
        assert!(fuse.shift_x < 0.0);
        assert!(fuse.shift_y.abs() < 1e-4);
        assert!(fuse.scale_parallel > 1.0);
        assert!(fuse.scale_perp < 1.0);
    }
}
