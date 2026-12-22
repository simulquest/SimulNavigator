//! Métadonnées visuelles calculées localement, sans requête favicon ni capture de page.
use url::Url;

pub struct SiteAppearance {
    pub domain: String,
    pub initial: String,
    pub brand: i32,
    pub rgb: (u8, u8, u8),
}

pub fn site_appearance(address: &str) -> SiteAppearance {
    let domain = Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_default();
    let domain = domain.strip_prefix("www.").unwrap_or(&domain).to_owned();
    let is = |base: &str| domain == base || domain.ends_with(&format!(".{base}"));
    // Identifiants alignés sur la liste d'images dans home.slint.
    let brand = if domain == "mail.google.com" {
        1
    } else if is("youtube.com") || domain == "youtu.be" {
        2
    } else if is("spotify.com") {
        3
    } else if is("github.com") {
        4
    } else if is("notion.so") || is("notion.com") {
        5
    } else if is("figma.com") {
        6
    } else if is("netflix.com") {
        7
    } else if is("wikipedia.org") {
        8
    } else if is("reddit.com") {
        9
    } else if is("google.com") {
        10
    } else if is("bing.com") {
        11
    } else if is("slint.dev") {
        12
    } else {
        0
    };
    let hash = domain.bytes().fold(2166136261u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16777619)
    });
    let colors = [
        (91, 155, 218),
        (143, 132, 218),
        (80, 177, 178),
        (201, 145, 111),
    ];
    SiteAppearance {
        initial: domain
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .collect(),
        domain,
        brand,
        rgb: colors[(hash % colors.len() as u32) as usize],
    }
}

pub fn greeting(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Bonjour.",
        12..=17 => "Bon après-midi.",
        _ => "Bonsoir.",
    }
}

pub fn shortcut_target(address: &str) -> Result<String, &'static str> {
    let address = address.trim();
    if address.is_empty() {
        return Err("Saisissez l'adresse du site.");
    }
    let address = if address.contains("://") {
        address.to_owned()
    } else {
        format!("https://{address}")
    };
    let url = Url::parse(&address).map_err(|_| "Cette adresse web n'est pas valide.")?;
    if !crate::search::is_allowed_navigation(url.as_str()) || url.as_str().len() > 4096 {
        return Err("Utilisez une adresse HTTP ou HTTPS sans identifiants.");
    }
    Ok(url.into())
}

pub fn relative_date(visited_at: u64, now: u64) -> String {
    let age = now.saturating_sub(visited_at);
    match age {
        0..=59 => "À l'instant".into(),
        60..=3599 => format!("Il y a {} min", age / 60),
        3600..=86399 => format!("Il y a {} h", age / 3600),
        _ => {
            let days = age / 86400;
            format!("Il y a {days} jour{}", if days == 1 { "" } else { "s" })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logos_match_domains_not_lookalikes_or_url_paths() {
        assert_eq!(site_appearance("https://mail.google.com/mail").brand, 1);
        assert_eq!(site_appearance("https://www.youtube.com/watch").brand, 2);
        assert_eq!(site_appearance("https://docs.slint.dev/").brand, 12);
        assert_eq!(site_appearance("https://notyoutube.com/").brand, 0);
        assert_eq!(site_appearance("https://youtube.com.evil.test/").brand, 0);
        assert_eq!(site_appearance("https://example.com/github.com").brand, 0);
    }

    #[test]
    fn fallback_is_stable_and_handles_local_and_invalid_addresses() {
        let a = site_appearance("https://www.example.org/a");
        let b = site_appearance("https://example.org/b");
        assert_eq!(a.domain, "example.org");
        assert_eq!(a.initial, "E");
        assert_eq!(a.rgb, b.rgb);
        assert_eq!(site_appearance("http://localhost:1234").initial, "L");
        assert_eq!(site_appearance("").initial, "?");
    }

    #[test]
    fn greetings_and_relative_dates_cover_boundaries_and_future_dates() {
        assert_eq!(greeting(8), "Bonjour.");
        assert_eq!(greeting(15), "Bon après-midi.");
        assert_eq!(greeting(23), "Bonsoir.");
        assert_eq!(relative_date(100, 99), "À l'instant");
        assert_eq!(relative_date(0, 60), "Il y a 1 min");
        assert_eq!(relative_date(0, 3600), "Il y a 1 h");
        assert_eq!(relative_date(0, 86400), "Il y a 1 jour");
        assert_eq!(relative_date(0, 172800), "Il y a 2 jours");
    }

    #[test]
    fn shortcuts_normalize_addresses_and_reject_unsafe_inputs() {
        assert_eq!(
            shortcut_target(" example.org ").unwrap(),
            "https://example.org/"
        );
        assert_eq!(
            shortcut_target("http://localhost:1234").unwrap(),
            "http://localhost:1234/"
        );
        for address in [
            "",
            "javascript:alert(1)",
            "file:///secret",
            "https://user:pass@example.org",
            "a b",
        ] {
            assert!(shortcut_target(address).is_err(), "{address}");
        }
    }
}
