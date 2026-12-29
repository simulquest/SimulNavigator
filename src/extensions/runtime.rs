//! Runtime JavaScript V1 : un thread worker et un contexte QuickJS par
//! extension active. Aucun appel JS n'a lieu sur le thread de rendu.
//!
//! Le worker ne touche ni au disque ni à Slint : il lit un instantané JSON
//! partagé et dépose des messages/patches dans une boîte de sortie que le
//! thread principal draine périodiquement.

use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use rquickjs::{Context, Function, Module, Object, Runtime, Value};
use serde_json::{Map, Value as Json, json};

use super::{
    events,
    permissions::{self, Permission},
    scene::{self, NodeKind},
    storage::Store,
};

pub const HANDLER_TIMEOUT: Duration = Duration::from_secs(2);
pub const MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug)]
pub enum WorkerMessage {
    Ready,
    Log {
        level: String,
        message: String,
    },
    Override {
        id: String,
        props: Map<String, Json>,
    },
    TabSelect(i32),
    TabClose(i32),
    HistoryClear,
    DownloadCancel(i32),
    DownloadOpenFolder,
    CommandRegister(String),
    CommandExecute(String),
}

#[derive(Debug)]
pub enum WorkerCommand {
    Event(String),
    CallCommand(String),
    Shutdown,
}

pub struct SharedState {
    pub snapshot: RwLock<Json>,
    pub outbox: Mutex<Vec<WorkerMessage>>,
    pub storage: Mutex<Store>,
    pub storage_dirty: Mutex<bool>,
    pub declared_commands: Mutex<HashSet<String>>,
}

impl SharedState {
    pub fn new(snapshot: Json, storage: Store) -> Arc<Self> {
        Arc::new(Self {
            snapshot: RwLock::new(snapshot),
            outbox: Mutex::new(Vec::new()),
            storage: Mutex::new(storage),
            storage_dirty: Mutex::new(false),
            declared_commands: Mutex::new(HashSet::new()),
        })
    }

    pub fn push(&self, message: WorkerMessage) {
        if let Ok(mut outbox) = self.outbox.lock() {
            if outbox.len() < 1024 {
                outbox.push(message);
            }
        }
    }

    fn snapshot(&self) -> Json {
        self.snapshot
            .read()
            .map(|value| value.clone())
            .unwrap_or(Json::Null)
    }
}

pub struct WorkerHandle {
    pub tx: mpsc::Sender<WorkerCommand>,
    pub shared: Arc<SharedState>,
    pub alive: Arc<AtomicBool>,
    _thread: thread::JoinHandle<()>,
}

impl WorkerHandle {
    pub fn send(&self, command: WorkerCommand) -> bool {
        self.tx.send(command).is_ok()
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn stop(self) {
        let _ = self.tx.send(WorkerCommand::Shutdown);
        // Ne jamais joindre : un handler fautif ne doit pas bloquer l'interface.
        drop(self);
    }
}

#[derive(Clone)]
struct HostInfo {
    ext_id: String,
    permissions: Vec<Permission>,
    nodes: HashSet<String>,
    shared: Arc<SharedState>,
}

impl HostInfo {
    fn has(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

fn ok(value: Json) -> String {
    json!({ "ok": true, "value": value }).to_string()
}

fn ok_optional(value: Option<Json>) -> String {
    match value {
        Some(value) => ok(value),
        None => json!({ "ok": true }).to_string(),
    }
}

fn err(message: impl Into<String>) -> String {
    json!({ "ok": false, "error": message.into() }).to_string()
}

fn arg<'a>(args: &'a [Json], index: usize) -> Option<&'a Json> {
    args.get(index)
}

fn arg_str(args: &[Json], index: usize) -> Option<&str> {
    arg(args, index).and_then(Json::as_str)
}

fn arg_i32(args: &[Json], index: usize) -> Option<i32> {
    arg(args, index).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_f64().map(|f| f as i64))
            .and_then(|v| i32::try_from(v).ok())
    })
}

