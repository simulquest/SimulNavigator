//! Profils (sessions) séparés : chaque profil possède son propre dossier de
//! données (cookies/cache WebView2, onglets, historique, préférences,
//! identifiants, réglages IA, bloqueur, extensions).
//!
//! Le profil « Principal » reste à la racine des données applicatives : les
//! fichiers existants ne sont jamais déplacés. Les autres profils vivent dans
//! `profiles\<id>\` sous cette racine. Le registre `profiles.json` ne liste
//! que les profils secondaires et le dernier profil utilisé ; il est absent
//! ou illisible sur les installations antérieures au multi-profil.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const PRINCIPAL_ID: &str = "principal";
pub const MAX_PROFILES: usize = 16;
const REGISTRY_FILE: &str = "profiles.json";
const MAX_NAME_CHARS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RegistryFile {
    #[serde(default)]
    profiles: Vec<Profile>,
    #[serde(default)]
    last_used: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Registry {
    /// Profils secondaires uniquement ; le Principal est implicite et toujours
    /// présenté en tête par `list()`.
    others: Vec<Profile>,
    last_used: String,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            others: Vec::new(),
            last_used: PRINCIPAL_ID.to_string(),
        }
    }
}

impl Registry {
    pub fn principal() -> Profile {
        Profile {
            id: PRINCIPAL_ID.to_string(),
            name: "Principal".to_string(),
        }
    }

    /// Charge le registre depuis la racine. Un fichier absent ou illisible
    /// donne un registre vide (Principal seul) sans rien écraser.
    pub fn load(root: &Path) -> Self {
        let parsed = crate::storage::read_json::<RegistryFile>(&root.join(REGISTRY_FILE))
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut others: Vec<Profile> = Vec::new();
        for profile in parsed.profiles {
            let name = profile.name.trim();
            if profile.id == PRINCIPAL_ID
                || !valid_id(&profile.id)
                || name.is_empty()
                || name.chars().count() > MAX_NAME_CHARS
                || others.iter().any(|existing| existing.id == profile.id)
            {
                continue;
            }
            others.push(Profile {
                id: profile.id,
                name: name.to_string(),
            });
        }
        let mut registry = Self {
            others,
            last_used: PRINCIPAL_ID.to_string(),
        };
        if let Some(last) = parsed.last_used
            && registry.get(&last).is_some()
        {
            registry.last_used = last;
        }
        registry
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        let file = RegistryFile {
            profiles: self.others.clone(),
            last_used: Some(self.last_used.clone()),
        };
        crate::storage::write_json(&root.join(REGISTRY_FILE), &file)
            .map_err(|error| error.to_string())
    }

    pub fn list(&self) -> Vec<Profile> {
        let mut profiles = vec![Self::principal()];
        profiles.extend(self.others.iter().cloned());
        profiles
    }

    pub fn get(&self, id: &str) -> Option<Profile> {
        self.list().into_iter().find(|profile| profile.id == id)
    }

