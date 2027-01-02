//! Core install, silent-update, elevated worker, and uninstall routines for
//! `bicktop-setup.exe`.

use std::env;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bicktop_core::{Settings, SettingsStore};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, ERROR_SUCCESS, GetLastError, HANDLE, HWND,
};
use windows::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ACCESS_MASK,
    TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation, TokenPrimary,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_NORMAL, MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW, SetFileAttributesW,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::Win32::System::Threading::{
    CreateProcessWithTokenW, GetCurrentProcess, INFINITE, LOGON_WITH_PROFILE, OpenProcess,
    OpenProcessToken, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_HIDE};
use windows::core::{Interface, PCWSTR, PWSTR, w};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PORTABLE_MARKER: &str = "bicktop.portable";
const CUSTOM_CONFIG_PATH_MARKER: &str = "bicktop.configpath";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Bicktop";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CONTEXT_MENU_LABEL: &str = "导入至 Bicktop";
const TOKEN_MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const EMBEDDED_BICKTOP_EXE: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/embedded_bicktop.bin"));
const EMBEDDED_TAP_DLL: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/embedded_bicktop_tap.bin"));

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigMode {
    AppData,
    Portable,
    Custom,
}

impl ConfigMode {
    fn as_key(self) -> &'static str {
        match self {
            Self::AppData => "appdata",
            Self::Portable => "portable",
            Self::Custom => "custom",
        }
    }

    fn from_key(raw: &str) -> Option<Self> {
        match raw.trim() {
            "appdata" => Some(Self::AppData),
            "portable" => Some(Self::Portable),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct InstallOptions {
    pub install_dir: PathBuf,
    pub config_mode: ConfigMode,
    pub custom_config_dir: PathBuf,
    pub context_menu_enabled: bool,
    pub launch_on_startup: bool,
    pub create_start_shortcut: bool,
    pub launch_after_install: bool,
}

#[must_use]
pub fn default_install_dir() -> PathBuf {
    env::var_os("ProgramFiles")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
        .join("Bicktop")
}

#[must_use]
pub fn default_appdata_config_dir() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("Bicktop")
}

#[must_use]
pub fn start_menu_shortcut_path() -> Option<PathBuf> {
    env::var_os("APPDATA").map(|appdata| {
        PathBuf::from(appdata)
            .join(r"Microsoft\Windows\Start Menu\Programs")
            .join("Bicktop.lnk")
    })
}

/// Returns `true` when the current process token is elevated (Administrator).
#[must_use]
pub fn is_process_elevated() -> bool {
    let mut token = HANDLE::default();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut ret_len = 0_u32;
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
    };
    let _ = unsafe { CloseHandle(token) };
    ok.is_ok() && elevation.TokenIsElevated != 0
}

fn is_protected_system_path(dir: &Path) -> bool {
    let norm = dir
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)", "SystemRoot", "windir"] {
        if let Some(root) = env::var_os(var) {
            let root_norm = root
                .to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_ascii_lowercase();
            if !root_norm.is_empty()
                && (norm == root_norm || norm.starts_with(&format!("{root_norm}\\")))
            {
                return true;
            }
        }
    }
    norm == r"c:\program files"
        || norm.starts_with(r"c:\program files\")
        || norm == r"c:\program files (x86)"
        || norm.starts_with(r"c:\program files (x86)\")
}

/// Checks if the nearest existing ancestor of `dir` accepts creating, writing,
/// and removing a small probe file.
#[must_use]
pub fn probe_dir_writable(dir: &Path) -> bool {
    let mut candidate = dir;
    while !candidate.exists() {
        match candidate.parent() {
            Some(parent) if parent != candidate => candidate = parent,
            _ => return false,
        }
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let probe = candidate.join(format!(
        ".bicktop_write_probe_{}_{stamp}",
        std::process::id()
    ));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(mut file) => {
            let wrote = file.write_all(b"ok").is_ok();
            drop(file);
            let _ = fs::remove_file(&probe);
            wrote
        }
        Err(_) => false,
    }
}

/// Returns `true` when installing into `dir` requires UAC elevation.
#[must_use]
pub fn directory_requires_elevation(dir: &Path) -> bool {
    if is_process_elevated() || dir.as_os_str().is_empty() {
        return false;
    }
    is_protected_system_path(dir) || !probe_dir_writable(dir)
}

pub fn perform_install(owner: Option<HWND>, options: &InstallOptions) -> Result<PathBuf, String> {
    let install_dir = &options.install_dir;
    if install_dir.as_os_str().is_empty() {
        return Err("安装目录不能为空".to_owned());
    }
    let config_dir = match options.config_mode {
        ConfigMode::AppData => default_appdata_config_dir(),
        ConfigMode::Portable => install_dir.clone(),
        ConfigMode::Custom => {
            if options.custom_config_dir.as_os_str().is_empty() {
                return Err("请选择或输入自定义配置文件目录".to_owned());
            }
            options.custom_config_dir.clone()
        }
    };

    // 1. Terminate any running bicktop.exe instance before overwriting binaries.
    stop_running_bicktop();

    // 2. Deploy binaries + marker files (elevating via UAC only when required).
    let grant_users_write =
        options.config_mode == ConfigMode::Portable && is_protected_system_path(install_dir);
    if directory_requires_elevation(install_dir) {
        let (spec_path, result_path) = temp_ipc_paths("deploy");
        let spec_content = format!(
            "install_dir={}\nconfig_mode={}\ncustom_config_dir={}\nresult_path={}\nwrite_markers=1\ngrant_users_write={}\n",
            install_dir.display(),
            options.config_mode.as_key(),
            config_dir.display(),
            result_path.display(),
            u8::from(grant_users_write),
        );
        fs::write(&spec_path, spec_content).map_err(|e| format!("无法创建提权任务文件：{e}"))?;
        run_elevated_self(owner, "--elevated-deploy", &spec_path, &result_path)?;
    } else {
        deploy_files_direct(
            install_dir,
            Some((options.config_mode, &config_dir)),
            grant_users_write,
        )?;
    }

    let exe_path = install_dir.join("bicktop.exe");
    let uninstaller_path = install_dir.join("bicktop-uninstall.exe");

    // 3. Create config directory and save initial settings.json in user context.
    fs::create_dir_all(&config_dir)
        .map_err(|error| format!("无法创建配置文件目录 {}：{error}", config_dir.display()))?;
    let settings_path = config_dir.join("settings.json");
    let is_fresh_config = !settings_path.exists();
    let store = SettingsStore::new(settings_path);
    let mut settings = store
        .load()
        .map(|outcome| outcome.settings)
        .unwrap_or_else(|_| Settings::default());
    if is_fresh_config {
        settings.onboarding_completed = false;
    }
    settings.launch_on_startup = options.launch_on_startup;
    settings.context_menu_enabled = options.context_menu_enabled;
    settings.sanitize();
    store
        .save(&settings)
        .map_err(|error| format!("保存默认设置失败：{error}"))?;

    // 4. Register or unregister Explorer context menu & startup entry.
    sync_context_menu(options.context_menu_enabled, &exe_path)?;
    sync_startup_run(options.launch_on_startup, &exe_path)?;

    // 5. Start Menu shortcut.
    if options.create_start_shortcut
        && let Some(shortcut) = start_menu_shortcut_path()
    {
        if let Some(parent) = shortcut.parent() {
            let _ = fs::create_dir_all(parent);
        }
        create_shortcut(&shortcut, &exe_path, install_dir, "Bicktop")?;
    }

    // 6. Register Uninstall entry in HKCU.
    register_uninstall_entry(install_dir, &exe_path, &uninstaller_path)?;

    // 7. Optionally launch Bicktop at normal user integrity.
    if options.launch_after_install {
        launch_bicktop_normal_integrity(&exe_path, install_dir);
    }

    Ok(exe_path)
}

/// Silently replaces binaries in an existing installation while preserving
/// all marker files, settings.json, tiles.json, and user data, then relaunches.
pub fn perform_silent_update(install_dir_override: Option<PathBuf>) -> Result<PathBuf, String> {
    let install_dir = install_dir_override
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| query_hkcu_string(UNINSTALL_KEY, w!("InstallLocation")).map(PathBuf::from))
        .unwrap_or_else(default_install_dir);

    stop_running_bicktop();

    if directory_requires_elevation(&install_dir) {
        let (spec_path, result_path) = temp_ipc_paths("update");
        let spec_content = format!(
            "install_dir={}\nconfig_mode=appdata\ncustom_config_dir=\nresult_path={}\nwrite_markers=0\ngrant_users_write=0\n",
            install_dir.display(),
            result_path.display(),
        );
        fs::write(&spec_path, spec_content)
            .map_err(|e| format!("无法创建提权更新任务文件：{e}"))?;
        run_elevated_self(None, "--elevated-deploy", &spec_path, &result_path)?;
    } else {
        deploy_files_direct(&install_dir, None, false)?;
    }

    let exe_path = install_dir.join("bicktop.exe");
    if query_hkcu_string(UNINSTALL_KEY, w!("InstallLocation")).is_some()
        && let Ok(key) = create_hkcu_key(UNINSTALL_KEY)
    {
        let _ = set_reg_sz(key, w!("DisplayVersion"), env!("CARGO_PKG_VERSION"));
        let _ = unsafe { RegCloseKey(key) };
    }

    launch_bicktop_normal_integrity(&exe_path, &install_dir);
    Ok(exe_path)
}

