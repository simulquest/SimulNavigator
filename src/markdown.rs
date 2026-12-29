//! Interprétation locale des fichiers Markdown affichés dans WebView2.
//!
//! Le rendu se fait dans la page déjà chargée (`document.write`) : l'adresse
//! `file:` d'origine, l'historique et les liens relatifs sont conservés. Le HTML
//! brut et les scripts présents dans le Markdown ne sont jamais exécutés.

use std::{fs, path::Path};

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};
use url::Url;

const MAX_MARKDOWN_BYTES: u64 = 5 * 1024 * 1024;

const THEME_CSS: &str = r#"
:root { color-scheme: light dark; --bg: #ffffff; --fg: #1e2430; --muted: #5c6678; --border: #d7dce5; --code-bg: #f3f5f9; --accent: #2f6fe4; }
@media (prefers-color-scheme: dark) {
  :root { --bg: #121925; --fg: #e7edf7; --muted: #9aa8bf; --border: #2a364b; --code-bg: #1b2434; --accent: #8fb4ff; }
}
* { box-sizing: border-box; }
html { background: var(--bg); }
"#;

const RENDER_CSS: &str = r#"
body { margin: 0 auto; padding: 36px 28px 64px; max-width: 920px; font-family: "Segoe UI", system-ui, -apple-system, sans-serif; font-size: 15px; line-height: 1.65; color: var(--fg); overflow-wrap: break-word; }
h1, h2, h3, h4, h5, h6 { line-height: 1.25; margin: 1.5em 0 0.6em; font-weight: 650; }
h1 { margin-top: 0; padding-bottom: 0.3em; border-bottom: 1px solid var(--border); font-size: 2em; }
h2 { padding-bottom: 0.25em; border-bottom: 1px solid var(--border); font-size: 1.5em; }
h3 { font-size: 1.25em; }
h4 { font-size: 1.05em; }
p, ul, ol, blockquote, pre, table { margin: 0 0 1em; }
ul, ol { padding-left: 1.6em; }
li + li { margin-top: 0.25em; }
a { color: var(--accent); }
code { padding: 0.15em 0.35em; border-radius: 4px; background: var(--code-bg); font-family: "Cascadia Code", Consolas, monospace; font-size: 0.92em; }
pre { padding: 12px 14px; border-radius: 8px; background: var(--code-bg); overflow: auto; }
pre code { padding: 0; background: transparent; }
blockquote { margin-left: 0; padding: 0.2em 1em; border-left: 4px solid var(--border); color: var(--muted); }
table { display: block; max-width: 100%; overflow-x: auto; border-collapse: collapse; }
th, td { padding: 6px 11px; border: 1px solid var(--border); }
th { background: var(--code-bg); }
img { max-width: 100%; height: auto; border-radius: 4px; }
hr { margin: 2em 0; border: 0; border-top: 1px solid var(--border); }
li:has(> input[type="checkbox"]) { list-style: none; }
li > input[type="checkbox"] { margin: 0 6px 0 -1.35em; }
"#;

const SOURCE_CSS: &str = r#"
body { margin: 0; color: var(--fg); }
pre { margin: 0 auto; padding: 24px 28px 64px; max-width: 1040px; white-space: pre-wrap; overflow-wrap: anywhere; font-family: "Cascadia Code", Consolas, monospace; font-size: 13.5px; line-height: 1.55; }
"#;

const CSP_RENDERED: &str = "default-src 'none'; img-src 'self' file: https: http:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";
const CSP_SOURCE: &str =
    "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

/// Vrai pour une URL `file:` pointant vers un fichier `.md` ou `.markdown`.
pub fn is_markdown_url(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        url.scheme() == "file"
            && Path::new(url.path())
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("md")
                        || extension.eq_ignore_ascii_case("markdown")
                })
    })
}

