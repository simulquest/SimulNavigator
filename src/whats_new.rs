//! Onglet « Nouveautés » affiché après l'installation d'une mise à jour.
//!
//! Les notes de la release sont enregistrées au moment de l'installation, puis
//! relues au démarrage suivant. Le journal `CHANGELOG.md` sert de secours hors
//! ligne (mise à jour manuelle ou notes distantes absentes). La page est un
//! document interne `simulnavigator://nouveautes`, sans script ni ressource
//! distante, rendu à partir du Markdown assaini de `markdown.rs`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::{markdown, updater};

/// Adresse interne de l'onglet présentant les nouveautés de la version installée.
pub const PAGE_URL: &str = "simulnavigator://nouveautes";
pub const PAGE_TITLE: &str = "Nouveautés";

const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const PENDING_FILE: &str = "whats-new.json";
const LAST_VERSION_FILE: &str = "last-version.txt";
const RELEASES_PAGE: &str = "https://github.com/simulquest/SimulNavigator/releases";

const PAGE_CSS: &str = r#"
:root { color-scheme: light dark; font-family: "Segoe UI", system-ui, sans-serif; --bg: #eef8f1; --fg: #161b2e; --muted: #535c62; --accent: #0b7a4b; --accent-soft: #0b7a4b1a; --halo-1: #9fe3bc; --halo-2: #d3ec9f; --border: #1b234026; --card: #ffffffd9; --chip: #ffffffc4; --chip-hover: #ffffff; --code-bg: #eef2f6; }
@media (prefers-color-scheme: dark) {
  :root { --bg: #0e2416; --fg: #eefaf2; --muted: #a9c2b2; --accent: #8dffb5; --accent-soft: #8dffb526; --halo-1: #1f9d55; --halo-2: #9acd32; --border: #ffffff22; --card: #10291ad9; --chip: #ffffff17; --chip-hover: #ffffff2a; --code-bg: #ffffff12; }
}
* { box-sizing: border-box; }
html { background: var(--bg); }
body { margin: 0; min-height: 100vh; background: radial-gradient(ellipse at 92% 8%, var(--halo-1) 0, transparent 52%), radial-gradient(ellipse at 4% 96%, var(--halo-2) 0, transparent 50%), var(--bg); color: var(--fg); }
main { max-width: 900px; margin: 0 auto; padding: 48px 28px 64px; }
.hero, .notes { border: 1px solid var(--border); border-radius: 24px; background: var(--card); box-shadow: 0 24px 60px #00000012; }
.hero { padding: 34px 36px 30px; }
.badge { display: inline-flex; align-items: center; gap: 8px; padding: 7px 12px; border-radius: 999px; background: var(--accent-soft); color: var(--accent); font-size: 11px; font-weight: 700; letter-spacing: 2.4px; text-transform: uppercase; }
.badge::before { content: ""; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); }
h1 { margin: 18px 0 10px; font-size: clamp(30px, 5vw, 44px); font-weight: 650; line-height: 1.1; letter-spacing: -1.4px; }
h1 span { color: var(--accent); }
.lead { margin: 0; max-width: 640px; color: var(--muted); font-size: 15px; line-height: 1.7; }
.notes { margin-top: 22px; padding: 12px 36px 20px; overflow-wrap: break-word; }
.notes > :first-child { margin-top: 20px; }
.notes h1, .notes h2, .notes h3, .notes h4 { line-height: 1.25; font-weight: 650; }
.notes h1 { margin: 26px 0 12px; padding-bottom: 0.3em; border-bottom: 1px solid var(--border); font-size: 1.7em; }
.notes h2 { margin: 28px 0 12px; padding-bottom: 0.25em; border-bottom: 1px solid var(--border); font-size: 1.4em; }
.notes h3 { display: flex; align-items: center; gap: 12px; margin: 28px 0 12px; font-size: 18px; letter-spacing: -0.2px; }
.notes h3::before { content: ""; flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 0 5px var(--accent-soft); }
.notes h4 { margin: 22px 0 10px; font-size: 1.05em; }
.notes p, .notes ul, .notes ol, .notes blockquote, .notes pre, .notes table { margin: 0 0 1em; }
.notes ul, .notes ol { padding-left: 22px; }
.notes li { margin: 8px 0; padding-left: 4px; line-height: 1.7; }
.notes li::marker { color: var(--accent); }
.notes li + li { margin-top: 8px; }
.notes strong { font-weight: 650; }
.notes a { color: var(--accent); text-underline-offset: 2px; }
.notes code { padding: 0.15em 0.38em; border-radius: 5px; background: var(--code-bg); font-family: "Cascadia Code", Consolas, monospace; font-size: 0.92em; }
.notes pre { padding: 12px 14px; border-radius: 10px; background: var(--code-bg); overflow: auto; }
.notes pre code { padding: 0; background: transparent; }
.notes blockquote { margin-left: 0; padding: 0.2em 1em; border-left: 4px solid var(--accent); color: var(--muted); }
.notes table { display: block; max-width: 100%; overflow-x: auto; border-collapse: collapse; }
.notes th, .notes td { padding: 6px 11px; border: 1px solid var(--border); }
.notes th { background: var(--code-bg); }
.notes img { max-width: 100%; height: auto; border-radius: 6px; }
.notes hr { margin: 2em 0; border: 0; border-top: 1px solid var(--border); }
.notes li:has(> input[type="checkbox"]) { list-style: none; }
.notes li > input[type="checkbox"] { margin: 0 6px 0 -1.35em; }
footer { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 14px; margin-top: 24px; color: var(--muted); font-size: 12px; line-height: 1.6; }
.release-link { display: inline-flex; align-items: center; gap: 8px; padding: 11px 16px; border: 1px solid var(--border); border-radius: 999px; background: var(--chip); color: var(--fg); font-size: 13px; font-weight: 600; text-decoration: none; transition: background-color .14s ease-out, border-color .14s ease-out, color .14s ease-out; }
.release-link:hover { border-color: var(--accent); background: var(--chip-hover); color: var(--accent); }
a:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
@media (max-width: 640px) {
  main { padding: 24px 16px 40px; }
  .hero, .notes { border-radius: 20px; }
  .hero { padding: 26px 22px 24px; }
  .notes { padding: 8px 22px 16px; }
}
"#;

/// Notes d'une release, prêtes à être enregistrées puis affichées.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseNotes {
    pub version: String,
    pub notes: String,
    pub release_url: String,
}

impl ReleaseNotes {
    /// Construit les notes d'une mise à jour : le texte de la release GitHub est
    /// prioritaire, le journal local sert de secours, puis un texte générique.
    pub fn from_update(version: &str, remote_notes: &str, release_url: &str) -> Self {
        let version = normalize_version(version);
        let remote = feature_notes(remote_notes);
        let notes = if remote.is_empty() {
            builtin_notes(&version)
                .map(feature_notes)
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| default_notes(&version))
        } else {
            remote
        };
        Self {
            release_url: safe_release_url(release_url, &version),
            version,
            notes,
        }
    }

    /// Notes locales de la version courante (journal `CHANGELOG.md`).
    pub fn builtin(version: &str) -> Self {
        let version = normalize_version(version);
        let notes = builtin_notes(&version)
            .map(feature_notes)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| default_notes(&version));
        Self {
            release_url: release_tag_url(&version),
            version,
            notes,
        }
    }
}

