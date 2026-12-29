use std::path::Path;
use url::Url;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchEngine {
    #[default]
    Google,
    Bing,
}

/// Un fichier local est accédé uniquement sur demande explicite, avec un chemin Windows
/// (`C:\…`, `\\serveur\…`) ou une URL `file:`. Les médias et PDF sont affichés par WebView2.
pub fn resolve_target(input: &str, engine: SearchEngine) -> Result<Option<String>, &'static str> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }

    if let Some(target) = local_file_target(input) {
        return target.map(Some);
    }

    let lowercase = input.to_ascii_lowercase();
    if lowercase.starts_with("http://") || lowercase.starts_with("https://") {
        return validate_address(input).map(Some);
    }

    if input.contains("://")
        || ["javascript:", "data:", "file:", "about:", "vbscript:"]
            .iter()
            .any(|scheme| lowercase.starts_with(scheme))
    {
        return Err("Seules les adresses HTTP et HTTPS sont acceptées.");
    }

    let authority = input.split(['/', '?', '#']).next().unwrap_or_default();
    let lower_authority = authority.to_ascii_lowercase();
    let looks_like_address = !input.chars().any(char::is_whitespace)
        && (authority.contains('.')
            || lower_authority == "localhost"
            || lower_authority.starts_with("localhost:")
            || authority.starts_with('['));

    if looks_like_address {
        // Un serveur de développement local écoute presque toujours en HTTP :
        // imposer HTTPS provoque un échec TLS immédiat ou une longue attente.
        let scheme = if is_loopback_authority(authority) {
            "http"
        } else {
            "https"
        };
        return validate_address(&format!("{scheme}://{input}")).map(Some);
    }

    let base = match engine {
        SearchEngine::Google => "https://www.google.com/search",
        SearchEngine::Bing => "https://www.bing.com/search",
    };
    let mut url = Url::parse(base).expect("adresse du moteur valide");
    url.query_pairs_mut().append_pair("q", input);
    Ok(Some(url.into()))
}

fn validate_address(input: &str) -> Result<String, &'static str> {
    let url = Url::parse(input).map_err(|_| "Cette adresse web n'est pas valide.")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("Cette adresse web n'est pas valide.");
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Les adresses contenant des identifiants ne sont pas acceptées.");
    }
    Ok(url.into())
}

pub fn is_allowed_navigation(address: &str) -> bool {
    if address == "about:blank"
        || address == crate::whats_new::PAGE_URL
        || validate_address(address).is_ok()
    {
        return true;
    }
    Url::parse(address).is_ok_and(|url| {
        url.scheme() == "file"
            && url
                .to_file_path()
                .is_ok_and(|path| is_displayable_file(&path))
    })
}

/// Adresse `file:` d'un fichier local, par exemple l'URL transmise par
/// WebView2 lorsqu'un fichier est déposé sur une page sans zone de dépôt.
pub fn is_local_file_url(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| url.scheme() == "file")
}

/// Chemins Windows absolus et URL `file:` : uniquement les types affichables.
fn local_file_target(input: &str) -> Option<Result<String, &'static str>> {
    let lowercase = input.to_ascii_lowercase();
    let url = if lowercase.starts_with("file:") {
        match Url::parse(input) {
            Ok(url) => url,
            Err(_) => return Some(Err("Adresse de fichier local invalide.")),
        }
    } else if is_windows_path(input) {
        match Url::from_file_path(Path::new(input)) {
            Ok(url) => url,
            Err(_) => return Some(Err("Chemin de fichier local invalide.")),
        }
    } else {
        return None;
    };
    let path = match url.to_file_path() {
        Ok(path) => path,
        Err(_) => return Some(Err("Chemin de fichier local invalide.")),
    };
    if !is_displayable_file(&path) {
        return Some(Err(
            "Ce type de fichier local n'est pas affichable (texte, PDF, images, audio, vidéos).",
        ));
    }
    Some(Ok(url.into()))
}

fn is_windows_path(input: &str) -> bool {
    let bytes = input.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    drive || input.starts_with("\\\\")
}

fn is_displayable_file(path: &Path) -> bool {
    const MEDIA: &[&str] = &[
        "pdf", "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "avif", "mp4", "webm",
        "ogv", "mov", "m4v", "avi", "mkv", "mp3", "wav", "ogg", "m4a", "flac",
    ];
    // WebView2 affiche aussi les fichiers texte et le code source en clair.
    const TEXT: &[&str] = &[
        "txt", "text", "md", "markdown", "log", "csv", "tsv", "json", "xml", "html", "htm", "css",
        "js", "mjs", "ts", "jsx", "tsx", "php", "sql", "py", "rs", "c", "h", "cpp", "hpp", "cs",
        "java", "kt", "go", "rb", "lua", "toml", "yaml", "yml", "ini", "cfg", "conf", "sh", "bat",
        "cmd", "ps1", "srt", "vtt",
    ];
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    MEDIA
        .iter()
        .chain(TEXT)
        .any(|allowed| extension.eq_ignore_ascii_case(allowed))
}

/// Propose la même adresse en HTTP quand une adresse HTTPS vise la boucle locale.
///
/// Beaucoup de serveurs de développement n'écoutent qu'en HTTP ; WebView2 ne
/// réessaie pas automatiquement et reste sinon bloqué sur une erreur TLS.
pub fn http_fallback_for_local(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    if url.scheme() != "https" || !is_loopback_host(url.host_str()?) {
        return None;
    }
    let mut fallback = url;
    fallback.set_scheme("http").ok()?;
    Some(fallback.into())
}

