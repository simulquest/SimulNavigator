//! Coffre local DPAPI, lié au compte Windows. Aucun secret dans les journaux ou métadonnées UI.

use crate::{search::is_allowed_navigation, storage};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, path::PathBuf};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::w,
};
use zeroize::{Zeroize, Zeroizing};

const MAX_ENTRIES: usize = 500;
const ENTROPY: &[u8] = b"MiniNavigator/credentials/v1";
const FORM_HELPER: &str = include_str!("ui/credentials-form.js");

#[derive(Clone, Serialize, Deserialize)]
struct EncryptedEntry {
    id: i32,
    protected: String,
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    entries: Vec<EncryptedEntry>,
}

#[derive(Serialize, Deserialize)]
struct Secret {
    origin: String,
    username: String,
    password: String,
}

#[derive(Deserialize)]
pub struct Capture {
    pub url: String,
    pub origin: String,
    pub username: String,
    pub password: String,
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.username.zeroize();
        self.password.zeroize();
    }
}
pub fn parse_capture(json: &str) -> Option<Capture> {
    if json.len() > 64 * 1024 {
        return None;
    }
    let capture: Capture = serde_json::from_str(json).ok()?;
    validate(&capture.origin, &capture.username, &capture.password).ok()?;
    if origin_from_url(&capture.url).as_deref() != Some(capture.origin.as_str()) {
        return None;
    }
    Some(capture)
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.username.zeroize();
        self.password.zeroize();
    }
}

#[derive(Clone)]
pub struct Metadata {
    pub id: i32,
    pub origin: String,
    pub username: String,
}

struct Entry {
    metadata: Metadata,
    encrypted: EncryptedEntry,
}

pub struct Store {
    path: Option<PathBuf>,
    entries: Vec<Entry>,
    next_id: i32,
}

impl Store {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let document = storage::read_json::<Document>(&path)?.unwrap_or(Document {
            version: 1,
            entries: Vec::new(),
        });
        if document.version != 1 || document.entries.len() > MAX_ENTRIES {
            return Err(invalid_store());
        }
        let mut entries = Vec::new();
        let mut ids = HashSet::new();
        let mut identities = HashSet::new();
        let mut next_id = 1;
        for encrypted in document.entries {
            if encrypted.id <= 0 || !ids.insert(encrypted.id) {
                return Err(invalid_store());
            }
            let secret = decrypt_secret(&encrypted.protected)?;
            validate(&secret.origin, &secret.username, &secret.password)?;
            if origin_from_url(&secret.origin).as_deref() != Some(secret.origin.as_str())
                || !identities.insert((secret.origin.clone(), secret.username.clone()))
            {
                return Err(invalid_store());
            }
            next_id = next_id.max(encrypted.id.checked_add(1).ok_or_else(invalid_store)?);
            entries.push(Entry {
                metadata: Metadata {
                    id: encrypted.id,
                    origin: secret.origin.clone(),
                    username: secret.username.clone(),
                },
                encrypted,
            });
        }
        Ok(Self {
            path: Some(path),
            entries,
            next_id,
        })
    }

    /// Un coffre illisible reste désactivé, au lieu d'écraser silencieusement ses données.
    pub fn unavailable() -> Self {
        Self {
            path: None,
            entries: Vec::new(),
            next_id: 1,
        }
    }
    pub fn available(&self) -> bool {
        self.path.is_some()
    }

    /// Vérifie la présence d'un identifiant pour cette origine sans cloner la liste.
    pub fn has_for_origin(&self, origin: &str) -> bool {
        !origin.is_empty()
            && self
                .entries
                .iter()
                .any(|entry| entry.metadata.origin == origin)
    }

    pub fn list(&self, query: &str, origin: Option<&str>) -> Vec<Metadata> {
        let query = query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|entry| {
                origin.is_none_or(|origin| entry.metadata.origin == origin)
                    && (entry.metadata.origin.to_lowercase().contains(&query)
                        || entry.metadata.username.to_lowercase().contains(&query))
            })
            .map(|entry| entry.metadata.clone())
            .collect()
    }

    pub fn save(&mut self, address: &str, username: &str, password: &str) -> io::Result<()> {
        let origin = origin_from_url(address).ok_or_else(|| {
            io::Error::other("HTTPS requis (HTTP autorisé uniquement en loopback local).")
        })?;
        validate(&origin, username, password)?;
        let existing = self.entries.iter().position(|entry| {
            entry.metadata.origin == origin && entry.metadata.username == username
        });
        if existing.is_none() && self.entries.len() >= MAX_ENTRIES {
            return Err(io::Error::other(
                "Le coffre contient déjà 500 identifiants.",
            ));
        }
        let id = existing
            .map(|index| self.entries[index].metadata.id)
            .unwrap_or(self.next_id);
        let next_id = if existing.is_none() {
            id.checked_add(1).ok_or_else(invalid_store)?
        } else {
            self.next_id
        };
        let secret = Secret {
            origin: origin.clone(),
            username: username.into(),
            password: password.into(),
        };
        let plaintext = Zeroizing::new(serde_json::to_vec(&secret).map_err(|_| invalid_store())?);
        let encrypted = EncryptedEntry {
            id,
            protected: protect(&plaintext)?,
        };
        let mut document = self.document();
        if let Some(index) = existing {
            document.entries[index] = encrypted.clone();
        } else {
            document.entries.push(encrypted.clone());
        }
        self.persist(&document)?;
        let entry = Entry {
            metadata: Metadata {
                id,
                origin,
                username: username.into(),
            },
            encrypted,
        };
        if let Some(index) = existing {
            self.entries[index] = entry;
        } else {
            self.entries.push(entry);
        }
        self.next_id = next_id;
        Ok(())
    }

    pub fn delete(&mut self, id: i32) -> io::Result<()> {
        let mut document = self.document();
        document.entries.retain(|entry| entry.id != id);
        self.persist(&document)?;
        self.entries.retain(|entry| entry.metadata.id != id);
        Ok(())
    }

    /// Vérifier l'origine avant même de déchiffrer le mot de passe.
    pub fn for_site(&self, id: i32, origin: &str) -> io::Result<(String, Zeroizing<String>)> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.metadata.id == id && entry.metadata.origin == origin)
            .ok_or_else(|| io::Error::other("Cet identifiant n'appartient pas au site affiché."))?;
        let secret = decrypt_secret(&entry.encrypted.protected)?;
        if secret.origin != origin || secret.username != entry.metadata.username {
            return Err(invalid_store());
        }
        Ok((
            secret.username.clone(),
            Zeroizing::new(secret.password.clone()),
        ))
    }

    fn document(&self) -> Document {
        Document {
            version: 1,
            entries: self
                .entries
                .iter()
                .map(|entry| entry.encrypted.clone())
                .collect(),
        }
    }
    fn persist(&self, document: &Document) -> io::Result<()> {
        let path = self.path.as_ref().ok_or_else(|| {
            io::Error::other("Coffre indisponible. Le fichier existant est préservé.")
        })?;
        storage::write_json(path, document).map_err(|_| {
            io::Error::other("Sauvegarde du coffre impossible ; aucun changement enregistré.")
        })
    }
}