/// Document HTML prêt à être chargé dans une WebView2.
#[derive(Clone, Debug)]
pub struct Page {
    pub html: String,
    data_url: String,
    title: String,
}

impl Page {
    pub fn from_notes(release: &ReleaseNotes) -> Self {
        let html = document(&release.version, &release.notes, &release.release_url);
        let data_url = format!(
            "data:text/html;charset=utf-8;base64,{}",
            STANDARD.encode(&html)
        );
        let title = format!("{} — SimulNavigator {}", PAGE_TITLE, release.version);
        Self {
            html,
            data_url,
            title,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// Vrai si l'URI rapportée par WebView2 correspond exactement à ce document.
    pub fn matches_document(&self, uri: &str) -> bool {
        uri == self.data_url
    }
}

pub fn normalize_version(version: &str) -> String {
    version
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string()
}

fn release_tag_url(version: &str) -> String {
    format!("{RELEASES_PAGE}/tag/v{version}")
}

fn safe_release_url(candidate: &str, version: &str) -> String {
    let fallback = release_tag_url(version);
    let Ok(url) = Url::parse(candidate.trim()) else {
        return fallback;
    };
    let trusted_host = url
        .host_str()
        .is_some_and(|host| host.eq_ignore_ascii_case("github.com"));
    if url.scheme() == "https"
        && trusted_host
        && url
            .path()
            .starts_with("/simulquest/SimulNavigator/releases/")
    {
        url.to_string()
    } else {
        fallback
    }
}

fn default_notes(version: &str) -> String {
    format!(
        "### Mise à jour installée\n\nSimulNavigator a été mis à jour vers la version **{version}**.\n\nRetrouvez le détail des changements sur la [page de la release]({}).",
        release_tag_url(version)
    )
}

/// Extrait la section `## <version>` du journal local.
fn builtin_notes(version: &str) -> Option<&'static str> {
    let mut start = None;
    let mut offset = 0usize;
    for line in CHANGELOG.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some(heading) = trimmed.strip_prefix("## ") {
            if let Some(section_start) = start {
                return Some(CHANGELOG[section_start..offset].trim());
            }
            let token = heading.split_whitespace().next().unwrap_or_default();
            let token = token.trim_matches(['[', ']']);
            if normalize_version(token) == version {
                start = Some(offset + line.len());
            }
        }
        offset += line.len();
    }
    start.map(|section_start| CHANGELOG[section_start..].trim())
}

