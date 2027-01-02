#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod install;
mod ui;

use std::cell::RefCell;
use std::path::PathBuf;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, CreateFontW, DeleteObject, FONT_CHARSET, FONT_CLIP_PRECISION,
    FONT_OUTPUT_PRECISION, FONT_QUALITY, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HFONT, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, BS_DEFPUSHBUTTON, BS_GROUPBOX, BS_PUSHBUTTON,
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EN_CHANGE, ES_AUTOHSCROLL,
    GetMessageW, GetSystemMetrics, IDYES, LoadCursorW, MB_ICONERROR, MB_ICONINFORMATION,
    MB_ICONQUESTION, MB_OK, MB_YESNO, MSG, PostQuitMessage, RegisterClassW, SM_CXSCREEN,
    SM_CYSCREEN, SW_SHOW, SendMessageW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_GROUP,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP,
};
use windows::core::w;

use install::{
    ConfigMode, InstallOptions, default_appdata_config_dir, default_install_dir,
    directory_requires_elevation, perform_install, perform_silent_update, perform_uninstall,
    run_elevated_cleanup_worker, run_elevated_deploy_worker,
};
use ui::{get_text, is_checked, make_control, pick_folder, set_checked, set_text, show_message};

const IDC_INSTALL_EDIT: usize = 101;
const IDC_INSTALL_BROWSE: usize = 102;
const IDC_CFG_APPDATA: usize = 201;
const IDC_CFG_PORTABLE: usize = 202;
const IDC_CFG_CUSTOM: usize = 203;
const IDC_CFG_EDIT: usize = 204;
const IDC_CFG_BROWSE: usize = 205;
const IDC_CHK_CONTEXT_MENU: usize = 501;
const IDC_CHK_STARTUP: usize = 502;
const IDC_CHK_SHORTCUT: usize = 503;
const IDC_CHK_LAUNCH: usize = 504;
const IDC_STATUS: usize = 601;
const IDC_BTN_INSTALL: usize = 701;
const IDC_BTN_CANCEL: usize = 702;
const BCM_SETSHIELD: u32 = 0x160C;

struct Controls {
    install_edit: HWND,
    cfg_appdata: HWND,
    cfg_portable: HWND,
    cfg_custom: HWND,
    cfg_edit: HWND,
    cfg_browse: HWND,
    chk_context_menu: HWND,
    chk_startup: HWND,
    chk_shortcut: HWND,
    chk_launch: HWND,
    btn_install: HWND,
    status: HWND,
    font: HFONT,
    title_font: HFONT,
}

