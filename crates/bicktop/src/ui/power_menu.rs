//! Pure geometry for Win10-style Power and Account flyout menus.

use bicktop_core::{AccountCommand, NAV_POWER_ROW_DIP, PowerCommand};
use windows::Win32::Foundation::RECT;

pub const WIN10_FLYOUT_WIDTH_DIP: f32 = bicktop_core::NAV_RAIL_EXPANDED_WIDTH_DIP;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyoutMenuGeometry {
    pub panel: RECT,
    pub button: RECT,
    pub row_height: i32,
    pub row_count: usize,
}

impl FlyoutMenuGeometry {
    #[must_use]
    pub fn new(
        panel_left: i32,
        window_right: i32,
        button: RECT,
        row_count: usize,
        scale: f32,
    ) -> Self {
        let scale = scale.max(0.75);
        let row_height = (NAV_POWER_ROW_DIP * scale).round().max(1.0) as i32;
        let width = (WIN10_FLYOUT_WIDTH_DIP * scale).round().max(1.0) as i32;
        let panel_left = panel_left.max(0);
        let panel_right = panel_left
            .saturating_add(width)
            .min(window_right.max(panel_left))
            .max(panel_left);
        let height = row_height.saturating_mul(row_count as i32);
        let panel_bottom = button.top.max(0);
        let panel_top = panel_bottom.saturating_sub(height).max(0);
        Self {
            panel: RECT {
                left: panel_left,
                top: panel_top,
                right: panel_right,
                bottom: panel_bottom,
            },
            button,
            row_height,
            row_count,
        }
    }

    #[must_use]
    pub fn row(&self, index: usize) -> Option<RECT> {
        if index >= self.row_count {
            return None;
        }
        let top = self
            .panel
            .top
            .saturating_add(self.row_height.saturating_mul(index as i32));
        Some(RECT {
            left: self.panel.left,
            top,
            right: self.panel.right,
            bottom: top.saturating_add(self.row_height).min(self.panel.bottom),
        })
    }

    #[must_use]
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.row_count).find(|index| {
            self.row(*index)
                .is_some_and(|rect| point_in_rect(rect, x, y))
        })
    }

    #[cfg(test)]
    #[must_use]
    pub const fn is_above_button(&self) -> bool {
        self.panel.bottom <= self.button.top
    }
}

pub type PowerMenuGeometry = FlyoutMenuGeometry;
pub type AccountMenuGeometry = FlyoutMenuGeometry;

#[must_use]
pub fn power_menu_geometry(window_right: i32, button: RECT, scale: f32) -> PowerMenuGeometry {
    FlyoutMenuGeometry::new(0, window_right, button, PowerCommand::ALL.len(), scale)
}

#[must_use]
pub fn account_menu_geometry(window_right: i32, button: RECT, scale: f32) -> AccountMenuGeometry {
    FlyoutMenuGeometry::new(0, window_right, button, AccountCommand::ALL.len(), scale)
}

const fn point_in_rect(rect: RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_and_account_menus_are_flush_left_above_buttons() {
        let power_btn = RECT {
            left: 0,
            top: 752,
            right: 48,
            bottom: 800,
        };
        let menu = power_menu_geometry(1280, power_btn, 1.0);
        assert!(menu.is_above_button());
        assert_eq!(menu.panel.left, 0);
        assert_eq!(menu.panel.bottom, 752);
        assert_eq!(menu.panel.right - menu.panel.left, 220);
        assert_eq!(menu.row_count, 4);
        assert_eq!(menu.row_at(80, 600), Some(0));
        assert_eq!(menu.row_at(80, 640), Some(1));
        assert_eq!(menu.row_at(80, 680), Some(2));
        assert_eq!(menu.row_at(80, 720), Some(3));
        assert_eq!(menu.row_at(80, 760), None);

        let acct_btn = RECT {
            left: 0,
            top: 608,
            right: 48,
            bottom: 656,
        };
        let acct = account_menu_geometry(1280, acct_btn, 1.0);
        assert!(acct.is_above_button());
        assert_eq!(acct.row_count, 3);
    }
}
