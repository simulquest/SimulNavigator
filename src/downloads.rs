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
                FOS_FORCEFILESYSTEM, FOS_NOREADONLYRETURN, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
                FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog,
                IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, ShellExecuteW,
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
    /// Coché : enregistrement direct dans le dossier configuré. Décoché : demander
    /// l'emplacement du fichier à chaque téléchargement.
    direct: Cell<bool>,
    entries: RefCell<Vec<Download>>,
    next_id: Cell<i32>,
    warning: RefCell<Option<String>>,
    notify_timer: slint::Timer,
    retry_timer: slint::Timer,
    ui: RefCell<slint::Weak<BrowserWindow>>,
}

struct Download {
    id: i32,
    /// Destination finale visible par l'utilisateur.
    path: PathBuf,
    /// Fichier temporaire écrit par WebView2. Le fichier final n'est créé
    /// qu'une fois le transfert complet : un arrêt de l'application ne peut
    /// pas supprimer un téléchargement déjà terminé.
    staging: PathBuf,
    /// Emplacement choisi explicitement dans la boîte Enregistrer sous :
    /// le remplacement a déjà été confirmé par le dialogue natif.
    overwrite: bool,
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

enum StartOutcome {
    Started,
    Cancelled,
}

fn finish_start(
    downloads: &Rc<Downloads>,
    args: &ICoreWebView2DownloadStartingEventArgs,
    ui: &slint::Weak<BrowserWindow>,
    owner: HWND,
    on_started: &Rc<dyn Fn()>,
) {
    match downloads.start(args, ui, owner) {
        Ok(StartOutcome::Started) => {
            // Une navigation vers un fichier se termine en erreur côté
            // WebView2 : prévenir l'onglet pour effacer ce faux message.
            on_started();
        }
        Ok(StartOutcome::Cancelled) => {
            unsafe {
                let _ = args.SetCancel(true);
            }
            *downloads.warning.borrow_mut() =
                Some("Téléchargement annulé : aucun emplacement choisi.".into());
        }
        Err(error) => {
            unsafe {
                let _ = args.SetCancel(true);
            }
            *downloads.warning.borrow_mut() = Some(format!("Téléchargement refusé : {error}"));
        }
    }
    downloads.schedule_notify(ui, true);
}

impl Downloads {
    pub fn new(directory: PathBuf, direct: bool) -> Self {
        Self {
            directory: RefCell::new(directory),
            direct: Cell::new(direct),
            entries: RefCell::new(Vec::new()),
            next_id: Cell::new(1),
            warning: RefCell::new(None),
            notify_timer: slint::Timer::default(),
            retry_timer: slint::Timer::default(),
            ui: RefCell::new(slint::Weak::default()),
        }
    }