pub fn perform_uninstall(delete_config: bool) -> Result<(), String> {
    stop_running_bicktop();

    let install_dir = query_hkcu_string(UNINSTALL_KEY, w!("InstallLocation"))
        .map(PathBuf::from)
        .or_else(|| {
            env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf))
        });

    let config_dir = install_dir
        .as_deref()
        .map(resolve_installed_config_dir)
        .unwrap_or_else(default_appdata_config_dir);

    let dummy_exe = Path::new("bicktop.exe");
    let _ = sync_context_menu(false, dummy_exe);
    let _ = sync_startup_run(false, dummy_exe);
    restore_system_taskbar_appearance();

    if let Some(shortcut) = start_menu_shortcut_path() {
        let _ = fs::remove_file(shortcut);
    }

    delete_hkcu_tree(UNINSTALL_KEY);

    if let Some(dir) = install_dir {
        let delete_in_dir_config = delete_config && config_dir == dir;
        if delete_config && config_dir != dir {
            let _ = fs::remove_dir_all(&config_dir);
        }
        let self_exe = env::current_exe().ok();
        if directory_requires_elevation(&dir) {
            let (spec_path, result_path) = temp_ipc_paths("cleanup");
            let spec_content = format!(
                "install_dir={}\ndelete_in_dir_config={}\nself_exe_to_delete={}\nresult_path={}\n",
                dir.display(),
                u8::from(delete_in_dir_config),
                self_exe
                    .as_deref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                result_path.display(),
            );
            fs::write(&spec_path, spec_content)
                .map_err(|e| format!("无法创建提权卸载任务文件：{e}"))?;
            run_elevated_self(None, "--elevated-cleanup", &spec_path, &result_path)?;
        } else {
            cleanup_install_dir_direct(&dir, delete_in_dir_config, self_exe.as_deref());
        }
    } else if delete_config {
        let _ = fs::remove_dir_all(&config_dir);
    }

    Ok(())
}

/// Elevated worker entry point for `--elevated-deploy <spec_path>`.
pub fn run_elevated_deploy_worker(spec_path: &Path) -> Result<(), String> {
    let raw = fs::read_to_string(spec_path).map_err(|e| format!("读取提权部署参数失败：{e}"))?;
    let install_dir = PathBuf::from(spec_field(&raw, "install_dir").unwrap_or_default());
    let config_mode_str = spec_field(&raw, "config_mode").unwrap_or("appdata");
    let custom_config_dir =
        PathBuf::from(spec_field(&raw, "custom_config_dir").unwrap_or_default());
    let result_path = PathBuf::from(spec_field(&raw, "result_path").unwrap_or_default());
    let write_markers = spec_field(&raw, "write_markers") == Some("1");
    let grant_users_write = spec_field(&raw, "grant_users_write") == Some("1");

    let outcome = (|| -> Result<(), String> {
        if install_dir.as_os_str().is_empty() {
            return Err("安装目录不能为空".to_owned());
        }
        stop_running_bicktop();
        let marker_opt = if write_markers {
            Some((
                ConfigMode::from_key(config_mode_str).unwrap_or(ConfigMode::AppData),
                custom_config_dir.as_path(),
            ))
        } else {
            None
        };
        deploy_files_direct(&install_dir, marker_opt, grant_users_write)
    })();

    if !result_path.as_os_str().is_empty() {
        let payload = match &outcome {
            Ok(()) => "OK".to_owned(),
            Err(err) => format!("ERR:{err}"),
        };
        let _ = fs::write(&result_path, payload);
    }
    outcome
}

