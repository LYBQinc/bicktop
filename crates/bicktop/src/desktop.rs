use windows::Win32::Foundation::{
    COLORREF, GetLastError, HANDLE, HWND, LPARAM, NO_ERROR, RECT, SetLastError,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GW_HWNDNEXT, GWL_EXSTYLE, GWL_STYLE, GetClassNameW,
    GetClientRect, GetParent, GetWindow, GetWindowLongPtrW, IsWindow, LWA_ALPHA, SMTO_NORMAL,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW,
    SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::presenter::{PresentError, Presenter};
use crate::render::Frame;

const WM_SPAWN_WORKER: u32 = 0x052c;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HostKind {
    RaisedProgman,
    ClassicWorkerW,
}

#[derive(Clone, Copy, Debug)]
struct DesktopHost {
    kind: HostKind,
    parent: HWND,
    order_after: Option<HWND>,
}

/// Owns the relationship between Bicktop and Explorer's desktop host.
///
/// The raised Windows desktop exposes `Progman` with
/// `WS_EX_NOREDIRECTIONBITMAP` and a layered `SHELLDLL_DefView` child.
/// Bicktop is mounted as the top child of `DefView`: it replaces the legacy
/// icon surface while remaining below every ordinary application window and
/// the taskbar. Older desktops use the WorkerW host discovered after
/// `Progman` creates one.
#[derive(Default)]
pub struct DesktopRuntime {
    hwnd: Option<HWND>,
    host: Option<DesktopHost>,
    presenter: Option<Presenter>,
    presenter_revision: u64,
}

impl DesktopRuntime {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn set_presenter(&mut self, presenter: Option<Presenter>) {
        if self.presenter.is_none() && presenter.is_none() {
            return;
        }
        self.presenter = presenter;
        self.presenter_revision = self.presenter_revision.wrapping_add(1);
    }

    #[must_use]
    pub fn presenter_revision(&self) -> u64 {
        self.presenter_revision
    }

    #[must_use]
    #[cfg(test)]
    pub fn uses_compositor(&self) -> bool {
        self.host
            .is_some_and(|host| host.kind == HostKind::RaisedProgman)
    }

    #[must_use]
    #[cfg(test)]
    pub fn strategy_label(&self) -> Option<&'static str> {
        self.presenter
            .as_ref()
            .map(|presenter| presenter.strategy().label())
    }

    pub fn attach(&mut self, hwnd: HWND) -> Result<(), String> {
        self.detach(hwnd);
        let result = self.attach_inner(hwnd);
        if let Err(error) = result {
            if self.host.is_some() {
                self.detach(hwnd);
            } else {
                self.clear_embedded_styles(hwnd);
                self.hwnd = None;
            }
            return Err(error);
        }
        Ok(())
    }

    fn attach_inner(&mut self, hwnd: HWND) -> Result<(), String> {
        let host = find_desktop_host()?;
        let parent = host.parent;
        let raised = host.kind == HostKind::RaisedProgman;

        // SAFETY: `hwnd` belongs to this UI thread and `parent` was returned
        // by a successful top-level window lookup.
        unsafe {
            let mut ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize;
            if raised {
                // The raised desktop has no GDI redirection surface. The
                // layered child plus DirectComposition swap chain is the
                // supported presentation path.
                ex_style |= WS_EX_LAYERED.0 as usize;
            } else {
                ex_style &= !(WS_EX_LAYERED.0 as usize);
            }
            ex_style |= WS_EX_TOOLWINDOW.0 as usize;
            ex_style |= WS_EX_NOACTIVATE.0 as usize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as isize);
            if raised {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)
                    .map_err(|error| format!("设置分层桌面窗口失败：{error}"))?;
            }
        }

        set_child_style(hwnd);

        // SetParent returns the previous parent. On a top-level window that
        // value is NULL even on success, while windows-rs maps NULL to Err.
        // Clear LastError first so a genuine failure remains distinguishable.
        // SAFETY: Both handles are live and the previous LastError is reset
        // before this API call.
        unsafe {
            SetLastError(NO_ERROR);
        }
        // SAFETY: Both handles are live during attach on the owning UI thread.
        let set_parent = unsafe { SetParent(hwnd, Some(parent)) };
        // SAFETY: Reading thread-local LastError has no preconditions.
        let parent_error = unsafe { GetLastError() };
        if let Err(error) = set_parent
            && parent_error != NO_ERROR
        {
            return Err(format!("挂载到桌面宿主失败：{error}"));
        }

        self.hwnd = Some(hwnd);
        self.host = Some(host);

        // Some shells rewrite styles while reparenting; reapply after SetParent.
        set_child_style(hwnd);
        if raised {
            // SAFETY: The layered attribute was enabled above on this HWND.
            let _ = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA) };
        }

        let (width, height) = self.layout()?;

        // SAFETY: `hwnd` is now a live child of `parent` and the dimensions
        // come from the host's client rectangle.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                host.order_after,
                0,
                0,
                width,
                height,
                SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .map_err(|error| format!("显示桌面内嵌窗口失败：{error}"))?;
        }

        let presenter = Presenter::create(hwnd, width as u32, height as u32).map_err(|error| {
            if raised {
                format!("现代桌面合成器不可用：{error}")
            } else {
                format!("桌面呈现器不可用：{error}")
            }
        })?;
        self.set_presenter(Some(presenter));

        Ok(())
    }

    pub fn detach(&mut self, hwnd: HWND) {
        self.set_presenter(None);
        let had_host = self.host.take().is_some();
        self.hwnd = None;
        if !had_host {
            return;
        }

        // SAFETY: During a mode switch or rollback, `hwnd` is still live.
        // Clearing the parent and embedded styles leaves the caller free to
        // install the normal top-level window styles.
        unsafe {
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = SetParent(hwnd, None);
            }
        }
        self.clear_embedded_styles(hwnd);
    }

    fn clear_embedded_styles(&self, hwnd: HWND) {
        // SAFETY: During a mode switch or rollback, `hwnd` is still live.
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return;
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as usize;
            let embedded_ex = WS_EX_LAYERED.0 as usize
                | WS_EX_TOOLWINDOW.0 as usize
                | WS_EX_NOACTIVATE.0 as usize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex_style & !embedded_ex) as isize);
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as usize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, (style & !(WS_CHILD.0 as usize)) as isize);
        }
    }

    /// Releases references without making Win32 calls. Used from `WM_DESTROY`,
    /// after the window can no longer be reparented.
    pub fn release(&mut self) {
        self.set_presenter(None);
        self.host = None;
        self.hwnd = None;
    }

    fn layout(&mut self) -> Result<(i32, i32), String> {
        let Some(host) = self.host else {
            return Err("窗口尚未挂载到桌面".to_owned());
        };
        let Some(hwnd) = self.hwnd else {
            return Err("桌面窗口句柄不可用".to_owned());
        };
        let (width, height) = client_size(host.parent)?;

        // SAFETY: The child and host handles are live. With no `order_after`
        // window, SetWindowPos places Bicktop at the top of the host's child
        // z-order, covering the legacy icon surface while staying underneath
        // ordinary top-level windows and the taskbar.
        unsafe {
            SetWindowPos(hwnd, host.order_after, 0, 0, width, height, SWP_NOACTIVATE)
                .map_err(|error| format!("调整桌面内嵌窗口失败：{error}"))?;
        }
        Ok((width, height))
    }

    pub fn maintain(&mut self, hwnd: HWND) -> Result<(), String> {
        let Some(host) = self.host else {
            return Ok(());
        };

        // SAFETY: host.parent is a handle previously observed by this runtime;
        // IsWindow safely reports whether it is still live.
        let host_live = unsafe { IsWindow(Some(host.parent)).as_bool() };
        // SAFETY: hwnd is the live embedded window owned by this UI thread.
        let parent_matches = unsafe {
            GetParent(hwnd)
                .map(|parent| parent.0 == host.parent.0)
                .unwrap_or(false)
        };
        let order_live = host.order_after.is_none_or(|order_after| {
            // SAFETY: Reading IsWindow only validates the previously observed handle.
            unsafe { IsWindow(Some(order_after)).as_bool() }
        });

        if !host_live || !parent_matches || !order_live {
            self.detach(hwnd);
            return self.attach(hwnd);
        }

        let (width, height) = self.layout()?;
        if !self
            .presenter
            .as_ref()
            .is_some_and(|presenter| presenter.matches_dimensions(width as u32, height as u32))
        {
            self.set_presenter(None);
        }
        Ok(())
    }

    pub fn present_frame(&mut self, frame: &Frame, synced: bool) -> Result<(), String> {
        let Some(hwnd) = self.hwnd else {
            return Err("桌面窗口句柄不可用".to_owned());
        };

        let width = frame.width();
        let height = frame.height();

        // The presenter owns a fixed-size staging texture. Recreate it when
        // the host client area changes (display/DPI change or Explorer reset).
        let presenter_matches_frame = self
            .presenter
            .as_ref()
            .is_some_and(|presenter| presenter.matches_dimensions(width, height));
        if !presenter_matches_frame {
            let presenter = Presenter::create(hwnd, width, height)?;
            self.set_presenter(Some(presenter));
        }

        let result = present_with_sync(
            self.presenter
                .as_ref()
                .expect("presenter was created above"),
            frame,
            synced,
        );
        match result {
            Ok(()) => Ok(()),
            Err(PresentError::Other(error)) => {
                self.set_presenter(None);
                Err(format!("合成呈现失败：{error}"))
            }
            Err(PresentError::DeviceLost) => {
                // Drop every device-bound resource before rebuilding on the
                // same HWND, then retry exactly once for this paint.
                self.set_presenter(None);
                let presenter = Presenter::create(hwnd, width, height)
                    .map_err(|error| format!("图形设备丢失，重新创建呈现器失败：{error}"))?;
                self.set_presenter(Some(presenter));
                match present_with_sync(
                    self.presenter
                        .as_ref()
                        .expect("retry presenter was created above"),
                    frame,
                    synced,
                ) {
                    Ok(()) => Ok(()),
                    Err(PresentError::DeviceLost) => {
                        self.set_presenter(None);
                        Err("图形设备丢失，重建后重试仍失败".to_owned())
                    }
                    Err(PresentError::Other(error)) => {
                        self.set_presenter(None);
                        Err(format!("图形设备恢复后的呈现失败：{error}"))
                    }
                }
            }
        }
    }
    #[must_use]
    pub fn frame_latency_waitable(&self) -> Option<HANDLE> {
        self.presenter
            .as_ref()
            .and_then(Presenter::frame_latency_waitable)
    }
}