    /// Résout la demande explicite éventuelle (option `--profile` ou variable
    /// d'environnement) contre les identifiants et les noms affichés. Sans
    /// demande, le dernier profil utilisé s'applique. Un profil inconnu
    /// retombe sur le Principal avec un avertissement destiné au statut.
    pub fn resolve(&self, requested: Option<&str>) -> (Profile, Option<String>) {
        let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
            return (
                self.get(&self.last_used).unwrap_or_else(Self::principal),
                None,
            );
        };
        let lowered = requested.to_lowercase();
        let slug = slugify(requested);
        if let Some(profile) = self.list().into_iter().find(|profile| {
            profile.id == lowered || profile.id == slug || profile.name.to_lowercase() == lowered
        }) {
            return (profile, None);
        }
        (
            Self::principal(),
            Some(format!(
                "Profil « {requested} » inconnu : profil Principal utilisé."
            )),
        )
    }

    pub fn mark_last_used(&mut self, id: &str) {
        if self.get(id).is_some() {
            self.last_used = id.to_string();
        }
    }

    /// Crée un profil secondaire et son dossier, puis persiste le registre.
    pub fn create(&mut self, root: &Path, raw_name: &str) -> Result<Profile, String> {
        let name = raw_name.trim();
        if name.is_empty() {
            return Err("Saisissez un nom de profil.".to_string());
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!(
                "Le nom du profil dépasse {MAX_NAME_CHARS} caractères."
            ));
        }
        if name.chars().any(|character| character.is_control()) {
            return Err("Le nom du profil contient des caractères interdits.".to_string());
        }
        if self.list().len() >= MAX_PROFILES {
            return Err(format!(
                "Le nombre maximal de {MAX_PROFILES} profils est atteint."
            ));
        }
        let base = slugify(name);
        let mut id = base.clone();
        let mut suffix = 2;
        while self.get(&id).is_some() {
            id = format!("{base}-{suffix}");
            suffix += 1;
        }
        let profile = Profile {
            id,
            name: name.to_string(),
        };
        fs::create_dir_all(self.dir_for(root, &profile.id))
            .map_err(|error| format!("Création du dossier du profil impossible : {error}"))?;
        self.others.push(profile.clone());
        if let Err(error) = self.save(root) {
            self.others.retain(|existing| existing.id != profile.id);
            return Err(format!("Enregistrement du profil impossible : {error}"));
        }
        Ok(profile)
    }

    /// Supprime un profil secondaire inactif : dossier et entrée du registre.
    /// Le Principal (racine partagée) et le profil actif sont toujours refusés.
    pub fn delete(&mut self, root: &Path, id: &str, active_id: &str) -> Result<Profile, String> {
        if id == PRINCIPAL_ID {
            return Err("Le profil Principal ne peut pas être supprimé.".to_string());
        }
        if id == active_id {
            return Err("Le profil actif ne peut pas être supprimé.".to_string());
        }
        let Some(position) = self.others.iter().position(|profile| profile.id == id) else {
            return Err("Profil inconnu.".to_string());
        };
        let profile = self.others[position].clone();
        let directory = self.dir_for(root, id);
        if directory.exists() {
            fs::remove_dir_all(&directory).map_err(|error| {
                format!("Suppression du dossier du profil impossible : {error}")
            })?;
        }
        self.others.remove(position);
        if self.last_used == id {
            self.last_used = PRINCIPAL_ID.to_string();
        }
        self.save(root)?;
        Ok(profile)
    }

    /// Dossier de données d'un profil. Tout identifiant invalide retombe sur
    /// la racine (Principal) : un chemin ne peut jamais sortir du dossier de
    /// données, même avec une valeur hostile.
    pub fn dir_for(&self, root: &Path, id: &str) -> PathBuf {
        if id == PRINCIPAL_ID || !valid_id(id) {
            return root.to_path_buf();
        }
        root.join("profiles").join(id)
    }
}

/// Nom de profil demandé par `--profile <valeur>` ou `--profile=<valeur>`.
pub fn parse_profile_argument<I>(arguments: I) -> Option<String>
where
    I: IntoIterator<Item = String>,
{
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == "--profile" {
            return arguments.next().filter(|value| !value.is_empty());
        }
        if let Some(value) = argument.strip_prefix("--profile=")
            && !value.is_empty()
        {
            return Some(value.to_string());
        }
    }
    None
}

/// Premier argument libre (URL transmise par Windows), en ignorant les
/// options et la valeur consommée par `--profile`.
pub fn launch_url_argument(arguments: &[String]) -> Option<String> {
    let mut index = 1;
    while index < arguments.len() {
        let argument = &arguments[index];
        if argument == "--profile" {
            index += 2;
            continue;
        }
        if argument.starts_with("--profile=") {
            index += 1;
            continue;
        }
        if !argument.starts_with('-') && !argument.starts_with('/') {
            return Some(argument.clone());
        }
        index += 1;
    }
    None
}

pub fn requested_from_environment() -> Option<String> {
    std::env::var("SIMUL_NAVIGATOR_PROFILE")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Identifiant de dossier sûr : minuscules ASCII, chiffres et tirets.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id.chars().all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
        })
}

