//! Persistent user settings (JSON next to the user's config, or beside the exe in portable mode).

use crate::encoding::TextEncoding;
use crate::line_ending::LineEnding;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SearchEngine {
    Bing,
    Google,
    DuckDuckGo,
    Custom,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 4] =
        [SearchEngine::Bing, SearchEngine::Google, SearchEngine::DuckDuckGo, SearchEngine::Custom];

    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::Bing => "Bing",
            SearchEngine::Google => "Google",
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Custom => "Custom",
        }
    }

    /// URL template; `{0}` is replaced by the URL-encoded query.
    pub fn url(self, custom: &str) -> String {
        match self {
            SearchEngine::Bing => "https://www.bing.com/search?q={0}&form=NPCTXT".into(),
            SearchEngine::Google => "https://www.google.com/search?q={0}&oq={0}".into(),
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q={0}&ia=web".into(),
            SearchEngine::Custom => custom.to_string(),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // Personalisation
    pub theme: ThemeMode,
    /// Accent colour (RGB).
    pub accent: [u8; 3],

    // Text & editor
    pub font_family: String,
    pub font_size: f32,
    pub word_wrap: bool,
    pub line_highlighter: bool,
    pub line_numbers: bool,
    pub default_line_ending: LineEnding,
    pub default_encoding: TextEncoding,
    /// `None` = detect automatically when opening files.
    pub default_decoding: Option<TextEncoding>,
    /// -1 = insert a tab character, otherwise that many spaces.
    pub tab_indents: i32,
    pub smart_copy: bool,
    pub search_engine: SearchEngine,
    pub custom_search_url: String,
    pub show_status_bar: bool,

    // Advanced
    pub session_backup: bool,
    pub exit_when_last_tab_closed: bool,

    pub recent_files: Vec<String>,
    pub window_size: Option<[f32; 2]>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeMode::System,
            accent: [0, 120, 215],
            font_family: "Consolas".into(),
            font_size: 14.0,
            word_wrap: false,
            line_highlighter: true,
            line_numbers: true,
            default_line_ending: LineEnding::Crlf,
            default_encoding: TextEncoding::Utf8,
            default_decoding: None,
            tab_indents: -1,
            smart_copy: true,
            search_engine: SearchEngine::Bing,
            custom_search_url: "https://example.com/search?q={0}".into(),
            show_status_bar: true,
            session_backup: true,
            exit_when_last_tab_closed: false,
            recent_files: Vec::new(),
            window_size: None,
        }
    }
}

/// Where settings and the session snapshot live.
///
/// *Portable mode*: if a folder named `Notepads-data` exists next to the executable it is used,
/// so the app can be carried around on a USB stick together with its settings.
pub fn data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let portable = dir.join("Notepads-data");
            if portable.is_dir() {
                return portable;
            }
        }
    }
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Notepads")
}

fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read_to_string(settings_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = data_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = crate::util::write_atomic(&settings_path(), json.as_bytes());
        }
    }

    pub fn push_recent(&mut self, path: &str) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_string());
        self.recent_files.truncate(10);
    }

    /// The string inserted by the Tab key.
    pub fn indent_unit(&self) -> String {
        if self.tab_indents <= 0 { "\t".into() } else { " ".repeat(self.tab_indents as usize) }
    }

    /// Width used for the Shift+Tab space grid.
    pub fn tab_size(&self) -> usize {
        if self.tab_indents <= 0 { 4 } else { self.tab_indents as usize }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_forward_compat() {
        let s = Settings::default();
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
        // Missing/unknown fields fall back to defaults instead of failing.
        let partial: Settings = serde_json::from_str(r#"{"font_size": 20.0, "future_field": 1}"#).unwrap();
        assert_eq!(partial.font_size, 20.0);
        assert!(partial.line_numbers);
    }

    #[test]
    fn indent_units() {
        let mut s = Settings::default();
        assert_eq!(s.indent_unit(), "\t");
        s.tab_indents = 2;
        assert_eq!(s.indent_unit(), "  ");
        assert_eq!(s.tab_size(), 2);
    }

    #[test]
    fn recent_list_is_deduped_and_capped() {
        let mut s = Settings::default();
        for i in 0..15 {
            s.push_recent(&format!("f{i}"));
        }
        s.push_recent("f10");
        assert_eq!(s.recent_files.len(), 10);
        assert_eq!(s.recent_files[0], "f10");
        assert_eq!(s.recent_files.iter().filter(|p| *p == "f10").count(), 1);
    }
}