pub fn origin_from_url(address: &str) -> Option<String> {
    if address.len() > 4096 || !is_allowed_navigation(address) {
        return None;
    }
    let url = url::Url::parse(address).ok()?;
    let loopback = match url.host()? {
        url::Host::Domain(host) => host.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    };
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback) {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

fn validate(origin: &str, username: &str, password: &str) -> io::Result<()> {
    if origin_from_url(origin).is_none()
        || username.trim().is_empty()
        || username.len() > 4096
        || password.is_empty()
        || password.len() > 16384
        || username.contains('\0')
        || password.contains('\0')
    {
        return Err(io::Error::other(
            "Site, identifiant ou mot de passe invalide (identifiant : 4 Ko, mot de passe : 16 Ko maximum).",
        ));
    }
    Ok(())
}

fn invalid_store() -> io::Error {
    io::Error::other("Coffre illisible ou non déchiffrable avec ce compte Windows.")
}

fn decrypt_secret(protected: &str) -> io::Result<Secret> {
    if protected.len() > 64 * 1024 {
        return Err(invalid_store());
    }
    let encrypted = STANDARD.decode(protected).map_err(|_| invalid_store())?;
    let plaintext = crypt(&encrypted, false, ENTROPY)?;
    serde_json::from_slice(&plaintext).map_err(|_| invalid_store())
}

fn protect(plaintext: &[u8]) -> io::Result<String> {
    Ok(STANDARD.encode(&*crypt(plaintext, true, ENTROPY)?))
}

/// Documents privés séparés du coffre des mots de passe par une entropie dédiée.
pub(crate) fn protect_document(input: &[u8], purpose: &[u8]) -> io::Result<String> {
    Ok(STANDARD.encode(&*crypt(input, true, purpose)?))
}
pub(crate) fn unprotect_document(input: &str, purpose: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    let encrypted = STANDARD.decode(input).map_err(|_| invalid_store())?;
    crypt(&encrypted, false, purpose)
}

struct DpapiBuffer(CRYPT_INTEGER_BLOB);
impl Drop for DpapiBuffer {
    fn drop(&mut self) {
        if !self.0.pbData.is_null() {
            // SAFETY: buffer alloué par DPAPI, avec la longueur fournie par Windows.
            unsafe {
                std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize).zeroize();
                let _ = LocalFree(Some(HLOCAL(self.0.pbData.cast())));
            }
        }
    }
}

