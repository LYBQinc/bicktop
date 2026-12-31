use super::*;

pub(super) fn build_tile_context_menu(tile: &Tile, unpin_enabled: bool) -> Vec<MenuEntry> {
    let sizes = [
        TileSize::Small,
        TileSize::Medium,
        TileSize::Wide,
        TileSize::Large,
    ];
    let mut resize_items: Vec<MenuEntry> = sizes
        .into_iter()
        .map(|size| {
            MenuEntry::action(
                MenuCommand::Resize(size),
                size.display_label(),
                true,
                tile.size == size,
            )
        })
        .collect();
    resize_items.push(MenuEntry::Separator);
    resize_items.push(MenuEntry::action(
        MenuCommand::Resize(tile.size),
        "提示：Alt + 拖拽可自定义磁贴大小",
        false,
        false,
    ));
    let resize = MenuEntry::submenu("调整大小", true, resize_items);
    let personalize = vec![
        MenuEntry::action(MenuCommand::Rename, "重命名", true, false),
        MenuEntry::action(MenuCommand::OpenTileColorPicker, "设置颜色...", true, false),
        MenuEntry::action(MenuCommand::ChooseCustomIcon, "更换图标...", true, false),
        MenuEntry::action(
            MenuCommand::OpenTileIconAdjust,
            "调整图标大小与位置...",
            true,
            false,
        ),
        MenuEntry::Separator,
        MenuEntry::action(
            MenuCommand::ResetTileAppearance,
            "恢复默认外观",
            tile.has_custom_appearance(),
            false,
        ),
    ];

    let mut entries = Vec::with_capacity(11);
    if tile.kind == TileSourceKind::TileFolder {
        entries.push(MenuEntry::action(
            MenuCommand::ToggleTileFolder,
            "展开 / 收起文件夹",
            true,
            false,
        ));
        entries.push(MenuEntry::action(
            MenuCommand::DissolveTileFolder,
            "解散文件夹",
            true,
            false,
        ));
    } else {
        entries.push(MenuEntry::action(MenuCommand::Open, "打开", true, false));
    }
    if tile.kind == TileSourceKind::Application {
        entries.push(MenuEntry::action(
            MenuCommand::RunAsAdministrator,
            "以管理员身份运行",
            true,
            false,
        ));
    }
    entries.extend([
        MenuEntry::Separator,
        resize,
        MenuEntry::submenu("个性化", true, personalize),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::OpenLocation, "打开文件位置", true, false),
        MenuEntry::action(MenuCommand::CopyPath, "复制目标路径", true, false),
        MenuEntry::action(MenuCommand::Properties, "属性", true, false),
        MenuEntry::Separator,
        MenuEntry::action(
            MenuCommand::Unpin,
            "取消固定（保留文件）",
            unpin_enabled,
            false,
        ),
    ]);
    entries
}

pub(super) fn build_list_context_menu(kind: TileSourceKind, pinned: bool) -> Vec<MenuEntry> {
    if !pinned {
        return vec![
            MenuEntry::action(MenuCommand::Open, "打开", true, false),
            MenuEntry::action(MenuCommand::PinListAppToTiles, "固定到磁贴", true, false),
            MenuEntry::Separator,
            MenuEntry::action(MenuCommand::CopyPath, "复制目标路径", true, false),
        ];
    }
    vec![
        MenuEntry::action(MenuCommand::Open, "打开", true, false),
        MenuEntry::action(
            MenuCommand::RunAsAdministrator,
            "以管理员身份运行",
            kind == TileSourceKind::Application,
            false,
        ),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::OpenLocation, "打开所在位置", true, false),
        MenuEntry::action(MenuCommand::CopyPath, "复制目标路径", true, false),
        MenuEntry::action(MenuCommand::Properties, "属性", true, false),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::Unpin, "从磁贴移除", true, false),
    ]
}

pub(super) fn build_folder_row_context_menu(kind: TileSourceKind) -> Vec<MenuEntry> {
    vec![
        MenuEntry::action(MenuCommand::Open, "打开", true, false),
        MenuEntry::action(
            MenuCommand::RunAsAdministrator,
            "以管理员身份运行",
            kind == TileSourceKind::Application,
            false,
        ),
        MenuEntry::action(MenuCommand::OpenLocation, "打开所在位置", true, false),
        MenuEntry::action(MenuCommand::CopyPath, "复制目标路径", true, false),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::Properties, "属性", true, false),
    ]
}

