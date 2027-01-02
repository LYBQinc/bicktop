use super::*;

#[cfg(test)]
pub(super) const BEST_MATCH_BADGE_WIDTH_DIP: f32 = 116.0;
#[cfg(test)]
pub(super) const SEARCH_KIND_BADGE_WIDTH_DIP: f32 = 48.0;

const WIN10_FLYOUT_BG: D2D1_COLOR_F = color(0x26, 0x26, 0x26);
const WIN10_FLYOUT_BORDER: D2D1_COLOR_F = color(0x45, 0x45, 0x45);
const WIN10_FLYOUT_HOVER: D2D1_COLOR_F = color(0x3D, 0x3D, 0x3D);
const WIN10_FLYOUT_PRESSED: D2D1_COLOR_F = color(0x4A, 0x4A, 0x4A);
const WIN10_RAIL_EXPANDED_BG: D2D1_COLOR_F = color(0x28, 0x28, 0x28);

#[inline]
pub(super) fn uses_unified_backdrop(model: &RenderModel<'_>) -> bool {
    model.settings.run_mode == RunMode::Start
        && matches!(
            model.settings.background_effect,
            bicktop_core::BackgroundEffect::Acrylic | bicktop_core::BackgroundEffect::Liquid
        )
}

impl<'a> Painter<'a> {
    pub(super) fn draw_nav_shell(&self, model: &RenderModel<'_>) -> Result<(), String> {
        let unified = uses_unified_backdrop(model);
        // 1. Docked Start Menu left-side app mapping tree (underneath expanding rail overlay).
        if model.geometry.start_app_tree_bounds.is_some() && model.view_mode == ViewMode::Tiles {
            self.draw_start_app_tree(model)?;
        }

        // 2. Win10 left rail (seamless on unified Acrylic/Liquid backdrop; overlays Start app tree smoothly when hover-expanded).
        let rail_bounds = rect_from_win(model.geometry.rail);
        let expanded_t = model.rail_expand_progress.clamp(0.0, 1.0);
        if expanded_t > 0.02 {
            let shadow_w = self.px(10.0) * expanded_t;
            self.fill_rect(
                rect(
                    rail_bounds.right,
                    rail_bounds.top,
                    rail_bounds.right + shadow_w,
                    rail_bounds.bottom,
                ),
                fade(color(0, 0, 0), 0.34 * expanded_t),
            );
        }
        if unified {
            if expanded_t > 0.01 {
                self.fill_rect(rail_bounds, fade(WIN10_RAIL_EXPANDED_BG, 0.88 * expanded_t));
            }
        } else {
            let rail_bg = if expanded_t > 0.02 {
                fade(
                    WIN10_RAIL_EXPANDED_BG,
                    0.96 * expanded_t + 0.85 * (1.0 - expanded_t),
                )
            } else {
                NAV_RAIL
            };
            self.fill_rect(rail_bounds, rail_bg);
            if expanded_t > 0.02 {
                let border = self.px(1.0).max(1.0);
                self.fill_rect(
                    rect(
                        rail_bounds.right - border,
                        rail_bounds.top,
                        rail_bounds.right,
                        rail_bounds.bottom,
                    ),
                    fade(NAV_OUTLINE, 0.42 * expanded_t),
                );
            }
        }

        let icon_col_w = self.px(bicktop_core::NAV_RAIL_WIDTH_DIP);
        let label_alpha = ((expanded_t - 0.15) / 0.65).clamp(0.0, 1.0);

        for (item, raw_bounds) in model.geometry.rail_layout.items() {
            let bounds = rect_from_win(raw_bounds);
            let panel_open = model.nav_panel.button() == Some(item);
            let hovered = model.hovered_rail_item == Some(item);
            let pressed = model.pressed_rail_item == Some(item);
            let active = panel_open;
            let hover_incoming = if model.nav_hover_visual_item == Some(item) {
                nav_control_progress(model.nav_hover_elapsed_ms, model.nav_hover_duration_ms)
            } else {
                0.0
            };
            let hover_outgoing = if model.nav_hover_outgoing_item == Some(item) {
                model.nav_hover_outgoing_opacity
            } else {
                0.0
            };
            let hover_progress = hover_incoming.max(hover_outgoing).clamp(0.0, 1.0);
            let press_incoming = if model.nav_press_visual_item == Some(item) {
                nav_control_progress(model.nav_press_elapsed_ms, model.nav_press_duration_ms)
            } else {
                0.0
            };
            let press_outgoing = if model.nav_press_outgoing_item == Some(item) {
                model.nav_press_outgoing_opacity
            } else {
                0.0
            };
            let press_progress = press_incoming.max(press_outgoing).clamp(0.0, 1.0);
            let hover_visible = hover_progress > 0.001;
            let press_visible = press_progress > 0.001;
            if model.settings.hover_reveal_intensity > 0.001 {
                if active && !hovered && !pressed {
                    self.fill_rect(bounds, fade(NAV_HOVER, 0.10));
                }
                self.draw_fluent_reveal_rect(
                    bounds,
                    0.0,
                    hover_visible,
                    hover_progress,
                    press_visible,
                    0.08,
                    model.settings.hover_reveal_intensity,
                    model.pointer_x,
                    model.pointer_y,
                )?;
            } else if press_visible {
                self.fill_rect(
                    bounds,
                    fade(NAV_HOVER, NAV_PRESS_OVERLAY_ALPHA * press_progress),
                );
            } else if hover_visible {
                self.fill_rect(
                    bounds,
                    fade(NAV_HOVER, NAV_HOVER_OVERLAY_ALPHA * hover_progress),
                );
            } else if active && !hovered && !pressed {
                self.fill_rect(bounds, fade(NAV_HOVER, 0.12));
            }
            if active {
                self.fill_rect(
                    rect_from_win(model.geometry.nav_accent_bar(raw_bounds)),
                    self.accent,
                );
            }
            if model.keyboard_focus_visible
                && model.shell_focus_target == ShellFocusTarget::Rail(item)
            {
                let width = self.px(NAV_FOCUS_RING_DIP).max(1.0);
                let inset = width * 0.5;
                self.round_rect(
                    rect(
                        bounds.left + inset,
                        bounds.top + inset,
                        bounds.right - inset,
                        bounds.bottom - inset,
                    ),
                    0.0,
                    fade(NAV_FOCUS, 0.0),
                    NAV_FOCUS,
                    width,
                );
            }
            let foreground = if active || hover_visible || press_visible {
                NAV_ICON
            } else {
                fade(NAV_ICON, 0.88)
            };
            let icon_scale = if model.nav_press_outgoing_item == Some(item) {
                model.nav_press_outgoing_scale
            } else if model.nav_press_visual_item == Some(item) {
                nav_pressed_scale(model.nav_press_elapsed_ms, model.nav_press_duration_ms)
            } else {
                1.0
            };
            let icon_rect = rect(
                bounds.left,
                bounds.top,
                bounds.left + icon_col_w,
                bounds.bottom,
            );
            self.draw_rail_icon(item, model.view_mode, icon_rect, foreground, icon_scale);

            if label_alpha > 0.02 {
                let label = if item == RailItem::ViewToggle {
                    "开始".to_owned()
                } else {
                    item.label_for(model.view_mode, model.user_display_name)
                };
                let label_weight = if item == RailItem::ViewToggle {
                    WEIGHT_SEMI_BOLD
                } else {
                    WEIGHT_NORMAL
                };
                let spec = if label_weight == WEIGHT_SEMI_BOLD {
                    BODY_BOLD
                } else {
                    BODY
                };
                let text_rect = rect(
                    bounds.left + icon_col_w + self.px(2.0),
                    bounds.top,
                    bounds.right - self.px(10.0),
                    bounds.bottom,
                );
                let _ = self.text_left(&label, spec, fade(NAV_ICON, label_alpha), text_rect);
            }
        }

        // 3. Flyout panels (Win10 Power, Account, or Search)
        if model.nav_panel.is_open() {
            let opacity =
                nav_panel_enter_opacity(model.nav_panel_elapsed_ms, model.nav_panel_duration_ms);
            let offset_y = if matches!(model.nav_panel, NavPanel::Power | NavPanel::Account) {
                nav_power_enter_offset_dip(model.nav_panel_elapsed_ms, model.nav_panel_duration_ms)
            } else {
                nav_panel_enter_offset_dip(model.nav_panel_elapsed_ms, model.nav_panel_duration_ms)
            } * self.scale;
            if opacity > 0.001 {
                self.draw_nav_panel_animated(model, model.nav_panel, opacity, offset_y)?;
            }
        } else if let Some(panel) = model.closing_nav_panel {
            let opacity =
                nav_panel_exit_opacity(model.nav_panel_elapsed_ms, model.nav_panel_duration_ms);
            let offset_y = if matches!(panel, NavPanel::Power | NavPanel::Account) {
                0.0
            } else {
                nav_panel_exit_offset_dip(model.nav_panel_elapsed_ms, model.nav_panel_duration_ms)
                    * self.scale
            };
            if opacity > 0.001 {
                self.draw_nav_panel_animated(model, panel, opacity, offset_y)?;
            }
        }
        Ok(())
    }

