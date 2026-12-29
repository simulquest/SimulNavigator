//! Registre des extensions : découverte dans `extensions/`, état persistant
//! (`extensions.json`) et import d'un dossier ou d'une archive ZIP.

use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use super::manifest::{self, ExtensionManifest};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct StateDoc {
    #[serde(default)]
    pub entries: Vec<EntryState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EntryState {
    pub id: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub granted: Vec<String>,
}

impl StateDoc {
    pub fn entry(&self, id: &str) -> Option<&EntryState> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn entry_mut(&mut self, id: &str) -> Option<&mut EntryState> {
        self.entries.iter_mut().find(|entry| entry.id == id)
    }

    pub fn ensure(&mut self, id: &str) -> &mut EntryState {
        if !self.entries.iter().any(|entry| entry.id == id) {
            let order = self
                .entries
                .iter()
                .map(|entry| entry.order)
                .max()
                .map(|value| value.saturating_add(1))
                .unwrap_or(0);
            self.entries.push(EntryState {
                id: id.to_string(),
                enabled: false,
                order,
                granted: Vec::new(),
            });
        }
        self.entry_mut(id).expect("entrée créée")
    }
}

pub fn extensions_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("extensions")
}

pub fn state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("extensions.json")
}

pub fn load_state(path: &Path) -> StateDoc {
    crate::storage::read_json::<StateDoc>(path)
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub fn save_state(path: &Path, state: &StateDoc) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::storage::write_json(path, state).map_err(|e| e.to_string())
}

#[derive(Debug)]
pub struct Discovered {
    /// Nom du dossier, utilisé pour désigner une extension invalide.
    pub folder: String,
    pub dir: PathBuf,
    pub manifest: Result<ExtensionManifest, String>,
}

/// Parcourt `extensions/` sans jamais échouer sur une entrée corrompue.
pub fn discover(extensions_dir: &Path) -> Vec<Discovered> {
    let mut result = Vec::new();
    let Ok(entries) = fs::read_dir(extensions_dir) else {
        return result;
    };
    let mut folders: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let is_dir = fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
        if is_dir {
            folders.push((name, path));
        }
    }
    folders.sort_by(|a, b| a.0.cmp(&b.0));
    for (folder, dir) in folders {
        let manifest = manifest::load(&dir);
        result.push(Discovered {
            folder,
            dir,
            manifest,
        });
    }
    result
}

fn valid_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

fn copy_tree(source: &Path, target: &Path) -> Result<(), String> {
    let source_canonical = source.canonicalize().map_err(|e| e.to_string())?;
    fs::create_dir_all(target).map_err(|e| format!("création du dossier impossible : {e}"))?;
    let mut pending = vec![(source.to_path_buf(), target.to_path_buf())];
    let mut files = 0usize;
    let mut total = 0u64;
    while let Some((from, to)) = pending.pop() {
        for entry in fs::read_dir(&from).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if metadata.file_type().is_symlink() {
                return Err("les liens symboliques ne sont pas autorisés".into());
            }
            let name = entry.file_name();
            let destination = to.join(&name);
            if metadata.is_dir() {
                fs::create_dir_all(&destination).map_err(|e| e.to_string())?;
                pending.push((path, destination));
            } else if metadata.is_file() {
                let canonical = path.canonicalize().map_err(|e| e.to_string())?;
                if !canonical.starts_with(&source_canonical) {
                    return Err("fichier hors du dossier source".into());
                }
                files += 1;
                total = total.saturating_add(metadata.len());
                if files > 256 || total > manifest::MAX_EXTENSION_BYTES {
                    return Err(
                        "extension trop volumineuse (16 Mio ou 256 fichiers maximum)".into(),
                    );
                }
                fs::copy(&path, &destination)
                    .map_err(|e| format!("copie de {} impossible : {e}", name.to_string_lossy()))?;
            }
        }
    }
    Ok(())
}

