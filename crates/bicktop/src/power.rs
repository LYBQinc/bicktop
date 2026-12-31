//! Thin Win32 boundary for Win10 power commands, account commands, and left-rail
//! quick shortcuts. Every automated run keeps dry-run/test guards intact.

use std::sync::OnceLock;

use bicktop_core::{AccountCommand, PowerCommand, RailItem};
use windows::Win32::Foundation::{CloseHandle, ERROR_NOT_ALL_ASSIGNED, GetLastError, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    EWX_LOGOFF, EWX_POWEROFF, EWX_REBOOT, ExitWindowsEx, LockWorkStation,
    SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER, SHTDN_REASON_MINOR_OTHER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{
    FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos,
    KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

struct TokenHandle(HANDLE);

impl Drop for TokenHandle {
    fn drop(&mut self) {
        // SAFETY: The handle came from OpenProcessToken and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn current_user_display_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "用户".to_owned())
    })
    .as_str()
}

pub fn execute(command: PowerCommand) -> Result<(), String> {
    if crate::dryrun::enabled("BICKTOP_POWER_DRYRUN") {
        return crate::dryrun::append("power", command.action_name(), None);
    }
    if cfg!(test) || crate::dryrun::enabled("BICKTOP_DISABLE_POWER_ACTIONS") {
        return Ok(());
    }
    match command {
        PowerCommand::Sleep => suspend(false),
        PowerCommand::Hibernate => suspend(true),
        PowerCommand::Shutdown => shutdown_or_restart(PowerCommand::Shutdown),
        PowerCommand::Restart => shutdown_or_restart(PowerCommand::Restart),
    }
}

pub fn execute_account(command: AccountCommand) -> Result<(), String> {
    if crate::dryrun::enabled("BICKTOP_POWER_DRYRUN") {
        return crate::dryrun::append("account", command.action_name(), None);
    }
    if cfg!(test) || crate::dryrun::enabled("BICKTOP_DISABLE_POWER_ACTIONS") {
        return Ok(());
    }
    match command {
        AccountCommand::ChangeAccountSettings => shell_open_str("ms-settings:yourinfo"),
        AccountCommand::Lock => unsafe { LockWorkStation() }.map_err(|e| e.to_string()),
        AccountCommand::SignOut => {
            let reason =
                SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
            unsafe { ExitWindowsEx(EWX_LOGOFF, reason) }.map_err(|e| e.to_string())
        }
    }
}

pub fn open_rail_shortcut(item: RailItem) -> Result<(), String> {
    if crate::dryrun::enabled("BICKTOP_POWER_DRYRUN") {
        return crate::dryrun::append("rail", item.label(), None);
    }
    if cfg!(test) {
        return Ok(());
    }
    match item {
        RailItem::Settings => shell_open_str("ms-settings:"),
        RailItem::Explorer => shell_open_str("explorer.exe"),
        RailItem::Documents => open_known_folder(&FOLDERID_Documents),
        RailItem::Downloads => open_known_folder(&FOLDERID_Downloads),
        RailItem::Music => open_known_folder(&FOLDERID_Music),
        RailItem::Pictures => open_known_folder(&FOLDERID_Pictures),
        RailItem::Videos => open_known_folder(&FOLDERID_Videos),
        RailItem::Network => shell_open_str("shell:NetworkPlacesFolder"),
        RailItem::PersonalFolder => {
            let home = std::env::var("USERPROFILE").map_err(|_| "未找到用户个人目录".to_owned())?;
            shell_open_str(&home)
        }
        RailItem::ViewToggle | RailItem::Account | RailItem::Power => Ok(()),
    }
}

fn open_known_folder(folder_id: &windows::core::GUID) -> Result<(), String> {
    let raw = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) }
        .map_err(|e| e.to_string())?;
    let path = unsafe { raw.to_string() }.map_err(|e| e.to_string());
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    shell_open_str(&path?)
}

fn shell_open_str(target: &str) -> Result<(), String> {
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize <= 32 {
        Err(format!("无法打开：{target}"))
    } else {
        Ok(())
    }
}

fn suspend(hibernate: bool) -> Result<(), String> {
    let flag = u8::from(hibernate);
    // SAFETY: SetSuspendState has no pointer parameters. `flag=0` requests
    // Sleep, `flag=1` requests Hibernate, no force action, normal wake events.
    let result = unsafe { SetSuspendState(flag, 0, 0) };
    if result == 0 {
        Err(windows::core::Error::from_thread().to_string())
    } else {
        Ok(())
    }
}

fn shutdown_or_restart(command: PowerCommand) -> Result<(), String> {
    enable_shutdown_privilege()?;
    let flags = match command {
        PowerCommand::Shutdown => EWX_POWEROFF,
        PowerCommand::Restart => EWX_REBOOT,
        PowerCommand::Sleep | PowerCommand::Hibernate => {
            unreachable!("suspend commands handled separately")
        }
    };
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    // SAFETY: ExitWindowsEx takes plain flags and a reason. No force bit set.
    unsafe { ExitWindowsEx(flags, reason) }.map_err(|error| error.to_string())
}

fn enable_shutdown_privilege() -> Result<(), String> {
    let mut raw_token = HANDLE::default();
    // SAFETY: raw_token is a valid out pointer and GetCurrentProcess returns a
    // pseudo-handle that must not be closed.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut raw_token,
        )
    }
    .map_err(|error| error.to_string())?;
    let _token = TokenHandle(raw_token);

    let mut luid = LUID::default();
    // SAFETY: The privilege name is a static NUL-terminated UTF-16 string and
    // luid is a valid out pointer.
    unsafe { LookupPrivilegeValueW(None, w!("SeShutdownPrivilege"), &mut luid) }
        .map_err(|error| error.to_string())?;
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    // SAFETY: privileges is initialized for one LUID and remains live.
    let result = unsafe {
        AdjustTokenPrivileges(
            raw_token,
            false,
            Some(&privileges),
            std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
            None,
            None,
        )
    };
    result.map_err(|error| error.to_string())?;
    if unsafe { GetLastError() } == ERROR_NOT_ALL_ASSIGNED {
        return Err("当前令牌未分配关机权限（SeShutdownPrivilege）".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_clean_dryrun() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|error| error.into_inner())
    }

    #[test]
    fn tests_are_statically_suppressed_even_without_environment_guards() {
        let _guard = with_clean_dryrun();
        let dryrun = std::env::var_os("BICKTOP_POWER_DRYRUN");
        let disable = std::env::var_os("BICKTOP_DISABLE_POWER_ACTIONS");
        let log = std::env::var_os("BICKTOP_DRYRUN_LOG");
        unsafe {
            std::env::remove_var("BICKTOP_POWER_DRYRUN");
            std::env::remove_var("BICKTOP_DISABLE_POWER_ACTIONS");
            std::env::remove_var("BICKTOP_DRYRUN_LOG");
        }
        for command in PowerCommand::ALL {
            assert!(execute(command).is_ok());
        }
        for command in AccountCommand::ALL {
            assert!(execute_account(command).is_ok());
        }
        unsafe {
            if let Some(value) = dryrun {
                std::env::set_var("BICKTOP_POWER_DRYRUN", value);
            }
            if let Some(value) = disable {
                std::env::set_var("BICKTOP_DISABLE_POWER_ACTIONS", value);
            }
            if let Some(value) = log {
                std::env::set_var("BICKTOP_DRYRUN_LOG", value);
            }
        }
    }
}