fn crypt(input: &[u8], encrypt: bool, purpose: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    let length = u32::try_from(input.len()).map_err(|_| invalid_store())?;
    if length == 0 || length > 512 * 1024 {
        return Err(invalid_store());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: length,
        pbData: input.as_ptr().cast_mut(),
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: purpose.len() as u32,
        pbData: purpose.as_ptr().cast_mut(),
    };
    let mut output = DpapiBuffer(CRYPT_INTEGER_BLOB::default());
    // SAFETY: DPAPI lit les buffers d'entrée valides pendant l'appel ; pas de portée machine
    // ni de dialogue implicite. La clé reste gérée par le compte Windows, jamais par l'application.
    unsafe {
        let result = if encrypt {
            CryptProtectData(
                &input,
                w!("SimulNavigator"),
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output.0,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output.0,
            )
        };
        result.map_err(|_| invalid_store())?;
        if output.0.pbData.is_null() {
            return Err(invalid_store());
        }
        Ok(Zeroizing::new(
            std::slice::from_raw_parts(output.0.pbData, output.0.cbData as usize).to_vec(),
        ))
    }
}

pub fn capture_script(origin: &str) -> String {
    let origin = serde_json::to_string(origin).unwrap_or_default();
    format!(
        r#"(() => {{ if (location.origin !== {origin}) return null; {FORM_HELPER}
        const fields = findLoginFields(); if (!fields || fields.username.value.length > 1024 || fields.password.value.length > 4096) return null;
        return {{url: location.href, origin: location.origin, username: fields.username.value, password: fields.password.value}};
    }})()"#
    )
}

