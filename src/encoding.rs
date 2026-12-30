//! Text encoding detection, decoding and encoding.
//!
//! Mirrors the encodings offered by Notepads (UTF-8 with/without BOM, UTF-16/32 in both
//! byte orders with/without BOM, "ANSI" and a handful of legacy code pages).

use encoding_rs::Encoding;
use serde::{Deserialize, Serialize};

/// Legacy (single/multi-byte, non-Unicode) code pages offered in the encoding menu.
/// The first entry is what Notepads calls "ANSI".
pub const LEGACY: &[(&str, &str)] = &[
    ("ANSI", "windows-1252"),
    ("Windows-1250 (Central European)", "windows-1250"),
    ("Windows-1251 (Cyrillic)", "windows-1251"),
    ("Windows-1253 (Greek)", "windows-1253"),
    ("Windows-1254 (Turkish)", "windows-1254"),
    ("Windows-1255 (Hebrew)", "windows-1255"),
    ("Windows-1256 (Arabic)", "windows-1256"),
    ("Windows-1257 (Baltic)", "windows-1257"),
    ("Windows-1258 (Vietnamese)", "windows-1258"),
    ("ISO-8859-2", "iso-8859-2"),
    ("ISO-8859-15", "iso-8859-15"),
    ("KOI8-R", "koi8-r"),
    ("KOI8-U", "koi8-u"),
    ("Shift_JIS", "shift_jis"),
    ("EUC-JP", "euc-jp"),
    ("GBK", "gbk"),
    ("GB18030", "gb18030"),
    ("Big5", "big5"),
    ("EUC-KR", "euc-kr"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TextEncoding {
    Utf8,
    Utf8Bom,
    Utf16LeBom,
    Utf16BeBom,
    Utf16Le,
    Utf16Be,
    Utf32LeBom,
    Utf32BeBom,
    Utf32Le,
    Utf32Be,
    /// Index into [`LEGACY`].
    Legacy(usize),
}

impl Default for TextEncoding {
    fn default() -> Self {
        TextEncoding::Utf8
    }
}

impl TextEncoding {
    pub const ANSI: TextEncoding = TextEncoding::Legacy(0);

    /// Encodings shown in the encoding picker, in display order.
    pub fn all() -> Vec<TextEncoding> {
        let mut v = vec![
            TextEncoding::Utf8,
            TextEncoding::Utf8Bom,
            TextEncoding::Utf16LeBom,
            TextEncoding::Utf16BeBom,
            TextEncoding::Utf16Le,
            TextEncoding::Utf16Be,
            TextEncoding::Utf32LeBom,
            TextEncoding::Utf32BeBom,
            TextEncoding::Utf32Le,
            TextEncoding::Utf32Be,
        ];
        v.extend((0..LEGACY.len()).map(TextEncoding::Legacy));
        v
    }

    pub fn name(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "UTF-8",
            TextEncoding::Utf8Bom => "UTF-8-BOM",
            TextEncoding::Utf16LeBom => "UTF-16 LE BOM",
            TextEncoding::Utf16BeBom => "UTF-16 BE BOM",
            TextEncoding::Utf16Le => "UTF-16 LE",
            TextEncoding::Utf16Be => "UTF-16 BE",
            TextEncoding::Utf32LeBom => "UTF-32 LE BOM",
            TextEncoding::Utf32BeBom => "UTF-32 BE BOM",
            TextEncoding::Utf32Le => "UTF-32 LE",
            TextEncoding::Utf32Be => "UTF-32 BE",
            TextEncoding::Legacy(i) => LEGACY.get(i).map(|l| l.0).unwrap_or("ANSI"),
        }
    }

    fn legacy_encoding(i: usize) -> &'static Encoding {
        LEGACY
            .get(i)
            .and_then(|l| Encoding::for_label(l.1.as_bytes()))
            .unwrap_or(encoding_rs::WINDOWS_1252)
    }
}

/// Result of decoding a file.
pub struct Decoded {
    pub text: String,
    pub encoding: TextEncoding,
    /// True if the bytes contained sequences that are invalid in the chosen encoding.
    pub had_errors: bool,
}

