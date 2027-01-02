//! Win10-style left rail geometry shared by painting, hit-testing, and tests.

use bicktop_core::{LeftRailConfig, NAV_RAIL_WIDTH_DIP, RailItem, rail_item_rects_for_config};
use windows::Win32::Foundation::RECT;

#[derive(Clone, Debug, PartialEq)]
pub struct RailLayout {
    pub collapsed_bounds: RECT,
    pub bounds: RECT,
    buttons: Vec<(RailItem, RECT)>,
}

impl RailLayout {
    #[must_use]
    pub fn compute_with_config(
        width: i32,
        height: i32,
        scale: f32,
        cfg: &LeftRailConfig,
        rail_width_dip: f32,
    ) -> Self {
        let scale = scale.max(0.75);
        let width = width.max(1);
        let height = height.max(1);
        let collapsed_w = ((NAV_RAIL_WIDTH_DIP * scale).round().max(1.0) as i32).min(width);
        let anim_w = ((rail_width_dip.max(NAV_RAIL_WIDTH_DIP) * scale)
            .round()
            .max(1.0) as i32)
            .min(width);
        let collapsed_bounds = RECT {
            left: 0,
            top: 0,
            right: collapsed_w,
            bottom: height,
        };
        let bounds = RECT {
            left: 0,
            top: 0,
            right: anim_w,
            bottom: height,
        };
        let raw_items = rail_item_rects_for_config(cfg, height as f32 / scale, rail_width_dip);
        let mut buttons = Vec::with_capacity(raw_items.len());
        for (item, rect) in raw_items {
            let left = (rect.x_dip * scale).round() as i32;
            let top = (rect.y_dip * scale).round() as i32;
            let right = ((rect.x_dip + rect.width_dip) * scale).round() as i32;
            let bottom = ((rect.y_dip + rect.height_dip) * scale).round() as i32;
            buttons.push((
                item,
                RECT {
                    left: left.clamp(0, width),
                    top: top.clamp(0, height),
                    right: right.clamp(left.clamp(0, width), anim_w),
                    bottom: bottom.clamp(top.clamp(0, height), height),
                },
            ));
        }
        Self {
            collapsed_bounds,
            bounds,
            buttons,
        }
    }

    pub fn items(&self) -> impl Iterator<Item = (RailItem, RECT)> + '_ {
        self.buttons.iter().copied()
    }

    #[must_use]
    pub fn item_rect(&self, item: RailItem) -> RECT {
        self.buttons
            .iter()
            .find_map(|(k, r)| (*k == item).then_some(*r))
            .unwrap_or_default()
    }

    #[must_use]
    pub fn item_at(&self, x: i32, y: i32) -> Option<RailItem> {
        self.buttons
            .iter()
            .find_map(|(item, rect)| point_in_rect(*rect, x, y).then_some(*item))
    }

    #[must_use]
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        point_in_rect(self.bounds, x, y)
    }

    #[must_use]
    pub const fn collapsed_contains(&self, x: i32, y: i32) -> bool {
        point_in_rect(self.collapsed_bounds, x, y)
    }
}

#[must_use]
pub fn accent_bar(bounds: RECT, scale: f32) -> RECT {
    let bar_width = (2.0 * scale).round().max(1.0) as i32;
    let vertical_inset = (7.0 * scale).round() as i32;
    RECT {
        left: bounds.left,
        top: bounds.top.saturating_add(vertical_inset),
        right: bounds.left.saturating_add(bar_width),
        bottom: bounds.bottom.saturating_sub(vertical_inset),
    }
}

const fn point_in_rect(rect: RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rail_shows_single_top_toggle_and_win10_bottom_items() {
        let cfg = LeftRailConfig::default();
        let layout = RailLayout::compute_with_config(1280, 800, 1.0, &cfg, 48.0);
        assert_eq!(layout.bounds.right, 48);
        assert_eq!(layout.item_at(24, 24), Some(RailItem::ViewToggle));
        assert_eq!(layout.item_at(24, 632), Some(RailItem::Account));
        assert_eq!(layout.item_at(24, 680), Some(RailItem::Downloads));
        assert_eq!(layout.item_at(24, 728), Some(RailItem::Settings));
        assert_eq!(layout.item_at(24, 776), Some(RailItem::Power));
    }

    #[test]
    fn expanded_rail_widens_hit_rects_while_keeping_collapsed_bounds() {
        let cfg = LeftRailConfig::default();
        let layout = RailLayout::compute_with_config(1280, 800, 1.0, &cfg, 220.0);
        assert_eq!(layout.collapsed_bounds.right, 48);
        assert_eq!(layout.bounds.right, 220);
        assert_eq!(layout.item_at(180, 776), Some(RailItem::Power));
        assert!(layout.contains(180, 400));
        assert!(!layout.collapsed_contains(180, 400));
    }
}
