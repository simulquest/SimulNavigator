//! Téléchargements WebView2 sur le thread UI ; aucun fichier n'est exécuté automatiquement.

use std::{
    cell::{Cell, RefCell},
    io,
    path::{Path, PathBuf},
    rc::Rc,
};
use webview2_com::{
    BytesReceivedChangedEventHandler, DownloadStartingEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON,
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED,
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
        COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, ICoreWebView2_4, ICoreWebView2DownloadOperation,
        ICoreWebView2DownloadStartingEventArgs,
    },
    StateChangedEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::{
                FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
                IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
                ShellExecuteW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HRESULT, HSTRING, Interface, PCWSTR, PWSTR, w},
};
use wry::{WebView, WebViewExtWindows};

use crate::{BrowserWindow, DownloadRow};

pub struct Downloads {
    directory: RefCell<PathBuf>,
    entries: RefCell<Vec<Download>>,
    next_id: Cell<i32>,
    warning: RefCell<Option<String>>,
    notify_timer: slint::Timer,
}

struct Download {
    id: i32,
    path: PathBuf,
    operation: Option<ICoreWebView2DownloadOperation>,
    cached: Option<DownloadRow>,
    dirty: Rc<Cell<bool>>,
    bytes_token: Option<i64>,
    state_token: Option<i64>,
}

impl Download {
    fn release_operation(&mut self) {
        let Some(operation) = self.operation.take() else {
            return;
        };
        // SAFETY: opérations et inscriptions libérées sur leur thread COM propriétaire.
        unsafe {
            if let Some(token) = self.bytes_token.take() {
                let _ = operation.remove_BytesReceivedChanged(token);
            }
            if let Some(token) = self.state_token.take() {
                let _ = operation.remove_StateChanged(token);
            }
        }
    }
}
impl Drop for Download {
    fn drop(&mut self) {
        self.release_operation();
    }
}

