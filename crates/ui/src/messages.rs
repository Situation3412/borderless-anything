//! Wording for notifications (title, body). Only things the user can act on.

use borderless_core::engine::{Notice, Skip};
use borderless_core::startup::Problem;

fn app_name(exe: &Option<String>) -> String {
    exe.as_deref()
        .map(|e| e.trim_end_matches(".exe").trim_end_matches(".EXE"))
        .unwrap_or("This window")
        .to_owned()
}

pub fn notice(n: &Notice, running_elevated: bool) -> (String, String) {
    match n {
        Notice::AccessDenied { exe } => {
            let name = app_name(exe);
            if running_elevated {
                (format!("Couldn't change {name}"), "Windows didn't allow changes to this window.".into())
            } else {
                (
                    format!("Couldn't change {name}"),
                    "It probably runs as administrator. Turn on “Run as administrator” in Borderless settings."
                        .into(),
                )
            }
        }
        Notice::WontStayBorderless { exe, profile } => {
            let name = app_name(exe);
            let body = if profile.is_some() {
                "It puts its title bar back every time, so it was restored. Borderless won't apply it automatically any more."
            } else {
                "It puts its title bar back every time, so it was restored."
            };
            (format!("{name} won't stay borderless"), body.into())
        }
    }
}

/// Why pressing a hotkey did nothing.
pub fn skipped(exe: &Option<String>, reason: Skip) -> (String, String) {
    let name = app_name(exe);
    let body = match reason {
        Skip::Excluded => "It's on your excluded apps list. Change that on the Behavior page.",
        Skip::NoTitleBar => {
            "It has no title bar to remove. If the game is in exclusive fullscreen, switch it to windowed mode first."
        }
        Skip::Maximized => {
            "It's maximized. Un-maximize it first, or turn off “Ignore maximized windows” on the Behavior page."
        }
        Skip::Minimized => "It's minimized.",
        Skip::NotBorderless => "Cursor lock only works on windows Borderless has made borderless.",
        Skip::OneMonitor => "There's no other monitor to move it to.",
    };
    (format!("{name} wasn't changed"), body.into())
}

pub fn hotkeys_taken(keys: &[String]) -> (String, String) {
    let (what, them) = if keys.len() == 1 { ("a hotkey", "it") } else { ("some hotkeys", "them") };
    (
        format!("Another app is using {what}"),
        format!("{} won't work. Close the other app or change {them} on the Hotkeys page.", keys.join(", ")),
    )
}

pub fn suggest_profile(exe: &str) -> (String, String) {
    (
        format!("Always make {} borderless?", app_name(&Some(exe.to_owned()))),
        "You keep doing it by hand. Borderless can do it whenever the game opens.".into(),
    )
}

pub fn profile_saved(name: &str) -> (String, String) {
    (
        format!("Saved {name} as an app profile"),
        "It'll be made borderless automatically. Change this on the Apps page.".into(),
    )
}

/// Why administrator startup was refused (fits after "Couldn't …: ").
pub const NEEDS_INSTALL: &str =
    "starting as administrator at every sign-in needs the installer's \"Install for all users\" option";

/// Title and explanation for the row on the General page.
pub fn startup_problem(p: Problem) -> (&'static str, &'static str) {
    match p {
        Problem::Missing => (
            "Borderless won't start with Windows",
            "Its startup entry is gone. You or another program, such as an antivirus, may have removed it.",
        ),
        Problem::WrongExe => (
            "Administrator startup needs attention",
            "Its startup entry points to a program that's missing or not protected from changes.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use borderless_core::settings::ProfileId;

    #[test]
    fn wording() {
        let denied = Notice::AccessDenied { exe: Some("EldenRing.exe".into()) };
        let (t, b) = notice(&denied, false);
        assert_eq!(t, "Couldn't change EldenRing");
        assert!(b.contains("Run as administrator"));
        let (_, b) = notice(&denied, true);
        assert!(!b.contains("Run as administrator"));
        assert_eq!(notice(&Notice::AccessDenied { exe: None }, false).0, "Couldn't change This window");

        let fights = Notice::WontStayBorderless { exe: Some("Gw2-64.EXE".into()), profile: None };
        let (t, b) = notice(&fights, false);
        assert_eq!(t, "Gw2-64 won't stay borderless");
        assert!(!b.contains("automatically"));
        let with_profile =
            Notice::WontStayBorderless { exe: Some("Gw2-64.exe".into()), profile: Some(ProfileId(1)) };
        assert!(notice(&with_profile, false).1.contains("automatically"));

        let (t, b) = skipped(&Some("Wow.exe".into()), Skip::Maximized);
        assert_eq!(t, "Wow wasn't changed");
        assert!(b.contains("maximized"));
        assert!(skipped(&None, Skip::Excluded).1.contains("excluded"));
        assert!(skipped(&None, Skip::NoTitleBar).1.contains("windowed"));
        assert!(skipped(&None, Skip::Minimized).1.contains("minimized"));
        assert!(skipped(&None, Skip::NotBorderless).1.contains("Cursor lock"));
        assert!(skipped(&None, Skip::OneMonitor).1.contains("monitor"));
        let (t, b) = hotkeys_taken(&["Ctrl+Alt+F".into()]);
        assert_eq!(t, "Another app is using a hotkey");
        assert!(b.starts_with("Ctrl+Alt+F won't work") && b.contains("change it "));
        let (t, b) = hotkeys_taken(&["A".into(), "B".into()]);
        assert_eq!(t, "Another app is using some hotkeys");
        assert!(b.starts_with("A, B won't work") && b.contains("change them "));
        assert_eq!(suggest_profile("Wow.exe").0, "Always make Wow borderless?");

        assert!(startup_problem(Problem::Missing).1.contains("antivirus"));
        assert!(startup_problem(Problem::WrongExe).0.contains("Administrator"));
        assert!(NEEDS_INSTALL.contains("Install for all users"));

        assert_eq!(profile_saved("Hades II").0, "Saved Hades II as an app profile");
    }
}
