//! Pure shell navigation, rail geometry, search-input, power, and account policy.

use crate::run_mode::LeftRailConfig;
use crate::tile_board::TileSourceKind;
use crate::tile_style::{NAV_BUTTON_SIZE_DIP, NAV_RAIL_WIDTH_DIP};

pub const NAV_RAIL_EXPANDED_WIDTH_DIP: f32 = 220.0;
pub const START_APP_TREE_WIDTH_DIP: f32 = 252.0;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ViewMode {
    #[default]
    Tiles,
    List,
}

impl ViewMode {
    pub const ALL: [Self; 2] = [Self::Tiles, Self::List];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tiles => "磁贴视图",
            Self::List => "列表视图",
        }
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Tiles => "tiles",
            Self::List => "list",
        }
    }
}

/// Left rail actions matching Win10 Start Menu order.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RailItem {
    ViewToggle,
    Account,
    Explorer,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Network,
    PersonalFolder,
    Settings,
    Power,
}

impl RailItem {
    pub const ALL: [Self; 12] = [
        Self::ViewToggle,
        Self::Account,
        Self::Explorer,
        Self::Documents,
        Self::Downloads,
        Self::Music,
        Self::Pictures,
        Self::Videos,
        Self::Network,
        Self::PersonalFolder,
        Self::Settings,
        Self::Power,
    ];

    /// Ordered visible items according to the user's `LeftRailConfig`.
    #[must_use]
    pub fn visible_items(cfg: &LeftRailConfig) -> Vec<Self> {
        let mut out = Vec::with_capacity(12);
        out.push(Self::ViewToggle);
        if cfg.show_account {
            out.push(Self::Account);
        }
        if cfg.show_explorer {
            out.push(Self::Explorer);
        }
        if cfg.show_documents {
            out.push(Self::Documents);
        }
        if cfg.show_downloads {
            out.push(Self::Downloads);
        }
        if cfg.show_music {
            out.push(Self::Music);
        }
        if cfg.show_pictures {
            out.push(Self::Pictures);
        }
        if cfg.show_videos {
            out.push(Self::Videos);
        }
        if cfg.show_network {
            out.push(Self::Network);
        }
        if cfg.show_personal_folder {
            out.push(Self::PersonalFolder);
        }
        if cfg.show_settings {
            out.push(Self::Settings);
        }
        out.push(Self::Power);
        out
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ViewToggle => "开始",
            Self::Account => "账户",
            Self::Explorer => "文件资源管理器",
            Self::Documents => "文档",
            Self::Downloads => "下载",
            Self::Music => "音乐",
            Self::Pictures => "图片",
            Self::Videos => "视频",
            Self::Network => "网络",
            Self::PersonalFolder => "个人文件夹",
            Self::Settings => "设置",
            Self::Power => "电源",
        }
    }

    #[must_use]
    pub fn label_for(self, view_mode: ViewMode, user_name: &str) -> String {
        match self {
            Self::ViewToggle => match view_mode {
                ViewMode::Tiles => "列表视图".to_owned(),
                ViewMode::List => "磁贴视图".to_owned(),
            },
            Self::Account => {
                let trimmed = user_name.trim();
                if trimmed.is_empty() {
                    "账户".to_owned()
                } else {
                    trimmed.to_owned()
                }
            }
            other => other.label().to_owned(),
        }
    }

    #[must_use]
    pub const fn is_top(self) -> bool {
        matches!(self, Self::ViewToggle)
    }

    #[must_use]
    pub const fn view_mode(self) -> Option<ViewMode> {
        let _ = self;
        None
    }
}

/// Rectangle in window DIPs relative to the main window's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailRect {
    pub x_dip: f32,
    pub y_dip: f32,
    pub width_dip: f32,
    pub height_dip: f32,
}

/// Computes all visible rail button rects for the given `LeftRailConfig`,
/// window height, and animated rail width.
#[must_use]
pub fn rail_item_rects_for_config(
    cfg: &LeftRailConfig,
    window_height_dip: f32,
    rail_width_dip: f32,
) -> Vec<(RailItem, RailRect)> {
    let height = window_height_dip.max(0.0);
    let width = rail_width_dip.max(NAV_RAIL_WIDTH_DIP);
    let visible = RailItem::visible_items(cfg);
    let bottom_items: Vec<RailItem> = visible.iter().copied().filter(|i| !i.is_top()).collect();
    let bottom_count = bottom_items.len();

    let mut out = Vec::with_capacity(visible.len());
    out.push((
        RailItem::ViewToggle,
        RailRect {
            x_dip: 0.0,
            y_dip: 0.0,
            width_dip: width,
            height_dip: NAV_BUTTON_SIZE_DIP,
        },
    ));
    for (idx, item) in bottom_items.into_iter().enumerate() {
        let from_bottom = bottom_count - idx;
        let y_dip = (height - from_bottom as f32 * NAV_BUTTON_SIZE_DIP).max(NAV_BUTTON_SIZE_DIP);
        out.push((
            item,
            RailRect {
                x_dip: 0.0,
                y_dip,
                width_dip: width,
                height_dip: NAV_BUTTON_SIZE_DIP,
            },
        ));
    }
    out
}

