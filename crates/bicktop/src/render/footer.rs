use super::*;

impl Painter<'_> {
    pub(super) fn draw_footer(
        &self,
        model: &RenderModel<'_>,
        left_right: f32,
    ) -> Result<(), String> {
        if model.status_text.trim().is_empty() {
            return Ok(());
        }
        let padding = self.px(22.0);
        let left = (model.geometry.grid.viewport_left + padding)
            .min((left_right - padding - self.px(1.0)).max(0.0));
        let right = (left_right - padding).max(left + self.px(1.0));
        let toast_height = self.px(36.0);
        let settle_offset = (1.0 - model.status_opacity.clamp(0.0, 1.0)) * self.px(6.0);
        let bottom =
            (model.height as f32 - self.px(14.0) + settle_offset).max(toast_height + self.px(4.0));
        let top = bottom - toast_height;
        let bounds = rect(left, top, right, bottom);
        let fill = fade(color(48, 20, 26), 0.97 * model.status_opacity);
        let outline = fade(ERROR, 0.72 * model.status_opacity);
        self.round_rect(bounds, self.px(6.0), fill, outline, self.px(1.0));
        let accent_left = left + self.px(8.0);
        self.round_rect(
            rect(
                accent_left,
                top + self.px(7.0),
                accent_left + self.px(3.0),
                bottom - self.px(7.0),
            ),
            self.px(1.5),
            fade(ERROR, model.status_opacity),
            fade(ERROR, 0.0),
            0.0,
        );
        self.text_left(
            &model.status_text,
            SMALL,
            fade(color(255, 214, 218), model.status_opacity),
            rect(
                accent_left + self.px(10.0),
                top,
                right - self.px(12.0),
                bottom,
            ),
        )
    }

    pub(super) fn draw_power_command_icon(
        &self,
        command: PowerCommand,
        bounds: D2D_RECT_F,
        foreground: D2D1_COLOR_F,
        background: D2D1_COLOR_F,
    ) {
        let center_x = (bounds.left + bounds.right) * 0.5;
        let center_y = (bounds.top + bounds.bottom) * 0.5;
        let stroke = self.px(1.2).max(1.0);
        let strong_stroke = self.px(1.6).max(1.0);
        match command {
            PowerCommand::Sleep => {
                self.fill_ellipse(
                    center_x - self.px(1.0),
                    center_y,
                    self.px(5.4),
                    self.px(5.4),
                    foreground,
                );
                self.fill_ellipse(
                    center_x + self.px(2.1),
                    center_y - self.px(1.3),
                    self.px(5.3),
                    self.px(5.3),
                    background,
                );
            }
            PowerCommand::Hibernate => {
                // Win10 clock icon for Hibernate
                let radius = self.px(5.7);
                self.ellipse_outline(center_x, center_y, radius, radius, foreground, stroke);
                self.line(
                    center_x,
                    center_y,
                    center_x,
                    center_y - self.px(3.4),
                    foreground,
                    strong_stroke,
                );
                self.line(
                    center_x,
                    center_y,
                    center_x + self.px(2.8),
                    center_y + self.px(1.2),
                    foreground,
                    strong_stroke,
                );
            }
            PowerCommand::Shutdown => {
                let radius = self.px(5.7);
                let ring_center_y = center_y + self.px(0.9);
                self.ellipse_outline(center_x, ring_center_y, radius, radius, foreground, stroke);
                let gap = self.px(5.0).max(3.0);
                self.fill_rect(
                    rect(
                        center_x - gap * 0.5,
                        ring_center_y - radius - stroke,
                        center_x + gap * 0.5,
                        ring_center_y - self.px(1.5),
                    ),
                    background,
                );
                self.line(
                    center_x,
                    ring_center_y - radius - self.px(0.5),
                    center_x,
                    ring_center_y + self.px(0.5),
                    foreground,
                    strong_stroke,
                );
            }
            PowerCommand::Restart => {
                self.ellipse_outline(
                    center_x,
                    center_y,
                    self.px(5.3),
                    self.px(5.3),
                    foreground,
                    stroke,
                );
                let tip_x = center_x + self.px(5.6);
                let tip_y = center_y - self.px(5.4);
                self.line(
                    tip_x,
                    tip_y,
                    tip_x - self.px(3.7),
                    tip_y,
                    foreground,
                    strong_stroke,
                );
                self.line(
                    tip_x,
                    tip_y,
                    tip_x,
                    tip_y + self.px(3.7),
                    foreground,
                    strong_stroke,
                );
            }
        }
    }
}
