use super::*;

pub(super) fn frame_size_from_client(
    run_mode: RunMode,
    margins: (i32, i32, i32, i32),
    client_width: i32,
    client_height: i32,
) -> (i32, i32) {
    if run_mode == RunMode::Start {
        let (left, top, right, bottom) = margins;
        (
            client_width
                .saturating_sub(left)
                .saturating_sub(right)
                .max(1),
            client_height
                .saturating_sub(top)
                .saturating_sub(bottom)
                .max(1),
        )
    } else {
        (client_width, client_height)
    }
}

pub(super) fn work_area_metrics_in_frame(
    run_mode: RunMode,
    margins: (i32, i32, i32, i32),
    content_height: i32,
    work_bottom: i32,
    work_height: i32,
) -> (i32, i32) {
    let top_margin = if run_mode == RunMode::Start {
        margins.1
    } else {
        0
    };
    (
        work_bottom
            .saturating_sub(top_margin)
            .clamp(0, content_height.max(0)),
        work_height,
    )
}

impl App {
    pub fn new(
        hwnd: HWND,
        store: SettingsStore,
        loaded: LoadOutcome,
        bottom_mode: bool,
        run_mode_override: Option<RunMode>,
    ) -> Self {
        let settings = loaded.settings;
        let run_mode = run_mode_override.unwrap_or(settings.run_mode);
        let mut warnings = Vec::new();
        if let Some(warning) = loaded.warning {
            warnings.push(warning);
        }

        let animations_enabled = system_animations_enabled();

        let tile_store = TileBoardStore::new(tiles_path());
        let (mut tile_board, mut tile_load_state, mut tile_warning) = match tile_store.load() {
            Ok(outcome) => (outcome.board, outcome.state, outcome.warning),
            Err(error) => (
                TileBoard::default(),
                TileLoadState::Corrupt,
                Some(format!("读取磁贴配置失败：{error}")),
            ),
        };
        if let Some(warning) = tile_warning.take() {
            warnings.push(warning);
        }
        if tile_load_state == TileLoadState::Missing {
            match scan_desktop_candidates().and_then(|candidates| {
                merge_desktop_tiles(&mut tile_board, &candidates);
                tile_store.save(&tile_board)
            }) {
                Ok(()) => tile_load_state = TileLoadState::Loaded,
                Err(error) => {
                    warnings.push(format!("首次同步桌面磁贴失败：{error}"));
                }
            }
        }

        let status_is_error = !warnings.is_empty();
        let status_text = if status_is_error {
            warnings.join("  ·  ")
        } else {
            String::new()
        };
        let search_results = search_tiles(&tile_board, "");
        let list_model = build_list_view(
            &tile_board,
            settings.list_sort_mode,
            settings.list_sort_descending,
            unix_time_ms(),
        );

        let mut app = Self {
            hwnd,
            store,
            tile_store,
            tile_board,
            tile_load_state,
            selection: TileSelection::default(),
            hovered: None,
            hovered_group_header: None,
            pressed: None,
            active_tile_drag: None,
            active_tile_resize: None,
            active_group_drag: None,
            pending_group_drag: None,
            active_marquee: None,
            pending_marquee: None,
            tile_drag_settle: None,
            size_transition: None,
            folder_list_scroll: HashMap::new(),
            selected_folder_row: None,
            hovered_folder_row: None,
            dragging_folder_scrollbar: None,
            folder_snapshots: HashMap::new(),
            folder_read_revisions: HashMap::new(),
            folder_service: FolderService::new(hwnd),
            settings,
            run_mode,
            launch_mode_override: run_mode_override,
            bottom_mode,
            desktop: DesktopRuntime::new(),
            pointer_x: 0,
            pointer_y: 0,
            scroll_dip: 0.0,
            dragging_canvas_scrollbar: None,
            scale: 1.0,
            width: 1280,
            height: 800,
            work_area_bottom: 800,
            work_area_height: 800,
            status_text,
            status_is_error,
            status_opacity: 1.0,
            status_started_at: None,
            status_seen_text: String::new(),
            animation_kind: AnimationKind::None,
            animation_elapsed_ms: 0,
            animation_duration_ms: 0,
            timer_animation_running: false,
            waitable_pacing_disabled: false,
            system_animations_enabled: animations_enabled,
            tile_reveal: TileRevealState::default(),
            hover_elapsed_ms: 0,
            hover_visual_tile: None,
            hover_outgoing_tile: None,
            hover_outgoing_elapsed_ms: 0,
            hover_outgoing_start_opacity: 0.0,
            start_hide_delay_elapsed_ms: None,
            rebound: None,
            scroll_target_dip: 0.0,
            folder_list_scroll_targets: HashMap::new(),
            live_clock_ms: 0,
            live_tile_phases: HashMap::new(),
            scrollbar_idle_ms: SCROLLBAR_HIDDEN_IDLE_MS,
            canvas_scrollbar_had_overflow: false,
            canvas_scrollbar_hovered: false,
            folder_scrollbar_hovered_key: None,
            folder_scrollbar_idle_ms: HashMap::new(),
            last_raw_clock_update: None,
            icons: IconService::new(HWND::default(), animations_enabled),
            wallpaper: WallpaperCache::default(),
            settings_pending: false,
            tiles_pending: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            drop_region: DropRegion::new(),
            drop_target: None,
            rename_state: None,
            context_menu: None,
            closing_context_menu: None,
            context_menu_exit_elapsed_ms: 0,
            context_menu_pointer_consumed: false,
            nav_panel: NavPanel::Closed,
            hovered_rail_item: None,
            keyboard_focus_visible: false,
            view_mode: ViewMode::Tiles,
            previous_view: None,
            view_transition_elapsed_ms: 0,
            view_transition_duration_ms: 0,
            view_transition_old_opacity: 1.0,
            closing_nav_panel: None,
            nav_hover_elapsed_ms: 0,
            nav_hover_visual_item: None,
            nav_hover_outgoing_item: None,
            nav_hover_outgoing_elapsed_ms: 0,
            nav_hover_outgoing_start_opacity: 0.0,
            nav_press_elapsed_ms: 0,
            nav_press_visual_item: None,
            nav_press_outgoing_item: None,
            nav_press_outgoing_elapsed_ms: 0,
            nav_press_outgoing_start_opacity: 0.0,
            nav_press_outgoing_start_scale: 1.0,
            nav_panel_elapsed_ms: 0,
            nav_panel_duration_ms: 0,
            pressed_rail_item: None,
            search_input: SearchInputState::default(),
            search_results,
            search_selection: None,
            search_scroll_dip: 0.0,
            search_service: crate::search_service::SearchService::new(),
            sys_search_history: crate::search_service::load_search_history(),
            sys_search_category: bicktop_core::SysSearchCategory::All,
            sys_search_results: bicktop_core::SysSearchResults::default(),
            sys_search_selected: None,
            sys_search_hovered_row: None,
            sys_search_hover_category: None,
            sys_search_hover_clear_query: false,
            sys_search_hover_clear_history: false,
            sys_search_hover_open: false,
            sys_search_hover_options: false,
            sys_search_menu_open: false,
            sys_search_menu_anchor: None,
            sys_search_menu_hovered: None,
            sys_search_scroll_dip: 0.0,
            search_panel_height_dip: NAV_SEARCH_INPUT_HEIGHT_DIP
                + NAV_FLYOUT_ROW_GAP_DIP
                + NAV_FLYOUT_PADDING_DIP * 2.0,
            search_panel_height_target_dip: NAV_SEARCH_INPUT_HEIGHT_DIP
                + NAV_FLYOUT_ROW_GAP_DIP
                + NAV_FLYOUT_PADDING_DIP * 2.0,
            search_panel_height_from_dip: NAV_SEARCH_INPUT_HEIGHT_DIP
                + NAV_FLYOUT_ROW_GAP_DIP
                + NAV_FLYOUT_PADDING_DIP * 2.0,
            search_panel_height_elapsed_ms: 0,
            search_panel_height_duration_ms: 0,
            hovered_search_row: None,
            pressed_search_row: None,
            power_selection: 0,
            hovered_power_row: None,
            pressed_power_row: None,
            list_model,
            list_sort_open: false,
            hovered_list_control: None,
            pressed_list_control: None,
            hovered_letter_index: None,
            hovered_list_header: None,
            list_scroll_dip: 0.0,
            list_scroll_target_dip: 0.0,
            hovered_list_tile: None,
            pressed_list_tile: None,
            letter_index_open: false,
            shell_focus_target: ShellFocusTarget::Canvas,
            last_shell_launch: None,
            settings_open_requested: false,
            start_hide_requested: false,
            windows_search_pending: false,
            tile_color_session: None,
            tile_icon_session: None,
            ime_composition: String::new(),
            import_mode: false,
            expanded_tile_folder: None,
            tile_folder_expand_elapsed_ms: 0,
            tile_folder_expand_duration_ms: 0,
            pending_high_surrogate: None,
            compositor_motion_generation: 0,
            compositor_motion_active_generation: None,
            compositor_motion_started_at: None,
            start_hide_deadline_at: None,
            start_frame_margins_px: (0, 0, 0, 0),
            window_presenter: None,
            window_presenter_revision: 0,
            presenter_revision_seen: 0,
        };
        app.refresh_visible_folder_snapshots();
        app
    }