/// Lit le contenu UTF-8 d'un fichier Markdown local, dans une taille bornée.
pub fn read_markdown(address: &str) -> Result<String, String> {
    let url =
        Url::parse(address).map_err(|_| "Adresse de fichier Markdown invalide.".to_string())?;
    if url.scheme() != "file" || !is_markdown_url(address) {
        return Err("Ce fichier n'est pas un fichier Markdown.".into());
    }
    let path = url
        .to_file_path()
        .map_err(|_| "Chemin de fichier Markdown invalide.".to_string())?;
    let metadata = fs::metadata(&path)
        .map_err(|error| format!("Lecture du fichier Markdown impossible : {error}"))?;
    if !metadata.is_file() {
        return Err("Le chemin Markdown n'est pas un fichier.".into());
    }
    if metadata.len() > MAX_MARKDOWN_BYTES {
        return Err("Fichier Markdown trop volumineux pour l'affichage (5 Mio maximum).".into());
    }
    let bytes = fs::read(&path)
        .map_err(|error| format!("Lecture du fichier Markdown impossible : {error}"))?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text
        .strip_prefix('\u{feff}')
        .unwrap_or(text.as_ref())
        .to_owned())
}

/// Document HTML complet présentant le Markdown interprété.
pub fn render_document(source: &str, title: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP_RENDERED}\">\n<title>{}</title>\n<style>{THEME_CSS}{RENDER_CSS}</style>\n</head>\n<body>\n<article class=\"markdown-body\">\n{}</article>\n</body>\n</html>",
        escape_html(title),
        render_fragment(source)
    )
}

/// Document HTML complet affichant le Markdown en texte brut.
pub fn source_document(source: &str, title: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"fr\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"{CSP_SOURCE}\">\n<title>{}</title>\n<style>{THEME_CSS}{SOURCE_CSS}</style>\n</head>\n<body><pre>{}</pre></body>\n</html>",
        escape_html(title),
        escape_html(source)
    )
}

/// Script à exécuter dans la WebView pour remplacer le document affiché tout en
/// conservant l'URL `file:` courante.
pub fn display_script(document: &str) -> String {
    let literal = serde_json::to_string(document).unwrap_or_else(|_| "\"\"".into());
    format!(
        "(() => {{ const html = {literal}; document.open(); document.write(html); document.close(); }})()"
    )
}

/// Rend un fragment Markdown en HTML assaini (sans HTML brut ni lien dangereux).
pub fn render_fragment(source: &str) -> String {
    let parser = Parser::new_ext(source, markdown_options());
    let mut output = String::with_capacity(source.len() + source.len() / 2);
    html::push_html(&mut output, sanitized_events(parser).into_iter());
    output
}

fn markdown_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
}

fn sanitized_events<'a>(parser: Parser<'a>) -> Vec<Event<'a>> {
    let mut events = Vec::new();
    let mut skipped_images = 0usize;
    for event in parser {
        if skipped_images > 0 {
            match &event {
                Event::Start(Tag::Image { .. }) => skipped_images += 1,
                Event::End(TagEnd::Image) => skipped_images -= 1,
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                if safe_image_destination(&dest_url) {
                    events.push(Event::Start(Tag::Image {
                        link_type,
                        dest_url,
                        title,
                        id,
                    }));
                } else {
                    skipped_images = 1;
                }
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let dest_url = if safe_link_destination(&dest_url) {
                    dest_url
                } else {
                    CowStr::Borrowed("#")
                };
                events.push(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }));
            }
            // Le HTML intégré au Markdown est affiché comme texte, jamais interprété.
            Event::Html(text) | Event::InlineHtml(text) => events.push(Event::Text(text)),
            other => events.push(other),
        }
    }
    events
}

fn url_scheme(destination: &str) -> Option<String> {
    let cleaned: String = destination
        .chars()
        .filter(|character| !character.is_control() && !character.is_whitespace())
        .collect();
    let colon = cleaned.find(':')?;
    let scheme = &cleaned[..colon];
    let valid = scheme.starts_with(|character: char| character.is_ascii_alphabetic())
        && scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        });
    valid.then(|| scheme.to_ascii_lowercase())
}

