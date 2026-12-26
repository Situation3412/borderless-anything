//! Where things live. `BORDERLESS_DATA_DIR` moves everything under one folder
//! and `BORDERLESS_INSTANCE` names a separate instance (both used by the
//! end-to-end tests so they never touch the real installation).

use std::path::PathBuf;

pub struct Paths {
    /// %APPDATA%\Borderless: settings.json
    pub settings_dir: PathBuf,
    /// %LOCALAPPDATA%\Borderless: state.json, logs\
    pub data_dir: PathBuf,
}

impl Paths {
    pub fn detect() -> Self {
        if let Some(root) = std::env::var_os("BORDERLESS_DATA_DIR") {
            let root = PathBuf::from(root);
            return Self { settings_dir: root.join("settings"), data_dir: root.join("data") };
        }
        let dir = |var: &str| std::env::var_os(var).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Self {
            settings_dir: dir("APPDATA").join("Borderless"),
            data_dir: dir("LOCALAPPDATA").join("Borderless"),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.settings_dir.join("settings.json")
    }

    pub fn state_file(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
}

/// "default", or a sanitized `BORDERLESS_INSTANCE`.
pub fn instance_name() -> String {
    let raw = std::env::var("BORDERLESS_INSTANCE").unwrap_or_default();
    let clean: String = raw.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    if clean.is_empty() { "default".into() } else { clean }
}

/// Startup entries for a non-default instance get their own names.
pub fn startup_name(instance: &str) -> String {
    if instance == "default" { "Borderless".into() } else { format!("Borderless-{instance}") }
}

#[cfg(test)]
mod tests {
    /// The exe's version info is a separate file that's easy to forget.
    #[test]
    fn resource_file_has_the_current_version() {
        let rc = include_str!("../res/borderless.rc");
        let v = env!("CARGO_PKG_VERSION");
        assert_eq!(rc.matches(&format!("\"{v}\"")).count(), 2);
        assert_eq!(rc.matches(&format!("{},0", v.replace('.', ","))).count(), 2);
    }
}