pub fn fill_script(origin: &str, username: &str, password: &str) -> Zeroizing<String> {
    let origin = serde_json::to_string(origin).unwrap_or_default();
    let username = Zeroizing::new(serde_json::to_string(username).unwrap_or_default());
    let password = Zeroizing::new(serde_json::to_string(password).unwrap_or_default());
    Zeroizing::new(format!(
        r#"(() => {{ if (location.origin !== {origin}) return false; {FORM_HELPER}
        const fields = findLoginFields(); if (!fields) return false;
        const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setter.call(fields.username, {username}); setter.call(fields.password, {password});
        for (const field of [fields.username, fields.password]) {{ field.dispatchEvent(new Event('input', {{bubbles:true}})); field.dispatchEvent(new Event('change', {{bubbles:true}})); }}
        return true;
    }})()"#,
        username = username.as_str(),
        password = password.as_str()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn directory() -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "mini-nav-credentials-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn origins_are_exact_and_require_secure_transport() {
        assert_eq!(
            origin_from_url("https://EXAMPLE.com:443/login?q=secret#x").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_from_url("http://127.0.0.1:8000/login").as_deref(),
            Some("http://127.0.0.1:8000")
        );
        assert!(origin_from_url("http://[::1]:8000/login").is_some());
        for address in [
            "http://example.com",
            "http://192.168.1.2",
            "https://user:pass@example.com",
            "file:///C:/secret",
            "javascript:alert(1)",
        ] {
            assert!(origin_from_url(address).is_none());
        }
    }

    #[test]
    fn encrypted_credentials_survive_restart_update_delete_and_isolate_origins() {
        let dir = directory();
        let path = dir.join("credentials.json");
        let mut store = Store::open(path.clone()).unwrap();
        store
            .save(
                "https://example.com/login",
                "utilisateur-é",
                "sëcret-\"\\\n-test",
            )
            .unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        for secret in ["utilisateur", "sëcret", "example.com"] {
            assert!(!saved.contains(secret));
        }
        let mut store = Store::open(path.clone()).unwrap();
        let id = store.list("", Some("https://example.com"))[0].id;
        assert_eq!(
            &*store.for_site(id, "https://example.com").unwrap().1,
            "sëcret-\"\\\n-test"
        );
        for origin in [
            "https://sub.example.com",
            "https://example.com:8443",
            "http://example.com",
            "https://example.com.evil.test",
        ] {
            assert!(store.for_site(id, origin).is_err());
        }
        store
            .save("https://example.com", "utilisateur-é", "nouveau-secret")
            .unwrap();
        store
            .save("https://example.com", "autre-compte", "autre-secret")
            .unwrap();
        assert_eq!(store.list("", None).len(), 2);
        assert_eq!(
            &*store.for_site(id, "https://example.com").unwrap().1,
            "nouveau-secret"
        );
        store.delete(id).unwrap();
        assert_eq!(Store::open(path.clone()).unwrap().list("", None).len(), 1);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn corrupted_and_unavailable_vaults_are_preserved() {
        let dir = directory();
        let path = dir.join("credentials.json");
        std::fs::write(
            &path,
            r#"{"version":1,"entries":[{"id":1,"protected":"invalide"}]}"#,
        )
        .unwrap();
        let original = std::fs::read(&path).unwrap();
        assert!(Store::open(path.clone()).is_err());
        assert!(
            Store::unavailable()
                .save("https://example.com", "test", "test")
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert!(decrypt_secret("AAAA").is_err());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn invalid_credentials_never_create_a_file() {
        let dir = directory();
        let path = dir.join("credentials.json");
        let mut store = Store::open(path.clone()).unwrap();
        for (url, username, password) in [
            ("http://example.com", "test", "secret"),
            ("https://example.com", "   ", "secret"),
            ("https://example.com", "test", ""),
            ("https://example.com", "test\0", "secret"),
            ("https://example.com", "test", "secret\0"),
        ] {
            assert!(store.save(url, username, password).is_err());
        }
        assert!(
            store
                .save("https://example.com", &"x".repeat(4097), "secret")
                .is_err()
        );
        assert!(
            store
                .save("https://example.com", "test", &"x".repeat(16385))
                .is_err()
        );
        assert!(store.list("", None).is_empty());
        assert!(!path.exists());
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn failed_writes_leave_memory_and_previous_file_unchanged() {
        let dir = directory();
        let path = dir.join("credentials.json");
        let mut store = Store::open(path.clone()).unwrap();
        store
            .save("https://example.com", "test", "original")
            .unwrap();
        let id = store.list("", None)[0].id;
        let saved = std::fs::read(&path).unwrap();
        store.path = Some(dir.clone()); // Une destination qui est un dossier refuse le remplacement.
        assert!(
            store
                .save("https://example.com", "test", "nouveau")
                .is_err()
        );
        assert!(store.delete(id).is_err());
        assert_eq!(
            &*store.for_site(id, "https://example.com").unwrap().1,
            "original"
        );
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn encrypted_document_rejects_tampering_duplicates_and_unknown_versions() {
        let dir = directory();
        let path = dir.join("credentials.json");
        let mut store = Store::open(path.clone()).unwrap();
        store.save("https://example.com", "test", "secret").unwrap();
        let entry = store.document().entries.pop().unwrap();
        let mut damaged = STANDARD.decode(&entry.protected).unwrap();
        let middle = damaged.len() / 2;
        damaged[middle] ^= 0x80;
        assert!(decrypt_secret(&STANDARD.encode(damaged)).is_err());
        for document in [
            Document {
                version: 2,
                entries: Vec::new(),
            },
            Document {
                version: 1,
                entries: vec![entry.clone(), entry.clone()],
            },
            Document {
                version: 1,
                entries: vec![entry.clone(); MAX_ENTRIES + 1],
            },
            Document {
                version: 1,
                entries: vec![EncryptedEntry { id: 0, ..entry }],
            },
        ] {
            storage::write_json(&path, &document).unwrap();
            let before = std::fs::read(&path).unwrap();
            assert!(Store::open(path.clone()).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn capture_requires_valid_credentials_and_matching_url_origin() {
        assert!(parse_capture(r#"{"url":"https://example.com/login","origin":"https://example.com","username":"test","password":"secret"}"#).is_some());
        for json in [
            "null",
            "{}",
            r#"{"url":"https://other.test/login","origin":"https://example.com","username":"test","password":"secret"}"#,
            r#"{"url":"https://example.com/login","origin":"https://example.com","username":"test","password":""}"#,
        ] {
            assert!(parse_capture(json).is_none());
        }
        assert!(parse_capture(&"x".repeat(64 * 1024 + 1)).is_none());
    }

    #[test]
    fn scripts_escape_secrets_and_never_submit_forms() {
        let password = "\"; window.evil=true; //\\\n";
        let script = fill_script("https://example.com", "test", password);
        assert!(script.contains(&serde_json::to_string(password).unwrap()));
        assert!(script.contains("location.origin !=="));
        assert!(!script.contains(".submit("));
        assert!(!script.contains("requestSubmit"));
    }
}
