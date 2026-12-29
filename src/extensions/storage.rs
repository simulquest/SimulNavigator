//! Stockage borné par extension : `extensions-data/<id>/storage.json`.
//!
//! Le worker JS ne touche jamais le disque : il lit et modifie une copie en
//! mémoire partagée, que le thread principal persiste après chaque lot.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_STORAGE_ENTRY_BYTES: usize = 16 * 1024;
pub const MAX_STORAGE_TOTAL_BYTES: usize = 64 * 1024;
pub const MAX_STORAGE_KEYS: usize = 128;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    data: BTreeMap<String, Value>,
}

impl Store {
    pub fn path(data_dir: &Path, extension_id: &str) -> PathBuf {
        data_dir
            .join("extensions-data")
            .join(extension_id)
            .join("storage.json")
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match crate::storage::read_json::<Store>(path) {
            Ok(store) => Ok(store.unwrap_or_default()),
            Err(error) => Err(format!("stockage illisible : {error}")),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        crate::storage::write_json(path, self)
    }

    fn total_bytes(&self) -> usize {
        self.data
            .iter()
            .map(|(key, value)| key.len() + serde_json::to_vec(value).map(|v| v.len()).unwrap_or(0))
            .sum()
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.data.get(key).cloned()
    }

    pub fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        validate_key(key)?;
        let serialized = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        if key.len() + serialized.len() > MAX_STORAGE_ENTRY_BYTES {
            return Err(format!(
                "entrée « {key} » trop volumineuse ({} octets max)",
                MAX_STORAGE_ENTRY_BYTES
            ));
        }
        let previous = self.data.get(key).cloned();
        self.data.insert(key.to_string(), value);
        if self.data.len() > MAX_STORAGE_KEYS {
            self.restore(key, previous);
            return Err(format!("stockage plein ({MAX_STORAGE_KEYS} clés maximum)"));
        }
        if self.total_bytes() > MAX_STORAGE_TOTAL_BYTES {
            self.restore(key, previous);
            return Err(format!(
                "stockage plein ({} octets maximum)",
                MAX_STORAGE_TOTAL_BYTES
            ));
        }
        Ok(())
    }

    fn restore(&mut self, key: &str, previous: Option<Value>) {
        match previous {
            Some(value) => {
                self.data.insert(key.to_string(), value);
            }
            None => {
                self.data.remove(key);
            }
        }
    }

    pub fn remove(&mut self, key: &str) -> Result<bool, String> {
        validate_key(key)?;
        Ok(self.data.remove(key).is_some())
    }

    #[allow(dead_code)]
    pub fn keys(&self) -> Vec<String> {
        self.data.keys().cloned().collect()
    }
}

pub fn validate_key(key: &str) -> Result<(), String> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed != key {
        return Err("clé de stockage vide ou avec espaces parasites".into());
    }
    if key.chars().count() > 64 {
        return Err("clé de stockage trop longue (64 caractères max)".into());
    }
    if key
        .chars()
        .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
    {
        return Err("clé de stockage invalide (lettres, chiffres, . _ -)".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_round_trip_with_bounds() {
        let mut store = Store::default();
        assert!(store.get("theme").is_none());
        store.set("theme", json!({"dark": true, "n": 2})).unwrap();
        assert_eq!(store.get("theme").unwrap()["n"], 2);
        assert!(store.remove("theme").unwrap());
        assert!(!store.remove("theme").unwrap());
        assert!(store.set("", json!(1)).is_err());
        assert!(store.set("cle avec espace", json!(1)).is_err());
        assert!(store.set("../evasion", json!(1)).is_err());
        let huge = "x".repeat(MAX_STORAGE_ENTRY_BYTES + 1);
        assert!(store.set("gros", json!(huge)).is_err());
    }

    #[test]
    fn total_budget_is_enforced_without_corrupting_previous_value() {
        let mut store = Store::default();
        store.set("a", json!("ok")).unwrap();
        for index in 0..10 {
            let _ = store.set(&format!("k{index}"), json!("x".repeat(12 * 1024)));
        }
        let total = store.total_bytes();
        assert!(total <= MAX_STORAGE_TOTAL_BYTES);
        assert!(store.get("a").is_some());
    }

    #[test]
    fn persisting_and_reloading_keeps_values() {
        let dir = std::env::temp_dir().join(format!(
            "simul-ext-storage-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = Store::path(&dir, "moi.test");
        let mut store = Store::default();
        store.set("compteur", json!(3)).unwrap();
        store.save(&path).unwrap();
        let reloaded = Store::load(&path).unwrap();
        assert_eq!(reloaded.get("compteur"), Some(json!(3)));
        let _ = fs::remove_dir_all(&dir);
    }
}