/// Elevated worker entry point for `--elevated-cleanup <spec_path>`.
pub fn run_elevated_cleanup_worker(spec_path: &Path) -> Result<(), String> {
    let raw = fs::read_to_string(spec_path).map_err(|e| format!("读取提权卸载参数失败：{e}"))?;
    let install_dir = PathBuf::from(spec_field(&raw, "install_dir").unwrap_or_default());
    let delete_in_dir_config = spec_field(&raw, "delete_in_dir_config") == Some("1");
    let self_exe_raw = spec_field(&raw, "self_exe_to_delete").unwrap_or_default();
    let self_exe = (!self_exe_raw.is_empty()).then(|| PathBuf::from(self_exe_raw));
    let result_path = PathBuf::from(spec_field(&raw, "result_path").unwrap_or_default());

    let outcome = (|| -> Result<(), String> {
        if install_dir.as_os_str().is_empty() {
            return Err("安装目录为空".to_owned());
        }
        stop_running_bicktop();
        cleanup_install_dir_direct(&install_dir, delete_in_dir_config, self_exe.as_deref());
        Ok(())
    })();

    if !result_path.as_os_str().is_empty() {
        let payload = match &outcome {
            Ok(()) => "OK".to_owned(),
            Err(err) => format!("ERR:{err}"),
        };
        let _ = fs::write(&result_path, payload);
    }
    outcome
}

fn spec_field<'a>(raw: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    raw.lines().find_map(|line| {
        let trimmed = line.trim_end_matches('\r');
        trimmed.strip_prefix(&prefix)
    })
}

fn temp_ipc_paths(tag: &str) -> (PathBuf, PathBuf) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = std::process::id();
    let base = env::temp_dir();
    (
        base.join(format!("bicktop-setup-{tag}-{pid}-{stamp}.spec")),
        base.join(format!("bicktop-setup-{tag}-{pid}-{stamp}.result")),
    )
}

fn run_elevated_self(
    owner: Option<HWND>,
    flag: &str,
    spec_path: &Path,
    result_path: &Path,
) -> Result<(), String> {
    let self_exe = env::current_exe().map_err(|e| format!("获取安装程序路径失败：{e}"))?;
    let exe_w = wide_null(&self_exe.to_string_lossy());
    let params_w = wide_null(&format!("{flag} \"{}\"", spec_path.display()));
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: owner.unwrap_or_default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe_w.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        nShow: SW_HIDE.0,
        ..SHELLEXECUTEINFOW::default()
    };

    let exec_res = unsafe { ShellExecuteExW(&mut sei) };
    if exec_res.is_err() {
        let _ = fs::remove_file(spec_path);
        let _ = fs::remove_file(result_path);
        let code = unsafe { GetLastError() };
        if code == ERROR_CANCELLED {
            return Err(
                "已取消管理员权限授权。若不想提权，可将安装目录修改为有写入权限的位置（如 D:\\Bicktop）。"
                    .to_owned(),
            );
        }
        return Err(format!(
            "请求管理员权限失败（错误码 {}）。请尝试右键「以管理员身份运行」安装程序，或更换其他安装目录。",
            code.0
        ));
    }

    if !sei.hProcess.is_invalid() {
        unsafe {
            let _ = WaitForSingleObject(sei.hProcess, INFINITE);
            let _ = CloseHandle(sei.hProcess);
        }
    }

    let result_text = fs::read_to_string(result_path).unwrap_or_default();
    let _ = fs::remove_file(spec_path);
    let _ = fs::remove_file(result_path);

    let trimmed = result_text.trim();
    if trimmed == "OK" {
        Ok(())
    } else if let Some(err) = trimmed.strip_prefix("ERR:") {
        Err(err.to_owned())
    } else {
        Err("管理员提权部署未返回结果，可能被安全软件拦截。".to_owned())
    }
}

