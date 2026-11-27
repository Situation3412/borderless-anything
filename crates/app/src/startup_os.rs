//! Applying the start-with-Windows plan: HKCU Run key, or a Task Scheduler
//! logon task (created by an elevated helper run of this exe).

use std::os::windows::process::CommandExt;
use std::process::Command;

use borderless_core::startup::{self, StartupState, Step};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, w};

use crate::win;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_KEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

fn run_key_present(name: &str) -> bool {
    let name = HSTRING::from(name);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, &name, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS
    }
}

fn set_run_key(name: &str, exe: &str) -> Result<(), String> {
    let value: Vec<u16> = startup::run_command(exe).encode_utf16().chain([0]).collect();
    let name = HSTRING::from(name);
    let r = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            &name,
            REG_SZ.0,
            Some(value.as_ptr() as *const _),
            (value.len() * 2) as u32,
        )
    };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("couldn't write the Run key ({})", r.0)) }
}

fn remove_run_key(name: &str) -> Result<(), String> {
    let name = HSTRING::from(name);
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, &name) };
    Ok(())
}

fn schtasks(args: &[&str]) -> bool {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn task_present(name: &str) -> bool {
    schtasks(&["/Query", "/TN", name])
}

/// Create the elevated logon task. Must run elevated.
pub fn create_task(name: &str) -> Result<(), String> {
    let xml = startup::task_xml(&win::exe_path(), &win::user_name());
    // schtasks wants UTF-16 (with BOM) to match the XML declaration.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    let file = std::env::temp_dir().join(format!("{name}-task.xml"));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let path = file.display().to_string();
    let ok = schtasks(&["/Create", "/TN", name, "/XML", &path, "/F"]);
    let _ = std::fs::remove_file(&file);
    if ok { Ok(()) } else { Err("Task Scheduler refused the startup task".into()) }
}

/// Delete the logon task. Must run elevated.
pub fn delete_task(name: &str) -> Result<(), String> {
    if !task_present(name) || schtasks(&["/Delete", "/TN", name, "/F"]) {
        Ok(())
    } else {
        Err("couldn't remove the startup task".into())
    }
}

pub fn current(name: &str) -> StartupState {
    StartupState { run_key: run_key_present(name), task: task_present(name) }
}

/// Run the steps. Task changes need administrator rights: done directly when
/// elevated, otherwise via one UAC prompt (blocking, so call off the UI thread).
pub fn apply(name: &str, steps: &[Step], elevated: bool) -> Result<(), String> {
    for step in steps {
        match step {
            Step::AddRunKey => set_run_key(name, &win::exe_path())?,
            Step::RemoveRunKey => remove_run_key(name)?,
            Step::CreateTask if elevated => create_task(name)?,
            Step::DeleteTask if elevated => delete_task(name)?,
            Step::CreateTask | Step::DeleteTask => {
                let flag = if *step == Step::CreateTask { "--install-task" } else { "--remove-task" };
                match win::run_elevated(flag, true) {
                    Ok(0) => {}
                    Ok(code) => return Err(format!("the startup task couldn't be changed (code {code})")),
                    Err(_) => return Err("Windows didn't give permission".into()),
                }
            }
        }
    }
    Ok(())
}
