use std::cell::Cell;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;
use std::time::Instant;

use bicktop_core::{
    BackgroundSource, SETTINGS_NAV_WIDTH_DIP, SETTINGS_WINDOW_DEFAULT_HEIGHT_DIP,
    SETTINGS_WINDOW_DEFAULT_WIDTH_DIP, SETTINGS_WINDOW_MIN_HEIGHT_DIP,
    SETTINGS_WINDOW_MIN_WIDTH_DIP, Settings, SettingsStore,
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, FillRect,
    InvalidateRect, PAINTSTRUCT, RGBQUAD, SRCCOPY, ScreenToClient, StretchDIBits, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_BACK, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, GA_ROOTOWNER, GWLP_USERDATA, GetAncestor, GetClientRect, GetForegroundWindow,
    GetWindowThreadProcessId, HTCLIENT, IsIconic, IsWindow, KillTimer, MINMAXINFO, PostMessageW,
    RegisterClassExW, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    WM_ACTIVATE, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_SETCONTEXT,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SIZE,
    WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{Error, PCWSTR, w};

use crate::app::class_cursors;
use crate::render::Frame;

use super::draw::{SettingsRenderState, render_settings_frame};
use super::layout::{SettingsControlId, SettingsLayout, SettingsPage};
use motion::VisualSnapshot;

pub const SETTINGS_WINDOW_CLASS: PCWSTR = w!("Bicktop.Settings");
pub(super) const SETTINGS_MOTION_TIMER: usize = 1;

thread_local! {
    static SETTINGS_HWND: Cell<isize> = const { Cell::new(0) };
}

static CLASS_REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();

pub(crate) fn foreground_belongs_to_settings(parent: HWND) -> bool {
    let foreground = unsafe { GetForegroundWindow() };
    if foreground.0.is_null() {
        return false;
    }
    let mut process_id = 0_u32;
    unsafe {
        let _ = GetWindowThreadProcessId(foreground, Some(&mut process_id));
    }
    if process_id == unsafe { GetCurrentProcessId() } {
        return true;
    }
    let root_owner = unsafe { GetAncestor(foreground, GA_ROOTOWNER) };
    let settings = SETTINGS_HWND.with(Cell::get);
    let picker = super::color_picker::window_handle();
    let update = crate::ui::update_dialog::window_handle();
    let filter_popup = crate::ui::filter_axis_popup::window_handle();
    [
        Some(parent),
        (settings != 0).then_some(HWND(settings as *mut c_void)),
        picker,
        update,
        filter_popup,
    ]
    .into_iter()
    .flatten()
    .any(|known| known == root_owner)
}

struct SettingsWindowState {
    hwnd: HWND,
    parent: HWND,
    store: SettingsStore,
    settings: Settings,
    page: SettingsPage,
    previous_page: Option<SettingsPage>,
    previous_scroll_dip: f32,
    page_transition_started: Option<Instant>,
    previous_visual: Option<VisualSnapshot>,
    visual_transition_started: Option<Instant>,
    scroll_dip: f32,
    hovered: Option<SettingsControlId>,
    pressed: Option<SettingsControlId>,
    active_slider: Option<SettingsControlId>,
    last_slider_emit: Option<Instant>,
    color_picker: Option<picker::ColorPickerSession>,
    search_query: String,
    search_focused: bool,
    preset_name_draft: String,
    preset_name_focused: bool,
    presets: Vec<bicktop_core::ConfigPreset>,
    editing_slider: Option<(SettingsControlId, String)>,
    expanded_sections: u64,
    recording_hotkey: bool,
    filter_axis: super::filter_axis::EmbeddedFilterAxisState,
}

impl SettingsWindowState {
    fn pointer(hwnd: HWND) -> Option<*mut Self> {
        let raw = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA)
        } as *mut Self;
        (!raw.is_null()).then_some(raw)
    }

    pub(super) fn metrics(&self) -> Option<(u32, u32, f32)> {
        let mut rect = RECT::default();
        if unsafe { GetClientRect(self.hwnd, &mut rect) }.is_err() {
            return None;
        }
        let width = (rect.right - rect.left).max(1) as u32;
        let height = (rect.bottom - rect.top).max(1) as u32;
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        Some((width, height, scale))
    }

    pub(super) fn layout(&self) -> Option<SettingsLayout> {
        let (width, height, scale) = self.metrics()?;
        Some(SettingsLayout::new_with_presets(
            self.page,
            width,
            height,
            scale,
            self.scroll_dip,
            &self.settings,
            &self.search_query,
            self.expanded_sections,
            &self.presets,
        ))
    }

    fn clamp_scroll(&mut self) {
        if let Some(layout) = self.layout() {
            self.scroll_dip = self.scroll_dip.clamp(0.0, layout.max_scroll_dip);
        }
    }

    pub(super) fn set_page(&mut self, page: SettingsPage) {
        if page == self.page {
            return;
        }
        self.commit_slider_edit();
        self.previous_visual = None;
        self.visual_transition_started = None;
        if self
            .settings
            .ui_motion_time_scale(crate::app::system_animations_enabled())
            > 0.0
        {
            self.previous_page = Some(self.page);
            self.previous_scroll_dip = self.scroll_dip;
            self.page_transition_started = Some(Instant::now());
            let _ = unsafe { SetTimer(Some(self.hwnd), SETTINGS_MOTION_TIMER, 16, None) };
        } else {
            self.previous_page = None;
            self.page_transition_started = None;
            let _ = unsafe { KillTimer(Some(self.hwnd), SETTINGS_MOTION_TIMER) };
        }
        self.page = page;
        self.scroll_dip = 0.0;
        self.hovered = None;
        self.pressed = None;
        self.active_slider = None;
        self.update_title();
    }

    pub(super) fn update_title(&self) {
        self.set_title(&format!("Bicktop 设置 · {}", self.page.label()));
    }

    pub(super) fn set_title(&self, title: &str) {
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = unsafe { SetWindowTextW(self.hwnd, PCWSTR(wide.as_ptr())) };
    }

    pub(super) fn choose_background_image(&mut self) {
        match window::choose_background_image_file(self.hwnd) {
            Ok(Some(source)) => {
                match crate::gfx::background_source::import_background_image(&source) {
                    Ok(copied) => {
                        self.settings.background_source = BackgroundSource::Image;
                        self.settings.background_image_path = copied.to_string_lossy().into_owned();
                        self.update_title();
                        self.save_and_notify();
                    }
                    Err(error) => self.set_title(&format!("Bicktop 设置 · 导入失败：{error}")),
                }
            }
            Ok(None) => {}
            Err(error) => self.set_title(&format!("Bicktop 设置 · 无法打开图片：{error}")),
        }
    }

    pub(super) fn save_and_notify(&mut self) {
        self.settings.sanitize();
        if let Err(error) = self.store.save(&self.settings) {
            self.set_title(&format!("Bicktop 设置 · 保存失败：{error}"));
            return;
        }
        if !self.parent.0.is_null() {
            let _ = unsafe {
                PostMessageW(
                    Some(self.parent),
                    crate::window::WM_APP_SETTINGS_CHANGED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }

    fn control_at(&self, x: i32, y: i32) -> Option<SettingsControlId> {
        self.layout()?.control_at_px(x, y)
    }

    fn slider_value_at(&self, x: i32, y: i32) -> Option<SettingsControlId> {
        self.layout()?.slider_value_at_px(x, y)
    }
}

pub fn open_or_activate(
    parent: HWND,
    settings: Settings,
    store: SettingsStore,
) -> Result<(), String> {
    open_or_activate_for_page(parent, settings, store, SettingsPage::Theme)
}

fn open_or_activate_for_page(
    parent: HWND,
    settings: Settings,
    store: SettingsStore,
    page: SettingsPage,
) -> Result<(), String> {
    let existing = SETTINGS_HWND.with(Cell::get);
    if existing != 0 {
        let hwnd = HWND(existing as *mut c_void);
        if unsafe { IsWindow(Some(hwnd)).as_bool() } {
            unsafe {
                let was_minimized = IsIconic(hwnd).as_bool();
                let _ = ShowWindow(hwnd, if was_minimized { SW_RESTORE } else { SW_SHOW });
                let _ = SetForegroundWindow(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, false);
                if let Some(pointer) = SettingsWindowState::pointer(hwnd) {
                    let state = &mut *pointer;
                    state.set_page(page);
                }
            }
            return Ok(());
        }
        SETTINGS_HWND.set(0);
    }

    ensure_class_registered()?;
    let preset_store = bicktop_core::ConfigPresetStore::new(
        store
            .path()
            .parent()
            .map(|p| p.join("presets.json"))
            .unwrap_or_else(|| std::path::PathBuf::from("presets.json")),
    );
    let presets = preset_store.load();
    let state = Box::new(SettingsWindowState {
        hwnd: HWND::default(),
        parent,
        store,
        settings,
        page,
        previous_page: None,
        previous_scroll_dip: 0.0,
        page_transition_started: None,
        previous_visual: None,
        visual_transition_started: None,
        scroll_dip: 0.0,
        hovered: None,
        pressed: None,
        active_slider: None,
        last_slider_emit: None,
        color_picker: None,
        search_query: String::new(),
        search_focused: false,
        preset_name_draft: String::new(),
        preset_name_focused: false,
        presets,
        editing_slider: None,
        expanded_sections: 0,
        recording_hotkey: false,
        filter_axis: super::filter_axis::EmbeddedFilterAxisState::default(),
    });
    let raw = Box::into_raw(state);
    let module = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
    let instance = HINSTANCE(module.0);
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            SETTINGS_WINDOW_CLASS,
            w!("Bicktop 设置"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            SETTINGS_WINDOW_DEFAULT_WIDTH_DIP,
            SETTINGS_WINDOW_DEFAULT_HEIGHT_DIP,
            Some(parent),
            None,
            Some(instance),
            Some(raw.cast::<c_void>()),
        )
    };
    let hwnd = match hwnd {
        Ok(hwnd) => hwnd,
        Err(error) => {
            unsafe { drop(Box::from_raw(raw)) };
            return Err(error.to_string());
        }
    };
    SETTINGS_HWND.set(hwnd.0 as isize);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = UpdateWindow(hwnd);
    }
    Ok(())
}