fn host_call(info: &HostInfo, namespace: &str, method: &str, args_json: &str) -> String {
    let args: Vec<Json> = match serde_json::from_str(args_json) {
        Ok(Json::Array(values)) => values,
        Ok(_) => return err("arguments invalides"),
        Err(_) => return err("arguments JSON invalides"),
    };
    match namespace {
        "ui" => host_ui(info, method, &args),
        "tabs" => host_tabs(info, method, &args),
        "history" => host_history(info, method, &args),
        "downloads" => host_downloads(info, method, &args),
        "settings" => host_settings(info, method, &args),
        "storage" => host_storage(info, method, &args),
        "commands" => host_commands(info, method, &args),
        "log" => {
            let level = arg_str(&args, 0).unwrap_or("info").to_string();
            let message = arg_str(&args, 1).unwrap_or("").to_string();
            info.shared.push(WorkerMessage::Log { level, message });
            ok(Json::Null)
        }
        _ => err(format!("espace de noms inconnu : {namespace}")),
    }
}

fn set_props(info: &HostInfo, id: &str, props: &Map<String, Json>) -> Result<(), String> {
    if id.is_empty() || id.chars().count() > 64 {
        return Err("identifiant invalide".into());
    }
    if permissions::is_protected(id) {
        return Err(format!("zone protégée non modifiable : « {id} »"));
    }
    if info.nodes.contains(id) {
        if !info.has(Permission::UiElements) {
            return Err("permission manquante : ui.elements".into());
        }
        let mut dummy = scene::NodeDef::default_for(id, "home.extra", NodeKind::Rectangle);
        scene::apply_node_dynamic(&mut dummy, props)?;
        info.shared.push(WorkerMessage::Override {
            id: id.to_string(),
            props: props.clone(),
        });
        return Ok(());
    }
    if !info.has(Permission::UiLayout) {
        return Err("permission manquante : ui.layout".into());
    }
    if !permissions::is_known_override_id(id) {
        return Err(format!("élément inconnu ou non personnalisable : « {id} »"));
    }
    for key in props.keys() {
        if !permissions::property_allowed(id, key) {
            return Err(format!("propriété « {key} » non autorisée pour « {id} »"));
        }
    }
    info.shared.push(WorkerMessage::Override {
        id: id.to_string(),
        props: props.clone(),
    });
    Ok(())
}

fn host_ui(info: &HostInfo, method: &str, args: &[Json]) -> String {
    match method {
        "set" => {
            let Some(id) = arg_str(args, 0) else {
                return err("identifiant manquant");
            };
            let Some(Json::Object(props)) = arg(args, 1) else {
                return err("objet de propriétés attendu");
            };
            match set_props(info, id, props) {
                Ok(()) => ok(Json::Bool(true)),
                Err(error) => err(error),
            }
        }
        "setVisible" => {
            let Some(id) = arg_str(args, 0) else {
                return err("identifiant manquant");
            };
            let visible = arg(args, 1).and_then(Json::as_bool).unwrap_or(false);
            let mut props = Map::new();
            props.insert("visible".into(), Json::Bool(visible));
            match set_props(info, id, &props) {
                Ok(()) => ok(Json::Bool(true)),
                Err(error) => err(error),
            }
        }
        "node" => {
            let Some(id) = arg_str(args, 0) else {
                return err("identifiant manquant");
            };
            let snapshot = info.shared.snapshot();
            let found = snapshot["ui"]["nodes"]
                .as_array()
                .and_then(|nodes| nodes.iter().find(|node| node["id"] == id))
                .cloned();
            ok_optional(found)
        }
        _ => err(format!("méthode ctx.ui inconnue : {method}")),
    }
}

fn snapshot_tabs(info: &HostInfo) -> Json {
    info.shared.snapshot()["tabs"].clone()
}

