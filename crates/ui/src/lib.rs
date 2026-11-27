//! Borderless's user interface: the settings window and the tray menu.

#[allow(clippy::all)]
mod generated {
    slint::include_modules!();
}

pub use generated::*;

pub mod controller;
pub mod keys;
pub mod messages;
pub mod rows;

pub use controller::{Host, Page, Request, RunningWindow, SettingsUi, UiInfo};

/// Tray menu entries for the borderless windows.
pub fn tray_windows(summaries: &[borderless_core::SessionSummary]) -> Vec<TrayWindow> {
    summaries.iter().map(|s| TrayWindow { title: format!("{} — {}", s.title, s.preset).into() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use borderless_core::{SessionSummary, WindowId};

    #[test]
    fn tray_entries() {
        let s = [SessionSummary {
            window: WindowId(1),
            title: "Hades II".into(),
            preset: "Centered 16:9".into(),
        }];
        let rows = tray_windows(&s);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Hades II — Centered 16:9");
    }
}
