//! Permissions et zones protégées du système d'extensions.
//!
//! Tout ce qui touche à l'interface passe par des listes fermées : un id
//! inconnu est ignoré (avertissement), un id protégé est refusé (erreur).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    UiLayout,
    UiElements,
    UiBackground,
    TabsRead,
    TabsManage,
    HistoryRead,
    HistoryControl,
    DownloadsRead,
    DownloadsControl,
    SettingsRead,
    Storage,
    Commands,
    Events,
}

impl Permission {
    pub const ALL: [Permission; 13] = [
        Permission::UiLayout,
        Permission::UiElements,
        Permission::UiBackground,
        Permission::TabsRead,
        Permission::TabsManage,
        Permission::HistoryRead,
        Permission::HistoryControl,
        Permission::DownloadsRead,
        Permission::DownloadsControl,
        Permission::SettingsRead,
        Permission::Storage,
        Permission::Commands,
        Permission::Events,
    ];

    pub fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "ui.layout" => Self::UiLayout,
            "ui.elements" => Self::UiElements,
            "ui.background" => Self::UiBackground,
            "tabs.read" => Self::TabsRead,
            "tabs.manage" => Self::TabsManage,
            "history.read" => Self::HistoryRead,
            "history.control" => Self::HistoryControl,
            "downloads.read" => Self::DownloadsRead,
            "downloads.control" => Self::DownloadsControl,
            "settings.read" => Self::SettingsRead,
            "storage" => Self::Storage,
            "commands" => Self::Commands,
            "events" => Self::Events,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::UiLayout => "ui.layout",
            Self::UiElements => "ui.elements",
            Self::UiBackground => "ui.background",
            Self::TabsRead => "tabs.read",
            Self::TabsManage => "tabs.manage",
            Self::HistoryRead => "history.read",
            Self::HistoryControl => "history.control",
            Self::DownloadsRead => "downloads.read",
            Self::DownloadsControl => "downloads.control",
            Self::SettingsRead => "settings.read",
            Self::Storage => "storage",
            Self::Commands => "commands",
            Self::Events => "events",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::UiLayout => "Modifier l'interface existante",
            Self::UiElements => "Ajouter des éléments à l'interface",
            Self::UiBackground => "Changer l'arrière-plan",
            Self::TabsRead => "Lire les onglets",
            Self::TabsManage => "Sélectionner ou fermer des onglets",
            Self::HistoryRead => "Lire l'historique",
            Self::HistoryControl => "Effacer l'historique",
            Self::DownloadsRead => "Lire les téléchargements",
            Self::DownloadsControl => "Annuler un téléchargement ou ouvrir le dossier",
            Self::SettingsRead => "Lire certains réglages",
            Self::Storage => "Conserver ses propres données",
            Self::Commands => "Enregistrer des commandes",
            Self::Events => "Réagir aux événements du navigateur",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::UiLayout => {
                "Masquer, redimensionner, réordonner ou restyler les éléments autorisés (jamais la barre d'adresse ni les réglages de sécurité)."
            }
            Self::UiElements => {
                "Afficher des boutons, textes, images et blocs dans les emplacements prévus par le navigateur."
            }
            Self::UiBackground => {
                "Appliquer une couleur, un dégradé, une image locale ou un carrousel en arrière-plan."
            }
            Self::TabsRead => "Connaître le nombre d'onglets et leurs titres et adresses.",
            Self::TabsManage => {
                "Activer ou fermer un onglet existant (sans naviguer vers une adresse arbitraire)."
            }
            Self::HistoryRead => "Rechercher dans les titres et adresses de l'historique local.",
            Self::HistoryControl => "Effacer tout l'historique de navigation.",
            Self::DownloadsRead => {
                "Voir la liste et la progression des téléchargements de la session (sans les chemins)."
            }
            Self::DownloadsControl => {
                "Annuler un téléchargement ou ouvrir le dossier de téléchargement dans l'Explorateur."
            }
            Self::SettingsRead => {
                "Lire une liste blanche de réglages (thème, interface légère, barre auto, onglets persistants, bloqueur)."
            }
            Self::Storage => "Lire et écrire ses propres données locales (limitées en taille).",
            Self::Commands => "Déclarer et exécuter des commandes de l'extension.",
            Self::Events => "S'abonner aux changements du navigateur et à ses propres boutons.",
        }
    }

    /// Permissions annoncées pour V2 : jamais accordées en V1.
    pub fn is_reserved_v2(id: &str) -> bool {
        matches!(
            id,
            "network"
                | "pages.script"
                | "pages.style"
                | "settings.write"
                | "clipboard"
                | "notifications"
                | "tabs.open"
        )
    }
}

