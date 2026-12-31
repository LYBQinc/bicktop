use std::cell::RefCell;
use std::mem::size_of;
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use bicktop_core::{CustomHotkey, Settings};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT,
    MOD_CONTROL, MOD_SHIFT, MOD_WIN, RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY,
    VK_LWIN, VK_NONAME, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, PostMessageW, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_QUIT,
};

const START_HOTKEY_ID: i32 = 0x4254;
const INJECTED_MARKER: usize = 0x4249_4354_5550_3747;
const WIN_PENDING_NONE: u8 = 0;
const WIN_PENDING_LEFT: u8 = 1;
const WIN_PENDING_RIGHT: u8 = 2;
const WIN_PENDING_COMBO: u8 = 3;
const WIN_PENDING_SEARCH: u8 = 4;

static HOOK_TARGET: AtomicIsize = AtomicIsize::new(0);
static WIN_PENDING: AtomicU8 = AtomicU8::new(WIN_PENDING_NONE);

struct HookRuntime {
    thread_id: u32,
    join: JoinHandle<()>,
}

#[derive(Default)]
struct ActiveInput {
    hwnd: isize,
    hotkey: bool,
    requested_hotkey: CustomHotkey,
    hook: Option<HookRuntime>,
    visible: bool,
    exit_pending: bool,
    collapse_requested: bool,
    foreground_grace: Option<std::time::Instant>,
    blur_hide_on_start_until: Option<std::time::Instant>,
}

thread_local! {
    static ACTIVE: RefCell<ActiveInput> = RefCell::new(ActiveInput::default());
}

pub fn activate(hwnd: HWND, settings: &Settings) -> Result<(), String> {
    let (visible, exit_pending, collapse_requested) = ACTIVE.with(|active| {
        let active = active.borrow();
        (
            active.visible,
            active.exit_pending,
            active.collapse_requested,
        )
    });
    deactivate();
    let hook_requested =
        settings.run_mode == bicktop_core::RunMode::Start && settings.start_win_key_enabled;
    let hotkey = match register_backup_hotkey(hwnd, settings.custom_start_hotkey) {
        Ok(registered) => registered,
        Err(_) if hook_requested => {
            crate::logging::event("start-hotkey.register.failed", &[]);
            false
        }
        Err(error) => return Err(error),
    };
    let hook = if hook_requested {
        match spawn_keyboard_hook(hwnd) {
            Ok(hook) => Some(hook),
            Err(error) => {
                unregister_backup_hotkey(hwnd, hotkey);
                return Err(error);
            }
        }
    } else {
        None
    };
    ACTIVE.with(|active| {
        *active.borrow_mut() = ActiveInput {
            hwnd: hwnd.0 as isize,
            hotkey,
            requested_hotkey: settings.custom_start_hotkey,
            hook,
            visible,
            exit_pending,
            collapse_requested,
            foreground_grace: None,
            blur_hide_on_start_until: None,
        };
    });
    Ok(())
}

pub fn deactivate() {
    let previous = ACTIVE.with(|active| std::mem::take(&mut *active.borrow_mut()));
    if previous.hotkey && previous.hwnd != 0 {
        // SAFETY: The handle and hotkey id were registered by this module on this UI thread.
        let _ = unsafe { UnregisterHotKey(Some(HWND(previous.hwnd as *mut _)), START_HOTKEY_ID) };
    }
    if let Some(hook) = previous.hook {
        // SAFETY: The thread id belongs to our live hook thread. WM_QUIT exits its GetMessage loop.
        let _ = unsafe { PostThreadMessageW(hook.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = hook.join.join();
    }
    HOOK_TARGET.store(0, Ordering::Release);
    WIN_PENDING.store(WIN_PENDING_NONE, Ordering::Release);
}

pub fn maintain(hwnd: HWND, settings: &Settings) {
    let restart = ACTIVE.with(|active| {
        let active = active.borrow();
        active.hwnd != hwnd.0 as isize
            || active.requested_hotkey != settings.custom_start_hotkey
            || active
                .hook
                .as_ref()
                .is_some_and(|hook| hook.join.is_finished())
            || (!settings.start_win_key_enabled && active.hook.is_some())
            || (settings.run_mode == bicktop_core::RunMode::Start
                && settings.start_win_key_enabled
                && active.hook.is_none())
    });
    if restart && let Err(error) = activate(hwnd, settings) {
        eprintln!("重新安装开始模式热键或钩子失败：{error}");
    }
}

pub fn is_visible() -> bool {
    ACTIVE.with(|active| active.borrow().visible)
}

pub fn hook_installed() -> bool {
    ACTIVE.with(|active| active.borrow().hook.is_some())
}

pub fn is_exit_pending() -> bool {
    ACTIVE.with(|active| active.borrow().exit_pending)
}

pub fn begin_show() {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        active.visible = true;
        active.exit_pending = false;
        active.blur_hide_on_start_until = None;
        // ShowWindow can synchronously deliver WM_KILLFOCUS before the foreground call returns.
        active.foreground_grace =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
    });
}

