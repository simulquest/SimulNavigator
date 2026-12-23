//! Thèmes de couleur personnalisés.
//!
//! Un thème est un petit fichier JSON décrivant la palette sombre et claire.
//! Les couleurs sont des valeurs hexadécimales `#RRGGBB` (le `#` est facultatif).

use std::{fs, io::Read, path::PathBuf};

use serde::{Deserialize, Serialize};

/// Nombre de thèmes intégrés (Menthe, Forêt, Océan, Nébuleuse, Ambre, Corail).
pub const BUILTIN_THEME_COUNT: i32 = 6;
/// Un thème reste un petit fichier de configuration.
const MAX_THEME_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    #[serde(default)]
    pub name: String,
    #[serde(alias = "accent-dark", alias = "accentDark")]
    pub accent_dark: String,
    #[serde(alias = "accent-light", alias = "accentLight")]
    pub accent_light: String,
    #[serde(alias = "surface-dark", alias = "surfaceDark")]
    pub surface_dark: String,
    #[serde(alias = "surface-light", alias = "surfaceLight")]
    pub surface_light: String,
    #[serde(alias = "halo_1", alias = "halo-1", alias = "halo1")]
    pub halo1: String,
    #[serde(alias = "halo_2", alias = "halo-2", alias = "halo2")]
    pub halo2: String,
}

/// Palette validée et convertie pour le global Slint `Design`.
#[derive(Clone, Copy, Debug)]
pub struct ThemeColors {
    pub accent_dark: slint::Color,
    pub accent_light: slint::Color,
    pub surface_dark: slint::Color,
    pub surface_light: slint::Color,
    pub halo1: slint::Color,
    pub halo2: slint::Color,
}

impl CustomTheme {
    /// Valide les couleurs et normalise le nom et les valeurs hexadécimales.
    pub fn normalize(mut self, fallback_name: &str) -> Result<Self, String> {
        let name: String = self.name.trim().chars().take(80).collect();
        self.name = if name.is_empty() {
            let fallback: String = fallback_name.trim().chars().take(80).collect();
            if fallback.is_empty() {
                "Thème personnalisé".into()
            } else {
                fallback
            }
        } else {
            name
        };
        for (label, value) in [
            ("accent_dark", &mut self.accent_dark),
            ("accent_light", &mut self.accent_light),
            ("surface_dark", &mut self.surface_dark),
            ("surface_light", &mut self.surface_light),
            ("halo1", &mut self.halo1),
            ("halo2", &mut self.halo2),
        ] {
            let color = parse_color(value)
                .map_err(|error| format!("couleur « {label} » invalide : {error}"))?;
            let rgba = color.to_argb_u8();
            *value = format!("#{:02x}{:02x}{:02x}", rgba.red, rgba.green, rgba.blue);
        }
        Ok(self)
    }

    /// Convertit le thème validé en couleurs Slint.
    pub fn colors(&self) -> Result<ThemeColors, String> {
        Ok(ThemeColors {
            accent_dark: parse_color(&self.accent_dark)?,
            accent_light: parse_color(&self.accent_light)?,
            surface_dark: parse_color(&self.surface_dark)?,
            surface_light: parse_color(&self.surface_light)?,
            halo1: parse_color(&self.halo1)?,
            halo2: parse_color(&self.halo2)?,
        })
    }
}

/// Analyse une couleur hexadécimale `#RRGGBB`, `RRGGBB` ou `#RGB`.
pub fn parse_color(value: &str) -> Result<slint::Color, String> {
    let trimmed = value.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let digits = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex.to_string(),
        _ => return Err(format!("« {trimmed} » doit être au format #RRGGBB")),
    };
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "« {trimmed} » contient des caractères non hexadécimaux"
        ));
    }
    let red = u8::from_str_radix(&digits[0..2], 16).map_err(|e| e.to_string())?;
    let green = u8::from_str_radix(&digits[2..4], 16).map_err(|e| e.to_string())?;
    let blue = u8::from_str_radix(&digits[4..6], 16).map_err(|e| e.to_string())?;
    Ok(slint::Color::from_rgb_u8(red, green, blue))
}

