use super::*;

impl<'a> Painter<'a> {
    pub(super) fn list_geometry_for(model: &RenderModel<'_>) -> ListViewGeometry {
        let bounds = model.geometry.list_bounds;
        ListViewGeometry::new(
            PixelBounds {
                left: bounds.left as f32,
                top: bounds.top as f32,
                right: bounds.right as f32,
                bottom: bounds.bottom as f32,
            },
            model.scale,
            model.list_model.as_ref(),
        )
    }

    pub(super) fn draw_list_view(&self, model: &RenderModel<'_>) -> Result<(), String> {
        let geometry = Self::list_geometry_for(model);
        let bounds = rect(
            geometry.bounds.left,
            geometry.bounds.top,
            geometry.bounds.right,
            geometry.bounds.bottom,
        );
        if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
            return Ok(());
        }
        let unified = super::navigation::uses_unified_backdrop(model);
        if !unified {
            self.fill_rect(bounds, NAV_LIST_SURFACE);
        }
        let toolbar = rect(
            geometry.toolbar.left,
            geometry.toolbar.top,
            geometry.toolbar.right,
            geometry.toolbar.bottom,
        );
        if !unified {
            self.fill_rect(toolbar, NAV_SECTION);
            self.fill_rect(
                rect(
                    toolbar.left,
                    toolbar.bottom - self.px(1.0).max(1.0),
                    toolbar.right,
                    toolbar.bottom,
                ),
                fade(NAV_OUTLINE, 0.72),
            );
        }
        self.draw_list_toolbar(model, &geometry)?;

        let content = rect(
            geometry.content.left,
            geometry.content.top,
            geometry.content.right,
            geometry.content.bottom,
        );
        let scale = geometry.scale.max(0.1);
        let scroll = clean_scroll(model.list_scroll_dip, geometry.max_scroll_dip);

