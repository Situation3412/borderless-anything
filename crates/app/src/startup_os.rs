//! Applying the start-with-Windows plan: HKCU Run key, or a Task Scheduler
//! logon task (created by an elevated helper run of this exe).

use std::os::windows::process::CommandExt;
use std::path::Path;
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

/// The exe the logon task runs: this one, or its copy in Program Files.
fn task_exe() -> String {
    startup::task_exe(&win::exe_path(), &win::program_files())
}

/// Put a copy of this exe where only administrators can change it. A running
/// exe can't be overwritten but can be renamed, so an old copy steps aside.
fn install_protected_copy(target: &str) -> Result<(), String> {
    let (source, target) = (win::exe_path(), Path::new(target));
    if source.eq_ignore_ascii_case(&target.display().to_string()) {
        return Ok(());
    }
    let dir = target.parent().ok_or("bad startup path")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let old = target.with_extension("old");
    let _ = std::fs::remove_file(&old);
    if target.exists() {
        std::fs::rename(target, &old).map_err(|e| e.to_string())?;
    }
    if let Err(e) = std::fs::copy(&source, target) {
        let _ = std::fs::rename(&old, target);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_file(&old); // fails while it's running; next time then
    Ok(())
}

fn same_contents(a: &Path, b: &Path) -> bool {
    let len = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    len(a).is_some() && len(a) == len(b) && std::fs::read(a).ok() == std::fs::read(b).ok()
}

/// Whether the logon task exists but runs the wrong exe: an unprotected one,
/// one that's gone, or another version. Slow (runs schtasks).
pub fn task_needs_repair(name: &str) -> bool {
    let Ok(out) = Command::new("schtasks.exe")
        .args(["/Query", "/TN", name, "/XML"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return false;
    };
    let target = task_exe();
    out.status.success()
        && (!startup::task_runs(&String::from_utf8_lossy(&out.stdout), &target)
            || !same_contents(Path::new(&win::exe_path()), Path::new(&target)))
}

/// Create the elevated logon task for `user`. Must run elevated.
pub fn create_task(name: &str, user: &str) -> Result<(), String> {
    let exe = task_exe();
    install_protected_copy(&exe)?;
    let xml = startup::task_xml(&exe, user);
    // schtasks wants UTF-16 (with BOM) to match the XML declaration.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    // Next to the protected exe, not in the temp folder, where another program
    // could change it before schtasks reads it.
    let file = Path::new(&exe).with_file_name(format!("{name}-task.xml"));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let path = file.display().to_string();
    let ok = schtasks(&["/Create", "/TN", name, "/XML", &path, "/F"]);
    let _ = std::fs::remove_file(&file);
    if ok { Ok(()) } else { Err("Task Scheduler refused the startup task".into()) }
}

/// Delete the logon task. Must run elevated.
pub fn delete_task(name: &str) -> Result<(), String> {
    if !task_present(name) || schtasks(&["/Delete", "/TN", name, "/F"]) {
        // Tidy up our copy, unless it's the exe that's running now.
        let copy = task_exe();
        if !copy.eq_ignore_ascii_case(&win::exe_path()) {
            let copy = Path::new(&copy);
            let _ = std::fs::remove_file(copy);
            let _ = std::fs::remove_file(copy.with_extension("old"));
            if let Some(dir) = copy.parent() {
                let _ = std::fs::remove_dir(dir); // only if it's empty now
            }
        }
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
            Step::CreateTask if elevated => create_task(name, &win::user_name())?,
            Step::DeleteTask if elevated => delete_task(name)?,
            Step::CreateTask | Step::DeleteTask => {
                let args = match step {
                    Step::CreateTask => format!("--install-task --task-user \"{}\"", win::user_name()),
                    _ => "--remove-task".into(),
                };
                match win::run_elevated(&args, true) {
                    Ok(0) => {}
                    Ok(code) => return Err(format!("the startup task couldn't be changed (code {code})")),
                    Err(_) => return Err("Windows didn't give permission".into()),
                }
            }
        }
    }
    Ok(())
}