/// Shared rail geometry using the default `LeftRailConfig` and collapsed width.
#[must_use]
pub fn rail_item_rect(item: RailItem, window_height_dip: f32) -> RailRect {
    rail_item_rects_for_config(
        &LeftRailConfig::default(),
        window_height_dip,
        NAV_RAIL_WIDTH_DIP,
    )
    .into_iter()
    .find_map(|(k, r)| (k == item).then_some(r))
    .unwrap_or(RailRect {
        x_dip: 0.0,
        y_dip: 0.0,
        width_dip: NAV_RAIL_WIDTH_DIP,
        height_dip: NAV_BUTTON_SIZE_DIP,
    })
}

/// The one-level shell opens folder targets in Windows Explorer and lets the
/// shell resolve applications/files through their normal default verb.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TileDefaultAction {
    OpenInExplorer,
    OpenWithShell,
}

#[must_use]
pub const fn default_action_for_kind(kind: TileSourceKind) -> TileDefaultAction {
    match kind {
        TileSourceKind::Folder | TileSourceKind::TileFolder => TileDefaultAction::OpenInExplorer,
        TileSourceKind::Application | TileSourceKind::File => TileDefaultAction::OpenWithShell,
    }
}

/// UTF-16 search input state. The pending high surrogate is independent from
/// rename state so focus changes cannot corrupt either field.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SearchInputState {
    query: String,
    pending_high_surrogate: Option<u16>,
}

impl SearchInputState {
    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub const fn pending_high_surrogate(&self) -> Option<u16> {
        self.pending_high_surrogate
    }

    pub fn clear(&mut self) -> bool {
        let changed = !self.query.is_empty() || self.pending_high_surrogate.is_some();
        self.query.clear();
        self.pending_high_surrogate = None;
        changed
    }

    /// Accepts one `WM_CHAR` UTF-16 code unit.
    pub fn push_utf16(&mut self, unit: u16) -> bool {
        if (0xD800..=0xDBFF).contains(&unit) {
            self.pending_high_surrogate = Some(unit);
            return false;
        }
        if (0xDC00..=0xDFFF).contains(&unit) {
            let Some(high) = self.pending_high_surrogate.take() else {
                return false;
            };
            let scalar = 0x1_0000 + ((u32::from(high) - 0xD800) << 10) + (u32::from(unit) - 0xDC00);
            if let Some(character) = char::from_u32(scalar) {
                self.query.push(character);
                return true;
            }
            return false;
        }
        self.pending_high_surrogate = None;
        if let Some(character) = char::from_u32(u32::from(unit)) {
            self.query.push(character);
            true
        } else {
            false
        }
    }

    /// Handles Backspace, including an unpaired UTF-16 high surrogate.
    pub fn backspace(&mut self) -> bool {
        if self.pending_high_surrogate.take().is_some() {
            return true;
        }
        self.query.pop().is_some()
    }

    pub fn set_query(&mut self, query: impl Into<String>) -> bool {
        let query = query.into();
        self.pending_high_surrogate = None;
        if self.query == query {
            return false;
        }
        self.query = query;
        true
    }
}