impl Downloads {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory: RefCell::new(directory),
            entries: RefCell::new(Vec::new()),
            next_id: Cell::new(1),
            warning: RefCell::new(None),
            notify_timer: slint::Timer::default(),
        }
    }

    pub fn directory(&self) -> PathBuf {
        self.directory.borrow().clone()
    }
    pub(crate) fn has_active(&self) -> bool {
        self.entries.borrow().iter().any(|e| e.operation.is_some())
    }

    fn schedule_notify(self: &Rc<Self>, ui: &slint::Weak<BrowserWindow>, urgent: bool) {
        if self.notify_timer.running() && !urgent {
            return;
        }
        let ui = ui.clone();
        self.notify_timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(if urgent { 0 } else { 250 }),
            move || {
                if let Some(ui) = ui.upgrade() {
                    ui.invoke_downloads_changed();
                }
            },
        );
    }

    pub fn set_directory(&self, path: &Path) -> io::Result<()> {
        validate_directory(path)?;
        *self.directory.borrow_mut() = path.to_path_buf();
        Ok(())
    }

    pub fn bind(
        self: &Rc<Self>,
        content: &WebView,
        ui: slint::Weak<BrowserWindow>,
    ) -> windows::core::Result<()> {
        let weak = Rc::downgrade(self);
        let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            // SAFETY: callback WebView2 sur le thread UI. Le dialogue natif de téléchargement
            // est remplacé, sans modifier les protections de sécurité de WebView2.
            unsafe {
                args.SetHandled(true)?;
            }
            if let Some(downloads) = weak.upgrade() {
                if let Err(error) = downloads.start(&args, &ui) {
                    unsafe {
                        args.SetCancel(true)?;
                    }
                    *downloads.warning.borrow_mut() =
                        Some(format!("Téléchargement refusé : {error}"));
                }
                downloads.schedule_notify(&ui, true);
            } else {
                unsafe {
                    args.SetCancel(true)?;
                }
            }
            Ok(())
        }));
        let mut token = 0;
        // Le moteur conserve le handler, qui ne conserve que des références faibles.
        unsafe {
            let core: ICoreWebView2_4 = content.controller().CoreWebView2()?.cast()?;
            core.add_DownloadStarting(&handler, &mut token)
        }
    }

    fn start(
        self: &Rc<Self>,
        args: &ICoreWebView2DownloadStartingEventArgs,
        ui: &slint::Weak<BrowserWindow>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let directory = self.directory();
        validate_directory(&directory)?;
        // SAFETY: arguments COM valides pendant le callback, sur le thread UI.
        let mut suggested = PWSTR::null();
        unsafe {
            args.ResultFilePath(&mut suggested)?;
        }
        let suggested = PathBuf::from(take_pwstr(suggested));
        let name = safe_filename(
            suggested
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(""),
        );
        let path = unique_destination(&directory, &name, |candidate| {
            self.entries.borrow().iter().any(|entry| {
                entry.path.to_string_lossy().to_lowercase()
                    == candidate.to_string_lossy().to_lowercase()
            })
        })?;
        let operation = unsafe { args.DownloadOperation()? };
        let mut entry = Download {
            id: self.next_id.get(),
            path,
            operation: Some(operation.clone()),
            cached: None,
            dirty: Rc::new(Cell::new(true)),
            bytes_token: None,
            state_token: None,
        };
        let weak = Rc::downgrade(self);
        let dirty = entry.dirty.clone();
        let ui_bytes = ui.clone();
        let bytes = BytesReceivedChangedEventHandler::create(Box::new(move |_, _| {
            dirty.set(true);
            if let Some(downloads) = weak.upgrade() {
                downloads.schedule_notify(&ui_bytes, false);
            }
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let dirty = entry.dirty.clone();
        let ui_state = ui.clone();
        let state = StateChangedEventHandler::create(Box::new(move |_, _| {
            dirty.set(true);
            if let Some(downloads) = weak.upgrade() {
                downloads.schedule_notify(&ui_state, true);
            }
            Ok(())
        }));
        unsafe {
            let mut token = 0;
            operation.add_BytesReceivedChanged(&bytes, &mut token)?;
            entry.bytes_token = Some(token);
            let mut token = 0;
            operation.add_StateChanged(&state, &mut token)?;
            entry.state_token = Some(token);
            args.SetResultFilePath(&HSTRING::from(entry.path.as_path()))?;
        }
        self.next_id.set(self.next_id.get().wrapping_add(1));
        self.entries.borrow_mut().insert(0, entry);
        *self.warning.borrow_mut() = None;
        Ok(())
    }

    pub fn cancel(&self, id: i32) -> windows::core::Result<()> {
        // Ne pas conserver un emprunt RefCell pendant un appel susceptible d'émettre un événement.
        let operation = self
            .entries
            .borrow()
            .iter()
            .find(|entry| entry.id == id)
            .and_then(|entry| entry.operation.clone());
        if let Some(operation) = operation
            && is_active(&operation)
        {
            unsafe {
                operation.Cancel()?;
            }
        }
        Ok(())
    }

    pub fn rows(&self) -> Vec<DownloadRow> {
        // Élaguer aussi lors des changements d'état : plusieurs transferts peuvent
        // se terminer sans qu'un nouveau téléchargement soit démarré.
        let mut entries = self.entries.borrow_mut();
        let rows: Vec<_> = entries
            .iter_mut()
            .map(|entry| {
                if !entry.dirty.replace(false)
                    && let Some(row) = &entry.cached
                {
                    return row.clone();
                }
                let Some(operation) = entry.operation.clone() else {
                    return entry
                        .cached
                        .clone()
                        .expect("transfert terminé mis en cache");
                };
                let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                let mut received = 0;
                let mut total = 0;
                let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
                unsafe {
                    let _ = operation.State(&mut state);
                    let _ = operation.BytesReceived(&mut received);
                    let _ = operation.TotalBytesToReceive(&mut total);
                    let _ = operation.InterruptReason(&mut reason);
                }
                let active = state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                let complete = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
                let cancelled = state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED
                    && reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED;
                let details = if complete {
                    format!("Terminé · {}", format_bytes(received))
                } else if cancelled {
                    "Annulé".into()
                } else if !active {
                    format!(
                        "Interrompu ou bloqué par WebView2 (code {}) · {} reçus",
                        reason.0,
                        format_bytes(received)
                    )
                } else if total > 0 {
                    format!(
                        "En cours · {:.0} % · {} / {}",
                        progress(received, total, false) * 100.0,
                        format_bytes(received),
                        format_bytes(total)
                    )
                } else {
                    format!(
                        "En cours · {} reçus · taille inconnue",
                        format_bytes(received)
                    )
                };
                let row = DownloadRow {
                    id: entry.id,
                    name: entry
                        .cached
                        .as_ref()
                        .map(|row| row.name.clone())
                        .unwrap_or_else(|| {
                            entry
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .as_ref()
                                .into()
                        }),
                    path: entry
                        .cached
                        .as_ref()
                        .map(|row| row.path.clone())
                        .unwrap_or_else(|| entry.path.to_string_lossy().as_ref().into()),
                    details: details.into(),
                    progress: progress(received, total, complete),
                    known_size: total > 0 || complete,
                    active,
                    failed: !active && !complete,
                };
                entry.cached = Some(row.clone());
                if !active {
                    entry.release_operation();
                }
                row
            })
            .collect();
        let mut finished = 0;
        entries.retain(|entry| {
            if entry.operation.is_some() {
                return true;
            }
            finished += 1;
            finished <= 100
        });
        let mut finished = 0;
        rows.into_iter()
            .filter(|row| {
                if row.active {
                    return true;
                }
                finished += 1;
                finished <= 100
            })
            .collect()
    }

    pub fn warning(&self) -> Option<String> {
        self.warning.borrow().clone()
    }
}

fn is_active(operation: &ICoreWebView2DownloadOperation) -> bool {
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
    unsafe {
        let _ = operation.State(&mut state);
    }
    state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS
}

pub fn default_directory(data_dir: &Path) -> PathBuf {
    dirs::download_dir().unwrap_or_else(|| data_dir.join("Downloads"))
}

fn validate_directory(path: &Path) -> io::Result<()> {
    if !path.is_absolute() {
        return Err(io::Error::other(
            "Choisissez un chemin de dossier absolu (ex. C:\\Users\\…\\Downloads).",
        ));
    }
    std::fs::create_dir_all(path)?;
    if !path.is_dir() {
        return Err(io::Error::other("La destination n'est pas un dossier."));
    }
    // Vérifier l'écriture avant d'accepter la préférence, sans toucher aux fichiers existants.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let probe = path.join(format!(
        ".simulnavigator-{}-{nonce}.tmp",
        std::process::id()
    ));
    drop(
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?,
    );
    std::fs::remove_file(probe)
}

