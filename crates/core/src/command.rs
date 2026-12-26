//! Command-line arguments, and the commands one Borderless process sends to
//! the already-running one (so `borderless.exe --action restore-all` works
//! from a shortcut, a Stream Deck button or a script).

use crate::platform::WindowId;
use crate::settings::{Action, PresetId, Settings};

/// An action named on the command line: a preset (by name or id) or a built-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionSpec {
    Preset(String),
    Builtin(Action),
}

const BUILTINS: &[(&str, Action)] = &[
    ("restore-all", Action::RestoreAll),
    ("topmost", Action::ToggleAlwaysOnTop),
    ("next-monitor", Action::NextMonitor),
    ("cursor-lock", Action::ToggleCursorLock),
    ("save-profile", Action::SaveActiveAsProfile),
    ("pause", Action::Pause),
];

impl ActionSpec {
    /// `preset:<name or id>` or one of the built-in names.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        if let Some(name) = s.strip_prefix("preset:") {
            let name = name.trim();
            return (!name.is_empty()).then(|| ActionSpec::Preset(name.to_owned()));
        }
        BUILTINS.iter().find(|(n, _)| n.eq_ignore_ascii_case(s)).map(|(_, a)| ActionSpec::Builtin(*a))
    }

    pub fn resolve(&self, settings: &Settings) -> Option<Action> {
        match self {
            ActionSpec::Builtin(a) => Some(*a),
            ActionSpec::Preset(name) => {
                let by_name = settings.presets.iter().find(|p| p.name.eq_ignore_ascii_case(name));
                let by_id = || name.parse::<u32>().ok().and_then(|id| settings.preset(PresetId(id)));
                by_name.or_else(by_id).map(|p| Action::TogglePreset { preset: p.id })
            }
        }
    }

    fn encode(&self) -> String {
        match self {
            ActionSpec::Preset(name) => format!("preset:{name}"),
            ActionSpec::Builtin(a) => {
                BUILTINS.iter().find(|(_, x)| x == a).map(|(n, _)| (*n).to_owned()).unwrap_or_default()
            }
        }
    }
}

/// What a second instance asks the running one to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    ShowSettings,
    Quit,
    /// Run an action on `window`, or the foreground window if none.
    Run {
        action: ActionSpec,
        window: Option<WindowId>,
    },
}

impl Command {
    /// Wire format: one line, tab-separated.
    pub fn encode(&self) -> String {
        match self {
            Command::ShowSettings => "show-settings".into(),
            Command::Quit => "quit".into(),
            Command::Run { action, window } => match window {
                Some(w) => format!("run\t{}\t{}", action.encode(), w.0),
                None => format!("run\t{}", action.encode()),
            },
        }
    }

    pub fn decode(s: &str) -> Option<Self> {
        let mut parts = s.split('\t');
        match parts.next()? {
            "show-settings" => Some(Command::ShowSettings),
            "quit" => Some(Command::Quit),
            "run" => {
                let action = ActionSpec::parse(parts.next()?)?;
                let window = match parts.next() {
                    Some(w) => Some(WindowId(w.parse().ok()?)),
                    None => None,
                };
                Some(Command::Run { action, window })
            }
            _ => None,
        }
    }
}

/// Parsed command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cli {
    /// Started by Windows at sign-in (don't open Settings on a second launch).
    pub autostart: bool,
    /// Elevated helper: create / delete the "run as administrator" logon task.
    pub install_task: bool,
    pub remove_task: bool,
    /// Whose sign-in the task is for. The helper may run as someone else, when
    /// a standard user types an administrator's password.
    pub task_user: Option<String>,
    /// Wait for this process to exit first (restarting as administrator).
    pub after_pid: Option<u32>,
    pub command: Option<Command>,
}

pub const USAGE: &str = "Usage: borderless.exe [--settings | --quit | --action <action> [--window <handle>]]
Actions: preset:<name or id>, restore-all, topmost, next-monitor, cursor-lock, save-profile, pause";

fn parse_handle(s: &str) -> Option<WindowId> {
    let s = s.trim();
    let v = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(hex) => isize::from_str_radix(hex, 16).ok()?,
        None => s.parse().ok()?,
    };
    Some(WindowId(v))
}