/// Moves a selected search result with wrapping Win10-style Up/Down behavior.
#[must_use]
pub fn move_search_selection(
    selected: Option<usize>,
    result_count: usize,
    move_down: bool,
) -> Option<usize> {
    if result_count == 0 {
        return None;
    }
    let current = selected.filter(|index| *index < result_count);
    Some(if move_down {
        current.map_or(0, |index| (index + 1) % result_count)
    } else {
        current.map_or(result_count - 1, |index| {
            if index == 0 {
                result_count - 1
            } else {
                index - 1
            }
        })
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PowerCommand {
    Sleep,
    Hibernate,
    Shutdown,
    Restart,
}

impl PowerCommand {
    pub const ALL: [Self; 4] = [Self::Sleep, Self::Hibernate, Self::Shutdown, Self::Restart];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sleep => "睡眠",
            Self::Hibernate => "休眠",
            Self::Shutdown => "关机",
            Self::Restart => "重启",
        }
    }

    #[must_use]
    pub const fn action_name(self) -> &'static str {
        match self {
            Self::Sleep => "sleep",
            Self::Hibernate => "hibernate",
            Self::Shutdown => "shutdown",
            Self::Restart => "restart",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountCommand {
    ChangeAccountSettings,
    Lock,
    SignOut,
}

impl AccountCommand {
    pub const ALL: [Self; 3] = [Self::ChangeAccountSettings, Self::Lock, Self::SignOut];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ChangeAccountSettings => "更改帐户设置",
            Self::Lock => "锁定",
            Self::SignOut => "注销",
        }
    }

    #[must_use]
    pub const fn action_name(self) -> &'static str {
        match self {
            Self::ChangeAccountSettings => "account-settings",
            Self::Lock => "lock",
            Self::SignOut => "sign-out",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PowerDispatch {
    Execute(PowerCommand),
    SuppressedForTests(PowerCommand),
}

/// Separates command selection from Win32 execution so tests can verify the
/// mapping without ever suspending, shutting down, or rebooting the machine.
#[must_use]
pub fn select_power_command(command: PowerCommand, execute_enabled: bool) -> PowerDispatch {
    if execute_enabled {
        PowerDispatch::Execute(command)
    } else {
        PowerDispatch::SuppressedForTests(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rail_shows_single_top_toggle_and_win10_bottom_items() {
        let cfg = LeftRailConfig::default();
        let items = RailItem::visible_items(&cfg);
        assert_eq!(
            items,
            vec![
                RailItem::ViewToggle,
                RailItem::Account,
                RailItem::Downloads,
                RailItem::Settings,
                RailItem::Power,
            ]
        );
        assert!(RailItem::ViewToggle.is_top());
        assert!(!RailItem::Power.is_top());
        assert_eq!(
            RailItem::ViewToggle.label_for(ViewMode::Tiles, "Tester"),
            "列表视图"
        );
        assert_eq!(
            RailItem::ViewToggle.label_for(ViewMode::List, "Tester"),
            "磁贴视图"
        );
        assert_eq!(
            RailItem::Account.label_for(ViewMode::Tiles, "Tester"),
            "Tester"
        );
    }

    #[test]
    fn rail_bottom_items_sit_at_the_bottom_in_visual_order() {
        let height = 720.0;
        let account = rail_item_rect(RailItem::Account, height);
        let downloads = rail_item_rect(RailItem::Downloads, height);
        let settings = rail_item_rect(RailItem::Settings, height);
        let power = rail_item_rect(RailItem::Power, height);
        assert_eq!(account.y_dip, height - 192.0);
        assert_eq!(downloads.y_dip, height - 144.0);
        assert_eq!(settings.y_dip, height - 96.0);
        assert_eq!(power.y_dip, height - 48.0);
        assert!(account.y_dip < downloads.y_dip);
        assert!(downloads.y_dip < settings.y_dip);
        assert!(settings.y_dip < power.y_dip);
    }

    #[test]
    fn power_and_account_commands_match_win10_labels() {
        assert_eq!(
            select_power_command(PowerCommand::Sleep, false),
            PowerDispatch::SuppressedForTests(PowerCommand::Sleep)
        );
        assert_eq!(
            select_power_command(PowerCommand::Restart, true),
            PowerDispatch::Execute(PowerCommand::Restart)
        );
        assert_eq!(
            PowerCommand::ALL.map(PowerCommand::label),
            ["睡眠", "休眠", "关机", "重启"]
        );
        assert_eq!(
            AccountCommand::ALL.map(AccountCommand::label),
            ["更改帐户设置", "锁定", "注销"]
        );
    }

    #[test]
    fn default_actions_open_only_folders_in_explorer() {
        assert_eq!(
            default_action_for_kind(TileSourceKind::Folder),
            TileDefaultAction::OpenInExplorer
        );
        assert_eq!(
            default_action_for_kind(TileSourceKind::Application),
            TileDefaultAction::OpenWithShell
        );
        assert_eq!(
            default_action_for_kind(TileSourceKind::File),
            TileDefaultAction::OpenWithShell
        );
    }

    #[test]
    fn search_input_handles_surrogate_pairs_and_backspace() {
        let mut input = SearchInputState::default();
        assert!(!input.push_utf16(0xD83D));
        assert!(input.push_utf16(0xDE00));
        assert_eq!(input.query(), "😀");
        assert!(input.backspace());
        assert_eq!(input.query(), "");
        assert!(!input.push_utf16(0xD83D));
        assert!(input.backspace());
        assert_eq!(input.pending_high_surrogate(), None);
        assert!(input.set_query("文件"));
        assert_eq!(input.query(), "文件");
    }

    #[test]
    fn search_selection_wraps_and_handles_empty_results() {
        assert_eq!(move_search_selection(None, 0, true), None);
        assert_eq!(move_search_selection(None, 3, true), Some(0));
        assert_eq!(move_search_selection(Some(2), 3, true), Some(0));
        assert_eq!(move_search_selection(Some(0), 3, false), Some(2));
        assert_eq!(move_search_selection(Some(9), 3, false), Some(2));
    }
}
