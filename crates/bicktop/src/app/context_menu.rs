use super::*;

impl App {
    pub fn context_menu_geometry(&self) -> Option<MenuGeometry> {
        let state = self.context_menu.as_ref()?;
        let scale = self.geometry().scale.max(0.1);
        Some(state.model.geometry(
            state.anchor_dip.0,
            state.anchor_dip.1,
            self.width as f32 / scale,
            self.height as f32 / scale,
        ))
    }

    pub(super) fn context_menu_hit(&self, x: i32, y: i32) -> Option<ContextMenuHit> {
        let geometry = self.context_menu_geometry()?;
        let scale = self.geometry().scale.max(0.1);
        let x_dip = x as f32 / scale;
        let y_dip = y as f32 / scale;
        if let Some(submenu) = &geometry.submenu
            && grid_rect_contains(submenu.rect, x_dip, y_dip)
        {
            return Some(
                menu_row_at(&submenu.rows, x_dip, y_dip)
                    .map_or(ContextMenuHit::SubmenuInside, ContextMenuHit::SubmenuRow),
            );
        }
        if grid_rect_contains(geometry.root, x_dip, y_dip) {
            return Some(
                menu_row_at(&geometry.root_rows, x_dip, y_dip)
                    .map_or(ContextMenuHit::RootInside, ContextMenuHit::RootRow),
            );
        }
        Some(ContextMenuHit::Outside)
    }

    #[must_use]
    pub fn context_menu_accepts_pointer(&self, x: i32, y: i32) -> bool {
        let Some(hit) = self.context_menu_hit(x, y) else {
            return false;
        };
        let Some(state) = self.context_menu.as_ref() else {
            return false;
        };
        match hit {
            ContextMenuHit::RootRow(index) => state
                .model
                .entries()
                .get(index)
                .is_some_and(MenuEntry::selectable),
            ContextMenuHit::SubmenuRow(index) => state
                .model
                .open_submenu()
                .and_then(|parent| state.model.submenu_children(parent))
                .and_then(|children| children.get(index))
                .is_some_and(MenuEntry::selectable),
            ContextMenuHit::RootInside
            | ContextMenuHit::SubmenuInside
            | ContextMenuHit::Outside => false,
        }
    }

    pub fn close_context_menu(&mut self) -> bool {
        let Some(state) = self.context_menu.take() else {
            return false;
        };
        if self.scaled_animation_duration(110) == 0 {
            self.closing_context_menu = None;
            self.context_menu_exit_elapsed_ms = 0;
        } else {
            self.closing_context_menu = Some(state);
            self.context_menu_exit_elapsed_ms = 0;
        }
        true
    }

    #[must_use]
    pub fn handle_context_menu_pointer_move(&mut self, x: i32, y: i32) -> bool {
        self.handle_context_menu_pointer_move_at(x, y, Instant::now())
    }

