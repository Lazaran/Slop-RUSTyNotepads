//! Line-ending detection and conversion.
//!
//! Inside the editor all text uses `\n`. The tab's [`LineEnding`] is applied when saving.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum LineEnding {
    Crlf,
    Lf,
    Cr,
}

impl Default for LineEnding {
    fn default() -> Self {
        LineEnding::Crlf
    }
}

impl LineEnding {
    pub const ALL: [LineEnding; 3] = [LineEnding::Crlf, LineEnding::Lf, LineEnding::Cr];

    pub fn display(self) -> &'static str {
        match self {
            LineEnding::Crlf => "Windows (CRLF)",
            LineEnding::Cr => "Macintosh (CR)",
            LineEnding::Lf => "Unix (LF)",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Crlf => "\r\n",
            LineEnding::Cr => "\r",
            LineEnding::Lf => "\n",
        }
    }

    /// Detect the line ending used by `text`; `default` is returned when there are no newlines.
    pub fn detect(text: &str, default: LineEnding) -> LineEnding {
        if text.contains("\r\n") {
            LineEnding::Crlf
        } else if text.contains('\r') {
            LineEnding::Cr
        } else if text.contains('\n') {
            LineEnding::Lf
        } else {
            default
        }
    }
}

/// Convert any mix of CRLF / CR / LF to plain `\n`.
pub fn normalize(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// Convert `\n`-only text to the requested line ending.
pub fn apply(text: &str, ending: LineEnding) -> String {
    match ending {
        LineEnding::Lf => text.to_string(),
        other => text.replace('\n', other.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_and_normalize() {
        assert_eq!(LineEnding::detect("a\r\nb", LineEnding::Lf), LineEnding::Crlf);
        assert_eq!(LineEnding::detect("a\rb", LineEnding::Lf), LineEnding::Cr);
        assert_eq!(LineEnding::detect("a\nb", LineEnding::Crlf), LineEnding::Lf);
        assert_eq!(LineEnding::detect("ab", LineEnding::Cr), LineEnding::Cr);
        assert_eq!(normalize("a\r\nb\rc\nd"), "a\nb\nc\nd");
    }

    #[test]
    fn apply_roundtrip() {
        let t = "a\nb\n\nc";
        for e in LineEnding::ALL {
            assert_eq!(normalize(&apply(t, e)), t);
        }
    }
}
