//! Import de mots de passe exportés en CSV (Microsoft Edge, Google Chrome).
//!
//! Le fichier est lu en mémoire, analysé localement puis remis au coffre DPAPI.
//! Aucun mot de passe n'est journalisé, ni conservé après l'import.

use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use zeroize::{Zeroize, Zeroizing};

use crate::credentials;

/// Taille maximale du fichier : un export de navigateur reste très en dessous.
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Nombre maximal de lignes examinées, pour borner le travail.
const MAX_ROWS: usize = 10_000;

/// Une ligne valide du CSV, avant chiffrement.
pub struct Entry {
    pub origin: String,
    pub username: String,
    pub password: String,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.username.zeroize();
        self.password.zeroize();
    }
}

pub struct Parsed {
    pub entries: Vec<Entry>,
    pub skipped: usize,
}

/// Lit le fichier choisi, en refusant tout ce qui n'est pas un CSV raisonnable.
pub fn read_file(path: &Path) -> io::Result<Zeroizing<Vec<u8>>> {
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
    {
        return Err(io::Error::other(
            "Choisissez un fichier .csv exporté par votre navigateur.",
        ));
    }
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::other("Ce chemin n'est pas un fichier CSV."));
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(io::Error::other(
            "Fichier CSV trop volumineux (8 Mo maximum).",
        ));
    }
    let mut data = Zeroizing::new(Vec::new());
    let read = fs::File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut data)?;
    if read > MAX_BYTES {
        return Err(io::Error::other(
            "Fichier CSV trop volumineux (8 Mo maximum).",
        ));
    }
    Ok(data)
}

/// Analyse un export Edge/Chrome : `name,url,username,password`.
///
/// Les colonnes sont repérées par leur en-tête (français ou anglais). Les
/// lignes inutilisables sont comptées et ignorées : seules les adresses HTTPS
/// (ou HTTP en loopback) deviennent des origines valides.
pub fn parse(data: &[u8]) -> io::Result<Parsed> {
    if data.len() > MAX_BYTES {
        return Err(io::Error::other("Fichier CSV trop volumineux."));
    }
    let text = String::from_utf8_lossy(data);
    let text = text.trim_start_matches('\u{feff}');
    let records = records(text, delimiter(text));
    if records.is_empty() {
        return Err(io::Error::other("Le fichier CSV est vide."));
    }

    let (columns, first_row) = match header(&records[0]) {
        Some(columns) => (columns, 1),
        None => match positional(&records[0]) {
            Some(columns) => (columns, 0),
            None => {
                return Err(io::Error::other(
                    "Format CSV non reconnu : les colonnes url, username et password sont attendues.",
                ));
            }
        },
    };

    let mut entries = Vec::new();
    let mut skipped = 0usize;
    for row in records.iter().skip(first_row).take(MAX_ROWS) {
        if row.iter().all(|field| field.trim().is_empty()) {
            continue;
        }
        let Some(url) = field(row, columns.url) else {
            skipped += 1;
            continue;
        };
        let Some(password) = field(row, columns.password) else {
            skipped += 1;
            continue;
        };
        let username = columns
            .username
            .and_then(|index| field(row, index))
            .unwrap_or_default();
        let username = username.trim();
        // Le coffre exige un identifiant : une ligne sans utilisateur n'est pas importable.
        if username.is_empty() {
            skipped += 1;
            continue;
        }
        match credentials::origin_from_url(url.trim()) {
            Some(origin) => entries.push(Entry {
                origin,
                username: username.to_owned(),
                password: password.to_owned(),
            }),
            None => skipped += 1,
        }
    }
    if records.len().saturating_sub(first_row) > MAX_ROWS {
        skipped += records.len() - first_row - MAX_ROWS;
    }
    Ok(Parsed { entries, skipped })
}

struct Columns {
    url: usize,
    username: Option<usize>,
    password: usize,
}

fn header(row: &[String]) -> Option<Columns> {
    let names: Vec<String> = row.iter().map(|name| normalize(name)).collect();
    let url = names.iter().position(|name| {
        matches!(
            name.as_str(),
            "url" | "origin" | "website" | "site" | "address" | "adresse" | "adresse web"
        )
    });
    let password = names.iter().position(|name| {
        matches!(
            name.as_str(),
            "password" | "mot de passe" | "motdepasse" | "pass"
        )
    });
    let (Some(url), Some(password)) = (url, password) else {
        return None;
    };
    let username = names.iter().position(|name| {
        matches!(
            name.as_str(),
            "username"
                | "user name"
                | "user"
                | "login"
                | "identifiant"
                | "utilisateur"
                | "nom d'utilisateur"
                | "email"
                | "e-mail"
                | "courriel"
        )
    });
    Some(Columns {
        url,
        username,
        password,
    })
}