    #[must_use]
    pub(super) fn handle_context_menu_pointer_move_at(
        &mut self,
        x: i32,
        y: i32,
        now: Instant,
    ) -> bool {
        let Some(hit) = self.context_menu_hit(x, y) else {
            return false;
        };
        let scale = self.geometry().scale.max(0.1);
        let point_dip = (x as f32 / scale, y as f32 / scale);
        let submenu_rect = self
            .context_menu_geometry()
            .and_then(|geom| geom.submenu.map(|s| s.rect));
        let Some(state) = self.context_menu.as_mut() else {
            return false;
        };
        let prev_dip = state.last_pointer_dip.replace(point_dip);
        if matches!(
            hit,
            ContextMenuHit::SubmenuRow(_) | ContextMenuHit::SubmenuInside
        ) {
            state.pending_hover = None;
            state.submenu_leave_started_at = None;
            return match hit {
                ContextMenuHit::SubmenuRow(index) => state.model.hover_submenu(Some(index)),
                ContextMenuHit::SubmenuInside => state.model.hover_submenu(None),
                _ => false,
            };
        }
        let open = state.model.open_submenu();
        let desired_root = match hit {
            ContextMenuHit::RootRow(index) => Some(index).filter(|candidate| {
                state
                    .model
                    .entries()
                    .get(*candidate)
                    .is_some_and(MenuEntry::selectable)
            }),
            ContextMenuHit::RootInside
            | ContextMenuHit::SubmenuRow(_)
            | ContextMenuHit::SubmenuInside
            | ContextMenuHit::Outside => None,
        };
        if let Some(open_index) = open {
            if desired_root == Some(open_index) {
                state.pending_hover = None;
                state.submenu_leave_started_at = None;
                return false;
            }
            let moving_toward_submenu = prev_dip.is_some_and(|prev| {
                let dx = point_dip.0 - prev.0;
                let dy = point_dip.1 - prev.1;
                submenu_rect.is_some_and(|sub| {
                    let sub_center = sub.x + sub.width * 0.5;
                    let toward = if sub_center >= prev.0 {
                        dx >= 0.0
                    } else {
                        dx <= 0.0
                    };
                    toward && dx.abs() > 0.05 && dy.abs() <= dx.abs() * 1.4
                })
            });
            let started = *state.submenu_leave_started_at.get_or_insert(now);
            let within_grace =
                now.saturating_duration_since(started) <= std::time::Duration::from_millis(220);
            if state
                .safe_triangle
                .is_some_and(|triangle| triangle.contains(point_dip))
                && moving_toward_submenu
                && within_grace
            {
                let delay = u64::from(system_menu_show_delay_ms().min(140));
                state.pending_hover = Some(PendingContextHover {
                    next_root: desired_root,
                    point_dip,
                    due: now + std::time::Duration::from_millis(delay),
                });
                return false;
            }
            // Immediately close the old submenu and highlight the newly hovered root item.
            state.pending_hover = None;
            state.safe_triangle = None;
            state.submenu_leave_started_at = None;
            let changed = state.model.hover_root(desired_root);
            if state.model.open_submenu().is_some() {
                let geometry = state.model.geometry(
                    state.anchor_dip.0,
                    state.anchor_dip.1,
                    self.width as f32 / scale,
                    self.height as f32 / scale,
                );
                state.safe_triangle = submenu_safe_triangle(&geometry, point_dip);
            }
            return changed;
        }

        let previous_open = state.model.open_submenu();
        let changed = match hit {
            ContextMenuHit::RootRow(index) => state.model.hover_root(Some(index)),
            ContextMenuHit::RootInside => state.model.hover_root(None),
            ContextMenuHit::SubmenuRow(index) => state.model.hover_submenu(Some(index)),
            ContextMenuHit::SubmenuInside => state.model.hover_submenu(None),
            ContextMenuHit::Outside => state.model.hover_root(None),
        };
        if previous_open.is_none() && state.model.open_submenu().is_some() {
            let geometry = state.model.geometry(
                state.anchor_dip.0,
                state.anchor_dip.1,
                self.width as f32 / scale,
                self.height as f32 / scale,
            );
            state.safe_triangle = submenu_safe_triangle(&geometry, point_dip);
            state.submenu_leave_started_at = None;
        } else if state.model.open_submenu().is_none() {
            state.safe_triangle = None;
            state.submenu_leave_started_at = None;
        }
        changed
    }

    pub fn advance_context_menu_hover(&mut self, now: Instant) -> bool {
        let scale = self.geometry().scale.max(0.1);
        let viewport_width = self.width as f32 / scale;
        let viewport_height = self.height as f32 / scale;
        let Some(state) = self.context_menu.as_mut() else {
            return false;
        };
        let Some(pending) = state.pending_hover.as_ref() else {
            return false;
        };
        if now < pending.due {
            return false;
        }
        let pending = state.pending_hover.take().expect("pending checked above");
        let changed = state.model.hover_root(pending.next_root);
        if state.model.open_submenu().is_some() {
            let geometry = state.model.geometry(
                state.anchor_dip.0,
                state.anchor_dip.1,
                viewport_width,
                viewport_height,
            );
            state.safe_triangle = submenu_safe_triangle(&geometry, pending.point_dip);
        } else {
            state.safe_triangle = None;
        }
        changed
    }

    #[must_use]
    pub fn context_menu_hover_wake_ms(&self) -> Option<u32> {
        let pending = self.context_menu.as_ref()?.pending_hover.as_ref()?;
        let remaining = pending.due.saturating_duration_since(Instant::now());
        Some((remaining.as_millis().min(u128::from(u32::MAX))) as u32)
    }

