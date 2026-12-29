//! Manifeste `extension.json` : validation stricte, bornes et permissions.

use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use super::{
    permissions::{self, Permission},
    scene::{self, BackgroundDef, NodeDef, Tokens},
};

pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
pub const MAX_SCRIPT_BYTES: u64 = 1024 * 1024;
pub const MAX_EXTENSION_BYTES: u64 = 16 * 1024 * 1024;
pub const API_VERSION: u32 = 1;

#[derive(Clone, Debug)]
pub struct CommandDecl {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct ExtensionManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub permissions: Vec<Permission>,
    pub tokens: Tokens,
    pub background: Option<BackgroundDef>,
    pub overrides: Vec<(String, Map<String, Value>)>,
    pub nodes: Vec<NodeDef>,
    pub commands: Vec<CommandDecl>,
    pub script: Option<PathBuf>,
    pub warnings: Vec<String>,
}

impl ExtensionManifest {
    pub fn has(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

fn required_string(
    map: &Map<String, Value>,
    key: &str,
    max_chars: usize,
) -> Result<String, String> {
    let value = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("champ obligatoire « {key} » manquant"))?
        .trim();
    if value.is_empty() {
        return Err(format!("champ « {key} » vide"));
    }
    if value.chars().count() > max_chars {
        return Err(format!(
            "champ « {key} » trop long ({max_chars} caractères max)"
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(format!("champ « {key} » contient un caractère de contrôle"));
    }
    Ok(value.to_string())
}

fn optional_string(
    map: &Map<String, Value>,
    key: &str,
    max_chars: usize,
) -> Result<String, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.chars().count() > max_chars {
                return Err(format!(
                    "champ « {key} » trop long ({max_chars} caractères max)"
                ));
            }
            if trimmed.chars().any(char::is_control) {
                return Err(format!("champ « {key} » contient un caractère de contrôle"));
            }
            Ok(trimmed.to_string())
        }
        Some(_) => Err(format!("champ « {key} » doit être une chaîne")),
    }
}

fn check_extension_size(root: &Path) -> Result<(), String> {
    let mut total = 0u64;
    let mut files = 0usize;
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries =
            fs::read_dir(&directory).map_err(|e| format!("dossier d'extension illisible : {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
            if metadata.file_type().is_symlink() {
                return Err(
                    "les liens symboliques ne sont pas autorisés dans une extension".into(),
                );
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                files += 1;
                if files > 256 {
                    return Err("extension trop volumineuse (256 fichiers maximum)".into());
                }
                total = total.saturating_add(metadata.len());
                if total > MAX_EXTENSION_BYTES {
                    return Err("extension trop volumineuse (16 Mio maximum)".into());
                }
            }
        }
    }
    Ok(())
}

fn read_script(root: &Path, relative: &str) -> Result<(PathBuf, String), String> {
    let trimmed = relative.trim();
    if trimmed.is_empty() {
        return Err("chemin de script vide".into());
    }
    if trimmed.len() > 160
        || trimmed.contains(':')
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
    {
        return Err("chemin de script invalide".into());
    }
    let path = Path::new(trimmed);
    if path.components().any(|component| {
        matches!(
            component,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        return Err("le script doit rester dans le dossier de l'extension".into());
    }
    if path.extension().and_then(|ext| ext.to_str()) != Some("js") {
        return Err("le script principal doit être un fichier .js".into());
    }
    let full = root.join(path);
    let metadata =
        fs::symlink_metadata(&full).map_err(|_| format!("script introuvable : {trimmed}"))?;
    if !metadata.is_file() || metadata.len() > MAX_SCRIPT_BYTES {
        return Err("script principal absent ou trop volumineux (1 Mio maximum)".into());
    }
    let root_canonical = root.canonicalize().map_err(|e| e.to_string())?;
    let canonical = full.canonicalize().map_err(|e| e.to_string())?;
    if !canonical.starts_with(&root_canonical) {
        return Err("script hors du dossier de l'extension".into());
    }
    let mut source = String::new();
    fs::File::open(&canonical)
        .and_then(|file| file.take(MAX_SCRIPT_BYTES + 1).read_to_string(&mut source))
        .map_err(|e| format!("script illisible : {e}"))?;
    if source.len() as u64 > MAX_SCRIPT_BYTES {
        return Err("script trop volumineux (1 Mio maximum)".into());
    }
    let source = source.trim_start_matches('\u{feff}').to_string();
    Ok((canonical, source))
}

/// Lit et valide `extension.json` dans `root`.
pub fn load(root: &Path) -> Result<ExtensionManifest, String> {
    let manifest_path = root.join("extension.json");
    let metadata = fs::metadata(&manifest_path)
        .map_err(|_| "fichier extension.json introuvable".to_string())?;
    if !metadata.is_file() {
        return Err("extension.json n'est pas un fichier".into());
    }
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err("extension.json trop volumineux (64 Ko maximum)".into());
    }
    let mut text = String::new();
    fs::File::open(&manifest_path)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_string(&mut text))
        .map_err(|e| format!("extension.json illisible : {e}"))?;
    if text.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("extension.json trop volumineux (64 Ko maximum)".into());
    }
    check_extension_size(root)?;
    parse(root, text.trim_start_matches('\u{feff}'))
}