fn present_with_sync(
    presenter: &Presenter,
    frame: &Frame,
    synced: bool,
) -> Result<(), PresentError> {
    if synced {
        presenter.present_synced(frame)
    } else {
        presenter.present(frame)
    }
}

fn set_child_style(hwnd: HWND) {
    let style = WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN;
    // SAFETY: `hwnd` is a live window owned by this thread.
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, style.0 as isize);
    }
}

fn client_size(hwnd: HWND) -> Result<(i32, i32), String> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid out pointer and `hwnd` is the desktop host.
    unsafe { GetClientRect(hwnd, &mut rect) }
        .map_err(|error| format!("读取桌面宿主尺寸失败：{error}"))?;
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return Err("桌面宿主尺寸无效".to_owned());
    }
    Ok((width, height))
}

fn find_desktop_host() -> Result<DesktopHost, String> {
    // SAFETY: Class names are static UTF-16 strings. `Progman` always belongs
    // to the current interactive desktop.
    let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }
        .map_err(|error| format!("找不到桌面 Progman 窗口：{error}"))?;
    if progman.0.is_null() {
        return Err("找不到桌面 Progman 窗口".to_owned());
    }

    // SAFETY: `progman` is live. A direct DefView child plus
    // WS_EX_NOREDIRECTIONBITMAP identifies the modern raised desktop.
    let direct_defview =
        // SAFETY: progman remains live and the class name is a static string.
        unsafe { FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
            .ok()
            .filter(|hwnd| !hwnd.0.is_null());
    // SAFETY: Reading an extended style does not modify the window.
    let ex_style = unsafe { GetWindowLongPtrW(progman, GWL_EXSTYLE) } as usize;
    let has_no_redirection = ex_style & WS_EX_NOREDIRECTIONBITMAP.0 as usize != 0;
    if has_no_redirection && let Some(defview) = direct_defview {
        return Ok(DesktopHost {
            kind: HostKind::RaisedProgman,
            // DefView is the desktop's topmost Progman child. Mounting above
            // its SysListView32 child makes the tile surface interactive
            // directly, without low-level hooks intercepting Explorer input.
            parent: defview,
            order_after: None,
        });
    }

    // Ask Explorer to create the classic WorkerW host. This is harmless on
    // the raised desktop and is required on older/classic layouts.
    // SAFETY: `SendMessageTimeoutW` bounds the potentially cross-process call.
    let _ = unsafe {
        SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKER,
            windows::Win32::Foundation::WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1000,
            None,
        )
    };

    if let Some(workerw) = find_workerw_after_defview() {
        return Ok(DesktopHost {
            kind: HostKind::ClassicWorkerW,
            parent: workerw,
            order_after: None,
        });
    }

    if let Some(defview) = direct_defview.or_else(|| {
        // SAFETY: `progman` remains live across this lookup.
        unsafe { FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
            .ok()
            .filter(|hwnd| !hwnd.0.is_null())
    }) {
        return Ok(DesktopHost {
            kind: HostKind::ClassicWorkerW,
            parent: progman,
            order_after: Some(defview),
        });
    }

    Err("未找到可用的桌面宿主（Progman/WorkerW）".to_owned())
}