    /// Handles a menu click. Every pointer press while the menu is open is
    /// consumed so it can never leak through to a tile, divider or toolbar.
    pub fn on_context_menu_lbutton_down(&mut self, x: i32, y: i32) -> bool {
        let Some(hit) = self.context_menu_hit(x, y) else {
            return false;
        };
        if let Some(state) = self.context_menu.as_mut() {
            state.pending_hover = None;
            state.safe_triangle = None;
        }
        match hit {
            ContextMenuHit::Outside => {
                self.close_context_menu();
            }
            ContextMenuHit::RootInside => {
                if let Some(state) = self.context_menu.as_mut() {
                    state.model.hover_root(None);
                }
            }
            ContextMenuHit::SubmenuInside => {
                if let Some(state) = self.context_menu.as_mut() {
                    state.model.hover_submenu(None);
                }
            }
            ContextMenuHit::RootRow(index) => {
                let Some(state) = self.context_menu.as_mut() else {
                    return true;
                };
                let Some(entry) = state.model.entries().get(index) else {
                    return true;
                };
                if !entry.selectable() {
                    return true;
                }
                let opens_submenu = matches!(entry, MenuEntry::Submenu { .. });
                state.model.hover_root(Some(index));
                if !opens_submenu {
                    self.activate_context_menu_selection();
                }
            }
            ContextMenuHit::SubmenuRow(index) => {
                let Some(state) = self.context_menu.as_mut() else {
                    return true;
                };
                let selectable = state
                    .model
                    .open_submenu()
                    .and_then(|parent| state.model.submenu_children(parent))
                    .and_then(|children| children.get(index))
                    .is_some_and(MenuEntry::selectable);
                if selectable {
                    state.model.hover_submenu(Some(index));
                    self.activate_context_menu_selection();
                }
            }
        }
        true
    }

    pub fn handle_context_menu_key(&mut self, key: u16) -> bool {
        if self.context_menu.is_none() {
            return false;
        }
        if let Some(state) = self.context_menu.as_mut() {
            state.pending_hover = None;
            state.safe_triangle = None;
        }
        if key == VK_ESCAPE.0 {
            if self
                .context_menu
                .as_mut()
                .is_some_and(|state| state.model.close_submenu())
            {
                return true;
            }
            return self.close_context_menu();
        }
        let changed = if let Some(state) = self.context_menu.as_mut() {
            match key {
                value if value == VK_UP.0 => state.model.move_up(),
                value if value == VK_DOWN.0 => state.model.move_down(),
                value if value == VK_RIGHT.0 => state.model.open_active_submenu(),
                value if value == VK_LEFT.0 => state.model.close_submenu(),
                _ => false,
            }
        } else {
            false
        };
        if key == VK_RETURN.0 || key == VK_SPACE.0 {
            return self.activate_context_menu_selection();
        }
        changed
    }

    pub(super) fn activate_context_menu_selection(&mut self) -> bool {
        let Some((target, activation)) = self
            .context_menu
            .as_mut()
            .map(|state| (state.target.clone(), state.model.activate()))
        else {
            return false;
        };
        match activation {
            MenuActivation::Action(command) => {
                self.close_context_menu();
                self.execute_context_menu_command(command, target);
                true
            }
            MenuActivation::SubmenuOpened => true,
            MenuActivation::Unavailable => false,
        }
    }

