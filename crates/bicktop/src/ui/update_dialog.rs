//! Direct2D dialog for online update checks, in-app download progress, and
//! post-update "What's New" changelog + animated gesture tutorial.

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use bicktop_core::{Settings, SettingsStore};
use windows::Foundation::Numerics::Vector2;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
    GetWindowRect, IDC_ARROW, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassW, SPI_GETWORKAREA, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_DLGMODALFRAME,
    WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use crate::gfx::ComGuard;
use crate::gfx::d2d::RenderSurface;
use crate::gfx::text::{HAlign, TextRenderer, TextStyle, VAlign, WEIGHT_NORMAL, WEIGHT_SEMI_BOLD};
use crate::updater::{
    CURRENT_VERSION, RELEASES_PAGE_URL, ReleaseInfo, UpdateCheckOutcome, clear_pending_changelog,
    download_file_with_progress, is_same_version, launch_downloaded_updater,
    load_changelog_for_current_version, save_pending_changelog,
};

use super::onboarding_demos::draw_step3_cards;
use super::tile_color_dialog::blit_bgra;

const CLASS_NAME: PCWSTR = w!("Bicktop.UpdateDialog");
const WIDTH_DIP: f32 = 620.0;
const HEIGHT_DIP: f32 = 656.0;
const COMPACT_HEIGHT_DIP: f32 = 296.0;
const FOOTER_Y: f32 = 594.0;
const COMPACT_FOOTER_Y: f32 = 238.0;

const TIMER_DEMO_ANIM: usize = 1;
const DEMO_FRAME_MS: u32 = 33;
const WM_DL_PROGRESS: u32 = WM_APP + 201;
const WM_DL_DONE: u32 = WM_APP + 202;

// Layout rectangles (in DIP)
const TAB_CHANGELOG: (f32, f32, f32, f32) = (28.0, 92.0, 118.0, 32.0);
const TAB_TUTORIAL: (f32, f32, f32, f32) = (154.0, 92.0, 118.0, 32.0);
const CHECK_NO_CHANGELOG: (f32, f32, f32, f32) = (28.0, 574.0, 272.0, 24.0);
const CHECK_NO_TUTORIAL: (f32, f32, f32, f32) = (28.0, 602.0, 272.0, 24.0);
const BTN_LATER: (f32, f32, f32, f32) = (28.0, FOOTER_Y, 84.0, 34.0);
const CHECK_AVAIL_POPUP: (f32, f32, f32, f32) = (124.0, FOOTER_Y + 4.0, 192.0, 26.0);
const BTN_SECONDARY: (f32, f32, f32, f32) = (324.0, FOOTER_Y, 134.0, 34.0);
const BTN_PRIMARY: (f32, f32, f32, f32) = (468.0, FOOTER_Y, 124.0, 34.0);

fn mode_height_dip(mode: &Mode) -> f32 {
    match mode {
        Mode::UpdateCheck(UpdateCheckOutcome::UpToDate { .. })
        | Mode::UpdateCheck(UpdateCheckOutcome::Failed(_)) => COMPACT_HEIGHT_DIP,
        Mode::UpdateCheck(UpdateCheckOutcome::Available(_)) | Mode::WhatsNew { .. } => HEIGHT_DIP,
    }
}

fn mode_footer_y(mode: &Mode) -> f32 {
    match mode {
        Mode::UpdateCheck(UpdateCheckOutcome::UpToDate { .. })
        | Mode::UpdateCheck(UpdateCheckOutcome::Failed(_)) => COMPACT_FOOTER_Y,
        Mode::UpdateCheck(UpdateCheckOutcome::Available(_)) | Mode::WhatsNew { .. } => FOOTER_Y,
    }
}

fn rect_secondary(fy: f32) -> (f32, f32, f32, f32) {
    (324.0, fy, 134.0, 34.0)
}
fn rect_primary(fy: f32) -> (f32, f32, f32, f32) {
    (468.0, fy, 124.0, 34.0)
}
fn rect_uptodate_check(fy: f32) -> (f32, f32, f32, f32) {
    (28.0, fy + 4.0, 260.0, 26.0)
}

enum Mode {
    UpdateCheck(UpdateCheckOutcome),
    WhatsNew {
        page: u8, // 0 = changelog, 1 = tutorial
        notes: String,
        allow_tutorial_tab: bool,
    },
}

struct DownloadState {
    active: bool,
    downloaded: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Result<PathBuf, String>>>>,
    error: Option<String>,
}

impl Default for DownloadState {
    fn default() -> Self {
        Self {
            active: false,
            downloaded: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            result: Arc::new(Mutex::new(None)),
            error: None,
        }
    }
}

struct State {
    hwnd: HWND,
    parent: HWND,
    scale: f32,
    mode: Mode,
    store: SettingsStore,
    settings: Settings,
    scroll_dip: f32,
    anim_start: Instant,
    timer_active: bool,
    dl: DownloadState,
    surface: Option<RenderSurface>,
    text: Option<TextRenderer>,
    _com: ComGuard,
}

