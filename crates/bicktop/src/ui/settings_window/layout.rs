use bicktop_core::{
    AnimationRefreshMode, BackgroundEffect, BackgroundFit, BackgroundSource, ContextMenuScope,
    LIST_SORT_MODES, ListSortMode, RunMode, SETTINGS_BACKGROUND_COLOR_PRESETS,
    SETTINGS_COLOR_SWATCH_DIP, SETTINGS_NAV_WIDTH_DIP, SETTINGS_SWITCH_HEIGHT_DIP,
    SETTINGS_SWITCH_WIDTH_DIP, SETTINGS_THEME_COLOR_PRESETS, SETTINGS_TINT_COLOR_PRESETS, Settings,
    StartAnchor, StartAnimation, TaskbarAppearance, TaskbarStartColorMode, TaskbarStartStyle,
    TileRevealMode, TileSize, WindowShadowLevel,
};

const PAGE_MARGIN_DIP: f32 = 32.0;
const GROUP_GAP_DIP: f32 = 24.0;
const SUBSECTION_GAP_DIP: f32 = 12.0;
const ROW_GAP_DIP: f32 = 8.0;
const ROW_HEIGHT_DIP: f32 = 48.0;
const CONTROL_HEIGHT_DIP: f32 = 40.0;
const LABEL_HEIGHT_DIP: f32 = 20.0;
const DESCRIPTION_GAP_DIP: f32 = 4.0;
const DESCRIPTION_HEIGHT_DIP: f32 = 20.0;
const CONTROL_DESCRIPTION_GAP_DIP: f32 = 12.0;
const SECTION_HEIGHT_DIP: f32 = 24.0;
const SECTION_GAP_DIP: f32 = 8.0;
const VALUE_COLUMN_WIDTH_DIP: f32 = 64.0;
const CONTROL_VALUE_GAP_DIP: f32 = 16.0;
const PAGE_TITLE_TOP_DIP: f32 = 32.0;
const PAGE_TITLE_HEIGHT_DIP: f32 = 40.0;
const CONTENT_START_DIP: f32 = 96.0;