/// Detect the encoding of raw file contents (BOM first, then heuristics).
pub fn detect(bytes: &[u8]) -> TextEncoding {
    // BOMs. UTF-32 LE must be tested before UTF-16 LE (FF FE 00 00 vs FF FE).
    if bytes.starts_with(&[0xFF, 0xFE, 0x00, 0x00]) {
        return TextEncoding::Utf32LeBom;
    }
    if bytes.starts_with(&[0x00, 0x00, 0xFE, 0xFF]) {
        return TextEncoding::Utf32BeBom;
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return TextEncoding::Utf8Bom;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return TextEncoding::Utf16LeBom;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return TextEncoding::Utf16BeBom;
    }
    if bytes.is_empty() {
        return TextEncoding::Utf8;
    }
    // BOM-less UTF-16: lots of NUL bytes in one parity.
    if let Some(enc) = sniff_utf16_without_bom(bytes) {
        return enc;
    }
    if std::str::from_utf8(bytes).is_ok() {
        return TextEncoding::Utf8;
    }
    // Not valid UTF-8: ask chardetng for the likeliest legacy encoding.
    let mut det = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    det.feed(bytes, true);
    let guess = det.guess(None, chardetng::Utf8Detection::Deny);
    if guess == encoding_rs::WINDOWS_1252 {
        return TextEncoding::ANSI;
    }
    for (i, (_, label)) in LEGACY.iter().enumerate() {
        if Encoding::for_label(label.as_bytes()) == Some(guess) {
            return TextEncoding::Legacy(i);
        }
    }
    TextEncoding::ANSI
}

fn sniff_utf16_without_bom(bytes: &[u8]) -> Option<TextEncoding> {
    if bytes.len() < 4 || bytes.len() % 2 != 0 {
        return None;
    }
    let sample = &bytes[..bytes.len().min(4096)];
    let (mut even_nul, mut odd_nul) = (0usize, 0usize);
    for (i, b) in sample.iter().enumerate() {
        if *b == 0 {
            if i % 2 == 0 {
                even_nul += 1;
            } else {
                odd_nul += 1;
            }
        }
    }
    let pairs = sample.len() / 2;
    // Mostly-ASCII UTF-16 has a NUL in every high byte.
    if odd_nul * 10 >= pairs * 7 && even_nul == 0 {
        return Some(TextEncoding::Utf16Le);
    }
    if even_nul * 10 >= pairs * 7 && odd_nul == 0 {
        return Some(TextEncoding::Utf16Be);
    }
    None
}

/// Decode `bytes` using `encoding`, stripping a matching BOM.
pub fn decode_with(bytes: &[u8], encoding: TextEncoding) -> Decoded {
    let (text, had_errors) = match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => {
            let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes);
            let (cow, err) = encoding_rs::UTF_8.decode_without_bom_handling(b);
            (cow.into_owned(), err)
        }
        TextEncoding::Utf16LeBom | TextEncoding::Utf16Le => {
            let b = if encoding == TextEncoding::Utf16LeBom {
                bytes.strip_prefix(&[0xFF, 0xFE][..]).unwrap_or(bytes)
            } else {
                bytes
            };
            let (cow, err) = encoding_rs::UTF_16LE.decode_without_bom_handling(b);
            (cow.into_owned(), err)
        }
        TextEncoding::Utf16BeBom | TextEncoding::Utf16Be => {
            let b = if encoding == TextEncoding::Utf16BeBom {
                bytes.strip_prefix(&[0xFE, 0xFF][..]).unwrap_or(bytes)
            } else {
                bytes
            };
            let (cow, err) = encoding_rs::UTF_16BE.decode_without_bom_handling(b);
            (cow.into_owned(), err)
        }
        TextEncoding::Utf32LeBom | TextEncoding::Utf32Le => {
            let b = if encoding == TextEncoding::Utf32LeBom {
                bytes.strip_prefix(&[0xFF, 0xFE, 0x00, 0x00][..]).unwrap_or(bytes)
            } else {
                bytes
            };
            decode_utf32(b, false)
        }
        TextEncoding::Utf32BeBom | TextEncoding::Utf32Be => {
            let b = if encoding == TextEncoding::Utf32BeBom {
                bytes.strip_prefix(&[0x00, 0x00, 0xFE, 0xFF][..]).unwrap_or(bytes)
            } else {
                bytes
            };
            decode_utf32(b, true)
        }
        TextEncoding::Legacy(i) => {
            let enc = TextEncoding::legacy_encoding(i);
            let (cow, err) = enc.decode_without_bom_handling(bytes);
            (cow.into_owned(), err)
        }
    };
    Decoded { text, encoding, had_errors }
}

/// Detect the encoding and decode.
pub fn decode(bytes: &[u8]) -> Decoded {
    decode_with(bytes, detect(bytes))
}

fn decode_utf32(bytes: &[u8], big_endian: bool) -> (String, bool) {
    let mut out = String::with_capacity(bytes.len() / 4);
    let mut errors = bytes.len() % 4 != 0;
    for chunk in bytes.chunks_exact(4) {
        let arr = [chunk[0], chunk[1], chunk[2], chunk[3]];
        let v = if big_endian { u32::from_be_bytes(arr) } else { u32::from_le_bytes(arr) };
        match char::from_u32(v) {
            Some(c) => out.push(c),
            None => {
                out.push('\u{FFFD}');
                errors = true;
            }
        }
    }
    (out, errors)
}