fn deploy_files_direct(
    install_dir: &Path,
    marker_config: Option<(ConfigMode, &Path)>,
    grant_users_write: bool,
) -> Result<(), String> {
    fs::create_dir_all(install_dir)
        .map_err(|error| format!("无法创建安装目录 {}：{error}", install_dir.display()))?;
    cleanup_stale_install_temps(Some(install_dir));

    let exe_path = install_dir.join("bicktop.exe");
    let exe_bytes = load_bicktop_binary_bytes()?;
    write_binary_resilient(&exe_path, &exe_bytes, "bicktop.exe")?;

    if let Ok(tap_bytes) = load_tap_dll_bytes() {
        let _ = write_binary_resilient(
            &install_dir.join("bicktop_tap.dll"),
            &tap_bytes,
            "bicktop_tap.dll",
        );
    }

    let uninstaller_path = install_dir.join("bicktop-uninstall.exe");
    if let Ok(self_exe) = env::current_exe()
        && self_exe != uninstaller_path
        && let Ok(self_bytes) = fs::read(&self_exe)
    {
        write_binary_resilient(&uninstaller_path, &self_bytes, "bicktop-uninstall.exe")?;
    }

    if let Some((config_mode, config_dir)) = marker_config {
        let portable_marker = install_dir.join(PORTABLE_MARKER);
        let custom_marker = install_dir.join(CUSTOM_CONFIG_PATH_MARKER);
        match config_mode {
            ConfigMode::AppData => {
                let _ = fs::remove_file(&portable_marker);
                let _ = fs::remove_file(&custom_marker);
            }
            ConfigMode::Portable => {
                let _ = fs::remove_file(&custom_marker);
                fs::write(&portable_marker, b"portable\n")
                    .map_err(|error| format!("写入便携模式标记失败：{error}"))?;
            }
            ConfigMode::Custom => {
                let _ = fs::remove_file(&portable_marker);
                fs::write(&custom_marker, format!("{}\n", config_dir.display()))
                    .map_err(|error| format!("写入自定义配置目录标记失败：{error}"))?;
            }
        }
    }

    if grant_users_write {
        let dir_str = install_dir.to_string_lossy().into_owned();
        let _ = Command::new("icacls.exe")
            .args([&dir_str, "/grant", "*S-1-5-32-545:(OI)(CI)M", "/Q"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }

    Ok(())
}

fn cleanup_install_dir_direct(dir: &Path, delete_in_dir_config: bool, self_exe: Option<&Path>) {
    cleanup_stale_install_temps(Some(dir));
    let _ = fs::remove_file(dir.join("bicktop.exe"));
    let _ = fs::remove_file(dir.join("bicktop_tap.dll"));
    let _ = fs::remove_file(dir.join(PORTABLE_MARKER));
    let _ = fs::remove_file(dir.join(CUSTOM_CONFIG_PATH_MARKER));
    if delete_in_dir_config {
        let _ = fs::remove_file(dir.join("settings.json"));
        let _ = fs::remove_file(dir.join("tiles.json"));
        let _ = fs::remove_dir_all(dir.join("icons"));
        let _ = fs::remove_dir_all(dir.join("backgrounds"));
        let _ = fs::remove_dir_all(dir.join("logs"));
    }
    let uninstall_target = dir.join("bicktop-uninstall.exe");
    let del_exe = self_exe
        .filter(|p| p.parent() == Some(dir))
        .unwrap_or(&uninstall_target);
    let cmd = format!(
        "ping 127.0.0.1 -n 2 > nul & del /f /q \"{}\" & rmdir \"{}\"",
        del_exe.display(),
        dir.display()
    );
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn resolve_installed_config_dir(install_dir: &Path) -> PathBuf {
    let custom = install_dir.join(CUSTOM_CONFIG_PATH_MARKER);
    if custom.is_file()
        && let Ok(raw) = fs::read_to_string(custom)
    {
        let trimmed = raw.trim().trim_start_matches('\u{feff}');
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if install_dir.join(PORTABLE_MARKER).is_file() {
        return install_dir.to_path_buf();
    }
    default_appdata_config_dir()
}

const COMPRESS_ALGORITHM_LZMS: u32 = 5;
const LZMS_PAYLOAD_MAGIC: &[u8; 4] = b"BLZM";
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;

#[link(name = "cabinet")]
unsafe extern "system" {
    fn CreateDecompressor(
        algorithm: u32,
        allocation_routines: *const core::ffi::c_void,
        decompressor_handle: *mut isize,
    ) -> i32;
    fn Decompress(
        decompressor_handle: isize,
        compressed_data: *const u8,
        compressed_data_size: usize,
        uncompressed_buffer: *mut u8,
        uncompressed_buffer_size: usize,
        uncompressed_data_size: *mut usize,
    ) -> i32;
    fn CloseDecompressor(decompressor_handle: isize) -> i32;
    #[cfg(test)]
    fn CreateCompressor(
        algorithm: u32,
        allocation_routines: *const core::ffi::c_void,
        compressor_handle: *mut isize,
    ) -> i32;
    #[cfg(test)]
    fn Compress(
        compressor_handle: isize,
        uncompressed_data: *const u8,
        uncompressed_data_size: usize,
        compressed_buffer: *mut u8,
        compressed_buffer_size: usize,
        compressed_data_size: *mut usize,
    ) -> i32;
    #[cfg(test)]
    fn CloseCompressor(compressor_handle: isize) -> i32;
}

struct DecompressorGuard(isize);

impl Drop for DecompressorGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                let _ = CloseDecompressor(self.0);
            }
        }
    }
}

fn decode_embedded_payload(raw: &[u8], label: &str) -> Result<Vec<u8>, String> {
    let Some(compressed) = raw.strip_prefix(LZMS_PAYLOAD_MAGIC) else {
        return Ok(raw.to_vec());
    };
    if compressed.is_empty() {
        return Err(format!("内嵌 {label} 压缩数据为空"));
    }

    let mut handle = 0_isize;
    let created =
        unsafe { CreateDecompressor(COMPRESS_ALGORITHM_LZMS, std::ptr::null(), &mut handle) };
    if created == 0 || handle == 0 {
        return Err(format!(
            "初始化 {label} 解压器失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let guard = DecompressorGuard(handle);

    let mut needed = 0_usize;
    let probe = unsafe {
        Decompress(
            guard.0,
            compressed.as_ptr(),
            compressed.len(),
            std::ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    let last_err = std::io::Error::last_os_error();
    if probe == 0 && last_err.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER) {
        return Err(format!("查询 {label} 解压大小失败：{last_err}"));
    }
    if needed == 0 {
        return Err(format!("{label} 解压目标大小无效"));
    }

    let mut out = vec![0_u8; needed];
    let mut actual = 0_usize;
    let ok = unsafe {
        Decompress(
            guard.0,
            compressed.as_ptr(),
            compressed.len(),
            out.as_mut_ptr(),
            out.len(),
            &mut actual,
        )
    };
    if ok == 0 {
        return Err(format!(
            "解压 {label} 失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    out.truncate(actual);
    Ok(out)
}

pub fn verify_embedded_payloads() -> Result<(usize, usize), String> {
    if EMBEDDED_BICKTOP_EXE.is_empty() {
        return Err("安装包内未嵌入 bicktop.exe".to_owned());
    }
    if EMBEDDED_TAP_DLL.is_empty() {
        return Err("安装包内未嵌入 bicktop_tap.dll".to_owned());
    }
    let exe = decode_embedded_payload(EMBEDDED_BICKTOP_EXE, "bicktop.exe")?;
    let tap = decode_embedded_payload(EMBEDDED_TAP_DLL, "bicktop_tap.dll")?;
    if !exe.starts_with(b"MZ") {
        return Err("解压后的 bicktop.exe 不是有效的 PE 文件".to_owned());
    }
    if !tap.starts_with(b"MZ") {
        return Err("解压后的 bicktop_tap.dll 不是有效的 PE 文件".to_owned());
    }
    Ok((exe.len(), tap.len()))
}

fn load_bicktop_binary_bytes() -> Result<Vec<u8>, String> {
    if !EMBEDDED_BICKTOP_EXE.is_empty() {
        return decode_embedded_payload(EMBEDDED_BICKTOP_EXE, "bicktop.exe");
    }
    let sibling = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("bicktop.exe")));
    if let Some(src) = sibling
        && src.is_file()
    {
        return fs::read(&src).map_err(|error| format!("读取同目录 bicktop.exe 失败：{error}"));
    }
    Err("安装包内未嵌入 bicktop.exe，且同目录未找到 bicktop.exe".to_owned())
}

fn load_tap_dll_bytes() -> Result<Vec<u8>, String> {
    if !EMBEDDED_TAP_DLL.is_empty() {
        return decode_embedded_payload(EMBEDDED_TAP_DLL, "bicktop_tap.dll");
    }
    let sibling = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("bicktop_tap.dll")));
    if let Some(src) = sibling
        && src.is_file()
    {
        return fs::read(&src).map_err(|error| format!("读取同目录 bicktop_tap.dll 失败：{error}"));
    }
    Err("未找到 bicktop_tap.dll".to_owned())
}

fn cleanup_stale_install_temps(dir: Option<&Path>) {
    let Some(dir) = dir else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if (name.starts_with("bicktop") || name.starts_with(".bicktop"))
            && (name.contains(".old.")
                || name.contains(".new.")
                || name.ends_with(".tmp")
                || name.starts_with(".bicktop_write_probe_"))
        {
            let _ = clear_file_attributes(&entry.path());
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn clear_file_attributes(path: &Path) -> Result<(), std::io::Error> {
    let wide = wide_null(&path.to_string_lossy());
    unsafe {
        SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_ATTRIBUTE_NORMAL)
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))
    }
}

fn move_file_ex(src: &Path, dst: Option<&Path>, flags: u32) -> std::io::Result<()> {
    use windows::Win32::Storage::FileSystem::MOVE_FILE_FLAGS;
    let src_w = wide_null(&src.to_string_lossy());
    let dst_w = dst.map(|p| wide_null(&p.to_string_lossy()));
    let dst_ptr = dst_w
        .as_ref()
        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));
    unsafe {
        MoveFileExW(PCWSTR(src_w.as_ptr()), dst_ptr, MOVE_FILE_FLAGS(flags))
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))
    }
}

