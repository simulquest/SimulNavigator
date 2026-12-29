//! Scène d'interface résolue : jetons, fond, surcharges des éléments existants
//! et nœuds ajoutés. Ce module ne dépend pas de Slint pour rester testable ;
//! la conversion vers Slint vit dans `extension_ui.rs`.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use super::permissions;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn to_slint(self) -> slint::Color {
        slint::Color::from_argb_u8(self.a, self.r, self.g, self.b)
    }

    pub fn hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

pub fn parse_rgba(value: &str) -> Result<Rgba, String> {
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("transparent") {
        return Ok(Rgba {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        });
    }
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    let expanded = match hex.len() {
        3 | 4 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 | 8 => hex.to_string(),
        _ => return Err(format!("couleur « {trimmed} » invalide (attendu #RRGGBB)")),
    };
    if !expanded.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("couleur « {trimmed} » invalide"));
    }
    let channel = |index: usize| -> Result<u8, String> {
        u8::from_str_radix(&expanded[index..index + 2], 16).map_err(|e| e.to_string())
    };
    let a = if expanded.len() == 8 {
        channel(6)?
    } else {
        255
    };
    Ok(Rgba {
        r: channel(0)?,
        g: channel(2)?,
        b: channel(4)?,
        a,
    })
}

pub fn color_from_value(value: &Value) -> Result<Rgba, String> {
    let text = value
        .as_str()
        .ok_or_else(|| "couleur attendue sous forme de chaîne #RRGGBB".to_string())?;
    parse_rgba(text)
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|v| v.is_finite())
}

fn bounded(value: &Value, name: &str, min: f64, max: f64, default: f64) -> Result<f32, String> {
    match value {
        Value::Null => Ok(default as f32),
        _ => {
            let n = number(value).ok_or_else(|| format!("« {name} » doit être un nombre"))?;
            if !(min..=max).contains(&n) {
                return Err(format!("« {name} » doit être compris entre {min} et {max}"));
            }
            Ok(n as f32)
        }
    }
}

fn boolean(value: &Value, name: &str, default: bool) -> Result<bool, String> {
    match value {
        Value::Null => Ok(default),
        Value::Bool(b) => Ok(*b),
        _ => Err(format!("« {name} » doit être un booléen")),
    }
}

fn text(value: &Value, name: &str, max_chars: usize) -> Result<String, String> {
    match value {
        Value::Null => Ok(String::new()),
        Value::String(s) => {
            if s.chars().count() > max_chars {
                return Err(format!("« {name} » dépasse {max_chars} caractères"));
            }
            if s.chars().any(char::is_control) {
                return Err(format!("« {name} » contient un caractère de contrôle"));
            }
            Ok(s.clone())
        }
        _ => Err(format!("« {name} » doit être une chaîne")),
    }
}

/// Dimension d'un nœud ajouté : pixels logiques ou pourcentage de l'emplacement.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Dimension {
    pub value: f32,
    pub percent: bool,
}

impl Dimension {
    pub const fn px(value: f32) -> Self {
        Self {
            value,
            percent: false,
        }
    }
}

fn dimension(
    value: Option<&Value>,
    unit: Option<&Value>,
    name: &str,
    default: f32,
    max: f32,
) -> Result<Dimension, String> {
    let mut result = Dimension {
        value: default,
        percent: false,
    };
    if let Some(raw) = value {
        match raw {
            Value::Number(_) => {
                let n = number(raw).unwrap();
                if !(0.0..=max as f64).contains(&n) {
                    return Err(format!("« {name} » doit être compris entre 0 et {max}"));
                }
                result.value = n as f32;
            }
            Value::String(s) => {
                let trimmed = s.trim();
                if let Some(percent) = trimmed.strip_suffix('%') {
                    let n: f64 = percent
                        .trim()
                        .parse()
                        .map_err(|_| format!("« {name} » invalide"))?;
                    if !(n.is_finite() && (0.0..=100.0).contains(&n)) {
                        return Err(format!("« {name} » doit être compris entre 0% et 100%"));
                    }
                    result = Dimension {
                        value: n as f32,
                        percent: true,
                    };
                } else {
                    let cleaned = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
                    let n: f64 = cleaned
                        .parse()
                        .map_err(|_| format!("« {name} » invalide"))?;
                    if !(n.is_finite() && (0.0..=max as f64).contains(&n)) {
                        return Err(format!("« {name} » doit être compris entre 0 et {max}"));
                    }
                    result.value = n as f32;
                }
            }
            _ => return Err(format!("« {name} » doit être un nombre ou un pourcentage")),
        }
    }
    if let Some(raw) = unit {
        match raw {
            Value::Number(_) => {
                let n = number(raw).unwrap();
                if n == 1.0 {
                    result.percent = true;
                } else if n != 0.0 {
                    return Err(format!("« {name}-unite » doit valoir 0 (px) ou 1 (%)"));
                }
            }
            Value::String(s) if s == "%" || s == "percent" => result.percent = true,
            Value::String(_) | Value::Bool(_) => {
                // Les booléens et chaînes inconnues sont refusés pour rester stricts.
                if !matches!(raw, Value::String(s) if s == "px") {
                    return Err(format!("« {name}-unite » doit valoir 0 (px) ou 1 (%)"));
                }
            }
            _ => return Err(format!("« {name}-unite » doit valoir 0 (px) ou 1 (%)")),
        }
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Rectangle = 0,
    Text = 1,
    Image = 2,
    Button = 3,
    Input = 4,
    Toggle = 5,
    Separator = 6,
    Spacer = 7,
    List = 8,
}

impl NodeKind {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "rectangle" | "bloc" | "block" => Self::Rectangle,
            "text" | "texte" => Self::Text,
            "image" => Self::Image,
            "button" | "bouton" => Self::Button,
            "input" | "champ" => Self::Input,
            "toggle" | "interrupteur" => Self::Toggle,
            "separator" | "separateur" => Self::Separator,
            "spacer" | "espace" => Self::Spacer,
            "list" | "liste" => Self::List,
            _ => return None,
        })
    }
}