/// Encode `text` for writing to disk. The returned flag is true when some characters
/// could not be represented in the target encoding (they are written as `&#NNNN;`).
pub fn encode(text: &str, encoding: TextEncoding) -> (Vec<u8>, bool) {
    match encoding {
        TextEncoding::Utf8 => (text.as_bytes().to_vec(), false),
        TextEncoding::Utf8Bom => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(text.as_bytes());
            (v, false)
        }
        TextEncoding::Utf16LeBom | TextEncoding::Utf16Le => {
            let mut v = Vec::with_capacity(text.len() * 2 + 2);
            if encoding == TextEncoding::Utf16LeBom {
                v.extend_from_slice(&[0xFF, 0xFE]);
            }
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_le_bytes());
            }
            (v, false)
        }
        TextEncoding::Utf16BeBom | TextEncoding::Utf16Be => {
            let mut v = Vec::with_capacity(text.len() * 2 + 2);
            if encoding == TextEncoding::Utf16BeBom {
                v.extend_from_slice(&[0xFE, 0xFF]);
            }
            for u in text.encode_utf16() {
                v.extend_from_slice(&u.to_be_bytes());
            }
            (v, false)
        }
        TextEncoding::Utf32LeBom | TextEncoding::Utf32Le => {
            let mut v = Vec::with_capacity(text.len() * 4 + 4);
            if encoding == TextEncoding::Utf32LeBom {
                v.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x00]);
            }
            for c in text.chars() {
                v.extend_from_slice(&(c as u32).to_le_bytes());
            }
            (v, false)
        }
        TextEncoding::Utf32BeBom | TextEncoding::Utf32Be => {
            let mut v = Vec::with_capacity(text.len() * 4 + 4);
            if encoding == TextEncoding::Utf32BeBom {
                v.extend_from_slice(&[0x00, 0x00, 0xFE, 0xFF]);
            }
            for c in text.chars() {
                v.extend_from_slice(&(c as u32).to_be_bytes());
            }
            (v, false)
        }
        TextEncoding::Legacy(i) => {
            let enc = TextEncoding::legacy_encoding(i);
            let (cow, _, unmappable) = enc.encode(text);
            (cow.into_owned(), unmappable)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_boms() {
        assert_eq!(detect(&[0xEF, 0xBB, 0xBF, b'a']), TextEncoding::Utf8Bom);
        assert_eq!(detect(&[0xFF, 0xFE, b'a', 0]), TextEncoding::Utf16LeBom);
        assert_eq!(detect(&[0xFE, 0xFF, 0, b'a']), TextEncoding::Utf16BeBom);
        assert_eq!(detect(&[0xFF, 0xFE, 0, 0, b'a', 0, 0, 0]), TextEncoding::Utf32LeBom);
        assert_eq!(detect(b"plain ascii"), TextEncoding::Utf8);
        assert_eq!(detect(b""), TextEncoding::Utf8);
    }

    #[test]
    fn roundtrips_every_unicode_encoding() {
        let s = "héllo wörld — 日本語 🎉\nline two";
        for enc in [
            TextEncoding::Utf8,
            TextEncoding::Utf8Bom,
            TextEncoding::Utf16LeBom,
            TextEncoding::Utf16BeBom,
            TextEncoding::Utf16Le,
            TextEncoding::Utf16Be,
            TextEncoding::Utf32LeBom,
            TextEncoding::Utf32BeBom,
            TextEncoding::Utf32Le,
            TextEncoding::Utf32Be,
        ] {
            let (bytes, lossy) = encode(s, enc);
            assert!(!lossy);
            let d = decode_with(&bytes, enc);
            assert_eq!(d.text, s, "{enc:?}");
            assert!(!d.had_errors);
        }
    }

    #[test]
    fn bomless_utf16_is_sniffed() {
        let (bytes, _) = encode("hello world, this is text", TextEncoding::Utf16Le);
        assert_eq!(detect(&bytes), TextEncoding::Utf16Le);
        let (bytes, _) = encode("hello world, this is text", TextEncoding::Utf16Be);
        assert_eq!(detect(&bytes), TextEncoding::Utf16Be);
    }

    #[test]
    fn detects_and_decodes_legacy() {
        // "café" in windows-1252
        let bytes = [b'c', b'a', b'f', 0xE9, b' ', b'a', b'u', b' ', b'l', b'a', b'i', b't'];
        let d = decode(&bytes);
        assert!(matches!(d.encoding, TextEncoding::Legacy(_)));
        assert!(d.text.starts_with("caf"));
        let d = decode_with(&bytes, TextEncoding::ANSI);
        assert_eq!(d.text, "café au lait");
    }

    #[test]
    fn unmappable_is_flagged() {
        let (_, lossy) = encode("日本語", TextEncoding::ANSI);
        assert!(lossy);
    }
}