thread_local! {
    static ACTIVE_HWND: RefCell<isize> = const { RefCell::new(0) };
}

pub(crate) fn window_handle() -> Option<HWND> {
    let raw = ACTIVE_HWND.with(|s| *s.borrow());
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut c_void);
    unsafe { IsWindow(Some(hwnd)).as_bool() }.then_some(hwnd)
}

pub fn close_all() {
    let raw = ACTIVE_HWND.with(|s| *s.borrow());
    if raw != 0 {
        let hwnd = HWND(raw as *mut c_void);
        if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

pub fn open_update_check(
    parent: HWND,
    outcome: UpdateCheckOutcome,
    settings: Settings,
    store: SettingsStore,
) -> Result<(), String> {
    let title = match &outcome {
        UpdateCheckOutcome::Available(r) => format!("发现新版本 v{}", r.version),
        UpdateCheckOutcome::UpToDate { .. } => "Bicktop 检查更新".to_owned(),
        UpdateCheckOutcome::Failed(_) => "Bicktop 检查更新".to_owned(),
    };
    open_inner(parent, &title, Mode::UpdateCheck(outcome), settings, store)
}

pub fn open_whats_new(
    parent: HWND,
    settings: Settings,
    store: SettingsStore,
    force_show_tutorial_tab: bool,
) -> Result<(), String> {
    let notes = load_changelog_for_current_version();
    let allow_tutorial_tab = force_show_tutorial_tab || settings.show_tutorial_after_update;
    let title = format!("Bicktop v{CURRENT_VERSION} 更新日志");
    open_inner(
        parent,
        &title,
        Mode::WhatsNew {
            page: 0,
            notes,
            allow_tutorial_tab,
        },
        settings,
        store,
    )
}

fn open_inner(
    parent: HWND,
    title: &str,
    mode: Mode,
    settings: Settings,
    store: SettingsStore,
) -> Result<(), String> {
    close_all();
    let instance = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let hinst = HINSTANCE(instance.0);
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst,
        hCursor: cursor,
        lpszClassName: CLASS_NAME,
        ..WNDCLASSW::default()
    };
    unsafe { RegisterClassW(&wc) };

    let settings_owner = super::settings_window::active_hwnd();
    let anchor_hwnd = settings_owner.unwrap_or(parent);
    let dpi = unsafe { GetDpiForWindow(anchor_hwnd) }.max(96);
    let scale = dpi as f32 / 96.0;
    let height_dip = mode_height_dip(&mode);
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let ex_style = WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME;
    let (w, h) = adjusted_outer_size(WIDTH_DIP, height_dip, scale, style, ex_style, dpi);
    let (x, y) = centered_work_area_pos(anchor_hwnd, w, h);

    let raw_ptr = Box::into_raw(Box::new(State {
        hwnd: HWND::default(),
        parent,
        scale,
        mode,
        store,
        settings,
        scroll_dip: 0.0,
        anim_start: Instant::now(),
        timer_active: false,
        dl: DownloadState::default(),
        surface: None,
        text: None,
        _com: ComGuard::new(),
    }));
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            CLASS_NAME,
            PCWSTR(title_w.as_ptr()),
            style,
            x,
            y,
            w,
            h,
            settings_owner,
            None,
            Some(hinst),
            Some(raw_ptr.cast()),
        )
    };
    let hwnd = match hwnd {
        Ok(hwnd) => hwnd,
        Err(error) => {
            unsafe { drop(Box::from_raw(raw_ptr)) };
            return Err(format!("创建更新窗口失败：{error}"));
        }
    };
    unsafe {
        (*raw_ptr).hwnd = hwnd;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
    ACTIVE_HWND.with(|s| *s.borrow_mut() = hwnd.0 as isize);
    Ok(())
}

