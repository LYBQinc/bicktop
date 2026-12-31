//! Background scanner producing the exact Win10 Start Menu left-side app tree
//! (`%ProgramData%` + `%APPDATA%` `Start Menu\Programs` + `FOLDERID_AppsFolder`).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use bicktop_core::{
    StartAppGroup, StartAppItem, StartAppNode, TileSourceKind, build_start_app_tree,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::PWSTR;

pub const WM_APP_START_TREE_READY: u32 = WM_APP + 44;

const RECENT_WINDOW: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MAX_RECENT_ITEMS: usize = 4;

pub struct StartAppTreeService {
    result: Arc<Mutex<Option<Vec<StartAppGroup>>>>,
    started: bool,
}

impl Default for StartAppTreeService {
    fn default() -> Self {
        Self::new()
    }
}

impl StartAppTreeService {
    #[must_use]
    pub fn new() -> Self {
        Self {
            result: Arc::new(Mutex::new(None)),
            started: false,
        }
    }

    pub fn start(&mut self, hwnd: HWND) {
        if self.started {
            return;
        }
        self.started = true;
        let slot = Arc::clone(&self.result);
        let hwnd_raw = hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("bicktop-start-tree".to_owned())
            .spawn(move || {
                let groups = scan_system_start_app_tree();
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(groups);
                }
                if hwnd_raw != 0 {
                    let target = HWND(hwnd_raw as *mut std::ffi::c_void);
                    unsafe {
                        let _ = PostMessageW(
                            Some(target),
                            WM_APP_START_TREE_READY,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
    }

    pub fn take_ready(&self) -> Option<Vec<StartAppGroup>> {
        self.result.lock().ok().and_then(|mut guard| guard.take())
    }
}

fn is_shortcut_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url"))
}

fn should_skip_shortcut(stem: &str) -> bool {
    let lower = stem.to_lowercase();
    lower.contains("uninstall")
        || lower.contains("卸载")
        || matches!(
            lower.as_str(),
            "administrative tools" | "windows administrative tools" | "管理工具"
        )
}

fn should_skip_folder(name: &str) -> bool {
    let lower = name.to_lowercase();
    matches!(lower.as_str(), "startup" | "启动" | "administrative tools")
}

fn modified_time(path: &Path) -> SystemTime {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn scan_shortcuts_in_dir(
    dir: &Path,
    out: &mut Vec<(StartAppItem, SystemTime)>,
    seen_targets: &mut HashSet<String>,
    seen_titles: &mut HashSet<String>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && is_shortcut_file(&path) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let title = stem.trim();
            if title.is_empty() || should_skip_shortcut(title) {
                continue;
            }
            let target = path.to_string_lossy().into_owned();
            let title_key = title.to_lowercase();
            let norm = target.to_lowercase();
            if !seen_targets.insert(norm) || !seen_titles.insert(title_key) {
                continue;
            }
            out.push((
                StartAppItem {
                    title: title.to_owned(),
                    target,
                    kind: TileSourceKind::Application,
                    is_recent: false,
                },
                modified_time(&path),
            ));
        }
    }
}

fn scan_subfolder_recursive(
    dir: &Path,
    depth: usize,
    out: &mut Vec<(StartAppItem, SystemTime)>,
    seen_targets: &mut HashSet<String>,
    seen_titles: &mut HashSet<String>,
) {
    if depth > 3 {
        return;
    }
    scan_shortcuts_in_dir(dir, out, seen_targets, seen_titles);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_subfolder_recursive(&path, depth + 1, out, seen_targets, seen_titles);
        }
    }
}

fn pwstr_to_string_and_free(pwstr: PWSTR) -> Option<String> {
    if pwstr.is_null() {
        return None;
    }
    let text = unsafe { pwstr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pwstr.0.cast())) };
    text
}

