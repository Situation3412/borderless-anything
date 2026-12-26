//! Asks GitHub for the latest release. Nothing about the user is sent: just
//! one GET with a generic user agent.

use std::ffi::c_void;
use std::ptr::null_mut;

use borderless_core::update;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{PCWSTR, w};

pub const RELEASES_PAGE: &str = "https://github.com/Situation3412/borderless-anything/releases/latest";

/// Closes a WinHTTP handle when dropped (like SafeHandle in C#).
struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Self, String> {
        if h.is_null() { Err(windows::core::Error::from_thread().message()) } else { Ok(Self(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Status code and body of the "latest release" request.
fn fetch() -> Result<(u32, String), String> {
    let err = |e: windows::core::Error| e.message();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Borderless"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 10_000).map_err(err)?;
        let host = Handle::new(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            w!("/repos/Situation3412/borderless-anything/releases/latest"),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(err)?;
        WinHttpReceiveResponse(request.0, null_mut()).map_err(err)?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut _ as *mut c_void),
            &mut len,
            null_mut(),
        )
        .map_err(err)?;
        let mut body = Vec::new();
        let mut buf = [0u8; 8192];
        while body.len() < 1_000_000 {
            let mut read = 0u32;
            WinHttpReadData(request.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut read)
                .map_err(err)?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
        }
        Ok((status, String::from_utf8_lossy(&body).into_owned()))
    }
}

pub struct Answer {
    pub text: String,
    pub available: bool,
}

/// Blocking: call off the UI thread.
pub fn check(current: &str) -> Answer {
    let (text, available) = match fetch() {
        Ok((200, body)) => match update::latest_tag(&body) {
            Some(tag) if update::is_newer(current, &tag) => {
                (format!("Version {} is available.", tag.trim_start_matches('v')), true)
            }
            Some(_) => ("You have the latest version.".into(), false),
            None => ("GitHub's answer didn't make sense.".into(), false),
        },
        Ok((404, _)) => ("There are no releases yet.".into(), false),
        Ok((status, _)) => (format!("GitHub couldn't answer (code {status})."), false),
        Err(e) => (format!("Couldn't reach GitHub: {}", e.trim()), false),
    };
    Answer { text, available }
}
