//! Session snapshot: unsaved work survives closing the app (like Notepads' session backup).

use crate::encoding::TextEncoding;
use crate::line_ending::LineEnding;
use crate::settings::data_dir;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionTab {
    pub path: Option<String>,
    pub title: String,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    /// Present when the tab had unsaved changes (or is an untitled tab with content).
    pub pending_text: Option<String>,
    pub cursor: (usize, usize),
    pub zoom: f32,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Session {
    pub tabs: Vec<SessionTab>,
    pub selected: usize,
}

fn session_path() -> PathBuf {
    data_dir().join("session.json")
}

impl Session {
    pub fn load() -> Option<Session> {
        let s = std::fs::read_to_string(session_path()).ok()?;
        serde_json::from_str(&s).ok()
    }

    pub fn save(&self) {
        let dir = data_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        if let Ok(json) = serde_json::to_vec(self) {
            let _ = crate::util::write_atomic(&session_path(), &json);
        }
    }
}

/// Only one running instance may own the session file. The lock is advisory and is released by
/// the OS when the process exits (even after a crash), so it can never go stale.
pub struct SessionLock {
    _file: File,
}

impl SessionLock {
    pub fn try_acquire() -> Option<SessionLock> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir).ok()?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("session.lock"))
            .ok()?;
        file.try_lock().ok()?;
        Some(SessionLock { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_roundtrip() {
        let s = Session {
            tabs: vec![SessionTab {
                path: Some("C:\\a.txt".into()),
                title: "a.txt".into(),
                encoding: TextEncoding::Utf16LeBom,
                line_ending: LineEnding::Lf,
                pending_text: Some("hi\nthere".into()),
                cursor: (1, 3),
                zoom: 1.2,
            }],
            selected: 0,
        };
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap(), s);
    }
}