    fn draw_start_app_tree(&self, model: &RenderModel<'_>) -> Result<(), String> {
        let Some(raw_bounds) = model.geometry.start_app_tree_bounds else {
            return Ok(());
        };
        let bounds = rect_from_win(raw_bounds);
        let scale = self.scale.max(0.1);

        unsafe {
            self.target
                .PushAxisAlignedClip(&bounds, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let (rows, content_h) = bicktop_core::flatten_start_app_tree(
            model.start_app_tree,
            model.start_tree_expanded_folders,
        );
        if rows.is_empty() {
            let _ = self.text_center("正在扫描开始菜单应用…", SMALL, NAV_MUTED, bounds);
        } else {
            let scroll = model.start_tree_scroll_dip.max(0.0);
            let mut drawn_err = Ok(());
            for (row_idx, row) in rows.iter().enumerate() {
                let top = bounds.top + (row.y_dip - scroll) * scale;
                let bottom = top + row.height_dip * scale;
                if bottom <= bounds.top || top >= bounds.bottom {
                    continue;
                }
                let r = rect(
                    bounds.left + self.px(4.0),
                    top,
                    bounds.right - self.px(6.0),
                    bottom,
                );
                let is_group_header =
                    matches!(row.kind, bicktop_core::StartAppRowKind::GroupHeader { .. });
                let pressed = !is_group_header && model.pressed_start_tree_row == Some(row_idx);
                let row_hover_incoming = if model.start_tree_hover_visual_row == Some(row_idx) {
                    model.start_tree_hover_progress
                } else {
                    0.0
                };
                let row_hover_outgoing = if model.start_tree_hover_outgoing_row == Some(row_idx) {
                    model.start_tree_hover_outgoing_opacity
                } else {
                    0.0
                };
                let row_hover = row_hover_incoming.max(row_hover_outgoing).clamp(0.0, 1.0);
                let row_hovered = !is_group_header && (row_hover > 0.001 || pressed);
                let mut pushed_press_scale = false;
                let mut saved_transform = Matrix3x2::identity();
                if pressed {
                    unsafe {
                        self.target.GetTransform(&mut saved_transform);
                    }
                    let center = Vector2::new((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
                    let press_scale = Matrix3x2::scale(0.985, 0.985)
                        * Matrix3x2::translation(
                            center.x * (1.0 - 0.985),
                            center.y * (1.0 - 0.985),
                        );
                    unsafe {
                        self.target.SetTransform(&(press_scale * saved_transform));
                    }
                    pushed_press_scale = true;
                }
                if !is_group_header {
                    if model.settings.hover_reveal_intensity > 0.001 {
                        let _ = self.draw_fluent_reveal_rect(
                            r,
                            0.0,
                            row_hovered,
                            row_hover,
                            pressed,
                            0.0,
                            model.settings.hover_reveal_intensity,
                            model.pointer_x,
                            model.pointer_y,
                        );
                    } else if row_hovered {
                        self.fill_rect(
                            r,
                            fade(color(255, 255, 255), if pressed { 0.16 } else { 0.10 }),
                        );
                    }
                }
                match &row.kind {
                    bicktop_core::StartAppRowKind::GroupHeader { letter } => {
                        let txt = letter.to_string();
                        drawn_err = self.text_left(
                            &txt,
                            SMALL_BOLD,
                            color(255, 255, 255),
                            rect(r.left + self.px(12.0), top, r.right, bottom),
                        );
                    }
                    bicktop_core::StartAppRowKind::Folder { name, expanded, .. } => {
                        let folder_x = r.left + self.px(12.0);
                        let folder_cy = (top + bottom) * 0.5;
                        let fw = self.px(20.0);
                        let fh = self.px(15.0);
                        // Win10 classic yellow folder icon
                        self.round_rect(
                            rect(
                                folder_x,
                                folder_cy - fh * 0.55,
                                folder_x + fw * 0.48,
                                folder_cy - fh * 0.18,
                            ),
                            self.px(1.5),
                            color(0xE0, 0xA8, 0x1E),
                            fade(color(0, 0, 0), 0.0),
                            0.0,
                        );
                        self.round_rect(
                            rect(
                                folder_x,
                                folder_cy - fh * 0.38,
                                folder_x + fw,
                                folder_cy + fh * 0.52,
                            ),
                            self.px(1.5),
                            color(0xF6, 0xC9, 0x45),
                            fade(color(0, 0, 0), 0.0),
                            0.0,
                        );
                        drawn_err = self.text_left(
                            name,
                            BODY,
                            fade(color(255, 255, 255), 0.94),
                            rect(
                                folder_x + fw + self.px(10.0),
                                top,
                                r.right - self.px(26.0),
                                bottom,
                            ),
                        );
                        let cx = r.right - self.px(14.0);
                        let cy = (top + bottom) * 0.5;
                        let chev = self.px(3.8);
                        if *expanded {
                            self.line(
                                cx - chev,
                                cy + chev * 0.45,
                                cx,
                                cy - chev * 0.45,
                                NAV_MUTED,
                                self.px(1.2),
                            );
                            self.line(
                                cx,
                                cy - chev * 0.45,
                                cx + chev,
                                cy + chev * 0.45,
                                NAV_MUTED,
                                self.px(1.2),
                            );
                        } else {
                            self.line(
                                cx - chev,
                                cy - chev * 0.45,
                                cx,
                                cy + chev * 0.45,
                                NAV_MUTED,
                                self.px(1.2),
                            );
                            self.line(
                                cx,
                                cy + chev * 0.45,
                                cx + chev,
                                cy - chev * 0.45,
                                NAV_MUTED,
                                self.px(1.2),
                            );
                        }
                    }
                    bicktop_core::StartAppRowKind::App { item, indented } => {
                        let indent = if *indented { self.px(14.0) } else { 0.0 };
                        let side = self.px(24.0);
                        let icon_l = r.left + self.px(10.0) + indent;
                        let icon_t = (top + bottom - side) * 0.5;
                        let icon_bounds = rect(icon_l, icon_t, icon_l + side, icon_t + side);
                        let (_, palette_accent) = tile_palette(row_idx);
                        let accent = accent_from_icon(
                            model.icons,
                            &item.target,
                            item.kind,
                            24.0,
                            self.scale,
                            palette_accent,
                        );
                        let _ = self.draw_icon_or_fallback(
                            model.icons,
                            IconDraw {
                                target: &item.target,
                                kind: item.kind,
                                title: &item.title,
                                bounds: icon_bounds,
                                accent,
                                display_dip: 24.0,
                            },
                        );
                        let text_l = icon_bounds.right + self.px(10.0);
                        if item.is_recent {
                            let _ = self.text_left(
                                &item.title,
                                BODY,
                                fade(color(255, 255, 255), 0.96),
                                rect(
                                    text_l,
                                    top + self.px(4.0),
                                    r.right - self.px(8.0),
                                    top + self.px(24.0),
                                ),
                            );
                            drawn_err = self.text_left(
                                "最近添加",
                                SMALL,
                                fade(color(200, 200, 200), 0.72),
                                rect(
                                    text_l,
                                    top + self.px(24.0),
                                    r.right - self.px(8.0),
                                    bottom - self.px(4.0),
                                ),
                            );
                        } else {
                            drawn_err = self.text_left(
                                &item.title,
                                BODY,
                                fade(color(255, 255, 255), 0.94),
                                rect(text_l, top, r.right - self.px(8.0), bottom),
                            );
                        }
                    }
                }
                if pushed_press_scale {
                    unsafe {
                        self.target.SetTransform(&saved_transform);
                    }
                }
                if drawn_err.is_err() {
                    break;
                }
            }
            let _ = drawn_err;
            // Minimalist auto-hiding right-edge scrollbar (hidden when pointer is outside list).
            let bar_alpha = model.start_tree_scrollbar_opacity.clamp(0.0, 1.0);
            let view_h_dip = (bounds.bottom - bounds.top).max(0.0) / scale;
            let max_scroll = (content_h - view_h_dip).max(0.0);
            if max_scroll > 1.0 && bar_alpha > 0.005 {
                let track_w = self.px(2.5).max(1.0);
                let track_h = (bounds.bottom - bounds.top - self.px(8.0)).max(1.0);
                let ratio = (view_h_dip / content_h.max(0.1)).clamp(0.05, 1.0);
                let thumb_h = (track_h * ratio).max(self.px(24.0)).min(track_h);
                let progress = (scroll / max_scroll).clamp(0.0, 1.0);
                let thumb_top = bounds.top + self.px(4.0) + (track_h - thumb_h) * progress;
                self.round_rect(
                    rect(
                        bounds.right - track_w - self.px(2.0),
                        thumb_top,
                        bounds.right - self.px(2.0),
                        thumb_top + thumb_h,
                    ),
                    track_w * 0.5,
                    fade(color(255, 255, 255), 0.34 * bar_alpha),
                    fade(color(0, 0, 0), 0.0),
                    0.0,
                );
            }
        }

        unsafe {
            self.target.PopAxisAlignedClip();
        }
        Ok(())
    }

    pub(super) fn draw_rail_icon(
        &self,
        item: RailItem,
        view_mode: ViewMode,
        bounds: D2D_RECT_F,
        foreground: D2D1_COLOR_F,
        icon_scale: f32,
    ) {
        let center_x = (bounds.left + bounds.right) * 0.5;
        let center_y = (bounds.top + bounds.bottom) * 0.5;

        // Win10 crisp white circular user avatar badge (matches Images 2, 4, 6).
        if item == RailItem::Account {
            let r = self.px(11.0) * icon_scale.clamp(0.88, 1.05);
            self.fill_ellipse(center_x, center_y, r, r, fade(color(240, 240, 240), 0.96));
            self.fill_ellipse(
                center_x,
                center_y - r * 0.24,
                r * 0.30,
                r * 0.30,
                color(0x55, 0x55, 0x55),
            );
            self.fill_ellipse(
                center_x,
                center_y + r * 0.42,
                r * 0.52,
                r * 0.30,
                color(0x55, 0x55, 0x55),
            );
            return;
        }

        if self.text.icon_font_available() {
            let glyph = match item {
                RailItem::ViewToggle => {
                    if view_mode == ViewMode::Tiles {
                        "\u{E700}"
                    } else {
                        "\u{E71D}"
                    }
                }
                RailItem::Account => "\u{E77B}",
                RailItem::Explorer => "\u{EC50}",
                RailItem::Documents => "\u{E8A5}",
                RailItem::Downloads => "\u{E896}",
                RailItem::Music => "\u{E8D6}",
                RailItem::Pictures => "\u{EB9F}",
                RailItem::Videos => "\u{E714}",
                RailItem::Network => "\u{E774}",
                RailItem::PersonalFolder => "\u{E8B7}",
                RailItem::Settings => "\u{E713}",
                RailItem::Power => "\u{E7E8}",
            };
            let side = self.px(20.0);
            if self
                .text_center(
                    glyph,
                    TextSpec::icon(15.5, WEIGHT_NORMAL),
                    foreground,
                    rect(
                        center_x - side * 0.5,
                        center_y - side * 0.5,
                        center_x + side * 0.5,
                        center_y + side * 0.5,
                    ),
                )
                .is_ok()
            {
                return;
            }
        }
        let scale = icon_scale.clamp(0.85, 1.05);
        let stroke = self.px(1.3).max(1.0);
        match item {
            RailItem::ViewToggle => {
                let half = self.px(8.0) * scale;
                for offset in [-5.0_f32, 0.0, 5.0] {
                    let y = center_y + self.px(offset) * scale;
                    self.line(center_x - half, y, center_x + half, y, foreground, stroke);
                }
            }
            RailItem::Settings => {
                self.ellipse_outline(
                    center_x,
                    center_y,
                    self.px(6.5) * scale,
                    self.px(6.5) * scale,
                    foreground,
                    stroke,
                );
                self.ellipse_outline(
                    center_x,
                    center_y,
                    self.px(2.4) * scale,
                    self.px(2.4) * scale,
                    foreground,
                    stroke,
                );
            }
            RailItem::Power => {
                self.ellipse_outline(
                    center_x,
                    center_y + self.px(1.0),
                    self.px(7.0) * scale,
                    self.px(7.0) * scale,
                    foreground,
                    stroke,
                );
                self.line(
                    center_x,
                    center_y - self.px(8.0),
                    center_x,
                    center_y - self.px(1.0),
                    foreground,
                    stroke,
                );
            }
            _ => {
                let s = self.px(6.0) * scale;
                self.round_rect(
                    rect(center_x - s, center_y - s, center_x + s, center_y + s),
                    self.px(1.5),
                    fade(foreground, 0.0),
                    foreground,
                    stroke,
                );
            }
        }
    }

    pub(super) fn draw_nav_panel_animated(
        &self,
        model: &RenderModel<'_>,
        panel: NavPanel,
        opacity: f32,
        offset_y: f32,
    ) -> Result<(), String> {
        let Some(raw_bounds) = model.geometry.nav_panel_rect(panel) else {
            return Ok(());
        };
        let bounds = rect_from_win(raw_bounds);
        let clip_left = if matches!(panel, NavPanel::Power | NavPanel::Account) {
            0.0
        } else {
            model.geometry.rail_layout.collapsed_bounds.right as f32
        };
        let clip = rect(
            clip_left,
            0.0,
            model.width as f32,
            model
                .geometry
                .work_area_bottom
                .clamp(0, model.height as i32) as f32,
        );
        if clip.right <= clip.left || clip.bottom <= clip.top {
            return Ok(());
        }
        unsafe {
            self.target
                .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let moved = offset_y.abs() > 0.01;
        let mut previous = Matrix3x2::identity();
        if moved {
            unsafe {
                self.target.GetTransform(&mut previous);
            }
            let shift = Matrix3x2::translation(0.0, offset_y);
            let combined = shift * previous;
            unsafe {
                self.target.SetTransform(&combined);
            }
        }
        let result = self.with_opacity(opacity, || self.draw_nav_panel(model, panel, bounds));
        if moved {
            unsafe {
                self.target.SetTransform(&previous);
            }
        }
        unsafe {
            self.target.PopAxisAlignedClip();
        }
        result
    }

    pub(super) fn draw_nav_panel(
        &self,
        model: &RenderModel<'_>,
        panel: NavPanel,
        bounds: D2D_RECT_F,
    ) -> Result<(), String> {
        if panel == NavPanel::Search {
            return self.draw_system_search_panel(model, bounds);
        }
        // Win10 matte dark sharp-edged flyout surface (matches Images 5 & 6).
        let radius = self.px(1.5);
        self.draw_menu_shadow(bounds, radius, self.scale);
        self.round_rect(
            bounds,
            radius,
            fade(WIN10_FLYOUT_BG, 0.97),
            WIN10_FLYOUT_BORDER,
            self.px(1.0).max(1.0),
        );

        let Some(raw_content) = model.geometry.nav_panel_content_viewport(panel) else {
            return Ok(());
        };
        let content = rect_from_win(raw_content);
        match panel {
            NavPanel::Power => self.draw_power_panel(model, content),
            NavPanel::Account => self.draw_account_panel(model, content),
            NavPanel::Search | NavPanel::Closed => Ok(()),
        }
    }

    pub(super) fn draw_panel_focus_ring(&self, bounds: D2D_RECT_F) {
        let width = self.px(NAV_FOCUS_RING_DIP).max(1.0);
        let inset = width * 0.5;
        self.round_rect(
            rect(
                bounds.left + inset,
                bounds.top + inset,
                bounds.right - inset,
                bounds.bottom - inset,
            ),
            0.0,
            fade(NAV_FOCUS, 0.0),
            NAV_FOCUS,
            width,
        );
    }

    pub(super) fn draw_power_panel(
        &self,
        model: &RenderModel<'_>,
        _content: D2D_RECT_F,
    ) -> Result<(), String> {
        for (index, command) in PowerCommand::ALL.into_iter().enumerate() {
            let Some(raw_row) = model.geometry.power_menu.row(index) else {
                continue;
            };
            let row_bounds = rect_from_win(raw_row);
            let hovered = model.hovered_power_row == Some(index);
            let pressed = model.pressed_power_row == Some(index);
            let focused = model.keyboard_focus_visible
                && model.shell_focus_target == ShellFocusTarget::PowerRow(index);
            let background = if pressed {
                WIN10_FLYOUT_PRESSED
            } else if hovered || focused {
                WIN10_FLYOUT_HOVER
            } else {
                WIN10_FLYOUT_BG
            };
            if pressed || hovered || focused {
                self.fill_rect(
                    rect(
                        row_bounds.left + self.px(1.0),
                        row_bounds.top + self.px(1.0),
                        row_bounds.right - self.px(1.0),
                        row_bounds.bottom - self.px(1.0),
                    ),
                    background,
                );
            }
            let foreground = color(255, 255, 255);
            let side = self.px(18.0);
            let icon = rect(
                row_bounds.left + self.px(14.0),
                (row_bounds.top + row_bounds.bottom - side) * 0.5,
                row_bounds.left + self.px(14.0) + side,
                (row_bounds.top + row_bounds.bottom + side) * 0.5,
            );
            let glyph = match command {
                PowerCommand::Sleep => "\u{E708}",
                PowerCommand::Hibernate => "\u{E823}",
                PowerCommand::Shutdown => "\u{E7E8}",
                PowerCommand::Restart => "\u{E777}",
            };
            if !self.text.icon_font_available()
                || self
                    .text_center(glyph, TextSpec::icon(14.5, WEIGHT_NORMAL), foreground, icon)
                    .is_err()
            {
                self.draw_power_command_icon(command, icon, foreground, background);
            }
            self.text_left(
                command.label(),
                BODY,
                foreground,
                rect(
                    icon.right + self.px(14.0),
                    row_bounds.top,
                    row_bounds.right - self.px(12.0),
                    row_bounds.bottom,
                ),
            )?;
            if focused {
                self.draw_panel_focus_ring(row_bounds);
            }
        }
        Ok(())
    }

    pub(super) fn draw_account_panel(
        &self,
        model: &RenderModel<'_>,
        _content: D2D_RECT_F,
    ) -> Result<(), String> {
        for (index, command) in bicktop_core::AccountCommand::ALL.into_iter().enumerate() {
            let Some(raw_row) = model.geometry.account_menu.row(index) else {
                continue;
            };
            let row_bounds = rect_from_win(raw_row);
            let hovered = model.hovered_account_row == Some(index);
            let pressed = model.pressed_account_row == Some(index);
            let focused = model.keyboard_focus_visible
                && model.shell_focus_target == ShellFocusTarget::AccountRow(index);
            let background = if pressed {
                WIN10_FLYOUT_PRESSED
            } else if hovered || focused {
                WIN10_FLYOUT_HOVER
            } else {
                WIN10_FLYOUT_BG
            };
            if pressed || hovered || focused {
                self.fill_rect(
                    rect(
                        row_bounds.left + self.px(1.0),
                        row_bounds.top + self.px(1.0),
                        row_bounds.right - self.px(1.0),
                        row_bounds.bottom - self.px(1.0),
                    ),
                    background,
                );
            }
            let foreground = color(255, 255, 255);
            let side = self.px(18.0);
            let icon = rect(
                row_bounds.left + self.px(14.0),
                (row_bounds.top + row_bounds.bottom - side) * 0.5,
                row_bounds.left + self.px(14.0) + side,
                (row_bounds.top + row_bounds.bottom + side) * 0.5,
            );
            let glyph = match command {
                bicktop_core::AccountCommand::ChangeAccountSettings => "\u{E77B}",
                bicktop_core::AccountCommand::Lock => "\u{E72E}",
                bicktop_core::AccountCommand::SignOut => "\u{F3B1}",
            };
            if !self.text.icon_font_available()
                || self
                    .text_center(glyph, TextSpec::icon(14.5, WEIGHT_NORMAL), foreground, icon)
                    .is_err()
            {
                let cx = (icon.left + icon.right) * 0.5;
                let cy = (icon.top + icon.bottom) * 0.5;
                self.ellipse_outline(cx, cy, self.px(5.5), self.px(5.5), foreground, self.px(1.2));
            }
            self.text_left(
                command.label(),
                BODY,
                foreground,
                rect(
                    icon.right + self.px(14.0),
                    row_bounds.top,
                    row_bounds.right - self.px(12.0),
                    row_bounds.bottom,
                ),
            )?;
            if focused {
                self.draw_panel_focus_ring(row_bounds);
            }
        }
        Ok(())
    }
}
