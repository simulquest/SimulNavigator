//! Données applicatives locales, indépendantes du cache WebView2.

use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

pub fn data_directory() -> io::Result<PathBuf> {
    let environment = std::env::var_os("SIMUL_NAVIGATOR_DATA_DIR")
        .or_else(|| std::env::var_os("MINI_NAVIGATOR_DATA_DIR"));
    let directory = environment
        .clone()
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|dir| dir.join("SimulNavigator")))
        .ok_or_else(|| io::Error::other("Dossier AppData local introuvable."))?;
    fs::create_dir_all(&directory)?;
    // Les données de l'ancien MiniNavigator sont conservées : copie unique au premier lancement.
    if environment.is_none() {
        migrate_legacy(&directory)?;
    }
    Ok(directory)
}

fn migrate_legacy(directory: &Path) -> io::Result<()> {
    let marker = directory.join(".simulnavigator-migrated");
    if marker.exists() {
        return Ok(());
    }
    let old = match dirs::data_local_dir() {
        Some(local) => local.join("MiniNavigator"),
        None => return Ok(()),
    };
    if old.is_dir() {
        for entry in fs::read_dir(&old)? {
            let entry = entry?;
            let destination = directory.join(entry.file_name());
            if !destination.exists() {
                let _ = fs::rename(entry.path(), destination);
            }
        }
    }
    let _ = fs::write(marker, b"");
    Ok(())
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut data = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::other("Fichier de données trop volumineux."));
    }
    serde_json::from_slice(&data)
        .map(Some)
        .map_err(io::Error::other)
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let data = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    if data.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::other("Fichier de données trop volumineux."));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = path.with_extension(format!("{}.{}.tmp", std::process::id(), nonce));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_json_supports_replacement_and_preserves_invalid_files() {
        let dir = PathBuf::from(r"C:\Windows\Temp\opencode").join(format!(
            "mini-nav-storage-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test.json");
        assert_eq!(read_json::<Vec<String>>(&path).unwrap(), None);
        write_json(&path, &vec!["premier"]).unwrap();
        write_json(&path, &vec!["deuxième"]).unwrap();
        assert_eq!(
            read_json::<Vec<String>>(&path).unwrap().unwrap(),
            vec!["deuxième"]
        );
        fs::write(&path, "document invalide").unwrap();
        assert!(read_json::<Vec<String>>(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "document invalide");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