pub(crate) fn safe_filename(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|ch| !ch.is_control() && !"<>:\"/\\|?*".contains(*ch))
        .take(180)
        .collect();
    let name = name.trim().trim_end_matches(['.', ' ']);
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if name.is_empty()
        || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
    {
        "telechargement.bin".into()
    } else {
        name.into()
    }
}

fn unique_destination(
    directory: &Path,
    name: &str,
    reserved: impl Fn(&Path) -> bool,
) -> io::Result<PathBuf> {
    let filename = Path::new(name);
    let stem = filename.file_stem().unwrap_or_default().to_string_lossy();
    let extension = filename
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    for number in 0..10_000 {
        let candidate = directory.join(if number == 0 {
            name.into()
        } else {
            format!("{stem} ({number}){extension}")
        });
        if !candidate.try_exists()? && !reserved(&candidate) {
            return Ok(candidate);
        }
    }
    Err(io::Error::other("Trop de fichiers portent déjà ce nom."))
}

fn progress(received: i64, total: i64, complete: bool) -> f32 {
    if complete {
        1.0
    } else if total > 0 {
        (received.max(0) as f64 / total as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

fn format_bytes(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    for (size, unit) in [
        (1024.0_f64.powi(3), "Go"),
        (1024.0_f64.powi(2), "Mo"),
        (1024.0, "Ko"),
    ] {
        if bytes >= size {
            return format!("{:.1} {unit}", bytes / size).replace('.', ",");
        }
    }
    format!("{bytes:.0} o")
}

pub fn choose_directory(owner: HWND, current: &Path) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: appelé sur le thread UI où WebView2 a initialisé COM ; dialogue propriétaire modal.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        )?;
        dialog.SetTitle(w!("Dossier des téléchargements"))?;
        dialog.SetOkButtonLabel(w!("Choisir ce dossier"))?;
        if let Ok(folder) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(current), None)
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
        Ok(Some(PathBuf::from(take_pwstr(path))))
    }
}

pub fn open_directory(owner: HWND, path: &Path) -> io::Result<()> {
    if !path.is_absolute() || !path.is_dir() {
        return Err(io::Error::other("Dossier introuvable."));
    }
    // Ouvrir uniquement le dossier, jamais un exécutable ni une commande fournie par un site.
    let result = unsafe {
        ShellExecuteW(
            Some(owner),
            w!("open"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(io::Error::other(
            "Impossible d'ouvrir le dossier dans l'Explorateur.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_handles_unknown_sizes_completion_and_out_of_range_values() {
        assert_eq!(progress(50, 100, false), 0.5);
        assert_eq!(progress(50, -1, false), 0.0);
        assert_eq!(progress(0, 0, true), 1.0);
        assert_eq!(progress(-10, 100, false), 0.0);
        assert_eq!(progress(i64::MAX, 10, false), 1.0);
        assert_eq!(format_bytes(0), "0 o");
        assert_eq!(format_bytes(1536), "1,5 Ko");
        assert_eq!(format_bytes(1024 * 1024), "1,0 Mo");
    }

    #[test]
    fn filenames_are_safe_on_windows() {
        assert_eq!(safe_filename("rapport été.pdf"), "rapport été.pdf");
        for name in ["", "..", "CON", "nul.txt", "LPT1.pdf", "COM9", "CONOUT$"] {
            assert_eq!(safe_filename(name), "telechargement.bin");
        }
        assert_eq!(safe_filename("a:b?.txt. "), "ab.txt");
        assert!(!safe_filename("../../evil.exe").contains(['/', '\\', ':']));
        assert!(safe_filename(&"é".repeat(200)).chars().count() <= 180);
    }

    #[test]
    fn destination_validation_and_collision_handling_preserve_existing_files() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = PathBuf::from(r"C:\Windows\Temp\opencode")
            .join(format!("mini-nav-downloads-{}-{nonce}", std::process::id()));
        assert!(validate_directory(Path::new("relative-folder")).is_err());
        validate_directory(&directory).unwrap();
        std::fs::write(directory.join("rapport.txt"), "à conserver").unwrap();
        let target = unique_destination(&directory, "rapport.txt", |path| {
            path == directory.join("rapport (1).txt")
        })
        .unwrap();
        assert_eq!(target, directory.join("rapport (2).txt"));
        assert_eq!(
            std::fs::read_to_string(directory.join("rapport.txt")).unwrap(),
            "à conserver"
        );
        assert!(validate_directory(&directory.join("rapport.txt")).is_err());
        std::fs::remove_file(directory.join("rapport.txt")).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
