//! Saving live sessions to disk so a restart or crash doesn't strand windows.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::session::Session;

const VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct StateFile {
    version: u32,
    sessions: Vec<Session>,
}

/// Load saved sessions. A missing, unreadable or incompatible file yields none.
pub fn load(path: &Path) -> Vec<Session> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    match serde_json::from_str::<StateFile>(&text) {
        Ok(f) if f.version == VERSION => f.sessions,
        Ok(f) => {
            tracing::warn!(version = f.version, "ignoring state file with unknown version");
            Vec::new()
        }
        Err(e) => {
            tracing::warn!(error = %e, "ignoring unreadable state file");
            Vec::new()
        }
    }
}

/// Save sessions atomically: write a temp file, then rename over the old one.
pub fn save<'a>(path: &Path, sessions: impl IntoIterator<Item = &'a Session>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let file = StateFile { version: VERSION, sessions: sessions.into_iter().cloned().collect() };
    let json = serde_json::to_string_pretty(&file).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_versions_and_bad_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        assert!(load(&path).is_empty(), "missing");
        // A real session saved by this version loads; the same data under an
        // unknown version doesn't.
        let api = crate::platform::fake::FakeApi::new();
        let w = api.add(crate::platform::fake::FakeWindow::captioned(
            "g.exe",
            crate::geom::Rect::new(0, 0, 640, 480),
        ));
        let mut e = crate::Engine::new(api, crate::Settings::default(), Some(path.clone()));
        e.run(crate::Action::TogglePreset { preset: crate::settings::PresetId(1) }, Some(w));
        assert_eq!(load(&path).len(), 1);
        let text = fs::read_to_string(&path).unwrap().replace("\"version\": 2", "\"version\": 99");
        fs::write(&path, text).unwrap();
        assert!(load(&path).is_empty());
        fs::write(&path, "nonsense").unwrap();
        assert!(load(&path).is_empty());
        save(&path, []).unwrap();
        assert!(load(&path).is_empty());
        assert!(fs::read_to_string(&path).unwrap().contains("\"version\": 2"));
    }
}