pub fn parse(root: &Path, text: &str) -> Result<ExtensionManifest, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|e| format!("JSON invalide dans extension.json : {e}"))?;
    let map = value
        .as_object()
        .ok_or_else(|| "extension.json doit contenir un objet JSON".to_string())?;
    let id = required_string(map, "id", 64)?;
    if !permissions::is_valid_id(&id) {
        return Err(format!(
            "identifiant d'extension invalide « {id} » (minuscules, chiffres, . _ - ; 2 à 64 caractères)"
        ));
    }
    let name = required_string(map, "name", 80)?;
    let version = required_string(map, "version", 32)?;
    let description = optional_string(map, "description", 300)?;
    let author = optional_string(map, "author", 80)?;
    let api_version = match map.get("apiVersion").or_else(|| map.get("api_version")) {
        Some(Value::Number(number)) => number.as_u64().map(|v| v as u32),
        Some(Value::String(s)) => s.trim().parse::<u32>().ok(),
        _ => None,
    };
    let api_version = api_version.ok_or_else(|| "champ « apiVersion » obligatoire".to_string())?;
    if api_version != API_VERSION {
        return Err(format!(
            "version d'API {api_version} non prise en charge (cette version du navigateur accepte apiVersion {API_VERSION})"
        ));
    }

    let mut permissions = Vec::new();
    if let Some(value) = map.get("permissions") {
        let list = value
            .as_array()
            .ok_or_else(|| "« permissions » doit être une liste".to_string())?;
        for entry in list {
            let name = entry
                .as_str()
                .ok_or_else(|| "permission invalide (chaîne attendue)".to_string())?;
            let Some(permission) = Permission::parse(name) else {
                if Permission::is_reserved_v2(name) {
                    return Err(format!(
                        "permission « {name} » réservée pour une version future et non prise en charge"
                    ));
                }
                return Err(format!("permission inconnue : « {name} »"));
            };
            if !permissions.contains(&permission) {
                permissions.push(permission);
            }
        }
        if permissions.len() > Permission::ALL.len() {
            return Err("trop de permissions".into());
        }
    }
    let has = |permission: Permission| permissions.contains(&permission);

    let mut warnings = Vec::new();
    let contributes = match map.get("contributes") {
        Some(Value::Object(contributes)) => Some(contributes.clone()),
        Some(Value::Null) | None => None,
        Some(_) => return Err("« contributes » doit être un objet".into()),
    };
    const CONTRIB_KEYS: &[&str] = &[
        "tokens",
        "background",
        "layout",
        "elements",
        "commands",
        "scripts",
    ];
    if let Some(contributes) = &contributes {
        for key in contributes.keys() {
            if !CONTRIB_KEYS.contains(&key.as_str()) {
                warnings.push(format!("contribution inconnue « {key} » ignorée"));
            }
        }
    }

    let mut tokens = Tokens::default();
    let mut background = None;
    let mut overrides: Vec<(String, Map<String, Value>)> = Vec::new();
    let mut nodes: Vec<NodeDef> = Vec::new();
    let mut commands: Vec<CommandDecl> = Vec::new();
    let mut script = None;
    let mut scratch = scene::UiRuntime::default();

    if let Some(contributes) = &contributes {
        if let Some(value) = contributes.get("tokens") {
            if !has(Permission::UiLayout) {
                return Err("la contribution « tokens » nécessite la permission ui.layout".into());
            }
            let object = value
                .as_object()
                .ok_or_else(|| "« tokens » doit être un objet".to_string())?;
            tokens = Tokens::parse(object)?;
        }
        if let Some(value) = contributes.get("background") {
            if !has(Permission::UiBackground) {
                return Err(
                    "la contribution « background » nécessite la permission ui.background".into(),
                );
            }
            background = Some(scene::parse_background(root, value)?);
        }
        if let Some(value) = contributes.get("commands") {
            if !has(Permission::Commands) {
                return Err("la contribution « commands » nécessite la permission commands".into());
            }
            let list = value
                .as_array()
                .ok_or_else(|| "« commands » doit être une liste".to_string())?;
            if list.len() > 32 {
                return Err("trop de commandes déclarées (32 maximum)".into());
            }
            for entry in list {
                let command = entry
                    .as_object()
                    .ok_or_else(|| "chaque commande doit être un objet".to_string())?;
                let command_id = command
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "commande sans « id »".to_string())?
                    .trim();
                if !permissions::is_valid_command_id(command_id) {
                    return Err(format!(
                        "identifiant de commande invalide : « {command_id} »"
                    ));
                }
                if permissions::is_reserved_command(command_id) {
                    return Err(format!(
                        "la commande « {command_id} » est réservée par le navigateur"
                    ));
                }
                if commands.iter().any(|existing| existing.id == command_id) {
                    return Err(format!("commande en double : « {command_id} »"));
                }
                let title = command
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(command_id)
                    .trim()
                    .chars()
                    .take(80)
                    .collect::<String>();
                commands.push(CommandDecl {
                    id: command_id.to_string(),
                    title: if title.is_empty() {
                        command_id.to_string()
                    } else {
                        title
                    },
                });
            }
        }
        if let Some(value) = contributes.get("elements") {
            if !has(Permission::UiElements) {
                return Err(
                    "la contribution « elements » nécessite la permission ui.elements".into(),
                );
            }
            let list = value
                .as_array()
                .ok_or_else(|| "« elements » doit être une liste".to_string())?;
            if list.len() > scene::MAX_NODES_PER_EXTENSION {
                return Err(format!(
                    "trop de nœuds ajoutés ({} maximum)",
                    scene::MAX_NODES_PER_EXTENSION
                ));
            }
            for entry in list {
                let object = entry
                    .as_object()
                    .ok_or_else(|| "chaque élément doit être un objet".to_string())?;
                let node = scene::parse_node(root, object, &mut warnings)?;
                if nodes.iter().any(|existing| existing.id == node.id) {
                    return Err(format!("nœud en double : « {} »", node.id));
                }
                nodes.push(node);
            }
        }
        if let Some(value) = contributes.get("layout") {
            let object = value
                .as_object()
                .ok_or_else(|| "« layout » doit être un objet".to_string())?;
            let mut entries: Vec<(&String, &Value)> = object.iter().collect();
            entries.sort_by_key(|(key, _)| *key);
            for (target, value) in entries {
                let props = value
                    .as_object()
                    .ok_or_else(|| format!("« layout.{target} » doit être un objet"))?;
                if let Some(kind) = props.get("kind") {
                    if !has(Permission::UiElements) {
                        return Err(format!(
                            "le nœud « {target} » nécessite la permission ui.elements"
                        ));
                    }
                    if nodes.len() >= scene::MAX_NODES_PER_EXTENSION {
                        return Err(format!(
                            "trop de nœuds ajoutés ({} maximum)",
                            scene::MAX_NODES_PER_EXTENSION
                        ));
                    }
                    let _ = kind;
                    let mut with_id = props.clone();
                    with_id
                        .entry("id".to_string())
                        .or_insert_with(|| Value::String(target.clone()));
                    let node = scene::parse_node(root, &with_id, &mut warnings)?;
                    if nodes.iter().any(|existing| existing.id == node.id) {
                        return Err(format!("nœud en double : « {} »", node.id));
                    }
                    nodes.push(node);
                } else {
                    if !has(Permission::UiLayout) {
                        return Err(format!(
                            "la surcharge « {target} » nécessite la permission ui.layout"
                        ));
                    }
                    if permissions::is_protected(target) {
                        return Err(format!("zone protégée non modifiable : « {target} »"));
                    }
                    if !permissions::is_known_override_id(target) {
                        warnings.push(format!("élément inconnu « {target} » ignoré"));
                        continue;
                    }
                    for key in props.keys() {
                        if !permissions::property_allowed(target, key) {
                            warnings.push(format!(
                                "« {target}.{key} » n'est pas autorisé et sera ignoré"
                            ));
                        }
                    }
                    match scene::apply_override(&mut scratch, root, target, props) {
                        Ok(more) => {
                            for warning in more {
                                if !warnings.contains(&warning) {
                                    warnings.push(warning);
                                }
                            }
                        }
                        Err(error) => return Err(error),
                    }
                    overrides.push((target.clone(), props.clone()));
                }
            }
        }
        if let Some(value) = contributes.get("scripts") {
            let object = value
                .as_object()
                .ok_or_else(|| "« scripts » doit être un objet".to_string())?;
            if let Some(main) = object.get("main") {
                let relative = main
                    .as_str()
                    .ok_or_else(|| "« scripts.main » doit être un chemin".to_string())?;
                let (path, _source) = read_script(root, relative)?;
                script = Some(path);
            }
        }
    }

    // Vérification des commandes référencées par les nœuds.
    let declared: HashSet<&str> = commands.iter().map(|command| command.id.as_str()).collect();
    for node in &nodes {
        if node.command.is_empty()
            || permissions::is_builtin_command(&node.command)
            || declared.contains(node.command.as_str())
        {
            continue;
        }
        if script.is_some() {
            continue;
        }
        return Err(format!(
            "le nœud « {} » référence une commande inconnue « {} »",
            node.id, node.command
        ));
    }

    Ok(ExtensionManifest {
        id,
        name,
        version,
        description,
        author,
        permissions,
        tokens,
        background,
        overrides,
        nodes,
        commands,
        script,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "simul-ext-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn validates_a_minimal_declarative_manifest() {
        let root = temp_root("minimal");
        let manifest = parse(
            &root,
            r##"{
                "id": "moi.test",
                "name": "Test",
                "version": "1.0.0",
                "apiVersion": 1,
                "permissions": ["ui.layout"],
                "contributes": {
                    "tokens": { "accent": "#7cc8ff", "radius": 14 },
                    "layout": {
                        "toolbar": { "height": 56 },
                        "toolbar.star": { "visible": false }
                    }
                }
            }"##,
        )
        .unwrap();
        assert_eq!(manifest.id, "moi.test");
        assert!(manifest.has(Permission::UiLayout));
        assert_eq!(manifest.overrides.len(), 2);
        assert_eq!(manifest.tokens.radius, Some(14.0));
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn rejects_unknown_permissions_reserved_and_protected_targets() {
        let root = temp_root("reject");
        let base = |extra: &str| {
            format!(
                r#"{{"id":"moi.test","name":"Test","version":"1.0.0","apiVersion":1,"permissions":[] {extra}}}"#
            )
        };
        assert!(parse(&root, &base(r#", "permissions":["inconnue"]"#)).is_err());
        assert!(parse(&root, &base(r#", "permissions":["network"]"#)).is_err());
        assert!(parse(&root, &base(r#", "apiVersion":2"#)).is_err());
        assert!(parse(&root, &base(r#", "permissions":["ui.layout"],"contributes":{"layout":{"address":{"visible":false}}}"#)).is_err());
        assert!(parse(&root, &base(r#", "permissions":["ui.layout"],"contributes":{"layout":{"settings.section.extensions":{"visible":false}}}"#)).is_err());
        assert!(
            parse(
                &root,
                &base(r#", "permissions":["ui.layout"],"contributes":{"tokens":{"radius":14}}}"#)
            )
            .is_err()
        );
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn rejects_bad_ids_and_oversized_manifest() {
        let root = temp_root("ids");
        for id in ["", "A", "../x", "x"] {
            let text = format!(r#"{{"id":"{id}","name":"x","version":"1","apiVersion":1}}"#);
            assert!(parse(&root, &text).is_err(), "{id}");
        }
        fs::remove_dir(root).unwrap();

        // Manifeste de plus de 64 Ko : refusé avant même l'analyse JSON.
        let big_root = temp_root("manifest-size");
        fs::create_dir_all(&big_root).unwrap();
        let padding = "x".repeat(MAX_MANIFEST_BYTES as usize);
        fs::write(
            big_root.join("extension.json"),
            format!(
                r#"{{"id":"moi.test","name":"Test","version":"1","apiVersion":1,"padding":"{padding}"}}"#
            ),
        )
        .unwrap();
        let error = load(&big_root).unwrap_err();
        assert!(error.contains("64 Ko"), "{error}");
        fs::remove_dir_all(big_root).unwrap();
    }

    #[test]
    fn enforces_script_image_and_extension_size_limits() {
        use std::fs::File;

        let make = |name: &str, manifest: &str| {
            let root = temp_root(name);
            fs::create_dir_all(root.join("images")).unwrap();
            fs::write(root.join("extension.json"), manifest).unwrap();
            root
        };

        // Script de plus de 1 Mio.
        let root = make(
            "script-size",
            r#"{"id":"moi.test","name":"Test","version":"1","apiVersion":1,"contributes":{"scripts":{"main":"main.js"}}}"#,
        );
        File::create(root.join("main.js"))
            .unwrap()
            .set_len(MAX_SCRIPT_BYTES + 1)
            .unwrap();
        let error = load(&root).unwrap_err();
        assert!(error.contains("1 Mio"), "{error}");
        fs::remove_dir_all(root).unwrap();

        // Image de fond de plus de 4 Mio.
        let root = make(
            "image-size",
            r##"{"id":"moi.test","name":"Test","version":"1","apiVersion":1,"permissions":["ui.background"],"contributes":{"background":{"type":"image","image":"images/fond.png"}}}"##,
        );
        File::create(root.join("images/fond.png"))
            .unwrap()
            .set_len(4 * 1024 * 1024 + 1)
            .unwrap();
        let error = load(&root).unwrap_err();
        assert!(error.contains("4 Mio"), "{error}");
        fs::remove_dir_all(root).unwrap();

        // Dossier d'extension de plus de 16 Mio (fichier creux, sans écriture disque).
        let root = make(
            "extension-size",
            r#"{"id":"moi.test","name":"Test","version":"1","apiVersion":1}"#,
        );
        File::create(root.join("gros.bin"))
            .unwrap()
            .set_len(MAX_EXTENSION_BYTES + 1)
            .unwrap();
        let error = load(&root).unwrap_err();
        assert!(error.contains("16 Mio"), "{error}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn node_commands_and_scripts_are_validated() {
        let root = temp_root("nodes");
        let text = r#"{
            "id":"moi.test","name":"Test","version":"1.0.0","apiVersion":1,
            "permissions":["ui.elements","commands"],
            "contributes":{
                "commands":[{"id":"onglets.suivant","title":"Suivant"}],
                "layout":{"toolbar.compteur":{"kind":"button","slot":"toolbar.extra","x":10,"y":10,"title":"Onglets","command":"onglets.suivant"}}
            }
        }"#;
        let manifest = parse(&root, text).unwrap();
        assert_eq!(manifest.nodes.len(), 1);
        assert_eq!(manifest.nodes[0].id, "toolbar.compteur");
        assert_eq!(manifest.commands.len(), 1);
        // Commande inconnue sans script → refus.
        let bad = r#"{
            "id":"moi.test","name":"Test","version":"1.0.0","apiVersion":1,
            "permissions":["ui.elements"],
            "contributes":{"layout":{"toolbar.x":{"kind":"button","slot":"toolbar.extra","command":"inconnue"}}}
        }"#;
        assert!(parse(&root, bad).is_err());
        fs::remove_dir(root).unwrap();
    }
}