    pub fn show_context_menu(&mut self, x: i32, y: i32) {
        if let Some(row_idx) = self.start_tree_row_at(x, y) {
            let (rows, _) = self.start_tree_rows();
            if let Some(bicktop_core::StartAppRowKind::App { item, .. }) =
                rows.get(row_idx).map(|r| &r.kind)
            {
                let norm = bicktop_core::normalize_target_key(&item.target);
                let pinned = self
                    .tile_board
                    .tiles
                    .iter()
                    .any(|t| bicktop_core::normalize_target_key(&t.target) == norm);
                let entries = build_start_tree_app_context_menu(item.kind, pinned);
                let scale = self.geometry().scale.max(0.1);
                self.context_menu_pointer_consumed = false;
                self.pending_high_surrogate = None;
                self.closing_context_menu = None;
                self.context_menu_exit_elapsed_ms = 0;
                self.context_menu = Some(ContextMenuState {
                    model: ContextMenuModel::new(entries),
                    anchor_dip: (x as f32 / scale, y as f32 / scale),
                    target: ContextMenuTarget::StartTreeApp {
                        title: item.title.clone(),
                        target: item.target.clone(),
                        kind: item.kind,
                    },
                    pending_hover: None,
                    safe_triangle: None,
                    last_pointer_dip: None,
                    submenu_leave_started_at: None,
                    age_ms: 0,
                });
                return;
            }
        }
        if self.nav_panel.is_open() || self.nav_consumes_pointer(x, y) {
            let _ = self.close_nav_panel();
            return;
        }
        if self.has_pointer_gesture() {
            let _ = self.cancel_pointer_interaction();
        }
        if self.rename_state.is_some() {
            let _ = self.confirm_rename();
        }
        if self.view_mode == ViewMode::List {
            let _ = self.close_list_popups();
        }
        let (target, entries) = if self.view_mode == ViewMode::List
            && let Some(index) = self.list_entry_at(x, y)
        {
            if !self.selection.is_selected(index) {
                self.selection.click(index, false, false);
            }
            let primary = self.selected_primary().unwrap_or(index);
            let (_, _, kind, pinned) = self.list_item_info(primary).unwrap_or((
                String::new(),
                String::new(),
                TileSourceKind::File,
                true,
            ));
            (
                ContextMenuTarget::ListTile { primary },
                build_list_context_menu(kind, pinned),
            )
        } else if let Some((tile_index, row)) = self.folder_list_row_at(x, y)
            && self.select_folder_row(tile_index, row)
            && let Some(selection) = self.selected_folder_row.clone()
            && let Some(kind) = self.folder_row_kind(tile_index, &selection.entry_target)
        {
            (
                ContextMenuTarget::FolderRow {
                    tile_index,
                    entry_target: selection.entry_target,
                },
                build_folder_row_context_menu(kind),
            )
        } else if let super::tile_folder::DrawerHit::Child {
            folder_id,
            child_index,
        } = self.hit_test_expanded_drawer(x, y)
        {
            let kind = self
                .tile_board
                .tiles
                .iter()
                .find(|t| t.id == folder_id && t.kind == TileSourceKind::TileFolder)
                .and_then(|f| f.folder_children.get(child_index))
                .map_or(TileSourceKind::File, |c| c.kind);
            (
                ContextMenuTarget::TileFolderChild {
                    folder_id,
                    child_index,
                },
                build_tile_folder_child_context_menu(kind),
            )
        } else if let Some(index) = self.tile_at(x, y) {
            if !self.selection.is_selected(index) {
                self.selection.click(index, false, false);
            }
            let primary = self.selected_primary().unwrap_or(index);
            let entries = self.tile_board.tiles.get(primary).map_or_else(
                || self.canvas_context_menu_entries(),
                |tile| self.tile_context_menu_entries(tile),
            );
            (ContextMenuTarget::Tiles { primary }, entries)
        } else if let Some(group_index) = self.group_header_at(x, y) {
            let geometry = self.geometry();
            let layout = geometry.grid.grouped_layout(&self.tile_board);
            if let Some(group) = layout.groups.get(group_index) {
                (
                    ContextMenuTarget::Group {
                        group_id: group.group_id.clone(),
                    },
                    self.group_context_menu_entries(group.collapsed),
                )
            } else {
                (
                    ContextMenuTarget::Canvas,
                    self.canvas_context_menu_entries(),
                )
            }
        } else {
            (
                ContextMenuTarget::Canvas,
                self.canvas_context_menu_entries(),
            )
        };
        let scale = self.geometry().scale.max(0.1);
        self.context_menu_pointer_consumed = false;
        self.pending_high_surrogate = None;
        self.closing_context_menu = None;
        self.context_menu_exit_elapsed_ms = 0;
        self.context_menu = Some(ContextMenuState {
            model: ContextMenuModel::new(entries),
            anchor_dip: (x as f32 / scale, y as f32 / scale),
            target,
            pending_hover: None,
            safe_triangle: None,
            last_pointer_dip: None,
            submenu_leave_started_at: None,
            age_ms: 0,
        });
        self.hovered = None;
        self.hovered_folder_row = None;
        self.hovered_group_header = None;
        self.hovered_list_tile = None;
        self.hovered_list_header = None;
        self.pressed = None;
        self.pressed_folder_child = None;
        self.active_folder_child_drag = None;
        self.pressed_start_tree_drag = None;
        self.active_start_tree_drag = None;
        self.pressed_list_tile = None;
        self.active_tile_drag = None;
        self.active_group_drag = None;
        self.tile_drag_settle = None;
    }

