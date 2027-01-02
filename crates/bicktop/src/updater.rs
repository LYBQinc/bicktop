//! Native WinHTTP GitHub Releases updater and post-update changelog helper.
//!
//! Uses only Windows built-in `winhttp.dll` (zero extra crates) with automatic
//! system/PAC proxy resolution so updates work cleanly on corporate and proxy
//! setups.

use std::ffi::c_void;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Networking::WinHttp::{
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen,
    WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
use windows::core::PCWSTR;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE_URL: &str = "https://github.com/twojv/bicktop/releases/latest";
const LATEST_RELEASE_API_URL: &str = "https://api.github.com/repos/twojv/bicktop/releases/latest";

pub const BUILTIN_CHANGELOG: &str = "\
v4.0.0-alpha.1 更新日志

• 设置界面重构：主层级默认折叠，仅具体控件前一级保留折叠头；「基本设置」更名为「系统设置」，支持点击录制全局快捷键（Esc 关闭/清空）；「主题」划分为强调色 / 背板主题 / 磁贴主题；新增「分项动画速度」
• 内嵌光学滤镜轴工作室：将液态玻璃非动效外观设置整合进内嵌光路滤镜轴，支持 4 个光学预设、拖入/排序/右键删除、圆角遮罩卡片、色板与四通道五节点曲线、四列滤镜库
• Win10 左侧窄栏与悬停展开：左上角单按钮切换视图/磁贴，左下角聚合检查更新/配置与教程，悬停展开系统开始菜单应用树并实时预取图标，账户与电源飞出菜单对齐 220 DIP 并平滑淡出磁贴液态玻璃
• 任务栏默认托管：默认启用任务栏托管（Bicktop 徽标样式）
• 交互抛光：磁贴新增 0.2s 按住拖动门槛；修复初始指针坐标在 (0,0) 导致空闲持续唤醒与误展开侧栏的问题
• 安装程序重构：默认安装目录改为 C:\\Program Files\\Bicktop，嵌入 ComCtl32 v6 + asInvoker 清单并支持按需 UAC 提权（盾牌按钮提示），彻底修复写入 bicktop.exe 临时文件时拒绝访问（os error 5）问题，并在提权后自动降权启动主程序";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub setup_url: Option<String>,
    pub setup_size: u64,
}

#[derive(Clone, Debug)]
pub enum UpdateCheckOutcome {
    Available(ReleaseInfo),
    UpToDate { latest: String },
    Failed(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PendingChangelog {
    version: String,
    notes: String,
}

static CHECK_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static MANUAL_REQUESTED: AtomicBool = AtomicBool::new(false);
static PENDING_RESULT: OnceLock<Mutex<Option<(bool, UpdateCheckOutcome)>>> = OnceLock::new();

fn result_slot() -> &'static Mutex<Option<(bool, UpdateCheckOutcome)>> {
    PENDING_RESULT.get_or_init(|| Mutex::new(None))
}

#[must_use]
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()?
        .trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = match parts.next() {
        Some(p) => p.parse::<u32>().ok()?,
        None => 0,
    };
    Some((major, minor, patch))
}

