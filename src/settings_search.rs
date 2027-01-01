//! Index de recherche des réglages : associe chaque paramètre à sa section
//! et à sa cible dans l'interface, pour la barre de recherche des Settings.

pub struct SettingTarget {
    pub key: &'static str,
    pub label: &'static str,
    pub section: i32,
    pub section_name: &'static str,
    pub keywords: &'static str,
}

pub const TARGETS: &[SettingTarget] = &[
    // 0 — Général
    SettingTarget {
        key: "pause-historique",
        label: "Mettre l'historique en pause",
        section: 0,
        section_name: "Général",
        keywords: "historique pause enregistrer pages navigation",
    },
    SettingTarget {
        key: "barre-sites",
        label: "Masquer automatiquement la barre sur les sites",
        section: 0,
        section_name: "Général",
        keywords: "barre sites masquer automatique navigation",
    },
    SettingTarget {
        key: "suggestions-adresse",
        label: "Afficher les suggestions sous la barre d'adresse",
        section: 0,
        section_name: "Général",
        keywords: "suggestions adresse recherche propositions",
    },
    SettingTarget {
        key: "suspendre-pages",
        label: "Suspendre les pages cachées après 10 secondes",
        section: 0,
        section_name: "Général",
        keywords: "suspendre pages cachees attendre secondes",
    },
    SettingTarget {
        key: "onglets-persistants",
        label: "Onglets persistants (garder les pages en mémoire)",
        section: 0,
        section_name: "Général",
        keywords: "onglets persistants memoire garder pages conservees veille endormir",
    },
    SettingTarget {
        key: "navigateur-defaut",
        label: "Définir SimulNavigator par défaut",
        section: 0,
        section_name: "Général",
        keywords: "navigateur defaut par defaut ouvrir avec windows",
    },
    SettingTarget {
        key: "profils",
        label: "Profils & sessions (multi-session)",
        section: 0,
        section_name: "Général",
        keywords: "profil profils session sessions multi-session compte basculer nouveau profil cookies separes",
    },
    SettingTarget {
        key: "mises-a-jour",
        label: "Vérifier les mises à jour",
        section: 0,
        section_name: "Général",
        keywords: "mise a jour mise a niveau update telecharger version github redemarrer",
    },
    // 1 — Bloqueur
    SettingTarget {
        key: "bloqueur",
        label: "Bloqueur de publicités",
        section: 1,
        section_name: "Bloqueur",
        keywords: "bloqueur publicites activer desactiver adblock pubs",
    },
    SettingTarget {
        key: "bloqueur-renforce",
        label: "Mode renforcé du bloqueur",
        section: 1,
        section_name: "Bloqueur",
        keywords: "renforce agressif adblock bloqueur",
    },
    SettingTarget {
        key: "bloqueur-site",
        label: "Bloqueur pour le site actuel",
        section: 1,
        section_name: "Bloqueur",
        keywords: "site actuel adblock exception reactiver",
    },
    SettingTarget {
        key: "bloqueur-element",
        label: "Masquer un élément de la page",
        section: 1,
        section_name: "Bloqueur",
        keywords: "element masquer picker choisir cliquer",
    },
    SettingTarget {
        key: "bloqueur-listes",
        label: "Listes personnalisées du bloqueur",
        section: 1,
        section_name: "Bloqueur",
        keywords: "listes personnalisees url regles filtres",
    },
    SettingTarget {
        key: "bloqueur-liste-maj",
        label: "Mettre à jour les listes maintenant",
        section: 1,
        section_name: "Bloqueur",
        keywords: "listes mettre a jour rafraichir telecharger",
    },
    // 2 — Autorisations
    SettingTarget {
        key: "micro-switch",
        label: "Autoriser le microphone",
        section: 2,
        section_name: "Autorisations",
        keywords: "microphone micro audio voix",
    },
    SettingTarget {
        key: "camera-switch",
        label: "Autoriser la caméra",
        section: 2,
        section_name: "Autorisations",
        keywords: "camera webcam video",
    },
    SettingTarget {
        key: "capture-switch",
        label: "Autoriser la capture d'écran",
        section: 2,
        section_name: "Autorisations",
        keywords: "capture ecran partage fenetre display",
    },
    SettingTarget {
        key: "micro-camera-bouton",
        label: "Autoriser le micro et la caméra",
        section: 2,
        section_name: "Autorisations",
        keywords: "autoriser microphone camera bouton micro webcam",
    },
    SettingTarget {
        key: "privacy-micro",
        label: "Paramètres Windows — microphone",
        section: 2,
        section_name: "Autorisations",
        keywords: "windows confidentialite microphone micro parametres",
    },
    SettingTarget {
        key: "privacy-camera",
        label: "Paramètres Windows — caméra",
        section: 2,
        section_name: "Autorisations",
        keywords: "windows confidentialite camera webcam parametres",
    },
    // 3 — Apparence
    SettingTarget {
        key: "interface-legere",
        label: "Interface légère (moins d'effets et d'animations)",
        section: 3,
        section_name: "Apparence",
        keywords: "interface legere moins effets animations fluidite ombres halos",
    },
    SettingTarget {
        key: "theme-couleur",
        label: "Thème de couleur",
        section: 3,
        section_name: "Apparence",
        keywords: "theme couleur palette menthe foret ocean nebulose ambre corail",
    },
    SettingTarget {
        key: "theme-personnalise",
        label: "Thème personnalisé",
        section: 3,
        section_name: "Apparence",
        keywords: "theme personnalise fichier json charger palette propre",
    },
    SettingTarget {
        key: "theme-clair-sombre",
        label: "Activer le thème clair ou sombre",
        section: 3,
        section_name: "Apparence",
        keywords: "clair sombre theme basculer mode nuit jour",
    },
    // 4 — Raccourcis
    SettingTarget {
        key: "raccourci-ia-switch",
        label: "Ouvrir l'IA avec le texte sélectionné",
        section: 4,
        section_name: "Raccourcis",
        keywords: "raccourci ia assistant texte selectionne ctrl touche",
    },
    SettingTarget {
        key: "raccourci-ia-touche",
        label: "Lettre du raccourci IA",
        section: 4,
        section_name: "Raccourcis",
        keywords: "raccourci ia lettre ctrl touche clavier",
    },
    SettingTarget {
        key: "raccourci-recherche-switch",
        label: "Activer la recherche dans la page",
        section: 4,
        section_name: "Raccourcis",
        keywords: "recherche page raccourci ctrl f trouver",
    },
    SettingTarget {
        key: "raccourci-recherche-touche",
        label: "Lettre du raccourci recherche",
        section: 4,
        section_name: "Raccourcis",
        keywords: "recherche lettre raccourci ctrl touche",
    },
    SettingTarget {
        key: "raccourci-sessions-switch",
        label: "Ouvrir les sessions (profils)",
        section: 4,
        section_name: "Raccourcis",
        keywords: "sessions profils dialogue modal raccourci ctrl b liste creer supprimer",
    },
    SettingTarget {
        key: "raccourci-sessions-touche",
        label: "Lettre du raccourci sessions",
        section: 4,
        section_name: "Raccourcis",
        keywords: "sessions profils lettre raccourci ctrl touche clavier b",
    },
    SettingTarget {
        key: "navigation-ctrl",
        label: "Ctrl + ← / → : page précédente / suivante",
        section: 4,
        section_name: "Raccourcis",
        keywords: "ctrl fleches navigation precedente suivante retour avance",
    },
    SettingTarget {
        key: "navigation-alt",
        label: "Alt + ← / → : page précédente / suivante",
        section: 4,
        section_name: "Raccourcis",
        keywords: "alt fleches navigation precedente suivante retour avance",
    },
    // 5 — Vidéos
    SettingTarget {
        key: "video-plein-ecran",
        label: "Masquer automatiquement la barre en plein écran (vidéo)",
        section: 5,
        section_name: "Vidéos",
        keywords: "video plein ecran masquer barre videos fullscreen",
    },
    // 6 — Intégration IA
    SettingTarget {
        key: "ia-endpoint",
        label: "Endpoint IA",
        section: 6,
        section_name: "Intégration IA",
        keywords: "endpoint ia api url service adresse",
    },
    SettingTarget {
        key: "ia-modele",
        label: "Modèle IA",
        section: 6,
        section_name: "Intégration IA",
        keywords: "modele ia model nom service",
    },
    SettingTarget {
        key: "ia-cle",
        label: "Clé API IA",
        section: 6,
        section_name: "Intégration IA",
        keywords: "cle api key ia secret jeton",
    },
    SettingTarget {
        key: "ia-enregistrer",
        label: "Enregistrer les paramètres IA",
        section: 6,
        section_name: "Intégration IA",
        keywords: "enregistrer parametres ia sauvegarder",
    },
    // 8 — Extensions
    SettingTarget {
        key: "extensions",
        label: "Extensions et personnalisation",
        section: 8,
        section_name: "Extensions",
        keywords: "extensions personnalisation thème interface importer activer désactiver permissions",
    },
    SettingTarget {
        key: "extensions-importer",
        label: "Importer une extension (dossier ou archive ZIP)",
        section: 8,
        section_name: "Extensions",
        keywords: "importer extension dossier archive zip installer ajouter",
    },
    SettingTarget {
        key: "extensions-defaut",
        label: "Revenir à l'interface par défaut",
        section: 8,
        section_name: "Extensions",
        keywords: "revenir interface defaut desactiver extensions reinitialiser reinitialiser permissions",
    },
    // 7 — Mots de passe
    SettingTarget {
        key: "coffre-site",
        label: "Site de l'identifiant",
        section: 7,
        section_name: "Mots de passe",
        keywords: "mots de passe identifiant site coffre origin url",
    },
    SettingTarget {
        key: "coffre-identifiant",
        label: "Identifiant du coffre",
        section: 7,
        section_name: "Mots de passe",
        keywords: "identifiant coffre username compte",
    },
    SettingTarget {
        key: "coffre-motdepasse",
        label: "Mot de passe du coffre",
        section: 7,
        section_name: "Mots de passe",
        keywords: "mot de passe coffre password secret",
    },
    SettingTarget {
        key: "coffre-import",
        label: "Importer des mots de passe depuis un CSV",
        section: 7,
        section_name: "Mots de passe",
        keywords: "importer csv edge chrome mots de passe fichier",
    },
];

