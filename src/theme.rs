//! Light/dark themes and the accent colour.

use crate::settings::{Settings, ThemeMode};
use eframe::egui::{self, Color32, Theme, ThemePreference};

pub struct Palette {
    pub editor_bg: Color32,
    pub chrome_bg: Color32,
    pub tab_bg_selected: Color32,
    pub tab_bg_hover: Color32,
    pub text: Color32,
    pub weak_text: Color32,
    pub line_highlight: Color32,
    pub find_highlight: Color32,
    pub modified: Color32,
    pub accent: Color32,
}

pub fn palette(dark: bool, accent: [u8; 3]) -> Palette {
    let accent = Color32::from_rgb(accent[0], accent[1], accent[2]);
    if dark {
        Palette {
            editor_bg: Color32::from_rgb(30, 30, 30),
            chrome_bg: Color32::from_rgb(22, 22, 22),
            tab_bg_selected: Color32::from_rgb(30, 30, 30),
            tab_bg_hover: Color32::from_rgb(38, 38, 38),
            text: Color32::from_rgb(228, 228, 228),
            weak_text: Color32::from_rgb(130, 130, 130),
            line_highlight: Color32::from_rgba_unmultiplied(255, 255, 255, 14),
            find_highlight: Color32::from_rgba_unmultiplied(255, 200, 0, 90),
            modified: Color32::from_rgb(255, 99, 71),
            accent,
        }
    } else {
        Palette {
            editor_bg: Color32::from_rgb(252, 252, 252),
            chrome_bg: Color32::from_rgb(232, 232, 232),
            tab_bg_selected: Color32::from_rgb(252, 252, 252),
            tab_bg_hover: Color32::from_rgb(240, 240, 240),
            text: Color32::from_rgb(24, 24, 24),
            weak_text: Color32::from_rgb(120, 120, 120),
            line_highlight: Color32::from_rgba_unmultiplied(0, 0, 0, 12),
            find_highlight: Color32::from_rgba_unmultiplied(255, 200, 0, 130),
            modified: Color32::from_rgb(200, 40, 20),
            accent,
        }
    }
}

/// Apply theme preference and accent-coloured visuals for both themes.
pub fn apply(ctx: &egui::Context, settings: &Settings) {
    ctx.set_theme(match settings.theme {
        ThemeMode::System => ThemePreference::System,
        ThemeMode::Light => ThemePreference::Light,
        ThemeMode::Dark => ThemePreference::Dark,
    });
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        let p = palette(dark, settings.accent);
        ctx.style_mut_of(theme, |style| {
            let v = &mut style.visuals;
            v.panel_fill = p.editor_bg;
            v.extreme_bg_color = p.editor_bg;
            v.window_fill = if dark { Color32::from_rgb(43, 43, 43) } else { Color32::from_rgb(249, 249, 249) };
            v.override_text_color = Some(p.text);
            v.hyperlink_color = p.accent;
            v.selection.bg_fill = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 120);
            v.selection.stroke.color = p.accent;
            v.widgets.hovered.bg_stroke.color = p.accent;
            v.text_cursor.stroke.color = p.text;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_differ_and_carry_accent() {
        let d = palette(true, [1, 2, 3]);
        let l = palette(false, [1, 2, 3]);
        assert_ne!(d.editor_bg, l.editor_bg);
        assert_eq!(d.accent, Color32::from_rgb(1, 2, 3));
        assert_eq!(l.accent, d.accent);
    }
}