/// Image locale validée : le chemin est relatif au dossier de l'extension.
pub fn validate_local_asset(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let trimmed = relative.trim();
    if trimmed.is_empty() {
        return Err("chemin d'image vide".into());
    }
    if trimmed.len() > 200 {
        return Err("chemin d'image trop long".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("//")
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.contains(':')
    {
        return Err("les images distantes ou absolues sont interdites".into());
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
        return Err("chemin d'image hors du dossier de l'extension".into());
    }
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "svg") {
        return Err("format d'image non pris en charge (png, jpg, jpeg, svg)".into());
    }
    let full = root.join(path);
    let metadata =
        std::fs::metadata(&full).map_err(|_| format!("image introuvable : {trimmed}"))?;
    if !metadata.is_file() {
        return Err(format!("« {trimmed} » n'est pas un fichier"));
    }
    if metadata.len() > 4 * 1024 * 1024 {
        return Err(format!("image trop volumineuse (4 Mio max) : {trimmed}"));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|_| "dossier d'extension introuvable".to_string())?;
    let canonical = full
        .canonicalize()
        .map_err(|_| format!("image illisible : {trimmed}"))?;
    if !canonical.starts_with(&canonical_root) {
        return Err("chemin d'image hors du dossier de l'extension".into());
    }
    Ok(canonical)
}

#[derive(Clone, Debug, PartialEq)]
pub struct NodeDef {
    pub id: String,
    pub slot: String,
    pub kind: NodeKind,
    pub x: Dimension,
    pub y: Dimension,
    pub width: Dimension,
    pub height: Dimension,
    pub text: String,
    pub image: Option<PathBuf>,
    pub color: Option<Rgba>,
    pub background: Option<Rgba>,
    pub border_color: Option<Rgba>,
    pub radius: f32,
    pub border_width: f32,
    pub font_size: f32,
    pub bold: bool,
    pub align: u8,
    pub visible: bool,
    pub enabled: bool,
    pub opacity: f32,
    pub command: String,
    pub toggle_on: bool,
    pub source: String,
    pub order: i32,
}

impl NodeDef {
    pub fn default_for(id: &str, slot: &str, kind: NodeKind) -> Self {
        Self {
            id: id.into(),
            slot: slot.into(),
            kind,
            x: Dimension::px(0.0),
            y: Dimension::px(0.0),
            width: Dimension::px(kind_default_width(kind)),
            height: Dimension::px(kind_default_height(kind)),
            text: String::new(),
            image: None,
            color: None,
            background: None,
            border_color: None,
            radius: match kind {
                NodeKind::Button | NodeKind::Input => 12.0,
                NodeKind::Toggle => 13.0,
                NodeKind::Rectangle => 16.0,
                _ => 0.0,
            },
            border_width: 0.0,
            font_size: 13.0,
            bold: false,
            align: 0,
            visible: true,
            enabled: true,
            opacity: 1.0,
            command: String::new(),
            toggle_on: false,
            source: String::new(),
            order: 0,
        }
    }
}

fn kind_default_width(kind: NodeKind) -> f32 {
    match kind {
        NodeKind::Button => 96.0,
        NodeKind::Input => 160.0,
        NodeKind::Toggle => 46.0,
        NodeKind::Separator => 160.0,
        NodeKind::Text => 180.0,
        NodeKind::Image => 32.0,
        NodeKind::List => 200.0,
        NodeKind::Rectangle | NodeKind::Spacer => 120.0,
    }
}

fn kind_default_height(kind: NodeKind) -> f32 {
    match kind {
        NodeKind::Button | NodeKind::Input => 32.0,
        NodeKind::Toggle => 26.0,
        NodeKind::Separator => 1.0,
        NodeKind::Image => 32.0,
        NodeKind::Spacer => 12.0,
        NodeKind::List => 120.0,
        NodeKind::Text | NodeKind::Rectangle => 28.0,
    }
}

pub const MAX_NODES_PER_EXTENSION: usize = 32;
pub const MAX_TEXT_CHARS: usize = 2000;

pub fn parse_node(
    root: &Path,
    map: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> Result<NodeDef, String> {
    let id = map
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| "nœud sans « id »".to_string())?
        .trim();
    if !permissions::is_valid_id(id) {
        return Err(format!("identifiant de nœud invalide : « {id} »"));
    }
    if permissions::is_protected(id) || permissions::is_known_override_id(id) {
        return Err(format!(
            "l'identifiant « {id} » est réservé par le navigateur"
        ));
    }
    let slot = map
        .get("slot")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("nœud « {id} » sans emplacement « slot »"))?;
    if permissions::is_protected_slot(slot) {
        return Err(format!("emplacement protégé refusé : « {slot} »"));
    }
    if !permissions::slot_allowed(slot) {
        return Err(format!("emplacement inconnu : « {slot} »"));
    }
    let kind_name = map
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("nœud « {id} » sans « kind »"))?;
    let kind = NodeKind::parse(kind_name)
        .ok_or_else(|| format!("type de nœud inconnu : « {kind_name} »"))?;
    let mut node = NodeDef::default_for(id, slot, kind);
    node.x = dimension(
        map.get("x"),
        map.get("x-unite").or_else(|| map.get("x-unit")),
        "x",
        0.0,
        4000.0,
    )?;
    node.y = dimension(
        map.get("y"),
        map.get("y-unite").or_else(|| map.get("y-unit")),
        "y",
        0.0,
        4000.0,
    )?;
    node.width = dimension(
        map.get("width"),
        map.get("width-unite").or_else(|| map.get("width-unit")),
        "width",
        kind_default_width(kind),
        4000.0,
    )?;
    node.height = dimension(
        map.get("height"),
        map.get("height-unite").or_else(|| map.get("height-unit")),
        "height",
        kind_default_height(kind),
        4000.0,
    )?;
    if let Some(value) = map
        .get("text")
        .or_else(|| map.get("title"))
        .or_else(|| map.get("label"))
    {
        node.text = text(value, "text", MAX_TEXT_CHARS)?;
    }
    if let Some(value) = map.get("color") {
        node.color = Some(color_from_value(value)?);
    }
    if let Some(value) = map.get("background") {
        node.background = Some(color_from_value(value)?);
    }
    if let Some(value) = map.get("border-color").or_else(|| map.get("border_color")) {
        node.border_color = Some(color_from_value(value)?);
    }
    if let Some(value) = map.get("radius") {
        node.radius = bounded(value, "radius", 0.0, 64.0, node.radius as f64)?;
    }
    if let Some(value) = map.get("border-width").or_else(|| map.get("border_width")) {
        node.border_width = bounded(value, "border-width", 0.0, 8.0, 0.0)?;
    }
    if let Some(value) = map.get("font-size").or_else(|| map.get("font_size")) {
        node.font_size = bounded(value, "font-size", 8.0, 72.0, 13.0)?;
    }
    node.bold = boolean(map.get("bold").unwrap_or(&Value::Null), "bold", false)?;
    if let Some(value) = map.get("align") {
        node.align = match value.as_str() {
            Some("left" | "gauche") => 0,
            Some("center" | "centre") => 1,
            Some("right" | "droite") => 2,
            _ => return Err(format!("alignement invalide pour « {id} »")),
        };
    }
    node.visible = boolean(map.get("visible").unwrap_or(&Value::Null), "visible", true)?;
    node.enabled = boolean(map.get("enabled").unwrap_or(&Value::Null), "enabled", true)?;
    if let Some(value) = map.get("opacity") {
        node.opacity = bounded(value, "opacity", 0.0, 1.0, 1.0)?;
    }
    if let Some(value) = map.get("command") {
        let command = text(value, "command", 64)?;
        if !command.is_empty() && !permissions::is_valid_command_id(&command) {
            return Err(format!("commande invalide pour « {id} »"));
        }
        node.command = command;
    }
    node.toggle_on = boolean(
        map.get("toggle-on")
            .or_else(|| map.get("toggle_on"))
            .unwrap_or(&Value::Null),
        "toggle-on",
        false,
    )?;
    if let Some(value) = map.get("source") {
        let source = text(value, "source", 24)?;
        if !source.is_empty()
            && !matches!(
                source.as_str(),
                "tabs" | "history" | "downloads" | "commands"
            )
        {
            return Err(format!("source de liste inconnue : « {source} »"));
        }
        node.source = source;
    }
    // Propriétés inconnues : signalées sans casser l'extension.
    const KNOWN: &[&str] = &[
        "id",
        "slot",
        "kind",
        "x",
        "y",
        "width",
        "height",
        "x-unite",
        "y-unite",
        "width-unite",
        "height-unite",
        "x-unit",
        "y-unit",
        "width-unit",
        "height-unit",
        "text",
        "title",
        "label",
        "color",
        "background",
        "border-color",
        "border_color",
        "radius",
        "border-width",
        "border_width",
        "font-size",
        "font_size",
        "bold",
        "align",
        "visible",
        "enabled",
        "opacity",
        "command",
        "toggle-on",
        "toggle_on",
        "source",
        "icon",
        "image",
        "after",
        "before",
        "order",
        "z",
    ];
    for key in map.keys() {
        if !KNOWN.contains(&key.as_str()) {
            warnings.push(format!(
                "nœud « {id} » : propriété inconnue « {key} » ignorée"
            ));
        }
    }
    if let Some(icon) = map.get("icon").or_else(|| map.get("image")) {
        let relative = text(icon, "icon", 200)?;
        if !relative.is_empty() {
            match validate_local_asset(root, &relative) {
                Ok(path) => node.image = Some(path),
                Err(error) => return Err(format!("nœud « {id} » : {error}")),
            }
        }
    }
    if node.kind == NodeKind::Button && node.command.is_empty() {
        return Err(format!("le bouton « {id} » doit déclarer une commande"));
    }
    if node.kind == NodeKind::List && node.source.is_empty() {
        return Err(format!("la liste « {id} » doit déclarer une source"));
    }
    // Le positionnement libre reste borné pour ne pas recouvrir la chrome.
    if node.width.value > 2000.0 || node.height.value > 2000.0 {
        return Err(format!("nœud « {id} » trop grand"));
    }
    Ok(node)
}

