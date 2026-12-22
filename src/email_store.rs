//! Seuls les comptes et autorisations OAuth sont persistés, dans un document DPAPI.
use crate::{credentials, storage};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, path::PathBuf};
use zeroize::{Zeroize, Zeroizing};

const PURPOSE: &[u8] = b"MiniNavigator/email/v1";
pub const MAX_ACCOUNTS: usize = 20;

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct OAuthConfig {
    pub client_id: String,
    pub client_secret: String,
}
impl Drop for OAuthConfig {
    fn drop(&mut self) {
        self.client_secret.zeroize();
    }
}
impl OAuthConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !self.client_id.ends_with(".apps.googleusercontent.com")
            || self.client_id.len() > 512
            || self
                .client_id
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err("Importez un client OAuth Google de type Application de bureau.".into());
        }
        if self.client_secret.len() > 4096 || self.client_secret.chars().any(char::is_control) {
            return Err("Secret du client OAuth invalide.".into());
        }
        Ok(())
    }
    pub fn from_google_json(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 64 * 1024 {
            return Err("Fichier OAuth trop volumineux.".into());
        }
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| "Fichier OAuth JSON illisible.")?;
        let installed = value
            .get("installed")
            .ok_or("Le client doit être de type Application de bureau, pas Application Web.")?;
        let config = Self {
            client_id: installed
                .get("client_id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .into(),
            client_secret: installed
                .get("client_secret")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .into(),
        };
        config.validate()?;
        Ok(config)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub email: String,
    pub client: OAuthConfig,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: u64,
}
impl Drop for Account {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Document {
    config: OAuthConfig,
    accounts: Vec<Account>,
}
#[derive(Serialize, Deserialize)]
struct Envelope {
    version: u32,
    protected: String,
}

pub struct Store {
    path: Option<PathBuf>,
    document: Document,
}
impl Store {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let document = match storage::read_json::<Envelope>(&path)? {
            None => Document::default(),
            Some(envelope) => {
                if envelope.version != 1 {
                    return Err(invalid());
                }
                let plaintext = credentials::unprotect_document(&envelope.protected, PURPOSE)?;
                let document: Document =
                    serde_json::from_slice(&plaintext).map_err(|_| invalid())?;
                if document.accounts.len() > MAX_ACCOUNTS {
                    return Err(invalid());
                }
                let mut identities = HashSet::new();
                for account in &document.accounts {
                    if !identities.insert(account.email.to_lowercase())
                        || !valid_address(&account.email)
                        || account.client.validate().is_err()
                        || !valid_token(&account.access_token)
                        || !valid_token(&account.refresh_token)
                    {
                        return Err(invalid());
                    }
                }
                if !document.config.client_id.is_empty() && document.config.validate().is_err() {
                    return Err(invalid());
                }
                document
            }
        };
        Ok(Self {
            path: Some(path),
            document,
        })
    }
    pub fn unavailable() -> Self {
        Self {
            path: None,
            document: Document::default(),
        }
    }
    pub fn available(&self) -> bool {
        self.path.is_some()
    }
    pub fn config(&self) -> OAuthConfig {
        self.document.config.clone()
    }
    pub fn accounts(&self) -> Vec<String> {
        self.document
            .accounts
            .iter()
            .map(|a| a.email.clone())
            .collect()
    }
    pub fn account(&self, email: &str) -> Result<Account, String> {
        self.document
            .accounts
            .iter()
            .find(|a| a.email == email)
            .cloned()
            .ok_or_else(|| "Compte absent. Reconnectez-le.".into())
    }
    pub fn set_config(&mut self, config: OAuthConfig) -> Result<(), String> {
        config.validate()?;
        let mut next = self.document.clone();
        next.config = config;
        self.commit(next)
    }
    pub fn upsert(&mut self, account: Account) -> Result<(), String> {
        if !valid_address(&account.email)
            || !valid_token(&account.access_token)
            || !valid_token(&account.refresh_token)
        {
            return Err("Autorisation Google incomplète.".into());
        }
        account.client.validate()?;
        let mut next = self.document.clone();
        if let Some(index) = next
            .accounts
            .iter()
            .position(|a| a.email.eq_ignore_ascii_case(&account.email))
        {
            next.accounts[index] = account;
        } else {
            if next.accounts.len() >= MAX_ACCOUNTS {
                return Err(
                    "20 comptes maximum. Retirez un compte avant d'en ajouter un autre.".into(),
                );
            }
            next.accounts.push(account);
        }
        self.commit(next)
    }
    pub fn remove(&mut self, email: &str) -> Result<(), String> {
        let mut next = self.document.clone();
        next.accounts.retain(|a| a.email != email);
        self.commit(next)
    }
    fn commit(&mut self, next: Document) -> Result<(), String> {
        let path = self
            .path
            .as_ref()
            .ok_or("Coffre Email indisponible. Le fichier existant est préservé.")?;
        let plaintext = Zeroizing::new(
            serde_json::to_vec(&next).map_err(|_| "Sérialisation du coffre Email impossible.")?,
        );
        let protected = credentials::protect_document(&plaintext, PURPOSE)
            .map_err(|_| "Chiffrement du coffre Email impossible.")?;
        storage::write_json(
            path,
            &Envelope {
                version: 1,
                protected,
            },
        )
        .map_err(|_| "Sauvegarde du coffre Email impossible. Aucun changement local enregistré.")?;
        self.document = next;
        Ok(())
    }
}
pub fn valid_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 8192 && !token.chars().any(char::is_control)
}
pub fn valid_address(address: &str) -> bool {
    address.len() <= 254
        && address.is_ascii()
        && !address
            .bytes()
            .any(|c| c.is_ascii_whitespace() || b"\r\n<>,;:\"\\()".contains(&c))
        && address.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
}
fn invalid() -> io::Error {
    io::Error::other("Coffre Email illisible ou non déchiffrable avec ce compte Windows.")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn folder() -> PathBuf {
        let path = PathBuf::from(r"C:\Windows\Temp\opencode").join(format!(
            "email-store-{}-{}",
            std::process::id(),
            crate::email_oauth::random_key().unwrap()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }
    fn config() -> OAuthConfig {
        OAuthConfig {
            client_id: "123-test.apps.googleusercontent.com".into(),
            client_secret: "fake-client-secret".into(),
        }
    }
    fn account(email: &str) -> Account {
        Account {
            email: email.into(),
            client: config(),
            access_token: "fake-access-token".into(),
            refresh_token: "fake-refresh-token".into(),
            expires_at: 9999999999,
        }
    }
    #[test]
    fn desktop_config_import_rejects_web_clients_and_ignores_untrusted_urls() {
        assert!(
            OAuthConfig::from_google_json(
                br#"{"web":{"client_id":"123.apps.googleusercontent.com"}}"#
            )
            .is_err()
        );
        let parsed = OAuthConfig::from_google_json(br#"{"installed":{"client_id":"123.apps.googleusercontent.com","client_secret":"test","token_uri":"https://evil.example","auth_uri":"http://evil.example"}}"#).unwrap();
        assert_eq!(parsed.client_id, "123.apps.googleusercontent.com");
    }
    #[test]
    fn encrypted_accounts_survive_restart_remain_isolated_and_can_be_removed() {
        let folder = folder();
        let path = folder.join("accounts.json");
        let mut store = Store::open(path.clone()).unwrap();
        store.set_config(config()).unwrap();
        store.upsert(account("alice@example.com")).unwrap();
        store.upsert(account("bob@example.com")).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        for secret in [
            "alice@example.com",
            "bob@example.com",
            "fake-client-secret",
            "fake-access-token",
            "fake-refresh-token",
        ] {
            assert!(!raw.contains(secret));
        }
        drop(store);
        let mut store = Store::open(path.clone()).unwrap();
        assert_eq!(
            store.accounts(),
            vec!["alice@example.com", "bob@example.com"]
        );
        let mut alice = store.account("alice@example.com").unwrap();
        alice.access_token = "rotated-token".into();
        store.upsert(alice).unwrap();
        assert_eq!(
            store.account("bob@example.com").unwrap().access_token,
            "fake-access-token"
        );
        store.remove("alice@example.com").unwrap();
        assert_eq!(
            Store::open(path.clone()).unwrap().accounts(),
            vec!["bob@example.com"]
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
    #[test]
    fn corrupted_vault_is_preserved_and_failed_writes_do_not_change_memory() {
        let folder = folder();
        let path = folder.join("accounts.json");
        std::fs::write(&path, b"corrupt").unwrap();
        assert!(Store::open(path.clone()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"corrupt");
        let mut store = Store::open(folder.join("absent").join("accounts.json")).unwrap();
        assert!(store.upsert(account("alice@example.com")).is_err());
        assert!(store.accounts().is_empty());
        assert!(
            Store::unavailable()
                .upsert(account("alice@example.com"))
                .is_err()
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
    #[test]
    fn tokens_and_accounts_are_bounded() {
        assert!(!valid_token(""));
        assert!(!valid_token("bad\r\n"));
        assert!(!valid_address("evil@example.com\r\nBcc:x@y"));
        assert!(!valid_address("a@b@c"));
        let folder = folder();
        let path = folder.join("accounts.json");
        let mut store = Store::open(path.clone()).unwrap();
        for index in 0..MAX_ACCOUNTS {
            store
                .upsert(account(&format!("a{index}@example.com")))
                .unwrap();
        }
        assert!(store.upsert(account("excess@example.com")).is_err());
        assert_eq!(store.accounts().len(), MAX_ACCOUNTS);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
