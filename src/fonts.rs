//! Editor font selection and on-demand fallback fonts for non-Latin scripts.
//!
//! Startup speed matters, so large CJK fonts are only loaded the first time a document
//! actually contains characters from that script.

use crate::util::find_font_file;
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

pub const EDITOR_FAMILY: &str = "notepads-editor";
pub const BUILTIN_FONT: &str = "Built-in (Hack)";

pub fn editor_family() -> FontFamily {
    FontFamily::Name(EDITOR_FAMILY.into())
}

/// (display name, file name) of editor fonts we know how to load.
const EDITOR_CANDIDATES: &[(&str, &str)] = &[
    ("Consolas", "consola.ttf"),
    ("Cascadia Mono", "CascadiaMono.ttf"),
    ("Cascadia Code", "CascadiaCode.ttf"),
    ("Courier New", "cour.ttf"),
    ("Lucida Console", "lucon.ttf"),
    ("Segoe UI", "segoeui.ttf"),
];

/// Font names offered in settings (only those installed, plus the built-in one).
pub fn available_editor_fonts() -> Vec<String> {
    let mut v: Vec<String> = EDITOR_CANDIDATES
        .iter()
        .filter(|(_, file)| find_font_file(file).is_some())
        .map(|(name, _)| name.to_string())
        .collect();
    v.push(BUILTIN_FONT.to_string());
    v
}

// Script groups, as bit flags.
pub const CJK: u32 = 1;
pub const HANGUL: u32 = 1 << 1;
pub const RTL_COMPLEX: u32 = 1 << 2;
pub const INDIC_THAI: u32 = 1 << 3;
pub const SYMBOLS: u32 = 1 << 4;

/// Fallback font files for each script group, in priority order (first existing one wins).
const FALLBACKS: &[(u32, &[&str])] = &[
    (CJK, &["msyh.ttc", "meiryo.ttc", "YuGothR.ttc", "msjh.ttc", "simsun.ttc"]),
    (HANGUL, &["malgun.ttf"]),
    (RTL_COMPLEX, &["segoeui.ttf"]),
    (INDIC_THAI, &["Nirmala.ttf", "LeelawUI.ttf"]),
    (SYMBOLS, &["seguisym.ttf"]),
];

fn script_flag(c: char) -> u32 {
    match c as u32 {
        // Hangul first: its compatibility Jamo block sits inside the wider CJK range below.
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => HANGUL,
        0x2E80..=0x33FF | 0x3400..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x2FFFF => CJK,
        0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF => RTL_COMPLEX,
        0x0900..=0x0EFF => INDIC_THAI,
        0x2190..=0x2BFF => SYMBOLS,
        _ => 0,
    }
}

/// Which script groups appear in `text` (stops early once everything has been seen).
pub fn scripts_in(text: &str) -> u32 {
    const ALL: u32 = CJK | HANGUL | RTL_COMPLEX | INDIC_THAI | SYMBOLS;
    let mut found = 0;
    for c in text.chars() {
        if (c as u32) < 0x0590 {
            continue;
        }
        found |= script_flag(c);
        if found == ALL {
            break;
        }
    }
    found
}

/// Build the font set: the chosen editor font first, then egui's defaults, then fallbacks.
pub fn build(editor_choice: &str, scripts: u32) -> FontDefinitions {
    let mut defs = FontDefinitions::default();

    let mut editor_chain: Vec<String> = Vec::new();
    if let Some((_, file)) = EDITOR_CANDIDATES.iter().find(|(name, _)| *name == editor_choice) {
        if let Some(bytes) = find_font_file(file).and_then(|p| std::fs::read(p).ok()) {
            defs.font_data.insert("editor-font".into(), Arc::new(FontData::from_owned(bytes)));
            editor_chain.push("editor-font".into());
        }
    }
    editor_chain.extend(defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());

    let mut fallback_names: Vec<String> = Vec::new();
    for (flag, files) in FALLBACKS {
        // Symbols are always available: UI widgets (e.g. the Markdown code-block copy button)
        // use pictographs. The big CJK/Indic fonts are only loaded when a document needs them.
        if scripts & flag == 0 && *flag != SYMBOLS {
            continue;
        }
        for file in *files {
            if let Some(bytes) = find_font_file(file).and_then(|p| std::fs::read(p).ok()) {
                let name = format!("fallback-{file}");
                defs.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
                fallback_names.push(name);
                break;
            }
        }
    }

    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families.entry(fam).or_default().extend(fallback_names.iter().cloned());
    }
    editor_chain.extend(fallback_names);
    defs.families.insert(editor_family(), editor_chain);
    defs
}

pub fn apply(ctx: &egui::Context, editor_choice: &str, scripts: u32) {
    ctx.set_fonts(build(editor_choice, scripts));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_detection() {
        assert_eq!(scripts_in("plain ascii é ñ"), 0);
        assert_eq!(scripts_in("日本語"), CJK);
        assert_eq!(scripts_in("한국어"), HANGUL);
        assert_eq!(scripts_in("שלום"), RTL_COMPLEX);
        assert_eq!(scripts_in("a→b"), SYMBOLS);
        assert_eq!(scripts_in("日本 한"), CJK | HANGUL);
    }

    #[test]
    fn editor_family_always_defined() {
        let defs = build(BUILTIN_FONT, 0);
        assert!(defs.families.contains_key(&editor_family()));
        assert!(!defs.families[&editor_family()].is_empty());
    }
}
