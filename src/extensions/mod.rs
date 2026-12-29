//! Système d'extensions et de personnalisation de l'interface.
//!
//! Le registre et la scène résolue vivent sur le thread principal. Un worker
//! QuickJS par extension active en mode `events` ne reçoit que des instantanés
//! en lecture et renvoie des messages drainés par `poll`.

pub mod events;
pub mod manifest;
pub mod permissions;
pub mod registry;
pub mod runtime;
pub mod scene;
pub mod storage;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, RwLock},
};

use serde_json::{Value as Json, json};

use crate::{BrowserWindow, Design, ExtensionConsentRow, ExtensionRow, ToolbarButtonRow, UiNode};
use manifest::ExtensionManifest;
use permissions::Permission;
use runtime::{SharedState, WorkerCommand, WorkerHandle, WorkerMessage};
use scene::{BackgroundDef, Dimension, ImageFit, NodeKind, Rgba, RuntimeNode, UiRuntime};
use storage::Store;

const MAX_LOGS: usize = 300;
const MAX_ENTRY_LOGS: usize = 200;
const MAX_FAILURES: u32 = 5;

#[derive(Clone, Debug)]
pub struct ConsentState {
    pub id: String,
    pub name: String,
    pub permissions: Vec<Permission>,
}

impl ConsentState {
    pub fn rows(&self) -> Vec<ExtensionConsentRow> {
        self.permissions
            .iter()
            .map(|permission| ExtensionConsentRow {
                id: permission.id().into(),
                label: permission.label().into(),
                description: permission.description().into(),
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub enum HostRequest {
    TabSelect(i32),
    TabClose(i32),
    HistoryClear,
    DownloadCancel(i32),
    DownloadOpenFolder,
    CommandExecute(String),
}

#[derive(Default)]
pub struct DrainResult {
    pub scene_changed: bool,
    pub rows_changed: bool,
    pub logs_changed: bool,
    pub requests: Vec<HostRequest>,
}

pub struct ExtensionEntry {
    pub id: String,
    pub folder: String,
    pub dir: PathBuf,
    pub manifest: Option<ExtensionManifest>,
    pub error: Option<String>,
    pub enabled: bool,
    pub granted: Vec<Permission>,
    pub order: i64,
    pub logs: VecDeque<String>,
    pub last_error: String,
    pub ready: bool,
    pub runtime: Option<WorkerHandle>,
    pub runtime_commands: HashSet<String>,
    pub failures: u32,
}

impl ExtensionEntry {
    #[allow(dead_code)]
    pub fn is_valid(&self) -> bool {
        self.manifest.is_some()
    }

    pub fn required_permissions(&self) -> Vec<Permission> {
        self.manifest
            .as_ref()
            .map(|manifest| manifest.permissions.clone())
            .unwrap_or_default()
    }

    pub fn granted_all(&self) -> bool {
        let required = self.required_permissions();
        required
            .iter()
            .all(|permission| self.granted.contains(permission))
    }

    pub fn active(&self, safe_mode: bool) -> bool {
        !safe_mode && self.enabled && self.manifest.is_some() && self.granted_all()
    }

    pub fn state_label(&self, safe_mode: bool) -> &'static str {
        if self.manifest.is_none() {
            "Invalide"
        } else if safe_mode {
            if self.enabled {
                "Désactivée (mode sans échec)"
            } else {
                "Désactivée"
            }
        } else if !self.enabled {
            "Désactivée"
        } else if !self.granted_all() {
            "Consentement requis"
        } else if self.manifest.as_ref().is_some_and(|m| m.script.is_some()) {
            if self.ready {
                "Active"
            } else {
                "Démarrage…"
            }
        } else {
            "Active (déclarative)"
        }
    }
}

pub struct Extensions {
    pub data_dir: PathBuf,
    pub extensions_dir: PathBuf,
    pub state_path: PathBuf,
    pub safe_mode: bool,
    pub entries: Vec<ExtensionEntry>,
    pub scene: UiRuntime,
    pub logs: VecDeque<String>,
    pub pending_consent: Option<ConsentState>,
    pub status_message: String,
    pub started: bool,
    last_snapshot: Json,
    image_cache: HashMap<PathBuf, Option<slint::Image>>,
}

impl Extensions {
    pub fn new(data_dir: &Path, safe_mode: bool) -> Self {
        let extensions_dir = registry::extensions_dir(data_dir);
        let state_path = registry::state_path(data_dir);
        let _ = fs::create_dir_all(&extensions_dir);
        let mut extensions = Self {
            data_dir: data_dir.to_path_buf(),
            extensions_dir,
            state_path,
            safe_mode,
            entries: Vec::new(),
            scene: UiRuntime::default(),
            logs: VecDeque::new(),
            pending_consent: None,
            status_message: if safe_mode {
                "Mode sans échec : toutes les extensions sont ignorées pour cette session.".into()
            } else {
                "Aucune extension active : interface par défaut.".into()
            },
            started: false,
            last_snapshot: Json::Null,
            image_cache: HashMap::new(),
        };
        extensions.load_entries();
        extensions
    }

    fn log_for(&mut self, entry_index: usize, level: &str, message: &str) {
        let Some(entry) = self.entries.get_mut(entry_index) else {
            return;
        };
        let line = events::format_log(level, &entry.id, message);
        if entry.logs.len() >= MAX_ENTRY_LOGS {
            entry.logs.pop_front();
        }
        entry.logs.push_back(line.clone());
        if matches!(level, "error" | "erreur") {
            entry.last_error = message.chars().take(400).collect();
        }
        if self.logs.len() >= MAX_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    pub fn log_general(&mut self, level: &str, message: &str) {
        let line = events::format_log(level, "extensions", message);
        if self.logs.len() >= MAX_LOGS {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    fn load_entries(&mut self) {
        let state = registry::load_state(&self.state_path);
        let discovered = registry::discover(&self.extensions_dir);
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut known_ids: HashSet<String> = HashSet::new();
        let mut entries = Vec::new();
        for item in discovered {
            match item.manifest {
                Ok(manifest) => {
                    let id = manifest.id.clone();
                    if !seen_ids.insert(id.clone()) {
                        entries.push(ExtensionEntry {
                            id: id.clone(),
                            folder: item.folder,
                            dir: item.dir,
                            manifest: None,
                            error: Some(format!("identifiant d'extension en double : « {id} »")),
                            enabled: false,
                            granted: Vec::new(),
                            order: 0,
                            logs: VecDeque::new(),
                            last_error: String::new(),
                            ready: false,
                            runtime: None,
                            runtime_commands: HashSet::new(),
                            failures: 0,
                        });
                        continue;
                    }
                    known_ids.insert(id.clone());
                    let state_entry = state.entry(&id);
                    let enabled = state_entry.map(|e| e.enabled).unwrap_or(false);
                    let order = state_entry.map(|e| e.order).unwrap_or(0);
                    let granted: Vec<Permission> = state_entry
                        .map(|e| {
                            e.granted
                                .iter()
                                .filter_map(|id| Permission::parse(id))
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut entry = ExtensionEntry {
                        id,
                        folder: item.folder,
                        dir: item.dir,
                        manifest: Some(manifest),
                        error: None,
                        enabled,
                        granted,
                        order,
                        logs: VecDeque::new(),
                        last_error: String::new(),
                        ready: false,
                        runtime: None,
                        runtime_commands: HashSet::new(),
                        failures: 0,
                    };
                    if entry.enabled && !entry.granted_all() {
                        // Une extension activée sans consentement complet reste inactive.
                        entry.enabled = false;
                        entry.last_error = "Permissions non accordées : activez-la pour donner votre consentement.".into();
                    }
                    entries.push(entry);
                }
                Err(error) => {
                    entries.push(ExtensionEntry {
                        id: item.folder.clone(),
                        folder: item.folder,
                        dir: item.dir,
                        manifest: None,
                        error: Some(error),
                        enabled: false,
                        granted: Vec::new(),
                        order: 0,
                        logs: VecDeque::new(),
                        last_error: String::new(),
                        ready: false,
                        runtime: None,
                        runtime_commands: HashSet::new(),
                        failures: 0,
                    });
                }
            }
        }
        // Les entrées valides sans état reçoivent un ordre à la fin.
        let mut next_order = state
            .entries
            .iter()
            .map(|entry| entry.order)
            .max()
            .map(|value| value.saturating_add(1))
            .unwrap_or(0);
        for entry in &mut entries {
            if entry.manifest.is_some() && state.entry(&entry.id).is_none() {
                entry.order = next_order;
                next_order = next_order.saturating_add(1);
            }
        }
        // Tri d'affichage : ordre du registre puis identifiant.
        entries.sort_by(|a, b| {
            let a_valid = a.manifest.is_some();
            let b_valid = b.manifest.is_some();
            b_valid
                .cmp(&a_valid)
                .then(a.order.cmp(&b.order))
                .then(a.id.cmp(&b.id))
        });
        self.entries = entries;
        let manifest_warnings: Vec<(usize, Vec<String>)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let warnings = entry.manifest.as_ref()?.warnings.clone();
                (!warnings.is_empty()).then_some((index, warnings))
            })
            .collect();
        for (index, warnings) in manifest_warnings {
            for warning in warnings {
                self.log_for(index, "warn", &warning);
            }
        }
        let mut state = registry::load_state(&self.state_path);
        let known: HashSet<String> = self
            .entries
            .iter()
            .filter_map(|entry| entry.manifest.as_ref().map(|_| entry.id.clone()))
            .collect();
        registry::sanitize_granted(&mut state, &known);
        for entry in &self.entries {
            if entry.manifest.is_some() {
                let state_entry = state.ensure(&entry.id);
                state_entry.enabled = entry.enabled;
                state_entry.order = entry.order;
                state_entry.granted = entry.granted.iter().map(|p| p.id().to_string()).collect();
            }
        }
        let _ = registry::save_state(&self.state_path, &state);
        self.rebuild_scene();
    }

    fn persist_state(&self) -> Result<(), String> {
        let mut doc = registry::StateDoc::default();
        for entry in &self.entries {
            if entry.manifest.is_none() {
                continue;
            }
            doc.entries.push(registry::EntryState {
                id: entry.id.clone(),
                enabled: entry.enabled,
                order: entry.order,
                granted: entry
                    .granted
                    .iter()
                    .map(|permission| permission.id().to_string())
                    .collect(),
            });
        }
        registry::save_state(&self.state_path, &doc)
    }

    /// Reconstruit la scène résolue à partir des extensions actives, dans
    /// l'ordre du registre. Retourne vrai si le résultat diffère de l'ancien.
    pub fn rebuild_scene(&mut self) -> bool {
        let previous = std::mem::take(&mut self.scene);
        let mut next = UiRuntime::default();
        let mut active: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.active(self.safe_mode))
            .map(|(index, _)| index)
            .collect();
        active.sort_by(|a, b| {
            let ea = &self.entries[*a];
            let eb = &self.entries[*b];
            ea.order.cmp(&eb.order).then(ea.id.cmp(&eb.id))
        });
        let mut warnings: Vec<(usize, String)> = Vec::new();
        for index in active {
            let Some(entry) = self.entries.get(index) else {
                continue;
            };
            let Some(manifest) = entry.manifest.as_ref() else {
                continue;
            };
            next.tokens.merge(&manifest.tokens);
            if let Some(height) = manifest.tokens.toolbar_height {
                next.toolbar.height = height;
            }
            if let Some(gap) = manifest.tokens.toolbar_gap {
                next.toolbar.gap = gap;
            }
            if let Some(background) = &manifest.background {
                next.background = background.clone();
            }
            for (target, props) in &manifest.overrides {
                match scene::apply_override(&mut next, &entry.dir, target, props) {
                    Ok(more) => {
                        for warning in more {
                            if !warnings.iter().any(|(_, existing)| existing == &warning) {
                                warnings.push((index, warning));
                            }
                        }
                    }
                    Err(error) => warnings.push((index, error)),
                }
            }
            for node in &manifest.nodes {
                if next.nodes.iter().any(|existing| existing.def.id == node.id) {
                    warnings.push((
                        index,
                        format!("nœud « {} » ignoré : identifiant déjà utilisé", node.id),
                    ));
                    continue;
                }
                next.nodes.push(RuntimeNode {
                    owner: entry.id.clone(),
                    owner_dir: entry.dir.clone(),
                    def: node.clone(),
                    locked: false,
                });
            }
        }
        self.scene = next;
        for (index, warning) in warnings {
            self.log_for(index, "warn", &warning);
        }
        if let Some(consent) = &self.pending_consent
            && !self.entries.iter().any(|entry| entry.id == consent.id)
        {
            self.pending_consent = None;
        }
        previous != self.scene
    }

    fn set_status(&mut self, message: impl Into<String>) {
        self.status_message = message.into();
    }

    fn active_entry_index(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    #[allow(dead_code)]
    pub fn snapshot_json(&self) -> Json {
        self.last_snapshot.clone()
    }

    /// Vrai si au moins un worker d'extension est en cours d'exécution.
    pub fn has_runtime(&self) -> bool {
        self.entries.iter().any(|entry| entry.runtime.is_some())
    }

    /// Démarre les workers des extensions activées. Appelé après que l'état
    /// initial du navigateur a été publié.
    pub fn start_all(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        if self.safe_mode {
            return;
        }
        let ids: Vec<String> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.active(false) && entry.manifest.as_ref().is_some_and(|m| m.script.is_some())
            })
            .map(|entry| entry.id.clone())
            .collect();
        for id in ids {
            if let Some(index) = self.active_entry_index(&id) {
                self.spawn_entry(index);
            }
        }
    }

    fn spawn_entry(&mut self, index: usize) {
        let (id, dir, manifest) = {
            let Some(entry) = self.entries.get_mut(index) else {
                return;
            };
            if entry.runtime.is_some() {
                return;
            }
            let Some(manifest) = entry.manifest.clone() else {
                return;
            };
            entry.ready = manifest.script.is_none();
            entry.failures = 0;
            (entry.id.clone(), entry.dir.clone(), manifest)
        };
        let _ = dir;
        let Some(script_path) = manifest.script.as_ref() else {
            return;
        };
        let source = match fs::read_to_string(script_path) {
            Ok(source) => source,
            Err(error) => {
                self.log_for(index, "error", &format!("script illisible : {error}"));
                if let Some(entry) = self.entries.get_mut(index) {
                    entry.enabled = false;
                    entry.ready = false;
                }
                let _ = self.persist_state();
                return;
            }
        };
        let storage_path = Store::path(&self.data_dir, &id);
        let store = match Store::load(&storage_path) {
            Ok(store) => store,
            Err(error) => {
                self.log_for(index, "warn", &error);
                Store::default()
            }
        };
        let shared = SharedState::new(self.last_snapshot.clone(), store);
        let nodes: HashSet<String> = manifest.nodes.iter().map(|node| node.id.clone()).collect();
        match runtime::spawn_worker(&id, source, manifest.permissions.clone(), nodes, shared) {
            Ok(handle) => {
                if let Some(entry) = self.entries.get_mut(index) {
                    entry.runtime = Some(handle);
                    entry.ready = false;
                    entry.last_error.clear();
                }
            }
            Err(error) => {
                self.log_for(index, "error", &error);
                if let Some(entry) = self.entries.get_mut(index) {
                    entry.enabled = false;
                    entry.ready = false;
                    entry.last_error = error;
                }
                let _ = self.persist_state();
            }
        }
    }

    fn stop_entry(&mut self, index: usize) -> bool {
        let Some(entry) = self.entries.get_mut(index) else {
            return false;
        };
        let had_runtime = entry.runtime.is_some();
        if let Some(runtime) = entry.runtime.take() {
            // Dernière chance de sauvegarder le stockage avant l'arrêt.
            let _ = save_shared_storage(&self.data_dir, &entry.id, &runtime.shared);
            runtime.stop();
        }
        entry.ready = false;
        entry.runtime_commands.clear();
        had_runtime
    }

    /// Active/désactive une extension. Si des permissions n'ont pas encore été
    /// accordées, prépare l'écran de consentement sans activer.
    pub fn toggle(&mut self, id: &str, enable: bool) -> ToggleOutcome {
        if self.safe_mode {
            return ToggleOutcome::Failed(
                "Mode sans échec actif : relancez sans --safe-mode pour activer une extension."
                    .into(),
            );
        }
        let Some(index) = self.active_entry_index(id) else {
            return ToggleOutcome::Failed("extension introuvable".into());
        };
        if self.entries[index].manifest.is_none() {
            return ToggleOutcome::Failed(
                "extension invalide : corrigez extension.json puis rechargez.".into(),
            );
        }
        if enable {
            let required = self.entries[index].required_permissions();
            let missing: Vec<Permission> = required
                .iter()
                .copied()
                .filter(|permission| !self.entries[index].granted.contains(permission))
                .collect();
            if !missing.is_empty() {
                let name = self.entries[index]
                    .manifest
                    .as_ref()
                    .map(|manifest| manifest.name.clone())
                    .unwrap_or_else(|| id.to_string());
                self.pending_consent = Some(ConsentState {
                    id: id.to_string(),
                    name,
                    permissions: required,
                });
                return ToggleOutcome::NeedsConsent;
            }
            self.entries[index].enabled = true;
            self.entries[index].last_error.clear();
            let _ = self.persist_state();
            self.rebuild_scene();
            self.spawn_entry(index);
            self.set_status(format!("Extension « {id} » activée."));
            ToggleOutcome::Changed
        } else {
            self.entries[index].enabled = false;
            self.stop_entry(index);
            let _ = self.persist_state();
            self.rebuild_scene();
            self.set_status(format!("Extension « {id} » désactivée."));
            ToggleOutcome::Changed
        }
    }

    pub fn accept_consent(&mut self) -> bool {
        let Some(consent) = self.pending_consent.take() else {
            return false;
        };
        let Some(index) = self.active_entry_index(&consent.id) else {
            return false;
        };
        let required = self.entries[index].required_permissions();
        self.entries[index].granted = required;
        self.entries[index].enabled = true;
        self.entries[index].last_error.clear();
        let _ = self.persist_state();
        self.rebuild_scene();
        self.spawn_entry(index);
        self.set_status(format!(
            "Extension « {} » activée avec les permissions accordées.",
            consent.id
        ));
        true
    }

    pub fn cancel_consent(&mut self) -> bool {
        self.pending_consent.take().is_some()
    }

    pub fn move_extension(&mut self, id: &str, delta: i32) -> bool {
        let valid: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.manifest.is_some())
            .map(|(index, _)| index)
            .collect();
        let Some(position) = valid.iter().position(|index| self.entries[*index].id == id) else {
            return false;
        };
        let target = position as i32 + delta;
        if target < 0 || target as usize >= valid.len() {
            return false;
        }
        let target = target as usize;
        if position == target {
            return false;
        }
        // Normalise les ordres avant d'échanger pour garantir un ordre stable.
        for (order, index) in valid.iter().enumerate() {
            self.entries[*index].order = order as i64;
        }
        let a = valid[position];
        let b = valid[target];
        let order_a = self.entries[a].order;
        let order_b = self.entries[b].order;
        self.entries[a].order = order_b;
        self.entries[b].order = order_a;
        // Réordonner aussi les entrées invalides en fin de liste.
        self.entries.sort_by(|x, y| {
            y.manifest
                .is_some()
                .cmp(&x.manifest.is_some())
                .then(x.order.cmp(&y.order))
                .then(x.id.cmp(&y.id))
        });
        let _ = self.persist_state();
        self.rebuild_scene();
        self.set_status("Ordre des extensions mis à jour.");
        true
    }

    pub fn reload_extension(&mut self, id: &str) -> bool {
        let Some(index) = self.active_entry_index(id) else {
            return false;
        };
        self.stop_entry(index);
        // Les images ont pu être modifiées sur le disque (dev) : on recharge.
        self.image_cache.clear();
        let dir = self.entries[index].dir.clone();
        match manifest::load(&dir) {
            Ok(manifest) => {
                let new_id = manifest.id.clone();
                if new_id != id {
                    self.log_for(
                        index,
                        "warn",
                        "l'identifiant a changé : rechargez toutes les extensions.",
                    );
                }
                self.entries[index].manifest = Some(manifest);
                self.entries[index].error = None;
                self.entries[index].last_error.clear();
                self.entries[index].failures = 0;
                let required = self.entries[index].required_permissions();
                self.entries[index]
                    .granted
                    .retain(|permission| required.contains(permission));
                if self.entries[index].enabled && !self.entries[index].granted_all() {
                    self.entries[index].enabled = false;
                }
                let _ = self.persist_state();
                self.rebuild_scene();
                if self.entries[index].active(self.safe_mode) {
                    self.spawn_entry(index);
                }
                self.set_status(format!("Extension « {id} » rechargée."));
                true
            }
            Err(error) => {
                self.entries[index].manifest = None;
                self.entries[index].error = Some(error.clone());
                self.entries[index].enabled = false;
                self.log_for(index, "error", &error);
                let _ = self.persist_state();
                self.rebuild_scene();
                false
            }
        }
    }

    pub fn rescan(&mut self) {
        self.image_cache.clear();
        let was_started = self.started;
        for index in 0..self.entries.len() {
            self.stop_entry(index);
        }
        let enabled: HashSet<String> = self
            .entries
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| entry.id.clone())
            .collect();
        let _ = enabled;
        self.load_entries();
        self.started = false;
        if was_started {
            self.start_all();
        }
    }

    pub fn import_archive(&mut self, path: &Path) -> Result<String, String> {
        let id = registry::import_zip(&self.data_dir, path)?;
        self.rescan();
        self.set_status(format!(
            "Extension « {id} » importée. Activez-la pour accorder ses permissions."
        ));
        Ok(id)
    }

    pub fn import_folder(&mut self, path: &Path) -> Result<String, String> {
        let id = registry::import_folder(&self.data_dir, path)?;
        self.rescan();
        self.set_status(format!(
            "Extension « {id} » importée. Activez-la pour accorder ses permissions."
        ));
        Ok(id)
    }

    pub fn reset_defaults(&mut self) {
        for entry in &mut self.entries {
            entry.enabled = false;
            entry.granted.clear();
            entry.last_error.clear();
        }
        for index in 0..self.entries.len() {
            self.stop_entry(index);
        }
        let mut order = 0i64;
        for entry in self
            .entries
            .iter_mut()
            .filter(|entry| entry.manifest.is_some())
        {
            entry.order = order;
            order += 1;
        }
        self.pending_consent = None;
        self.entries.sort_by(|x, y| {
            y.manifest
                .is_some()
                .cmp(&x.manifest.is_some())
                .then(x.order.cmp(&y.order))
                .then(x.id.cmp(&y.id))
        });
        self.rebuild_scene();
        let _ = self.persist_state();
        self.set_status("Interface par défaut restaurée : toutes les extensions sont désactivées et leurs permissions révoquées.");
    }

    pub fn note_error(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.set_status(message.clone());
        self.log_general("error", &message);
    }

    /// Transmet une commande aux workers actifs (celui qui la détient l'exécute)
    /// et signale l'événement `command.executed`.
    pub fn dispatch_command(&mut self, id: &str) {
        for entry in &self.entries {
            if let Some(runtime) = &entry.runtime {
                let _ = runtime.send(WorkerCommand::CallCommand(id.to_string()));
            }
        }
        self.broadcast("command.executed");
    }

    pub fn open_folder(&self) -> Result<(), String> {
        let _ = fs::create_dir_all(&self.extensions_dir);
        std::process::Command::new("explorer.exe")
            .arg(&self.extensions_dir)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("ouverture du dossier impossible : {e}"))
    }

    pub fn logs_text(&self) -> String {
        self.logs.iter().cloned().collect::<Vec<_>>().join("\n")
    }

    pub fn clear_logs(&mut self) {
        self.logs.clear();
        for entry in &mut self.entries {
            entry.logs.clear();
        }
    }

    pub fn rows(&self) -> Vec<ExtensionRow> {
        self.entries
            .iter()
            .map(|entry| {
                let (name, version, description) = match &entry.manifest {
                    Some(manifest) => {
                        let description =
                            match (manifest.description.is_empty(), manifest.author.is_empty()) {
                                (false, false) => {
                                    format!("{} — {}", manifest.description, manifest.author)
                                }
                                (false, true) => manifest.description.clone(),
                                (true, false) => format!("par {}", manifest.author),
                                (true, true) => String::new(),
                            };
                        (manifest.name.clone(), manifest.version.clone(), description)
                    }
                    None => (entry.folder.clone(), String::new(), String::new()),
                };
                let required = entry.required_permissions();
                let requested = if required.is_empty() {
                    "Aucune permission".to_string()
                } else {
                    required
                        .iter()
                        .map(|permission| permission.id())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let granted = required
                    .iter()
                    .filter(|permission| entry.granted.contains(permission))
                    .map(|permission| permission.id())
                    .collect::<Vec<_>>()
                    .join(", ");
                let error = entry
                    .error
                    .clone()
                    .or_else(|| (!entry.last_error.is_empty()).then(|| entry.last_error.clone()))
                    .unwrap_or_default();
                ExtensionRow {
                    id: entry.id.clone().into(),
                    name: name.into(),
                    version: version.into(),
                    description: description.into(),
                    state: entry.state_label(self.safe_mode).into(),
                    error: error.into(),
                    requested: requested.into(),
                    granted: if granted.is_empty() {
                        "Aucune".into()
                    } else {
                        granted.into()
                    },
                    enabled: entry.enabled,
                    ready: entry.ready,
                    has_script: entry.manifest.as_ref().is_some_and(|m| m.script.is_some()),
                }
            })
            .collect()
    }

    pub fn set_snapshot(&mut self, mut base: Json) {
        // Ajouter les nœuds ajoutés et les commandes visibles par le JS.
        let nodes: Vec<Json> = self
            .scene
            .nodes
            .iter()
            .map(|runtime| {
                let node = &runtime.def;
                json!({
                    "id": node.id,
                    "slot": node.slot,
                    "kind": node.kind as i32,
                    "visible": node.visible,
                    "enabled": node.enabled,
                    "text": node.text,
                    "toggleOn": node.toggle_on,
                    "color": node.color.map(Rgba::hex),
                    "background": node.background.map(Rgba::hex),
                    "owner": runtime.owner,
                })
            })
            .collect();
        let mut commands = Vec::new();
        for entry in &self.entries {
            if !entry.active(self.safe_mode) {
                continue;
            }
            if let Some(manifest) = &entry.manifest {
                for command in &manifest.commands {
                    commands
                        .push(json!({"id": command.id, "title": command.title, "owner": entry.id}));
                }
            }
            for command in &entry.runtime_commands {
                if !commands
                    .iter()
                    .any(|existing| existing["id"].as_str() == Some(command.as_str()))
                {
                    commands.push(json!({"id": command, "title": command, "owner": entry.id}));
                }
            }
        }
        base["ui"] = json!({ "nodes": nodes });
        base["commands"] = Json::Array(commands);

        let detected = if self.last_snapshot.is_null() {
            Vec::new()
        } else {
            snapshot_events(&self.last_snapshot, &base)
        };
        let first = self.last_snapshot.is_null();
        self.last_snapshot = base.clone();
        for entry in &mut self.entries {
            if let Some(runtime) = &entry.runtime {
                if let Ok(mut snapshot) = runtime.shared.snapshot.write() {
                    *snapshot = base.clone();
                }
            }
        }
        if !first {
            for event in detected {
                for entry in &self.entries {
                    if let Some(runtime) = &entry.runtime {
                        let _ = runtime.send(WorkerCommand::Event(event.clone()));
                    }
                }
            }
        }
    }

    pub fn broadcast(&mut self, event: &str) {
        for entry in &self.entries {
            if let Some(runtime) = &entry.runtime {
                let _ = runtime.send(WorkerCommand::Event(event.to_string()));
            }
        }
    }

    /// Draine les messages sortis des workers. Ne touche pas à Slint.
    pub fn poll(&mut self) -> DrainResult {
        let mut result = DrainResult::default();
        let mut messages: Vec<(usize, WorkerMessage)> = Vec::new();
        let mut crashed: Vec<usize> = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let Some(runtime) = &entry.runtime else {
                continue;
            };
            let batch = runtime
                .shared
                .outbox
                .lock()
                .map(|mut outbox| std::mem::take(&mut *outbox))
                .unwrap_or_default();
            for message in batch {
                messages.push((index, message));
            }
            if entry.enabled && !runtime.is_alive() {
                crashed.push(index);
            }
        }
        let mut auto_disable: Vec<usize> = crashed;
        for (index, message) in messages {
            let Some(id) = self.entries.get(index).map(|entry| entry.id.clone()) else {
                continue;
            };
            match message {
                WorkerMessage::Ready => {
                    if let Some(entry) = self.entries.get_mut(index) {
                        entry.ready = true;
                    }
                    if let Some(runtime) = self
                        .entries
                        .get(index)
                        .and_then(|entry| entry.runtime.as_ref())
                    {
                        let _ = runtime.send(WorkerCommand::Event("ready".into()));
                    }
                    result.rows_changed = true;
                }
                WorkerMessage::Log { level, message } => {
                    let is_error = matches!(level.as_str(), "error" | "erreur");
                    self.log_for(index, &level, &message);
                    result.logs_changed = true;
                    if is_error {
                        if let Some(entry) = self.entries.get_mut(index) {
                            entry.failures = entry.failures.saturating_add(1);
                            if entry.failures >= MAX_FAILURES && entry.enabled {
                                entry.enabled = false;
                                entry.ready = false;
                                entry.last_error = format!(
                                    "Désactivée automatiquement après {MAX_FAILURES} erreurs : {message}"
                                );
                                auto_disable.push(index);
                            }
                        }
                    }
                }
                WorkerMessage::Override { id: target, props } => {
                    let Some(entry) = self.entries.get(index) else {
                        continue;
                    };
                    let manifest = entry.manifest.clone();
                    let is_node = manifest.as_ref().is_some_and(|manifest| {
                        manifest.nodes.iter().any(|node| node.id == target)
                    });
                    if is_node {
                        if !manifest
                            .as_ref()
                            .is_some_and(|m| m.has(Permission::UiElements))
                        {
                            self.log_for(
                                index,
                                "error",
                                &format!("permission ui.elements requise pour « {target} »"),
                            );
                            continue;
                        }
                        let owner = id.clone();
                        let Some(node) = self
                            .scene
                            .nodes
                            .iter_mut()
                            .find(|node| node.def.id == target && node.owner == owner)
                        else {
                            self.log_for(index, "warn", &format!("nœud « {target} » introuvable"));
                            continue;
                        };
                        match scene::apply_node_dynamic(&mut node.def, &props) {
                            Ok(()) => result.scene_changed = true,
                            Err(error) => self.log_for(index, "warn", &error),
                        }
                    } else {
                        if !manifest
                            .as_ref()
                            .is_some_and(|m| m.has(Permission::UiLayout))
                        {
                            self.log_for(
                                index,
                                "error",
                                &format!("permission ui.layout requise pour « {target} »"),
                            );
                            continue;
                        }
                        let dir = entry.dir.clone();
                        match scene::apply_override(&mut self.scene, &dir, &target, &props) {
                            Ok(warnings) => {
                                for warning in warnings {
                                    self.log_for(index, "warn", &warning);
                                }
                                result.scene_changed = true;
                            }
                            Err(error) => self.log_for(index, "warn", &error),
                        }
                    }
                }
                WorkerMessage::TabSelect(tab) => {
                    result.requests.push(HostRequest::TabSelect(tab));
                }
                WorkerMessage::TabClose(tab) => {
                    result.requests.push(HostRequest::TabClose(tab));
                }
                WorkerMessage::HistoryClear => {
                    result.requests.push(HostRequest::HistoryClear);
                }
                WorkerMessage::DownloadCancel(download) => {
                    result.requests.push(HostRequest::DownloadCancel(download));
                }
                WorkerMessage::DownloadOpenFolder => {
                    result.requests.push(HostRequest::DownloadOpenFolder);
                }
                WorkerMessage::CommandRegister(command) => {
                    if let Some(entry) = self.entries.get_mut(index) {
                        entry.runtime_commands.insert(command);
                    }
                }
                WorkerMessage::CommandExecute(command) => {
                    result.requests.push(HostRequest::CommandExecute(command));
                }
            }
        }
        if !auto_disable.is_empty() {
            auto_disable.sort_unstable();
            auto_disable.dedup();
            for index in auto_disable.into_iter().rev() {
                if let Some(entry) = self.entries.get(index)
                    && entry
                        .runtime
                        .as_ref()
                        .is_some_and(|runtime| runtime.is_alive())
                {
                    // Arrêt demandé par les erreurs cumulées : le motif est déjà journalisé.
                    self.stop_entry(index);
                    self.log_for(index, "error", "extension désactivée automatiquement");
                    continue;
                }
                if let Some(entry) = self.entries.get_mut(index) {
                    if entry.enabled {
                        entry.enabled = false;
                        entry.ready = false;
                        if entry.last_error.is_empty() {
                            entry.last_error = "Le worker de l'extension s'est arrêté".into();
                        }
                        self.log_for(
                            index,
                            "error",
                            "extension désactivée : le worker s'est arrêté",
                        );
                    }
                }
                self.stop_entry(index);
            }
            let _ = self.persist_state();
            result.scene_changed = true;
            result.rows_changed = true;
            result.logs_changed = true;
        }
        // Persistance du stockage modifié par les workers.
        for index in 0..self.entries.len() {
            let Some(runtime) = self.entries[index].runtime.as_ref() else {
                continue;
            };
            let dirty = runtime
                .shared
                .storage_dirty
                .lock()
                .map(|mut flag| std::mem::replace(&mut *flag, false))
                .unwrap_or(false);
            if dirty {
                let id = self.entries[index].id.clone();
                if let Err(error) = save_shared_storage(&self.data_dir, &id, &runtime.shared) {
                    self.log_for(index, "error", &error);
                    result.logs_changed = true;
                }
            }
        }
        result
    }

    pub fn shutdown_all(&mut self) {
        for index in 0..self.entries.len() {
            self.stop_entry(index);
        }
    }

    pub fn apply_design(&mut self, design: &Design<'_>) {
        let tokens = self.scene.tokens.clone();
        let has_dark_accent = tokens.accent_dark.is_some();
        let has_light_accent = tokens.accent_light.is_some();
        match (tokens.accent, tokens.accent_dark, tokens.accent_light) {
            (Some(color), _, _) | (None, Some(color), None) | (None, None, Some(color)) => {
                design.set_ext_accent_dark_active(true);
                design.set_ext_accent_light_active(true);
                design.set_ext_accent_dark(color.to_slint());
                design.set_ext_accent_light(color.to_slint());
            }
            (None, dark, light) => {
                design.set_ext_accent_dark_active(dark.is_some());
                design.set_ext_accent_light_active(light.is_some());
                if let Some(color) = dark {
                    design.set_ext_accent_dark(color.to_slint());
                }
                if let Some(color) = light {
                    design.set_ext_accent_light(color.to_slint());
                }
            }
        }
        let _ = (has_dark_accent, has_light_accent);
        match (tokens.surface, tokens.surface_dark, tokens.surface_light) {
            (Some(color), _, _) | (None, Some(color), None) | (None, None, Some(color)) => {
                design.set_ext_surface_dark_active(true);
                design.set_ext_surface_light_active(true);
                design.set_ext_surface_dark(color.to_slint());
                design.set_ext_surface_light(color.to_slint());
            }
            (None, dark, light) => {
                design.set_ext_surface_dark_active(dark.is_some());
                design.set_ext_surface_light_active(light.is_some());
                if let Some(color) = dark {
                    design.set_ext_surface_dark(color.to_slint());
                }
                if let Some(color) = light {
                    design.set_ext_surface_light(color.to_slint());
                }
            }
        }
        design.set_ext_halo1_active(tokens.halo1.is_some());
        if let Some(color) = tokens.halo1 {
            design.set_ext_halo1(color.to_slint());
        }
        design.set_ext_halo2_active(tokens.halo2.is_some());
        if let Some(color) = tokens.halo2 {
            design.set_ext_halo2(color.to_slint());
        }
        design.set_glass_radius(tokens.radius.unwrap_or(22.0));
        if let Some(scale) = tokens.font_scale {
            design.set_ext_font_scale(scale);
        } else {
            design.set_ext_font_scale(1.0);
        }

        // Arrière-plan
        let background = self.scene.background.clone();
        match &background {
            BackgroundDef::Theme => {
                design.set_background_kind(0);
            }
            BackgroundDef::Solid(color) => {
                design.set_background_kind(1);
                design.set_background_color(color.to_slint());
            }
            BackgroundDef::Gradient {
                color1,
                color2,
                angle,
            } => {
                design.set_background_kind(2);
                design.set_background_color(color1.to_slint());
                design.set_background_color_2(color2.to_slint());
                design.set_background_angle(*angle);
            }
            BackgroundDef::Image { path, fit, dim } => {
                let image = self.load_image(path);
                if let Some(image) = image {
                    design.set_background_kind(3);
                    design.set_background_image(image);
                    design.set_background_fit(fit_code(*fit));
                    design.set_background_dim(*dim);
                } else {
                    design.set_background_kind(0);
                }
            }
            BackgroundDef::Carousel {
                images,
                interval_ms,
                fit,
                dim,
            } => {
                let loaded: Vec<slint::Image> = images
                    .clone()
                    .iter()
                    .filter_map(|path| self.load_image(path))
                    .collect();
                if loaded.is_empty() {
                    design.set_background_kind(0);
                } else {
                    design.set_background_kind(4);
                    let model = Rc::new(slint::VecModel::from(loaded));
                    design.set_background_images(model.into());
                    design.set_background_interval(*interval_ms as i32);
                    design.set_background_fit(fit_code(*fit));
                    design.set_background_dim(*dim);
                }
            }
        }
    }

    fn load_image(&mut self, path: &Path) -> Option<slint::Image> {
        if let Some(cached) = self.image_cache.get(path) {
            return cached.clone();
        }
        let loaded = slint::Image::load_from_path(path).ok();
        if loaded.is_none() {
            // Ne pas se contenter d'ignorer : signaler dans le journal global.
            let line = events::format_log(
                "warn",
                "extensions",
                &format!(
                    "image d'arrière-plan illisible : {}",
                    path.to_string_lossy()
                ),
            );
            if self.logs.len() >= MAX_LOGS {
                self.logs.pop_front();
            }
            self.logs.push_back(line);
        }
        self.image_cache.insert(path.to_path_buf(), loaded.clone());
        loaded
    }

    pub fn apply_layout(&mut self, ui: &BrowserWindow) {
        // Barre d'outils
        ui.set_ext_toolbar_height(self.scene.toolbar.height);
        ui.set_ext_toolbar_gap(self.scene.toolbar.gap);
        ui.set_ext_nav_visible(self.scene.toolbar.nav_visible);
        ui.set_ext_nav_width(self.scene.toolbar.nav_width.unwrap_or(182.0));
        ui.set_ext_nav_radius(self.scene.toolbar.nav_radius);
        ui.set_ext_views_visible(self.scene.toolbar.views_visible);
        ui.set_ext_views_width(self.scene.toolbar.views_width.unwrap_or(184.0));
        ui.set_ext_views_radius(self.scene.toolbar.views_radius);
        ui.set_ext_loading_visible(self.scene.toolbar.loading_visible);
        ui.set_ext_loading_has_color(self.scene.toolbar.loading_color.is_some());
        if let Some(color) = self.scene.toolbar.loading_color {
            ui.set_ext_loading_color(color.to_slint());
        }
        // Boutons de la barre : listes séparées pour conserver les capsules.
        let sorted = self.scene.toolbar.sorted_buttons();
        let mut nav = Vec::new();
        let mut views = Vec::new();
        let mut star_visible = true;
        let mut star_size = 30.0f32;
        let mut star_color = None;
        let mut star_icon = None;
        for button in sorted {
            match button.kind {
                0..=9 => nav.push(toolbar_row(&button)),
                10..=19 => views.push(toolbar_row(&button)),
                20 => {
                    star_visible = button.visible;
                    star_size = button.size;
                    star_color = button.color;
                    star_icon = button.icon.clone();
                }
                _ => {}
            }
        }
        ui.set_toolbar_nav_buttons(Rc::new(slint::VecModel::from(nav)).into());
        ui.set_toolbar_view_buttons(Rc::new(slint::VecModel::from(views)).into());
        ui.set_ext_star_visible(star_visible);
        ui.set_ext_star_size(star_size);
        ui.set_ext_star_has_color(star_color.is_some());
        if let Some(color) = star_color {
            ui.set_ext_star_color(color.to_slint());
        }
        ui.set_ext_star_has_icon(false);
        if let Some(path) = star_icon {
            if let Some(image) = self.load_image(&path) {
                ui.set_ext_star_icon(image);
                ui.set_ext_star_has_icon(true);
            }
        }

        // Accueil
        ui.set_ext_home_greeting_visible(self.scene.home.greeting_visible);
        ui.set_ext_home_greeting_text(
            self.scene
                .home
                .greeting_text
                .clone()
                .unwrap_or_default()
                .into(),
        );
        ui.set_ext_home_shortcuts_visible(self.scene.home.shortcuts_visible);
        ui.set_ext_home_recent_visible(self.scene.home.recent_visible);
        ui.set_ext_home_tile_radius(self.scene.home.tile_radius);
        ui.set_ext_home_tile_size(self.scene.home.tile_size);
        ui.set_ext_home_recent_radius(self.scene.home.recent_radius.unwrap_or(20.0));

        // Onglets
        ui.set_ext_tabs_panel_visible(self.scene.tabs.panel_visible);
        ui.set_ext_tabs_width(self.scene.tabs.panel_width);
        ui.set_ext_tabs_header_visible(self.scene.tabs.header_visible);
        ui.set_ext_tabs_list_visible(self.scene.tabs.list_visible);
        ui.set_ext_tabs_add_visible(self.scene.tabs.add_visible);
        ui.set_ext_tabs_groups_visible(self.scene.tabs.groups_visible);
        ui.set_ext_tabs_row_height(self.scene.tabs.row_height);
        ui.set_ext_tabs_row_radius(self.scene.tabs.row_radius);

        // Historique
        ui.set_ext_history_title_visible(self.scene.history.title_visible);
        ui.set_ext_history_title_text(
            self.scene
                .history
                .title_text
                .clone()
                .unwrap_or_default()
                .into(),
        );
        ui.set_ext_history_filter_visible(self.scene.history.filter_visible);
        ui.set_ext_history_list_visible(self.scene.history.list_visible);
        ui.set_ext_history_clear_visible(self.scene.history.clear_visible);
        ui.set_ext_history_row_height(self.scene.history.row_height);
        ui.set_ext_history_row_radius(self.scene.history.row_radius);

        // Téléchargements
        ui.set_ext_downloads_title_visible(self.scene.downloads.title_visible);
        ui.set_ext_downloads_title_text(
            self.scene
                .downloads
                .title_text
                .clone()
                .unwrap_or_default()
                .into(),
        );
        ui.set_ext_downloads_directory_visible(self.scene.downloads.directory_visible);
        ui.set_ext_downloads_list_visible(self.scene.downloads.list_visible);
        ui.set_ext_downloads_progress_visible(self.scene.downloads.progress_visible);
        ui.set_ext_downloads_row_height(self.scene.downloads.row_height);
        ui.set_ext_downloads_row_radius(self.scene.downloads.row_radius);

        // Settings : sections non protégées seulement (2 Autorisations et 8
        // Extensions restent toujours visibles).
        let mut sections = [true; 9];
        for (index, visible) in self.scene.settings.section_visible.iter().enumerate() {
            if index == 2 || index >= sections.len() {
                if index < sections.len() {
                    sections[index] = true;
                }
            } else {
                sections[index] = *visible;
            }
        }
        ui.set_ext_settings_section_visible(
            Rc::new(slint::VecModel::from(sections.to_vec())).into(),
        );
        let mut options = Vec::new();
        for key in permissions::SETTINGS_OPTION_KEYS {
            options.push(
                self.scene
                    .settings
                    .options
                    .get(*key)
                    .copied()
                    .unwrap_or(true),
            );
        }
        ui.set_ext_settings_option_visible(Rc::new(slint::VecModel::from(options)).into());

        // Nœuds ajoutés par emplacement.
        let scene_nodes = self.scene.nodes.clone();
        for slot in permissions::ALLOWED_SLOTS {
            let nodes: Vec<UiNode> = scene_nodes
                .iter()
                .filter(|node| node.def.slot == *slot)
                .map(|node| self.ui_node(node))
                .collect();
            let model = Rc::new(slint::VecModel::from(nodes));
            match *slot {
                "toolbar.extra" => ui.set_toolbar_extra_nodes(model.into()),
                "home.extra" => ui.set_home_extra_nodes(model.into()),
                "tabs.extra" => ui.set_tabs_extra_nodes(model.into()),
                "history.extra" => ui.set_history_extra_nodes(model.into()),
                "downloads.extra" => ui.set_downloads_extra_nodes(model.into()),
                "settings.extra" => ui.set_settings_extra_nodes(model.into()),
                _ => {}
            }
        }
    }

    fn ui_node(&mut self, runtime: &RuntimeNode) -> UiNode {
        let node = &runtime.def;
        let image = node.image.as_ref().and_then(|path| self.load_image(path));
        let text = if node.kind == NodeKind::List {
            self.list_text(&node.source)
        } else {
            node.text.clone()
        };
        let color = node.color.unwrap_or(Rgba::rgb(238, 243, 255));
        let background = node.background.unwrap_or(Rgba {
            r: 255,
            g: 255,
            b: 255,
            a: 22,
        });
        let border = node.border_color.unwrap_or(Rgba {
            r: 255,
            g: 255,
            b: 255,
            a: 40,
        });
        UiNode {
            id: node.id.clone().into(),
            kind: node.kind as i32,
            x: node.x.value,
            x_percent: node.x.percent,
            y: node.y.value,
            y_percent: node.y.percent,
            width: node.width.value,
            width_percent: node.width.percent,
            height: node.height.value,
            height_percent: node.height.percent,
            text: text.into(),
            has_color: node.color.is_some(),
            color: color.to_slint(),
            has_background: node.background.is_some(),
            background: background.to_slint(),
            has_border_color: node.border_color.is_some(),
            border_color: border.to_slint(),
            radius: node.radius,
            border_width: node.border_width,
            font_size: node.font_size,
            bold: node.bold,
            align: node.align as i32,
            visible: node.visible,
            enabled: node.enabled,
            opacity: node.opacity,
            command: node.command.clone().into(),
            toggle_on: node.toggle_on,
            source: node.source.clone().into(),
            has_image: image.is_some(),
            image: image.unwrap_or_default(),
        }
    }

    fn list_text(&self, source: &str) -> String {
        let snapshot = &self.last_snapshot;
        let mut lines = Vec::new();
        match source {
            "tabs" => {
                for tab in snapshot["tabs"]["list"].as_array().into_iter().flatten() {
                    let marker = if tab["active"].as_bool().unwrap_or(false) {
                        "● "
                    } else {
                        ""
                    };
                    lines.push(format!("{marker}{}", tab["title"].as_str().unwrap_or("")));
                    if lines.len() >= 12 {
                        break;
                    }
                }
            }
            "history" => {
                for entry in snapshot["history"]["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    lines.push(format!("{}", entry["title"].as_str().unwrap_or("")));
                    if lines.len() >= 12 {
                        break;
                    }
                }
            }
            "downloads" => {
                for row in snapshot["downloads"]["list"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    lines.push(format!("{}", row["name"].as_str().unwrap_or("")));
                    if lines.len() >= 12 {
                        break;
                    }
                }
            }
            "commands" => {
                for command in snapshot["commands"].as_array().into_iter().flatten() {
                    lines.push(format!("{}", command["title"].as_str().unwrap_or("")));
                    if lines.len() >= 12 {
                        break;
                    }
                }
            }
            _ => {}
        }
        lines.join("\n")
    }
}

fn save_shared_storage(data_dir: &Path, id: &str, shared: &Arc<SharedState>) -> Result<(), String> {
    let Ok(store) = shared.storage.lock().map(|store| store.clone()) else {
        return Ok(());
    };
    let path = Store::path(data_dir, id);
    store
        .save(&path)
        .map_err(|e| format!("sauvegarde du stockage impossible : {e}"))
}

fn fit_code(fit: ImageFit) -> i32 {
    match fit {
        ImageFit::Cover => 0,
        ImageFit::Contain => 1,
        ImageFit::Fill => 2,
    }
}

fn toolbar_row(button: &scene::ToolbarButton) -> ToolbarButtonRow {
    let (color, has_color) = match button.color {
        Some(color) => (color.to_slint(), true),
        None => (slint::Color::from_rgb_u8(238, 243, 255), false),
    };
    let (image, has_icon) = match &button.icon {
        Some(path) => match slint::Image::load_from_path(path) {
            Ok(image) => (image, true),
            Err(_) => (slint::Image::default(), false),
        },
        None => (slint::Image::default(), false),
    };
    ToolbarButtonRow {
        id: button.id.clone().into(),
        kind: button.kind,
        visible: button.visible,
        size: button.size,
        color,
        has_color,
        has_icon,
        custom_icon: image,
    }
}

fn snapshot_events(previous: &Json, next: &Json) -> Vec<String> {
    let mut events = Vec::new();
    if previous["tabs"] != next["tabs"] {
        events.push("tabs.changed".to_string());
    }
    let previous_tabs = previous["tabs"]["list"].as_array();
    let next_tabs = next["tabs"]["list"].as_array();
    let previous_active_url = previous_tabs.and_then(|list| {
        let active = previous["tabs"]["active"].as_i64()?;
        list.iter()
            .find(|tab| tab["id"].as_i64() == Some(active))
            .and_then(|tab| tab["url"].as_str())
    });
    let next_active_url = next_tabs.and_then(|list| {
        let active = next["tabs"]["active"].as_i64()?;
        list.iter()
            .find(|tab| tab["id"].as_i64() == Some(active))
            .and_then(|tab| tab["url"].as_str())
    });
    if previous_active_url != next_active_url && !next_active_url.unwrap_or("").is_empty() {
        events.push("tabs.navigated".to_string());
    }
    if let (Some(old), Some(new)) = (previous_tabs, next_tabs) {
        let closed = old.iter().any(|tab| {
            let id = tab["id"].as_i64();
            id.is_some() && !new.iter().any(|other| other["id"].as_i64() == id)
        });
        if closed {
            events.push("tab.closed".to_string());
        }
    }
    if previous["history"] != next["history"] {
        events.push("history.changed".to_string());
    }
    if previous["downloads"] != next["downloads"] {
        events.push("downloads.changed".to_string());
    }
    if previous["settings"] != next["settings"] {
        events.push("settings.changed".to_string());
    }
    if previous["theme"] != next["theme"] {
        events.push("theme.changed".to_string());
    }
    events
}

pub enum ToggleOutcome {
    Changed,
    NeedsConsent,
    Failed(String),
}

/// Petite aide pour les tests : vérifie qu'un identifiant n'est pas protégé.
#[allow(dead_code)]
pub fn ensure_editable_id(id: &str) -> Result<(), String> {
    if permissions::is_protected(id) {
        Err(format!("zone protégée non modifiable : « {id} »"))
    } else {
        Ok(())
    }
}

#[allow(dead_code)]
fn _keep_dimension(_: Dimension) {}
#[allow(dead_code)]
fn _keep_rwlock(_: Option<Arc<RwLock<Json>>>) {}
#[allow(dead_code)]
fn _keep_consent_row(_: Option<ExtensionConsentRow>) {}
#[allow(dead_code)]
fn _keep_manifest(_: Option<ExtensionManifest>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_data(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "simul-ext-mod-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn write_extension(root: &Path, id: &str, permissions: &str, layout: &str, background: &str) {
        let dir = root.join("extensions").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("extension.json"),
            format!(
                r##"{{"id":"{id}","name":"Exemple {id}","version":"1.0.0","apiVersion":1,"permissions":[{permissions}],"contributes":{{"layout":{layout},"background":{background}}}}}"##
            ),
        )
        .unwrap();
    }