fn is_loopback_authority(authority: &str) -> bool {
    let host = if let Some(rest) = authority.strip_prefix('[') {
        match rest.find(']') {
            Some(end) => &rest[..end],
            None => return false,
        }
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    is_loopback_host(host)
}

fn is_loopback_host(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let lowercase = host.to_ascii_lowercase();
    lowercase == "localhost"
        || lowercase.ends_with(".localhost")
        || lowercase == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(input: &str) -> String {
        resolve_target(input, SearchEngine::Google)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn empty_input_does_nothing() {
        assert_eq!(resolve_target("  ", SearchEngine::Google), Ok(None));
    }

    #[test]
    fn searches_encode_accents_and_special_characters() {
        let url = Url::parse(&target("  météo à Paris & demain ?  ")).unwrap();
        assert_eq!(url.host_str(), Some("www.google.com"));
        assert_eq!(
            url.query_pairs().collect::<Vec<_>>(),
            vec![("q".into(), "météo à Paris & demain ?".into())]
        );
    }

    #[test]
    fn each_engine_has_its_own_search_url() {
        for (engine, host) in [
            (SearchEngine::Google, "www.google.com"),
            (SearchEngine::Bing, "www.bing.com"),
        ] {
            let address = resolve_target("apprendre rust", engine).unwrap().unwrap();
            assert_eq!(Url::parse(&address).unwrap().host_str(), Some(host));
        }
    }

    #[test]
    fn opens_addresses_with_or_without_scheme() {
        assert_eq!(target("rust-lang.org/learn"), "https://rust-lang.org/learn");
        assert_eq!(target("http://example.com"), "http://example.com/");
        assert_eq!(target("HTTPS://example.com"), "https://example.com/");
    }

    #[test]
    fn supports_local_addresses_and_ipv6() {
        assert_eq!(target("localhost:3000"), "http://localhost:3000/");
        assert_eq!(target("127.0.0.1:8080"), "http://127.0.0.1:8080/");
        assert_eq!(target("[::1]:8080"), "http://[::1]:8080/");
        assert_eq!(target("app.localhost:5173"), "http://app.localhost:5173/");
        assert_eq!(target("example.com"), "https://example.com/");
    }

    #[test]
    fn https_local_addresses_can_fall_back_to_http_once() {
        assert_eq!(
            http_fallback_for_local("https://localhost:3000/"),
            Some("http://localhost:3000/".into())
        );
        assert_eq!(
            http_fallback_for_local("https://127.0.0.1:8000/a?b=1"),
            Some("http://127.0.0.1:8000/a?b=1".into())
        );
        assert_eq!(
            http_fallback_for_local("https://[::1]:8000/"),
            Some("http://[::1]:8000/".into())
        );
        assert_eq!(http_fallback_for_local("https://example.com/"), None);
        assert_eq!(http_fallback_for_local("http://localhost:3000/"), None);
    }

    #[test]
    fn dotted_search_with_spaces_is_not_an_address() {
        assert!(target("Rust 1.93 nouveautés").contains("q=Rust+1.93"));
    }

    #[test]
    fn rejects_unsupported_schemes_and_local_executables() {
        for input in [
            "javascript:alert(1)",
            "data:text/html,bonjour",
            "file:///C:/program.exe",
            "ftp://example.com",
            "about:blank",
        ] {
            assert!(resolve_target(input, SearchEngine::Google).is_err());
        }
    }

    #[test]
    fn rejects_invalid_addresses_and_embedded_credentials() {
        for input in [
            "https://",
            "example.com:invalid",
            "https://user:pass@example.com",
        ] {
            assert!(resolve_target(input, SearchEngine::Google).is_err());
        }
    }

    #[test]
    fn opens_local_media_paths_in_the_browser() {
        assert_eq!(
            target(r"C:\Users\louis\Downloads\rapport.pdf"),
            "file:///C:/Users/louis/Downloads/rapport.pdf"
        );
        assert_eq!(
            target("file:///C:/Videos/film.mp4"),
            "file:///C:/Videos/film.mp4"
        );
        assert!(is_allowed_navigation(
            "file:///C:/Users/louis/Downloads/rapport.pdf"
        ));
        assert!(is_allowed_navigation("file:///C:/Videos/film.mp4"));
        assert!(resolve_target(r"C:\Windows\System32\config.exe", SearchEngine::Google).is_err());
    }

    #[test]
    fn recognizes_local_file_urls_from_drops() {
        assert!(is_local_file_url("file:///C:/notes.txt"));
        assert!(is_local_file_url("FILE:///C:/Videos/film.mp4"));
        assert!(!is_local_file_url("https://example.com/notes.txt"));
        assert!(!is_local_file_url("javascript:alert(1)"));
        assert!(!is_local_file_url(r"C:\notes.txt"));
    }

    #[test]
    fn navigation_accepts_web_pages_home_and_displayable_files() {
        assert!(is_allowed_navigation("https://example.com/path"));
        assert!(is_allowed_navigation("about:blank"));
        // Page interne des nouveautés : autorisée à l'affichage, jamais saisissable.
        assert!(is_allowed_navigation(crate::whats_new::PAGE_URL));
        assert!(resolve_target(crate::whats_new::PAGE_URL, SearchEngine::Google).is_err());
        assert!(!is_allowed_navigation("javascript:alert(1)"));
        assert!(is_allowed_navigation("file:///C:/notes.txt"));
        assert!(is_allowed_navigation("file:///C:/Film%20local.mp4"));
        assert!(!is_allowed_navigation("file:///C:/program.exe"));
    }
}