fn safe_link_destination(destination: &str) -> bool {
    match url_scheme(destination) {
        None => true,
        Some(scheme) => matches!(
            scheme.as_str(),
            "http" | "https" | "mailto" | "tel" | "file"
        ),
    }
}

fn safe_image_destination(destination: &str) -> bool {
    match url_scheme(destination) {
        None => true,
        Some(scheme) => matches!(scheme.as_str(), "http" | "https" | "file"),
    }
}

pub fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_only_local_markdown_files() {
        assert!(is_markdown_url("file:///C:/docs/README.md"));
        assert!(is_markdown_url("file:///tmp/notes.MARKDOWN"));
        assert!(is_markdown_url("file:///tmp/notes.md?x=1#section"));
        assert!(!is_markdown_url("file:///tmp/notes.txt"));
        assert!(!is_markdown_url("file:///tmp/notes.mdx"));
        assert!(!is_markdown_url("https://example.com/README.md"));
        assert!(!is_markdown_url("about:blank"));
        assert!(!is_markdown_url(""));
    }

    #[test]
    fn renders_common_markdown_constructs() {
        let source = "# Titre\n\n**gras** et *italique*\n\n- [x] fait\n- [ ] à faire\n\n| A | B |\n| - | - |\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n";
        let document = render_document(source, "Notes");
        assert!(document.contains("<h1>Titre</h1>"));
        assert!(document.contains("<strong>gras</strong>"));
        assert!(document.contains("<em>italique</em>"));
        assert!(document.contains("type=\"checkbox\""));
        assert!(document.contains("<table>"));
        assert!(document.contains("language-rust"));
        assert!(document.contains("Content-Security-Policy"));
        assert!(document.contains("<title>Notes</title>"));
    }

    #[test]
    fn never_emits_raw_html_or_unsafe_links() {
        let source = "<script>alert(1)</script>\n\n[piège](javascript:alert(2)) ![x](data:image/png;base64,AAAA) [ok](https://example.com) [rel](page.md)\n";
        let document = render_document(source, "Test");
        assert!(!document.contains("<script>"));
        assert!(document.contains("&lt;script&gt;"));
        assert!(!document.contains("javascript:"));
        assert!(!document.contains("data:image"));
        assert!(document.contains("href=\"https://example.com\""));
        assert!(document.contains("href=\"page.md\""));
    }

    #[test]
    fn source_view_escapes_markup_and_script_embeds_document() {
        let source = "# Titre\n<script>alert(1)</script>\n```\n";
        let source_document = source_document(source, "Notes & co");
        assert!(source_document.contains("&lt;script&gt;"));
        assert!(!source_document.contains("<script>"));
        assert!(source_document.contains("<title>Notes &amp; co</title>"));
        let script = display_script("<p>\"test\"</p>");
        assert!(script.contains("document.write(html)"));
        assert!(script.contains("\\\"test\\\""));
    }

    #[test]
    fn reads_local_markdown_with_bom_and_rejects_other_files() {
        let path =
            std::env::temp_dir().join(format!("simulnavigator-markdown-{}.md", std::process::id()));
        std::fs::write(&path, b"\xEF\xBB\xBF# Bonjour\n").unwrap();
        let address = Url::from_file_path(&path).unwrap().to_string();
        assert_eq!(read_markdown(&address).unwrap(), "# Bonjour\n");
        let other = address.replace(".md", ".txt");
        assert!(read_markdown(&other).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn safe_destination_rules_reject_dangerous_schemes() {
        assert!(safe_link_destination("https://example.com"));
        assert!(safe_link_destination("mailto:test@example.com"));
        assert!(safe_link_destination("page.md"));
        assert!(safe_link_destination("#ancre"));
        assert!(!safe_link_destination("javascript:alert(1)"));
        assert!(!safe_link_destination("java\tscript:alert(1)"));
        assert!(!safe_link_destination("data:text/html,bonjour"));
        assert!(safe_image_destination("image.png"));
        assert!(!safe_image_destination("mailto:test@example.com"));
    }
}