    pub fn attach_hwnd(&mut self, hwnd: HWND) {
        self.hwnd = hwnd;
        self.icons.set_hwnd(hwnd);
        self.folder_service.set_hwnd(hwnd);
        self.search_service.start(hwnd);
        // SAFETY: hwnd is the live window receiving WM_CREATE on this UI thread.
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) };
        self.scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let mut rect = windows::Win32::Foundation::RECT::default();
        // SAFETY: rect is a valid out pointer and hwnd remains live.
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rect) }
            .is_ok()
        {
            let client_width = rect.right - rect.left;
            let client_height = rect.bottom - rect.top;
            (self.width, self.height) = frame_size_from_client(
                self.run_mode,
                self.start_frame_margins_px,
                client_width,
                client_height,
            );
        }
        let (work_bottom, work_height) =
            work_area_metrics_in_client(hwnd).unwrap_or((self.height, self.height));
        (self.work_area_bottom, self.work_area_height) = work_area_metrics_in_frame(
            self.run_mode,
            self.start_frame_margins_px,
            self.height,
            work_bottom,
            work_height,
        );
        let _ = self.refresh_background(true);
        let _ = self.poll_folder_results();
        self.reset_canvas_motion_state(true, true);
        self.refresh_visible_folder_snapshots();
        self.sync_drop_region();
        if self.settings.sync_pinned_start_on_launch && !self.hwnd.0.is_null() {
            let _ = self.sync_start_pins();
        }
    }

    pub fn refresh_metrics(&mut self) {
        if self.hwnd.0.is_null() {
            return;
        }
        // SAFETY: self.hwnd was validated as non-null above and belongs to this UI thread.
        let dpi = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(self.hwnd) };
        if dpi != 0 {
            self.scale = dpi as f32 / 96.0;
        }
        let mut rect = windows::Win32::Foundation::RECT::default();
        // SAFETY: rect is a valid out pointer and self.hwnd remains live.
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(self.hwnd, &mut rect) }
            .is_ok()
        {
            let client_width = rect.right - rect.left;
            let client_height = rect.bottom - rect.top;
            (self.width, self.height) = frame_size_from_client(
                self.run_mode,
                self.start_frame_margins_px,
                client_width,
                client_height,
            );
        }
        let (work_bottom, work_height) =
            work_area_metrics_in_client(self.hwnd).unwrap_or((self.height, self.height));
        (self.work_area_bottom, self.work_area_height) = work_area_metrics_in_frame(
            self.run_mode,
            self.start_frame_margins_px,
            self.height,
            work_bottom,
            work_height,
        );
        let _ = self.refresh_background(false);
        self.reset_canvas_motion_state(true, false);
        self.refresh_visible_folder_snapshots();
        self.sync_drop_region();
    }

    pub(super) fn sync_drop_region(&self) {
        let (origin_x, origin_y) = if self.run_mode == bicktop_core::RunMode::Start {
            (self.start_frame_margins_px.0, self.start_frame_margins_px.1)
        } else {
            (0, 0)
        };
        self.drop_region.update_with_origin(
            self.width.max(0),
            self.height.max(0),
            origin_x,
            origin_y,
        );
    }
}
