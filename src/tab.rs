//! One open document (a tab) and its file I/O.

use crate::encoding::{self, TextEncoding};
use crate::line_ending::{self, LineEnding};
use crate::util;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Largest file we open. The text widget re-lays out the whole buffer, so very large files
/// would make typing sluggish (the original app limited files to 1 MB).
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

pub struct Tab {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub untitled_name: String,
    /// Text as shown in the editor (always `\n` line endings).
    pub text: String,
    /// Text as last saved / loaded (used for the "Modified" flag and the diff viewer).
    pub original: String,
    pub encoding: TextEncoding,
    pub saved_encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub saved_line_ending: LineEnding,
    pub zoom: f32,
    pub wrap: bool,
    pub show_preview: bool,
    pub show_diff: bool,
    /// Last selection reported by the editor, as (anchor, head) char indices.
    pub selection: (usize, usize),
    /// Selection to apply to the editor on the next frame.
    pub pending_selection: Option<(usize, usize)>,
    pub scroll_to_cursor: bool,
    /// Range painted as "current find match" (kept visible while the find box has focus).
    pub find_highlight: Option<(usize, usize)>,
    /// Bumped on every change to `text`.
    pub edit_gen: u64,
    pub disk_mtime: Option<SystemTime>,
    pub missing_on_disk: bool,
}

pub struct Loaded {
    pub text: String,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub had_errors: bool,
}

/// Decode raw bytes the way opening a file does.
pub fn load_bytes(bytes: &[u8], decoding: Option<TextEncoding>, default_le: LineEnding) -> Loaded {
    let d = match decoding {
        Some(enc) => encoding::decode_with(bytes, enc),
        None => encoding::decode(bytes),
    };
    let le = LineEnding::detect(&d.text, default_le);
    Loaded { text: line_ending::normalize(&d.text), encoding: d.encoding, line_ending: le, had_errors: d.had_errors }
}

