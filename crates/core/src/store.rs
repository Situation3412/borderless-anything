//! Saving live sessions to disk so a restart or crash doesn't strand windows.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::session::Session;

const VERSION: u32 = 1;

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
            tracing::warn!(
                version = f.version,
                "ignoring state file with unknown version"
            );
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
    let file = StateFile {
        version: VERSION,
        sessions: sessions.into_iter().cloned().collect(),
    };
    let json = serde_json::to_string_pretty(&file).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}