fn host_tabs(info: &HostInfo, method: &str, args: &[Json]) -> String {
    let tabs = snapshot_tabs(info);
    match method {
        "count" => {
            if !info.has(Permission::TabsRead) {
                return err("permission manquante : tabs.read");
            }
            ok(json!(tabs["count"].as_i64().unwrap_or(0)))
        }
        "active" => {
            if !info.has(Permission::TabsRead) {
                return err("permission manquante : tabs.read");
            }
            ok(tabs["active"].clone())
        }
        "list" => {
            if !info.has(Permission::TabsRead) {
                return err("permission manquante : tabs.read");
            }
            ok(tabs["list"].clone())
        }
        "select" | "close" => {
            if !info.has(Permission::TabsManage) {
                return err("permission manquante : tabs.manage");
            }
            let Some(id) = arg_i32(args, 0) else {
                return err("identifiant d'onglet numérique attendu");
            };
            let exists = tabs["list"]
                .as_array()
                .is_some_and(|list| list.iter().any(|tab| tab["id"].as_i64() == Some(id as i64)));
            if !exists {
                return err(format!("onglet inconnu : {id}"));
            }
            if method == "select" {
                info.shared.push(WorkerMessage::TabSelect(id));
            } else {
                info.shared.push(WorkerMessage::TabClose(id));
            }
            ok(Json::Bool(true))
        }
        _ => err(format!("méthode ctx.tabs inconnue : {method}")),
    }
}

fn host_history(info: &HostInfo, method: &str, args: &[Json]) -> String {
    let history = info.shared.snapshot()["history"].clone();
    match method {
        "count" => {
            if !info.has(Permission::HistoryRead) {
                return err("permission manquante : history.read");
            }
            ok(json!(history["count"].as_i64().unwrap_or(0)))
        }
        "search" => {
            if !info.has(Permission::HistoryRead) {
                return err("permission manquante : history.read");
            }
            let query = arg_str(args, 0).unwrap_or("").trim().to_lowercase();
            if query.chars().count() > 120 {
                return err("requête trop longue");
            }
            let mut results = Vec::new();
            if let Some(entries) = history["entries"].as_array() {
                for entry in entries {
                    let title = entry["title"].as_str().unwrap_or("").to_lowercase();
                    let url = entry["url"].as_str().unwrap_or("").to_lowercase();
                    if query.is_empty() || title.contains(&query) || url.contains(&query) {
                        results.push(entry.clone());
                        if results.len() >= 100 {
                            break;
                        }
                    }
                }
            }
            ok(Json::Array(results))
        }
        "clear" => {
            if !info.has(Permission::HistoryControl) {
                return err("permission manquante : history.control");
            }
            info.shared.push(WorkerMessage::HistoryClear);
            ok(Json::Bool(true))
        }
        _ => err(format!("méthode ctx.history inconnue : {method}")),
    }
}

fn host_downloads(info: &HostInfo, method: &str, args: &[Json]) -> String {
    let downloads = info.shared.snapshot()["downloads"].clone();
    match method {
        "count" => {
            if !info.has(Permission::DownloadsRead) {
                return err("permission manquante : downloads.read");
            }
            ok(json!(downloads["count"].as_i64().unwrap_or(0)))
        }
        "list" => {
            if !info.has(Permission::DownloadsRead) {
                return err("permission manquante : downloads.read");
            }
            ok(downloads["list"].clone())
        }
        "cancel" => {
            if !info.has(Permission::DownloadsControl) {
                return err("permission manquante : downloads.control");
            }
            let Some(id) = arg_i32(args, 0) else {
                return err("identifiant numérique attendu");
            };
            let exists = downloads["list"]
                .as_array()
                .is_some_and(|list| list.iter().any(|row| row["id"].as_i64() == Some(id as i64)));
            if !exists {
                return err(format!("téléchargement inconnu : {id}"));
            }
            info.shared.push(WorkerMessage::DownloadCancel(id));
            ok(Json::Bool(true))
        }
        "openFolder" => {
            if !info.has(Permission::DownloadsControl) {
                return err("permission manquante : downloads.control");
            }
            info.shared.push(WorkerMessage::DownloadOpenFolder);
            ok(Json::Bool(true))
        }
        _ => err(format!("méthode ctx.downloads inconnue : {method}")),
    }
}

fn host_settings(info: &HostInfo, method: &str, args: &[Json]) -> String {
    match method {
        "get" => {
            if !info.has(Permission::SettingsRead) {
                return err("permission manquante : settings.read");
            }
            let Some(key) = arg_str(args, 0) else {
                return err("clé attendue");
            };
            if !permissions::settings_key_allowed(key) {
                return err(format!("réglage non accessible : « {key} »"));
            }
            let snapshot = info.shared.snapshot();
            ok(snapshot["settings"].get(key).cloned().unwrap_or(Json::Null))
        }
        _ => err(format!("méthode ctx.settings inconnue : {method}")),
    }
}