/// Atomically writes `bytes` to `dest`, clearing read-only attributes,
/// retiring locked existing binaries (such as `bicktop_tap.dll` inside
/// `explorer.exe`) via rename-aside + reboot cleanup, and retrying across
/// transient AV scanner or process-teardown locks.
pub(crate) fn write_binary_resilient(dest: &Path, bytes: &[u8], label: &str) -> Result<(), String> {
    const BACKOFF_MS: [u64; 8] = [120, 200, 300, 400, 500, 600, 800, 1000];
    let parent = dest.parent();
    cleanup_stale_install_temps(parent);

    if dest.exists() {
        let _ = clear_file_attributes(dest);
    }

    let pid = std::process::id();
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("binary");
    let mut last_err: Option<std::io::Error> = None;

    for (attempt, delay_ms) in BACKOFF_MS.iter().enumerate() {
        let tmp = match parent {
            Some(dir) if !dir.as_os_str().is_empty() => {
                dir.join(format!("{file_name}.new.{pid}.{attempt}"))
            }
            _ => PathBuf::from(format!("{file_name}.new.{pid}.{attempt}")),
        };

        let tmp_write = (|| -> std::io::Result<()> {
            let mut file = File::create(&tmp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            Ok(())
        })();

        match tmp_write {
            Ok(()) => {
                let replace_flags = MOVEFILE_REPLACE_EXISTING.0 | MOVEFILE_WRITE_THROUGH.0;
                if move_file_ex(&tmp, Some(dest), replace_flags).is_ok() {
                    return Ok(());
                }

                // If `dest` is locked (e.g. mapped DLL or lingering image section),
                // rename the old binary aside and schedule deletion on reboot.
                if dest.exists() {
                    let old = match parent {
                        Some(dir) if !dir.as_os_str().is_empty() => {
                            dir.join(format!("{file_name}.old.{pid}.{attempt}"))
                        }
                        _ => PathBuf::from(format!("{file_name}.old.{pid}.{attempt}")),
                    };
                    if move_file_ex(dest, Some(&old), MOVEFILE_REPLACE_EXISTING.0).is_ok() {
                        let _ = move_file_ex(&old, None, MOVEFILE_DELAY_UNTIL_REBOOT.0);
                        let _ = fs::remove_file(&old);
                        if move_file_ex(&tmp, Some(dest), replace_flags).is_ok() {
                            return Ok(());
                        }
                    }
                }

                // Last-chance direct write after cleaning temp file.
                let _ = fs::remove_file(&tmp);
                match OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(dest)
                    .and_then(|mut f| {
                        f.write_all(bytes)?;
                        f.sync_all()
                    }) {
                    Ok(()) => return Ok(()),
                    Err(err) => last_err = Some(err),
                }
            }
            Err(err) => {
                let _ = fs::remove_file(&tmp);
                // If creating a sibling temp file was denied (e.g. folder rule / AV),
                // try renaming existing `dest` aside and writing directly to `dest`.
                if err.kind() == ErrorKind::PermissionDenied {
                    if dest.exists() {
                        let old = match parent {
                            Some(dir) if !dir.as_os_str().is_empty() => {
                                dir.join(format!("{file_name}.old.{pid}.{attempt}"))
                            }
                            _ => PathBuf::from(format!("{file_name}.old.{pid}.{attempt}")),
                        };
                        if move_file_ex(dest, Some(&old), MOVEFILE_REPLACE_EXISTING.0).is_ok() {
                            let _ = move_file_ex(&old, None, MOVEFILE_DELAY_UNTIL_REBOOT.0);
                            let _ = fs::remove_file(&old);
                        }
                    }
                    if let Ok(()) = OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(true)
                        .open(dest)
                        .and_then(|mut f| {
                            f.write_all(bytes)?;
                            f.sync_all()
                        })
                    {
                        return Ok(());
                    }
                }
                last_err = Some(err);
            }
        }

        thread::sleep(Duration::from_millis(*delay_ms));
    }

    let err = last_err.unwrap_or_else(|| std::io::Error::other("未知写入错误"));
    if err.kind() == ErrorKind::PermissionDenied || err.raw_os_error() == Some(5) {
        Err(format!(
            "写入 {label} 失败（{}）：{err}\n\n可能原因：\n1. 目标目录需要管理员权限，或当前安全策略阻止写入\n2. Windows 安全中心「受控文件夹访问」或杀毒软件拦截/隔离了安装程序\n3. 旧版 {label} 仍被占用\n\n建议检查安全软件拦截记录后重试，或更换其他安装目录（如 D:\\Bicktop）。",
            dest.display()
        ))
    } else {
        Err(format!("写入 {label} 失败（{}）：{err}", dest.display()))
    }
}

fn find_bicktop_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return pids;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..PROCESSENTRY32W::default()
    };
    if unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok() {
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if name.eq_ignore_ascii_case("bicktop.exe") && entry.th32ProcessID != std::process::id()
            {
                pids.push(entry.th32ProcessID);
            }
            if unsafe { Process32NextW(snapshot, &mut entry) }.is_err() {
                break;
            }
        }
    }
    let _ = unsafe { CloseHandle(snapshot) };
    pids
}