pub fn confirm_foreground() {
    ACTIVE.with(|active| active.borrow_mut().foreground_grace = None);
}

pub fn take_failed_foreground_grace() -> bool {
    ACTIVE.with(|active| {
        let grace = active.borrow_mut().foreground_grace.take();
        grace.is_some_and(|deadline| std::time::Instant::now() <= deadline)
    })
}

pub fn begin_hide() {
    ACTIVE.with(|active| active.borrow_mut().exit_pending = true);
}

pub fn mark_blur_hide_if_on_start() {
    if crate::window::taskbar_host::is_cursor_on_start_button() {
        ACTIVE.with(|active| {
            active.borrow_mut().blur_hide_on_start_until =
                Some(std::time::Instant::now() + std::time::Duration::from_millis(800));
        });
    }
}

pub fn consume_blur_hide_on_start() -> bool {
    let deadline = ACTIVE.with(|active| active.borrow_mut().blur_hide_on_start_until.take());
    deadline.is_some_and(|d| {
        std::time::Instant::now() <= d && crate::window::taskbar_host::is_cursor_on_start_button()
    })
}

pub fn finish_hide() {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        active.visible = false;
        active.exit_pending = false;
    });
}

pub fn cancel_hide_for_refresh() -> bool {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        if active.visible && active.exit_pending {
            active.exit_pending = false;
            true
        } else {
            false
        }
    })
}

pub fn request_collapse() {
    ACTIVE.with(|active| active.borrow_mut().collapse_requested = true);
}

pub fn take_collapse_request() -> bool {
    ACTIVE.with(|active| std::mem::take(&mut active.borrow_mut().collapse_requested))
}

fn register_backup_hotkey(hwnd: HWND, hotkey: CustomHotkey) -> Result<bool, String> {
    if !hotkey.is_enabled() {
        return Ok(false);
    }
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    if hotkey.ctrl {
        modifiers |= MOD_CONTROL;
    }
    if hotkey.alt {
        modifiers |= MOD_ALT;
    }
    if hotkey.shift {
        modifiers |= MOD_SHIFT;
    }
    if hotkey.win {
        modifiers |= MOD_WIN;
    }
    // SAFETY: hwnd is the live UI window and the id is reserved inside this module.
    unsafe { RegisterHotKey(Some(hwnd), START_HOTKEY_ID, modifiers, u32::from(hotkey.vk)) }
        .map(|()| true)
        .map_err(|error| format!("注册开始模式备用热键失败：{error}"))
}

fn unregister_backup_hotkey(hwnd: HWND, registered: bool) {
    if !registered {
        return;
    }
    // SAFETY: The handle and id were reserved by this module on this UI thread.
    let _ = unsafe { UnregisterHotKey(Some(hwnd), START_HOTKEY_ID) };
}