fn host_storage(info: &HostInfo, method: &str, args: &[Json]) -> String {
    if !info.has(Permission::Storage) {
        return err("permission manquante : storage");
    }
    let Ok(mut store) = info.shared.storage.lock() else {
        return err("stockage indisponible");
    };
    match method {
        "get" => {
            let Some(key) = arg_str(args, 0) else {
                return err("clé attendue");
            };
            ok_optional(store.get(key))
        }
        "set" => {
            let Some(key) = arg_str(args, 0) else {
                return err("clé attendue");
            };
            let value = arg(args, 1).cloned().unwrap_or(Json::Null);
            match store.set(key, value) {
                Ok(()) => {
                    if let Ok(mut dirty) = info.shared.storage_dirty.lock() {
                        *dirty = true;
                    }
                    ok(Json::Bool(true))
                }
                Err(error) => err(error),
            }
        }
        "remove" => {
            let Some(key) = arg_str(args, 0) else {
                return err("clé attendue");
            };
            match store.remove(key) {
                Ok(removed) => {
                    if let Ok(mut dirty) = info.shared.storage_dirty.lock() {
                        *dirty = true;
                    }
                    ok(Json::Bool(removed))
                }
                Err(error) => err(error),
            }
        }
        _ => err(format!("méthode ctx.storage inconnue : {method}")),
    }
}

fn host_commands(info: &HostInfo, method: &str, args: &[Json]) -> String {
    if !info.has(Permission::Commands) {
        return err("permission manquante : commands");
    }
    let Some(id) = arg_str(args, 0) else {
        return err("identifiant de commande attendu");
    };
    if !permissions::is_valid_command_id(id) {
        return err(format!("identifiant de commande invalide : « {id} »"));
    }
    match method {
        "register" => {
            if permissions::is_reserved_command(id) {
                return err(format!("commande réservée par le navigateur : « {id} »"));
            }
            let inserted = info
                .shared
                .declared_commands
                .lock()
                .map(|mut commands| commands.insert(id.to_string()))
                .unwrap_or(false);
            if inserted {
                info.shared
                    .push(WorkerMessage::CommandRegister(id.to_string()));
            }
            ok(Json::Bool(true))
        }
        "execute" => {
            info.shared
                .push(WorkerMessage::CommandExecute(id.to_string()));
            ok(Json::Bool(true))
        }
        _ => err(format!("méthode ctx.commands inconnue : {method}")),
    }
}

const BOOTSTRAP: &str = r#"
const __EVENTS = ["ready","tabs.changed","tabs.navigated","tab.closed","history.changed","downloads.changed","settings.changed","ui.click","command.executed","theme.changed"];
globalThis.__handlers = Object.create(null);
globalThis.__commands = Object.create(null);
globalThis.__info = JSON.parse(__ext_info());