fn stop_running_bicktop() {
    if find_bicktop_pids().is_empty() {
        return;
    }
    // Try graceful shutdown first so Bicktop's WM_DESTROY can restore the taskbar cleanly.
    let _ = Command::new("taskkill.exe")
        .args(["/IM", "bicktop.exe"])
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    let deadline = Instant::now() + Duration::from_millis(1200);
    while Instant::now() < deadline {
        if find_bicktop_pids().is_empty() {
            thread::sleep(Duration::from_millis(150));
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }

    // Force-terminate any lingering bicktop.exe PIDs and wait for exit handles.
    for pid in find_bicktop_pids() {
        if let Ok(proc_h) =
            unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) }
        {
            let _ = unsafe { TerminateProcess(proc_h, 1) };
            let _ = unsafe { WaitForSingleObject(proc_h, 3000) };
            let _ = unsafe { CloseHandle(proc_h) };
        }
    }
    if !find_bicktop_pids().is_empty() {
        let _ = Command::new("taskkill.exe")
            .args(["/IM", "bicktop.exe", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    thread::sleep(Duration::from_millis(150));
}

/// Launches `bicktop.exe` at medium (normal user) integrity when the installer
/// itself is running elevated, by duplicating the Explorer shell token.
fn launch_bicktop_normal_integrity(exe_path: &Path, work_dir: &Path) {
    if is_process_elevated() && try_spawn_via_shell_token(exe_path, work_dir) {
        return;
    }
    let _ = Command::new(exe_path).current_dir(work_dir).spawn();
}

fn try_spawn_via_shell_token(exe_path: &Path, work_dir: &Path) -> bool {
    let shell_hwnd = unsafe { GetShellWindow() };
    if shell_hwnd.0.is_null() {
        return false;
    }
    let mut shell_pid = 0_u32;
    unsafe { GetWindowThreadProcessId(shell_hwnd, Some(&mut shell_pid)) };
    if shell_pid == 0 {
        return false;
    }
    let Ok(shell_proc) =
        (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, shell_pid) })
    else {
        return false;
    };
    let mut shell_token = HANDLE::default();
    let got_token =
        unsafe { OpenProcessToken(shell_proc, TOKEN_DUPLICATE, &mut shell_token) }.is_ok();
    let _ = unsafe { CloseHandle(shell_proc) };
    if !got_token {
        return false;
    }
    let mut primary_token = HANDLE::default();
    let dup_ok = unsafe {
        DuplicateTokenEx(
            shell_token,
            TOKEN_ACCESS_MASK(TOKEN_MAXIMUM_ALLOWED),
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary_token,
        )
    }
    .is_ok();
    let _ = unsafe { CloseHandle(shell_token) };
    if !dup_ok {
        return false;
    }

    let exe_w = wide_null(&exe_path.to_string_lossy());
    let mut cmd_w = wide_null(&format!("\"{}\"", exe_path.display()));
    let work_w = wide_null(&work_dir.to_string_lossy());
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..STARTUPINFOW::default()
    };
    let mut proc_info = PROCESS_INFORMATION::default();
    let spawned = unsafe {
        CreateProcessWithTokenW(
            primary_token,
            LOGON_WITH_PROFILE,
            PCWSTR(exe_w.as_ptr()),
            Some(PWSTR(cmd_w.as_mut_ptr())),
            Default::default(),
            None,
            PCWSTR(work_w.as_ptr()),
            &startup,
            &mut proc_info,
        )
    }
    .is_ok();
    let _ = unsafe { CloseHandle(primary_token) };
    if spawned {
        if !proc_info.hThread.is_invalid() {
            let _ = unsafe { CloseHandle(proc_info.hThread) };
        }
        if !proc_info.hProcess.is_invalid() {
            let _ = unsafe { CloseHandle(proc_info.hProcess) };
        }
    }
    spawned
}

