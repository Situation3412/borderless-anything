//! Small Win32 helpers: elevation, launching, waiting, opening folders.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcess, OpenProcessToken, PROCESS_SYNCHRONIZE,
    WaitForSingleObject,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW, SW_HIDE, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut c_void),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

pub fn exe_path() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

/// Run this exe elevated (UAC prompt) with `args`. `wait` = wait for it and
/// return its exit code. Err if the user declined the prompt.
pub fn run_elevated(args: &str, wait: bool) -> Result<u32, String> {
    let file = HSTRING::from(exe_path());
    let params = HSTRING::from(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: if wait { SW_HIDE.0 } else { SW_SHOWNORMAL.0 },
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|e| format!("Windows didn't start it ({})", e.message()))?;
        let process = info.hProcess;
        if process.is_invalid() {
            return Ok(0);
        }
        let mut code = 0u32;
        if wait {
            WaitForSingleObject(process, INFINITE);
            let _ = GetExitCodeProcess(process, &mut code);
        }
        let _ = CloseHandle(process);
        Ok(code)
    }
}

/// Wait (up to `timeout_ms`) for a process to exit.
pub fn wait_for_pid(pid: u32, timeout_ms: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let r = WaitForSingleObject(p, timeout_ms);
            if r != WAIT_OBJECT_0 {
                tracing::warn!(pid, "previous instance didn't exit in time");
            }
            let _ = CloseHandle(p);
        }
    }
}

pub fn open_folder(path: &Path) {
    let _ = std::fs::create_dir_all(path);
    let p = HSTRING::from(path.as_os_str());
    unsafe {
        ShellExecuteW(None, w!("open"), &p, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// DOMAIN\user, for the logon task.
pub fn user_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.is_empty() => format!("{domain}\\{user}"),
        _ => user,
    }
}

/// Report a problem to the user: in the terminal if launched from one,
/// otherwise in a message box (never when `BORDERLESS_NO_DIALOGS` is set,
/// which the automated tests use).
pub fn message_box(text: &str) {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    tracing::warn!("{text}");
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok() {
        eprintln!("{text}");
        return;
    }
    if std::env::var_os("BORDERLESS_NO_DIALOGS").is_some() {
        return;
    }
    let text = HSTRING::from(text);
    unsafe {
        MessageBoxW(None, &text, w!("Borderless"), MB_OK | MB_ICONWARNING);
    }
}