fn hit(r: (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

fn sync_demo_timer(state: &mut State) {
    let want = matches!(state.mode, Mode::WhatsNew { page: 1, .. });
    if want && !state.timer_active {
        state.anim_start = Instant::now();
        if unsafe { SetTimer(Some(state.hwnd), TIMER_DEMO_ANIM, DEMO_FRAME_MS, None) } != 0 {
            state.timer_active = true;
        }
    } else if !want && state.timer_active {
        let _ = unsafe { KillTimer(Some(state.hwnd), TIMER_DEMO_ANIM) };
        state.timer_active = false;
    }
}

fn open_url(hwnd: HWND, url: &str) {
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            Some(hwnd),
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn save_settings_and_notify(state: &mut State) {
    state.settings.sanitize();
    let _ = state.store.save(&state.settings);
    if !state.parent.0.is_null() {
        unsafe {
            let _ = PostMessageW(
                Some(state.parent),
                crate::window::WM_APP_SETTINGS_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

fn finish_whats_new(state: &mut State) {
    if state.timer_active {
        let _ = unsafe { KillTimer(Some(state.hwnd), TIMER_DEMO_ANIM) };
        state.timer_active = false;
    }
    state.settings.last_seen_version = CURRENT_VERSION.to_owned();
    clear_pending_changelog();
    save_settings_and_notify(state);
    unsafe {
        let _ = DestroyWindow(state.hwnd);
    }
}

fn start_download(state: &mut State, release: &ReleaseInfo) {
    let Some(url) = release.setup_url.clone() else {
        open_url(state.hwnd, &release.html_url);
        return;
    };
    if state.dl.active {
        return;
    }
    save_pending_changelog(&release.version, &release.notes);
    let dest = std::env::temp_dir().join(format!("bicktop-setup-{}.exe", release.version));
    let downloaded = Arc::new(AtomicU64::new(0));
    let total = Arc::new(AtomicU64::new(release.setup_size));
    let cancel = Arc::new(AtomicBool::new(false));
    let result = Arc::new(Mutex::new(None));
    state.dl = DownloadState {
        active: true,
        downloaded: Arc::clone(&downloaded),
        total: Arc::clone(&total),
        cancel: Arc::clone(&cancel),
        result: Arc::clone(&result),
        error: None,
    };
    let notify_hwnd = state.hwnd.0 as isize;
    let _ = std::thread::Builder::new()
        .name("bicktop-update-download".to_owned())
        .spawn(move || {
            let res = download_file_with_progress(
                &url,
                &dest,
                &downloaded,
                &total,
                notify_hwnd,
                WM_DL_PROGRESS,
                &cancel,
            )
            .map(|()| dest);
            if let Ok(mut g) = result.lock() {
                *g = Some(res);
            }
            if notify_hwnd != 0 {
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(notify_hwnd as *mut c_void)),
                        WM_DL_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
        });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut State;
    if msg == WM_NCDESTROY {
        if !ptr.is_null() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *ptr };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = unsafe { BeginPaint(hwnd, &mut ps) };
            let _ = paint(state);
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_DEMO_ANIM => {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_DL_PROGRESS => {
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_DL_DONE => {
            state.dl.active = false;
            let res = state.dl.result.lock().ok().and_then(|mut g| g.take());
            match res {
                Some(Ok(path)) => {
                    if let Err(err) = launch_downloaded_updater(&path, state.parent) {
                        state.dl.error = Some(err);
                    } else {
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                        return LRESULT(0);
                    }
                }
                Some(Err(err)) => {
                    state.dl.error = Some(err);
                }
                None => {}
            }
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32;
            state.scroll_dip = (state.scroll_dip - delta * 0.45).max(0.0);
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32 / state.scale;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / state.scale;
            handle_click(state, x, y);
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == 0x1B
                || (vk == 0x0D
                    && matches!(
                        state.mode,
                        Mode::UpdateCheck(UpdateCheckOutcome::UpToDate { .. })
                            | Mode::UpdateCheck(UpdateCheckOutcome::Failed(_))
                    ))
            {
                handle_close(state);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            handle_close(state);
            LRESULT(0)
        }
        WM_DESTROY => {
            if state.dl.active {
                state.dl.cancel.store(true, Ordering::Release);
            }
            if state.timer_active {
                let _ = unsafe { KillTimer(Some(hwnd), TIMER_DEMO_ANIM) };
                state.timer_active = false;
            }
            ACTIVE_HWND.with(|s| {
                if *s.borrow() == hwnd.0 as isize {
                    *s.borrow_mut() = 0;
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn handle_close(state: &mut State) {
    if state.dl.active {
        state.dl.cancel.store(true, Ordering::Release);
    }
    if matches!(state.mode, Mode::WhatsNew { .. }) {
        finish_whats_new(state);
    } else {
        unsafe {
            let _ = DestroyWindow(state.hwnd);
        }
    }
}

fn handle_click(state: &mut State, x: f32, y: f32) {
    let mode_tag = match &state.mode {
        Mode::WhatsNew {
            page,
            allow_tutorial_tab,
            ..
        } => (0, *page, *allow_tutorial_tab),
        Mode::UpdateCheck(UpdateCheckOutcome::Available(_)) => (1, 0, false),
        Mode::UpdateCheck(UpdateCheckOutcome::UpToDate { .. }) => (2, 0, false),
        Mode::UpdateCheck(UpdateCheckOutcome::Failed(_)) => (3, 0, false),
    };
    match mode_tag.0 {
        0 => {
            let page = mode_tag.1;
            let allow_tab = mode_tag.2;
            if hit(CHECK_NO_CHANGELOG, x, y) {
                state.settings.show_changelog_after_update =
                    !state.settings.show_changelog_after_update;
                save_settings_and_notify(state);
                return;
            }
            if hit(CHECK_NO_TUTORIAL, x, y) {
                state.settings.show_tutorial_after_update =
                    !state.settings.show_tutorial_after_update;
                save_settings_and_notify(state);
                return;
            }
            if allow_tab && hit(TAB_CHANGELOG, x, y) {
                if let Mode::WhatsNew { page, .. } = &mut state.mode {
                    *page = 0;
                }
                state.scroll_dip = 0.0;
                sync_demo_timer(state);
                return;
            }
            if allow_tab && hit(TAB_TUTORIAL, x, y) {
                if let Mode::WhatsNew { page, .. } = &mut state.mode {
                    *page = 1;
                }
                sync_demo_timer(state);
                return;
            }
            if page == 0 {
                if allow_tab && state.settings.show_tutorial_after_update {
                    if hit(BTN_SECONDARY, x, y) {
                        finish_whats_new(state);
                    } else if hit(BTN_PRIMARY, x, y) {
                        if let Mode::WhatsNew { page, .. } = &mut state.mode {
                            *page = 1;
                        }
                        sync_demo_timer(state);
                    }
                } else if hit(BTN_SECONDARY, x, y) {
                    if let Mode::WhatsNew {
                        page,
                        allow_tutorial_tab,
                        ..
                    } = &mut state.mode
                    {
                        *allow_tutorial_tab = true;
                        *page = 1;
                    }
                    sync_demo_timer(state);
                } else if hit(BTN_PRIMARY, x, y) {
                    finish_whats_new(state);
                }
            } else if hit(BTN_SECONDARY, x, y) {
                if let Mode::WhatsNew { page, .. } = &mut state.mode {
                    *page = 0;
                }
                sync_demo_timer(state);
            } else if hit(BTN_PRIMARY, x, y) {
                finish_whats_new(state);
            }
        }
        1 => {
            if hit(BTN_SECONDARY, x, y) {
                if state.dl.active {
                    state.dl.cancel.store(true, Ordering::Release);
                } else if let Mode::UpdateCheck(UpdateCheckOutcome::Available(r)) = &state.mode {
                    open_url(state.hwnd, &r.html_url);
                }
            } else if hit(BTN_PRIMARY, x, y) && !state.dl.active {
                let release = match &state.mode {
                    Mode::UpdateCheck(UpdateCheckOutcome::Available(r)) => Some(r.clone()),
                    _ => None,
                };
                if let Some(r) = release {
                    start_download(state, &r);
                }
            } else if hit(BTN_LATER, x, y) && !state.dl.active {
                unsafe {
                    let _ = DestroyWindow(state.hwnd);
                }
            } else if hit(CHECK_AVAIL_POPUP, x, y) && !state.dl.active {
                state.settings.show_changelog_after_update =
                    !state.settings.show_changelog_after_update;
                save_settings_and_notify(state);
            }
        }
        2 => {
            let fy = mode_footer_y(&state.mode);
            if hit(rect_uptodate_check(fy), x, y) {
                state.settings.show_changelog_after_update =
                    !state.settings.show_changelog_after_update;
                save_settings_and_notify(state);
            } else if hit(rect_secondary(fy), x, y) {
                state.mode = Mode::WhatsNew {
                    page: 0,
                    notes: load_changelog_for_current_version(),
                    allow_tutorial_tab: true,
                };
                state.scroll_dip = 0.0;
                resize_dialog_for_mode(state);
                sync_demo_timer(state);
            } else if hit(rect_primary(fy), x, y) {
                unsafe {
                    let _ = DestroyWindow(state.hwnd);
                }
            }
        }
        _ => {
            let fy = mode_footer_y(&state.mode);
            if hit(rect_secondary(fy), x, y) {
                open_url(state.hwnd, RELEASES_PAGE_URL);
            } else if hit(rect_primary(fy), x, y) {
                unsafe {
                    let _ = DestroyWindow(state.hwnd);
                }
            }
        }
    }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(r) / 255.0,
        g: f32::from(g) / 255.0,
        b: f32::from(b) / 255.0,
        a: a.clamp(0.0, 1.0),
    }
}

fn accent_rgba(rgb: [u8; 3], a: f32) -> D2D1_COLOR_F {
    rgba(rgb[0], rgb[1], rgb[2], a)
}

fn paint(state: &mut State) -> Result<(), String> {
    let s = state.scale;
    let width = (WIDTH_DIP * s).round().max(1.0) as u32;
    let height = (HEIGHT_DIP * s).round().max(1.0) as u32;
    if state.surface.is_none() {
        state.surface = Some(RenderSurface::new(width, height)?);
    }
    if state.text.is_none() {
        state.text = Some(TextRenderer::new()?);
    }
    let surface = state.surface.as_ref().expect("surface ready");
    let text = state.text.as_ref().expect("text ready");
    let accent_rgb = crate::render::resolved_accent_rgb(&state.settings);
    let accent = accent_rgba(accent_rgb, 1.0);

    surface.begin_draw();
    let target = surface.target();
    let brush = unsafe { target.CreateSolidColorBrush(&rgba(255, 255, 255, 1.0), None) }
        .map_err(|e| e.to_string())?;
    let bg = rgba(22, 25, 30, 1.0);
    unsafe { target.Clear(Some(&bg)) };

    let draw_round = |r: (f32, f32, f32, f32),
                      rad: f32,
                      fill: D2D1_COLOR_F,
                      stroke: Option<D2D1_COLOR_F>| unsafe {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: r.0 * s,
                top: r.1 * s,
                right: (r.0 + r.2) * s,
                bottom: (r.1 + r.3) * s,
            },
            radiusX: rad * s,
            radiusY: rad * s,
        };
        brush.SetColor(&fill);
        target.FillRoundedRectangle(&rr, &brush);
        if let Some(c) = stroke {
            brush.SetColor(&c);
            target.DrawRoundedRectangle(&rr, &brush, (1.3 * s).max(1.0), None);
        }
    };
    let draw_text =
        |val: &str, r: (f32, f32, f32, f32), size: f32, weight: u16, col: D2D1_COLOR_F| {
            let style = TextStyle::ui(size * s, weight, col)
                .wrap()
                .valign(VAlign::Top);
            let _ = text.draw(
                target,
                &brush,
                val,
                &style,
                r.0 * s,
                r.1 * s,
                r.2 * s,
                r.3 * s,
            );
        };
    let draw_center =
        |val: &str, r: (f32, f32, f32, f32), size: f32, weight: u16, col: D2D1_COLOR_F| {
            let style = TextStyle::ui(size * s, weight, col)
                .align(HAlign::Center)
                .valign(VAlign::Center);
            let _ = text.draw(
                target,
                &brush,
                val,
                &style,
                r.0 * s,
                r.1 * s,
                r.2 * s,
                r.3 * s,
            );
        };
    let draw_checkbox = |r: (f32, f32, f32, f32), checked: bool, label: &str| {
        let cb_y = r.1 + ((r.3 - 17.0) * 0.5).max(0.0);
        let cb = (r.0, cb_y, 17.0, 17.0);
        draw_round(
            cb,
            3.0,
            if checked {
                accent
            } else {
                rgba(38, 42, 50, 1.0)
            },
            Some(if checked {
                accent
            } else {
                rgba(255, 255, 255, 0.35)
            }),
        );
        if checked {
            unsafe {
                brush.SetColor(&rgba(255, 255, 255, 1.0));
                target.DrawLine(
                    Vector2::new((cb.0 + 3.8) * s, (cb.1 + 8.6) * s),
                    Vector2::new((cb.0 + 7.2) * s, (cb.1 + 12.2) * s),
                    &brush,
                    (1.8 * s).max(1.0),
                    None,
                );
                target.DrawLine(
                    Vector2::new((cb.0 + 7.2) * s, (cb.1 + 12.2) * s),
                    Vector2::new((cb.0 + 13.4) * s, (cb.1 + 5.0) * s),
                    &brush,
                    (1.8 * s).max(1.0),
                    None,
                );
            }
        }
        let lbl_style = TextStyle::ui(12.2 * s, WEIGHT_NORMAL, rgba(255, 255, 255, 0.80))
            .valign(VAlign::Center);
        let _ = text.draw(
            target,
            &brush,
            label,
            &lbl_style,
            (cb.0 + 25.0) * s,
            r.1 * s,
            (r.2 - 25.0).max(40.0) * s,
            r.3 * s,
        );
    };

    match &state.mode {
        Mode::WhatsNew {
            page,
            notes,
            allow_tutorial_tab,
        } => {
            if *page == 0 {
                draw_text(
                    &format!("已更新至 Bicktop v{CURRENT_VERSION}"),
                    (28.0, 24.0, 560.0, 32.0),
                    21.0,
                    WEIGHT_SEMI_BOLD,
                    rgba(255, 255, 255, 0.96),
                );
                draw_text(
                    "查看本次更新内容与效率手势教程",
                    (28.0, 58.0, 520.0, 22.0),
                    13.0,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.64),
                );
                let box_top = if *allow_tutorial_tab {
                    draw_round(
                        TAB_CHANGELOG,
                        5.0,
                        accent_rgba(accent_rgb, 0.22),
                        Some(accent),
                    );
                    draw_center(
                        "更新日志",
                        TAB_CHANGELOG,
                        12.8,
                        WEIGHT_SEMI_BOLD,
                        rgba(255, 255, 255, 0.96),
                    );
                    draw_round(
                        TAB_TUTORIAL,
                        5.0,
                        rgba(35, 39, 46, 1.0),
                        Some(rgba(255, 255, 255, 0.14)),
                    );
                    draw_center(
                        "手势教程",
                        TAB_TUTORIAL,
                        12.8,
                        WEIGHT_NORMAL,
                        rgba(255, 255, 255, 0.80),
                    );
                    136.0
                } else {
                    102.0
                };
                let box_h = CHECK_NO_CHANGELOG.1 - box_top - 16.0;
                draw_round(
                    (28.0, box_top, 564.0, box_h),
                    8.0,
                    rgba(32, 36, 44, 1.0),
                    Some(rgba(255, 255, 255, 0.12)),
                );
                let clip = D2D_RECT_F {
                    left: 44.0 * s,
                    top: (box_top + 14.0) * s,
                    right: 576.0 * s,
                    bottom: (box_top + box_h - 14.0) * s,
                };
                unsafe {
                    target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                let lines = notes.lines().count().max(1) as f32;
                let max_scroll = (lines * 24.0 - (box_h - 28.0)).max(0.0);
                let clamped = state.scroll_dip.clamp(0.0, max_scroll);
                draw_text(
                    notes,
                    (
                        46.0,
                        box_top + 16.0 - clamped,
                        528.0,
                        (box_h + max_scroll).max(200.0),
                    ),
                    13.2,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.88),
                );
                unsafe {
                    target.PopAxisAlignedClip();
                }

                // Footer buttons
                if *allow_tutorial_tab && state.settings.show_tutorial_after_update {
                    draw_round(
                        BTN_SECONDARY,
                        4.0,
                        rgba(44, 48, 56, 1.0),
                        Some(rgba(255, 255, 255, 0.16)),
                    );
                    draw_center(
                        "跳过教程",
                        BTN_SECONDARY,
                        12.8,
                        WEIGHT_NORMAL,
                        rgba(255, 255, 255, 0.88),
                    );
                    draw_round(BTN_PRIMARY, 4.0, accent, None);
                    draw_center(
                        "下一步：教程",
                        BTN_PRIMARY,
                        12.8,
                        WEIGHT_SEMI_BOLD,
                        rgba(255, 255, 255, 1.0),
                    );
                } else {
                    draw_round(
                        BTN_SECONDARY,
                        4.0,
                        rgba(44, 48, 56, 1.0),
                        Some(rgba(255, 255, 255, 0.16)),
                    );
                    draw_center(
                        "查看手势教程",
                        BTN_SECONDARY,
                        12.8,
                        WEIGHT_NORMAL,
                        rgba(255, 255, 255, 0.88),
                    );
                    draw_round(BTN_PRIMARY, 4.0, accent, None);
                    draw_center(
                        "开始使用",
                        BTN_PRIMARY,
                        12.8,
                        WEIGHT_SEMI_BOLD,
                        rgba(255, 255, 255, 1.0),
                    );
                }
            } else {
                draw_text(
                    "效率手势教程",
                    (28.0, 24.0, 480.0, 32.0),
                    21.0,
                    WEIGHT_SEMI_BOLD,
                    rgba(255, 255, 255, 0.96),
                );
                draw_text(
                    "可随时在「设置 → 关于」重新打开，或在下方勾选不再自动弹出",
                    (28.0, 58.0, 540.0, 22.0),
                    12.5,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.64),
                );
                let elapsed = state.anim_start.elapsed().as_secs_f32();
                draw_step3_cards(target, &brush, text, s, accent_rgb, elapsed);
                draw_round(
                    BTN_SECONDARY,
                    4.0,
                    rgba(44, 48, 56, 1.0),
                    Some(rgba(255, 255, 255, 0.16)),
                );
                draw_center(
                    "上一步：更新日志",
                    BTN_SECONDARY,
                    12.8,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.90),
                );
                draw_round(BTN_PRIMARY, 4.0, accent, None);
                draw_center(
                    "开始使用",
                    BTN_PRIMARY,
                    12.8,
                    WEIGHT_SEMI_BOLD,
                    rgba(255, 255, 255, 1.0),
                );
            }

            // Checkboxes controlling post-update automatic popups
            draw_checkbox(
                CHECK_NO_CHANGELOG,
                !state.settings.show_changelog_after_update,
                "更新后不再自动弹出更新窗口",
            );
            draw_checkbox(
                CHECK_NO_TUTORIAL,
                !state.settings.show_tutorial_after_update,
                "更新后不再自动弹出教程",
            );
        }
        Mode::UpdateCheck(UpdateCheckOutcome::Available(release)) => {
            draw_text(
                &format!("发现新版本 v{}", release.version),
                (28.0, 24.0, 560.0, 32.0),
                21.0,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.96),
            );
            draw_text(
                &format!(
                    "当前版本 v{CURRENT_VERSION}  →  最新版本 v{}",
                    release.version
                ),
                (28.0, 58.0, 560.0, 22.0),
                13.0,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.68),
            );
            draw_round(
                (28.0, 96.0, 564.0, 412.0),
                8.0,
                rgba(32, 36, 44, 1.0),
                Some(rgba(255, 255, 255, 0.12)),
            );
            let clip = D2D_RECT_F {
                left: 44.0 * s,
                top: 112.0 * s,
                right: 576.0 * s,
                bottom: 492.0 * s,
            };
            unsafe {
                target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            let max_scroll = (release.notes.lines().count().max(1) as f32 * 24.0 - 380.0).max(0.0);
            let clamped = state.scroll_dip.clamp(0.0, max_scroll);
            draw_text(
                &release.notes,
                (46.0, 114.0 - clamped, 528.0, 400.0 + max_scroll),
                13.0,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.88),
            );
            unsafe {
                target.PopAxisAlignedClip();
            }

            if state.dl.active {
                let done = state.dl.downloaded.load(Ordering::Acquire);
                let tot = state.dl.total.load(Ordering::Acquire).max(1);
                let pct = ((done as f64 / tot as f64) * 100.0).clamp(0.0, 100.0);
                draw_round((28.0, 524.0, 564.0, 8.0), 4.0, rgba(46, 52, 62, 1.0), None);
                draw_round(
                    (28.0, 524.0, (564.0 * (pct as f32 / 100.0)).max(8.0), 8.0),
                    4.0,
                    accent,
                    None,
                );
                draw_text(
                    &format!(
                        "正在下载更新… {:.0}% ({:.2} MB / {:.2} MB)",
                        pct,
                        done as f64 / 1_048_576.0,
                        tot as f64 / 1_048_576.0
                    ),
                    (28.0, 538.0, 564.0, 22.0),
                    12.0,
                    WEIGHT_NORMAL,
                    rgba(180, 212, 248, 0.90),
                );
            } else if let Some(err) = &state.dl.error {
                draw_text(
                    &format!("下载失败：{err}"),
                    (28.0, 528.0, 564.0, 32.0),
                    12.2,
                    WEIGHT_NORMAL,
                    rgba(255, 138, 128, 0.95),
                );
            } else {
                draw_text(
                    "更新将自动保留您的设置、磁贴布局与快捷方式，完成后自动弹出更新日志与教程。",
                    (28.0, 528.0, 564.0, 30.0),
                    12.0,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.60),
                );
            }

            if !state.dl.active {
                draw_round(
                    BTN_LATER,
                    4.0,
                    rgba(38, 42, 49, 1.0),
                    Some(rgba(255, 255, 255, 0.14)),
                );
                draw_center(
                    "稍后提醒",
                    BTN_LATER,
                    12.5,
                    WEIGHT_NORMAL,
                    rgba(255, 255, 255, 0.80),
                );
                draw_checkbox(
                    CHECK_AVAIL_POPUP,
                    state.settings.show_changelog_after_update,
                    "更新后弹出更新窗口",
                );
            }
            draw_round(
                BTN_SECONDARY,
                4.0,
                rgba(44, 48, 56, 1.0),
                Some(rgba(255, 255, 255, 0.16)),
            );
            draw_center(
                if state.dl.active {
                    "取消下载"
                } else {
                    "打开发布页"
                },
                BTN_SECONDARY,
                12.8,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.90),
            );
            let primary_fill = if state.dl.active {
                rgba(60, 66, 78, 1.0)
            } else {
                accent
            };
            draw_round(BTN_PRIMARY, 4.0, primary_fill, None);
            draw_center(
                if state.dl.active {
                    "下载中…"
                } else if release.setup_url.is_some() {
                    "立即下载更新"
                } else {
                    "前往下载"
                },
                BTN_PRIMARY,
                12.8,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 1.0),
            );
        }
        Mode::UpdateCheck(UpdateCheckOutcome::UpToDate { latest }) => {
            let fy = mode_footer_y(&state.mode);
            let check_rect = rect_uptodate_check(fy);
            let sec_rect = rect_secondary(fy);
            let pri_rect = rect_primary(fy);
            let status_msg = if is_same_version(latest, CURRENT_VERSION) {
                format!("Bicktop v{CURRENT_VERSION} 已是最新版本")
            } else {
                format!("当前版本 v{CURRENT_VERSION} 已是最新（正式版最新 v{latest}）")
            };
            draw_text(
                "当前已是最新版本",
                (28.0, 22.0, 560.0, 32.0),
                21.0,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.96),
            );
            draw_round(
                (28.0, 74.0, 564.0, 140.0),
                8.0,
                rgba(32, 36, 44, 1.0),
                Some(rgba(255, 255, 255, 0.12)),
            );
            unsafe {
                brush.SetColor(&accent);
                target.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2::new(72.0 * s, 144.0 * s),
                        radiusX: 22.0 * s,
                        radiusY: 22.0 * s,
                    },
                    &brush,
                );
            }
            draw_center(
                "✓",
                (50.0, 122.0, 44.0, 44.0),
                20.0,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 1.0),
            );
            draw_text(
                &status_msg,
                (112.0, 120.0, 456.0, 26.0),
                14.5,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.94),
            );
            draw_text(
                "你可以随时在下方查看当前版本的更新日志与手势教程。",
                (112.0, 152.0, 456.0, 24.0),
                12.5,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.68),
            );
            draw_checkbox(
                check_rect,
                state.settings.show_changelog_after_update,
                "更新后自动弹出更新窗口",
            );
            draw_round(
                sec_rect,
                4.0,
                rgba(44, 48, 56, 1.0),
                Some(rgba(255, 255, 255, 0.16)),
            );
            draw_center(
                "查看更新日志",
                sec_rect,
                12.8,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.90),
            );
            draw_round(pri_rect, 4.0, accent, None);
            draw_center(
                "确定",
                pri_rect,
                12.8,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 1.0),
            );
        }
        Mode::UpdateCheck(UpdateCheckOutcome::Failed(err)) => {
            let fy = mode_footer_y(&state.mode);
            let sec_rect = rect_secondary(fy);
            let pri_rect = rect_primary(fy);
            draw_text(
                "检查更新失败",
                (28.0, 22.0, 560.0, 32.0),
                21.0,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 0.96),
            );
            draw_round(
                (28.0, 74.0, 564.0, 140.0),
                8.0,
                rgba(38, 32, 34, 1.0),
                Some(rgba(232, 92, 78, 0.45)),
            );
            draw_text(
                err,
                (48.0, 100.0, 524.0, 92.0),
                13.5,
                WEIGHT_NORMAL,
                rgba(255, 210, 206, 0.92),
            );
            draw_round(
                sec_rect,
                4.0,
                rgba(44, 48, 56, 1.0),
                Some(rgba(255, 255, 255, 0.16)),
            );
            draw_center(
                "打开发布页",
                sec_rect,
                12.8,
                WEIGHT_NORMAL,
                rgba(255, 255, 255, 0.90),
            );
            draw_round(pri_rect, 4.0, accent, None);
            draw_center(
                "关闭",
                pri_rect,
                12.8,
                WEIGHT_SEMI_BOLD,
                rgba(255, 255, 255, 1.0),
            );
        }
    }

    let pixels = surface.finish()?;
    blit_bgra(state.hwnd, width, height, &pixels);
    Ok(())
}

