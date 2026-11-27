//! Only one Borderless per user session, via a named mutex.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

/// Holds the mutex for as long as it lives (released on drop, like `using`).
pub struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// `None` if another instance already holds the mutex.
pub fn acquire() -> Option<Instance> {
    let handle =
        unsafe { CreateMutexW(None, true, w!("Local\\Borderless.SingleInstance")) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let _ = unsafe { CloseHandle(handle) };
        return None;
    }
    Some(Instance(handle))
}