pub(super) fn build_group_context_menu(collapsed: bool, _bottom_mode: bool) -> Vec<MenuEntry> {
    let batch_resize = MenuEntry::submenu(
        "批量调整本组大小",
        true,
        [
            TileSize::Small,
            TileSize::Medium,
            TileSize::Wide,
            TileSize::Large,
        ]
        .into_iter()
        .map(|size| MenuEntry::action(MenuCommand::ResizeGroup(size), size.label(), true, false))
        .collect(),
    );
    vec![
        MenuEntry::action(MenuCommand::RenameGroup, "重命名分组", true, false),
        MenuEntry::action(
            MenuCommand::ToggleGroupCollapsed,
            if collapsed {
                "展开分组"
            } else {
                "折叠分组"
            },
            true,
            false,
        ),
        batch_resize,
        MenuEntry::action(
            MenuCommand::CompactGroup,
            "整理本组磁贴（紧凑排列）",
            true,
            false,
        ),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::UnpinGroup, "取消固定整组", true, false),
    ]
}

pub(super) fn build_tile_folder_child_context_menu(kind: TileSourceKind) -> Vec<MenuEntry> {
    vec![
        MenuEntry::action(MenuCommand::Open, "打开", true, false),
        MenuEntry::action(
            MenuCommand::RunAsAdministrator,
            "以管理员身份运行",
            kind == TileSourceKind::Application,
            false,
        ),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::RemoveFromTileFolder, "移出文件夹", true, false),
        MenuEntry::action(MenuCommand::OpenLocation, "打开文件位置", true, false),
        MenuEntry::action(MenuCommand::CopyPath, "复制目标路径", true, false),
    ]
}

pub(super) fn build_start_tree_app_context_menu(
    kind: TileSourceKind,
    pinned: bool,
) -> Vec<MenuEntry> {
    vec![
        MenuEntry::action(MenuCommand::Open, "打开", true, false),
        MenuEntry::action(
            MenuCommand::RunAsAdministrator,
            "以管理员身份运行",
            kind == TileSourceKind::Application,
            false,
        ),
        MenuEntry::action(
            MenuCommand::PinListAppToTiles,
            "固定到磁贴",
            !pinned,
            pinned,
        ),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::OpenLocation, "打开文件位置", true, false),
        MenuEntry::action(MenuCommand::CopyPath, "复制目标路径", true, false),
    ]
}

pub(super) fn build_canvas_context_menu(view_mode: ViewMode, import_mode: bool) -> Vec<MenuEntry> {
    let new_tile = MenuEntry::submenu(
        "新建磁贴",
        true,
        vec![
            MenuEntry::action(MenuCommand::AddFileTile, "添加应用或文件...", true, false),
            MenuEntry::action(MenuCommand::AddFolderTile, "添加文件夹...", true, false),
            MenuEntry::Separator,
            MenuEntry::action(MenuCommand::CreateTileFolder, "新建磁贴文件夹", true, false),
        ],
    );
    let view_label = if view_mode == ViewMode::Tiles {
        "切换至列表视图"
    } else {
        "切换至磁贴视图"
    };
    vec![
        MenuEntry::action(
            MenuCommand::OpenBackdropSettings,
            "Bicktop 设置...",
            true,
            false,
        ),
        MenuEntry::Separator,
        new_tile,
        MenuEntry::action(MenuCommand::CreateGroup, "新建分组", true, false),
        MenuEntry::action(
            MenuCommand::CompactTiles,
            "整理磁贴（紧凑排列）",
            true,
            false,
        ),
        MenuEntry::action(MenuCommand::OpenImportDialog, "导入...", true, false),
        MenuEntry::action(
            MenuCommand::ToggleImportMode,
            "固定模式（防自动收起）",
            true,
            import_mode,
        ),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::ToggleViewMode, view_label, true, false),
        MenuEntry::action(MenuCommand::ResyncDesktop, "重新同步桌面", true, false),
        MenuEntry::Separator,
        MenuEntry::action(MenuCommand::Exit, "退出 Bicktop", true, false),
    ]
}