    pub fn directory(&self) -> PathBuf {
        self.directory.borrow().clone()
    }
    pub fn set_direct(&self, direct: bool) {
        self.direct.set(direct);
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
        owner: HWND,
        on_started: Rc<dyn Fn()>,
    ) -> windows::core::Result<()> {
        *self.ui.borrow_mut() = ui.clone();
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
            let Some(downloads) = weak.upgrade() else {
                unsafe {
                    args.SetCancel(true)?;
                }
                return Ok(());
            };
            if downloads.direct.get() {
                finish_start(&downloads, &args, &ui, owner, &on_started);
            } else {
                // Le dialogue Enregistrer sous ne doit pas s'ouvrir à l'intérieur du
                // callback WebView2 : différer la décision via la deferral COM.
                let deferral = match unsafe { args.GetDeferral() } {
                    Ok(deferral) => deferral,
                    Err(error) => {
                        unsafe {
                            args.SetCancel(true)?;
                        }
                        *downloads.warning.borrow_mut() =
                            Some(format!("Téléchargement refusé : {error}"));
                        downloads.schedule_notify(&ui, true);
                        return Ok(());
                    }
                };
                let weak_dialog = Rc::downgrade(&downloads);
                let args_dialog = args.clone();
                let ui_dialog = ui.clone();
                let started = on_started.clone();
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    if let Some(downloads) = weak_dialog.upgrade() {
                        finish_start(&downloads, &args_dialog, &ui_dialog, owner, &started);
                    } else {
                        unsafe {
                            let _ = args_dialog.SetCancel(true);
                        }
                    }
                    let _ = unsafe { deferral.Complete() };
                });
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
        owner: HWND,
    ) -> Result<StartOutcome, Box<dyn std::error::Error>> {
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
        let reserved = |candidate: &Path| {
            self.entries.borrow().iter().any(|entry| {
                entry.path.to_string_lossy().to_lowercase()
                    == candidate.to_string_lossy().to_lowercase()
            })
        };
        let (path, staging_dir, overwrite) = if self.direct.get() {
            let directory = self.directory();
            validate_directory(&directory)?;
            let path = unique_destination(&directory, &name, reserved)?;
            (path, directory, false)
        } else {
            let initial = {
                let configured = self.directory();
                if configured.is_dir() {
                    configured
                } else {
                    dirs::download_dir().unwrap_or(configured)
                }
            };
            let Some(chosen) = choose_save_file(owner, &name, &initial)? else {
                return Ok(StartOutcome::Cancelled);
            };
            let parent = chosen
                .parent()
                .ok_or_else(|| io::Error::other("Emplacement de destination invalide."))?
                .to_path_buf();
            validate_directory(&parent)?;
            let chosen_name = chosen
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            if chosen_name.is_empty() {
                return Err(io::Error::other("Nom de fichier invalide.").into());
            }
            // Un autre téléchargement de la session vise déjà ce fichier : ne pas
            // l'écraser, prendre un nom libre dans le même dossier.
            let conflict = reserved(&chosen);
            let path = if conflict {
                unique_destination(&parent, chosen_name, reserved)?
            } else {
                chosen
            };
            (path, parent, true)
        };
        let parts = staging_dir.join(".simulnavigator-parts");
        std::fs::create_dir_all(&parts)?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let staging = parts.join(format!(
            "{}-{}-{nonce}.part",
            std::process::id(),
            self.next_id.get()
        ));
        let operation = unsafe { args.DownloadOperation()? };
        let mut entry = Download {
            id: self.next_id.get(),
            path,
            staging,
            overwrite,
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
            args.SetResultFilePath(&HSTRING::from(entry.staging.as_path()))?;
        }
        self.next_id.set(self.next_id.get().wrapping_add(1));
        self.entries.borrow_mut().insert(0, entry);
        *self.warning.borrow_mut() = None;
        Ok(StartOutcome::Started)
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

    /// Chemin d'un téléchargement terminé et finalisé, jamais un transfert actif
    /// ni un fichier temporaire.
    fn completed_path(&self, id: i32) -> io::Result<PathBuf> {
        let entries = self.entries.borrow();
        let entry = entries.iter().find(|entry| entry.id == id).ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "Téléchargement introuvable.")
        })?;
        let completed = entry
            .cached
            .as_ref()
            .is_some_and(|row| !row.active && !row.failed);
        if !completed || entry.operation.is_some() {
            return Err(io::Error::other("Le téléchargement n'est pas terminé."));
        }
        if !entry.path.is_absolute() {
            return Err(io::Error::other("Emplacement de fichier invalide."));
        }
        Ok(entry.path.clone())
    }

    pub fn open_file(&self, owner: HWND, id: i32) -> io::Result<()> {
        let path = self.completed_path(id)?;
        if !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Fichier introuvable : il a peut-être été déplacé ou supprimé.",
            ));
        }
        shell_open_file(owner, &path)
    }

    pub fn reveal_file(&self, owner: HWND, id: i32) -> io::Result<()> {
        let path = self.completed_path(id)?;
        if !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Fichier introuvable : il a peut-être été déplacé ou supprimé.",
            ));
        }
        reveal_in_explorer(owner, &path)
    }

    pub fn delete_file(&self, id: i32) -> io::Result<()> {
        let path = self.completed_path(id)?;
        if path.is_dir() {
            return Err(io::Error::other("La destination est un dossier."));
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        self.entries.borrow_mut().retain(|entry| entry.id != id);
        Ok(())
    }

    pub fn rows(&self) -> Vec<DownloadRow> {
        // Élaguer aussi lors des changements d'état : plusieurs transferts peuvent
        // se terminer sans qu'un nouveau téléchargement soit démarré.
        let mut entries = self.entries.borrow_mut();
        let mut retry = false;
        let mut rows = Vec::with_capacity(entries.len());
        for entry in entries.iter_mut() {
            if !entry.dirty.replace(false)
                && let Some(row) = &entry.cached
            {
                rows.push(row.clone());
                continue;
            }
            let Some(operation) = entry.operation.clone() else {
                if let Some(row) = entry.cached.clone() {
                    rows.push(row);
                }
                continue;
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
            let mut complete = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
            let mut active = state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
            let cancelled = state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED
                && reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED;
            let mut finalized = false;
            if complete {
                match finalize_staging(entry) {
                    Ok(()) => finalized = true,
                    Err(_) => {
                        retry = true;
                        entry.dirty.set(true);
                    }
                }
            } else if active && total > 0 && received >= total {
                // Certains runtimes WebView2 restent bloqués en IN_PROGRESS alors
                // que tous les octets sont écrits et que StateChanged n'arrive
                // plus. Dès que le fichier temporaire est complet, on finalise
                // nous-mêmes le téléchargement.
                let ready = std::fs::metadata(&entry.staging)
                    .is_ok_and(|metadata| metadata.len() >= total.max(received).max(0) as u64);
                if ready && finalize_staging(entry).is_ok() {
                    finalized = true;
                    complete = true;
                    active = false;
                } else {
                    retry = true;
                    entry.dirty.set(true);
                }
            }
            if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && !finalized {
                let _ = std::fs::remove_file(&entry.staging);
                if let Some(parts) = entry.staging.parent() {
                    let _ = std::fs::remove_dir(parts);
                }
            }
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
            if finalized || (!active && state != COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED) {
                entry.release_operation();
            }
            rows.push(row);
        }
        let mut finished = 0;
        entries.retain(|entry| {
            if entry.operation.is_some() {
                return true;
            }
            finished += 1;
            finished <= 100
        });
        let mut finished = 0;
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|row| {
                if row.active {
                    return true;
                }
                finished += 1;
                finished <= 100
            })
            .collect();
        drop(entries);
        if retry {
            self.schedule_retry();
        }
        rows
    }

    fn schedule_retry(&self) {
        if self.retry_timer.running() {
            return;
        }
        let ui = self.ui.borrow().clone();
        self.retry_timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(400),
            move || {
                if let Some(ui) = ui.upgrade() {
                    ui.invoke_downloads_changed();
                }
            },
        );
    }

    pub fn warning(&self) -> Option<String> {
        self.warning.borrow().clone()
    }
}

