//! Mise à jour automatique depuis les versions publiées sur GitHub.
//!
//! La vérification et le téléchargement s'exécutent hors du thread graphique.
//! L'installation est confiée à un court script PowerShell détaché qui attend
//! la fermeture de SimulNavigator, remplace l'exécutable puis le relance.

use reqwest::{blocking::Client, redirect::Policy};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use url::{Host, Url};

pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/simulquest/SimulNavigator/releases/latest";
const ASSET_NAME: &str = "SimulNavigator.exe";
const USER_AGENT: &str = concat!(
    "SimulNavigator/",
    env!("CARGO_PKG_VERSION"),
    " (mise a jour)"
);
const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_API_BYTES: u64 = 1024 * 1024;

const INSTALL_SCRIPT: &str = r#"param([Parameter(Mandatory = $true)][int]$ParentPid)
$ErrorActionPreference = 'Stop'
$source = $env:SIMUL_NAVIGATOR_UPDATE_SOURCE
$target = $env:SIMUL_NAVIGATOR_UPDATE_TARGET
if (-not $source -or -not $target) { exit 2 }
for ($i = 0; $i -lt 150; $i++) {
    if (-not (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue)) { break }
    Start-Sleep -Milliseconds 200
}
$backup = $target + '.old'
$installed = $false
for ($attempt = 0; $attempt -lt 50 -and -not $installed; $attempt++) {
    $moved = $false
    try {
        if (Test-Path -LiteralPath $backup) {
            Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue
        }
        if (Test-Path -LiteralPath $target) {
            Move-Item -LiteralPath $target -Destination $backup -Force
            $moved = $true
        }
        try {
            Move-Item -LiteralPath $source -Destination $target -Force
            $installed = $true
        } catch {
            if ($moved) {
                Move-Item -LiteralPath $backup -Destination $target -Force -ErrorAction SilentlyContinue
            }
            throw
        }
    } catch {
        Start-Sleep -Milliseconds 200
    }
}
if (-not $installed) {
    if (-not (Test-Path -LiteralPath $target) -and (Test-Path -LiteralPath $backup)) {
        Move-Item -LiteralPath $backup -Destination $target -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $target) { Start-Process -FilePath $target }
    exit 1
}
Start-Process -FilePath $target
Start-Sleep -Seconds 2
Remove-Item -LiteralPath $backup -Force -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $source -Force -ErrorAction SilentlyContinue
"#;

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Version distante : composantes numériques et indicateur de pré-version
/// (`0.4.3-beta` est antérieure à `0.4.3`).
fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let (Some(left), Some(right)) = (parse_version(a), parse_version(b)) else {
        return None;
    };
    let prerelease = |text: &str| {
        text.trim()
            .split_once('-')
            .is_some_and(|(_, suffix)| !suffix.trim().is_empty())
    };
    Some(
        left.cmp(&right)
            .then_with(|| match (prerelease(a), prerelease(b)) {
                (false, true) => std::cmp::Ordering::Greater,
                (true, false) => std::cmp::Ordering::Less,
                _ => std::cmp::Ordering::Equal,
            }),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub download_url: String,
    pub sha256: Option<String>,
    pub size: Option<u64>,
    pub release_url: String,
    /// Texte Markdown de la release GitHub, affiché dans l'onglet « Nouveautés ».
    pub notes: String,
}

#[derive(Deserialize)]
struct ReleaseJson {
    tag_name: String,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<AssetJson>,
}

#[derive(Deserialize)]
struct AssetJson {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    digest: Option<String>,
}

/// Analyse une version `v1.2.3` ou `1.2.3-beta` en composantes numériques.
pub fn parse_version(text: &str) -> Option<[u64; 4]> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let core = trimmed.split(['-', '+', ' ']).next()?.trim();
    if core.is_empty() {
        return None;
    }
    let mut parts = [0u64; 4];
    let segments: Vec<&str> = core.split('.').collect();
    if segments.len() > parts.len() {
        return None;
    }
    for (index, part) in segments.into_iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts[index] = part.parse().ok()?;
    }
    Some(parts)
}