thread_local! {
    static CONTROLS: RefCell<Option<Controls>> = const { RefCell::new(None) };
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    if let Some(pos) = args.iter().position(|arg| arg == "--elevated-deploy") {
        let Some(spec) = args.get(pos + 1) else {
            std::process::exit(1);
        };
        if run_elevated_deploy_worker(&PathBuf::from(spec)).is_err() {
            std::process::exit(1);
        }
        return;
    }
    if let Some(pos) = args.iter().position(|arg| arg == "--elevated-cleanup") {
        let Some(spec) = args.get(pos + 1) else {
            std::process::exit(1);
        };
        if run_elevated_cleanup_worker(&PathBuf::from(spec)).is_err() {
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|arg| arg == "--verify-payload") {
        if let Err(error) = install::verify_embedded_payloads() {
            eprintln!("payload verification failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|arg| arg == "--uninstall") {
        run_uninstall_flow();
        return;
    }
    if args.iter().any(|arg| arg == "--update") {
        let install_dir = args
            .iter()
            .position(|arg| arg == "--install-dir")
            .and_then(|idx| args.get(idx + 1))
            .map(PathBuf::from);
        if let Err(error) = perform_silent_update(install_dir) {
            show_message(
                "Bicktop 更新",
                &format!("更新失败：{error}"),
                MB_ICONERROR | MB_OK,
            );
            std::process::exit(1);
        }
        return;
    }
    if let Err(error) = run_installer_gui() {
        show_message("Bicktop 安装程序", &error, MB_ICONERROR | MB_OK);
        std::process::exit(1);
    }
}

fn run_uninstall_flow() {
    let confirm = show_message(
        "卸载 Bicktop",
        "确定要卸载 Bicktop 吗？\n\n这将移除程序文件、开机启动项、右键菜单及开始菜单快捷方式。",
        MB_ICONQUESTION | MB_YESNO,
    );
    if confirm != IDYES.0 {
        return;
    }
    let remove_cfg = show_message(
        "卸载 Bicktop",
        "是否同时删除配置文件与磁贴布局数据？\n\n选择「否」可在重新安装时保留您的磁贴与设置。",
        MB_ICONQUESTION | MB_YESNO,
    ) == IDYES.0;
    match perform_uninstall(remove_cfg) {
        Ok(()) => {
            show_message(
                "卸载 Bicktop",
                "Bicktop 已卸载完成。",
                MB_ICONINFORMATION | MB_OK,
            );
        }
        Err(error) => {
            show_message(
                "卸载 Bicktop",
                &format!("卸载失败：{error}"),
                MB_ICONERROR | MB_OK,
            );
        }
    }
}

fn run_installer_gui() -> Result<(), String> {
    let instance =
        unsafe { GetModuleHandleW(None) }.map_err(|error| format!("获取模块句柄失败：{error}"))?;
    let hinstance = HINSTANCE(instance.0);
    let class_name = w!("BicktopInstallerWindow");
    let cursor = unsafe { LoadCursorW(None, windows::Win32::UI::WindowsAndMessaging::IDC_ARROW) }
        .unwrap_or_default();
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: hinstance,
        hCursor: cursor,
        hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as isize as *mut _),
        lpszClassName: class_name,
        ..WNDCLASSW::default()
    };
    unsafe { RegisterClassW(&class) };

    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let s = |v: i32| ((v as f32 * dpi as f32) / 96.0).round() as i32;
    let (win_w, win_h) = (s(560), s(498));
    let pos_x = ((unsafe { GetSystemMetrics(SM_CXSCREEN) } - win_w) / 2).max(0);
    let pos_y = ((unsafe { GetSystemMetrics(SM_CYSCREEN) } - win_h) / 2).max(0);

    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("Bicktop 安装向导"),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            pos_x,
            pos_y,
            win_w,
            win_h,
            None,
            None,
            Some(hinstance),
            None,
        )
    }
    .map_err(|error| format!("创建安装窗口失败：{error}"))?;

    let font = create_ui_font(-s(14), FW_NORMAL.0 as i32);
    let title_font = create_ui_font(-s(20), FW_SEMIBOLD.0 as i32);
    let controls = build_controls(hwnd, hinstance, font, title_font, &s);
    update_control_states(&controls);
    CONTROLS.with(|slot| *slot.borrow_mut() = Some(controls));

    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn create_ui_font(height: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            FONT_CHARSET(1),
            FONT_OUTPUT_PRECISION(0),
            FONT_CLIP_PRECISION(0),
            FONT_QUALITY(0),
            0,
            w!("Microsoft YaHei UI"),
        )
    }
}