fn finalize_staging(entry: &mut Download) -> io::Result<()> {
    if entry.staging.try_exists()? {
        if !entry.overwrite && entry.path.try_exists()? {
            let parent = entry.path.parent().unwrap_or_else(|| Path::new("."));
            let name = entry
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("telechargement.bin");
            entry.path = unique_destination(parent, name, |_| false)?;
            entry.cached = None;
        }
        if entry.overwrite && entry.path.is_dir() {
            return Err(io::Error::other("La destination est un dossier."));
        }
        std::fs::rename(&entry.staging, &entry.path)?;
        if let Some(parts) = entry.staging.parent() {
            let _ = std::fs::remove_dir(parts);
        }
    } else if !entry.path.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "fichier temporaire introuvable",
        ));
    }
    Ok(())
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

pub fn choose_save_file(
    owner: HWND,
    suggested_name: &str,
    initial_directory: &Path,
) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: appelé sur le thread UI où WebView2 a initialisé COM ; dialogue modal
    // propriétaire. Le dialogue natif confirme lui-même le remplacement d'un fichier.
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_OVERWRITEPROMPT
                | FOS_NOREADONLYRETURN,
        )?;
        dialog.SetTitle(w!("Enregistrer le fichier"))?;
        dialog.SetOkButtonLabel(w!("Enregistrer"))?;
        let _ = dialog.SetFileName(&HSTRING::from(suggested_name));
        if let Ok(folder) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(initial_directory), None)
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

fn shell_open_file(owner: HWND, path: &Path) -> io::Result<()> {
    // Ouverture demandée explicitement par l'utilisateur avec l'association Windows du fichier.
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
            "Impossible d'ouvrir le fichier avec l'application associée.",
        ));
    }
    Ok(())
}

fn reveal_parameters(path: &Path) -> String {
    // Les guillemets protègent les espaces et virgules ; un chemin Windows ne contient pas de guillemet.
    format!("/select,\"{}\"", path.to_string_lossy())
}

fn reveal_in_explorer(owner: HWND, path: &Path) -> io::Result<()> {
    if !path.is_absolute() {
        return Err(io::Error::other("Emplacement de fichier invalide."));
    }
    let parameters = HSTRING::from(reveal_parameters(path));
    let result = unsafe {
        ShellExecuteW(
            Some(owner),
            w!("open"),
            w!("explorer.exe"),
            &parameters,
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(io::Error::other(
            "Impossible d'ouvrir l'emplacement dans l'Explorateur.",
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
    fn reveal_parameters_quotes_spaces_and_commas() {
        assert_eq!(
            reveal_parameters(Path::new(r"C:\Users\été\rapport, final.pdf")),
            "/select,\"C:\\Users\\été\\rapport, final.pdf\""
        );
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