/// Lit et valide un fichier de thème JSON.
pub fn load_file(path: &std::path::Path) -> Result<CustomTheme, String> {
    let metadata = fs::metadata(path).map_err(|error| format!("fichier illisible ({error})"))?;
    if !metadata.is_file() {
        return Err("ce chemin n'est pas un fichier".into());
    }
    if metadata.len() > MAX_THEME_BYTES {
        return Err("fichier trop volumineux (64 Ko maximum)".into());
    }
    let mut text = String::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_THEME_BYTES + 1).read_to_string(&mut text))
        .map_err(|error| format!("lecture impossible ({error})"))?;
    if text.len() as u64 > MAX_THEME_BYTES {
        return Err("fichier trop volumineux (64 Ko maximum)".into());
    }
    let theme_text = text.trim_start_matches('\u{feff}');
    let theme: CustomTheme =
        serde_json::from_str(theme_text).map_err(|error| format!("JSON invalide ({error})"))?;
    let fallback = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Thème personnalisé");
    theme.normalize(fallback)
}

/// Sélecteur Windows filtré sur les fichiers de thème.
pub fn choose_file(
    owner: windows::Win32::Foundation::HWND,
) -> windows::core::Result<Option<PathBuf>> {
    use windows::{
        Win32::{
            Foundation::ERROR_CANCELLED,
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::Shell::{
                Common::COMDLG_FILTERSPEC, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog,
                IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
            },
        },
        core::{HRESULT, HSTRING, w},
    };

    // SAFETY: appelé sur le thread UI où COM est initialisé ; dialogue modal au propriétaire.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(w!("Charger un thème"))?;
        dialog.SetOkButtonLabel(w!("Charger"))?;
        dialog.SetFileTypes(&[
            COMDLG_FILTERSPEC {
                pszName: w!("Thèmes SimulNavigator"),
                pszSpec: w!("*.json;*.theme"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("Tous les fichiers"),
                pszSpec: w!("*.*"),
            },
        ])?;
        if let Some(config) = dirs::config_dir()
            && let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(config.join("SimulNavigator").as_path()),
                None,
            )
        {
            let _ = dialog.SetFolder(&folder);
        }
        if let Err(error) = dialog.Show(Some(owner)) {
            if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(None);
            }
            return Err(error);
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = webview2_com::take_pwstr(path);
        if path.is_empty() {
            return Ok(None);
        }
        Ok(Some(PathBuf::from(path)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_theme() -> CustomTheme {
        CustomTheme {
            name: "  Crépuscule  ".into(),
            accent_dark: "#FFB86B".into(),
            accent_light: "a34d00".into(),
            surface_dark: "#17100a".into(),
            surface_light: "#fdf3e3".into(),
            halo1: "#d97706".into(),
            halo2: "#f43f5e".into(),
        }
    }

    #[test]
    fn parses_hex_colors_with_or_without_hash_and_short_form() {
        assert_eq!(parse_color("#ff8000").unwrap().to_argb_u8().red, 255);
        assert_eq!(parse_color("ff8000").unwrap().to_argb_u8().green, 128);
        let short = parse_color("#0f0").unwrap().to_argb_u8();
        assert_eq!((short.red, short.green, short.blue), (0, 255, 0));
        assert!(parse_color("#12345").is_err());
        assert!(parse_color("rouge").is_err());
    }

    #[test]
    fn normalizes_theme_name_and_colors() {
        let theme = valid_theme().normalize("fichier").unwrap();
        assert_eq!(theme.name, "Crépuscule");
        assert_eq!(theme.accent_dark, "#ffb86b");
        assert_eq!(theme.accent_light, "#a34d00");
        assert_eq!(theme.halo2, "#f43f5e");
        let colors = theme.colors().unwrap();
        assert_eq!(colors.accent_dark.to_argb_u8().blue, 107);
    }

    #[test]
    fn rejects_invalid_color_with_field_name() {
        let mut theme = valid_theme();
        theme.halo1 = "pas-une-couleur".into();
        let error = theme.normalize("fichier").unwrap_err();
        assert!(error.contains("halo1"));
    }

    #[test]
    fn json_aliases_and_fallback_name_are_supported() {
        let json = r##"{
            "accent-dark": "#112233",
            "accent_light": "#445566",
            "surface-dark": "#070809",
            "surface_light": "#f0f1f2",
            "halo_1": "#aabbcc",
            "halo-2": "#ddeeff"
        }"##;
        let parsed: CustomTheme = serde_json::from_str(json).unwrap();
        let normalized = parsed.normalize("Mon fichier").unwrap();
        assert_eq!(normalized.name, "Mon fichier");
        assert!(normalized.colors().is_ok());
    }
}