fn build_controls(
    parent: HWND,
    inst: HINSTANCE,
    font: HFONT,
    title_font: HFONT,
    s: &impl Fn(i32) -> i32,
) -> Controls {
    let static_c = w!("STATIC");
    let button_c = w!("BUTTON");
    let edit_c = w!("EDIT");
    let no_ex = WINDOW_EX_STYLE(0);
    let group_st = WINDOW_STYLE(BS_GROUPBOX as u32);
    let radio_st = WS_TABSTOP | WINDOW_STYLE(BS_AUTORADIOBUTTON as u32);
    let check_st = WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32);
    let edit_st = WS_BORDER | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
    let btn_st = WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32);
    let mk = |c, t, st, r, id, f| make_control(parent, inst, c, t, st, no_ex, r, id, f, s);

    mk(
        static_c,
        "安装 Bicktop",
        WINDOW_STYLE(0),
        (20, 14, 400, 28),
        0,
        title_font,
    );
    mk(
        static_c,
        "Windows 原生磁贴开始菜单 / 桌面壳",
        WINDOW_STYLE(0),
        (20, 42, 400, 20),
        0,
        font,
    );

    let install_default = default_install_dir().to_string_lossy().into_owned();
    let appdata_default = default_appdata_config_dir().to_string_lossy().into_owned();
    mk(button_c, "安装目录", group_st, (18, 70, 508, 66), 0, font);
    let install_edit = mk(
        edit_c,
        &install_default,
        edit_st,
        (32, 96, 396, 26),
        IDC_INSTALL_EDIT,
        font,
    );
    mk(
        button_c,
        "浏览...",
        btn_st,
        (436, 95, 76, 28),
        IDC_INSTALL_BROWSE,
        font,
    );

    mk(
        button_c,
        "配置文件目录（settings.json / tiles.json）",
        group_st,
        (18, 146, 508, 122),
        0,
        font,
    );
    let appdata_label = format!(
        "AppData 默认目录（{}）",
        default_appdata_config_dir().display()
    );
    let cfg_appdata = mk(
        button_c,
        &appdata_label,
        WS_GROUP | radio_st,
        (32, 172, 476, 22),
        IDC_CFG_APPDATA,
        font,
    );
    let cfg_portable = mk(
        button_c,
        "安装目录（便携模式，随程序目录保存）",
        radio_st,
        (32, 198, 476, 22),
        IDC_CFG_PORTABLE,
        font,
    );
    let cfg_custom = mk(
        button_c,
        "自定义目录：",
        radio_st,
        (32, 228, 104, 22),
        IDC_CFG_CUSTOM,
        font,
    );
    let cfg_edit = mk(
        edit_c,
        &appdata_default,
        edit_st,
        (140, 226, 288, 26),
        IDC_CFG_EDIT,
        font,
    );
    let cfg_browse = mk(
        button_c,
        "浏览...",
        btn_st,
        (436, 225, 76, 28),
        IDC_CFG_BROWSE,
        font,
    );
    set_checked(cfg_appdata, true);

    // Integration options (run mode and appearance are configured on first launch inside Bicktop)
    mk(
        button_c,
        "系统集成与启动选项",
        group_st,
        (18, 278, 508, 118),
        0,
        font,
    );
    let chk_context_menu = mk(
        button_c,
        "添加文件/文件夹右键菜单「添加至 Bicktop」（可在设置中随时开关）",
        check_st,
        (32, 304, 476, 22),
        IDC_CHK_CONTEXT_MENU,
        font,
    );
    let chk_startup = mk(
        button_c,
        "开机自动启动 Bicktop",
        check_st,
        (32, 328, 476, 22),
        IDC_CHK_STARTUP,
        font,
    );
    let chk_shortcut = mk(
        button_c,
        "创建开始菜单快捷方式",
        check_st,
        (32, 352, 230, 22),
        IDC_CHK_SHORTCUT,
        font,
    );
    let chk_launch = mk(
        button_c,
        "安装完成后立即启动 Bicktop",
        check_st,
        (278, 352, 230, 22),
        IDC_CHK_LAUNCH,
        font,
    );
    set_checked(chk_context_menu, true);
    set_checked(chk_startup, false);
    set_checked(chk_shortcut, true);
    set_checked(chk_launch, true);

    let status = mk(
        static_c,
        "首次启动时将打开配置与手势教程向导",
        WINDOW_STYLE(0),
        (20, 412, 308, 24),
        IDC_STATUS,
        font,
    );
    let btn_install = mk(
        button_c,
        "开始安装",
        WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
        (336, 408, 92, 32),
        IDC_BTN_INSTALL,
        font,
    );
    mk(
        button_c,
        "取消",
        btn_st,
        (436, 408, 90, 32),
        IDC_BTN_CANCEL,
        font,
    );

    Controls {
        install_edit,
        cfg_appdata,
        cfg_portable,
        cfg_custom,
        cfg_edit,
        cfg_browse,
        chk_context_menu,
        chk_startup,
        chk_shortcut,
        chk_launch,
        btn_install,
        status,
        font,
        title_font,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND => {
            let control_id = wparam.0 & 0xFFFF;
            let notify_code = (wparam.0 >> 16) & 0xFFFF;
            CONTROLS.with(|slot| {
                let guard = slot.borrow();
                let Some(controls) = guard.as_ref() else {
                    return;
                };
                match control_id {
                    IDC_INSTALL_EDIT if notify_code == EN_CHANGE as usize => {
                        update_install_shield(controls);
                    }
                    IDC_INSTALL_BROWSE => {
                        if let Some(dir) = pick_folder(hwnd, "选择 Bicktop 安装目录") {
                            set_text(controls.install_edit, &dir.to_string_lossy());
                            update_install_shield(controls);
                        }
                    }
                    IDC_CFG_BROWSE => {
                        if let Some(dir) = pick_folder(hwnd, "选择 Bicktop 配置文件目录") {
                            set_text(controls.cfg_edit, &dir.to_string_lossy());
                        }
                    }
                    IDC_CFG_APPDATA | IDC_CFG_PORTABLE | IDC_CFG_CUSTOM => {
                        update_control_states(controls);
                    }
                    IDC_BTN_INSTALL => {
                        let options = collect_options(controls);
                        set_text(controls.status, "正在安装，请稍候...");
                        unsafe {
                            let _ = EnableWindow(controls.btn_install, false);
                        }
                        match perform_install(Some(hwnd), &options) {
                            Ok(exe_path) => {
                                set_text(controls.status, "安装完成");
                                show_message(
                                    "Bicktop 安装完成",
                                    &format!(
                                        "Bicktop 已成功安装到：\n{}\n\n您可以在 Bicktop 设置中随时修改运行模式、背景效果和右键菜单选项。",
                                        exe_path.display()
                                    ),
                                    MB_ICONINFORMATION | MB_OK,
                                );
                                unsafe {
                                    let _ = DestroyWindow(hwnd);
                                }
                            }
                            Err(error) => {
                                unsafe {
                                    let _ = EnableWindow(controls.btn_install, true);
                                }
                                set_text(controls.status, "安装失败");
                                show_message(
                                    "安装失败",
                                    &format!("安装过程中出错：\n{error}"),
                                    MB_ICONERROR | MB_OK,
                                );
                            }
                        }
                    }
                    IDC_BTN_CANCEL => unsafe {
                        let _ = DestroyWindow(hwnd);
                    },
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            CONTROLS.with(|slot| {
                if let Some(controls) = slot.borrow_mut().take() {
                    unsafe {
                        let _ = DeleteObject(HGDIOBJ(controls.font.0));
                        let _ = DeleteObject(HGDIOBJ(controls.title_font.0));
                    }
                }
            });
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn update_control_states(controls: &Controls) {
    let custom_cfg = is_checked(controls.cfg_custom);
    let _ = controls.cfg_appdata;
    unsafe {
        let _ = EnableWindow(controls.cfg_edit, custom_cfg);
        let _ = EnableWindow(controls.cfg_browse, custom_cfg);
    }
    update_install_shield(controls);
}

fn update_install_shield(controls: &Controls) {
    let dir = PathBuf::from(get_text(controls.install_edit).trim());
    let needs_uac = directory_requires_elevation(&dir);
    unsafe {
        SendMessageW(
            controls.btn_install,
            BCM_SETSHIELD,
            Some(WPARAM(0)),
            Some(LPARAM(isize::from(needs_uac))),
        );
    }
}

fn collect_options(controls: &Controls) -> InstallOptions {
    let config_mode = if is_checked(controls.cfg_portable) {
        ConfigMode::Portable
    } else if is_checked(controls.cfg_custom) {
        ConfigMode::Custom
    } else {
        ConfigMode::AppData
    };
    InstallOptions {
        install_dir: PathBuf::from(get_text(controls.install_edit).trim()),
        config_mode,
        custom_config_dir: PathBuf::from(get_text(controls.cfg_edit).trim()),
        context_menu_enabled: is_checked(controls.chk_context_menu),
        launch_on_startup: is_checked(controls.chk_startup),
        create_start_shortcut: is_checked(controls.chk_shortcut),
        launch_after_install: is_checked(controls.chk_launch),
    }
}