/// Zones qui ne peuvent jamais être ciblées par une extension.
pub const PROTECTED_IDS: &[&str] = &[
    "address",
    "engine",
    "toolbar.capsule-address",
    "address.input",
    "address.engine",
    "address.star",
    "toolbar.address",
    "settings.page",
    "settings.rail",
    "settings.section.permissions",
    "settings.section.extensions",
    "settings.return-defaults",
    "app.settings",
    "protected",
];

pub fn is_protected(id: &str) -> bool {
    id == "protected"
        || id.starts_with("protected.")
        || id.starts_with("core.")
        || id.starts_with("address.")
        || PROTECTED_IDS.contains(&id)
}

pub fn is_valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let len = id.len();
    (2..=64).contains(&len)
        && (first.is_ascii_lowercase() || first.is_ascii_digit())
        && chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

pub fn is_valid_command_id(id: &str) -> bool {
    let len = id.len();
    (1..=64).contains(&len)
        && id
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

pub const BUILTIN_COMMANDS: &[(&str, &str)] = &[
    ("open-home", "Aller à l'accueil"),
    ("open-history", "Ouvrir l'historique"),
    ("open-downloads", "Ouvrir les téléchargements"),
    ("open-settings", "Ouvrir les réglages"),
    ("open-extensions", "Ouvrir Settings → Extensions"),
    ("toggle-theme", "Basculer clair / sombre"),
    ("toggle-tabs", "Afficher ou masquer les onglets"),
    ("toggle-lightweight", "Basculer l'interface légère"),
    ("next-tab", "Onglet suivant"),
    ("previous-tab", "Onglet précédent"),
    ("back", "Page précédente"),
    ("forward", "Page suivante"),
    ("reload", "Actualiser"),
    ("focus-address", "Aller à la barre d'adresse"),
    ("toggle-markdown", "Basculer le rendu Markdown"),
    ("reset-defaults", "Revenir à l'interface par défaut"),
];

pub fn is_builtin_command(id: &str) -> bool {
    BUILTIN_COMMANDS.iter().any(|(name, _)| *name == id)
}

pub fn is_reserved_command(id: &str) -> bool {
    is_builtin_command(id) || id.starts_with("core.") || id.starts_with("protected.")
}

/// Propriétés autorisées pour chaque id existant. Les ids absents ne sont pas
/// personnalisables (les ids protégés sont refusés séparément).
pub fn override_properties(id: &str) -> &'static [&'static str] {
    if let Some(rest) = id.strip_prefix("settings.option.") {
        if SETTINGS_OPTION_KEYS.contains(&rest) {
            return &["visible"];
        }
        return &[];
    }
    match id {
        "toolbar" => &["height", "gap"],
        "toolbar.capsule-nav" | "toolbar.capsule-views" => &["visible", "width", "radius"],
        "toolbar.loading" => &["visible", "color"],
        "nav.back" | "nav.forward" | "nav.reload" | "nav.home" | "nav.tabs-toggle"
        | "toolbar.star" | "toolbar.md" | "toolbar.key" | "app.browser" | "app.history"
        | "app.downloads" => &[
            "visible", "order", "after", "before", "size", "icon", "color",
        ],
        "home.greeting" => &["visible", "text"],
        "home.shortcuts" | "home.recent" => &["visible"],
        "home.shortcut-tile" => &["radius", "size"],
        "home.recent-row" => &["radius"],
        "tabs.panel" => &["visible", "width"],
        "tabs.header" | "tabs.list" | "tabs.add" | "tabs.groups" => &["visible"],
        "tabs.row" => &["height", "radius"],
        "history.title" | "downloads.title" => &["visible", "text"],
        "history.filter"
        | "history.list"
        | "history.clear"
        | "downloads.directory"
        | "downloads.list"
        | "downloads.progress" => &["visible"],
        "history.row" | "downloads.row" => &["height", "radius"],
        "settings.section.general"
        | "settings.section.adblock"
        | "settings.section.appearance"
        | "settings.section.shortcuts"
        | "settings.section.videos"
        | "settings.section.ai"
        | "settings.section.passwords" => &["visible"],
        "media.bar" => &["visible", "radius"],
        "media.play" | "media.progress" | "media.volume" | "media.rate" | "media.fullscreen"
        | "media.close" => &["visible"],
        _ => &[],
    }
}