/// Fichier sans en-tête : `url,username,password` ou `name,url,username,password`.
fn positional(first: &[String]) -> Option<Columns> {
    let looks_like_url = |value: &str| credentials::origin_from_url(value.trim()).is_some();
    match first.len() {
        0..=2 => None,
        3 => Some(Columns {
            url: 0,
            username: Some(1),
            password: 2,
        }),
        _ if looks_like_url(&first[1]) => Some(Columns {
            url: 1,
            username: Some(2),
            password: 3,
        }),
        _ => None,
    }
}

fn field(row: &[String], index: usize) -> Option<&str> {
    row.get(index).map(String::as_str)
}

fn normalize(name: &str) -> String {
    name.trim()
        .trim_matches('"')
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Détecte le séparateur de la première ligne : virgule (Edge/Chrome) ou point-virgule.
fn delimiter(text: &str) -> char {
    let (mut commas, mut semicolons) = (0usize, 0usize);
    let mut quoted = false;
    for ch in text.chars() {
        match ch {
            '"' => quoted = !quoted,
            '\n' | '\r' if !quoted => break,
            ',' if !quoted => commas += 1,
            ';' if !quoted => semicolons += 1,
            _ => {}
        }
    }
    if semicolons > commas { ';' } else { ',' }
}

/// Découpe RFC 4180 : guillemets, guillemets doublés, séparateur et retours ligne internes.
fn records(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            }
            '"' if field.is_empty() && !quoted => quoted = true,
            ch if !quoted && ch == delimiter => record.push(std::mem::take(&mut field)),
            '\r' if !quoted => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            '\n' if !quoted => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            _ => field.push(ch),
        }
    }
    if !field.is_empty() || !record.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}

/// Sélecteur Windows filtré sur les fichiers CSV.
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
        dialog.SetTitle(w!("Importer des mots de passe"))?;
        dialog.SetOkButtonLabel(w!("Importer"))?;
        dialog.SetFileTypes(&[
            COMDLG_FILTERSPEC {
                pszName: w!("Fichiers CSV"),
                pszSpec: w!("*.csv"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("Tous les fichiers"),
                pszSpec: w!("*.*"),
            },
        ])?;
        if let Some(downloads) = dirs::download_dir()
            && let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(downloads.as_path()),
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

    #[test]
    fn parses_edge_export_with_quoted_fields_and_skips_invalid_rows() {
        let csv = "\u{feff}name,url,username,password\r\n\
                   \"Exemple\",\"https://example.com/login\",\"user, un\",\"secret\"\"quote\"\r\n\
                   \"Local\",\"http://localhost:3000/login\",\"dev\",\"pass\"\r\n\
                   \"Insecure\",\"http://example.com/login\",\"x\",\"y\"\r\n\
                   \"Empty user\",\"https://example.com/\",\"\",\"z\"\r\n";
        let parsed = parse(csv.as_bytes()).unwrap();
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!(parsed.skipped, 2);
        assert_eq!(parsed.entries[0].origin, "https://example.com");
        assert_eq!(parsed.entries[0].username, "user, un");
        assert_eq!(parsed.entries[0].password, "secret\"quote");
        assert_eq!(parsed.entries[1].origin, "http://localhost:3000");
    }

    #[test]
    fn accepts_french_headers_and_headerless_three_columns() {
        // En-tête français séparé par des points-virgules : reconnu, avec une ligne de données.
        let french = "nom;url;identifiant;mot de passe\nExemple;https://example.com;a;b\n";
        let parsed = parse(french.as_bytes()).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].username, "a");
        let parsed = parse(b"url,username,password\nhttps://example.com,a,b\n").unwrap();
        assert_eq!(parsed.entries.len(), 1);
        let parsed = parse(b"https://example.com,a,b\n").unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].username, "a");
    }

    #[test]
    fn rejects_empty_and_unknown_documents() {
        assert!(parse(b"").is_err());
        assert!(parse(b"foo,bar\n1,2\n").is_err());
        assert!(parse(&vec![b'x'; MAX_BYTES + 1]).is_err());
    }

    #[test]
    fn quoted_newlines_stay_inside_the_field() {
        let csv = "name,url,username,password\n\"a\nb\",https://example.com,u,p\n";
        let parsed = parse(csv.as_bytes()).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].username, "u");
    }
}