impl Tab {
    pub fn new_untitled(id: u64, name: &str, encoding: TextEncoding, line_ending: LineEnding, wrap: bool) -> Tab {
        Tab {
            id,
            path: None,
            untitled_name: name.to_string(),
            text: String::new(),
            original: String::new(),
            encoding,
            saved_encoding: encoding,
            line_ending,
            saved_line_ending: line_ending,
            zoom: 1.0,
            wrap,
            show_preview: false,
            show_diff: false,
            selection: (0, 0),
            pending_selection: None,
            scroll_to_cursor: false,
            find_highlight: None,
            edit_gen: 0,
            disk_mtime: None,
            missing_on_disk: false,
        }
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => util::file_name_of(p),
            None => self.untitled_name.clone(),
        }
    }

    pub fn is_modified(&self) -> bool {
        self.text != self.original
            || self.encoding != self.saved_encoding
            || self.line_ending != self.saved_line_ending
    }

    pub fn is_markdown(&self) -> bool {
        util::is_markdown_name(&self.title())
    }

    /// Replace the whole buffer (e.g. after "reload") and mark it clean.
    pub fn set_clean_text(&mut self, loaded: Loaded) {
        self.text = loaded.text.clone();
        self.original = loaded.text;
        self.encoding = loaded.encoding;
        self.saved_encoding = loaded.encoding;
        self.line_ending = loaded.line_ending;
        self.saved_line_ending = loaded.line_ending;
        self.edit_gen += 1;
        self.selection = (0, 0);
        self.pending_selection = Some((0, 0));
        self.find_highlight = None;
    }

    /// Read `path` into a new tab.
    pub fn open(
        id: u64,
        path: &Path,
        decoding: Option<TextEncoding>,
        default_le: LineEnding,
        wrap: bool,
    ) -> Result<(Tab, bool), String> {
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!(
                "File is too large to open ({:.1} MB, limit {} MB)",
                meta.len() as f64 / 1_048_576.0,
                MAX_FILE_BYTES / 1_048_576
            ));
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let loaded = load_bytes(&bytes, decoding, default_le);
        let had_errors = loaded.had_errors;
        let mut tab = Tab::new_untitled(id, "", loaded.encoding, loaded.line_ending, wrap);
        tab.path = Some(path.to_path_buf());
        tab.text = loaded.text.clone();
        tab.original = loaded.text;
        tab.disk_mtime = meta.modified().ok();
        tab.pending_selection = Some((0, 0)); // caret at the top, not the end
        Ok((tab, had_errors))
    }

    /// Re-read from disk, optionally forcing an encoding.
    pub fn reload(&mut self, decoding: Option<TextEncoding>, default_le: LineEnding) -> Result<bool, String> {
        let path = self.path.clone().ok_or("This tab has no file on disk")?;
        let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if meta.len() > MAX_FILE_BYTES {
            return Err("File is too large to open".into());
        }
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let loaded = load_bytes(&bytes, decoding, default_le);
        let had_errors = loaded.had_errors;
        self.set_clean_text(loaded);
        self.disk_mtime = meta.modified().ok();
        self.missing_on_disk = false;
        Ok(had_errors)
    }

    /// Bytes that would be written to disk for the current state.
    pub fn encode_for_disk(&self) -> (Vec<u8>, bool) {
        let with_endings = line_ending::apply(&self.text, self.line_ending);
        encoding::encode(&with_endings, self.encoding)
    }

    /// Write to `path` (becoming the tab's file). Returns whether some characters were not
    /// representable in the target encoding.
    pub fn save_to(&mut self, path: &Path) -> Result<bool, String> {
        let (bytes, lossy) = self.encode_for_disk();
        std::fs::write(path, &bytes).map_err(|e| e.to_string())?;
        self.path = Some(path.to_path_buf());
        self.original = self.text.clone();
        self.saved_encoding = self.encoding;
        self.saved_line_ending = self.line_ending;
        self.disk_mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        self.missing_on_disk = false;
        Ok(lossy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("np-tab-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    #[test]
    fn crlf_file_roundtrips_byte_for_byte() {
        let p = temp("crlf.txt");
        let raw = "line1\r\nline2\r\n\r\nend";
        std::fs::write(&p, raw).unwrap();
        let (mut tab, _) = Tab::open(1, &p, None, LineEnding::Lf, false).unwrap();
        assert_eq!(tab.line_ending, LineEnding::Crlf);
        assert_eq!(tab.text, "line1\nline2\n\nend");
        assert!(!tab.is_modified());
        tab.save_to(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), raw);
    }

    #[test]
    fn utf16_bom_file_keeps_its_encoding() {
        let p = temp("u16.txt");
        let (bytes, _) = encoding::encode("héllo\r\nwörld", TextEncoding::Utf16LeBom);
        std::fs::write(&p, &bytes).unwrap();
        let (mut tab, _) = Tab::open(1, &p, None, LineEnding::Crlf, false).unwrap();
        assert_eq!(tab.encoding, TextEncoding::Utf16LeBom);
        assert_eq!(tab.text, "héllo\nwörld");
        tab.text.push_str("!");
        assert!(tab.is_modified());
        tab.save_to(&p).unwrap();
        assert_eq!(std::fs::read(&p).unwrap()[..2], [0xFF, 0xFE]);
        assert!(!tab.is_modified());
    }

    #[test]
    fn changing_encoding_or_line_ending_marks_modified() {
        let mut t = Tab::new_untitled(1, "Untitled.txt", TextEncoding::Utf8, LineEnding::Crlf, false);
        assert!(!t.is_modified());
        t.encoding = TextEncoding::Utf8Bom;
        assert!(t.is_modified());
        t.encoding = TextEncoding::Utf8;
        t.line_ending = LineEnding::Lf;
        assert!(t.is_modified());
    }

    #[test]
    fn reload_picks_up_external_changes_and_forced_encoding() {
        let p = temp("reload.txt");
        std::fs::write(&p, b"abc").unwrap();
        let (mut tab, _) = Tab::open(1, &p, None, LineEnding::Crlf, false).unwrap();
        std::fs::write(&p, [b'c', b'a', b'f', 0xE9]).unwrap();
        tab.reload(Some(TextEncoding::ANSI), LineEnding::Crlf).unwrap();
        assert_eq!(tab.text, "café");
        assert_eq!(tab.encoding, TextEncoding::ANSI);
        assert!(!tab.is_modified());
    }

    #[test]
    fn oversized_files_are_refused() {
        let p = temp("big.txt");
        let f = std::fs::File::create(&p).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap();
        assert!(Tab::open(1, &p, None, LineEnding::Crlf, false).is_err());
    }
}
