//! Small Win32 helpers: elevation, launching, waiting, opening folders.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dwm::{DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DwmSetWindowAttribute};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcess, OpenProcessToken, PROCESS_SYNCHRONIZE,
    WaitForSingleObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_ADD, VK_DECIMAL, VK_DIVIDE, VK_MULTIPLY, VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD2,
    VK_NUMPAD3, VK_NUMPAD4, VK_NUMPAD5, VK_NUMPAD6, VK_NUMPAD7, VK_NUMPAD8, VK_NUMPAD9, VK_SUBTRACT,
};
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, KF_FLAG_DEFAULT, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, MB_ICONWARNING, MB_OK, MessageBoxW, SW_HIDE, SW_SHOWNORMAL,
    SetForegroundWindow,
};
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

pub fn open_url(url: &str) {
    let url = HSTRING::from(url);
    unsafe {
        ShellExecuteW(None, w!("open"), &url, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// One of our own top-level windows, by title.
fn own_window(title: &str) -> Option<HWND> {
    let title = HSTRING::from(title);
    let own = std::process::id();
    let mut after = None;
    unsafe {
        while let Ok(h) = FindWindowExW(None, after, PCWSTR::null(), &title) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == own {
                return Some(h);
            }
            after = Some(h);
        }
    }
    None
}

/// Bring one of our own windows to the front.
pub fn focus_own_window(title: &str) {
    if let Some(h) = own_window(title) {
        let _ = unsafe { SetForegroundWindow(h) };
    }
}

/// Put Windows 11's Mica material behind one of our windows. False where
/// it isn't supported (Windows 10 and the first Windows 11 release).
pub fn enable_mica(title: &str) -> bool {
    let Some(h) = own_window(title) else { return false };
    let kind = DWMSBT_MAINWINDOW;
    unsafe {
        DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &kind as *const _ as *const c_void,
            size_of_val(&kind) as u32,
        )
    }
    .is_ok()
}

/// The numpad key held right now, if any.
pub fn numpad_key() -> Option<&'static str> {
    const KEYS: [(VIRTUAL_KEY, &str); 15] = [
        (VK_NUMPAD0, "Num0"),
        (VK_NUMPAD1, "Num1"),
        (VK_NUMPAD2, "Num2"),
        (VK_NUMPAD3, "Num3"),
        (VK_NUMPAD4, "Num4"),
        (VK_NUMPAD5, "Num5"),
        (VK_NUMPAD6, "Num6"),
        (VK_NUMPAD7, "Num7"),
        (VK_NUMPAD8, "Num8"),
        (VK_NUMPAD9, "Num9"),
        (VK_ADD, "NumAdd"),
        (VK_SUBTRACT, "NumSubtract"),
        (VK_MULTIPLY, "NumMultiply"),
        (VK_DIVIDE, "NumDivide"),
        (VK_DECIMAL, "NumDecimal"),
    ];
    KEYS.iter().find(|(vk, _)| unsafe { GetKeyState(vk.0.into()) } < 0).map(|(_, name)| *name)
}

/// The Program Files folders, from Windows itself rather than environment
/// variables, which any program can change for the user.
pub fn program_files() -> Vec<String> {
    [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86]
        .iter()
        .filter_map(|id| unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s
        })
        .collect()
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