/// Parse arguments (without the program name).
pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut action = None;
    let mut window = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--autostart" => cli.autostart = true,
            "--install-task" => cli.install_task = true,
            "--remove-task" => cli.remove_task = true,
            "--task-user" => cli.task_user = Some(value("--task-user")?),
            "--settings" => cli.command = Some(Command::ShowSettings),
            "--quit" => cli.command = Some(Command::Quit),
            "--after-pid" => {
                let v = value("--after-pid")?;
                cli.after_pid = Some(v.parse().map_err(|_| format!("bad process id: {v}"))?);
            }
            "--action" => {
                let v = value("--action")?;
                action = Some(ActionSpec::parse(&v).ok_or_else(|| format!("unknown action: {v}\n{USAGE}"))?);
            }
            "--window" => {
                let v = value("--window")?;
                window = Some(parse_handle(&v).ok_or_else(|| format!("bad window handle: {v}"))?);
            }
            other => return Err(format!("unknown argument: {other}\n{USAGE}")),
        }
    }
    match (action, window) {
        (Some(action), window) => cli.command = Some(Command::Run { action, window }),
        (None, Some(_)) => return Err(format!("--window needs --action\n{USAGE}")),
        (None, None) => {}
    }
    Ok(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Result<Cli, String> {
        parse_args(s.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn task_helper_arguments() {
        let cli = args(r"--install-task --task-user PC\me").unwrap();
        assert!(cli.install_task && !cli.remove_task);
        assert_eq!(cli.task_user.as_deref(), Some(r"PC\me"));
        assert!(args("--task-user").is_err());
    }

    #[test]
    fn action_specs() {
        assert_eq!(ActionSpec::parse("restore-all"), Some(ActionSpec::Builtin(Action::RestoreAll)));
        assert_eq!(ActionSpec::parse(" PAUSE "), Some(ActionSpec::Builtin(Action::Pause)));
        assert_eq!(ActionSpec::parse("topmost"), Some(ActionSpec::Builtin(Action::ToggleAlwaysOnTop)));
        assert_eq!(ActionSpec::parse("next-monitor"), Some(ActionSpec::Builtin(Action::NextMonitor)));
        assert_eq!(ActionSpec::parse("cursor-lock"), Some(ActionSpec::Builtin(Action::ToggleCursorLock)));
        assert_eq!(ActionSpec::parse("save-profile"), Some(ActionSpec::Builtin(Action::SaveActiveAsProfile)));
        assert_eq!(
            ActionSpec::parse("preset: Centered 16:9"),
            Some(ActionSpec::Preset("Centered 16:9".into()))
        );
        assert_eq!(ActionSpec::parse("preset:"), None);
        assert_eq!(ActionSpec::parse("explode"), None);
    }

    #[test]
    fn resolving_presets() {
        let s = Settings::default();
        let fs = Action::TogglePreset { preset: PresetId(2) };
        assert_eq!(ActionSpec::Preset("borderless FULLSCREEN".into()).resolve(&s), Some(fs));
        assert_eq!(ActionSpec::Preset("2".into()).resolve(&s), Some(fs));
        assert_eq!(ActionSpec::Preset("9".into()).resolve(&s), None);
        assert_eq!(ActionSpec::Preset("nope".into()).resolve(&s), None);
        assert_eq!(ActionSpec::Builtin(Action::Pause).resolve(&s), Some(Action::Pause));
    }

    #[test]
    fn wire_format_round_trips() {
        for cmd in [
            Command::ShowSettings,
            Command::Quit,
            Command::Run { action: ActionSpec::Builtin(Action::RestoreAll), window: None },
            Command::Run { action: ActionSpec::Builtin(Action::NextMonitor), window: Some(WindowId(0x1234)) },
            Command::Run { action: ActionSpec::Preset("Borderless".into()), window: Some(WindowId(-5)) },
        ] {
            assert_eq!(Command::decode(&cmd.encode()), Some(cmd.clone()), "{}", cmd.encode());
        }
        assert_eq!(Command::decode("run\tpause\tnot-a-number"), None);
        assert_eq!(Command::decode("run\twhat"), None);
        assert_eq!(Command::decode("run"), None);
        assert_eq!(Command::decode("dance"), None);
        assert_eq!(Command::decode(""), None);
        assert_eq!(
            Command::Run { action: ActionSpec::Builtin(Action::Pause), window: Some(WindowId(16)) }.encode(),
            "run\tpause\t16"
        );
    }

    #[test]
    fn command_line() {
        assert_eq!(args("").unwrap(), Cli::default());
        let c = args("--autostart").unwrap();
        assert!(c.autostart && c.command.is_none());
        assert_eq!(args("--settings").unwrap().command, Some(Command::ShowSettings));
        assert_eq!(args("--quit").unwrap().command, Some(Command::Quit));
        assert!(args("--install-task").unwrap().install_task);
        assert!(args("--remove-task").unwrap().remove_task);
        assert_eq!(args("--after-pid 4242").unwrap().after_pid, Some(4242));
        assert_eq!(
            args("--action restore-all").unwrap().command,
            Some(Command::Run { action: ActionSpec::Builtin(Action::RestoreAll), window: None })
        );
        assert_eq!(
            args("--window 0x1A2b --action preset:1").unwrap().command,
            Some(Command::Run { action: ActionSpec::Preset("1".into()), window: Some(WindowId(0x1a2b)) })
        );
        assert_eq!(
            args("--action pause --window 99").unwrap().command,
            Some(Command::Run { action: ActionSpec::Builtin(Action::Pause), window: Some(WindowId(99)) })
        );
        assert_eq!(parse_handle("0XfF"), Some(WindowId(255)));
        for bad in [
            "--bogus",
            "--action",
            "--action fly",
            "--window 12",
            "--window zz --action pause",
            "--after-pid",
            "--after-pid x",
        ] {
            assert!(args(bad).is_err(), "{bad} should fail");
        }
        assert!(args("--action fly").unwrap_err().contains("Usage"));
    }
}