/// Vrai si `remote` est strictement plus récente que `current`.
pub fn is_newer(remote: &str, current: &str) -> bool {
    compare_versions(remote, current) == Some(std::cmp::Ordering::Greater)
}

fn parse_sha256_digest(digest: &str) -> Option<String> {
    let trimmed = digest.trim();
    let hex = trimmed
        .strip_prefix("sha256:")
        .or_else(|| trimmed.strip_prefix("SHA256:"))?;
    let lower = hex.to_ascii_lowercase();
    (lower.len() == 64 && lower.bytes().all(|b| b.is_ascii_hexdigit())).then_some(lower)
}

fn loopback_url(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

fn allowed_url(url: &Url) -> bool {
    url.host().is_some()
        && (url.scheme() == "https" || (url.scheme() == "http" && loopback_url(url)))
}

/// Lit la réponse JSON de l'API GitHub et retourne la mise à jour si elle est plus récente.
pub fn release_from_json(value: &[u8], current: &str) -> Result<Option<UpdateInfo>, String> {
    let release: ReleaseJson =
        serde_json::from_slice(value).map_err(|_| "Réponse GitHub illisible.".to_string())?;
    let tag = release.tag_name.trim();
    if tag.is_empty() {
        return Err("Version publiée sans numéro.".into());
    }
    if parse_version(tag).is_none() {
        return Err("Version publiée invalide.".into());
    }
    if !is_newer(tag, current) {
        return Ok(None);
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(ASSET_NAME))
        .or_else(|| {
            release
                .assets
                .iter()
                .find(|asset| asset.name.to_ascii_lowercase().ends_with(".exe"))
        })
        .ok_or_else(|| "Aucun exécutable Windows dans la dernière version publiée.".to_string())?;
    if asset
        .size
        .is_some_and(|size| size == 0 || size > MAX_UPDATE_BYTES)
    {
        return Err("Taille de la mise à jour invalide.".into());
    }
    let version = tag
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();
    Ok(Some(UpdateInfo {
        version,
        tag: tag.to_string(),
        download_url: asset.browser_download_url.clone(),
        sha256: asset.digest.as_deref().and_then(parse_sha256_digest),
        size: asset.size,
        release_url: release.html_url.unwrap_or_else(|| {
            format!("https://github.com/simulquest/SimulNavigator/releases/tag/{tag}")
        }),
        notes: release.body.unwrap_or_default().trim().to_string(),
    }))
}

pub fn check_latest_at(api_url: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let url = Url::parse(api_url).map_err(|_| "Adresse de vérification invalide.".to_string())?;
    if !allowed_url(&url) {
        return Err("Adresse de vérification non sécurisée.".into());
    }
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(20))
        .user_agent(USER_AGENT)
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() > 5 {
                attempt.error("Trop de redirections.")
            } else if allowed_url(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("Redirection non sécurisée.")
            }
        }))
        .build()
        .map_err(|_| "Impossible d'initialiser le client HTTPS.".to_string())?;
    let response = client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .map_err(|error| {
            if error.is_timeout() {
                "Délai dépassé pour la vérification.".to_string()
            } else {
                "Connexion à GitHub impossible.".to_string()
            }
        })?;
    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            403 | 429 => "Limite de requêtes GitHub atteinte.".into(),
            404 => "Dernière version introuvable sur GitHub.".into(),
            code => format!("GitHub a renvoyé HTTP {code}."),
        });
    }
    let mut body = Vec::new();
    response
        .take(MAX_API_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|_| "Lecture de la réponse GitHub impossible.".to_string())?;
    if body.len() as u64 > MAX_API_BYTES {
        return Err("Réponse GitHub trop volumineuse.".into());
    }
    release_from_json(&body, current)
}