fn work_area_rect() -> RECT {
    let mut area = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut area as *mut RECT).cast()),
            Default::default(),
        );
    }
    area
}

fn adjusted_outer_size(
    width_dip: f32,
    height_dip: f32,
    scale: f32,
    style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
    ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
    dpi: u32,
) -> (i32, i32) {
    let mut outer = RECT {
        left: 0,
        top: 0,
        right: (width_dip * scale).round() as i32,
        bottom: (height_dip * scale).round() as i32,
    };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut outer, style, false, ex_style, dpi) };
    (outer.right - outer.left, outer.bottom - outer.top)
}

fn centered_work_area_pos(anchor_hwnd: HWND, w: i32, h: i32) -> (i32, i32) {
    let area = work_area_rect();
    let mut pr = RECT::default();
    let use_anchor = !anchor_hwnd.0.is_null()
        && unsafe { IsWindowVisible(anchor_hwnd).as_bool() }
        && unsafe { GetWindowRect(anchor_hwnd, &mut pr) }.is_ok()
        && (pr.right - pr.left) >= 120
        && (pr.bottom - pr.top) >= 120;
    let raw_x = if use_anchor {
        pr.left + ((pr.right - pr.left) - w) / 2
    } else {
        area.left + ((area.right - area.left) - w) / 2
    };
    let raw_y = if use_anchor {
        pr.top + ((pr.bottom - pr.top) - h) / 2
    } else {
        area.top + ((area.bottom - area.top) - h) / 2
    };
    let x = raw_x.clamp(area.left + 8, (area.right - w - 8).max(area.left + 8));
    let y = raw_y.clamp(area.top + 8, (area.bottom - h - 8).max(area.top + 8));
    (x, y)
}