fn find_workerw_after_defview() -> Option<HWND> {
    let mut result = None;
    // SAFETY: The callback writes only to `result`, which lives for the
    // duration of the synchronous EnumWindows call.
    let _ = unsafe {
        EnumWindows(
            Some(enum_workerw),
            LPARAM((&mut result as *mut Option<HWND>) as isize),
        )
    };
    result
}

// SAFETY: Windows invokes this callback only for the synchronous EnumWindows call
// with a valid window handle and the LPARAM supplied by find_workerw_after_defview.
unsafe extern "system" fn enum_workerw(window: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` points to the stack `Option<HWND>` in
    // `find_workerw_after_defview` and EnumWindows is synchronous.
    let result = unsafe { &mut *(lparam.0 as *mut Option<HWND>) };
    // SAFETY: `window` is a live top-level window supplied by EnumWindows.
    let has_defview =
        // SAFETY: window is a live handle supplied by EnumWindows and the class name is static.
        unsafe { FindWindowExW(Some(window), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }
            .is_ok();

    if has_defview {
        // SAFETY: `window` is live for the duration of the enumeration callback.
        if let Ok(next) = unsafe { GetWindow(window, GW_HWNDNEXT) }
            && !next.0.is_null()
            && window_class(next) == "WorkerW"
        {
            *result = Some(next);
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: The buffer is valid for writes and `hwnd` is live.
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if length <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..length as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_class_rejects_missing_handle_without_panicking() {
        assert!(window_class(HWND::default()).is_empty());
    }

    #[test]
    fn default_runtime_is_detached_and_has_no_presenter() {
        let runtime = DesktopRuntime::new();
        assert!(!runtime.uses_compositor());
        assert!(runtime.strategy_label().is_none());
    }
}