fn enumerate_uwp_apps(existing_titles: &mut HashSet<String>) -> Vec<StartAppItem> {
    let mut apps = Vec::new();
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let need_uninit = com_hr.is_ok();
    (|| {
        let Ok(folder): Result<IShellItem, _> =
            (unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) })
        else {
            return;
        };
        let Ok(enumerator): Result<IEnumShellItems, _> =
            (unsafe { folder.BindToHandler(None, &BHID_EnumItems) })
        else {
            return;
        };
        let mut batch: [Option<IShellItem>; 16] = Default::default();
        let mut fetched = 0_u32;
        while unsafe { enumerator.Next(&mut batch, Some(&mut fetched)) }.is_ok() && fetched > 0 {
            for slot in batch.iter_mut().take(fetched as usize) {
                let Some(item) = slot.take() else {
                    continue;
                };
                let Some(title) = (unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) })
                    .ok()
                    .and_then(pwstr_to_string_and_free)
                else {
                    continue;
                };
                let Some(parsing) = (unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) })
                    .ok()
                    .and_then(pwstr_to_string_and_free)
                else {
                    continue;
                };
                let title_trim = title.trim();
                if title_trim.is_empty()
                    || parsing.trim().is_empty()
                    || Path::new(&parsing).is_absolute()
                {
                    continue;
                }
                if !existing_titles.insert(title_trim.to_lowercase()) {
                    continue;
                }
                apps.push(StartAppItem {
                    title: title_trim.to_owned(),
                    target: format!("shell:AppsFolder\\{parsing}"),
                    kind: TileSourceKind::Application,
                    is_recent: false,
                });
            }
        }
    })();
    if need_uninit {
        unsafe { CoUninitialize() };
    }
    apps
}

#[must_use]
pub fn scan_system_start_app_tree() -> Vec<StartAppGroup> {
    let mut roots = Vec::new();
    if let Some(prog) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(prog).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    let mut top_apps: Vec<(StartAppItem, SystemTime)> = Vec::new();
    let mut folders: BTreeMap<String, (String, Vec<(StartAppItem, SystemTime)>)> = BTreeMap::new();
    let mut seen_targets = HashSet::new();
    let mut seen_titles = HashSet::new();

    for root in roots {
        scan_shortcuts_in_dir(&root, &mut top_apps, &mut seen_targets, &mut seen_titles);
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if should_skip_folder(name) {
                continue;
            }
            let key = name.to_lowercase();
            let slot = folders
                .entry(key)
                .or_insert_with(|| (name.to_owned(), Vec::new()));
            scan_subfolder_recursive(&path, 0, &mut slot.1, &mut seen_targets, &mut seen_titles);
        }
    }

    // Mark up to MAX_RECENT_ITEMS shortcuts modified within the last 7 days as recent.
    let cutoff = SystemTime::now()
        .checked_sub(RECENT_WINDOW)
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut recent_candidates: Vec<(SystemTime, String)> = Vec::new();
    for (item, mtime) in &top_apps {
        if *mtime >= cutoff {
            recent_candidates.push((*mtime, item.target.clone()));
        }
    }
    for (_, children) in folders.values() {
        for (item, mtime) in children {
            if *mtime >= cutoff {
                recent_candidates.push((*mtime, item.target.clone()));
            }
        }
    }
    recent_candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    let recent_targets: HashSet<String> = recent_candidates
        .into_iter()
        .take(MAX_RECENT_ITEMS)
        .map(|(_, t)| t)
        .collect();

    let mut nodes: Vec<StartAppNode> = Vec::new();
    for (mut item, _) in top_apps {
        if recent_targets.contains(&item.target) {
            item.is_recent = true;
        }
        nodes.push(StartAppNode::App(item));
    }
    for (_, (name, items)) in folders {
        if items.is_empty() {
            continue;
        }
        let children: Vec<StartAppItem> = items
            .into_iter()
            .map(|(mut item, _)| {
                if recent_targets.contains(&item.target) {
                    item.is_recent = true;
                }
                item
            })
            .collect();
        nodes.push(StartAppNode::Folder { name, children });
    }
    for app in enumerate_uwp_apps(&mut seen_titles) {
        nodes.push(StartAppNode::App(app));
    }
    build_start_app_tree(nodes)
}
