//! Clé API de l'assistant : chiffrée par Windows DPAPI et conservée entre les lancements.
//!
//! Le secret n'est jamais écrit en clair, ni journalisé. Le fichier illisible est
//! préservé et la clé est alors redemandée, sans écraser les données existantes.

use crate::{credentials, storage};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
use zeroize::Zeroizing;

const PURPOSE: &[u8] = b"MiniNavigator/api-key/v1";

#[derive(Serialize, Deserialize)]
pub struct Envelope {
    version: u32,
    protected: String,
}

fn invalid() -> io::Error {
    io::Error::other("Clé API illisible ou non déchiffrable avec ce compte Windows.")
}

pub fn validate(key: &str) -> io::Result<()> {
    if key.len() > 8192 || key.chars().any(char::is_control) {
        return Err(io::Error::other(
            "La clé API contient des caractères invalides.",
        ));
    }
    Ok(())
}

/// Prépare l'enveloppe chiffrée confiée au worker de sauvegarde.
pub fn prepare(key: &str) -> io::Result<Envelope> {
    validate(key)?;
    let plaintext = Zeroizing::new(serde_json::to_vec(key).map_err(io::Error::other)?);
    Ok(Envelope {
        version: 1,
        protected: credentials::protect_document(&plaintext, PURPOSE)?,
    })
}

/// `None` signifie « aucune clé enregistrée » ; une erreur signale un fichier illisible.
pub fn load(path: &Path) -> io::Result<Option<Zeroizing<String>>> {
    let Some(envelope) = storage::read_json::<Envelope>(path)? else {
        return Ok(None);
    };
    if envelope.version != 1 {
        return Err(invalid());
    }
    let plaintext = credentials::unprotect_document(&envelope.protected, PURPOSE)?;
    let key: String = serde_json::from_slice(&plaintext).map_err(|_| invalid())?;
    validate(&key)?;
    Ok(Some(Zeroizing::new(key)))
}

/// Une clé vide supprime le fichier chiffré (les services locaux n'en ont pas besoin).
pub fn forget(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_keys_and_accepts_empty_local_keys() {
        assert!(validate("").is_ok());
        assert!(validate("sk-proj-abc").is_ok());
        assert!(validate("a\nb").is_err());
        assert!(validate(&"x".repeat(8193)).is_err());
    }
}
