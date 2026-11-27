//! Wording for notifications (title, body). Only things the user can act on.

use borderless_core::engine::Notice;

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

pub fn profile_saved(name: &str) -> (String, String) {
    (
        format!("Saved {name} as an app profile"),
        "It'll be made borderless automatically. Change this on the Apps page.".into(),
    )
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

        assert_eq!(profile_saved("Hades II").0, "Saved Hades II as an app profile");
    }
}