fn is_installation_heading(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.contains("installation")
        || lower.contains("téléchargement")
        || lower.contains("telechargement")
}

fn is_installation_noise(line: &str) -> bool {
    let lower = line.to_lowercase();
    lower.starts_with("sha-256")
        || lower.starts_with("[plan et contrôles")
        || lower.starts_with("téléchargez **simulnavigator.exe**")
}

/// Retire les sections d'installation et les empreintes de la release : sur une
/// application déjà mise à jour, seules les nouveautés et corrections comptent.
fn feature_notes(notes: &str) -> String {
    let mut kept = String::new();
    let mut skipping_level: Option<usize> = None;
    for line in notes.lines() {
        let trimmed = line.trim();
        let heading_level = trimmed
            .chars()
            .take_while(|character| *character == '#')
            .count();
        let is_heading = heading_level > 0
            && heading_level <= 6
            && trimmed.as_bytes().get(heading_level) == Some(&b' ');
        if let Some(level) = skipping_level {
            if is_heading && heading_level <= level {
                skipping_level = None;
            } else {
                continue;
            }
        }
        if is_heading {
            let title = trimmed[heading_level..].trim().trim_end_matches('#').trim();
            if is_installation_heading(title) {
                skipping_level = Some(heading_level);
                continue;
            }
        } else if is_installation_noise(trimmed) {
            continue;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    let filtered = kept.trim();
    if filtered.is_empty() {
        notes.trim().to_string()
    } else {
        filtered.to_string()
    }
}

/// Document complet de l'onglet « Nouveautés ».
pub fn document(version: &str, notes: &str, release_url: &str) -> String {
    let version = markdown::escape_html(&normalize_version(version));
    let release_url = markdown::escape_html(release_url);
    let body = markdown::render_fragment(notes);
    format!(
        "<!doctype html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'\">\n<title>Nouveautés — SimulNavigator {version}</title>\n<style>{PAGE_CSS}</style>\n</head>\n<body>\n<main>\n<header class=\"hero\">\n<div class=\"badge\">Mise à jour installée</div>\n<h1>Nouveautés de la version <span>{version}</span></h1>\n<p class=\"lead\">SimulNavigator vient d’être mis à jour. Voici les fonctionnalités ajoutées et les corrections apportées par cette version.</p>\n</header>\n<article class=\"notes\">\n{body}</article>\n<footer>\n<a class=\"release-link\" href=\"{release_url}\">Voir la release complète sur GitHub ↗</a>\n<span>Vous pouvez fermer cet onglet et continuer à naviguer.</span>\n</footer>\n</main>\n</body>\n</html>"
    )
}

fn pending_path(data_dir: &Path) -> PathBuf {
    data_dir.join(PENDING_FILE)
}

fn last_version_path(data_dir: &Path) -> PathBuf {
    data_dir.join(LAST_VERSION_FILE)
}

/// Enregistre les notes de la version qui va être installée. L'écriture passe
/// par un fichier temporaire pour ne jamais laisser un JSON tronqué.
pub fn save_pending(data_dir: &Path, release: &ReleaseNotes) -> Result<(), String> {
    fs::create_dir_all(data_dir)
        .map_err(|error| format!("Dossier de données inaccessible : {error}"))?;
    let path = pending_path(data_dir);
    let temporary = data_dir.join(format!("{PENDING_FILE}.tmp"));
    let content = serde_json::to_vec_pretty(release)
        .map_err(|error| format!("Notes de version illisibles : {error}"))?;
    fs::write(&temporary, content)
        .map_err(|error| format!("Enregistrement des nouveautés impossible : {error}"))?;
    // Windows refuse de renommer vers un fichier existant : retirer l'ancien
    // marqueur (par exemple une installation précédente interrompue).
    let _ = fs::remove_file(&path);
    fs::rename(&temporary, &path)
        .map_err(|error| format!("Enregistrement des nouveautés impossible : {error}"))
}

fn read_pending(data_dir: &Path) -> Option<ReleaseNotes> {
    let bytes = fs::read(pending_path(data_dir)).ok()?;
    serde_json::from_slice::<ReleaseNotes>(&bytes).ok()
}

fn remove_pending(data_dir: &Path) {
    let _ = fs::remove_file(pending_path(data_dir));
}

fn read_last_version(data_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(last_version_path(data_dir)).ok()?;
    let version = normalize_version(&text);
    (!version.is_empty()).then_some(version)
}

fn write_last_version(data_dir: &Path, version: &str) {
    if fs::create_dir_all(data_dir).is_ok() {
        let _ = fs::write(last_version_path(data_dir), version);
    }
}

/// Fichiers ou dossiers créés par les versions antérieures à l'onglet
/// « Nouveautés » : leur présence sans `last-version.txt` signale une mise à
/// jour depuis une version qui ne mémorisait pas encore la dernière version
/// lancée (par exemple 0.4.4 → 0.4.5).
const PROFILE_MARKERS: &[&str] = &[
    "tabs.json",
    "preferences.json",
    "history.json",
    "credentials.json",
    "ai-settings.json",
    "ai-key.json",
    "adblock",
    "favicons",
    ".simulnavigator-migrated",
];

fn has_existing_profile(data_dir: &Path) -> bool {
    PROFILE_MARKERS
        .iter()
        .any(|name| data_dir.join(name).exists())
}

/// À appeler une fois au démarrage : retourne les nouveautés à présenter dans un
/// nouvel onglet, puis mémorise la version courante pour ne pas les répéter au
/// lancement suivant.
///
/// - un marqueur laissé par l'installateur pour la version courante est consommé ;
/// - sinon, une version strictement plus récente que la dernière lancée affiche
///   les notes locales du journal ;
/// - sans `last-version.txt`, un profil déjà utilisé par une version antérieure
///   est traité comme une mise à jour (premier lancement après 0.4.4 → 0.4.5) ;
/// - un marqueur visant une version encore plus récente est conservé (installation
///   interrompue), un marqueur obsolète est supprimé.
pub fn startup_release(data_dir: &Path, current: &str) -> Option<ReleaseNotes> {
    let current = normalize_version(current);
    let pending = read_pending(data_dir);
    let last = read_last_version(data_dir);
    let upgraded = match last.as_deref() {
        Some(previous) => updater::is_newer(&current, previous),
        None => has_existing_profile(data_dir),
    };
    write_last_version(data_dir, &current);

    if let Some(release) = pending {
        if normalize_version(&release.version) == current {
            remove_pending(data_dir);
            return Some(ReleaseNotes::from_update(
                &current,
                &release.notes,
                &release.release_url,
            ));
        }
        if !updater::is_newer(&release.version, &current) {
            remove_pending(data_dir);
        }
    }
    upgraded.then(|| ReleaseNotes::builtin(&current))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "simulnavigator-whats-new-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn changelog_section_matches_the_current_version() {
        let version = updater::current_version();
        let notes = builtin_notes(version).expect("section du journal pour la version courante");
        assert!(notes.contains("Nouveautés"));
        assert!(!notes.contains("## 0.4.4"));
        assert!(builtin_notes("0.0.0-introuvable").is_none());
    }

    #[test]
    fn feature_notes_remove_installation_details_and_keep_features() {
        let notes = "### Nouveautés\n- **Onglet Nouveautés** : ouvre la page.\n\n### Installation\nTéléchargez **SimulNavigator.exe**.\n\nSHA-256 : `abc`\n\n[Plan et contrôles réalisés](https://example.com)\n";
        let filtered = feature_notes(notes);
        assert!(filtered.contains("Onglet Nouveautés"));
        assert!(!filtered.contains("Installation"));
        assert!(!filtered.contains("Téléchargez"));
        assert!(!filtered.contains("SHA-256"));
        assert!(!filtered.contains("Plan et contrôles"));
    }

    #[test]
    fn pending_notes_are_consumed_once_for_the_installed_version() {
        let dir = temp_dir("pending");
        let release = ReleaseNotes::from_update(
            "0.9.0",
            "### Nouveautés\n- **Fonction test** : elle marche.",
            "https://github.com/simulquest/SimulNavigator/releases/tag/v0.9.0",
        );
        save_pending(&dir, &release).unwrap();
        // Un second enregistrement remplace proprement un marqueur existant.
        save_pending(&dir, &release).unwrap();
        // Une version encore plus ancienne conserve le marqueur pour plus tard.
        assert!(startup_release(&dir, "0.8.0").is_none());
        assert!(pending_path(&dir).exists());
        let shown = startup_release(&dir, "0.9.0").expect("nouveautés affichées");
        assert_eq!(shown.version, "0.9.0");
        assert!(shown.notes.contains("Fonction test"));
        assert!(!pending_path(&dir).exists());
        // Deuxième lancement : plus rien à afficher.
        assert!(startup_release(&dir, "0.9.0").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn manual_update_uses_local_changelog_once() {
        let dir = temp_dir("manual");
        assert!(startup_release(&dir, "0.4.3").is_none());
        let shown = startup_release(&dir, "0.4.4").expect("mise à jour détectée");
        assert_eq!(shown.version, "0.4.4");
        assert!(shown.notes.contains("Mise à jour automatique"));
        assert!(startup_release(&dir, "0.4.4").is_none());
        // Une version antérieure ne déclenche rien et remet le curseur à jour.
        assert!(startup_release(&dir, "0.4.2").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_profile_without_last_version_shows_notes_once() {
        // Parcours 0.4.4 → 0.4.5 : la 0.4.4 n'écrivait ni marqueur ni dernière
        // version, mais son profil (tabs.json, préférences…) existe déjà.
        let dir = temp_dir("legacy");
        fs::write(dir.join("tabs.json"), "{}").unwrap();
        let shown = startup_release(&dir, "0.4.5").expect("mise à jour détectée");
        assert_eq!(shown.version, "0.4.5");
        assert!(shown.notes.contains("Onglet « Nouveautés »"));
        assert!(startup_release(&dir, "0.4.5").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_install_does_not_open_whats_new() {
        let dir = temp_dir("fresh");
        assert!(startup_release(&dir, "0.4.5").is_none());
        assert_eq!(read_last_version(&dir).as_deref(), Some("0.4.5"));
        assert!(startup_release(&dir, "0.4.5").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn page_renders_safe_markdown_and_internal_url() {
        let notes =
            "### Nouveautés\n- **Onglet** : [lien](https://example.com) <script>alert(1)</script>";
        let page = Page::from_notes(&ReleaseNotes::from_update(
            "0.9.0",
            notes,
            "javascript:alert(1)",
        ));
        assert!(
            page.html
                .contains("Nouveautés de la version <span>0.9.0</span>")
        );
        assert!(page.html.contains("<strong>Onglet</strong>"));
        assert!(page.html.contains("href=\"https://example.com\""));
        assert!(!page.html.contains("<script>"));
        assert!(page.html.contains("Content-Security-Policy"));
        assert!(
            page.html
                .contains("https://github.com/simulquest/SimulNavigator/releases/tag/v0.9.0")
        );
        assert!(!page.html.contains("javascript:"));
        assert!(page.matches_document(&page.data_url));
        assert_eq!(page.title(), "Nouveautés — SimulNavigator 0.9.0");
    }
}