globalThis.__host_json = function(ns, method, args) {
  let raw;
  try { raw = String(__host_call(String(ns), String(method), JSON.stringify(args || []))); }
  catch (e) { throw new Error("appel hôte impossible : " + e); }
  let res;
  try { res = JSON.parse(raw); } catch (e) { throw new Error("réponse de l'hôte invalide"); }
  if (!res || !res.ok) { throw new Error((res && res.error) || "action refusée"); }
  return res;
};
globalThis.__has = function(permission) {
  return __info.permissions.indexOf(permission) >= 0;
};
globalThis.__build_ctx = function() {
  const call = (ns, method, args) => __host_json(ns, method, args).value;
  const requirePerm = (permission) => {
    if (!__has(permission)) throw new Error("permission manquante : " + permission);
  };
  const ui = {
    set(id, props) { return call("ui", "set", [String(id), props || {}]); },
    show(id) { return call("ui", "setVisible", [String(id), true]); },
    hide(id) { return call("ui", "setVisible", [String(id), false]); },
    setVisible(id, visible) { return call("ui", "setVisible", [String(id), !!visible]); },
    node(id) { return call("ui", "node", [String(id)]); }
  };
  const tabs = {
    count() { return call("tabs", "count", []); },
    active() { return call("tabs", "active", []); },
    list() { return call("tabs", "list", []); },
    select(id) { return call("tabs", "select", [Number(id)]); },
    close(id) { return call("tabs", "close", [Number(id)]); }
  };
  const history = {
    count() { return call("history", "count", []); },
    search(query) { return call("history", "search", [String(query == null ? "" : query)]); },
    clear() { return call("history", "clear", []); }
  };
  const downloads = {
    count() { return call("downloads", "count", []); },
    list() { return call("downloads", "list", []); },
    cancel(id) { return call("downloads", "cancel", [Number(id)]); },
    openFolder() { return call("downloads", "openFolder", []); }
  };
  const settings = {
    get(key) { return call("settings", "get", [String(key)]); }
  };
  const storage = {
    get(key) { return call("storage", "get", [String(key)]); },
    set(key, value) { return call("storage", "set", [String(key), value]); },
    remove(key) { return call("storage", "remove", [String(key)]); }
  };
  const commands = {
    register(id, fn) {
      requirePerm("commands");
      if (typeof fn !== "function") throw new Error("fonction attendue pour la commande");
      call("commands", "register", [String(id)]);
      __commands[String(id)] = fn;
    },
    execute(id) {
      requirePerm("commands");
      const key = String(id);
      const fn = __commands[key];
      if (fn) { fn(); return true; }
      return call("commands", "execute", [key]);
    }
  };
  const events = {
    on(name, fn) {
      requirePerm("events");
      const key = String(name);
      if (__EVENTS.indexOf(key) < 0) throw new Error("événement inconnu : " + key);
      if (typeof fn !== "function") throw new Error("fonction attendue pour l'événement");
      if (!__handlers[key]) __handlers[key] = [];
      __handlers[key].push(fn);
    },
    off(name, fn) {
      requirePerm("events");
      const list = __handlers[String(name)];
      if (!list) return;
      const index = list.indexOf(fn);
      if (index >= 0) list.splice(index, 1);
    }
  };
  const joinArgs = (args) => {
    const parts = [];
    for (let i = 0; i < args.length; i++) {
      const value = args[i];
      try { parts.push(typeof value === "string" ? value : JSON.stringify(value)); }
      catch (e) { parts.push(String(value)); }
    }
    return parts.join(" ");
  };
  const log = {
    info(...args) { try { call("log", "write", ["info", joinArgs(args)]); } catch (e) {} },
    warn(...args) { try { call("log", "write", ["warn", joinArgs(args)]); } catch (e) {} },
    error(...args) { try { call("log", "write", ["error", joinArgs(args)]); } catch (e) {} }
  };
  return {
    ui: ui,
    tabs: tabs,
    history: history,
    downloads: downloads,
    settings: settings,
    storage: storage,
    commands: commands,
    events: events,
    log: log
  };
};
globalThis.formatError = function(e) {
  if (e && typeof e === "object") {
    const message = e.message === undefined ? "" : String(e.message);
    const stack = e.stack === undefined ? "" : String(e.stack);
    if (message && stack && stack.indexOf(message) < 0) return message + "\n" + stack;
    if (message) return message;
    if (stack) return stack;
  }
  return String(e);
};
globalThis.__dispatch_event = function(name) {
  const list = __handlers[name];
  if (!list || !list.length) return;
  let state = {};
  try { state = JSON.parse(String(__snapshot_json())); } catch (e) { state = {}; }
  const event = { type: name, snapshot: state };
  const copy = list.slice();
  for (let i = 0; i < copy.length; i++) {
    try { copy[i](event); }
    catch (e) {
      const detail = formatError(e);
      try { __host_call("log", "write", JSON.stringify(["error", "Gestionnaire « " + name + " » : " + detail])); } catch (_) {}
    }
  }
};
globalThis.__invoke_command = function(id) {
  const fn = __commands[id];
  if (!fn) return false;
  try { fn(); return true; }
  catch (e) {
    const detail = formatError(e);
    try { __host_call("log", "write", JSON.stringify(["error", "Commande « " + id + " » : " + detail])); } catch (_) {}
    return false;
  }
};
"#;

