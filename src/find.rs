//! Barre de recherche intégrée directement à la page (Ctrl+F).
//!
//! Au lieu d'ouvrir une fenêtre Slint séparée, le raccourci injecte une petite
//! barre flottante dans le document affiché par WebView2. Tout se passe dans la
//! page : comptage des occurrences, surbrillance, précédent/suivant, Échap.
//! Le script est volontairement autonome et isolé dans un Shadow DOM.

use crate::Design;
use serde::Serialize;

const SCRIPT: &str = include_str!("find.js");
const CONFIG_PLACEHOLDER: &str = "__SIMULNAVIGATOR_FIND_CONFIG__";

/// Palette transmise au widget injecté pour qu'il suive le thème actif.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Theme {
    pub surface: String,
    pub field: String,
    pub foreground: String,
    pub muted: String,
    pub accent: String,
    pub accent_soft: String,
    pub accent_strong: String,
    pub accent_text: String,
    pub border: String,
    pub hover: String,
    pub lightweight: bool,
}

impl Theme {
    pub fn from_design(design: Design<'_>) -> Self {
        let accent = design.get_accent();
        Self {
            surface: css_color(design.get_surface(), None),
            field: css_color(design.get_field(), None),
            foreground: css_color(design.get_foreground(), None),
            muted: css_color(design.get_muted(), None),
            accent: css_color(accent, None),
            accent_soft: css_color(accent, Some(0.32)),
            accent_strong: css_color(accent, Some(0.72)),
            // Texte lisible sur la surbrillance active, selon la luminosité de l'accent.
            accent_text: if is_light(accent) {
                "#08150e"
            } else {
                "#ffffff"
            }
            .into(),
            border: css_color(design.get_border(), None),
            hover: css_color(design.get_hover(), None),
            lightweight: design.get_lightweight(),
        }
    }
}

/// Script à exécuter dans la WebView active pour afficher ou rappeler la barre.
pub fn open_script(theme: &Theme) -> String {
    let config = serde_json::to_string(theme).unwrap_or_else(|_| "{}".into());
    SCRIPT.replace(CONFIG_PLACEHOLDER, &config)
}

fn css_color(color: slint::Color, alpha: Option<f32>) -> String {
    let c = color.to_argb_u8();
    let alpha = alpha.unwrap_or(c.alpha as f32 / 255.0).clamp(0.0, 1.0);
    if alpha >= 0.999 {
        format!("#{:02x}{:02x}{:02x}", c.red, c.green, c.blue)
    } else {
        format!("rgba({}, {}, {}, {alpha:.3})", c.red, c.green, c.blue)
    }
}

fn is_light(color: slint::Color) -> bool {
    let c = color.to_argb_u8();
    let linear = |value: u8| {
        let s = value as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.red) + 0.7152 * linear(c.green) + 0.0722 * linear(c.blue) > 0.45
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        Theme {
            surface: "#08150e".into(),
            field: "#111a14".into(),
            foreground: "#eef3ff".into(),
            muted: "#b3bbc0".into(),
            accent: "#8dffb5".into(),
            accent_soft: "rgba(141, 255, 181, 0.320)".into(),
            accent_strong: "rgba(141, 255, 181, 0.720)".into(),
            accent_text: "#08150e".into(),
            border: "#ffffff24".into(),
            hover: "#1f3a2a".into(),
            lightweight: true,
        }
    }

    #[test]
    fn script_receives_theme_configuration() {
        let script = open_script(&theme());
        assert!(!script.contains(CONFIG_PLACEHOLDER));
        assert!(script.contains("\"accent\":\"#8dffb5\""));
        assert!(script.contains("\"lightweight\":true"));
        assert!(!script.contains("window.find"));
    }

    #[test]
    fn colors_are_serialized_with_expected_opacity() {
        let color = slint::Color::from_argb_u8(128, 10, 20, 30);
        assert_eq!(css_color(color, None), "rgba(10, 20, 30, 0.502)");
        assert_eq!(css_color(color, Some(0.25)), "rgba(10, 20, 30, 0.250)");
        let opaque = slint::Color::from_rgb_u8(141, 255, 181);
        assert_eq!(css_color(opaque, None), "#8dffb5");
    }

    #[test]
    fn light_accents_get_dark_text() {
        assert!(is_light(slint::Color::from_rgb_u8(0x8d, 0xff, 0xb5)));
        assert!(!is_light(slint::Color::from_rgb_u8(0x0b, 0x7a, 0x4b)));
    }
}