        // SAFETY: The target is live and this clip is popped before returning.
        unsafe {
            self.target
                .PushAxisAlignedClip(&content, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let result = (|| -> Result<(), String> {
            if model.tile_board.tiles.is_empty() && model.installed_apps.is_empty() {
                return self.text_center("暂无磁贴或已安装应用", QUIET_HEADING, NAV_MUTED, content);
            }
            for group_layout in &geometry.layout.groups {
                let group = model.list_model.groups.get(group_layout.group_index);
                let header = rect(
                    content.left + group_layout.header.x * scale,
                    content.top + (group_layout.header.y - scroll) * scale,
                    content.left + (group_layout.header.x + group_layout.header.width) * scale,
                    content.top
                        + (group_layout.header.y + group_layout.header.height - scroll) * scale,
                );
                if header.bottom > content.top && header.top < content.bottom {
                    let header_hovered =
                        model.hovered_list_header == Some(group_layout.group_index);
                    if !unified || header_hovered {
                        self.fill_rect(
                            header,
                            if header_hovered {
                                fade(NAV_HOVER, NAV_HOVER_OVERLAY_ALPHA)
                            } else {
                                fade(NAV_SECTION, 0.94)
                            },
                        );
                    }
                    self.fill_rect(
                        rect(
                            header.left + self.px(8.0),
                            header.top + self.px(6.0),
                            header.left + self.px(8.0) + self.px(NAV_ACCENT_BAR_WIDTH_DIP).max(1.0),
                            header.bottom - self.px(6.0),
                        ),
                        self.accent,
                    );
                    let label = group.map_or_else(String::new, |value| {
                        format!("{} · {}", value.label, value.entries.len())
                    });
                    self.text_left(
                        &label,
                        BODY_BOLD,
                        if header_hovered {
                            NAV_ICON
                        } else {
                            fade(NAV_ICON, 0.86)
                        },
                        rect(
                            header.left + self.px(18.0),
                            header.top,
                            header.right - self.px(8.0),
                            header.bottom,
                        ),
                    )?;
                }

                for entry_layout in &group_layout.entries {
                    let row = rect(
                        content.left + entry_layout.rect.x * scale + self.px(6.0),
                        content.top + (entry_layout.rect.y - scroll) * scale + self.px(2.0),
                        content.left + (entry_layout.rect.x + entry_layout.rect.width) * scale
                            - self.px(8.0),
                        content.top
                            + (entry_layout.rect.y + entry_layout.rect.height - scroll) * scale
                            - self.px(2.0),
                    );
                    if row.bottom <= content.top || row.top >= content.bottom {
                        continue;
                    }
                    let (title, target, kind, is_pinned) =
                        if let Some(tile) = model.tile_board.tiles.get(entry_layout.tile_index) {
                            (tile.display_title(), tile.target.as_str(), tile.kind, true)
                        } else if let Some(app_idx) = entry_layout
                            .tile_index
                            .checked_sub(model.tile_board.tiles.len())
                            && let Some(app) = model.installed_apps.get(app_idx)
                        {
                            (
                                app.title.clone(),
                                app.target.as_str(),
                                TileSourceKind::Application,
                                false,
                            )
                        } else {
                            continue;
                        };
                    let selected = model.selection.is_selected(entry_layout.tile_index);
                    let focused = model.selection.focused() == Some(entry_layout.tile_index);
                    let hovered = model.hovered_list_tile == Some(entry_layout.tile_index);
                    let pressed = model.pressed_list_tile == Some(entry_layout.tile_index);
                    if selected {
                        self.round_rect(
                            row,
                            self.px(3.5),
                            fade(self.accent, if pressed { 0.24 } else { 0.16 }),
                            fade(self.accent, 0.44),
                            self.px(1.0).max(1.0),
                        );
                    }
                    if model.settings.hover_reveal_intensity > 0.001 {
                        self.draw_fluent_reveal_rect(
                            row,
                            self.px(3.5),
                            hovered,
                            if hovered { 1.0 } else { 0.0 },
                            pressed,
                            0.0,
                            model.settings.hover_reveal_intensity,
                            model.pointer_x,
                            model.pointer_y,
                        )?;
                    } else if (hovered || pressed) && !selected {
                        self.round_rect(
                            row,
                            self.px(3.5),
                            fade(
                                NAV_HOVER,
                                if pressed {
                                    NAV_PRESS_OVERLAY_ALPHA
                                } else {
                                    NAV_HOVER_OVERLAY_ALPHA
                                },
                            ),
                            fade(NAV_OUTLINE, 0.24),
                            self.px(1.0).max(1.0),
                        );
                    }
                    let icon_size = self.px(NAV_LIST_ICON_DIP);
                    let center_y = (row.top + row.bottom) * 0.5;
                    let icon = rect(
                        row.left + self.px(10.0),
                        center_y - icon_size * 0.5,
                        row.left + self.px(10.0) + icon_size,
                        center_y + icon_size * 0.5,
                    );
                    let (_, accent) = tile_palette(entry_layout.tile_index);
                    self.draw_icon_or_fallback(
                        model.icons,
                        IconDraw {
                            target,
                            kind,
                            title: &title,
                            bounds: icon,
                            accent,
                            display_dip: NAV_LIST_ICON_DIP,
                        },
                    )?;
                    let badge_reserve = if is_pinned { 10.0 } else { 44.0 };
                    let text_spec = TextSpec::ui(NAV_LIST_FONT_DIP, WEIGHT_NORMAL);
                    self.text_left(
                        &title,
                        text_spec,
                        if selected || hovered || pressed {
                            NAV_ICON
                        } else {
                            fade(NAV_ICON, 0.90)
                        },
                        rect(
                            icon.right + self.px(10.0),
                            row.top,
                            row.right - self.px(badge_reserve),
                            row.bottom,
                        ),
                    )?;
                    if !is_pinned {
                        self.text_right(
                            "未固定",
                            TextSpec::ui(11.0, WEIGHT_NORMAL),
                            fade(NAV_MUTED, 0.72),
                            rect(
                                row.right - self.px(44.0),
                                row.top,
                                row.right - self.px(8.0),
                                row.bottom,
                            ),
                        )?;
                    }
                    if model.keyboard_focus_visible
                        && model.shell_focus_target == ShellFocusTarget::Canvas
                        && focused
                    {
                        self.draw_panel_focus_ring(row);
                    }
                }
            }
            Ok(())
        })();
        // SAFETY: Balances the PushAxisAlignedClip above.
        unsafe {
            self.target.PopAxisAlignedClip();
        }
        result?;

        if geometry.max_scroll_dip > 0.1 {
            let right = content.right - self.px(4.0);
            let track_width = self.px(3.0).max(1.0);
            let track = rect(
                right - track_width,
                content.top + self.px(5.0),
                right,
                content.bottom - self.px(5.0),
            );
            self.round_rect(
                track,
                track_width * 0.5,
                fade(NAV_MUTED, 0.22),
                fade(NAV_MUTED, 0.0),
                0.0,
            );
            let track_height = (track.bottom - track.top).max(1.0);
            let ratio = (geometry.viewport_height_dip
                / geometry.layout.content_height_dip.max(0.1))
            .clamp(0.0, 1.0);
            let thumb_height = (track_height * ratio).max(self.px(24.0)).min(track_height);
            let progress = (scroll / geometry.max_scroll_dip).clamp(0.0, 1.0);
            let thumb_top = track.top + (track_height - thumb_height) * progress;
            self.round_rect(
                rect(track.left, thumb_top, track.right, thumb_top + thumb_height),
                track_width * 0.5,
                fade(NAV_ICON, 0.62),
                fade(NAV_ICON, 0.0),
                0.0,
            );
        }

        if model.list_sort_open {
            self.draw_list_sort_menu(model, &geometry)?;
        }
        if model.letter_index_open && model.list_model.sort_mode == ListSortMode::NameInitial {
            self.draw_letter_index(model, &geometry)?;
        }
        Ok(())
    }

    pub(super) fn draw_list_toolbar(
        &self,
        model: &RenderModel<'_>,
        geometry: &ListViewGeometry,
    ) -> Result<(), String> {
        let label = rect(
            geometry.sort_label.left,
            geometry.sort_label.top,
            geometry.sort_label.right,
            geometry.sort_label.bottom,
        );
        self.text_left("排序依据", SMALL, NAV_MUTED, label)?;

        let sort_box = rect(
            geometry.sort_box.left,
            geometry.sort_box.top,
            geometry.sort_box.right,
            geometry.sort_box.bottom,
        );
        let sort_hovered = model.hovered_list_control == Some(ListToolbarControl::Sort);
        let sort_pressed = model.pressed_list_control == Some(ListToolbarControl::Sort);
        self.round_rect(
            sort_box,
            self.px(4.0),
            if sort_pressed {
                fade(NAV_HOVER, NAV_PRESS_OVERLAY_ALPHA)
            } else if sort_hovered || model.list_sort_open {
                fade(NAV_HOVER, NAV_HOVER_OVERLAY_ALPHA)
            } else {
                fade(NAV_FLYOUT, 0.96)
            },
            fade(
                if sort_hovered || model.list_sort_open {
                    self.accent
                } else {
                    NAV_OUTLINE
                },
                if sort_hovered || model.list_sort_open {
                    0.82
                } else {
                    0.92
                },
            ),
            self.px(1.0).max(1.0),
        );
        self.text_left(
            model.list_model.sort_mode.label(),
            SMALL,
            NAV_ICON,
            rect(
                sort_box.left + self.px(10.0),
                sort_box.top,
                sort_box.right - self.px(26.0),
                sort_box.bottom,
            ),
        )?;
        let chevron_x = sort_box.right - self.px(14.0);
        let chevron_y = (sort_box.top + sort_box.bottom) * 0.5;
        let chevron_offset = if model.list_sort_open {
            2.0 * self.scale
        } else {
            -2.0 * self.scale
        };
        self.line(
            chevron_x - self.px(4.0),
            chevron_y + chevron_offset,
            chevron_x,
            chevron_y - chevron_offset,
            NAV_MUTED,
            self.px(1.2).max(1.0),
        );
        self.line(
            chevron_x,
            chevron_y - chevron_offset,
            chevron_x + self.px(4.0),
            chevron_y + chevron_offset,
            NAV_MUTED,
            self.px(1.2).max(1.0),
        );

        let order_button = rect(
            geometry.sort_order.left,
            geometry.sort_order.top,
            geometry.sort_order.right,
            geometry.sort_order.bottom,
        );
        let order_hovered = model.hovered_list_control == Some(ListToolbarControl::Order);
        let order_pressed = model.pressed_list_control == Some(ListToolbarControl::Order);
        self.round_rect(
            order_button,
            self.px(4.0),
            if order_pressed {
                fade(NAV_HOVER, NAV_PRESS_OVERLAY_ALPHA)
            } else if order_hovered {
                fade(NAV_HOVER, NAV_HOVER_OVERLAY_ALPHA)
            } else {
                fade(NAV_FLYOUT, 0.96)
            },
            fade(
                if order_hovered || order_pressed {
                    self.accent
                } else {
                    NAV_OUTLINE
                },
                if order_hovered || order_pressed {
                    0.82
                } else {
                    0.92
                },
            ),
            self.px(1.0).max(1.0),
        );
        let center_x = (order_button.left + order_button.right) * 0.5;
        let center_y = (order_button.top + order_button.bottom) * 0.5;
        let direction = if model.list_model.descending {
            1.0
        } else {
            -1.0
        };
        self.line(
            center_x - self.px(5.0),
            center_y - direction * self.px(3.0),
            center_x,
            center_y + direction * self.px(3.0),
            NAV_ICON,
            self.px(1.4).max(1.0),
        );
        self.line(
            center_x,
            center_y + direction * self.px(3.0),
            center_x + self.px(5.0),
            center_y - direction * self.px(3.0),
            NAV_ICON,
            self.px(1.4).max(1.0),
        );
        Ok(())
    }

    pub(super) fn draw_list_sort_menu(
        &self,
        model: &RenderModel<'_>,
        geometry: &ListViewGeometry,
    ) -> Result<(), String> {
        let menu = geometry.sort_menu();
        let panel = rect(
            menu.panel.left,
            menu.panel.top,
            menu.panel.right,
            menu.panel.bottom,
        );
        self.draw_menu_shadow(panel, self.px(NAV_FLYOUT_RADIUS_DIP), self.scale);
        self.round_rect(
            panel,
            self.px(NAV_FLYOUT_RADIUS_DIP),
            NAV_FLYOUT,
            fade(NAV_OUTLINE, 0.92),
            self.px(1.0).max(1.0),
        );
        for row in &menu.rows {
            let bounds = rect(
                row.bounds.left,
                row.bounds.top,
                row.bounds.right,
                row.bounds.bottom,
            );
            let hovered = row
                .bounds
                .contains(model.pointer_x as f32, model.pointer_y as f32);
            let selected = row.mode == model.list_model.sort_mode;
            if hovered || selected {
                self.round_rect(
                    bounds,
                    self.px(3.0),
                    if selected {
                        fade(self.accent, 0.18)
                    } else {
                        fade(NAV_HOVER, NAV_HOVER_OVERLAY_ALPHA)
                    },
                    fade(self.accent, 0.0),
                    0.0,
                );
            }
            if selected {
                self.fill_rect(
                    rect(
                        bounds.left + self.px(3.0),
                        bounds.top + self.px(8.0),
                        bounds.left + self.px(5.0),
                        bounds.bottom - self.px(8.0),
                    ),
                    self.accent,
                );
            }
            self.text_left(
                row.mode.label(),
                SMALL,
                if selected {
                    NAV_ICON
                } else {
                    fade(NAV_ICON, 0.88)
                },
                rect(
                    bounds.left + self.px(12.0),
                    bounds.top,
                    bounds.right - self.px(8.0),
                    bounds.bottom,
                ),
            )?;
        }
        Ok(())
    }

    pub(super) fn draw_letter_index(
        &self,
        model: &RenderModel<'_>,
        geometry: &ListViewGeometry,
    ) -> Result<(), String> {
        let Some(index) = geometry.letter_index(model.list_model.as_ref()) else {
            return Ok(());
        };
        let panel = rect(
            index.panel.left,
            index.panel.top,
            index.panel.right,
            index.panel.bottom,
        );
        self.draw_menu_shadow(panel, self.px(NAV_FLYOUT_RADIUS_DIP), self.scale);
        self.round_rect(
            panel,
            self.px(NAV_FLYOUT_RADIUS_DIP),
            NAV_FLYOUT,
            fade(NAV_OUTLINE, 0.92),
            self.px(1.0).max(1.0),
        );
        for (cell_index, cell) in index.cells.iter().enumerate() {
            let bounds = rect(
                cell.bounds.left,
                cell.bounds.top,
                cell.bounds.right,
                cell.bounds.bottom,
            );
            let enabled = cell.item.group_index.is_some();
            let hovered = enabled && model.hovered_letter_index == Some(cell_index);
            self.round_rect(
                bounds,
                self.px(4.0),
                if hovered {
                    fade(self.accent, 0.20)
                } else if enabled {
                    fade(NAV_HOVER, NAV_HOVER_OVERLAY_ALPHA)
                } else {
                    fade(NAV_HOVER, 0.0)
                },
                fade(
                    if hovered { self.accent } else { NAV_OUTLINE },
                    if hovered {
                        0.82
                    } else if enabled {
                        0.48
                    } else {
                        0.18
                    },
                ),
                self.px(1.0).max(1.0),
            );
            let label = cell.item.label.to_string();
            let style = TextSpec::ui(
                14.0,
                if enabled {
                    WEIGHT_SEMI_BOLD
                } else {
                    WEIGHT_NORMAL
                },
            );
            let color = if enabled {
                NAV_ICON
            } else {
                fade(NAV_MUTED, 0.34)
            };
            self.text_center(&label, style, color, bounds)?;
        }
        Ok(())
    }
}
