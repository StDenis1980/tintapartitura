//! The colour themes: each has an accent, a background and a line colour, light and dark.
//! The pages of the score stay white in all of them.

use eframe::egui::{self, Color32};

/// The background and line colours of a theme in one mode, and its accent.
pub struct Tones {
    pub accent: Color32,
    pub background: Color32,
    pub line: Color32,
}

pub struct Theme {
    /// What the settings remember, and the command that picks it (`view.theme.<id>`).
    pub id: &'static str,
    pub light: Tones,
    pub dark: Tones,
}

const fn tones(accent: u32, background: u32, line: u32) -> Tones {
    Tones {
        accent: colour(accent),
        background: colour(background),
        line: colour(line),
    }
}

const fn colour(rgb: u32) -> Color32 {
    let [_, red, green, blue] = rgb.to_be_bytes();
    Color32::from_rgb(red, green, blue)
}

/// The first is the default.
pub const THEMES: [Theme; 6] = [
    Theme {
        id: "violet",
        light: tones(0x6B3A7D, 0xEFE9F2, 0xD9D1DE),
        dark: tones(0xD2A8E3, 0x1F1A24, 0x34293B),
    },
    Theme {
        id: "terracotta",
        light: tones(0xA8452A, 0xF3EAE5, 0xE2D3CB),
        dark: tones(0xF0A58C, 0x231B18, 0x3A2B26),
    },
    Theme {
        id: "sea",
        light: tones(0x1F5F8B, 0xE6EEF3, 0xCFDCE5),
        dark: tones(0x8CC4E8, 0x151D23, 0x22313C),
    },
    Theme {
        id: "olive",
        light: tones(0x5A6A1E, 0xEDEFE2, 0xD8DCC4),
        dark: tones(0xC2D37A, 0x1B1E14, 0x2E3320),
    },
    Theme {
        id: "azulejo",
        light: tones(0x2D4BA0, 0xE8ECF6, 0xD0D7EA),
        dark: tones(0x9DB4F2, 0x161A26, 0x252C42),
    },
    Theme {
        id: "graphite",
        light: tones(0x3A4150, 0xECEDEF, 0xD6D8DD),
        dark: tones(0xB8C0D0, 0x1A1C20, 0x2B2F37),
    },
];

pub fn named(id: &str) -> &'static Theme {
    THEMES.iter().find(|t| t.id == id).unwrap_or(&THEMES[0])
}

/// Light, dark, or as the system says (an empty or unknown `mode`).
fn preference(mode: &str) -> egui::ThemePreference {
    match mode {
        "light" => egui::ThemePreference::Light,
        "dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    }
}

fn visuals(dark: bool, theme: &Theme) -> egui::Visuals {
    let (mut visuals, tones) = if dark {
        (egui::Visuals::dark(), &theme.dark)
    } else {
        (egui::Visuals::light(), &theme.light)
    };
    // What is written on the accent: white on a dark accent, the background on a light one.
    let on_accent = if dark { tones.background } else { Color32::WHITE };
    // egui's own greys are too faint on a tinted background.
    let (text, control) = if dark { (195, 215) } else { (55, 40) };
    visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(text);
    visuals.widgets.inactive.fg_stroke.color = Color32::from_gray(control);
    visuals.panel_fill = tones.background;
    visuals.window_fill = tones.background;
    visuals.window_stroke.color = tones.line;
    visuals.widgets.noninteractive.bg_stroke.color = tones.line;
    // Fields and wells: a step towards white in light, towards black in dark.
    visuals.extreme_bg_color = tones
        .background
        .lerp_to_gamma(if dark { Color32::BLACK } else { Color32::WHITE }, 0.6);
    visuals.widgets.inactive.weak_bg_fill = tones.line;
    visuals.widgets.inactive.bg_fill = tones.line;
    visuals.widgets.hovered.weak_bg_fill = tones.background.lerp_to_gamma(tones.accent, 0.2);
    visuals.widgets.hovered.bg_fill = visuals.widgets.hovered.weak_bg_fill;
    visuals.widgets.hovered.bg_stroke.color = tones.accent;
    visuals.selection.bg_fill = tones.accent;
    visuals.selection.stroke.color = on_accent;
    visuals.hyperlink_color = tones.accent;
    visuals
}

/// Puts the theme and the mode on the window.
pub fn apply(ctx: &egui::Context, theme: &str, mode: &str) {
    let theme = named(theme);
    ctx.set_visuals_of(egui::Theme::Light, visuals(false, theme));
    ctx.set_visuals_of(egui::Theme::Dark, visuals(true, theme));
    ctx.set_theme(preference(mode));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2 contrast of two colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let c = egui::Rgba::from(c);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_theme_is_readable() {
        for theme in &THEMES {
            for dark in [false, true] {
                let v = visuals(dark, theme);
                let on_accent = contrast(v.selection.stroke.color, v.selection.bg_fill);
                assert!(on_accent >= 4.5, "{} dark={dark}: {on_accent} on the accent", theme.id);
                for under in [v.panel_fill, v.widgets.inactive.weak_bg_fill] {
                    let text = contrast(v.text_color(), under);
                    assert!(text >= 4.5, "{} dark={dark}: {text}", theme.id);
                }
                // Marks and the shadow of the next note are drawn on a white page.
                assert!(contrast(theme.light.accent, Color32::WHITE) >= 4.5, "{}", theme.id);
            }
        }
    }
}
