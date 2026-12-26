//! Applying the start-with-Windows plan: HKCU Run key, or a Task Scheduler
//! logon task (created by an elevated helper run of this exe).

use std::path::Path;

use borderless_core::startup::{self, Problem, StartupState, Step};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, HSTRING, w};

use crate::win;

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

/// Call Task Scheduler's API with its root folder. Like a C# `using` block:
/// COM is set up before and cleaned up after.
/// Don't return COM objects from `f`: releasing one after the cleanup crashes.
fn with_tasks<T>(f: impl FnOnce(&ITaskFolder) -> windows::core::Result<T>) -> windows::core::Result<T> {
    unsafe {
        // Fails harmlessly if this thread already uses COM another way.
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let none = VARIANT::default();
            service.Connect(&none, &none, &none, &none)?;
            f(&service.GetFolder(&BSTR::from("\\"))?)
        })();
        if com.is_ok() {
            CoUninitialize();
        }
        result
    }
}

/// The definition of the task called `name`, if there is one.
fn task_definition(name: &str) -> Option<String> {
    with_tasks(|folder| unsafe { folder.GetTask(&BSTR::from(name))?.Xml() }).ok().map(|x| x.to_string())
}

fn register_task(name: &str, xml: &str) -> windows::core::Result<()> {
    let none = VARIANT::default();
    with_tasks(|folder| unsafe {
        let task = folder.RegisterTask(
            &BSTR::from(name),
            &BSTR::from(xml),
            TASK_CREATE_OR_UPDATE.0,
            &none,
            &none,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &none,
        )?;
        drop(task);
        Ok(())
    })
}

/// Whether this exe may be started as administrator at sign-in.
fn is_installed_for_everyone() -> bool {
    startup::is_protected(&win::exe_path(), &win::program_files())
}

/// What's wrong with how Borderless starts with Windows, if anything.
pub fn problem(name: &str, want: StartupState) -> Option<Problem> {
    let exe = task_definition(name).and_then(|xml| startup::task_command(&xml));
    let ok = exe.is_some_and(|e| startup::is_protected(&e, &win::program_files()) && Path::new(&e).exists());
    startup::problem(current(name), want, ok)
}

/// Create the elevated logon task for `user`. Must run elevated.
pub fn create_task(name: &str, user: &str) -> Result<(), String> {
    if !is_installed_for_everyone() {
        return Err(borderless_ui::messages::NEEDS_INSTALL.into());
    }
    register_task(name, &startup::task_xml(&win::exe_path(), user))
        .map_err(|e| format!("Task Scheduler refused the startup task ({})", e.message()))
}

/// Delete the logon task. Must run elevated.
pub fn delete_task(name: &str) -> Result<(), String> {
    if task_definition(name).is_none() {
        return Ok(());
    }
    with_tasks(|folder| unsafe { folder.DeleteTask(&BSTR::from(name), 0) })
        .map_err(|e| format!("couldn't remove the startup task ({})", e.message()))
}

pub fn current(name: &str) -> StartupState {
    StartupState { run_key: run_key_present(name), task: task_definition(name).is_some() }
}

/// Run the steps. Task changes need administrator rights: done directly when
/// elevated, otherwise via one UAC prompt (blocking, so call off the UI thread).
pub fn apply(name: &str, steps: &[Step], elevated: bool) -> Result<(), String> {
    // Check first, so a refusal changes nothing and shows no UAC prompt.
    if steps.contains(&Step::CreateTask) && !is_installed_for_everyone() {
        return Err(borderless_ui::messages::NEEDS_INSTALL.into());
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tasks_are_no_problem() {
        let name = format!("Borderless-test-missing-{}", std::process::id());
        assert_eq!(task_definition(&name), None);
        assert_eq!(delete_task(&name), Ok(()));
    }

    #[test]
    fn an_exe_outside_program_files_gets_no_elevated_task() {
        let name = format!("Borderless-test-refused-{}", std::process::id());
        assert!(create_task(&name, &win::user_name()).is_err());
        assert!(apply(&name, &[Step::RemoveRunKey, Step::CreateTask], false).is_err());
        assert_eq!(task_definition(&name), None);
    }

    /// The task lives for a moment. Without administrator rights (CI has
    /// them) it's a tamer one: not elevated, and never started by itself.
    #[test]
    fn a_task_can_be_registered_read_and_deleted() {
        let name = format!("Borderless-test-{}", std::process::id());
        let exe = r"C:\Program Files\Borderless & Co\borderless.exe";
        let mut xml = startup::task_xml(exe, &win::user_name());
        if !win::is_elevated() {
            xml = xml.replace("HighestAvailable", "LeastPrivilege");
            let (start, rest) = xml.split_once("<Triggers>").unwrap();
            xml = format!("{start}{}", rest.split_once("</Triggers>").unwrap().1);
        }
        let registered = register_task(&name, &xml);
        let definition = task_definition(&name);
        let deleted = delete_task(&name);
        registered.unwrap();
        assert_eq!(startup::task_command(&definition.unwrap()).as_deref(), Some(exe));
        assert_eq!(deleted, Ok(()));
        assert_eq!(task_definition(&name), None);
    }
}
