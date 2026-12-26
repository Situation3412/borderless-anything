//! Start-with-Windows logic. Normal startup uses the HKCU Run key; "run as
//! administrator" uses a Task Scheduler logon task with highest privileges
//! (the only way to start elevated at sign-in without a UAC prompt).
//! The OS calls live in the app; this module decides what to do.

use crate::settings::General;

pub const TASK_NAME: &str = "Borderless";
pub const RUN_VALUE_NAME: &str = "Borderless";
pub const AUTOSTART_ARG: &str = "--autostart";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StartupState {
    pub run_key: bool,
    pub task: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    AddRunKey,
    RemoveRunKey,
    CreateTask,
    DeleteTask,
}

impl Step {
    /// Creating or deleting a highest-privilege task needs administrator rights.
    pub fn needs_elevation(self) -> bool {
        matches!(self, Step::CreateTask | Step::DeleteTask)
    }
}

pub fn desired(g: &General) -> StartupState {
    StartupState {
        run_key: g.start_with_windows && !g.run_as_admin,
        task: g.start_with_windows && g.run_as_admin,
    }
}

/// What to change to get from `current` to `want`. The Run key is updated
/// even when already present, so a moved exe gets its new path.
pub fn steps(current: StartupState, want: StartupState) -> Vec<Step> {
    let mut steps = Vec::new();
    match (current.run_key, want.run_key) {
        (_, true) => steps.push(Step::AddRunKey),
        (true, false) => steps.push(Step::RemoveRunKey),
        (false, false) => {}
    }
    match (current.task, want.task) {
        (false, true) => steps.push(Step::CreateTask),
        (true, false) => steps.push(Step::DeleteTask),
        _ => {}
    }
    steps
}

/// The Run key value: the quoted exe path plus the autostart flag.
pub fn run_command(exe: &str) -> String {
    format!("\"{exe}\" {AUTOSTART_ARG}")
}

/// Whether `path` is somewhere below `folder` (Windows paths, any case).
fn is_below(path: &str, folder: &str) -> bool {
    let (path, folder) = (path.to_lowercase(), folder.trim_end_matches('\\').to_lowercase());
    !folder.is_empty()
        && !path.split('\\').any(|part| part == "..")
        && path.strip_prefix(&folder).is_some_and(|rest| rest.starts_with('\\'))
}

/// The exe the elevated task should run. It must sit where only an
/// administrator can replace it, or any program could swap it and be
/// started elevated at the next sign-in. If we're not already in a Program
/// Files folder, that means a copy of us in the first one.
pub fn task_exe(current_exe: &str, program_files: &[String]) -> String {
    if program_files.iter().any(|f| is_below(current_exe, f)) {
        return current_exe.to_owned();
    }
    let root = program_files.first().map_or(r"C:\Program Files", |f| f.trim_end_matches('\\'));
    format!(r"{root}\Borderless\borderless.exe")
}

/// Whether an existing task definition (from `schtasks /XML`) runs `exe`.
pub fn task_runs(task_xml: &str, exe: &str) -> bool {
    task_xml.to_lowercase().contains(&format!("<command>{}</command>", xml_escape(exe).to_lowercase()))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Task Scheduler definition: at this user's sign-in, run elevated, never
/// time out, run on battery.
pub fn task_xml(exe: &str, user: &str) -> String {
    let (exe, user) = (xml_escape(exe), xml_escape(user));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts Borderless as administrator when you sign in.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>{AUTOSTART_ARG}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn general(start: bool, admin: bool) -> General {
        General { start_with_windows: start, run_as_admin: admin, ..General::default() }
    }

    #[test]
    fn desired_state() {
        assert_eq!(desired(&general(false, false)), StartupState { run_key: false, task: false });
        assert_eq!(desired(&general(false, true)), StartupState { run_key: false, task: false });
        assert_eq!(desired(&general(true, false)), StartupState { run_key: true, task: false });
        assert_eq!(desired(&general(true, true)), StartupState { run_key: false, task: true });
    }

    #[test]
    fn transitions() {
        let none = StartupState::default();
        let key = StartupState { run_key: true, task: false };
        let task = StartupState { run_key: false, task: true };
        let both = StartupState { run_key: true, task: true };
        assert_eq!(steps(none, none), vec![]);
        assert_eq!(steps(none, key), vec![Step::AddRunKey]);
        assert_eq!(steps(key, key), vec![Step::AddRunKey], "refreshes the path");
        assert_eq!(steps(key, none), vec![Step::RemoveRunKey]);
        assert_eq!(steps(key, task), vec![Step::RemoveRunKey, Step::CreateTask]);
        assert_eq!(steps(task, key), vec![Step::AddRunKey, Step::DeleteTask]);
        assert_eq!(steps(task, task), vec![]);
        assert_eq!(steps(both, none), vec![Step::RemoveRunKey, Step::DeleteTask]);
    }

    #[test]
    fn elevation_is_only_needed_for_the_task() {
        assert!(Step::CreateTask.needs_elevation());
        assert!(Step::DeleteTask.needs_elevation());
        assert!(!Step::AddRunKey.needs_elevation());
        assert!(!Step::RemoveRunKey.needs_elevation());
    }

    #[test]
    fn the_task_runs_a_protected_exe() {
        let roots = [r"C:\Program Files".to_string(), r"C:\Program Files (x86)\".to_string()];
        let copy = r"C:\Program Files\Borderless\borderless.exe";
        assert_eq!(task_exe(r"C:\Users\me\Downloads\borderless.exe", &roots), copy);
        assert_eq!(task_exe(r"C:\Program Files Evil\b.exe", &roots), copy);
        assert_eq!(task_exe(r"C:\Program Files\..\Users\me\b.exe", &roots), copy);
        assert_eq!(task_exe(r"c:\program files\Mine\b.exe", &roots), r"c:\program files\Mine\b.exe");
        assert_eq!(task_exe(r"C:\Program Files (x86)\b.exe", &roots), r"C:\Program Files (x86)\b.exe");
        assert_eq!(task_exe(r"D:\b.exe", &[]), copy);
        assert_eq!(task_exe(r"\b.exe", &[String::new()]), r"\Borderless\borderless.exe");
    }

    #[test]
    fn task_definitions_are_checked_for_their_exe() {
        let xml = task_xml(r"C:\A & B\b.exe", "me");
        assert!(task_runs(&xml, r"c:\a & b\B.exe"));
        assert!(!task_runs(&xml, r"C:\A & B\other.exe"));
        assert!(!task_runs("", "b.exe"));
    }

    #[test]
    fn run_command_quotes_the_path() {
        assert_eq!(
            run_command(r"C:\Program Files\Borderless\borderless.exe"),
            r#""C:\Program Files\Borderless\borderless.exe" --autostart"#
        );
    }

    #[test]
    fn task_xml_is_escaped_and_elevated() {
        let xml = task_xml(r"C:\Games & Tools\b.exe", r"PC\<me>");
        assert!(xml.contains(r"<Command>C:\Games &amp; Tools\b.exe</Command>"));
        assert!(xml.contains(r"<UserId>PC\&lt;me&gt;</UserId>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<LogonTrigger>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<Arguments>--autostart</Arguments>"));
        assert_eq!(xml_escape(r#"a"b'c"#), "a&quot;b&apos;c");
    }
}