pub(crate) fn active_hwnd() -> Option<HWND> {
    let raw = SETTINGS_HWND.with(Cell::get);
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut c_void);
    unsafe { IsWindow(Some(hwnd)).as_bool() }.then_some(hwnd)
}

pub(crate) fn restore_title_if_open() {
    let Some(hwnd) = active_hwnd() else {
        return;
    };
    if let Some(raw) = SettingsWindowState::pointer(hwnd) {
        let state = unsafe { &*raw };
        state.update_title();
    }
}

pub(crate) fn destroy_all() {
    picker::close_all();
    let existing = SETTINGS_HWND.with(Cell::get);
    if existing == 0 {
        return;
    }
    let hwnd = HWND(existing as *mut c_void);
    unsafe {
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
    SETTINGS_HWND.set(0);
}

fn ensure_class_registered() -> Result<(), String> {
    CLASS_REGISTERED
        .get_or_init(|| {
            let (arrow, _, _) = class_cursors();
            let module = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
            let icon_size = unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows::Win32::UI::WindowsAndMessaging::SM_CXICON,
                )
            }
            .max(32) as u32;
            let icon_sm_size = unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
                    windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON,
                )
            }
            .max(16) as u32;
            let app_icon = crate::logo::create_app_icon(icon_size).unwrap_or_default();
            let app_icon_sm = crate::logo::create_app_icon(icon_sm_size).unwrap_or_default();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(settings_window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: HINSTANCE(module.0),
                hIcon: app_icon,
                hCursor: arrow,
                hbrBackground: Default::default(),
                lpszMenuName: PCWSTR::null(),
                lpszClassName: SETTINGS_WINDOW_CLASS,
                hIconSm: app_icon_sm,
            };
            let atom = unsafe { RegisterClassExW(&class) };
            if atom == 0 {
                let error = Error::from_thread();
                if error.code().is_ok() {
                    return Err(error.to_string());
                }
            }
            Ok(())
        })
        .clone()
}