fn restore_system_taskbar_appearance() {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, HWND_MESSAGE, SMTO_ABORTIFHUNG,
        SendMessageTimeoutW, WM_COPYDATA,
    };
    use windows::core::{BOOL, s};

    // Tell any resident bicktop_tap.dll inside explorer.exe to restore the native Start icon.
    if let Ok(tap) = unsafe {
        FindWindowExW(
            Some(HWND_MESSAGE),
            None,
            w!("Bicktop.TaskbarTapCtrl.v3"),
            PCWSTR::null(),
        )
    } && !tap.0.is_null()
    {
        let cds = COPYDATASTRUCT {
            dwData: 2, // CMD_RESTORE
            cbData: 0,
            lpData: std::ptr::null_mut(),
        };
        let mut ignored = 0_usize;
        unsafe {
            let _ = SendMessageTimeoutW(
                tap,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM((&cds as *const COPYDATASTRUCT) as isize),
                SMTO_ABORTIFHUNG,
                500,
                Some(&mut ignored),
            );
        }
    }

    #[repr(C)]
    struct AccentPolicy {
        accent_state: i32,
        accent_flags: i32,
        gradient_color: u32,
        animation_id: i32,
    }
    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: i32,
        pv_data: *mut c_void,
        cb_data: usize,
    }
    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

    let Ok(user32) = (unsafe { GetModuleHandleW(w!("user32.dll")) }) else {
        return;
    };
    let Some(proc_addr) = (unsafe { GetProcAddress(user32, s!("SetWindowCompositionAttribute")) })
    else {
        return;
    };
    // SAFETY: Matches Windows' documented SetWindowCompositionAttribute signature.
    let set_attr: SetWindowCompositionAttributeFn = unsafe { std::mem::transmute(proc_addr) };
    let mut policy = AccentPolicy {
        accent_state: 0, // ACCENT_DISABLED
        accent_flags: 0,
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: 19, // WCA_ACCENT_POLICY
        pv_data: (&mut policy as *mut AccentPolicy).cast(),
        cb_data: size_of::<AccentPolicy>(),
    };
    if let Ok(tray) = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }
        && !tray.0.is_null()
    {
        unsafe {
            let _ = set_attr(tray, &mut data);
            use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, SW_SHOW, ShowWindow};
            unsafe extern "system" fn show_start(hwnd: HWND, _lparam: LPARAM) -> BOOL {
                let mut buf = [0_u16; 64];
                let len = unsafe { GetClassNameW(hwnd, &mut buf) };
                if len > 0
                    && String::from_utf16_lossy(&buf[..len as usize]).eq_ignore_ascii_case("Start")
                {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                    }
                }
                BOOL(1)
            }
            let _ = EnumChildWindows(Some(tray), Some(show_start), LPARAM(0));
        }
    }
    let ctx = (
        set_attr as usize,
        (&mut data as *mut WindowCompositionAttribData) as isize,
    );
    unsafe extern "system" fn restore_secondary(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut buf = [0_u16; 64];
        let len = unsafe { GetClassNameW(hwnd, &mut buf) };
        if len > 0 && String::from_utf16_lossy(&buf[..len as usize]) == "Shell_SecondaryTrayWnd" {
            let &(fn_addr, data_addr) = unsafe { &*(lparam.0 as *const (usize, isize)) };
            let set_attr: SetWindowCompositionAttributeFn = unsafe { std::mem::transmute(fn_addr) };
            unsafe {
                let _ = set_attr(hwnd, data_addr as *mut WindowCompositionAttribData);
            }
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(
            Some(restore_secondary),
            LPARAM((&ctx as *const (usize, isize)) as isize),
        );
    }
}

fn sync_context_menu(enabled: bool, exe: &Path) -> Result<(), String> {
    for root in ["*", "Directory"] {
        let verb = format!(r"Software\Classes\{root}\shell\BicktopAdd");
        if enabled {
            let key = create_hkcu_key(&verb)?;
            let write = (|| {
                set_reg_sz(key, PCWSTR::null(), CONTEXT_MENU_LABEL)?;
                set_reg_sz(key, w!("MUIVerb"), CONTEXT_MENU_LABEL)?;
                let icon = format!("\"{}\",0", exe.display());
                set_reg_sz(key, w!("Icon"), &icon)
            })();
            let _ = unsafe { RegCloseKey(key) };
            write?;

            let cmd_path = format!(r"{verb}\command");
            let cmd_key = create_hkcu_key(&cmd_path)?;
            let cmd = format!("\"{}\" --add-tile \"%1\"", exe.display());
            let write_cmd = set_reg_sz(cmd_key, PCWSTR::null(), &cmd);
            let _ = unsafe { RegCloseKey(cmd_key) };
            write_cmd?;
        } else {
            delete_hkcu_tree(&verb);
        }
    }
    Ok(())
}

fn sync_startup_run(enabled: bool, exe: &Path) -> Result<(), String> {
    let key = create_hkcu_key(RUN_KEY)?;
    let result = if enabled {
        let cmd = format!("\"{}\"", exe.display());
        set_reg_sz(key, w!("Bicktop"), &cmd)
    } else {
        let _ = unsafe { RegDeleteValueW(key, w!("Bicktop")) };
        Ok(())
    };
    let _ = unsafe { RegCloseKey(key) };
    result
}

fn register_uninstall_entry(
    install_dir: &Path,
    exe_path: &Path,
    uninstaller_path: &Path,
) -> Result<(), String> {
    let key = create_hkcu_key(UNINSTALL_KEY)?;
    let uninstall_cmd = format!("\"{}\" --uninstall", uninstaller_path.display());
    let display_icon = format!("\"{}\",0", exe_path.display());
    let write = (|| {
        set_reg_sz(key, w!("DisplayName"), "Bicktop")?;
        set_reg_sz(key, w!("DisplayVersion"), env!("CARGO_PKG_VERSION"))?;
        set_reg_sz(key, w!("Publisher"), "Bicktop")?;
        set_reg_sz(key, w!("InstallLocation"), &install_dir.to_string_lossy())?;
        set_reg_sz(key, w!("DisplayIcon"), &display_icon)?;
        set_reg_sz(key, w!("UninstallString"), &uninstall_cmd)?;
        set_reg_dword(key, w!("NoModify"), 1)?;
        set_reg_dword(key, w!("NoRepair"), 1)
    })();
    let _ = unsafe { RegCloseKey(key) };
    write
}

fn create_shortcut(
    shortcut_path: &Path,
    target_exe: &Path,
    working_dir: &Path,
    description: &str,
) -> Result<(), String> {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let need_uninit = com_hr.is_ok();
    let result = (|| {
        let link: IShellLinkW = unsafe {
            CoCreateInstance(
                &ShellLink,
                None::<&windows::core::IUnknown>,
                CLSCTX_INPROC_SERVER,
            )
        }
        .map_err(|error| format!("创建快捷方式对象失败：{error}"))?;
        let target_w = wide_null(&target_exe.to_string_lossy());
        let work_w = wide_null(&working_dir.to_string_lossy());
        let desc_w = wide_null(description);
        let save_w = wide_null(&shortcut_path.to_string_lossy());
        unsafe {
            link.SetPath(PCWSTR(target_w.as_ptr()))
                .map_err(|e| format!("设置快捷方式目标失败：{e}"))?;
            link.SetWorkingDirectory(PCWSTR(work_w.as_ptr()))
                .map_err(|e| format!("设置快捷方式工作目录失败：{e}"))?;
            link.SetDescription(PCWSTR(desc_w.as_ptr()))
                .map_err(|e| format!("设置快捷方式描述失败：{e}"))?;
            link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0)
                .map_err(|e| format!("设置快捷方式图标失败：{e}"))?;
        }
        let persist: IPersistFile = link
            .cast()
            .map_err(|error| format!("获取 IPersistFile 失败：{error}"))?;
        unsafe { persist.Save(PCWSTR(save_w.as_ptr()), true) }
            .map_err(|error| format!("保存快捷方式失败：{error}"))
    })();
    if need_uninit {
        unsafe { CoUninitialize() };
    }
    result
}