fn spawn_keyboard_hook(hwnd: HWND) -> Result<HookRuntime, String> {
    HOOK_TARGET.store(hwnd.0 as isize, Ordering::Release);
    WIN_PENDING.store(WIN_PENDING_NONE, Ordering::Release);
    let (sender, receiver) = mpsc::channel();
    let join = std::thread::spawn(move || {
        // SAFETY: This dedicated thread owns the low-level hook for its entire message loop.
        let hook = unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(keyboard_hook),
                GetModuleHandleW(None)
                    .ok()
                    .map(|module| windows::Win32::Foundation::HINSTANCE(module.0)),
                0,
            )
        };
        let Ok(hook) = hook else {
            let _ = sender.send(Err("安装 Win 键低层钩子失败".to_owned()));
            return;
        };
        // SAFETY: Returns the numeric id of this live hook thread.
        let thread_id = unsafe { GetCurrentThreadId() };
        let _ = sender.send(Ok(thread_id));
        let mut message = MSG::default();
        // SAFETY: The per-thread message queue is created by SetWindowsHookExW.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
        // SAFETY: The hook was installed above on this thread and is removed exactly once.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    });
    match receiver.recv() {
        Ok(Ok(thread_id)) => Ok(HookRuntime { thread_id, join }),
        Ok(Err(error)) => {
            let _ = join.join();
            Err(error)
        }
        Err(_) => {
            let _ = join.join();
            Err("Win 键钩子线程启动失败".to_owned())
        }
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        // SAFETY: Chaining an unconsumed low-level event is required by the hook contract.
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    // SAFETY: For a non-negative WH_KEYBOARD_LL callback, lparam points to KBDLLHOOKSTRUCT.
    let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
    if event.dwExtraInfo == INJECTED_MARKER {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let is_key_up = wparam.0 == 0x0101 || wparam.0 == 0x0105;
    let is_left_win = event.vkCode == u32::from(VK_LWIN.0);
    let is_right_win = event.vkCode == u32::from(VK_RWIN.0);
    if is_left_win || is_right_win {
        if !is_key_up {
            if WIN_PENDING.load(Ordering::Acquire) == WIN_PENDING_NONE {
                WIN_PENDING.store(
                    if is_left_win {
                        WIN_PENDING_LEFT
                    } else {
                        WIN_PENDING_RIGHT
                    },
                    Ordering::Release,
                );
            }
            return LRESULT(1);
        }
        match WIN_PENDING.swap(WIN_PENDING_NONE, Ordering::AcqRel) {
            WIN_PENDING_LEFT | WIN_PENDING_RIGHT => {
                inject_marked_key(VK_NONAME, false);
                inject_marked_key(VK_NONAME, true);
                let target = HOOK_TARGET.load(Ordering::Acquire);
                if target != 0 {
                    let _ = unsafe {
                        PostMessageW(
                            Some(HWND(target as *mut _)),
                            crate::window::WM_APP_START_TOGGLE,
                            WPARAM(0),
                            LPARAM(0),
                        )
                    };
                }
            }
            WIN_PENDING_COMBO => {
                inject_marked_key(if is_left_win { VK_LWIN } else { VK_RWIN }, true);
            }
            WIN_PENDING_SEARCH => {
                inject_marked_key(VK_NONAME, false);
                inject_marked_key(VK_NONAME, true);
            }
            _ => {}
        }
        return LRESULT(1);
    }
    let pending_now = WIN_PENDING.load(Ordering::Acquire);
    // Intercept Win+S / Win+Q directly to open Bicktop's system search.
    if (pending_now == WIN_PENDING_LEFT || pending_now == WIN_PENDING_RIGHT)
        && (event.vkCode == 0x53 || event.vkCode == 0x51)
    {
        if !is_key_up {
            WIN_PENDING.store(WIN_PENDING_SEARCH, Ordering::Release);
            let target = HOOK_TARGET.load(Ordering::Acquire);
            if target != 0 {
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(target as *mut _)),
                        crate::window::WM_APP_OPEN_SEARCH,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
        }
        return LRESULT(1);
    }
    if pending_now == WIN_PENDING_SEARCH && (event.vkCode == 0x53 || event.vkCode == 0x51) {
        return LRESULT(1);
    }
    // Intercept lone Ctrl+Esc (never touch Ctrl+Shift+Esc for Task Manager).
    if event.vkCode == 0x1B && pending_now == WIN_PENDING_NONE {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
        };
        let ctrl = unsafe { GetAsyncKeyState(i32::from(VK_CONTROL.0)) } < 0;
        let shift = unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) } < 0;
        let alt = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) } < 0;
        if ctrl && !shift && !alt {
            if !is_key_up {
                let target = HOOK_TARGET.load(Ordering::Acquire);
                if target != 0 {
                    let _ = unsafe {
                        PostMessageW(
                            Some(HWND(target as *mut _)),
                            crate::window::WM_APP_START_TOGGLE,
                            WPARAM(0),
                            LPARAM(0),
                        )
                    };
                }
            }
            return LRESULT(1);
        }
    }
    if !is_key_up && pending_now != WIN_PENDING_NONE && pending_now != WIN_PENDING_SEARCH {
        let pending = WIN_PENDING.swap(WIN_PENDING_COMBO, Ordering::AcqRel);
        if pending != WIN_PENDING_COMBO && pending != WIN_PENDING_SEARCH {
            inject_marked_key(
                if pending == WIN_PENDING_LEFT {
                    VK_LWIN
                } else {
                    VK_RWIN
                },
                false,
            );
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn inject_marked_key(key: VIRTUAL_KEY, key_up: bool) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: 0,
                dwFlags: if key_up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                time: 0,
                dwExtraInfo: INJECTED_MARKER,
            },
        },
    };
    // SAFETY: input is a fully initialized INPUT with the size required by SendInput.
    let _ = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

/// Opens the native Windows Start Menu Search (`Win+S`). Inputs carry
/// `INJECTED_MARKER` so Bicktop's own low-level Win-key hook lets them pass
/// straight through to Windows Shell.
pub fn launch_windows_start_search() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_S;
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_S,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_S,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
    ];
    // SAFETY: All four INPUT structs are fully initialized for SendInput.
    let _ = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// Opens the native Windows Power User menu (`Win+X`) for right-clicking the
/// hosted taskbar Start button. Carries `INJECTED_MARKER` so our hook lets it pass.
pub fn launch_windows_win_x() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_X;
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_X,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_X,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: INJECTED_MARKER,
                },
            },
        },
    ];
    // SAFETY: All four INPUT structs are fully initialized for SendInput.
    let _ = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_mode_hotkey_modifiers_and_injected_marker_are_stable() {
        assert_ne!(INJECTED_MARKER, 0);
        assert_eq!(START_HOTKEY_ID, 0x4254);
        assert_ne!(VK_LWIN.0, VK_RWIN.0);
        assert_eq!(WIN_PENDING_NONE, 0);
    }
}