pub fn is_known_override_id(id: &str) -> bool {
    !override_properties(id).is_empty()
}

pub fn property_allowed(id: &str, prop: &str) -> bool {
    override_properties(id).contains(&prop)
}

pub const SETTINGS_OPTION_KEYS: &[&str] = &[
    "interface-legere",
    "suggestions-adresse",
    "barre-sites",
    "suspendre-pages",
    "onglets-persistants",
    "video-plein-ecran",
    "theme-personnalise",
    "theme-clair-sombre",
    "raccourci-ia",
    "raccourci-recherche",
];

/// Emplacements d'insertion de nœuds ajoutés. Aucun emplacement protégé
/// (barre d'adresse, sections de sécurité) n'est exposé.
pub const ALLOWED_SLOTS: &[&str] = &[
    "toolbar.extra",
    "home.extra",
    "tabs.extra",
    "history.extra",
    "downloads.extra",
    "settings.extra",
];

pub const PROTECTED_SLOTS: &[&str] = &[
    "toolbar.address",
    "toolbar.protected",
    "settings.protected",
    "overlay.protected",
    "overlay.fullscreen",
];

pub fn slot_allowed(slot: &str) -> bool {
    ALLOWED_SLOTS.contains(&slot)
}

pub fn is_protected_slot(slot: &str) -> bool {
    PROTECTED_SLOTS.contains(&slot) || slot.starts_with("protected.")
}

/// Liste blanche de `ctx.settings.get(key)`.
pub const SETTINGS_WHITELIST: &[&str] = &[
    "theme_index",
    "lightweight_ui",
    "dark",
    "hide_on_sites",
    "hide_on_videos",
    "persistent_tabs",
    "adblock_enabled",
];

pub fn settings_key_allowed(key: &str) -> bool {
    SETTINGS_WHITELIST.contains(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_ids_are_never_known_overrides() {
        for id in PROTECTED_IDS {
            assert!(!is_known_override_id(id), "{id}");
            assert!(!override_properties(id).contains(&"visible"), "{id}");
        }
        assert!(is_protected("core.address"));
        assert!(is_protected("settings.section.extensions"));
        assert!(is_protected("settings.section.permissions"));
    }

    #[test]
    fn every_property_is_known() {
        assert!(property_allowed("toolbar", "height"));
        assert!(!property_allowed("toolbar", "visible"));
        assert!(property_allowed("toolbar.star", "visible"));
        assert!(property_allowed(
            "settings.option.interface-legere",
            "visible"
        ));
        assert!(!property_allowed("settings.option.inconnu", "visible"));
        assert!(slot_allowed("home.extra"));
        assert!(!slot_allowed("toolbar.address"));
        assert!(is_protected("address"));
    }

    #[test]
    fn permissions_round_trip_and_reserved_are_refused() {
        for permission in Permission::ALL {
            assert_eq!(Permission::parse(permission.id()), Some(permission));
            assert!(!permission.description().is_empty());
        }
        assert!(Permission::parse("network").is_none());
        assert!(Permission::is_reserved_v2("network"));
        assert!(!Permission::is_reserved_v2("ui.layout"));
    }

    #[test]
    fn ids_are_validated() {
        assert!(is_valid_id("onglets-actifs"));
        assert!(is_valid_id("a.b"));
        assert!(!is_valid_id("A"));
        assert!(!is_valid_id("../evil"));
        assert!(is_valid_command_id("onglets.suivant"));
        assert!(!is_valid_command_id("--flag"));
    }

    #[test]
    fn settings_whitelist_excludes_sensitive_keys() {
        assert!(settings_key_allowed("theme_index"));
        assert!(!settings_key_allowed("ai_endpoint"));
        assert!(!settings_key_allowed("download_directory"));
        assert!(!settings_key_allowed("api_key"));
        assert!(!settings_key_allowed("credentials"));
    }
}