pub use pages::{SettingsPage, SettingsSectionId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DipRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl DipRect {
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    #[must_use]
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    #[must_use]
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColorPickerTarget {
    Theme,
    Tint,
    BackgroundSolid,
    TaskbarStart,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeftRailOption {
    StartAppList,
    Account,
    Settings,
    Explorer,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Network,
    PersonalFolder,
}

impl LeftRailOption {
    pub const ALL: [Self; 11] = [
        Self::StartAppList,
        Self::Account,
        Self::Settings,
        Self::Explorer,
        Self::Documents,
        Self::Downloads,
        Self::Music,
        Self::Pictures,
        Self::Videos,
        Self::Network,
        Self::PersonalFolder,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::StartAppList => "左侧应用列表",
            Self::Account => "用户账户",
            Self::Settings => "系统设置",
            Self::Explorer => "文件资源管理器",
            Self::Documents => "文档",
            Self::Downloads => "下载",
            Self::Music => "音乐",
            Self::Pictures => "图片",
            Self::Videos => "视频",
            Self::Network => "网络",
            Self::PersonalFolder => "个人文件夹",
        }
    }

    #[must_use]
    pub const fn get(self, cfg: &bicktop_core::LeftRailConfig) -> bool {
        match self {
            Self::StartAppList => cfg.show_start_app_list,
            Self::Account => cfg.show_account,
            Self::Settings => cfg.show_settings,
            Self::Explorer => cfg.show_explorer,
            Self::Documents => cfg.show_documents,
            Self::Downloads => cfg.show_downloads,
            Self::Music => cfg.show_music,
            Self::Pictures => cfg.show_pictures,
            Self::Videos => cfg.show_videos,
            Self::Network => cfg.show_network,
            Self::PersonalFolder => cfg.show_personal_folder,
        }
    }

    pub fn toggle(self, cfg: &mut bicktop_core::LeftRailConfig) {
        let slot = match self {
            Self::StartAppList => &mut cfg.show_start_app_list,
            Self::Account => &mut cfg.show_account,
            Self::Settings => &mut cfg.show_settings,
            Self::Explorer => &mut cfg.show_explorer,
            Self::Documents => &mut cfg.show_documents,
            Self::Downloads => &mut cfg.show_downloads,
            Self::Music => &mut cfg.show_music,
            Self::Pictures => &mut cfg.show_pictures,
            Self::Videos => &mut cfg.show_videos,
            Self::Network => &mut cfg.show_network,
            Self::PersonalFolder => &mut cfg.show_personal_folder,
        };
        *slot = !*slot;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsControlId {
    SearchBox,
    SearchResult(usize),
    Nav(SettingsPage),
    CornerSlider,
    PanelRadiusSlider,
    LiquidRadiusSlider,
    TransparencySlider,
    RefractionSlider,
    GlassDispersionSlider,
    GlassBevelSlider,
    GlassBlurSlider,
    GlassGlareSlider,
    TileTheme(bool),
    TileGlassTensionSwitch,
    TileDragAvoidanceSwitch,
    TileGlassRefractionSlider,
    TileGlassDispersionSlider,
    TileGlassBevelSlider,
    TileGlassBlurSlider,
    TileGlassGlareSlider,
    TileGlassTintOpacitySlider,
    SectionToggle(SettingsSectionId),
    BlurSlider,
    TintOpacitySlider,
    BrightnessSlider,
    BackgroundEffect(BackgroundEffect),
    WindowShadow(WindowShadowLevel),
    FollowSystemSwitch,
    AutoContrastSwitch,
    ShowTileLabelsSwitch,
    Swatch(usize),
    TintSwatch(usize),
    CustomColor(ColorPickerTarget),
    BackgroundSource(BackgroundSource),
    ChooseBackgroundImage,
    BackgroundFit(BackgroundFit),
    BackgroundSolidSwatch(usize),
    SyncPinnedStartSwitch,
    SyncPinnedStartNow,
    SyncUserStartMenu,
    ManualChooseStartItems,
    ResyncDesktop,
    ApplyBuiltinPreset(BackgroundEffect),
    PresetNameInput,
    SaveCurrentPreset,
    ApplyUserPreset(usize),
    DeleteUserPreset(usize),
    ConfigStorage(crate::config_dir::ConfigStorageLocation),
    ExportBackup,
    ImportBackup,
    ResetDefaults,
    TileScaleSlider,
    IconScaleSlider,
    TileGapSlider,
    GroupUnitsSlider,
    GroupGapSlider,
    TileOpacitySlider,
    DefaultTileSize(TileSize),
    SortMode(ListSortMode),
    SortDescendingSwitch,
    RunMode(RunMode),
    AnimationSpeedSlider,
    StartMotionSpeedSlider,
    TileRevealSpeedSlider,
    ViewSwitchSpeedSlider,
    UiMotionSpeedSlider,
    HoverRevealSlider,
    ReduceMotionSwitch,
    LaunchOnStartupSwitch,
    ContextMenuScope(ContextMenuScope),
    StartWinKeySwitch,
    LeftRailToggle(LeftRailOption),
    TaskbarStartButtonSwitch,
    TaskbarStartStyle(TaskbarStartStyle),
    TaskbarStartColorMode(TaskbarStartColorMode),
    TaskbarStartSwatch(usize),
    TaskbarAppearance(TaskbarAppearance),
    TileRevealMode(TileRevealMode),
    AnimationRefreshMode(AnimationRefreshMode),
    DeviceAdaptationSummary,
    HotkeyRecorder,
    StartFullscreenSwitch,
    StartWidthSlider,
    StartHeightSlider,
    StartAnchor(StartAnchor),
    StartAnimation(StartAnimation),
    PreviewAnimation,
    AutoCheckUpdatesSwitch,
    ShowChangelogAfterUpdateSwitch,
    ShowTutorialAfterUpdateSwitch,
    CheckForUpdates,
    OpenChangelog,
    OpenConfigDir,
    OpenLogsDir,
    OpenOnboarding,
    SidebarCheckUpdates,
    SidebarOnboarding,
    ToggleTrayIcon,
    Exit,
}

impl SettingsControlId {
    #[must_use]
    pub const fn is_slider(self) -> bool {
        matches!(
            self,
            Self::CornerSlider
                | Self::AnimationSpeedSlider
                | Self::StartMotionSpeedSlider
                | Self::TileRevealSpeedSlider
                | Self::ViewSwitchSpeedSlider
                | Self::UiMotionSpeedSlider
                | Self::HoverRevealSlider
                | Self::BlurSlider
                | Self::TintOpacitySlider
                | Self::PanelRadiusSlider
                | Self::LiquidRadiusSlider
                | Self::TransparencySlider
                | Self::RefractionSlider
                | Self::GlassDispersionSlider
                | Self::GlassBevelSlider
                | Self::GlassBlurSlider
                | Self::GlassGlareSlider
                | Self::TileGlassRefractionSlider
                | Self::TileGlassDispersionSlider
                | Self::TileGlassBevelSlider
                | Self::TileGlassBlurSlider
                | Self::TileGlassGlareSlider
                | Self::TileGlassTintOpacitySlider
                | Self::BrightnessSlider
                | Self::TileScaleSlider
                | Self::IconScaleSlider
                | Self::TileGapSlider
                | Self::GroupUnitsSlider
                | Self::GroupGapSlider
                | Self::TileOpacitySlider
                | Self::StartWidthSlider
                | Self::StartHeightSlider
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsTextStyle {
    Section,
    Label,
    Description,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsTextBlock {
    pub text: &'static str,
    pub rect: DipRect,
    pub style: SettingsTextStyle,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsSliderValue {
    pub id: SettingsControlId,
    pub rect: DipRect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsControl {
    pub id: SettingsControlId,
    pub rect: DipRect,
}

#[derive(Clone, Debug)]
pub struct SettingsLayout {
    pub page: SettingsPage,
    pub scale: f32,
    pub height_dip: f32,
    pub content_height_dip: f32,
    pub max_scroll_dip: f32,
    pub content_x: f32,
    pub content_width: f32,
    pub controls: Vec<SettingsControl>,
    pub texts: Vec<SettingsTextBlock>,
    pub slider_values: Vec<SettingsSliderValue>,
}

impl SettingsLayout {
    #[cfg(test)]
    #[must_use]
    pub fn new_with_settings(
        page: SettingsPage,
        width_px: u32,
        height_px: u32,
        scale: f32,
        requested_scroll_dip: f32,
        settings: &Settings,
    ) -> Self {
        compute_layout(
            page,
            width_px,
            height_px,
            scale,
            requested_scroll_dip,
            settings,
            "",
            0,
            &[],
        )
    }

    #[cfg(test)]
    #[must_use]
    pub fn new_with_search(
        page: SettingsPage,
        width_px: u32,
        height_px: u32,
        scale: f32,
        requested_scroll_dip: f32,
        settings: &Settings,
        search_query: &str,
    ) -> Self {
        compute_layout(
            page,
            width_px,
            height_px,
            scale,
            requested_scroll_dip,
            settings,
            search_query,
            0,
            &[],
        )
    }

    #[cfg(test)]
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_state(
        page: SettingsPage,
        width_px: u32,
        height_px: u32,
        scale: f32,
        requested_scroll_dip: f32,
        settings: &Settings,
        search_query: &str,
        expanded_sections: u64,
    ) -> Self {
        compute_layout(
            page,
            width_px,
            height_px,
            scale,
            requested_scroll_dip,
            settings,
            search_query,
            expanded_sections,
            &[],
        )
    }

    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_presets(
        page: SettingsPage,
        width_px: u32,
        height_px: u32,
        scale: f32,
        requested_scroll_dip: f32,
        settings: &Settings,
        search_query: &str,
        expanded_sections: u64,
        presets: &[bicktop_core::ConfigPreset],
    ) -> Self {
        compute_layout(
            page,
            width_px,
            height_px,
            scale,
            requested_scroll_dip,
            settings,
            search_query,
            expanded_sections,
            presets,
        )
    }

    #[must_use]
    pub fn slider_value_at_px(&self, x_px: i32, y_px: i32) -> Option<SettingsControlId> {
        let x = x_px as f32 / self.scale;
        let y = y_px as f32 / self.scale;
        self.slider_values
            .iter()
            .find(|value| value.rect.contains(x, y))
            .map(|value| value.id)
    }

    #[must_use]
    pub fn control(&self, id: SettingsControlId) -> Option<DipRect> {
        self.controls
            .iter()
            .find(|control| control.id == id)
            .map(|control| control.rect)
    }

    #[must_use]
    pub fn slider_value(&self, id: SettingsControlId) -> Option<DipRect> {
        self.slider_values
            .iter()
            .find(|value| value.id == id)
            .map(|value| value.rect)
    }

    #[must_use]
    pub fn control_at_px(&self, x_px: i32, y_px: i32) -> Option<SettingsControlId> {
        let x = x_px as f32 / self.scale;
        let y = y_px as f32 / self.scale;
        if y < 0.0 || y > self.content_height_dip {
            return None;
        }
        let hit = self
            .controls
            .iter()
            .rev()
            .find(|control| control.rect.contains(x, y));
        debug_assert!(hit.is_none_or(|control| {
            self.controls
                .iter()
                .filter(|other| other.id != control.id)
                .all(|other| !control.rect.overlaps(other.rect))
        }));
        hit.map(|control| control.id)
    }

    #[must_use]
    pub fn page_title_rect(&self) -> DipRect {
        DipRect::new(
            self.content_x,
            PAGE_TITLE_TOP_DIP,
            self.content_width,
            PAGE_TITLE_HEIGHT_DIP,
        )
    }
}

/// Single source of truth for every settings page rectangle. The builder runs
/// top-to-bottom on an 8 DIP grid, records labels separately from interactive
/// controls, and shifts the complete content stack by the scroll offset.
#[allow(clippy::too_many_arguments)]
fn compute_layout(
    page: SettingsPage,
    width_px: u32,
    height_px: u32,
    scale: f32,
    requested_scroll_dip: f32,
    settings: &Settings,
    search_query: &str,
    expanded_sections: u64,
    presets: &[bicktop_core::ConfigPreset],
) -> SettingsLayout {
    let scale = scale.max(0.5);
    let width_dip = width_px as f32 / scale;
    let height_dip = height_px as f32 / scale;
    let content_x = SETTINGS_NAV_WIDTH_DIP + PAGE_MARGIN_DIP;
    let content_right = (width_dip - PAGE_MARGIN_DIP).max(content_x + 1.0);
    let content_width = (content_right - content_x).max(1.0);
    let mut builder = LayoutBuilder::new(content_x, content_width, expanded_sections);

    builder.push_control(
        SettingsControlId::SearchBox,
        DipRect::new(16.0, 14.0, SETTINGS_NAV_WIDTH_DIP - 32.0, 34.0),
    );
    for (index, item) in SettingsPage::ALL.into_iter().enumerate() {
        builder.push_control(
            SettingsControlId::Nav(item),
            DipRect::new(
                0.0,
                56.0 + index as f32 * 34.0,
                SETTINGS_NAV_WIDTH_DIP,
                32.0,
            ),
        );
    }
    let nav_bottom_floor = 56.0 + SettingsPage::ALL.len() as f32 * 34.0 + 12.0;
    let btn_h = 28.0_f32;
    let btn_pitch = 33.0_f32;
    let first_y = (height_dip - 12.0 - btn_pitch * 3.0 - btn_h).max(nav_bottom_floor);
    builder.push_control(
        SettingsControlId::SidebarCheckUpdates,
        DipRect::new(16.0, first_y, SETTINGS_NAV_WIDTH_DIP - 32.0, btn_h),
    );
    builder.push_control(
        SettingsControlId::SidebarOnboarding,
        DipRect::new(
            16.0,
            first_y + btn_pitch,
            SETTINGS_NAV_WIDTH_DIP - 32.0,
            btn_h,
        ),
    );
    builder.push_control(
        SettingsControlId::ToggleTrayIcon,
        DipRect::new(
            16.0,
            first_y + btn_pitch * 2.0,
            SETTINGS_NAV_WIDTH_DIP - 32.0,
            btn_h,
        ),
    );
    builder.push_control(
        SettingsControlId::Exit,
        DipRect::new(
            16.0,
            first_y + btn_pitch * 3.0,
            SETTINGS_NAV_WIDTH_DIP - 32.0,
            btn_h,
        ),
    );

    if !search_query.trim().is_empty() {
        let matches = super::search::search_settings(search_query);
        builder.section("搜索结果");
        if matches.is_empty() {
            builder.body("未找到匹配的设置项");
        } else {
            for (index, item) in matches.into_iter().enumerate() {
                builder.choice_row(SettingsControlId::SearchResult(index), item.title);
            }
        }
        builder.end_group();
    } else {
        match page {
            SettingsPage::ModeAndSummon => general::build_mode_and_summon(&mut builder, settings),
            SettingsPage::Theme => pages::build_theme(&mut builder, settings),
            SettingsPage::TilesAndLayout => pages::build_tiles(&mut builder, settings),
            SettingsPage::Motion => general::build_motion(&mut builder, settings),
            SettingsPage::ListView => pages::build_list(&mut builder),
            SettingsPage::ConfigAndSync => pages::build_config_and_sync(&mut builder, presets),
            SettingsPage::TaskbarHost => pages::build_taskbar_host(&mut builder, settings),
            SettingsPage::About => general::build_about(&mut builder),
        }
    }

    let content_height_dip = builder.y + PAGE_MARGIN_DIP;
    let max_scroll_dip = (content_height_dip - height_dip + PAGE_MARGIN_DIP).max(0.0);
    let scroll_dip = requested_scroll_dip.clamp(0.0, max_scroll_dip);
    let mut layout = SettingsLayout {
        page,
        scale,
        height_dip,
        content_height_dip,
        max_scroll_dip,
        content_x,
        content_width,
        controls: builder.controls,
        texts: builder.texts,
        slider_values: builder.slider_values,
    };
    for control in &mut layout.controls {
        if !matches!(
            control.id,
            SettingsControlId::Nav(_)
                | SettingsControlId::SearchBox
                | SettingsControlId::ToggleTrayIcon
                | SettingsControlId::Exit
        ) {
            control.rect.y -= scroll_dip;
        }
    }
    for text in &mut layout.texts {
        text.rect.y -= scroll_dip;
    }
    for value in &mut layout.slider_values {
        value.rect.y -= scroll_dip;
    }
    layout
}

struct LayoutBuilder {
    x: f32,
    content_width: f32,
    right: f32,
    y: f32,
    expanded_sections: u64,
    controls: Vec<SettingsControl>,
    texts: Vec<SettingsTextBlock>,
    slider_values: Vec<SettingsSliderValue>,
}

impl LayoutBuilder {
    fn new(x: f32, content_width: f32, expanded_sections: u64) -> Self {
        Self {
            x,
            content_width,
            right: x + content_width,
            y: CONTENT_START_DIP,
            expanded_sections,
            controls: Vec::new(),
            texts: Vec::new(),
            slider_values: Vec::new(),
        }
    }

    fn collapsible_section(&mut self, id: SettingsSectionId) -> bool {
        let expanded = (self.expanded_sections & id.bit()) != 0;
        self.push_control(
            SettingsControlId::SectionToggle(id),
            DipRect::new(self.x, self.y, self.content_width, 36.0),
        );
        self.y += 36.0 + if expanded { 10.0 } else { 8.0 };
        expanded
    }

    fn push_control(&mut self, id: SettingsControlId, rect: DipRect) {
        self.controls.push(SettingsControl { id, rect });
    }

    fn push_text(&mut self, text: &'static str, rect: DipRect, style: SettingsTextStyle) {
        self.texts.push(SettingsTextBlock { text, rect, style });
    }

    fn section(&mut self, text: &'static str) {
        self.push_text(
            text,
            DipRect::new(self.x, self.y, self.content_width, SECTION_HEIGHT_DIP),
            SettingsTextStyle::Section,
        );
        self.y += SECTION_HEIGHT_DIP + SECTION_GAP_DIP;
    }

    fn end_group(&mut self) {
        self.y += GROUP_GAP_DIP;
    }

    fn sub_gap(&mut self) {
        self.y += SUBSECTION_GAP_DIP;
    }

    fn body(&mut self, text: &'static str) {
        self.push_text(
            text,
            DipRect::new(self.x, self.y, self.content_width, LABEL_HEIGHT_DIP),
            SettingsTextStyle::Body,
        );
        self.y += LABEL_HEIGHT_DIP + ROW_GAP_DIP;
    }

    fn label_column_width(&self) -> f32 {
        (self.content_width * 0.36).clamp(104.0, 184.0)
    }

    fn slider_row(&mut self, id: SettingsControlId, label: &'static str) {
        let label_width = self.label_column_width();
        self.push_text(
            label,
            DipRect::new(self.x, self.y + 10.0, label_width, LABEL_HEIGHT_DIP),
            SettingsTextStyle::Label,
        );
        let slider_x = self.x + label_width + 16.0;
        let value_x = self.right - VALUE_COLUMN_WIDTH_DIP;
        let slider_width = (value_x - CONTROL_VALUE_GAP_DIP - slider_x).max(72.0);
        self.push_control(
            id,
            DipRect::new(slider_x, self.y, slider_width, CONTROL_HEIGHT_DIP),
        );
        self.slider_values.push(SettingsSliderValue {
            id,
            rect: DipRect::new(value_x, self.y, VALUE_COLUMN_WIDTH_DIP, CONTROL_HEIGHT_DIP),
        });
        self.y += ROW_HEIGHT_DIP;
    }

    fn switch_row(
        &mut self,
        id: SettingsControlId,
        label: &'static str,
        description: Option<&'static str>,
    ) {
        let text_width = (self.content_width - SETTINGS_SWITCH_WIDTH_DIP - 16.0).max(80.0);
        if let Some(description) = description {
            self.push_text(
                label,
                DipRect::new(self.x, self.y, text_width, LABEL_HEIGHT_DIP),
                SettingsTextStyle::Label,
            );
            self.push_text(
                description,
                DipRect::new(
                    self.x,
                    self.y + LABEL_HEIGHT_DIP + 2.0,
                    text_width,
                    DESCRIPTION_HEIGHT_DIP,
                ),
                SettingsTextStyle::Description,
            );
            self.push_control(
                id,
                DipRect::new(
                    self.right - SETTINGS_SWITCH_WIDTH_DIP,
                    self.y + 12.0,
                    SETTINGS_SWITCH_WIDTH_DIP,
                    SETTINGS_SWITCH_HEIGHT_DIP,
                ),
            );
            self.y += 56.0;
        } else {
            self.push_text(
                label,
                DipRect::new(self.x, self.y + 12.0, text_width, LABEL_HEIGHT_DIP),
                SettingsTextStyle::Label,
            );
            self.push_control(
                id,
                DipRect::new(
                    self.right - SETTINGS_SWITCH_WIDTH_DIP,
                    self.y + 12.0,
                    SETTINGS_SWITCH_WIDTH_DIP,
                    SETTINGS_SWITCH_HEIGHT_DIP,
                ),
            );
            self.y += 44.0;
        }
    }

    fn choice_row(&mut self, id: SettingsControlId, _label: &'static str) {
        self.push_control(
            id,
            DipRect::new(self.x, self.y, self.content_width, CONTROL_HEIGHT_DIP),
        );
        self.y += CONTROL_HEIGHT_DIP + ROW_GAP_DIP;
    }

    fn image_picker_block(&mut self) {
        self.push_text(
            "背景图片",
            DipRect::new(self.x, self.y, self.content_width, LABEL_HEIGHT_DIP),
            SettingsTextStyle::Label,
        );
        let description_y = self.y + LABEL_HEIGHT_DIP + DESCRIPTION_GAP_DIP;
        self.push_text(
            "支持 JPG、PNG、BMP 与 WIC 支持的 WebP；选择后复制到本应用目录",
            DipRect::new(
                self.x,
                description_y,
                self.content_width,
                DESCRIPTION_HEIGHT_DIP,
            ),
            SettingsTextStyle::Description,
        );
        let width = 168.0_f32.min(self.content_width);
        let top = description_y + DESCRIPTION_HEIGHT_DIP + CONTROL_DESCRIPTION_GAP_DIP;
        self.push_control(
            SettingsControlId::ChooseBackgroundImage,
            DipRect::new(self.right - width, top, width, CONTROL_HEIGHT_DIP),
        );
        self.y = top + CONTROL_HEIGHT_DIP;
    }

    fn background_swatch_grid(&mut self, count: usize) {
        let columns = (((self.content_width + ROW_GAP_DIP)
            / (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP))
            .floor() as usize)
            .clamp(1, 8);
        let grid_width = columns as f32 * SETTINGS_COLOR_SWATCH_DIP
            + columns.saturating_sub(1) as f32 * ROW_GAP_DIP;
        let grid_x = self.right - grid_width;
        for index in 0..count {
            let row = index / columns;
            let column = index % columns;
            self.push_control(
                SettingsControlId::BackgroundSolidSwatch(index),
                DipRect::new(
                    grid_x + column as f32 * (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP),
                    self.y + row as f32 * (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP),
                    SETTINGS_COLOR_SWATCH_DIP,
                    SETTINGS_COLOR_SWATCH_DIP,
                ),
            );
        }
        let rows = count.div_ceil(columns);
        self.y +=
            rows as f32 * SETTINGS_COLOR_SWATCH_DIP + rows.saturating_sub(1) as f32 * ROW_GAP_DIP;
        self.y += ROW_GAP_DIP;
        let custom_width = 168.0_f32.min(self.content_width);
        self.push_control(
            SettingsControlId::CustomColor(ColorPickerTarget::BackgroundSolid),
            DipRect::new(
                self.right - custom_width,
                self.y,
                custom_width,
                CONTROL_HEIGHT_DIP,
            ),
        );
        self.y += CONTROL_HEIGHT_DIP;
    }

    fn taskbar_start_swatch_grid(&mut self, count: usize) {
        let columns = (((self.content_width + ROW_GAP_DIP)
            / (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP))
            .floor() as usize)
            .clamp(1, 8);
        let grid_width = columns as f32 * SETTINGS_COLOR_SWATCH_DIP
            + columns.saturating_sub(1) as f32 * ROW_GAP_DIP;
        let grid_x = self.right - grid_width;
        for index in 0..count {
            let row = index / columns;
            let column = index % columns;
            self.push_control(
                SettingsControlId::TaskbarStartSwatch(index),
                DipRect::new(
                    grid_x + column as f32 * (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP),
                    self.y + row as f32 * (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP),
                    SETTINGS_COLOR_SWATCH_DIP,
                    SETTINGS_COLOR_SWATCH_DIP,
                ),
            );
        }
        let rows = count.div_ceil(columns);
        self.y +=
            rows as f32 * SETTINGS_COLOR_SWATCH_DIP + rows.saturating_sub(1) as f32 * ROW_GAP_DIP;
        self.y += ROW_GAP_DIP;
        let custom_width = 168.0_f32.min(self.content_width);
        self.push_control(
            SettingsControlId::CustomColor(ColorPickerTarget::TaskbarStart),
            DipRect::new(
                self.right - custom_width,
                self.y,
                custom_width,
                CONTROL_HEIGHT_DIP,
            ),
        );
        self.y += CONTROL_HEIGHT_DIP;
    }

    fn swatch_grid(&mut self, tint: bool, count: usize) {
        let columns = (((self.content_width + ROW_GAP_DIP)
            / (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP))
            .floor() as usize)
            .clamp(1, 8);
        let grid_width = columns as f32 * SETTINGS_COLOR_SWATCH_DIP
            + columns.saturating_sub(1) as f32 * ROW_GAP_DIP;
        let grid_x = self.right - grid_width;
        for index in 0..count {
            let row = index / columns;
            let column = index % columns;
            let id = if tint {
                SettingsControlId::TintSwatch(index)
            } else {
                SettingsControlId::Swatch(index)
            };
            self.push_control(
                id,
                DipRect::new(
                    grid_x + column as f32 * (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP),
                    self.y + row as f32 * (SETTINGS_COLOR_SWATCH_DIP + ROW_GAP_DIP),
                    SETTINGS_COLOR_SWATCH_DIP,
                    SETTINGS_COLOR_SWATCH_DIP,
                ),
            );
        }
        let rows = count.div_ceil(columns);
        self.y +=
            rows as f32 * SETTINGS_COLOR_SWATCH_DIP + rows.saturating_sub(1) as f32 * ROW_GAP_DIP;
        self.y += ROW_GAP_DIP;
        let custom_width = 144.0_f32.min(self.content_width);
        self.push_control(
            SettingsControlId::CustomColor(if tint {
                ColorPickerTarget::Tint
            } else {
                ColorPickerTarget::Theme
            }),
            DipRect::new(
                self.right - custom_width,
                self.y,
                custom_width,
                CONTROL_HEIGHT_DIP,
            ),
        );
        self.y += CONTROL_HEIGHT_DIP;
    }
}

mod builder;
mod general;
mod pages;
#[cfg(test)]
mod tests;
