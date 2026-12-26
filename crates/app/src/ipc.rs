//! Talking to the running instance: a hidden message-only window receives
//! commands (WM_COPYDATA) from later launches like `borderless.exe --action pause`.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;

use borderless_core::command::Command;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    FindWindowExW, HWND_MESSAGE, MSGFLT_ALLOW, RegisterClassExW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSEXW,
};
use windows::core::{HSTRING, PCWSTR};

/// Identifies our messages (in COPYDATASTRUCT::dwData).
const MAGIC: usize = 0x0B0D_1E55;

type Handler = Box<dyn Fn(Command)>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = RefCell::new(None);
}

fn class_name(instance: &str) -> HSTRING {
    HSTRING::from(format!("Borderless.Ipc.{instance}"))
}

/// Keeps the receiving window alive.
pub struct Server {
    _hwnd: HWND,
}

/// Start receiving commands on this (the UI) thread.
pub fn serve(instance: &str, handler: impl Fn(Command) + 'static) -> Option<Server> {
    HANDLER.with(|h| *h.borrow_mut() = Some(Box::new(handler)));
    let class = class_name(instance);
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: module.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            PCWSTR(class.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module.into()),
            None,
        )
        .ok()?;
        // When Borderless runs elevated, still accept commands from normal launches.
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        Some(Server { _hwnd: hwnd })
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        if cds.dwData == MAGIC && !cds.lpData.is_null() {
            let bytes = unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
            if let Some(cmd) = std::str::from_utf8(bytes).ok().and_then(Command::decode) {
                HANDLER.with(|h| {
                    if let Some(f) = h.borrow().as_ref() {
                        f(cmd);
                    }
                });
                return LRESULT(1);
            }
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// Send a command to the running instance. True if it accepted it.
pub fn send(instance: &str, cmd: &Command) -> bool {
    let class = class_name(instance);
    let text = cmd.encode();
    unsafe {
        // We were just started by the user, so we may pass that right on: it
        // lets the running instance bring its window to the front.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let Ok(target) = FindWindowExW(Some(HWND_MESSAGE), None, &class, PCWSTR::null()) else {
            return false;
        };
        let cds =
            COPYDATASTRUCT { dwData: MAGIC, cbData: text.len() as u32, lpData: text.as_ptr() as *mut c_void };
        let mut result = 0usize;
        let sent = SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            5000,
            Some(&mut result),
        );
        sent.0 != 0 && result == 1
    }
}