/// Slug ASCII stable à partir d'un nom affiché (accents français retirés).
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for character in name.to_lowercase().chars() {
        let mapped: &str = match character {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' | 'ā' => "a",
            'æ' => "ae",
            'ç' => "c",
            'đ' | 'ð' => "d",
            'è' | 'é' | 'ê' | 'ë' | 'ē' => "e",
            'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
            'ł' => "l",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ō' | 'ø' => "o",
            'œ' => "oe",
            'ß' => "ss",
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
            'ý' | 'ÿ' => "y",
            '0'..='9' | 'a'..='z' => {
                slug.push(character);
                continue;
            }
            _ => "-",
        };
        slug.push_str(mapped);
    }
    let mut collapsed = String::new();
    let mut previous_dash = true;
    for character in slug.chars() {
        if character == '-' {
            if !previous_dash {
                collapsed.push('-');
            }
            previous_dash = true;
        } else {
            collapsed.push(character);
            previous_dash = false;
        }
    }
    let trimmed = collapsed.trim_end_matches('-');
    let truncated: String = trimmed.chars().take(40).collect();
    let result = truncated.trim_end_matches('-');
    if result.is_empty() {
        "profil".to_string()
    } else {
        result.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "simulnavigator-profiles-{tag}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn cleanup(root: &Path) {
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn slugify_handles_accents_spaces_and_fallback() {
        assert_eq!(slugify("Travail été"), "travail-ete");
        assert_eq!(slugify("  Perso — 2026 !"), "perso-2026");
        assert_eq!(slugify("Cœur & Âme"), "coeur-ame");
        assert_eq!(slugify("!!!"), "profil");
        assert!(valid_id(&slugify(
            "Un très long nom de profil qui dépasse largement la limite"
        )));
    }

    #[test]
    fn argument_parsing_skips_profile_value_when_looking_for_url() {
        let spaced = vec![
            "SimulNavigator.exe".to_string(),
            "--profile".to_string(),
            "Travail".to_string(),
            "https://example.com".to_string(),
        ];
        assert_eq!(
            parse_profile_argument(spaced.iter().cloned()),
            Some("Travail".to_string())
        );
        assert_eq!(
            launch_url_argument(&spaced),
            Some("https://example.com".to_string())
        );
        let glued = vec![
            "SimulNavigator.exe".to_string(),
            "--profile=Perso".to_string(),
            "--safe-mode".to_string(),
        ];
        assert_eq!(
            parse_profile_argument(glued.iter().cloned()),
            Some("Perso".to_string())
        );
        assert_eq!(launch_url_argument(&glued), None);
        assert_eq!(
            parse_profile_argument(vec!["app.exe".to_string()].into_iter()),
            None
        );
    }

    #[test]
    fn principal_is_implicit_and_unknown_registry_falls_back() {
        let root = temp_root("principal");
        let registry = Registry::load(&root);
        assert_eq!(registry.list(), vec![Registry::principal()]);
        assert_eq!(registry.dir_for(&root, PRINCIPAL_ID), root);
        assert_eq!(registry.dir_for(&root, "../evil"), root);
        assert_eq!(registry.dir_for(&root, "a/b"), root);
        fs::write(root.join(REGISTRY_FILE), "document invalide").unwrap();
        let registry = Registry::load(&root);
        assert_eq!(registry.list(), vec![Registry::principal()]);
        cleanup(&root);
    }

    #[test]
    fn create_resolve_and_persist_profiles() {
        let root = temp_root("create");
        let mut registry = Registry::load(&root);
        let travail = registry.create(&root, "Travail").unwrap();
        assert_eq!(travail.id, "travail");
        assert!(registry.dir_for(&root, "travail").is_dir());
        let homonyme = registry.create(&root, "Travail").unwrap();
        assert_eq!(homonyme.id, "travail-2");
        assert_eq!(
            registry.create(&root, "   ").unwrap_err(),
            "Saisissez un nom de profil."
        );
        registry.mark_last_used("travail");
        registry.save(&root).unwrap();

        let reloaded = Registry::load(&root);
        assert_eq!(reloaded.list().len(), 3);
        // Sans demande explicite : dernier profil utilisé.
        let (profile, warning) = reloaded.resolve(None);
        assert_eq!(profile.id, "travail");
        assert_eq!(warning, None);
        // La demande explicite (nom affiché ou identifiant) prime.
        let (profile, _) = reloaded.resolve(Some("TRAVAIL-2"));
        assert_eq!(profile.id, "travail-2");
        let (profile, _) = reloaded.resolve(Some("travail"));
        assert_eq!(profile.id, "travail");
        // Inconnu : Principal + avertissement.
        let (profile, warning) = reloaded.resolve(Some("Inexistant"));
        assert_eq!(profile.id, PRINCIPAL_ID);
        assert!(warning.unwrap().contains("Inexistant"));
        cleanup(&root);
    }

    #[test]
    fn delete_refuses_principal_active_and_unknown() {
        let root = temp_root("delete");
        let mut registry = Registry::load(&root);
        let perso = registry.create(&root, "Perso").unwrap();
        assert!(
            registry
                .delete(&root, PRINCIPAL_ID, PRINCIPAL_ID)
                .unwrap_err()
                .contains("Principal")
        );
        assert!(
            registry
                .delete(&root, &perso.id, &perso.id)
                .unwrap_err()
                .contains("actif")
        );
        assert!(
            registry
                .delete(&root, "inconnu", PRINCIPAL_ID)
                .unwrap_err()
                .contains("inconnu")
        );
        let removed = registry.delete(&root, &perso.id, PRINCIPAL_ID).unwrap();
        assert_eq!(removed.id, perso.id);
        assert!(!registry.dir_for(&root, &perso.id).exists());
        assert_eq!(Registry::load(&root).list(), vec![Registry::principal()]);
        cleanup(&root);
    }

    #[test]
    fn profile_cap_is_enforced() {
        let root = temp_root("cap");
        let mut registry = Registry::load(&root);
        for index in 0..(MAX_PROFILES - 1) {
            registry.create(&root, &format!("Profil {index}")).unwrap();
        }
        assert!(
            registry
                .create(&root, "De trop")
                .unwrap_err()
                .contains("maximal")
        );
        cleanup(&root);
    }
}