    pub(super) fn tile_context_menu_entries(&self, tile: &Tile) -> Vec<MenuEntry> {
        build_tile_context_menu(tile, !self.selection.is_empty())
    }

    pub(super) fn group_context_menu_entries(&self, collapsed: bool) -> Vec<MenuEntry> {
        build_group_context_menu(collapsed, self.bottom_mode)
    }

    pub(super) fn canvas_context_menu_entries(&self) -> Vec<MenuEntry> {
        build_canvas_context_menu(self.view_mode, self.import_mode)
    }

    pub(super) fn execute_context_menu_command(
        &mut self,
        command: MenuCommand,
        target: ContextMenuTarget,
    ) {
        if let ContextMenuTarget::TileFolderChild {
            folder_id,
            child_index,
        } = &target
        {
            let child_opt = self
                .tile_board
                .tiles
                .iter()
                .find(|t| t.id == *folder_id && t.kind == TileSourceKind::TileFolder)
                .and_then(|f| f.folder_children.get(*child_index))
                .cloned();
            match command {
                MenuCommand::Open => {
                    let _ = self.open_folder_child(folder_id, *child_index);
                }
                MenuCommand::RunAsAdministrator => {
                    if let Some(child) = child_opt {
                        self.run_tile_as_administrator(&child);
                    }
                }
                MenuCommand::OpenLocation => {
                    if let Some(child) = child_opt {
                        self.open_in_explorer(&PathBuf::from(&child.target));
                    }
                }
                MenuCommand::CopyPath => {
                    if let Some(child) = child_opt {
                        super::navigation::copy_text_to_clipboard(self.hwnd, &child.target);
                        self.status_text = format!("已复制路径：{}", child.target);
                        self.status_is_error = false;
                    }
                }
                MenuCommand::RemoveFromTileFolder => {
                    let _ = self.extract_folder_child(folder_id, *child_index);
                }
                _ => {}
            }
            return;
        }
        if let ContextMenuTarget::StartTreeApp {
            title,
            target: app_target,
            kind,
        } = &target
        {
            match command {
                MenuCommand::Open => {
                    self.launch_target_raw(app_target);
                    if self.run_mode == RunMode::Start && !self.import_mode {
                        crate::start_mode::request_collapse();
                    }
                }
                MenuCommand::RunAsAdministrator => {
                    let mut temp =
                        Tile::new(*kind, app_target.clone(), TileSize::Medium, "default");
                    temp.title_override = Some(title.clone());
                    self.run_tile_as_administrator(&temp);
                }
                MenuCommand::PinListAppToTiles => {
                    let cand =
                        DesktopTileCandidate::new(app_target.clone(), *kind, Some(title.clone()));
                    let report = merge_desktop_tiles(&mut self.tile_board, &[cand]);
                    if report.added > 0 {
                        self.tiles_pending = true;
                        self.status_text = format!("已固定到磁贴：{title}");
                        self.status_is_error = false;
                        self.sync_visible_icons();
                    }
                }
                MenuCommand::OpenLocation => {
                    self.open_in_explorer(&PathBuf::from(app_target));
                }
                MenuCommand::CopyPath => {
                    super::navigation::copy_text_to_clipboard(self.hwnd, app_target);
                    self.status_text = format!("已复制路径：{app_target}");
                    self.status_is_error = false;
                }
                _ => {}
            }
            return;
        }
        if let ContextMenuTarget::FolderRow {
            tile_index,
            entry_target,
        } = &target
        {
            self.execute_folder_row_context_menu_command(command, *tile_index, entry_target);
            return;
        }
        let primary = match &target {
            ContextMenuTarget::Tiles { primary } | ContextMenuTarget::ListTile { primary } => {
                Some(*primary)
            }
            ContextMenuTarget::Canvas
            | ContextMenuTarget::Group { .. }
            | ContextMenuTarget::FolderRow { .. }
            | ContextMenuTarget::TileFolderChild { .. }
            | ContextMenuTarget::StartTreeApp { .. } => None,
        };
        match command {
            MenuCommand::Open => {
                if let Some(index) = primary.or_else(|| self.selected_primary()) {
                    self.open_entry(index, false);
                }
            }
            MenuCommand::RunAsAdministrator => {
                if let Some(tile) = primary
                    .and_then(|index| self.tile_board.tiles.get(index))
                    .cloned()
                {
                    self.run_tile_as_administrator(&tile);
                }
            }
            MenuCommand::OpenLocation => {
                if let Some(tile) = primary.and_then(|index| self.tile_board.tiles.get(index)) {
                    self.open_in_explorer(&PathBuf::from(&tile.target));
                }
            }
            MenuCommand::CopyPath => {
                if let Some((_, target_path, _, _)) = primary.and_then(|i| self.list_item_info(i)) {
                    super::navigation::copy_text_to_clipboard(self.hwnd, &target_path);
                    self.status_text = format!("已复制路径：{target_path}");
                    self.status_is_error = false;
                }
            }
            MenuCommand::PinListAppToTiles => {
                if let Some(index) = primary {
                    let _ = self.pin_installed_app_to_tiles(index);
                }
            }
            MenuCommand::OpenImportDialog => {
                if let Err(err) = crate::ui::import_dialog::open(self.hwnd) {
                    self.status_text = format!("无法打开导入窗口：{err}");
                    self.status_is_error = true;
                }
            }
            MenuCommand::Resize(size) => {
                self.push_undo_snapshot();
                let _ = self.resize_selected(size);
            }
            MenuCommand::SetColor(color) => {
                self.push_undo_snapshot();
                let _ = self.set_selected_color(color);
            }
            MenuCommand::OpenTileColorPicker => {
                self.open_tile_color_dialog(primary);
            }
            MenuCommand::OpenTileIconAdjust => {
                self.open_tile_icon_dialog(primary);
            }
            MenuCommand::ChooseCustomIcon => {
                let _ = self.choose_custom_icon_for_tile(primary);
            }
            MenuCommand::ResetTileAppearance => {
                let _ = self.reset_selected_tile_appearance(primary);
            }
            MenuCommand::AddFileTile => {
                let _ = self.add_tile_from_picker(false);
            }
            MenuCommand::AddFolderTile => {
                let _ = self.add_tile_from_picker(true);
            }
            MenuCommand::CreateTileFolder => {
                let _ = self.create_empty_tile_folder();
            }
            MenuCommand::ToggleTileFolder => {
                if let Some(id) = primary
                    .and_then(|index| self.tile_board.tiles.get(index))
                    .map(|t| t.id.clone())
                {
                    let _ = self.toggle_tile_folder(&id);
                }
            }
            MenuCommand::DissolveTileFolder => {
                if let Some(id) = primary
                    .and_then(|index| self.tile_board.tiles.get(index))
                    .map(|t| t.id.clone())
                {
                    let _ = self.dissolve_tile_folder(&id);
                }
            }
            MenuCommand::RemoveFromTileFolder => {}
            MenuCommand::ToggleImportMode => {
                self.import_mode = !self.import_mode;
                self.status_text = if self.import_mode {
                    "已进入固定模式：拖入文件不会自动收起，按 Win 键退出".to_owned()
                } else {
                    "已退出固定模式".to_owned()
                };
                self.status_is_error = false;
            }
            MenuCommand::CreateGroup => {
                let _ = self.create_empty_group();
            }
            MenuCommand::CompactTiles => {
                let _ = self.compact_all_tiles();
            }
            MenuCommand::ToggleViewMode => {
                let next = if self.view_mode == ViewMode::Tiles {
                    ViewMode::List
                } else {
                    ViewMode::Tiles
                };
                self.change_view_mode(next);
            }
            MenuCommand::OpenBackdropSettings => {
                self.settings_open_requested = true;
            }
            MenuCommand::ResizeGroup(size) => {
                if let ContextMenuTarget::Group { group_id } = target {
                    let _ = self.resize_group_tiles(&group_id, size);
                }
            }
            MenuCommand::CompactGroup => {
                if let ContextMenuTarget::Group { group_id } = target {
                    let _ = self.compact_group_tiles(&group_id);
                }
            }
            MenuCommand::UnpinGroup => {
                if let ContextMenuTarget::Group { group_id } = target {
                    let _ = self.unpin_group(&group_id);
                }
            }
            MenuCommand::Unpin => {
                let _ = self.unpin_selected();
            }
            MenuCommand::ToggleLive => {
                let _ = self.toggle_selected_live();
            }
            MenuCommand::Rename => {
                if let Some(index) = primary.or_else(|| self.selected_primary()) {
                    let _ = self.begin_rename_tile(index);
                }
            }
            MenuCommand::Properties => {
                if let Some(target) = primary
                    .and_then(|index| self.tile_board.tiles.get(index))
                    .map(|tile| tile.target.clone())
                {
                    self.show_properties(&target);
                }
            }
            MenuCommand::ResyncDesktop => self.resync_desktop_tiles(),
            MenuCommand::ToggleMode => {
                // SAFETY: Posting to this live UI-thread window only queues a
                // mode switch; no borrowed data crosses the message boundary.
                let _ = unsafe {
                    PostMessageW(
                        Some(self.hwnd),
                        crate::window::WM_APP_TOGGLE_MODE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
            MenuCommand::Exit => {
                // SAFETY: Posting WM_CLOSE to this live window requests a normal
                // shutdown on its owning UI thread without dereferencing pointers.
                let _ = unsafe { PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            }
            MenuCommand::ToggleGroupCollapsed => {
                if let ContextMenuTarget::Group { group_id } = target {
                    let _ = self.toggle_group_by_id(&group_id);
                }
            }
            MenuCommand::RenameGroup => {
                if let ContextMenuTarget::Group { group_id } = target {
                    let _ = self.begin_rename_group_by_id(&group_id);
                }
            }
        }
    }

    pub(super) fn execute_folder_row_context_menu_command(
        &mut self,
        command: MenuCommand,
        tile_index: usize,
        entry_target: &str,
    ) {
        match command {
            MenuCommand::Open => {
                if let Some(row) = self.folder_row_index(tile_index, entry_target) {
                    let _ = self.open_folder_row_entry(tile_index, row);
                }
            }
            MenuCommand::RunAsAdministrator => {
                if self.folder_row_kind(tile_index, entry_target)
                    == Some(TileSourceKind::Application)
                    && let Err(error) = self.shell_execute("runas", entry_target, None)
                {
                    self.status_text = format!("无法以管理员身份运行 {entry_target}：{error}");
                    self.status_is_error = true;
                }
            }
            MenuCommand::OpenLocation => {
                self.open_in_explorer(Path::new(entry_target));
            }
            MenuCommand::CopyPath => {
                super::navigation::copy_text_to_clipboard(self.hwnd, entry_target);
                self.status_text = format!("已复制路径：{entry_target}");
                self.status_is_error = false;
            }
            MenuCommand::Properties => {
                self.show_properties(entry_target);
            }
            _ => {}
        }
    }

    pub(super) fn run_tile_as_administrator(&mut self, tile: &Tile) {
        if let Err(error) = self.shell_execute("runas", &tile.target, None) {
            self.status_text = format!("无法以管理员身份运行 {}：{error}", tile.display_title());
            self.status_is_error = true;
        }
    }

    pub(super) fn show_properties(&mut self, target: &str) {
        self.last_shell_launch = Some(ShellLaunch {
            verb: "properties".to_owned(),
            file: target.to_owned(),
            parameters: None,
        });
        if cfg!(test) {
            return;
        }
        if crate::dryrun::enabled("BICKTOP_OPEN_DRYRUN") {
            if let Err(error) = crate::dryrun::append("open", "properties", Some(target)) {
                self.status_text = format!("无法记录属性窗口预览：{error}");
                self.status_is_error = true;
            }
            return;
        }
        if shell_actions_disabled() {
            return;
        }
        let target = widen(target);
        // SAFETY: The NUL-terminated UTF-16 path stays live for the duration of
        // the call; a null property-page pointer requests the default page.
        let opened = unsafe {
            SHObjectProperties(
                Some(self.hwnd),
                SHOP_FILEPATH,
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
            )
        }
        .as_bool();
        if !opened {
            self.status_text = "无法打开项目属性窗口".to_owned();
            self.status_is_error = true;
        }
    }
}