fn resize_dialog_for_mode(state: &mut State) {
    let dpi = unsafe { GetDpiForWindow(state.hwnd) }.max(96);
    let scale = dpi as f32 / 96.0;
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let ex_style = WS_EX_TOOLWINDOW | WS_EX_DLGMODALFRAME;
    let (w, h) = adjusted_outer_size(
        WIDTH_DIP,
        mode_height_dip(&state.mode),
        scale,
        style,
        ex_style,
        dpi,
    );
    let (x, y) = centered_work_area_pos(state.hwnd, w, h);
    state.surface = None;
    unsafe {
        let _ = SetWindowPos(state.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_dialog_layout_fits_uptodate_and_failed_modes() {
        let up = Mode::UpdateCheck(UpdateCheckOutcome::UpToDate {
            latest: CURRENT_VERSION.to_owned(),
        });
        assert_eq!(mode_height_dip(&up), COMPACT_HEIGHT_DIP);
        assert_eq!(mode_footer_y(&up), COMPACT_FOOTER_Y);
        assert!(
            rect_primary(COMPACT_FOOTER_Y).1 + rect_primary(COMPACT_FOOTER_Y).3
                < COMPACT_HEIGHT_DIP
        );

        let avail = Mode::UpdateCheck(UpdateCheckOutcome::Available(ReleaseInfo {
            version: "9.9.9".to_owned(),
            tag_name: "v9.9.9".to_owned(),
            title: "test".to_owned(),
            notes: "notes".to_owned(),
            html_url: RELEASES_PAGE_URL.to_owned(),
            setup_url: None,
            setup_size: 0,
        }));
        assert_eq!(mode_height_dip(&avail), HEIGHT_DIP);
        assert_eq!(mode_footer_y(&avail), FOOTER_Y);
    }
}