pub fn spawn_worker(
    ext_id: &str,
    source: String,
    permissions: Vec<Permission>,
    nodes: HashSet<String>,
    shared: Arc<SharedState>,
) -> Result<WorkerHandle, String> {
    let (tx, rx) = mpsc::channel::<WorkerCommand>();
    let info = HostInfo {
        ext_id: ext_id.to_string(),
        permissions,
        nodes,
        shared: shared.clone(),
    };
    let thread_shared = shared.clone();
    let thread_name = format!("ext-{ext_id}");
    let alive = Arc::new(AtomicBool::new(true));
    let thread_alive = alive.clone();
    let handle = thread::Builder::new()
        .name(thread_name)
        .stack_size(2 * 1024 * 1024)
        .spawn(move || {
            struct AliveGuard(Arc<AtomicBool>);
            impl Drop for AliveGuard {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _guard = AliveGuard(thread_alive);
            if let Err(error) = run_worker(&rx, &info, &source, &thread_shared) {
                thread_shared.push(WorkerMessage::Log {
                    level: "error".into(),
                    message: error,
                });
            }
        })
        .map_err(|e| format!("thread worker impossible : {e}"))?;
    Ok(WorkerHandle {
        tx,
        shared,
        alive,
        _thread: handle,
    })
}

fn run_worker(
    rx: &mpsc::Receiver<WorkerCommand>,
    info: &HostInfo,
    source: &str,
    shared: &Arc<SharedState>,
) -> Result<(), String> {
    let runtime = Runtime::new().map_err(|e| format!("QuickJS indisponible : {e}"))?;
    runtime.set_memory_limit(MEMORY_LIMIT_BYTES);
    runtime.set_max_stack_size(512 * 1024);
    let deadline: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
    let interrupt_deadline = deadline.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        interrupt_deadline
            .lock()
            .ok()
            .and_then(|value| *value)
            .is_some_and(|limit| Instant::now() > limit)
    })));
    let context =
        Context::full(&runtime).map_err(|e| format!("contexte QuickJS impossible : {e}"))?;
    let mut activated = false;
    let mut deactivated = false;
    let _ = info.ext_id.len();

    context.with(|ctx| -> Result<(), String> {
        let reply_info = {
            let permissions: Vec<&str> = info.permissions.iter().map(|p| p.id()).collect();
            json!({ "id": info.ext_id, "permissions": permissions }).to_string()
        };
        let host_info = info.clone();
        let host_fn = Function::new(
            ctx.clone(),
            move |namespace: String, method: String, args: String| -> String {
                host_call(&host_info, &namespace, &method, &args)
            },
        )
        .map_err(|e| format!("pont hôte : {e}"))?;
        ctx.globals()
            .set("__host_call", host_fn)
            .map_err(|e| format!("pont hôte : {e}"))?;
        let info_json = reply_info.clone();
        let ext_info_fn = Function::new(ctx.clone(), move || -> String { info_json.clone() })
            .map_err(|e| format!("pont hôte : {e}"))?;
        ctx.globals()
            .set("__ext_info", ext_info_fn)
            .map_err(|e| format!("pont hôte : {e}"))?;
        let snapshot_shared = shared.clone();
        let snapshot_fn = Function::new(ctx.clone(), move || -> String {
            snapshot_shared.snapshot().to_string()
        })
        .map_err(|e| format!("pont hôte : {e}"))?;
        ctx.globals()
            .set("__snapshot_json", snapshot_fn)
            .map_err(|e| format!("pont hôte : {e}"))?;

        let eval_script =
            |code: &str, deadline_ref: &Arc<Mutex<Option<Instant>>>| -> Result<Value, String> {
                if let Ok(mut guard) = deadline_ref.lock() {
                    *guard = Some(Instant::now() + HANDLER_TIMEOUT);
                }
                let result = ctx.eval::<Value, _>(code.to_string());
                if let Ok(mut guard) = deadline_ref.lock() {
                    *guard = None;
                }
                result.map_err(|_| caught_error(&ctx))
            };

        eval_script(BOOTSTRAP, &deadline)?;
        let module = Module::declare(ctx.clone(), "main.js", source.to_string())
            .map_err(|e| format!("module JS invalide : {e}"))?;
        let (module, promise) = module.eval().map_err(|_| caught_error(&ctx))?;
        if let Ok(mut guard) = deadline.lock() {
            *guard = Some(Instant::now() + HANDLER_TIMEOUT);
        }
        let _ = promise.result::<Value>();
        if let Ok(mut guard) = deadline.lock() {
            *guard = None;
        }
        pump_jobs(&ctx)?;
        let namespace = module
            .namespace()
            .map_err(|e| format!("exports du module illisibles : {e}"))?;
        let activate: Function = namespace
            .get("activate")
            .map_err(|_| "main.js doit exporter « activate(ctx) »".to_string())?;
        let ctx_object: Value = eval_script("__build_ctx()", &deadline)?;
        if let Ok(mut guard) = deadline.lock() {
            *guard = Some(Instant::now() + HANDLER_TIMEOUT);
        }
        let call_result = activate.call::<_, Value>((ctx_object,));
        if let Ok(mut guard) = deadline.lock() {
            *guard = None;
        }
        if let Err(_) = call_result {
            return Err(format!("activate(ctx) a échoué : {}", caught_error(&ctx)));
        }
        pump_jobs(&ctx)?;
        activated = true;
        shared.push(WorkerMessage::Ready);

        loop {
            match rx.recv() {
                Ok(WorkerCommand::Event(name)) => {
                    if !events::is_valid_event(&name) {
                        continue;
                    }
                    let code = format!("__dispatch_event({})", json!(name));
                    if let Err(error) = eval_script(&code, &deadline) {
                        shared.push(WorkerMessage::Log {
                            level: "error".into(),
                            message: format!("Événement « {name} » interrompu : {error}"),
                        });
                    }
                    if let Err(error) = pump_jobs(&ctx) {
                        shared.push(WorkerMessage::Log {
                            level: "error".into(),
                            message: error,
                        });
                    }
                }
                Ok(WorkerCommand::CallCommand(id)) => {
                    let code = format!("__invoke_command({})", json!(id));
                    if let Err(error) = eval_script(&code, &deadline) {
                        shared.push(WorkerMessage::Log {
                            level: "error".into(),
                            message: format!("Commande « {id} » interrompue : {error}"),
                        });
                    }
                    if let Err(error) = pump_jobs(&ctx) {
                        shared.push(WorkerMessage::Log {
                            level: "error".into(),
                            message: error,
                        });
                    }
                }
                Ok(WorkerCommand::Shutdown) | Err(_) => {
                    if activated && !deactivated {
                        if let Ok(deactivate) = namespace.get::<_, Function>("deactivate") {
                            if let Ok(mut guard) = deadline.lock() {
                                *guard = Some(Instant::now() + HANDLER_TIMEOUT);
                            }
                            let _ = deactivate.call::<_, Value>(());
                            if let Ok(mut guard) = deadline.lock() {
                                *guard = None;
                            }
                            let _ = pump_jobs(&ctx);
                        }
                        deactivated = true;
                    }
                    break;
                }
            }
        }
        Ok(())
    })
}

fn pump_jobs(ctx: &rquickjs::Ctx<'_>) -> Result<(), String> {
    let mut count = 0usize;
    while ctx.execute_pending_job() {
        count += 1;
        if count > 100_000 {
            return Err("trop de microtâches en attente".into());
        }
    }
    Ok(())
}

fn caught_error(ctx: &rquickjs::Ctx<'_>) -> String {
    let value = ctx.catch();
    if let Some(object) = value.as_object() {
        if let Ok(message) = object.get::<_, String>("message") {
            if !message.is_empty() {
                return message;
            }
        }
    }
    if let Some(text) = value.as_string() {
        if let Ok(text) = text.to_string() {
            return text;
        }
    }
    "erreur JavaScript".into()
}

#[allow(dead_code)]
fn _keep_object_import(_: Option<Object<'_>>) {}