fn cleanup_stale(directory: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if (name.starts_with("SimulNavigator-") && name.ends_with(".exe"))
            || name.ends_with(".exe.part")
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Télécharge l'exécutable, vérifie sa taille et son empreinte SHA-256 puis le range
/// dans `directory` sans jamais toucher à l'exécutable en cours d'utilisation.
pub fn download_update(
    info: &UpdateInfo,
    directory: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let url = Url::parse(&info.download_url)
        .map_err(|_| "Adresse de téléchargement invalide.".to_string())?;
    if !allowed_url(&url) {
        return Err("Adresse de téléchargement non sécurisée.".into());
    }
    let safe_version: String = info
        .version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .take(40)
        .collect();
    if safe_version.is_empty() {
        return Err("Version de mise à jour invalide.".into());
    }
    fs::create_dir_all(directory)
        .map_err(|error| format!("Dossier de mise à jour inaccessible : {error}"))?;
    cleanup_stale(directory);
    let destination = directory.join(format!("SimulNavigator-{safe_version}.exe"));
    let partial = directory.join(format!(".SimulNavigator-{safe_version}.exe.part"));
    let _ = fs::remove_file(&partial);
    let _ = fs::remove_file(&destination);
    let result = (|| -> Result<(), String> {
        if cancel.load(Ordering::Relaxed) {
            return Err("Téléchargement annulé.".to_string());
        }
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
            .user_agent(USER_AGENT)
            .redirect(Policy::custom(|attempt| {
                if attempt.previous().len() > 10 {
                    attempt.error("Trop de redirections.")
                } else if allowed_url(attempt.url()) {
                    attempt.follow()
                } else {
                    attempt.error("Redirection non sécurisée.")
                }
            }))
            .build()
            .map_err(|_| "Impossible d'initialiser le client HTTPS.".to_string())?;
        let response = client
            .get(url)
            .header("Accept", "application/octet-stream")
            .send()
            .map_err(|error| {
                if error.is_timeout() {
                    "Délai de téléchargement dépassé.".to_string()
                } else {
                    "Téléchargement impossible : vérifiez la connexion.".to_string()
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("GitHub a renvoyé HTTP {}.", status.as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_UPDATE_BYTES)
        {
            return Err("Fichier de mise à jour trop volumineux.".into());
        }
        let total = info.size.or_else(|| response.content_length()).unwrap_or(0);
        if total > MAX_UPDATE_BYTES {
            return Err("Fichier de mise à jour trop volumineux.".into());
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .map_err(|error| format!("Écriture impossible : {error}"))?;
        let mut hasher = Sha256::new();
        let mut received: u64 = 0;
        let mut reader = response.take(MAX_UPDATE_BYTES + 1);
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("Téléchargement annulé.".to_string());
            }
            let count = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(_) => return Err("Lecture du téléchargement interrompue.".to_string()),
            };
            received += count as u64;
            if received > MAX_UPDATE_BYTES {
                return Err("Fichier de mise à jour trop volumineux.".into());
            }
            hasher.update(&buffer[..count]);
            file.write_all(&buffer[..count])
                .map_err(|error| format!("Écriture impossible : {error}"))?;
            progress(received, total);
        }
        file.sync_all()
            .map_err(|error| format!("Sauvegarde impossible : {error}"))?;
        drop(file);
        if cancel.load(Ordering::Relaxed) {
            return Err("Téléchargement annulé.".to_string());
        }
        if let Some(expected) = info.size
            && received != expected
        {
            return Err("Téléchargement incomplet : taille inattendue.".into());
        }
        if let Some(expected) = &info.sha256 {
            let digest = hasher.finalize();
            let actual: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            if !actual.eq_ignore_ascii_case(expected) {
                return Err("Empreinte SHA-256 de la mise à jour incorrecte.".into());
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("Téléchargement annulé.".into());
        }
        fs::rename(&partial, &destination)
            .map_err(|error| format!("Enregistrement impossible : {error}"))?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&partial);
        return Err(error);
    }
    Ok(destination)
}

/// Vérifie que le dossier de l'application acceptera le remplacement de l'exécutable.
pub fn ensure_installable(target: &Path) -> Result<(), String> {
    let Some(parent) = target.parent() else {
        return Err("Emplacement de l'application introuvable.".into());
    };
    if !target.is_file() {
        return Err("Exécutable actuel introuvable.".into());
    }
    if fs::metadata(target)
        .map(|metadata| metadata.permissions().readonly())
        .unwrap_or(false)
    {
        return Err("L'exécutable actuel est en lecture seule.".into());
    }
    let probe = parent.join(format!(
        ".SimulNavigator-write-test-{}.tmp",
        std::process::id()
    ));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(error) => Err(format!(
            "Dossier de l'application non modifiable ({error}). Téléchargez la nouvelle version depuis GitHub."
        )),
    }
}

/// Prépare et lance le script détaché qui remplacera l'exécutable après la fermeture.
pub fn schedule_install(source: &Path, target: &Path, directory: &Path) -> Result<(), String> {
    if !source.is_file() {
        return Err("Fichier de mise à jour introuvable.".into());
    }
    ensure_installable(target)?;
    fs::create_dir_all(directory)
        .map_err(|error| format!("Dossier de mise à jour inaccessible : {error}"))?;
    let script = directory.join("install-update.ps1");
    fs::write(&script, INSTALL_SCRIPT)
        .map_err(|error| format!("Script d'installation impossible à écrire : {error}"))?;
    let mut command = std::process::Command::new("powershell.exe");
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script)
        .arg("-ParentPid")
        .arg(std::process::id().to_string())
        .env("SIMUL_NAVIGATOR_UPDATE_SOURCE", source)
        .env("SIMUL_NAVIGATOR_UPDATE_TARGET", target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Lancement de l'installation impossible : {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::TcpListener,
        sync::atomic::AtomicBool,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "simulnavigator-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn serve_once(
        status: &str,
        content_type: &str,
        body: Vec<u8>,
        expected_path: Option<&str>,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let status = status.to_owned();
        let content_type = content_type.to_owned();
        let expected_path = expected_path.map(str::to_owned);
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            loop {
                let count = stream.read(&mut buffer).unwrap();
                if count == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..count]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            if let Some(expected) = expected_path {
                let line = String::from_utf8_lossy(&request);
                let first = line.lines().next().unwrap_or_default();
                assert!(first.contains(&expected), "{first}");
            }
            let header = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(&body).unwrap();
            stream.flush().unwrap();
        });
        base
    }

    #[test]
    fn versions_are_compared_numerically() {
        assert!(is_newer("v0.4.4", "0.4.3"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v1.0", "0.99.99"));
        assert!(!is_newer("v0.4.3", "0.4.3"));
        assert!(!is_newer("v0.4.2", "0.4.3"));
        assert!(!is_newer("0.4.3-beta", "0.4.3"));
        assert!(is_newer("v0.4.3", "0.4.3-beta"));
        assert!(!is_newer("invalide", "0.4.3"));
        assert_eq!(parse_version("v0.4.3"), Some([0, 4, 3, 0]));
        assert_eq!(parse_version("1.2.3.4"), Some([1, 2, 3, 4]));
        assert_eq!(parse_version("1.2.3.4.5"), None);
    }

    #[test]
    fn release_json_selects_windows_asset_and_digest() {
        let digest = "a".repeat(64);
        let json = format!(
            r#"{{"tag_name":"v0.5.0","html_url":"https://github.com/simulquest/SimulNavigator/releases/tag/v0.5.0","body":"Nouveautés\n- **Test** : contenu.","assets":[{{"name":"notes.txt","browser_download_url":"https://example.com/notes.txt"}},{{"name":"SimulNavigator.exe","browser_download_url":"https://github.com/simulquest/SimulNavigator/releases/download/v0.5.0/SimulNavigator.exe","size":1234,"digest":"sha256:{digest}"}}]}}"#
        );
        let info = release_from_json(json.as_bytes(), "0.4.3")
            .unwrap()
            .unwrap();
        assert_eq!(info.version, "0.5.0");
        assert_eq!(info.tag, "v0.5.0");
        assert_eq!(info.sha256.as_deref(), Some(digest.as_str()));
        assert_eq!(info.size, Some(1234));
        assert!(info.notes.contains("**Test**"));
        assert!(
            release_from_json(json.as_bytes(), "0.5.0")
                .unwrap()
                .is_none()
        );
        let no_asset = r#"{"tag_name":"v0.5.0","assets":[]}"#;
        assert!(release_from_json(no_asset.as_bytes(), "0.4.3").is_err());
        assert!(release_from_json(b"pas du json", "0.4.3").is_err());
        assert!(release_from_json(br#"{"tag_name":"invalide"}"#, "0.4.3").is_err());
    }

    #[test]
    fn check_latest_reads_mock_github_response() {
        let json = r#"{"tag_name":"v9.0.0","assets":[{"name":"SimulNavigator.exe","browser_download_url":"https://github.com/simulquest/SimulNavigator/releases/download/v9.0.0/SimulNavigator.exe","size":10}]}"#;
        let base = serve_once(
            "200 OK",
            "application/json",
            json.as_bytes().to_vec(),
            Some("/releases/latest"),
        );
        let info = check_latest_at(&format!("{base}/releases/latest"), "0.4.3")
            .unwrap()
            .unwrap();
        assert_eq!(info.version, "9.0.0");
        let base = serve_once(
            "403 Forbidden",
            "application/json",
            b"{}".to_vec(),
            Some("/releases/latest"),
        );
        let error = check_latest_at(&format!("{base}/releases/latest"), "0.4.3").unwrap_err();
        assert!(error.contains("Limite"));
        assert!(check_latest_at("http://example.com/latest", "0.4.3").is_err());
    }

    #[test]
    fn download_verifies_digest_size_cancel_and_cleans_partial_files() {
        let payload = b"nouvel executable de test".repeat(1024);
        let digest: String = Sha256::digest(&payload)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let directory = temp_dir("update-download");
        let base = serve_once(
            "200 OK",
            "application/octet-stream",
            payload.clone(),
            Some("/SimulNavigator.exe"),
        );
        let info = UpdateInfo {
            version: "9.1.0".into(),
            tag: "v9.1.0".into(),
            download_url: format!("{base}/SimulNavigator.exe"),
            sha256: Some(digest.clone()),
            size: Some(payload.len() as u64),
            release_url: "https://example.com".into(),
            notes: "### Nouveautés\n- Test".into(),
        };
        let cancel = AtomicBool::new(false);
        let mut last = (0u64, 0u64);
        let path = download_update(&info, &directory, &cancel, |received, total| {
            last = (received, total);
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), payload);
        assert_eq!(last, (payload.len() as u64, payload.len() as u64));
        assert!(!directory.join(".SimulNavigator-9.1.0.exe.part").exists());

        // Empreinte incorrecte : le fichier final n'est jamais créé.
        let base = serve_once(
            "200 OK",
            "application/octet-stream",
            b"contenu different".to_vec(),
            Some("/SimulNavigator.exe"),
        );
        let wrong = UpdateInfo {
            download_url: format!("{base}/SimulNavigator.exe"),
            sha256: Some(digest),
            size: None,
            ..info.clone()
        };
        let error = download_update(&wrong, &directory, &cancel, |_, _| {}).unwrap_err();
        assert!(error.contains("SHA-256"));
        assert!(!path.exists());
        assert!(!directory.join(".SimulNavigator-9.1.0.exe.part").exists());

        // Annulation immédiate : aucun fichier conservé.
        let cancelled = AtomicBool::new(true);
        let error = download_update(&info, &directory, &cancelled, |_, _| {}).unwrap_err();
        assert!(error.contains("annulé"));
        assert!(!directory.join(".SimulNavigator-9.1.0.exe.part").exists());
        let _ = fs::remove_dir_all(&directory);
    }
}