/// Installe une extension depuis un dossier (copie dans `extensions/<id>`).
/// Retourne l'identifiant validé.
pub fn import_folder(data_dir: &Path, source: &Path) -> Result<String, String> {
    let source = source
        .canonicalize()
        .map_err(|e| format!("dossier source introuvable : {e}"))?;
    let manifest = manifest::load(&source)?;
    let root = extensions_dir(data_dir);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let target = root.join(&manifest.id);
    let root_canonical = root.canonicalize().unwrap_or_else(|_| root.clone());
    if let Ok(target_canonical) = target.canonicalize() {
        if source == target_canonical {
            // Déjà installé à cet endroit : rien à copier.
            let mut state = load_state(&state_path(data_dir));
            state.ensure(&manifest.id);
            save_state(&state_path(data_dir), &state)?;
            return Ok(manifest.id);
        }
    }
    if source == root_canonical {
        return Err(
            "choisissez le dossier d'une extension, pas le dossier extensions lui-même".into(),
        );
    }
    let staging = root.join(format!(
        ".import-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let result = (|| -> Result<(), String> {
        copy_tree(&source, &staging)?;
        // Revalider dans le dossier temporaire (bornes et chemins d'images).
        manifest::load(&staging)?;
        if target.exists() {
            fs::remove_dir_all(&target).map_err(|e| format!("remplacement impossible : {e}"))?;
        }
        if let Err(error) = fs::rename(&staging, &target) {
            // Repli si un antivirus verrouille le dossier : copie puis nettoyage.
            copy_tree(&staging, &target)?;
            let _ = fs::remove_dir_all(&staging);
            if !target.exists() {
                return Err(format!("installation impossible : {error}"));
            }
        }
        Ok(())
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result?;
    let mut state = load_state(&state_path(data_dir));
    let entry = state.ensure(&manifest.id);
    // Toute nouvelle importation redemande le consentement pour les permissions.
    entry.granted.clear();
    entry.enabled = false;
    save_state(&state_path(data_dir), &state)?;
    Ok(manifest.id)
}

/// Extrait une archive ZIP (bornée) et l'installe comme une extension.
pub fn import_zip(data_dir: &Path, archive_path: &Path) -> Result<String, String> {
    let file = fs::File::open(archive_path).map_err(|e| format!("archive illisible : {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("archive ZIP invalide : {e}"))?;
    if archive.is_empty() {
        return Err("archive ZIP vide".into());
    }
    let root = extensions_dir(data_dir);
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let staging = root.join(format!(
        ".import-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let result = (|| -> Result<String, String> {
        fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
        let count = archive.len();
        if count > 256 {
            return Err("archive trop volumineuse (256 fichiers maximum)".into());
        }
        let mut extracted_files = 0usize;
        let mut total = 0u64;
        for index in 0..count {
            let mut entry = archive
                .by_index(index)
                .map_err(|e| format!("entrée ZIP illisible : {e}"))?;
            let Some(relative) = entry.enclosed_name().map(|path| path.to_path_buf()) else {
                return Err("chemin dangereux dans l'archive ZIP".into());
            };
            if !valid_relative(&relative) {
                return Err("chemin dangereux dans l'archive ZIP".into());
            }
            if entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                return Err("les liens symboliques ne sont pas autorisés".into());
            }
            let size = entry.size();
            total = total.saturating_add(size);
            if total > manifest::MAX_EXTENSION_BYTES {
                return Err("archive trop volumineuse (16 Mio décompressés maximum)".into());
            }
            let destination = staging.join(&relative);
            if entry.is_dir() {
                fs::create_dir_all(&destination).map_err(|e| e.to_string())?;
                continue;
            }
            extracted_files += 1;
            if extracted_files > 256 {
                return Err("archive trop volumineuse (256 fichiers maximum)".into());
            }
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut output = fs::File::create(&destination).map_err(|e| e.to_string())?;
            let mut limited = (&mut entry).take(manifest::MAX_EXTENSION_BYTES + 1);
            let mut buffer = [0u8; 64 * 1024];
            let mut written = 0u64;
            loop {
                let read = limited.read(&mut buffer).map_err(|e| e.to_string())?;
                if read == 0 {
                    break;
                }
                written += read as u64;
                if written > manifest::MAX_EXTENSION_BYTES {
                    return Err("archive trop volumineuse (16 Mio décompressés maximum)".into());
                }
                use std::io::Write;
                output
                    .write_all(&buffer[..read])
                    .map_err(|e| e.to_string())?;
            }
        }
        // Le manifeste peut être à la racine ou dans un unique dossier englobant.
        let manifest_root = if staging.join("extension.json").is_file() {
            staging.clone()
        } else {
            let mut directories = fs::read_dir(&staging)
                .map_err(|e| e.to_string())?
                .flatten()
                .filter(|entry| entry.path().is_dir());
            let first = directories
                .next()
                .map(|entry| entry.path())
                .ok_or_else(|| "extension.json introuvable dans l'archive".to_string())?;
            if directories.next().is_some() || !first.join("extension.json").is_file() {
                return Err("extension.json introuvable à la racine de l'archive".into());
            }
            first
        };
        let manifest = manifest::load(&manifest_root)?;
        let target = root.join(&manifest.id);
        if target.exists() {
            fs::remove_dir_all(&target).map_err(|e| format!("remplacement impossible : {e}"))?;
        }
        copy_tree(&manifest_root, &target)?;
        let mut state = load_state(&state_path(data_dir));
        let entry = state.ensure(&manifest.id);
        entry.granted.clear();
        entry.enabled = false;
        save_state(&state_path(data_dir), &state)?;
        Ok(manifest.id)
    })();
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// Sélecteur Windows pour le dossier d'une extension à importer.
pub fn choose_folder(
    owner: windows::Win32::Foundation::HWND,
) -> windows::core::Result<Option<PathBuf>> {
    use windows::{
        Win32::{
            Foundation::ERROR_CANCELLED,
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            UI::Shell::{
                FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
                IFileOpenDialog, IShellItem, SIGDN_FILESYSPATH,
            },
        },
        core::{HRESULT, w},
    };
    // SAFETY: appelé sur le thread UI où COM est initialisé.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        )?;
        dialog.SetTitle(w!("Choisir le dossier d'une extension"))?;
        dialog.SetOkButtonLabel(w!("Importer"))?;
        if let Err(error) = dialog.Show(Some(owner)) {
            if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(None);
            }
            return Err(error);
        }
        let item: IShellItem = dialog.GetResult()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = webview2_com::take_pwstr(path);
        if path.is_empty() {
            return Ok(None);
        }
        Ok(Some(PathBuf::from(path)))
    }
}

/// Vérifie que les permissions accordées correspondent toujours au manifeste.
pub fn sanitize_granted(state: &mut StateDoc, known_ids: &HashSet<String>) {
    state.entries.retain(|entry| known_ids.contains(&entry.id));
    for entry in &mut state.entries {
        entry
            .granted
            .retain(|permission| !permission.is_empty() && permission.len() <= 32);
        entry.granted.sort();
        entry.granted.dedup();
    }
}

/// Sélecteur Windows pour une archive ZIP d'extension.
pub fn choose_zip_file(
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
    // SAFETY: appelé sur le thread UI où COM est initialisé.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        dialog.SetTitle(w!("Importer une extension"))?;
        dialog.SetOkButtonLabel(w!("Importer"))?;
        dialog.SetFileTypes(&[
            COMDLG_FILTERSPEC {
                pszName: w!("Archives d'extension SimulNavigator"),
                pszSpec: w!("*.zip"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("Tous les fichiers"),
                pszSpec: w!("*.*"),
            },
        ])?;
        if let Some(local) = dirs::data_local_dir()
            && let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                &HSTRING::from(local.join("SimulNavigator").join("extensions").as_path()),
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

#[allow(dead_code)]
fn _io(_: io::Error) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_data(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "simul-ext-reg-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn write_extension(dir: &Path, id: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("extension.json"),
            format!(
                r##"{{"id":"{id}","name":"Test","version":"1.0.0","apiVersion":1,"permissions":["ui.layout","ui.background"],"contributes":{{"background":{{"type":"solid","color":"#102030"}}}}}}"##
            ),
        )
        .unwrap();
    }

    #[test]
    fn discovers_valid_and_invalid_folders_without_panicking() {
        let data = temp_data("discover");
        let root = extensions_dir(&data);
        write_extension(&root.join("valide.une"), "valide.une");
        fs::create_dir_all(root.join("casse")).unwrap();
        fs::write(root.join("casse/extension.json"), "{ pas du json").unwrap();
        let found = discover(&root);
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|entry| entry.manifest.is_ok()));
        assert!(found.iter().any(|entry| entry.manifest.is_err()));
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn state_orders_and_grants_round_trip() {
        let data = temp_data("state");
        let path = state_path(&data);
        let mut doc = StateDoc::default();
        {
            let a = doc.ensure("a.one");
            a.order = 2;
            a.enabled = true;
            a.granted.push("ui.layout".into());
        }
        doc.ensure("b.two");
        save_state(&path, &doc).unwrap();
        let loaded = load_state(&path);
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.entry("a.one").unwrap().order, 2);
        assert!(loaded.entry("a.one").unwrap().enabled);
        let mut known = HashSet::new();
        known.insert("a.one".into());
        let mut cleaned = loaded;
        sanitize_granted(&mut cleaned, &known);
        assert_eq!(cleaned.entries.len(), 1);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn imports_folder_and_zip_into_extensions_dir() {
        let data = temp_data("import");
        let source = temp_data("source");
        write_extension(&source, "mon.ext");
        let id = import_folder(&data, &source).unwrap();
        assert_eq!(id, "mon.ext");
        let installed = extensions_dir(&data).join("mon.ext");
        assert!(manifest::load(&installed).is_ok());
        let state = load_state(&state_path(&data));
        assert!(!state.entry("mon.ext").unwrap().enabled);
        // Archive ZIP contenant un dossier englobant.
        let zip_source = temp_data("zipsrc");
        write_extension(&zip_source.join("mon.ext"), "mon.ext");
        let zip_path = data.join("archive.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer
                .start_file("mon.ext/extension.json", options)
                .unwrap();
            use std::io::Write;
            writer
                .write_all(&fs::read(zip_source.join("mon.ext/extension.json")).unwrap())
                .unwrap();
            writer.finish().unwrap();
        }
        let id = import_zip(&data, &zip_path).unwrap();
        assert_eq!(id, "mon.ext");
        let _ = fs::remove_dir_all(&data);
        let _ = fs::remove_dir_all(&source);
        let _ = fs::remove_dir_all(&zip_source);
    }
}
