//! Dialogues natifs. Pièces jointes enregistrées, jamais ouvertes automatiquement.
use crate::{
    downloads,
    email_mime::{Attachment, MAX_ATTACHMENTS_BYTES},
};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{
            FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
            FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH,
        },
    },
    core::{HRESULT, HSTRING},
};

pub fn choose(owner: HWND, save_name: Option<&str>) -> Result<Option<PathBuf>, String> {
    // SAFETY: appartement COM initialisé par main, indépendamment de WebView2.
    unsafe {
        let result = if let Some(name) = save_name {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
                    .map_err(|_| "Dialogue de fichier indisponible.")?;
            dialog
                .SetOptions(
                    dialog
                        .GetOptions()
                        .map_err(|_| "Options de fichier indisponibles.")?
                        | FOS_FORCEFILESYSTEM
                        | FOS_PATHMUSTEXIST
                        | FOS_OVERWRITEPROMPT,
                )
                .map_err(|_| "Options de fichier indisponibles.")?;
            dialog
                .SetFileName(&HSTRING::from(downloads::safe_filename(name)))
                .map_err(|_| "Nom de fichier invalide.")?;
            match dialog.Show(Some(owner)) {
                Ok(()) => dialog.GetResult(),
                Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
                Err(_) => return Err("Dialogue de fichier impossible.".into()),
            }
        } else {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                    .map_err(|_| "Dialogue de fichier indisponible.")?;
            dialog
                .SetOptions(
                    dialog
                        .GetOptions()
                        .map_err(|_| "Options de fichier indisponibles.")?
                        | FOS_FORCEFILESYSTEM
                        | FOS_PATHMUSTEXIST
                        | FOS_FILEMUSTEXIST,
                )
                .map_err(|_| "Options de fichier indisponibles.")?;
            match dialog.Show(Some(owner)) {
                Ok(()) => dialog.GetResult(),
                Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => return Ok(None),
                Err(_) => return Err("Dialogue de fichier impossible.".into()),
            }
        }
        .map_err(|_| "Fichier sélectionné indisponible.")?;
        let path = result
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(|_| "Chemin de fichier indisponible.")?;
        Ok(Some(PathBuf::from(webview2_com::take_pwstr(path))))
    }
}
pub fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|_| "Fichier inaccessible.")?;
    if !file
        .metadata()
        .map_err(|_| "Informations du fichier indisponibles.")?
        .is_file()
    {
        return Err("Sélectionnez un fichier ordinaire.".into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Lecture du fichier impossible.")?;
    if bytes.len() > limit {
        return Err("Fichier trop volumineux.".into());
    }
    Ok(bytes)
}
pub fn attachment(path: &Path) -> Result<Attachment, String> {
    Ok(Attachment {
        name: downloads::safe_filename(&path.file_name().unwrap_or_default().to_string_lossy()),
        data: read(path, MAX_ATTACHMENTS_BYTES)?.into(),
    })
}
pub fn save(path: &Path, attachment: &Attachment) -> Result<(), String> {
    // Le dialogue Windows a confirmé l'écrasement éventuel ; écriture atomique dans le même dossier.
    let temporary = path.with_extension(format!(
        "mini-nav-{}.tmp",
        crate::email_oauth::random_key()?
    ));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(&attachment.data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
        return Err(
            "Enregistrement de la pièce jointe impossible. Le fichier existant est préservé."
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attachment_reads_are_bounded_and_saves_replace_atomically() {
        let folder = PathBuf::from(r"C:\Windows\Temp\opencode").join(format!(
            "email-files-{}",
            crate::email_oauth::random_key().unwrap()
        ));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("attachment.txt");
        fs::write(&path, b"previous").unwrap();
        assert!(read(&path, 3).is_err());
        assert!(read(&folder, 100).is_err());
        assert_eq!(attachment(&path).unwrap().data.as_ref(), b"previous");
        let attachment = Attachment {
            name: "ignored-name.txt".into(),
            data: b"new content".to_vec().into(),
        };
        save(&path, &attachment).unwrap();
        assert_eq!(
            fs::read(&path).unwrap().as_slice(),
            attachment.data.as_ref()
        );
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert!(save(&folder.join("absent").join("attachment.txt"), &attachment).is_err());
        assert_eq!(
            fs::read(&path).unwrap().as_slice(),
            attachment.data.as_ref()
        );
        fs::remove_file(path).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}