#[must_use]
fn parse_semver_with_prerelease(raw: &str) -> Option<((u32, u32, u32), Option<String>)> {
    let trimmed = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('+')
        .next()?
        .trim();
    if trimmed.is_empty() {
        return None;
    }
    let (core, pre) = match trimmed.split_once('-') {
        Some((c, p)) => (
            c.trim(),
            Some(p.trim().to_owned()).filter(|s| !s.is_empty()),
        ),
        None => (trimmed, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = match parts.next() {
        Some(p) => p.parse::<u32>().ok()?,
        None => 0,
    };
    Some(((major, minor, patch), pre))
}

fn cmp_prerelease(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(pa), Some(pb)) => {
            let mut ia = pa.split('.');
            let mut ib = pb.split('.');
            loop {
                match (ia.next(), ib.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(xa), Some(xb)) => {
                        if xa == xb {
                            continue;
                        }
                        let ord = match (xa.parse::<u64>(), xb.parse::<u64>()) {
                            (Ok(na), Ok(nb)) => na.cmp(&nb),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => xa.cmp(xb),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    }
}

#[must_use]
pub fn is_same_version(a: &str, b: &str) -> bool {
    matches!(
        (
            parse_semver_with_prerelease(a),
            parse_semver_with_prerelease(b),
        ),
        (Some(va), Some(vb)) if va == vb
    )
}

#[must_use]
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (
        parse_semver_with_prerelease(candidate),
        parse_semver_with_prerelease(current),
    ) {
        (Some((cand_core, cand_pre)), Some((cur_core, cur_pre))) => {
            match cand_core.cmp(&cur_core) {
                std::cmp::Ordering::Greater => true,
                std::cmp::Ordering::Less => false,
                std::cmp::Ordering::Equal => {
                    cmp_prerelease(cand_pre.as_deref(), cur_pre.as_deref())
                        == std::cmp::Ordering::Greater
                }
            }
        }
        _ => false,
    }
}

#[must_use]
pub fn has_unseen_update_version(settings: &bicktop_core::Settings) -> bool {
    let seen = settings.last_seen_version.trim();
    seen.is_empty() || is_newer_version(CURRENT_VERSION, seen)
}

#[must_use]
pub fn should_show_post_update_whats_new(settings: &bicktop_core::Settings) -> bool {
    settings.onboarding_completed
        && settings.show_changelog_after_update
        && has_unseen_update_version(settings)
}

fn pending_changelog_path() -> PathBuf {
    crate::config_dir::active_config_dir().join("pending_changelog.json")
}

pub fn save_pending_changelog(version: &str, notes: &str) {
    let dir = crate::config_dir::active_config_dir();
    let _ = fs::create_dir_all(&dir);
    let payload = PendingChangelog {
        version: version.trim().trim_start_matches(['v', 'V']).to_owned(),
        notes: notes.trim().to_owned(),
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&payload) {
        let _ = fs::write(pending_changelog_path(), bytes);
    }
}

#[must_use]
pub fn load_changelog_for_current_version() -> String {
    let path = pending_changelog_path();
    if let Ok(bytes) = fs::read(&path)
        && let Ok(pending) = serde_json::from_slice::<PendingChangelog>(&bytes)
        && !pending.notes.trim().is_empty()
        && parse_semver(&pending.version) == parse_semver(CURRENT_VERSION)
    {
        return pending.notes;
    }
    BUILTIN_CHANGELOG.to_owned()
}

pub fn clear_pending_changelog() {
    let _ = fs::remove_file(pending_changelog_path());
}

pub fn parse_github_release_json(json: &str) -> Result<ReleaseInfo, String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("解析发布信息失败：{e}"))?;
    let tag_name = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "GitHub 发布信息缺少 tag_name".to_owned())?
        .to_owned();
    let version = tag_name.trim_start_matches(['v', 'V']).to_owned();
    let title = value
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Bicktop {tag_name}"));
    let notes = value
        .get("body")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "此版本暂无详细更新说明。".to_owned());
    let html_url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| RELEASES_PAGE_URL.to_owned());

    let mut setup_url = None;
    let mut setup_size = 0_u64;
    if let Some(assets) = value.get("assets").and_then(|v| v.as_array()) {
        for asset in assets {
            let Some(name) = asset.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if lower.contains("setup")
                && lower.ends_with(".exe")
                && let Some(dl) = asset.get("browser_download_url").and_then(|v| v.as_str())
            {
                setup_url = Some(dl.to_owned());
                setup_size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                break;
            }
        }
    }

    Ok(ReleaseInfo {
        version,
        tag_name,
        title,
        notes,
        html_url,
        setup_url,
        setup_size,
    })
}