mod actions;
mod motion;
mod paint;
mod picker;
mod window;
use paint::paint_settings;

unsafe extern "system" fn settings_window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_CREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        let raw = create.lpCreateParams as *mut SettingsWindowState;
        if !raw.is_null() {
            unsafe {
                (*raw).hwnd = hwnd;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
            }
            SETTINGS_HWND.set(hwnd.0 as isize);
            window::center_on_work_area(hwnd);
            window::apply_dark_title_bar(hwnd);
            unsafe {
                (*raw).update_title();
            }
        }
        return LRESULT(0);
    }
    if let Some(result) = picker::handle_message(hwnd, message, wparam) {
        return result;
    }

    match message {
        WM_ERASEBKGND => LRESULT(1),
        WM_ACTIVATE if (wparam.0 & 0xffff) != 0 => {
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                if let Ok(outcome) = state.store.load() {
                    state.settings = outcome.settings;
                    state.clamp_scroll();
                }
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_settings(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == SETTINGS_MOTION_TIMER => {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                unsafe { (*raw).clamp_scroll() };
            }
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if lparam.0 != 0 {
                let suggested = unsafe { &*(lparam.0 as *const RECT) };
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        suggested.left,
                        suggested.top,
                        suggested.right - suggested.left,
                        suggested.bottom - suggested.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if lparam.0 != 0 {
                let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
                let scale = dpi as f32 / 96.0;
                info.ptMinTrackSize.x =
                    (SETTINGS_WINDOW_MIN_WIDTH_DIP as f32 * scale).round() as i32;
                info.ptMinTrackSize.y =
                    (SETTINGS_WINDOW_MIN_HEIGHT_DIP as f32 * scale).round() as i32;
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            let (x, y) = unpack_xy(lparam);
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                if let Some(slider) = state.active_slider {
                    state.set_slider_value(slider, x);
                } else if state.filter_axis.is_dragging()
                    && let Some(layout) = state.layout()
                    && let Some(bounds) = layout.control(SettingsControlId::FilterAxisStudio)
                {
                    let scale = layout.scale.max(0.5);
                    let (changed, persist) = state.filter_axis.on_pointer_move(
                        bounds,
                        x as f32 / scale,
                        y as f32 / scale,
                        &mut state.settings,
                    );
                    if persist {
                        state.save_and_notify();
                    }
                    if changed {
                        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    }
                    return LRESULT(0);
                } else if let Some(layout) = state.layout()
                    && let Some(bounds) = layout.control(SettingsControlId::FilterAxisStudio)
                {
                    let scale = layout.scale.max(0.5);
                    let _ = state.filter_axis.on_pointer_move(
                        bounds,
                        x as f32 / scale,
                        y as f32 / scale,
                        &mut state.settings,
                    );
                    let pressed = state.pressed;
                    state.set_visual(state.control_at(x, y), pressed);
                } else {
                    let pressed = state.pressed;
                    state.set_visual(state.control_at(x, y), pressed);
                }
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = unpack_xy(lparam);
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                let target = state
                    .slider_value_at(x, y)
                    .or_else(|| state.control_at(x, y).filter(|id| id.is_slider()));
                if let Some(slider) = target {
                    let _ = state.reset_slider(slider);
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                } else {
                    handle_lbutton_down(state, hwnd, x, y);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = unpack_xy(lparam);
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                if let Some(layout) = state.layout()
                    && let Some(bounds) = layout.control(SettingsControlId::FilterAxisStudio)
                {
                    let scale = layout.scale.max(0.5);
                    let (changed, persist) = state.filter_axis.on_rbutton_up(
                        bounds,
                        x as f32 / scale,
                        y as f32 / scale,
                        &mut state.settings,
                    );
                    if changed {
                        if persist {
                            state.save_and_notify();
                        }
                        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                        return LRESULT(0);
                    }
                }
                let target = state
                    .slider_value_at(x, y)
                    .or_else(|| state.control_at(x, y).filter(|id| id.is_slider()));
                if let Some(slider) = target {
                    let _ = state.reset_slider(slider);
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = unpack_xy(lparam);
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                handle_lbutton_down(state, hwnd, x, y);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = unpack_xy(lparam);
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                if state.filter_axis.is_dragging() {
                    let (changed, persist) = state.filter_axis.on_lbutton_up(&mut state.settings);
                    let _ = unsafe { ReleaseCapture() };
                    if persist {
                        state.save_and_notify();
                    }
                    if changed {
                        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    }
                    return LRESULT(0);
                }
                if let Some(slider) = state.active_slider {
                    state.set_slider_value(slider, x);
                    state.last_slider_emit = None;
                    state.save_and_notify();
                }
                let released = state.control_at(x, y);
                let activate = state
                    .pressed
                    .filter(|pressed| !pressed.is_slider() && Some(*pressed) == released);
                state.set_visual(released, None);
                state.active_slider = None;
                if unsafe { GetCapture() } == hwnd {
                    let _ = unsafe { ReleaseCapture() };
                }
                if let Some(id) = activate {
                    state.activate_control(id);
                }
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_KEYDOWN | windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN => {
            let key = (wparam.0 & 0xffff) as u16;
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                if state.recording_hotkey {
                    if key == VK_ESCAPE.0 {
                        state.settings.custom_start_hotkey.clear();
                        state.recording_hotkey = false;
                        state.save_and_notify();
                        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                        return LRESULT(0);
                    }
                    // Ignore bare modifier presses until a primary key is pressed.
                    if matches!(
                        key,
                        0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5
                    ) {
                        return LRESULT(0);
                    }
                    let key_down = |vk: i32| unsafe {
                        (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk) as u16)
                            & 0x8000
                            != 0
                    };
                    state.settings.custom_start_hotkey = bicktop_core::CustomHotkey {
                        ctrl: key_down(0x11),
                        alt: key_down(0x12)
                            || message == windows::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN,
                        shift: key_down(0x10),
                        win: key_down(0x5B) || key_down(0x5C),
                        vk: key,
                    };
                    state.recording_hotkey = false;
                    state.save_and_notify();
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    return LRESULT(0);
                }
                if state.editing_slider.is_some() {
                    if key == VK_RETURN.0 {
                        state.commit_slider_edit();
                    } else if key == VK_ESCAPE.0 {
                        state.editing_slider = None;
                    } else if key == VK_BACK.0
                        && let Some((_, buf)) = state.editing_slider.as_mut()
                    {
                        buf.pop();
                    }
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    return LRESULT(0);
                }
                if state.preset_name_focused {
                    if key == VK_ESCAPE.0 {
                        state.preset_name_focused = false;
                    } else if key == VK_BACK.0 {
                        state.preset_name_draft.pop();
                    } else if key == VK_RETURN.0 {
                        state.activate_control(SettingsControlId::SaveCurrentPreset);
                    }
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    return LRESULT(0);
                }
                if state.search_focused || !state.search_query.is_empty() {
                    if key == VK_ESCAPE.0 {
                        state.search_query.clear();
                        state.search_focused = false;
                        state.scroll_dip = 0.0;
                    } else if key == VK_BACK.0 {
                        state.search_query.pop();
                        state.scroll_dip = 0.0;
                    }
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_IME_SETCONTEXT => {
            let masked = LPARAM(
                lparam.0 & !(windows::Win32::UI::Input::Ime::ISC_SHOWUICOMPOSITIONWINDOW as isize),
            );
            unsafe { DefWindowProcW(hwnd, message, wparam, masked) }
        }
        WM_IME_STARTCOMPOSITION => {
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &*raw };
                if let Some(layout) = state.layout()
                    && let Some(rect) = layout.control(SettingsControlId::SearchBox)
                {
                    let s = layout.scale;
                    let anchor = RECT {
                        left: (rect.x * s).round() as i32,
                        top: (rect.y * s).round() as i32,
                        right: (rect.right() * s).round() as i32,
                        bottom: (rect.bottom() * s).round() as i32,
                    };
                    unsafe {
                        let himc = windows::Win32::UI::Input::Ime::ImmGetContext(hwnd);
                        if !himc.0.is_null() {
                            let comp = windows::Win32::UI::Input::Ime::COMPOSITIONFORM {
                                dwStyle: windows::Win32::UI::Input::Ime::CFS_POINT,
                                ptCurrentPos: POINT {
                                    x: anchor.left + 8,
                                    y: anchor.bottom,
                                },
                                rcArea: anchor,
                            };
                            let _ = windows::Win32::UI::Input::Ime::ImmSetCompositionWindow(
                                himc, &comp,
                            );
                            let _ = windows::Win32::UI::Input::Ime::ImmReleaseContext(hwnd, himc);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_IME_COMPOSITION => {
            let flags = lparam.0 as u32;
            if (flags & windows::Win32::UI::Input::Ime::GCS_RESULTSTR.0) != 0
                && let Some(raw) = SettingsWindowState::pointer(hwnd)
            {
                let state = unsafe { &mut *raw };
                unsafe {
                    let himc = windows::Win32::UI::Input::Ime::ImmGetContext(hwnd);
                    if !himc.0.is_null() {
                        let byte_len = windows::Win32::UI::Input::Ime::ImmGetCompositionStringW(
                            himc,
                            windows::Win32::UI::Input::Ime::GCS_RESULTSTR,
                            None,
                            0,
                        );
                        if byte_len > 0 {
                            let mut buf = vec![0_u16; (byte_len as usize) / 2];
                            let written = windows::Win32::UI::Input::Ime::ImmGetCompositionStringW(
                                himc,
                                windows::Win32::UI::Input::Ime::GCS_RESULTSTR,
                                Some(buf.as_mut_ptr().cast()),
                                byte_len as u32,
                            );
                            if written > 0 {
                                buf.truncate((written as usize) / 2);
                                let text = String::from_utf16_lossy(&buf);
                                if state.preset_name_focused
                                    && state.preset_name_draft.chars().count() < 24
                                {
                                    state.preset_name_draft.push_str(&text);
                                } else if state.search_focused
                                    && state.search_query.chars().count() < 32
                                {
                                    state.search_query.push_str(&text);
                                    state.scroll_dip = 0.0;
                                }
                            }
                        }
                        let _ = windows::Win32::UI::Input::Ime::ImmReleaseContext(hwnd, himc);
                    }
                }
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_IME_ENDCOMPOSITION => LRESULT(0),
        WM_CHAR => {
            if let Some(raw) = SettingsWindowState::pointer(hwnd)
                && let Some(ch) = char::from_u32(wparam.0 as u32)
            {
                let state = unsafe { &mut *raw };
                if let Some((_, buf)) = state.editing_slider.as_mut() {
                    if (ch.is_ascii_digit() || ch == '.' || ch == '-') && buf.len() < 12 {
                        buf.push(ch);
                        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    }
                    return LRESULT(0);
                }
                if state.preset_name_focused
                    && !ch.is_control()
                    && state.preset_name_draft.chars().count() < 24
                {
                    state.preset_name_draft.push(ch);
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    return LRESULT(0);
                }
                if state.search_focused
                    && !ch.is_control()
                    && state.search_query.chars().count() < 32
                {
                    state.search_query.push(ch);
                    state.scroll_dip = 0.0;
                    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as i32;
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                let mut point = POINT {
                    x: (lparam.0 & 0xffff) as u16 as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32,
                };
                let _ = unsafe { ScreenToClient(hwnd, &mut point) };
                if point.x < (SETTINGS_NAV_WIDTH_DIP * state.metrics().map_or(1.0, |m| m.2)) as i32
                {
                    return LRESULT(0);
                }
                let max = state.layout().map_or(0.0, |layout| layout.max_scroll_dip);
                state.scroll_dip = (state.scroll_dip - delta as f32 / 120.0 * 60.0).clamp(0.0, max);
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if lparam.0 == hwnd.0 as isize {
                return LRESULT(0);
            }
            if let Some(raw) = SettingsWindowState::pointer(hwnd) {
                let state = unsafe { &mut *raw };
                state.set_visual(state.hovered, None);
                state.active_slider = None;
                state.filter_axis.cancel_drag();
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xffff) as u32;
            if hit == HTCLIENT {
                let (_, hand, _) = class_cursors();
                let _ = unsafe { SetCursor(Some(hand)) };
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            SETTINGS_HWND.set(0);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SETTINGS_HWND.set(0);
            let raw =
                unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *mut SettingsWindowState;
            if !raw.is_null() {
                unsafe { drop(Box::from_raw(raw)) };
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn handle_lbutton_down(state: &mut SettingsWindowState, hwnd: HWND, x: i32, y: i32) {
    if let Some(layout) = state.layout()
        && let Some(bounds) = layout.control(SettingsControlId::FilterAxisStudio)
    {
        let scale = layout.scale.max(0.5);
        let (xd, yd) = (x as f32 / scale, y as f32 / scale);
        if bounds.contains(xd, yd) {
            state.commit_slider_edit();
            let (changed, persist, capture) =
                state
                    .filter_axis
                    .on_lbutton_down(bounds, xd, yd, &mut state.settings);
            if persist {
                state.save_and_notify();
            }
            if capture && unsafe { GetCapture() } != hwnd {
                let _ = unsafe { SetCapture(hwnd) };
            }
            if changed {
                let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            }
            return;
        }
    }
    if let Some(slider) = state.slider_value_at(x, y) {
        state.begin_slider_edit(slider);
        let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
        return;
    }
    state.commit_slider_edit();
    let id = state.control_at(x, y);
    if id != Some(SettingsControlId::SearchBox) {
        state.search_focused = false;
    }
    if id != Some(SettingsControlId::PresetNameInput) {
        state.preset_name_focused = false;
    }
    if id != Some(SettingsControlId::HotkeyRecorder) {
        state.recording_hotkey = false;
    }
    state.set_visual(id, id);
    state.active_slider = id.filter(|id| id.is_slider());
    if let Some(slider) = state.active_slider {
        state.set_slider_value(slider, x);
        if unsafe { GetCapture() } != hwnd {
            let _ = unsafe { SetCapture(hwnd) };
        }
    } else if id.is_some() && unsafe { GetCapture() } != hwnd {
        let _ = unsafe { SetCapture(hwnd) };
    }
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

fn unpack_xy(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xffff) as u16 as i16 as i32,
        ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32,
    )
}