    #[test]
    fn declarative_extension_needs_consent_then_applies_and_disables() {
        let data = temp_data("declarative");
        write_extension(
            &data,
            "exemple.une",
            "\"ui.layout\",\"ui.background\"",
            r#"{"toolbar":{"height":56},"toolbar.star":{"visible":false}}"#,
            r##"{"type":"solid","color":"#102030"}"##,
        );
        let mut extensions = Extensions::new(&data, false);
        assert_eq!(extensions.entries.len(), 1);
        assert!(extensions.scene.toolbar.buttons.iter().all(|b| b.visible));
        assert!(matches!(
            extensions.toggle("exemple.une", true),
            ToggleOutcome::NeedsConsent
        ));
        assert!(extensions.pending_consent.is_some());
        assert!(extensions.accept_consent());
        assert_eq!(extensions.scene.toolbar.height, 56.0);
        assert!(matches!(
            extensions.scene.background,
            BackgroundDef::Solid(_)
        ));
        let star = extensions
            .scene
            .toolbar
            .buttons
            .iter()
            .find(|button| button.id == "toolbar.star")
            .unwrap();
        assert!(!star.visible);
        assert!(matches!(
            extensions.toggle("exemple.une", false),
            ToggleOutcome::Changed
        ));
        assert_eq!(extensions.scene.toolbar.height, 76.0);
        assert!(matches!(extensions.scene.background, BackgroundDef::Theme));
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn safe_mode_keeps_interface_default_and_blocks_activation() {
        let data = temp_data("safe");
        write_extension(
            &data,
            "exemple.safe",
            "\"ui.layout\"",
            r#"{"toolbar":{"height":50}}"#,
            "null",
        );
        // Simule un consentement déjà accordé et une extension activée.
        let path = registry::state_path(&data);
        registry::save_state(
            &path,
            &registry::StateDoc {
                entries: vec![registry::EntryState {
                    id: "exemple.safe".into(),
                    enabled: true,
                    order: 0,
                    granted: vec!["ui.layout".into()],
                }],
            },
        )
        .unwrap();
        let mut extensions = Extensions::new(&data, true);
        assert_eq!(extensions.scene.toolbar.height, 76.0);
        assert!(extensions.scene.tokens.accent.is_none());
        assert!(matches!(
            extensions.toggle("exemple.safe", true),
            ToggleOutcome::Failed(_)
        ));
        // Sans safe-mode, l'extension précédemment activée s'applique.
        let mut normal = Extensions::new(&data, false);
        assert_eq!(normal.scene.toolbar.height, 50.0);
        normal.shutdown_all();
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn order_changes_priority_between_extensions_and_reset_restores_defaults() {
        let data = temp_data("order");
        write_extension(
            &data,
            "exemple.a",
            "\"ui.layout\",\"ui.background\"",
            r#"{"toolbar":{"height":50}}"#,
            r##"{"type":"solid","color":"#111111"}"##,
        );
        write_extension(
            &data,
            "exemple.b",
            "\"ui.layout\",\"ui.background\"",
            r#"{"toolbar":{"height":90}}"#,
            r##"{"type":"solid","color":"#222222"}"##,
        );
        let path = registry::state_path(&data);
        registry::save_state(
            &path,
            &registry::StateDoc {
                entries: vec![
                    registry::EntryState {
                        id: "exemple.a".into(),
                        enabled: true,
                        order: 0,
                        granted: vec!["ui.layout".into(), "ui.background".into()],
                    },
                    registry::EntryState {
                        id: "exemple.b".into(),
                        enabled: true,
                        order: 1,
                        granted: vec!["ui.layout".into(), "ui.background".into()],
                    },
                ],
            },
        )
        .unwrap();
        let mut extensions = Extensions::new(&data, false);
        assert_eq!(extensions.scene.toolbar.height, 90.0);
        assert!(extensions.move_extension("exemple.b", -1));
        assert_eq!(extensions.scene.toolbar.height, 50.0);
        assert!(matches!(
            extensions.scene.background,
            BackgroundDef::Solid(Rgba {
                r: 0x22,
                g: 0x22,
                b: 0x22,
                ..
            })
        ));
        extensions.reset_defaults();
        assert_eq!(extensions.scene.toolbar.height, 76.0);
        assert!(matches!(extensions.scene.background, BackgroundDef::Theme));
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn snapshot_detects_tab_history_download_and_theme_events() {
        let base = json!({
            "tabs": {"count": 1, "active": 1, "list": [{"id": 1, "title": "A", "url": "https://a.test", "active": true}]},
            "history": {"count": 0, "entries": []},
            "downloads": {"count": 0, "list": []},
            "settings": {"theme_index": 0},
            "theme": {"index": 0, "custom": false}
        });
        let changed = json!({
            "tabs": {"count": 1, "active": 1, "list": [{"id": 1, "title": "B", "url": "https://b.test", "active": true}]},
            "history": {"count": 1, "entries": [{"url": "https://b.test", "title": "B", "visitedAt": 1}]},
            "downloads": {"count": 1, "list": [{"id": 1, "name": "f"}]},
            "settings": {"theme_index": 1},
            "theme": {"index": 1, "custom": false}
        });
        let events = snapshot_events(&base, &changed);
        for expected in [
            "tabs.changed",
            "tabs.navigated",
            "history.changed",
            "downloads.changed",
            "settings.changed",
            "theme.changed",
        ] {
            assert!(
                events.iter().any(|event| event == expected),
                "manquant : {expected}"
            );
        }
    }

    fn examples_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples")
    }

    #[test]
    fn default_scene_matches_reference_interface() {
        let scene = UiRuntime::default();
        assert_eq!(scene.toolbar.height, 76.0);
        assert_eq!(scene.toolbar.gap, 10.0);
        assert!(scene.toolbar.nav_visible && scene.toolbar.views_visible);
        assert!(scene.toolbar.loading_visible);
        assert!(scene.toolbar.buttons.iter().all(|button| button.visible));
        assert_eq!(scene.toolbar.buttons.len(), 12);
        assert!(
            scene
                .toolbar
                .buttons
                .iter()
                .any(|button| button.id == "toolbar.star" && button.kind == 20)
        );
        assert!(scene.tokens.accent.is_none());
        assert!(scene.tokens.surface.is_none());
        assert!(matches!(scene.background, BackgroundDef::Theme));
        assert!(scene.nodes.is_empty());
        assert!(
            scene.home.greeting_visible
                && scene.home.shortcuts_visible
                && scene.home.recent_visible
        );
        assert_eq!(scene.home.tile_size, 64.0);
        assert!(scene.tabs.panel_visible && scene.tabs.header_visible && scene.tabs.list_visible);
        assert_eq!(scene.tabs.panel_width, 252.0);
        assert!(
            scene.history.title_visible
                && scene.history.filter_visible
                && scene.history.list_visible
        );
        assert!(
            scene.downloads.title_visible
                && scene.downloads.directory_visible
                && scene.downloads.list_visible
        );
        assert!(
            scene
                .settings
                .section_visible
                .iter()
                .all(|visible| *visible)
        );
        assert!(scene.settings.options.is_empty());
        assert!(scene.media.bar_visible);
        assert!(
            scene.media.play_visible && scene.media.progress_visible && scene.media.close_visible
        );
    }

    #[test]
    fn shipped_examples_have_valid_manifests() {
        let examples = examples_dir();
        let expected = [
            "theme-crepuscule",
            "barre-compacte",
            "fond-carrousel",
            "onglets-actifs",
        ];
        for folder in expected {
            let path = examples.join(folder);
            assert!(path.is_dir(), "exemple manquant : {}", path.display());
            let manifest = manifest::load(&path)
                .unwrap_or_else(|error| panic!("exemple {folder} invalide : {error}"));
            assert!(
                manifest.warnings.is_empty(),
                "avertissements pour {folder} : {:?}",
                manifest.warnings
            );
            assert!(manifest.id.starts_with("exemple."), "{folder}");
        }
        let compact = manifest::load(&examples.join("barre-compacte")).unwrap();
        assert_eq!(compact.tokens.toolbar_height, Some(62.0));
        assert_eq!(compact.tokens.toolbar_gap, Some(6.0));
        let star = compact
            .overrides
            .iter()
            .find(|(id, _)| id == "toolbar.star")
            .expect("toolbar.star");
        assert_eq!(star.1.get("visible").and_then(Json::as_bool), Some(false));
        let theme = manifest::load(&examples.join("theme-crepuscule")).unwrap();
        assert!(matches!(
            theme.background,
            Some(BackgroundDef::Image { .. })
        ));
        let carousel = manifest::load(&examples.join("fond-carrousel")).unwrap();
        assert!(matches!(
            carousel.background,
            Some(BackgroundDef::Carousel { .. })
        ));
        if let Some(BackgroundDef::Carousel { images, .. }) = &carousel.background {
            assert_eq!(images.len(), 3);
            assert!(images.iter().all(|path| path.is_file()));
        }
        let onglets = manifest::load(&examples.join("onglets-actifs")).unwrap();
        assert!(onglets.script.is_some());
        assert_eq!(onglets.commands.len(), 2);
        assert!(
            onglets
                .nodes
                .iter()
                .any(|node| node.id == "toolbar.compteur" && node.kind == NodeKind::Button)
        );
        assert!(
            onglets
                .nodes
                .iter()
                .any(|node| node.id == "home.compteur-onglets" && node.kind == NodeKind::Text)
        );
    }

    #[test]
    fn declarative_examples_import_apply_and_reset() {
        let data = temp_data("examples-declarative");
        let examples = examples_dir();
        for folder in ["theme-crepuscule", "barre-compacte", "fond-carrousel"] {
            let id = registry::import_folder(&data, &examples.join(folder))
                .unwrap_or_else(|error| panic!("import {folder} : {error}"));
            assert!(id.starts_with("exemple."));
        }
        let mut extensions = Extensions::new(&data, false);
        assert_eq!(extensions.entries.len(), 3);
        assert!(
            extensions
                .entries
                .iter()
                .all(|entry| entry.manifest.is_some())
        );
        assert_eq!(extensions.scene.toolbar.height, 76.0);

        assert!(matches!(
            extensions.toggle("exemple.barre-compacte", true),
            ToggleOutcome::NeedsConsent
        ));
        assert!(extensions.accept_consent());
        assert_eq!(extensions.scene.toolbar.height, 62.0);
        assert_eq!(extensions.scene.toolbar.gap, 6.0);
        assert!(matches!(extensions.scene.background, BackgroundDef::Theme));
        let star = extensions
            .scene
            .toolbar
            .buttons
            .iter()
            .find(|button| button.id == "toolbar.star")
            .unwrap();
        assert!(!star.visible);
        let sorted_buttons = extensions.scene.toolbar.sorted_buttons();
        let ordered: Vec<&str> = sorted_buttons
            .iter()
            .map(|button| button.id.as_str())
            .collect();
        let key = ordered.iter().position(|id| *id == "toolbar.key").unwrap();
        let settings = ordered.iter().position(|id| *id == "app.settings").unwrap();
        assert_eq!(key, settings + 1);

        assert!(matches!(
            extensions.toggle("exemple.theme-crepuscule", true),
            ToggleOutcome::NeedsConsent
        ));
        assert!(extensions.accept_consent());
        assert!(matches!(
            extensions.scene.background,
            BackgroundDef::Image { .. }
        ));
        assert_eq!(extensions.scene.tokens.radius, Some(18.0));

        assert!(matches!(
            extensions.toggle("exemple.fond-carrousel", true),
            ToggleOutcome::NeedsConsent
        ));
        assert!(extensions.accept_consent());
        assert!(matches!(
            extensions.scene.background,
            BackgroundDef::Carousel { .. }
        ));
        assert_eq!(
            extensions.scene.tokens.accent.map(Rgba::hex),
            Some("#8ab4ff".into())
        );
        assert_eq!(extensions.scene.tokens.radius, Some(20.0));

        // Le mode sans échec ignore tout, même les extensions déjà activées.
        let safe = Extensions::new(&data, true);
        assert_eq!(safe.scene.toolbar.height, 76.0);
        assert!(matches!(safe.scene.background, BackgroundDef::Theme));
        assert!(
            safe.rows()
                .iter()
                .all(|row| row.state.contains("sans échec"))
        );
        drop(safe);

        extensions.reset_defaults();
        assert_eq!(extensions.scene.toolbar.height, 76.0);
        assert!(matches!(extensions.scene.background, BackgroundDef::Theme));
        assert!(extensions.scene.nodes.is_empty());
        assert!(
            extensions
                .rows()
                .iter()
                .all(|row| !row.enabled && row.granted == "Aucune")
        );
        extensions.shutdown_all();
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn script_example_runs_in_worker_and_updates_ui() {
        let data = temp_data("examples-script");
        let id = registry::import_folder(&data, &examples_dir().join("onglets-actifs")).unwrap();
        assert_eq!(id, "exemple.onglets-actifs");
        let mut extensions = Extensions::new(&data, false);
        extensions.set_snapshot(json!({
            "tabs": {
                "count": 2,
                "active": 1,
                "list": [
                    {"id": 1, "title": "Un", "url": "https://un.test", "active": true},
                    {"id": 2, "title": "Deux", "url": "https://deux.test", "active": false}
                ]
            },
            "history": {"count": 0, "entries": []},
            "downloads": {"count": 0, "list": []},
            "settings": {"theme_index": 0, "lightweight_ui": false, "hide_on_sites": true,
                         "hide_on_videos": true, "persistent_tabs": false, "adblock_enabled": true},
            "theme": {"index": 0, "custom": false}
        }));
        assert!(matches!(
            extensions.toggle("exemple.onglets-actifs", true),
            ToggleOutcome::NeedsConsent
        ));
        assert!(extensions.accept_consent());
        assert!(
            extensions
                .scene
                .nodes
                .iter()
                .any(|node| node.def.id == "toolbar.compteur")
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut updated = false;
        while std::time::Instant::now() < deadline {
            let drained = extensions.poll();
            assert!(
                drained.requests.is_empty(),
                "aucune requête attendue au démarrage"
            );
            let registered = extensions
                .entries
                .iter()
                .any(|entry| entry.runtime_commands.contains("onglets.suivant"));
            let text = extensions
                .scene
                .nodes
                .iter()
                .find(|node| node.def.id == "toolbar.compteur")
                .map(|node| node.def.text.as_str())
                .unwrap_or("");
            if registered
                && extensions.entries.iter().any(|entry| entry.ready)
                && text == "2 onglets"
                && extensions.logs_text().contains("Onglets actifs prêt")
            {
                updated = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(
            updated,
            "le worker n'a pas mis à jour l'interface ; journal :\n{}",
            extensions.logs_text()
        );
        assert!(extensions.logs_text().contains("Onglets actifs prêt"));
        assert!(matches!(
            extensions.toggle("exemple.onglets-actifs", false),
            ToggleOutcome::Changed
        ));
        // Après désactivation, plus de worker ni de nœuds ajoutés.
        assert!(matches!(extensions.scene.background, BackgroundDef::Theme));
        assert_eq!(extensions.scene.toolbar.height, 76.0);
        extensions.shutdown_all();
        let _ = fs::remove_dir_all(&data);
    }
}