pub fn start_check_async(parent_hwnd: HWND, manual: bool) {
    if manual {
        MANUAL_REQUESTED.store(true, Ordering::Release);
    }
    if CHECK_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        return;
    }
    let notify = parent_hwnd.0 as isize;
    let _ = std::thread::Builder::new()
        .name("bicktop-update-check".to_owned())
        .spawn(move || {
            let outcome = match http_get_text(LATEST_RELEASE_API_URL)
                .and_then(|body| parse_github_release_json(&body))
            {
                Ok(release) => {
                    if is_newer_version(&release.version, CURRENT_VERSION) {
                        UpdateCheckOutcome::Available(release)
                    } else {
                        UpdateCheckOutcome::UpToDate {
                            latest: release.version,
                        }
                    }
                }
                Err(err) => UpdateCheckOutcome::Failed(err),
            };
            let is_manual = manual || MANUAL_REQUESTED.swap(false, Ordering::AcqRel);
            if manual {
                MANUAL_REQUESTED.store(false, Ordering::Release);
            }
            if let Ok(mut guard) = result_slot().lock() {
                *guard = Some((is_manual, outcome));
            }
            CHECK_IN_FLIGHT.store(false, Ordering::Release);
            if notify != 0 {
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(notify as *mut c_void)),
                        crate::window::WM_APP_UPDATE_CHECK_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
            }
        });
}

#[must_use]
pub fn take_check_result() -> Option<(bool, UpdateCheckOutcome)> {
    result_slot().lock().ok().and_then(|mut g| g.take())
}

pub fn launch_downloaded_updater(installer_path: &Path, main_hwnd: HWND) -> Result<(), String> {
    let mut cmd = Command::new(installer_path);
    cmd.arg("--update");
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        cmd.arg("--install-dir").arg(dir);
    }
    cmd.spawn().map_err(|e| format!("启动更新程序失败：{e}"))?;
    if !main_hwnd.0.is_null() {
        let _ = unsafe { PostMessageW(Some(main_hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
    Ok(())
}

struct WinHttpHandle(*mut c_void);

impl WinHttpHandle {
    fn is_null(&self) -> bool {
        self.0.is_null()
    }
}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct ParsedUrl {
    host: String,
    path_and_query: String,
    port: u16,
    secure: bool,
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn crack_url(url: &str) -> Result<ParsedUrl, String> {
    let wide = wide_null(url);
    let mut host_buf = vec![0_u16; 256];
    let mut path_buf = vec![0_u16; 2048];
    let mut extra_buf = vec![0_u16; 1024];
    let mut comps = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
        dwHostNameLength: host_buf.len() as u32,
        lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
        dwUrlPathLength: path_buf.len() as u32,
        lpszExtraInfo: windows::core::PWSTR(extra_buf.as_mut_ptr()),
        dwExtraInfoLength: extra_buf.len() as u32,
        ..URL_COMPONENTS::default()
    };
    let ok = unsafe { WinHttpCrackUrl(&wide[..wide.len() - 1], 0, &mut comps) };
    if ok.is_err() {
        return Err(format!("无效的更新地址：{url}"));
    }
    let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
    let mut path_and_query = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
    if path_and_query.is_empty() {
        path_and_query.push('/');
    }
    if comps.dwExtraInfoLength > 0 {
        path_and_query.push_str(&String::from_utf16_lossy(
            &extra_buf[..comps.dwExtraInfoLength as usize],
        ));
    }
    let secure = comps.nScheme.0 == 2; // INTERNET_SCHEME_HTTPS
    Ok(ParsedUrl {
        host,
        path_and_query,
        port: comps.nPort,
        secure,
    })
}

fn open_session() -> Result<WinHttpHandle, String> {
    let ua = wide_null(&format!("Bicktop-Updater/{CURRENT_VERSION}"));
    let mut h = WinHttpHandle(unsafe {
        WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    });
    if h.is_null() {
        h = WinHttpHandle(unsafe {
            WinHttpOpen(
                PCWSTR(ua.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        });
    }
    if h.is_null() {
        return Err("无法初始化 Windows 网络组件 (WinHTTP)".to_owned());
    }
    unsafe {
        let _ = WinHttpSetTimeouts(h.0, 15_000, 15_000, 15_000, 30_000);
    }
    Ok(h)
}

fn open_request(
    session: &WinHttpHandle,
    url: &str,
    accept: &str,
) -> Result<(WinHttpHandle, WinHttpHandle), String> {
    let parsed = crack_url(url)?;
    let host_w = wide_null(&parsed.host);
    let path_w = wide_null(&parsed.path_and_query);
    let verb_w = wide_null("GET");
    let conn = WinHttpHandle(unsafe {
        WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), parsed.port, 0)
    });
    if conn.is_null() {
        return Err(format!("无法连接服务器：{}", parsed.host));
    }
    let flags = if parsed.secure {
        WINHTTP_FLAG_SECURE
    } else {
        Default::default()
    };
    let req = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            conn.0,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            flags,
        )
    });
    if req.is_null() {
        return Err("创建 HTTP 请求失败".to_owned());
    }
    let policy = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
    unsafe {
        let _ = WinHttpSetOption(
            Some(req.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&policy.to_ne_bytes()),
        );
    }
    let header_str = format!("Accept: {accept}\r\n");
    let header_w = wide_null(&header_str);
    unsafe {
        let _ = WinHttpAddRequestHeaders(
            req.0,
            &header_w[..header_w.len() - 1],
            WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
        );
    }
    let sent = unsafe { WinHttpSendRequest(req.0, None, None, 0, 0, 0) };
    if sent.is_err() {
        return Err("发送更新请求失败，请检查网络连接".to_owned());
    }
    let recv = unsafe { WinHttpReceiveResponse(req.0, ptr::null_mut()) };
    if recv.is_err() {
        return Err("接收服务器响应失败".to_owned());
    }
    let mut status_code = 0_u32;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    let q_ok = unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut status_len,
            ptr::null_mut(),
        )
    };
    if q_ok.is_ok() && status_code >= 400 {
        return Err(format!("服务器返回 HTTP {status_code}"));
    }
    Ok((conn, req))
}