fn fold_char(ch: char, out: &mut String) {
    match ch {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => out.push('a'),
        'è' | 'é' | 'ê' | 'ë' => out.push('e'),
        'ì' | 'í' | 'î' | 'ï' => out.push('i'),
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' => out.push('o'),
        'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
        'ý' | 'ÿ' => out.push('y'),
        'ç' => out.push('c'),
        'ñ' => out.push('n'),
        'œ' => out.push_str("oe"),
        'æ' => out.push_str("ae"),
        '’' | '‘' | '`' => out.push('\''),
        '-' | '_' => out.push(' '),
        other => out.push(other),
    }
}

pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        for lower in ch.to_lowercase() {
            fold_char(lower, &mut out);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Recherche ordonnée : le libellé qui commence par la requête d'abord, puis
/// celui qui la contient, puis les mots-clés. Tous les mots de la requête
/// doivent être présents quelque part dans la cible.
pub fn search(query: &str) -> Vec<&'static SettingTarget> {
    let query = normalize(query);
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split(' ').collect();
    let mut scored: Vec<(u8, &'static SettingTarget)> = TARGETS
        .iter()
        .filter_map(|target| {
            let label = normalize(target.label);
            let haystack = format!(
                "{} {} {}",
                label,
                normalize(target.section_name),
                normalize(target.keywords)
            );
            if !words.iter().all(|word| haystack.contains(word)) {
                return None;
            }
            let score = if label.starts_with(&query) {
                0
            } else if label.contains(&query) {
                1
            } else if words.iter().all(|word| label.contains(word)) {
                2
            } else {
                3
            };
            Some((score, target))
        })
        .collect();
    scored.sort_by_key(|(score, target)| (*score, target.label));
    scored.truncate(8);
    scored.into_iter().map(|(_, target)| target).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_is_accent_and_case_insensitive() {
        let results = search("interface légère");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].key, "interface-legere");
        assert_eq!(results[0].section, 3);
        let results = search("INTERFACE LEGERE");
        assert_eq!(results.first().map(|t| t.key), Some("interface-legere"));
    }

    #[test]
    fn video_query_lists_every_video_related_setting() {
        let keys: Vec<&str> = search("vidéo").iter().map(|t| t.key).collect();
        assert!(keys.contains(&"video-plein-ecran"), "{keys:?}");
        assert!(keys.contains(&"camera-switch"), "{keys:?}");
    }

    #[test]
    fn empty_and_unknown_queries_return_nothing() {
        assert!(search("").is_empty());
        assert!(search("   ").is_empty());
        assert!(search("paramètre inexistant xyz").is_empty());
    }

    #[test]
    fn update_query_finds_update_setting() {
        for query in ["mise à jour", "mise a jour", "mises à jour", "update"] {
            let keys: Vec<&str> = search(query).iter().map(|t| t.key).collect();
            assert!(keys.contains(&"mises-a-jour"), "{query}: {keys:?}");
        }
    }

    #[test]
    fn every_target_points_to_a_known_section() {
        for target in TARGETS {
            assert!((0..=8).contains(&target.section), "{}", target.key);
            assert!(!target.label.is_empty() && !target.key.is_empty());
        }
    }
}