fn create_hkcu_key(subkey: &str) -> Result<HKEY, String> {
    let wide = wide_null(subkey);
    let mut key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide.as_ptr()),
            None,
            PCWSTR::null(),
            Default::default(),
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(key)
    } else {
        Err(format!("打开注册表键失败（{subkey}）：{}", status.0))
    }
}

fn delete_hkcu_tree(subkey: &str) {
    let wide = wide_null(subkey);
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr())) };
}

fn query_hkcu_string(subkey: &str, name: PCWSTR) -> Option<String> {
    let wide = wide_null(subkey);
    let mut key = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened != ERROR_SUCCESS {
        return None;
    }
    let mut bytes = 0_u32;
    let status = unsafe { RegQueryValueExW(key, name, None, None, None, Some(&mut bytes)) };
    if status != ERROR_SUCCESS || bytes < 2 {
        let _ = unsafe { RegCloseKey(key) };
        return None;
    }
    let mut buffer = vec![0_u8; bytes as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            name,
            None,
            None,
            Some(buffer.as_mut_ptr()),
            Some(&mut bytes),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return None;
    }
    let units: Vec<u16> = buffer
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| u16::from_le_bytes(*chunk))
        .collect();
    let len = units.iter().position(|&ch| ch == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..len]))
}

fn set_reg_sz(key: HKEY, name: PCWSTR, value: &str) -> Result<(), String> {
    let wide: Vec<u16> = OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let bytes = unsafe {
        std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * size_of::<u16>())
    };
    let status = unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(bytes)) };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("写入注册表字符串值失败：{}", status.0))
    }
}

fn set_reg_dword(key: HKEY, name: PCWSTR, value: u32) -> Result<(), String> {
    let bytes = value.to_le_bytes();
    let status = unsafe { RegSetValueExW(key, name, None, REG_DWORD, Some(&bytes)) };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("写入注册表数值失败：{}", status.0))
    }
}

pub fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_READONLY, FILE_SHARE_DELETE, FILE_SHARE_READ,
    };

    fn make_temp_dir(label: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = env::temp_dir().join(format!(
            "bicktop-installer-test-{label}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn default_install_dir_uses_program_files() {
        let dir = default_install_dir();
        assert_eq!(dir.file_name().and_then(|n| n.to_str()), Some("Bicktop"));
        let parent = dir
            .parent()
            .expect("parent dir")
            .to_string_lossy()
            .to_ascii_lowercase();
        assert!(
            parent.contains("program files"),
            "expected Program Files parent, got {parent}"
        );
    }

    #[test]
    fn probe_dir_writable_accepts_temp_dir() {
        let dir = make_temp_dir("probe");
        assert!(probe_dir_writable(&dir));
        assert!(probe_dir_writable(&dir.join("nested").join("child")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_binary_resilient_overwrites_readonly_and_cleans_stale_temps() {
        let dir = make_temp_dir("readonly");
        let target = dir.join("bicktop.exe");
        let stale_old = dir.join("bicktop.exe.old.123.0");
        let stale_new = dir.join("bicktop.exe.new.456.0");
        fs::write(&stale_old, b"old").unwrap();
        fs::write(&stale_new, b"new").unwrap();
        fs::write(&target, b"v1").unwrap();

        let target_w = wide_null(&target.to_string_lossy());
        unsafe {
            SetFileAttributesW(PCWSTR(target_w.as_ptr()), FILE_ATTRIBUTE_READONLY).unwrap();
        }

        write_binary_resilient(&target, b"v2-payload", "bicktop.exe").expect("overwrite readonly");
        assert_eq!(fs::read(&target).unwrap(), b"v2-payload");
        assert!(!stale_old.exists());
        assert!(!stale_new.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_binary_resilient_replaces_file_held_open_with_share_delete() {
        let dir = make_temp_dir("locked");
        let target = dir.join("bicktop_tap.dll");
        fs::write(&target, b"old-dll").unwrap();

        let held = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
            .open(&target)
            .expect("open shared handle");

        write_binary_resilient(&target, b"new-dll", "bicktop_tap.dll")
            .expect("replace file via rename-aside");
        assert_eq!(fs::read(&target).unwrap(), b"new-dll");
        drop(held);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lzms_compress_and_decompress_round_trip() {
        let mut raw = Vec::with_capacity(256 * 1024);
        raw.extend_from_slice(b"MZ");
        for i in 0..(256 * 1024 - 2) {
            raw.push(((i * 31) ^ (i >> 4)) as u8);
        }

        let mut handle = 0_isize;
        assert_ne!(
            unsafe { CreateCompressor(COMPRESS_ALGORITHM_LZMS, std::ptr::null(), &mut handle) },
            0
        );
        let mut needed = 0_usize;
        let _ = unsafe {
            Compress(
                handle,
                raw.as_ptr(),
                raw.len(),
                std::ptr::null_mut(),
                0,
                &mut needed,
            )
        };
        assert!(needed > 0);
        let mut packed = Vec::with_capacity(LZMS_PAYLOAD_MAGIC.len() + needed);
        packed.extend_from_slice(LZMS_PAYLOAD_MAGIC);
        packed.resize(LZMS_PAYLOAD_MAGIC.len() + needed, 0);
        let mut actual = 0_usize;
        assert_ne!(
            unsafe {
                Compress(
                    handle,
                    raw.as_ptr(),
                    raw.len(),
                    packed[LZMS_PAYLOAD_MAGIC.len()..].as_mut_ptr(),
                    needed,
                    &mut actual,
                )
            },
            0
        );
        packed.truncate(LZMS_PAYLOAD_MAGIC.len() + actual);
        unsafe {
            let _ = CloseCompressor(handle);
        }

        let decoded = decode_embedded_payload(&packed, "test.bin").expect("round-trip decode");
        assert_eq!(decoded, raw);

        // Corrupt payload must return an error.
        let mut corrupt = LZMS_PAYLOAD_MAGIC.to_vec();
        corrupt.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x02, 0x03, 0x04]);
        assert!(decode_embedded_payload(&corrupt, "corrupt.bin").is_err());
    }
}