fn http_get_text(url: &str) -> Result<String, String> {
    let session = open_session()?;
    let (_conn, req) = open_request(&session, url, "application/vnd.github+json")?;
    let mut data = Vec::new();
    let mut buf = [0_u8; 8192];
    loop {
        let mut avail = 0_u32;
        if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) }.is_err() {
            break;
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(buf.len()) as u32;
        let mut read = 0_u32;
        if unsafe { WinHttpReadData(req.0, buf.as_mut_ptr().cast(), to_read, &mut read) }.is_err()
            || read == 0
        {
            break;
        }
        data.extend_from_slice(&buf[..read as usize]);
        if data.len() > 2 * 1024 * 1024 {
            return Err("响应内容过大".to_owned());
        }
    }
    String::from_utf8(data).map_err(|_| "服务器返回非 UTF-8 文本".to_owned())
}

#[allow(clippy::too_many_arguments)]
pub fn download_file_with_progress(
    url: &str,
    dest: &Path,
    downloaded: &AtomicU64,
    total: &AtomicU64,
    notify_hwnd: isize,
    notify_msg: u32,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let session = open_session()?;
    let (_conn, req) = open_request(&session, url, "application/octet-stream")?;
    let mut content_len = 0_u32;
    let mut len_size = std::mem::size_of::<u32>() as u32;
    if unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut content_len as *mut u32).cast()),
            &mut len_size,
            ptr::null_mut(),
        )
    }
    .is_ok()
        && content_len > 0
    {
        total.store(u64::from(content_len), Ordering::Release);
    }

    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let part_path = dest.with_extension("exe.part");
    let mut file = File::create(&part_path).map_err(|e| format!("创建临时下载文件失败：{e}"))?;
    let mut written = 0_u64;
    let mut buf = [0_u8; 32 * 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err("已取消下载".to_owned());
        }
        let mut avail = 0_u32;
        if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) }.is_err() {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err("下载连接中断".to_owned());
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(buf.len()) as u32;
        let mut read = 0_u32;
        if unsafe { WinHttpReadData(req.0, buf.as_mut_ptr().cast(), to_read, &mut read) }.is_err() {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err("读取下载数据失败".to_owned());
        }
        if read == 0 {
            break;
        }
        if let Err(e) = file.write_all(&buf[..read as usize]) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err(format!("写入下载文件失败：{e}"));
        }
        written += u64::from(read);
        downloaded.store(written, Ordering::Release);
        if notify_hwnd != 0 {
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(notify_hwnd as *mut c_void)),
                    notify_msg,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }
    let _ = file.flush();
    drop(file);
    if written == 0 {
        let _ = fs::remove_file(&part_path);
        return Err("下载文件为空".to_owned());
    }
    let _ = fs::remove_file(dest);
    fs::rename(&part_path, dest).map_err(|e| format!("保存安装包失败：{e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison_work() {
        assert_eq!(parse_semver("v3.2.0"), Some((3, 2, 0)));
        assert_eq!(parse_semver("3.2"), Some((3, 2, 0)));
        assert_eq!(parse_semver("V3.10.1-beta.1"), Some((3, 10, 1)));
        assert_eq!(parse_semver("invalid"), None);
        assert!(is_newer_version("v3.2.1", "3.2.0"));
        assert!(is_newer_version("3.10.0", "3.9.9"));
        assert!(!is_newer_version("3.2.0", "v3.2.0"));
        assert!(!is_newer_version("3.1.9", "3.2.0"));
        assert!(is_newer_version("4.0.0-alpha.1", "3.2.1"));
        assert!(is_newer_version("4.0.0-alpha.2", "4.0.0-alpha.1"));
        assert!(is_newer_version("4.0.0-beta.1", "4.0.0-alpha.9"));
        assert!(is_newer_version("4.0.0", "4.0.0-alpha.1"));
        assert!(!is_newer_version("4.0.0-alpha.1", "4.0.0"));
        assert!(!is_newer_version("4.0.0-alpha.1", "4.0.0-alpha.1"));
    }

    #[test]
    fn parses_github_release_json_with_setup_asset() {
        let sample = r#"{
            "tag_name": "v3.3.0",
            "name": "Bicktop 3.3.0",
            "body": "- 新增功能 A\n- 修复问题 B",
            "html_url": "https://github.com/twojv/bicktop/releases/tag/v3.3.0",
            "assets": [
                {
                    "name": "bicktop-v3.3.0-win-x64.zip",
                    "browser_download_url": "https://example.com/app.zip",
                    "size": 12345
                },
                {
                    "name": "bicktop-setup.exe",
                    "browser_download_url": "https://example.com/bicktop-setup.exe",
                    "size": 3900000
                }
            ]
        }"#;
        let info = parse_github_release_json(sample).expect("valid release JSON");
        assert_eq!(info.version, "3.3.0");
        assert_eq!(info.tag_name, "v3.3.0");
        assert_eq!(info.title, "Bicktop 3.3.0");
        assert!(info.notes.contains("新增功能 A"));
        assert_eq!(
            info.setup_url.as_deref(),
            Some("https://example.com/bicktop-setup.exe")
        );
        assert_eq!(info.setup_size, 3_900_000);
    }

    #[test]
    fn whats_new_trigger_respects_onboarding_and_last_seen_version() {
        let mut s = bicktop_core::Settings {
            onboarding_completed: false,
            ..Default::default()
        };
        assert!(!should_show_post_update_whats_new(&s));

        s.onboarding_completed = true;
        s.last_seen_version.clear();
        assert!(should_show_post_update_whats_new(&s));

        s.last_seen_version = "3.1.0".to_owned();
        assert!(should_show_post_update_whats_new(&s));

        s.show_changelog_after_update = false;
        assert!(!should_show_post_update_whats_new(&s));

        s.show_changelog_after_update = true;
        s.last_seen_version = CURRENT_VERSION.to_owned();
        assert!(!should_show_post_update_whats_new(&s));
    }

    #[test]
    fn same_version_and_manual_promotion_flag_work() {
        assert!(is_same_version("v4.0.0-alpha.1", "4.0.0-alpha.1"));
        assert!(!is_same_version("4.0.0-alpha.1", "4.0.0"));
        assert!(!is_same_version("3.9.0", "4.0.0"));

        MANUAL_REQUESTED.store(false, Ordering::Release);
        MANUAL_REQUESTED.store(true, Ordering::Release);
        let promoted = false || MANUAL_REQUESTED.swap(false, Ordering::AcqRel);
        assert!(promoted);
        assert!(!MANUAL_REQUESTED.load(Ordering::Acquire));
    }
}
