//! Small helpers: atomic writes, URL encoding, timestamps, Windows shell integration.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Write `bytes` to `path` without ever leaving a half-written file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Percent-encode a string for use inside a URL query.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Build a web-search URL from an engine template (`{0}` is the query placeholder).
pub fn search_url(template: &str, query: &str) -> Option<String> {
    let q = url_encode(query.trim());
    let url = template.replace("{0}", &q);
    if url.starts_with("http://") || url.starts_with("https://") { Some(url) } else { None }
}

/// "12/30/2026 8:31:45 AM" - what F5 inserts (like `DateTime.Now.ToString()` in en-US).
pub fn date_time_string() -> String {
    chrono::Local::now().format("%-m/%-d/%Y %-I:%M:%S %p").to_string()
}

/// Entry appended to files starting with `.LOG`, like classic Notepad.
pub fn log_entry_string() -> String {
    chrono::Local::now().format("%-I:%M %p %-m/%d/%Y").to_string()
}

pub fn file_name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

pub fn is_markdown_name(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((_, ext)) => matches!(
            ext.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "mkd" | "mdwn" | "mdown" | "markdn" | "mdtxt"
        ),
        None => false,
    }
}

/// Reveal a file in Explorer (no-op elsewhere).
pub fn reveal_in_file_manager(path: &Path) {
    #[cfg(windows)]
    {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(path.as_os_str());
        let _ = std::process::Command::new("explorer").arg(arg).spawn();
    }
    #[cfg(not(windows))]
    {
        if let Some(dir) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

/// Directory holding Windows system fonts (empty path elsewhere).
pub fn system_fonts_dir() -> Option<PathBuf> {
    let windir = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot"))?;
    let dir = PathBuf::from(windir).join("Fonts");
    dir.is_dir().then_some(dir)
}

/// Find an installed font file by file name (machine-wide fonts first, then per-user fonts).
pub fn find_font_file(file_name: &str) -> Option<PathBuf> {
    if let Some(dir) = system_fonts_dir() {
        let p = dir.join(file_name);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts").join(file_name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encoding() {
        assert_eq!(url_encode("a b&c=d"), "a+b%26c%3Dd");
        assert_eq!(url_encode("日本"), "%E6%97%A5%E6%9C%AC");
        assert_eq!(
            search_url("https://duckduckgo.com/?q={0}&ia=web", "rust lang").as_deref(),
            Some("https://duckduckgo.com/?q=rust+lang&ia=web")
        );
        // Refuse anything that isn't an http(s) URL (e.g. a misconfigured custom engine).
        assert!(search_url("file:///etc/passwd?{0}", "x").is_none());
        assert!(search_url("javascript:alert({0})", "x").is_none());
    }

    #[test]
    fn markdown_detection() {
        assert!(is_markdown_name("README.md"));
        assert!(is_markdown_name("x.MARKDOWN"));
        assert!(!is_markdown_name("notes.txt"));
        assert!(!is_markdown_name("md"));
    }

    #[test]
    fn atomic_write() {
        let dir = std::env::temp_dir().join(format!("np-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.txt");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert!(!dir.join("a.txt.tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
