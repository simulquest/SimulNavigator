use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Shortcut {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub hide_on_sites: bool,
    pub hide_on_videos: bool,
    pub address_suggestions: bool,
    pub suspend_hidden_pages: bool,
    pub persistent_tabs: bool,
    pub allow_microphone: bool,
    pub allow_camera: bool,
    pub allow_display_capture: bool,
    pub lightweight_ui: bool,
    pub dark: bool,
    pub theme_index: i32,
    pub custom_theme: Option<crate::theme::CustomTheme>,
    pub custom_theme_active: bool,
    pub shortcuts: Vec<Shortcut>,
    pub ai_shortcut_enabled: bool,
    pub ai_shortcut_key: String,
    pub find_shortcut_enabled: bool,
    pub find_shortcut_key: String,
    pub profiles_shortcut_enabled: bool,
    pub profiles_shortcut_key: String,
    pub ctrl_navigation: bool,
    pub alt_navigation: bool,
    pub history_enabled: bool,
    pub download_directory: Option<std::path::PathBuf>,
    /// Coché par défaut : enregistrement direct dans le dossier de destination.
    /// Décoché : demander l'emplacement du fichier à chaque téléchargement.
    pub download_direct: bool,
    pub adblock_enabled: bool,
    pub adblock_aggressive: bool,
    pub adblock_allowlist: Vec<String>,
    pub adblock_lists: Vec<String>,
    pub adblock_custom_lists: Vec<String>,
    pub adblock_custom_rules: Vec<String>,
}

pub fn default_adblock_lists() -> Vec<String> {
    vec![
        "easylist".into(),
        "easyprivacy".into(),
        "liste_fr".into(),
        "ubo_filters".into(),
        "ubo_quick".into(),
        "ubo_unbreak".into(),
        "ubo_lite".into(),
    ]
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            hide_on_sites: true,
            hide_on_videos: true,
            address_suggestions: true,
            suspend_hidden_pages: false,
            persistent_tabs: false,
            allow_microphone: false,
            allow_camera: false,
            allow_display_capture: false,
            lightweight_ui: false,
            dark: true,
            theme_index: 0,
            custom_theme: None,
            custom_theme_active: false,
            shortcuts: Vec::new(),
            ai_shortcut_enabled: true,
            ai_shortcut_key: "I".into(),
            find_shortcut_enabled: true,
            find_shortcut_key: "F".into(),
            profiles_shortcut_enabled: true,
            profiles_shortcut_key: "B".into(),
            ctrl_navigation: true,
            alt_navigation: true,
            history_enabled: true,
            download_directory: None,
            download_direct: true,
            adblock_enabled: true,
            adblock_aggressive: false,
            adblock_allowlist: Vec::new(),
            adblock_lists: default_adblock_lists(),
            adblock_custom_lists: Vec::new(),
            adblock_custom_rules: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn older_preferences_receive_search_and_navigation_defaults() {
        let prefs: Preferences =
            serde_json::from_str(r#"{"hide_on_sites":false,"shortcuts":[]}"#).unwrap();
        assert!(!prefs.hide_on_sites);
        assert!(prefs.find_shortcut_enabled);
        assert_eq!(prefs.find_shortcut_key, "F");
        assert!(prefs.profiles_shortcut_enabled);
        assert_eq!(prefs.profiles_shortcut_key, "B");
        assert!(prefs.ctrl_navigation && prefs.alt_navigation);
        assert!(prefs.history_enabled);
        assert!(prefs.download_directory.is_none());
        assert!(prefs.download_direct);
        assert!(!prefs.suspend_hidden_pages);
        assert!(!prefs.persistent_tabs);
        assert!(!prefs.allow_microphone && !prefs.allow_camera);
        assert!(!prefs.allow_display_capture);
        assert!(!prefs.lightweight_ui);
        assert!(prefs.dark);
        assert!(prefs.address_suggestions);
        assert_eq!(prefs.theme_index, 0);
        assert!(prefs.custom_theme.is_none());
        assert!(!prefs.custom_theme_active);
    }

    #[test]
    fn theme_selection_and_custom_theme_survive_serialization() {
        let prefs = Preferences {
            theme_index: 4,
            custom_theme: Some(crate::theme::CustomTheme {
                name: "Crépuscule".into(),
                accent_dark: "#ffb86b".into(),
                accent_light: "#a34d00".into(),
                surface_dark: "#17100a".into(),
                surface_light: "#fdf3e3".into(),
                halo1: "#d97706".into(),
                halo2: "#f43f5e".into(),
            }),
            custom_theme_active: true,
            ..Preferences::default()
        };
        let reopened: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(reopened.theme_index, 4);
        assert!(reopened.custom_theme_active);
        assert_eq!(reopened.custom_theme.unwrap().name, "Crépuscule");
    }

    #[test]
    fn history_pause_and_download_directory_survive_serialization() {
        let prefs = Preferences {
            history_enabled: false,
            download_directory: Some(r"C:\Users\test\Documents\Téléchargements".into()),
            download_direct: false,
            ..Preferences::default()
        };
        let reopened: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert!(!reopened.history_enabled);
        assert_eq!(reopened.download_directory, prefs.download_directory);
        assert!(!reopened.download_direct);
    }

    #[test]
    fn adblock_defaults_and_roundtrip() {
        let prefs = Preferences::default();
        assert!(prefs.adblock_enabled);
        assert!(!prefs.adblock_aggressive);
        assert!(prefs.adblock_allowlist.is_empty());
        assert_eq!(prefs.adblock_lists, default_adblock_lists());
        let custom = Preferences {
            adblock_enabled: false,
            adblock_aggressive: true,
            adblock_allowlist: vec!["exemple.com".into()],
            adblock_lists: vec!["easylist".into()],
            ..Preferences::default()
        };
        let reopened: Preferences =
            serde_json::from_str(&serde_json::to_string(&custom).unwrap()).unwrap();
        assert!(!reopened.adblock_enabled);
        assert!(reopened.adblock_aggressive);
        assert_eq!(reopened.adblock_allowlist, vec!["exemple.com".to_string()]);
        assert_eq!(reopened.adblock_lists, vec!["easylist".to_string()]);
    }

    #[test]
    fn performance_options_survive_serialization() {
        let prefs = Preferences {
            suspend_hidden_pages: true,
            lightweight_ui: true,
            dark: false,
            ..Preferences::default()
        };
        let reopened: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert!(reopened.suspend_hidden_pages);
        assert!(reopened.lightweight_ui);
        assert!(!reopened.dark);
    }

    #[test]
    fn media_permissions_and_persistent_tabs_survive_serialization() {
        let prefs = Preferences {
            persistent_tabs: true,
            allow_microphone: true,
            allow_camera: true,
            allow_display_capture: true,
            ..Preferences::default()
        };
        let reopened: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert!(reopened.persistent_tabs);
        assert!(reopened.allow_microphone && reopened.allow_camera);
        assert!(reopened.allow_display_capture);
    }
}