/// Applique une propriété dynamique (`ctx.ui.set`) à un nœud ajouté.
pub fn apply_node_dynamic(node: &mut NodeDef, props: &Map<String, Value>) -> Result<(), String> {
    for (key, value) in props {
        match key.as_str() {
            "visible" => node.visible = boolean(value, "visible", node.visible)?,
            "enabled" => node.enabled = boolean(value, "enabled", node.enabled)?,
            "text" | "title" => node.text = text(value, "text", MAX_TEXT_CHARS)?,
            "color" => node.color = Some(color_from_value(value)?),
            "background" => node.background = Some(color_from_value(value)?),
            "toggleOn" | "toggle-on" | "toggle_on" => {
                node.toggle_on = boolean(value, "toggleOn", node.toggle_on)?
            }
            "opacity" => node.opacity = bounded(value, "opacity", 0.0, 1.0, node.opacity as f64)?,
            _ => return Err(format!("propriété dynamique non autorisée : « {key} »")),
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolbarButton {
    pub id: String,
    pub kind: i32,
    pub visible: bool,
    pub size: f32,
    pub color: Option<Rgba>,
    pub icon: Option<PathBuf>,
    pub order: i32,
    pub base: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolbarState {
    pub height: f32,
    pub gap: f32,
    pub nav_visible: bool,
    pub nav_width: Option<f32>,
    pub nav_radius: f32,
    pub views_visible: bool,
    pub views_width: Option<f32>,
    pub views_radius: f32,
    pub loading_visible: bool,
    pub loading_color: Option<Rgba>,
    pub buttons: Vec<ToolbarButton>,
}

impl Default for ToolbarState {
    fn default() -> Self {
        let nav = [
            ("nav.tabs-toggle", 0, 0),
            ("nav.back", 1, 1),
            ("nav.forward", 2, 2),
            ("nav.reload", 3, 3),
            ("nav.home", 4, 4),
        ];
        let views = [
            ("toolbar.md", 10, 5),
            ("toolbar.key", 11, 6),
            ("app.browser", 12, 7),
            ("app.history", 13, 8),
            ("app.downloads", 14, 9),
            ("app.settings", 15, 10),
        ];
        let mut buttons = Vec::new();
        for (index, (id, kind, base)) in nav.into_iter().chain(views).enumerate() {
            buttons.push(ToolbarButton {
                id: id.into(),
                kind,
                visible: true,
                size: 30.0,
                color: None,
                icon: None,
                order: (index as i32) * 100,
                base: base as i32,
            });
        }
        // L'étoile vit dans la capsule d'adresse mais reste une cible de
        // surcharge à part entière (kind 20, rendue séparément).
        buttons.push(ToolbarButton {
            id: "toolbar.star".into(),
            kind: 20,
            visible: true,
            size: 30.0,
            color: None,
            icon: None,
            order: (buttons.len() as i32) * 100,
            base: 20,
        });
        Self {
            height: 76.0,
            gap: 10.0,
            nav_visible: true,
            nav_width: None,
            nav_radius: 22.0,
            views_visible: true,
            views_width: None,
            views_radius: 22.0,
            loading_visible: true,
            loading_color: None,
            buttons,
        }
    }
}

impl ToolbarState {
    pub fn button(&mut self, id: &str) -> Option<&mut ToolbarButton> {
        self.buttons.iter_mut().find(|button| button.id == id)
    }

    pub fn move_button(&mut self, id: &str, after: Option<&str>, before: Option<&str>) {
        let anchor = after.or(before);
        let Some(anchor) = anchor else { return };
        if id == anchor {
            return;
        }
        let mut sorted = self.sorted_buttons();
        let Some(index) = sorted.iter().position(|button| button.id == id) else {
            return;
        };
        let item = sorted.remove(index);
        let Some(anchor_index) = sorted.iter().position(|button| button.id == anchor) else {
            return;
        };
        let target = if after.is_some() {
            anchor_index + 1
        } else {
            anchor_index
        };
        let target = target.min(sorted.len());
        sorted.insert(target, item);
        // Normalise les ordres pour que le tri (order, position) conserve
        // exactement le déplacement demandé.
        for (index, button) in sorted.iter_mut().enumerate() {
            button.order = index as i32 * 100;
        }
        self.buttons = sorted;
    }

    /// Ordre final : les déplacements explicites (`after`/`before`) déjà
    /// appliqués au vecteur, puis tri stable par `order` numérique.
    pub fn sorted_buttons(&self) -> Vec<ToolbarButton> {
        let mut indexed: Vec<(usize, &ToolbarButton)> = self.buttons.iter().enumerate().collect();
        indexed.sort_by_key(|(position, button)| (button.order, *position));
        indexed
            .into_iter()
            .map(|(_, button)| button.clone())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HomeState {
    pub greeting_visible: bool,
    pub greeting_text: Option<String>,
    pub shortcuts_visible: bool,
    pub recent_visible: bool,
    pub tile_radius: f32,
    pub tile_size: f32,
    pub recent_radius: Option<f32>,
}

impl Default for HomeState {
    fn default() -> Self {
        Self {
            greeting_visible: true,
            greeting_text: None,
            shortcuts_visible: true,
            recent_visible: true,
            tile_radius: 22.0,
            tile_size: 64.0,
            recent_radius: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabsState {
    pub panel_visible: bool,
    pub panel_width: f32,
    pub header_visible: bool,
    pub list_visible: bool,
    pub add_visible: bool,
    pub groups_visible: bool,
    pub row_height: f32,
    pub row_radius: f32,
}

impl Default for TabsState {
    fn default() -> Self {
        Self {
            panel_visible: true,
            panel_width: 252.0,
            header_visible: true,
            list_visible: true,
            add_visible: true,
            groups_visible: true,
            row_height: 38.0,
            row_radius: 14.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryState {
    pub title_visible: bool,
    pub title_text: Option<String>,
    pub filter_visible: bool,
    pub list_visible: bool,
    pub clear_visible: bool,
    pub row_height: f32,
    pub row_radius: f32,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self {
            title_visible: true,
            title_text: None,
            filter_visible: true,
            list_visible: true,
            clear_visible: true,
            row_height: 90.0,
            row_radius: 20.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DownloadsState {
    pub title_visible: bool,
    pub title_text: Option<String>,
    pub directory_visible: bool,
    pub list_visible: bool,
    pub progress_visible: bool,
    pub row_height: f32,
    pub row_radius: f32,
}

impl Default for DownloadsState {
    fn default() -> Self {
        Self {
            title_visible: true,
            title_text: None,
            directory_visible: true,
            list_visible: true,
            progress_visible: true,
            row_height: 122.0,
            row_radius: 20.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsState {
    pub section_visible: [bool; 8],
    pub options: HashMap<String, bool>,
}

impl Default for SettingsState {
    fn default() -> Self {
        let mut options = HashMap::new();
        for key in permissions::SETTINGS_OPTION_KEYS {
            options.insert((*key).to_string(), true);
        }
        Self {
            section_visible: [true; 8],
            options,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaState {
    pub bar_visible: bool,
    pub radius: f32,
    pub play_visible: bool,
    pub progress_visible: bool,
    pub volume_visible: bool,
    pub rate_visible: bool,
    pub fullscreen_visible: bool,
    pub close_visible: bool,
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            bar_visible: true,
            radius: 20.0,
            play_visible: true,
            progress_visible: true,
            volume_visible: true,
            rate_visible: true,
            fullscreen_visible: true,
            close_visible: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFit {
    Cover = 0,
    Contain = 1,
    Fill = 2,
}

impl ImageFit {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "cover" | "couvrir" => Self::Cover,
            "contain" | "contenir" => Self::Contain,
            "fill" | "stretch" | "etirer" => Self::Fill,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum BackgroundDef {
    Theme,
    Solid(Rgba),
    Gradient {
        color1: Rgba,
        color2: Rgba,
        angle: f32,
    },
    Image {
        path: PathBuf,
        fit: ImageFit,
        dim: f32,
    },
    Carousel {
        images: Vec<PathBuf>,
        interval_ms: u64,
        fit: ImageFit,
        dim: f32,
    },
}

impl Default for BackgroundDef {
    fn default() -> Self {
        Self::Theme
    }
}

#[allow(dead_code)]
impl BackgroundDef {
    pub fn images(&self) -> Vec<PathBuf> {
        match self {
            Self::Image { path, .. } => vec![path.clone()],
            Self::Carousel { images, .. } => images.clone(),
            _ => Vec::new(),
        }
    }

    pub fn carousel_interval(&self) -> Option<u64> {
        match self {
            Self::Carousel {
                images,
                interval_ms,
                ..
            } if images.len() > 1 => Some(*interval_ms),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tokens {
    pub accent: Option<Rgba>,
    pub accent_dark: Option<Rgba>,
    pub accent_light: Option<Rgba>,
    pub surface: Option<Rgba>,
    pub surface_dark: Option<Rgba>,
    pub surface_light: Option<Rgba>,
    pub halo1: Option<Rgba>,
    pub halo2: Option<Rgba>,
    pub radius: Option<f32>,
    pub toolbar_height: Option<f32>,
    pub toolbar_gap: Option<f32>,
    pub font_scale: Option<f32>,
}

impl Tokens {
    pub fn merge(&mut self, other: &Tokens) {
        macro_rules! take {
            ($($field:ident),* $(,)?) => {
                $(if other.$field.is_some() { self.$field = other.$field; })*
            };
        }
        take!(
            accent,
            accent_dark,
            accent_light,
            surface,
            surface_dark,
            surface_light,
            halo1,
            halo2,
            radius,
            toolbar_height,
            toolbar_gap,
            font_scale
        );
    }

    pub fn parse(map: &Map<String, Value>) -> Result<Self, String> {
        let mut tokens = Tokens::default();
        for (key, value) in map {
            let color = |field: &str| -> Result<Rgba, String> {
                color_from_value(value).map_err(|e| format!("jeton « {field} » : {e}"))
            };
            match key.as_str() {
                "accent" => tokens.accent = Some(color("accent")?),
                "accent_dark" | "accent-dark" | "accentDark" => {
                    tokens.accent_dark = Some(color("accent_dark")?)
                }
                "accent_light" | "accent-light" | "accentLight" => {
                    tokens.accent_light = Some(color("accent_light")?)
                }
                "surface" => tokens.surface = Some(color("surface")?),
                "surface_dark" | "surface-dark" | "surfaceDark" => {
                    tokens.surface_dark = Some(color("surface_dark")?)
                }
                "surface_light" | "surface-light" | "surfaceLight" => {
                    tokens.surface_light = Some(color("surface_light")?)
                }
                "halo1" | "halo_1" | "halo-1" | "halo-2" if key != "halo-2" => {
                    tokens.halo1 = Some(color("halo1")?)
                }
                "halo2" | "halo_2" | "halo-2" => tokens.halo2 = Some(color("halo2")?),
                "radius" => tokens.radius = Some(bounded(value, "radius", 0.0, 48.0, 22.0)?),
                "toolbar_height" | "toolbar-height" => {
                    tokens.toolbar_height =
                        Some(bounded(value, "toolbar_height", 44.0, 120.0, 76.0)?)
                }
                "toolbar_gap" | "toolbar-gap" => {
                    tokens.toolbar_gap = Some(bounded(value, "toolbar_gap", 0.0, 32.0, 10.0)?)
                }
                "font_scale" | "font-scale" => {
                    tokens.font_scale = Some(bounded(value, "font_scale", 0.8, 1.4, 1.0)?)
                }
                other => return Err(format!("jeton de style inconnu : « {other} »")),
            }
        }
        Ok(tokens)
    }
}

pub fn parse_background(root: &Path, value: &Value) -> Result<BackgroundDef, String> {
    let map = value
        .as_object()
        .ok_or_else(|| "« background » doit être un objet".to_string())?;
    let kind = map.get("type").and_then(Value::as_str).unwrap_or("theme");
    let fit = match map.get("fit").and_then(Value::as_str) {
        Some(name) => ImageFit::parse(name)
            .ok_or_else(|| format!("ajustement d'image inconnu : « {name} »"))?,
        None => ImageFit::Cover,
    };
    let dim = bounded(map.get("dim").unwrap_or(&Value::Null), "dim", 0.0, 0.9, 0.0)?;
    match kind {
        "theme" => Ok(BackgroundDef::Theme),
        "solid" => {
            let color_value = map
                .get("color")
                .cloned()
                .unwrap_or(Value::String("#000000".into()));
            Ok(BackgroundDef::Solid(color_from_value(&color_value)?))
        }
        "gradient" => {
            let color1 = color_from_value(
                map.get("from")
                    .or_else(|| map.get("color1"))
                    .unwrap_or(&Value::String("#000000".into())),
            )?;
            let color2 = color_from_value(
                map.get("to")
                    .or_else(|| map.get("color2"))
                    .unwrap_or(&Value::String("#ffffff".into())),
            )?;
            let angle = bounded(
                map.get("angle").unwrap_or(&Value::Null),
                "angle",
                0.0,
                360.0,
                135.0,
            )?;
            Ok(BackgroundDef::Gradient {
                color1,
                color2,
                angle,
            })
        }
        "image" => {
            let relative = map
                .get("image")
                .or_else(|| map.get("path"))
                .and_then(Value::as_str)
                .ok_or_else(|| "fond image sans « image »".to_string())?;
            let path = validate_local_asset(root, relative)?;
            Ok(BackgroundDef::Image { path, fit, dim })
        }
        "carousel" => {
            let images = map
                .get("images")
                .and_then(Value::as_array)
                .ok_or_else(|| "fond carrousel sans « images »".to_string())?;
            if images.is_empty() || images.len() > 12 {
                return Err("un carrousel contient entre 1 et 12 images".into());
            }
            let mut paths = Vec::new();
            for image in images {
                let relative = image
                    .as_str()
                    .ok_or_else(|| "chemin d'image invalide dans le carrousel".to_string())?;
                paths.push(validate_local_asset(root, relative)?);
            }
            let interval_ms = bounded(
                map.get("interval_ms")
                    .or_else(|| map.get("interval-ms"))
                    .unwrap_or(&Value::Null),
                "interval_ms",
                1500.0,
                600000.0,
                8000.0,
            )?;
            Ok(BackgroundDef::Carousel {
                images: paths,
                interval_ms: interval_ms as u64,
                fit,
                dim,
            })
        }
        other => Err(format!("type de fond inconnu : « {other} »")),
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct UiRuntime {
    pub tokens: Tokens,
    pub background: BackgroundDef,
    pub toolbar: ToolbarState,
    pub home: HomeState,
    pub tabs: TabsState,
    pub history: HistoryState,
    pub downloads: DownloadsState,
    pub settings: SettingsState,
    pub media: MediaState,
    pub nodes: Vec<RuntimeNode>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeNode {
    pub owner: String,
    pub owner_dir: PathBuf,
    pub def: NodeDef,
    /// Les nœuds ajoutés ne peuvent pas vivre dans une zone protégée.
    pub locked: bool,
}

impl UiRuntime {
    #[allow(dead_code)]
    pub fn node(&self, id: &str) -> Option<&RuntimeNode> {
        self.nodes.iter().find(|node| node.def.id == id)
    }
}

/// Applique une surcharge (manifeste ou dynamique) sur la scène résolue.
/// Retourne une liste d'avertissements ; une cible protégée est refusée.
pub fn apply_override(
    runtime: &mut UiRuntime,
    owner_dir: &Path,
    id: &str,
    props: &Map<String, Value>,
) -> Result<Vec<String>, String> {
    if permissions::is_protected(id) {
        return Err(format!("zone protégée non modifiable : « {id} »"));
    }
    let allowed = permissions::override_properties(id);
    if allowed.is_empty() {
        return Err(format!("élément inconnu ou non personnalisable : « {id} »"));
    }
    let mut warnings = Vec::new();
    for (key, value) in props {
        if !allowed.contains(&key.as_str()) {
            warnings.push(format!("« {id}.{key} » n'est pas autorisé et a été ignoré"));
            continue;
        }
        let number_value = |name: &str, min: f64, max: f64, default: f64| -> Result<f32, String> {
            bounded(value, name, min, max, default).map_err(|e| format!("« {id}.{key} » : {e}"))
        };
        let bool_value = || boolean(value, key, true).map_err(|e| format!("« {id}.{key} » : {e}"));
        match id {
            "toolbar" => match key.as_str() {
                "height" => runtime.toolbar.height = number_value(key, 44.0, 120.0, 76.0)?,
                "gap" => runtime.toolbar.gap = number_value(key, 0.0, 32.0, 10.0)?,
                _ => {}
            },
            "toolbar.capsule-nav" => match key.as_str() {
                "visible" => runtime.toolbar.nav_visible = bool_value()?,
                "width" => {
                    runtime.toolbar.nav_width =
                        Some(number_value(key, 0.0, 600.0, 182.0)?).filter(|w| *w > 0.0)
                }
                "radius" => runtime.toolbar.nav_radius = number_value(key, 0.0, 32.0, 22.0)?,
                _ => {}
            },
            "toolbar.capsule-views" => match key.as_str() {
                "visible" => runtime.toolbar.views_visible = bool_value()?,
                "width" => {
                    runtime.toolbar.views_width =
                        Some(number_value(key, 0.0, 600.0, 184.0)?).filter(|w| *w > 0.0)
                }
                "radius" => runtime.toolbar.views_radius = number_value(key, 0.0, 32.0, 22.0)?,
                _ => {}
            },
            "toolbar.loading" => match key.as_str() {
                "visible" => runtime.toolbar.loading_visible = bool_value()?,
                "color" => runtime.toolbar.loading_color = Some(color_from_value(value)?),
                _ => {}
            },
            "toolbar.star" | "toolbar.md" | "toolbar.key" | "app.browser" | "app.history"
            | "app.downloads" | "app.settings" | "nav.back" | "nav.forward" | "nav.reload"
            | "nav.home" | "nav.tabs-toggle" => {
                // Vérifier l'icône avant d'emprunter le bouton.
                let icon = if key == "icon" {
                    let relative = value
                        .as_str()
                        .ok_or_else(|| format!("« {id}.icon » doit être un chemin relatif"))?;
                    Some(validate_local_asset(owner_dir, relative)?)
                } else {
                    None
                };
                let color = if key == "color" {
                    Some(color_from_value(value)?)
                } else {
                    None
                };
                let size = if key == "size" {
                    Some(number_value(key, 16.0, 48.0, 30.0)?)
                } else {
                    None
                };
                let visible = if key == "visible" {
                    Some(bool_value()?)
                } else {
                    None
                };
                let order = if key == "order" {
                    Some(number_value(key, -100.0, 100.0, 0.0)? as i32)
                } else {
                    None
                };
                let after = if key == "after" {
                    Some(text(value, key, 64)?)
                } else {
                    None
                };
                let before = if key == "before" {
                    Some(text(value, key, 64)?)
                } else {
                    None
                };
                if let Some(after) = &after
                    && !runtime
                        .toolbar
                        .buttons
                        .iter()
                        .any(|b| b.id == after.as_str())
                {
                    warnings.push(format!(
                        "« {id}.after » référence un bouton inconnu : « {after} »"
                    ));
                }
                if let Some(before) = &before
                    && !runtime
                        .toolbar
                        .buttons
                        .iter()
                        .any(|b| b.id == before.as_str())
                {
                    warnings.push(format!(
                        "« {id}.before » référence un bouton inconnu : « {before} »"
                    ));
                }
                if let Some(button) = runtime.toolbar.button(id) {
                    if let Some(visible) = visible {
                        button.visible = visible;
                    }
                    if let Some(size) = size {
                        button.size = size;
                    }
                    if let Some(color) = color {
                        button.color = Some(color);
                    }
                    if let Some(icon) = icon {
                        button.icon = Some(icon);
                    }
                    if let Some(order) = order {
                        button.order = order * 100 + button.base;
                    }
                }
                if after.is_some() || before.is_some() {
                    let valid_after = after
                        .as_deref()
                        .filter(|a| runtime.toolbar.buttons.iter().any(|b| b.id == *a));
                    let valid_before = before
                        .as_deref()
                        .filter(|b| runtime.toolbar.buttons.iter().any(|x| x.id == *b));
                    runtime.toolbar.move_button(id, valid_after, valid_before);
                }
            }
            "home.greeting" => match key.as_str() {
                "visible" => runtime.home.greeting_visible = bool_value()?,
                "text" => runtime.home.greeting_text = Some(text(value, key, 120)?),
                _ => {}
            },
            "home.shortcuts" => runtime.home.shortcuts_visible = bool_value()?,
            "home.recent" => runtime.home.recent_visible = bool_value()?,
            "home.shortcut-tile" => match key.as_str() {
                "radius" => runtime.home.tile_radius = number_value(key, 0.0, 40.0, 0.0)?,
                "size" => runtime.home.tile_size = number_value(key, 32.0, 128.0, 64.0)?,
                _ => {}
            },
            "home.recent-row" => {
                runtime.home.recent_radius = Some(number_value(key, 0.0, 40.0, 20.0)?)
            }
            "tabs.panel" => match key.as_str() {
                "visible" => runtime.tabs.panel_visible = bool_value()?,
                "width" => runtime.tabs.panel_width = number_value(key, 180.0, 420.0, 252.0)?,
                _ => {}
            },
            "tabs.header" => runtime.tabs.header_visible = bool_value()?,
            "tabs.list" => runtime.tabs.list_visible = bool_value()?,
            "tabs.add" => runtime.tabs.add_visible = bool_value()?,
            "tabs.groups" => runtime.tabs.groups_visible = bool_value()?,
            "tabs.row" => match key.as_str() {
                "height" => runtime.tabs.row_height = number_value(key, 24.0, 96.0, 38.0)?,
                "radius" => runtime.tabs.row_radius = number_value(key, 0.0, 32.0, 14.0)?,
                _ => {}
            },
            "history.title" => match key.as_str() {
                "visible" => runtime.history.title_visible = bool_value()?,
                "text" => runtime.history.title_text = Some(text(value, key, 120)?),
                _ => {}
            },
            "history.filter" => runtime.history.filter_visible = bool_value()?,
            "history.list" => runtime.history.list_visible = bool_value()?,
            "history.clear" => runtime.history.clear_visible = bool_value()?,
            "history.row" => match key.as_str() {
                "height" => runtime.history.row_height = number_value(key, 48.0, 200.0, 90.0)?,
                "radius" => runtime.history.row_radius = number_value(key, 0.0, 40.0, 20.0)?,
                _ => {}
            },
            "downloads.title" => match key.as_str() {
                "visible" => runtime.downloads.title_visible = bool_value()?,
                "text" => runtime.downloads.title_text = Some(text(value, key, 120)?),
                _ => {}
            },
            "downloads.directory" => runtime.downloads.directory_visible = bool_value()?,
            "downloads.list" => runtime.downloads.list_visible = bool_value()?,
            "downloads.progress" => runtime.downloads.progress_visible = bool_value()?,
            "downloads.row" => match key.as_str() {
                "height" => runtime.downloads.row_height = number_value(key, 64.0, 240.0, 122.0)?,
                "radius" => runtime.downloads.row_radius = number_value(key, 0.0, 40.0, 20.0)?,
                _ => {}
            },
            id if id.starts_with("settings.section.") => {
                let index = match id {
                    "settings.section.general" => 0,
                    "settings.section.adblock" => 1,
                    "settings.section.appearance" => 3,
                    "settings.section.shortcuts" => 4,
                    "settings.section.videos" => 5,
                    "settings.section.ai" => 6,
                    "settings.section.passwords" => 7,
                    _ => return Err(format!("section non personnalisable : « {id} »")),
                };
                runtime.settings.section_visible[index] = bool_value()?;
            }
            id if id.starts_with("settings.option.") => {
                let key = id.trim_start_matches("settings.option.");
                if !permissions::SETTINGS_OPTION_KEYS.contains(&key) {
                    return Err(format!("option inconnue : « {key} »"));
                }
                runtime
                    .settings
                    .options
                    .insert(key.to_string(), bool_value()?);
            }
            "media.bar" => match key.as_str() {
                "visible" => runtime.media.bar_visible = bool_value()?,
                "radius" => runtime.media.radius = number_value(key, 0.0, 40.0, 20.0)?,
                _ => {}
            },
            "media.play" => runtime.media.play_visible = bool_value()?,
            "media.progress" => runtime.media.progress_visible = bool_value()?,
            "media.volume" => runtime.media.volume_visible = bool_value()?,
            "media.rate" => runtime.media.rate_visible = bool_value()?,
            "media.fullscreen" => runtime.media.fullscreen_visible = bool_value()?,
            "media.close" => runtime.media.close_visible = bool_value()?,
            _ => return Err(format!("élément non personnalisable : « {id} »")),
        }
    }
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colors_and_dimensions() {
        assert_eq!(parse_rgba("#ff8000").unwrap(), Rgba::rgb(255, 128, 0));
        assert_eq!(parse_rgba("#0f0").unwrap(), Rgba::rgb(0, 255, 0));
        assert_eq!(parse_rgba("#11223380").unwrap().a, 128);
        assert_eq!(parse_rgba("transparent").unwrap().a, 0);
        assert!(parse_rgba("rouge").is_err());
        let d = dimension(Some(&Value::String("50%".into())), None, "x", 0.0, 100.0).unwrap();
        assert!(d.percent && d.value == 50.0);
        let d = dimension(Some(&Value::String("24px".into())), None, "x", 0.0, 100.0).unwrap();
        assert!(!d.percent && d.value == 24.0);
    }

    #[test]
    fn overrides_apply_in_order_and_protected_targets_are_refused() {
        let mut runtime = UiRuntime::default();
        let props: Map<String, Value> = serde_json::from_str(r#"{"visible": false}"#).unwrap();
        assert!(apply_override(&mut runtime, Path::new("."), "toolbar.star", &props).is_ok());
        let star = runtime.toolbar.button("toolbar.star").unwrap();
        assert!(!star.visible);
        assert!(apply_override(&mut runtime, Path::new("."), "address", &props).is_err());
        assert!(
            apply_override(
                &mut runtime,
                Path::new("."),
                "settings.section.extensions",
                &props
            )
            .is_err()
        );
        assert!(apply_override(&mut runtime, Path::new("."), "inconnu", &props).is_err());
    }

    #[test]
    fn default_toolbar_keeps_settings_button() {
        let runtime = UiRuntime::default();
        let views: Vec<_> = runtime
            .toolbar
            .sorted_buttons()
            .into_iter()
            .filter(|button| (10..=19).contains(&button.kind))
            .collect();
        assert!(
            views
                .iter()
                .any(|button| button.id == "app.settings" && button.kind == 15 && button.visible)
        );
        assert!(runtime.toolbar.views_width.is_none());
        assert!(runtime.toolbar.views_visible);
    }

    #[test]
    fn reorders_toolbar_buttons() {
        let mut runtime = UiRuntime::default();
        let props: Map<String, Value> = serde_json::from_str(r#"{"after":"nav.home"}"#).unwrap();
        apply_override(&mut runtime, Path::new("."), "nav.back", &props).unwrap();
        let order: Vec<_> = runtime
            .toolbar
            .buttons
            .iter()
            .map(|b| b.id.as_str())
            .collect();
        let back = order.iter().position(|id| *id == "nav.back").unwrap();
        let home = order.iter().position(|id| *id == "nav.home").unwrap();
        assert_eq!(back, home + 1);
    }

    #[test]
    fn tokens_and_background_parse() {
        let tokens: Map<String, Value> =
            serde_json::from_str(r##"{"accent":"#7cc8ff","radius":14}"##).unwrap();
        let parsed = Tokens::parse(&tokens).unwrap();
        assert_eq!(parsed.accent.unwrap().hex(), "#7cc8ff");
        assert_eq!(parsed.radius, Some(14.0));
        let bg: Value = serde_json::from_str(
            r##"{"type":"gradient","from":"#111111","to":"#eeeeee","angle":90}"##,
        )
        .unwrap();
        let parsed = parse_background(Path::new("."), &bg).unwrap();
        assert!(matches!(parsed, BackgroundDef::Gradient { .. }));
        let remote: Value =
            serde_json::from_str(r#"{"type":"image","image":"https://example.com/a.png"}"#)
                .unwrap();
        assert!(parse_background(Path::new("."), &remote).is_err());
    }

    #[test]
    fn node_validation_rejects_protected_slots_and_remote_images() {
        let mut warnings = Vec::new();
        let root = std::env::temp_dir();
        let map: Map<String, Value> = serde_json::from_str(
            r#"{"id":"home.note","slot":"home.extra","kind":"text","text":"Bonjour"}"#,
        )
        .unwrap();
        let node = parse_node(&root, &map, &mut warnings).unwrap();
        assert_eq!(node.kind, NodeKind::Text);
        let map: Map<String, Value> = serde_json::from_str(
            r#"{"id":"x.note","slot":"toolbar.address","kind":"text","text":"x"}"#,
        )
        .unwrap();
        assert!(parse_node(&root, &map, &mut warnings).is_err());
        let map: Map<String, Value> = serde_json::from_str(
            r#"{"id":"x.img","slot":"home.extra","kind":"image","image":"https://x/y.png"}"#,
        )
        .unwrap();
        assert!(parse_node(&root, &map, &mut warnings).is_err());
    }
}
