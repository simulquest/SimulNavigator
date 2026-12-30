//! Onglets légers : aucun moteur web, document ou appel réseau dans ce module.

use std::{collections::HashSet, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::{search::is_allowed_navigation, storage};

const MAX_TABS: usize = 200;
const MAX_GROUPS: usize = 32;
const MAX_NAVIGATION: usize = 100;
const MAX_NAVIGATION_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_UNGROUPED_NAME: &str = "Sans catégorie";

fn default_ungrouped_name() -> String {
    DEFAULT_UNGROUPED_NAME.into()
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Tab {
    pub id: i32,
    pub title: String,
    pub url: String,
    pub group_id: i32,
    /// `None` suit le réglage global ; `Some(false)` met l'onglet en veille
    /// (adresse conservée, WebView libérée) et `Some(true)` le maintient en mémoire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
    #[serde(skip)]
    navigation: Vec<String>,
    #[serde(skip)]
    position: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Group {
    pub id: i32,
    pub name: String,
    pub collapsed: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Tabs {
    pub tabs: Vec<Tab>,
    pub groups: Vec<Group>,
    #[serde(default = "default_ungrouped_name")]
    pub ungrouped_name: String,
    #[serde(default)]
    pub ungrouped_collapsed: bool,
    #[serde(default)]
    pub ungrouped_hidden: bool,
    #[serde(skip)]
    active: Option<i32>,
}

impl Default for Tabs {
    fn default() -> Self {
        let mut tabs = Self {
            tabs: Vec::new(),
            groups: Vec::new(),
            ungrouped_name: default_ungrouped_name(),
            ungrouped_collapsed: false,
            ungrouped_hidden: false,
            active: None,
        };
        let id = tabs.add("", "", 0).expect("premier onglet");
        tabs.active = Some(id);
        tabs
    }
}

impl Tabs {
    // Ne copier ni l'historique de navigation ni ses buffers pour sauvegarder les métadonnées.
    pub fn snapshot(&self) -> Self {
        Self {
            tabs: self
                .tabs
                .iter()
                .map(|tab| Tab {
                    id: tab.id,
                    title: tab.title.clone(),
                    url: tab.url.clone(),
                    group_id: tab.group_id,
                    persistent: tab.persistent,
                    navigation: Vec::new(),
                    position: 0,
                })
                .collect(),
            groups: self
                .groups
                .iter()
                .map(|g| Group {
                    id: g.id,
                    name: g.name.clone(),
                    collapsed: g.collapsed,
                })
                .collect(),
            ungrouped_name: self.ungrouped_name.clone(),
            ungrouped_collapsed: self.ungrouped_collapsed,
            ungrouped_hidden: self.ungrouped_hidden,
            active: None,
        }
    }
    pub fn open(path: &Path) -> io::Result<Self> {
        let Some(mut tabs) = storage::read_json::<Self>(path)? else {
            return Ok(Self::default());
        };
        tabs.validate()?;
        for tab in &mut tabs.tabs {
            tab.navigation = vec![tab.url.clone()];
        }
        tabs.trim_navigation_budget();
        // Même le dernier onglet consulté reste déchargé au redémarrage.
        Ok(tabs)
    }

    fn validate(&self) -> io::Result<()> {
        let mut ids = HashSet::new();
        let mut groups = HashSet::from([0]);
        if self.tabs.len() > MAX_TABS || self.groups.len() > MAX_GROUPS {
            return Err(io::Error::other("Trop d'onglets ou de catégories."));
        }
        if self.ungrouped_name.trim().is_empty()
            || self.ungrouped_name.chars().count() > 80
            || self.ungrouped_name.chars().any(char::is_control)
            || (self.ungrouped_hidden
                && (self.groups.is_empty() || self.tabs.iter().any(|tab| tab.group_id == 0)))
        {
            return Err(io::Error::other("Catégorie invalide."));
        }
        for group in &self.groups {
            if group.id <= 0
                || group.id == i32::MAX
                || !groups.insert(group.id)
                || group.name.trim().is_empty()
                || group.name.chars().count() > 80
                || group.name.chars().any(char::is_control)
            {
                return Err(io::Error::other("Catégorie invalide."));
            }
        }
        for tab in &self.tabs {
            if tab.id <= 0
                || tab.id == i32::MAX
                || !ids.insert(tab.id)
                || !groups.contains(&tab.group_id)
                || !valid_url(&tab.url)
                || tab.title.chars().count() > 256
            {
                return Err(io::Error::other("Onglet invalide."));
            }
        }
        Ok(())
    }

    pub fn active_id(&self) -> Option<i32> {
        self.active
    }

    pub fn active(&self) -> Option<&Tab> {
        self.tabs.iter().find(|tab| Some(tab.id) == self.active)
    }

    fn active_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| Some(tab.id) == self.active)
    }

    pub fn tab_by_id(&self, id: i32) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    /// Persistance effective de l'onglet : sa préférence individuelle, sinon
    /// le réglage global.
    pub fn effective_persistent(&self, id: i32, default: bool) -> bool {
        self.tab_by_id(id)
            .is_some_and(|tab| tab.persistent.unwrap_or(default))
    }

    pub fn set_tab_persistent(&mut self, id: i32, persistent: bool) -> bool {
        let Some(tab) = self.tab_mut(id) else {
            return false;
        };
        let next = Some(persistent);
        if tab.persistent == next {
            return false;
        }
        tab.persistent = next;
        true
    }

    /// Le changement du réglage global s'applique à tous les onglets.
    pub fn clear_persistent_overrides(&mut self) -> bool {
        let mut changed = false;
        for tab in &mut self.tabs {
            changed |= tab.persistent.take().is_some();
        }
        changed
    }

    fn tab_mut(&mut self, id: i32) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub fn select(&mut self, id: i32) -> bool {
        if !self.tabs.iter().any(|tab| tab.id == id) || self.active == Some(id) {
            return false;
        }
        self.active = Some(id);
        true
    }

    pub fn add(&mut self, url: &str, title: &str, group_id: i32) -> Result<i32, &'static str> {
        if self.tabs.len() >= MAX_TABS {
            return Err("Limite de 200 onglets atteinte.");
        }
        if !valid_url(url) || !self.has_group(group_id) {
            return Err("Adresse ou catégorie invalide.");
        }
        let id = self.tabs.iter().map(|tab| tab.id).max().unwrap_or(0) + 1;
        if id == i32::MAX {
            return Err("Limite d'identifiants atteinte.");
        }
        self.tabs.push(Tab {
            id,
            title: page_name(url, title),
            url: url.into(),
            group_id,
            persistent: None,
            navigation: vec![url.into()],
            position: 0,
        });
        self.trim_navigation_budget();
        Ok(id)
    }

    pub fn close(&mut self, id: i32) -> bool {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return false;
        };
        self.tabs.remove(index);
        let was_active = self.active == Some(id);
        if was_active {
            self.active = self
                .tabs
                .get(index.min(self.tabs.len().saturating_sub(1)))
                .map(|tab| tab.id);
        }
        if self.tabs.is_empty() {
            let id = self.add("", "", 0).expect("onglet d'accueil");
            if was_active {
                self.active = Some(id);
            }
        }
        was_active
    }

    pub fn navigate(&mut self, url: &str) {
        if let Some(id) = self.active {
            self.navigate_tab(id, url);
        }
    }

    pub fn navigate_tab(&mut self, id: i32, url: &str) {
        if !valid_url(url) {
            return;
        }
        if let Some(tab) = self.tab_mut(id)
            && tab.url != url
        {
            tab.navigation.truncate(tab.position + 1);
            tab.navigation.push(url.into());
            if tab.navigation.len() > MAX_NAVIGATION {
                tab.navigation.remove(0);
            }
            tab.position = tab.navigation.len() - 1;
            tab.url = url.into();
            tab.title = page_name(url, "");
        }
        self.trim_navigation_budget();
    }

    #[cfg(test)]
    pub fn commit(&mut self, url: &str, title: &str) {
        if let Some(id) = self.active {
            self.commit_tab(id, url, title);
        }
    }

    pub fn commit_tab(&mut self, id: i32, url: &str, title: &str) {
        if !valid_url(url) {
            return;
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.url = url.into();
            tab.title = page_name(url, title);
            if let Some(current) = tab.navigation.get_mut(tab.position) {
                *current = url.into();
            }
        }
        self.trim_navigation_budget();
    }

    fn trim_navigation_budget(&mut self) {
        let cost = |url: &String| url.capacity() + std::mem::size_of::<String>();
        let mut bytes: usize = self.tabs.iter().flat_map(|t| &t.navigation).map(cost).sum();
        if bytes <= MAX_NAVIGATION_BYTES {
            return;
        }
        // Élaguer les onglets inactifs d'abord, sans retirer leur adresse courante.
        for active in [false, true] {
            for tab in &mut self.tabs {
                if (Some(tab.id) == self.active) != active {
                    continue;
                }
                while bytes > MAX_NAVIGATION_BYTES && tab.navigation.len() > 1 {
                    let removed = if tab.position > 0 {
                        tab.position -= 1;
                        tab.navigation.remove(0)
                    } else {
                        tab.navigation.pop().expect("historique non vide")
                    };
                    bytes = bytes.saturating_sub(cost(&removed));
                }
                if bytes <= MAX_NAVIGATION_BYTES {
                    return;
                }
            }
        }
    }

    pub fn can_go_back(&self) -> bool {
        self.active().is_some_and(|tab| tab.position > 0)
    }

    pub fn can_go_forward(&self) -> bool {
        self.active()
            .is_some_and(|tab| tab.position + 1 < tab.navigation.len())
    }

    pub fn step(&mut self, backwards: bool) -> Option<String> {
        if (backwards && !self.can_go_back()) || (!backwards && !self.can_go_forward()) {
            return None;
        }
        let tab = self.active_mut()?;
        tab.position = if backwards {
            tab.position - 1
        } else {
            tab.position + 1
        };
        tab.url = tab.navigation[tab.position].clone();
        tab.title = page_name(&tab.url, "");
        Some(tab.url.clone())
    }

    pub fn create_group(&mut self, name: &str) -> Result<(), &'static str> {
        let name = group_name(name)?;
        if self.groups.len() >= MAX_GROUPS {
            return Err("Limite de 32 catégories atteinte.");
        }
        let id = self.groups.iter().map(|group| group.id).max().unwrap_or(0) + 1;
        if id == i32::MAX {
            return Err("Limite d'identifiants atteinte.");
        }
        self.groups.push(Group {
            id,
            name,
            collapsed: false,
        });
        Ok(())
    }

    pub fn rename_group(&mut self, id: i32, name: &str) -> Result<(), &'static str> {
        let name = group_name(name)?;
        if id == 0 {
            if self.ungrouped_hidden {
                return Err("Catégorie introuvable.");
            }
            self.ungrouped_name = name;
            return Ok(());
        }
        let group = self
            .groups
            .iter_mut()
            .find(|group| group.id == id)
            .ok_or("Catégorie introuvable.")?;
        group.name = name;
        Ok(())
    }

    pub fn toggle_group(&mut self, id: i32) {
        if id == 0 {
            self.ungrouped_collapsed = !self.ungrouped_collapsed;
            return;
        }
        if let Some(group) = self.groups.iter_mut().find(|group| group.id == id) {
            group.collapsed = !group.collapsed;
        }
    }

    pub fn delete_group(&mut self, id: i32) -> Result<(), &'static str> {
        if id == 0 {
            if self.ungrouped_hidden {
                return Err("Catégorie introuvable.");
            }
            let Some(target) = self.groups.first().map(|group| group.id) else {
                return Err("Créez une autre catégorie avant de supprimer celle-ci.");
            };
            for tab in &mut self.tabs {
                if tab.group_id == 0 {
                    tab.group_id = target;
                }
            }
            if let Some(group) = self.groups.iter_mut().find(|group| group.id == target) {
                group.collapsed = false;
            }
            self.ungrouped_collapsed = false;
            self.ungrouped_hidden = true;
            return Ok(());
        }
        self.groups.retain(|group| group.id != id);
        let fallback = if self.ungrouped_hidden {
            match self.groups.first().map(|group| group.id) {
                Some(id) => id,
                None => {
                    self.ungrouped_hidden = false;
                    0
                }
            }
        } else {
            0
        };
        for tab in &mut self.tabs {
            if tab.group_id == id {
                tab.group_id = fallback;
            }
        }
        if fallback == 0 {
            self.ungrouped_collapsed = false;
        }
        if let Some(group) = self.groups.iter_mut().find(|group| group.id == fallback) {
            group.collapsed = false;
        }
        Ok(())
    }

    pub fn default_group_id(&self) -> i32 {
        if self.ungrouped_hidden {
            self.groups.first().map(|group| group.id).unwrap_or(0)
        } else {
            0
        }
    }

    fn has_group(&self, id: i32) -> bool {
        id == 0 || self.groups.iter().any(|group| group.id == id)
    }

    pub fn move_active(&mut self, group_id: i32) {
        if !self.has_group(group_id) {
            return;
        }
        if let Some(tab) = self.active_mut() {
            tab.group_id = group_id;
        }
        if group_id == 0 {
            self.ungrouped_collapsed = false;
        }
        if let Some(group) = self.groups.iter_mut().find(|group| group.id == group_id) {
            group.collapsed = false;
        }
    }

    /// Déplace un onglet precis (glisser-deposer) sans changer l'onglet actif.
    pub fn move_tab(&mut self, tab_id: i32, group_id: i32) {
        if !self.has_group(group_id) {
            return;
        }
        if let Some(tab) = self.tab_mut(tab_id) {
            tab.group_id = group_id;
        }
        if group_id == 0 {
            self.ungrouped_collapsed = false;
        }
        if let Some(group) = self.groups.iter_mut().find(|group| group.id == group_id) {
            group.collapsed = false;
        }
    }
}

fn valid_url(url: &str) -> bool {
    url.is_empty() || (url.len() <= 8192 && url != "about:blank" && is_allowed_navigation(url))
}

fn group_name(name: &str) -> Result<String, &'static str> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err("Nom de catégorie : 1 à 80 caractères, sans caractère de contrôle.");
    }
    Ok(name.into())
}

pub fn page_name(url: &str, title: &str) -> String {
    if url.is_empty() {
        "Accueil".into()
    } else if !title.trim().is_empty() {
        title
            .trim()
            .chars()
            .filter(|ch| !ch.is_control())
            .take(256)
            .collect()
    } else {
        url::Url::parse(url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| url.chars().take(256).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_background_tabs_does_not_select_or_load_them() {
        let mut tabs = Tabs::default();
        let active = tabs.active_id();
        let id = tabs.add("https://example.com/", "Ma page", 0).unwrap();
        assert_eq!(tabs.active_id(), active);
        assert_eq!(tabs.tabs[1].title, "Ma page");
        assert!(tabs.select(id));
        assert!(!tabs.select(id));
        assert_eq!(tabs.active().unwrap().url, "https://example.com/");
    }

    #[test]
    fn background_navigation_does_not_change_the_selected_tab() {
        let mut tabs = Tabs::default();
        let first = tabs.active_id().unwrap();
        let other = tabs.add("https://example.com/", "Autre", 0).unwrap();
        tabs.navigate_tab(other, "https://example.com/b");
        tabs.commit_tab(other, "https://example.com/c", "Redirection");
        assert_eq!(tabs.active_id(), Some(first));
        assert_eq!(tabs.active().unwrap().url, "");
        assert!(!tabs.can_go_back());
        assert_eq!(tabs.tab_by_id(other).unwrap().title, "Redirection");
        tabs.select(other);
        assert_eq!(tabs.step(true).as_deref(), Some("https://example.com/"));
        assert_eq!(tabs.step(false).as_deref(), Some("https://example.com/c"));
        tabs.close(other);
        tabs.commit_tab(other, "https://example.com/late", "Tardif");
        assert!(tabs.tab_by_id(other).is_none());
        assert_eq!(tabs.active_id(), Some(first));
    }

    #[test]
    fn internal_whats_new_tab_is_valid_and_keeps_its_title() {
        let mut tabs = Tabs::default();
        let id = tabs
            .add(crate::whats_new::PAGE_URL, crate::whats_new::PAGE_TITLE, 0)
            .unwrap();
        tabs.select(id);
        assert_eq!(tabs.active().unwrap().url, crate::whats_new::PAGE_URL);
        assert_eq!(tabs.active().unwrap().title, "Nouveautés");
        tabs.navigate_tab(id, "https://example.com/");
        assert_eq!(tabs.step(true).as_deref(), Some(crate::whats_new::PAGE_URL));
    }

    #[test]
    fn drag_move_reassigns_a_specific_tab_without_changing_the_active_one() {
        let mut tabs = Tabs::default();
        tabs.create_group("Lecture").unwrap();
        let group = tabs.groups[0].id;
        let active = tabs.active_id().unwrap();
        let other = tabs.add("https://example.com/x", "X", 0).unwrap();
        tabs.move_tab(other, group);
        assert_eq!(tabs.tab_by_id(other).unwrap().group_id, group);
        assert_eq!(tabs.active_id(), Some(active));
        tabs.move_tab(other, 0);
        assert_eq!(tabs.tab_by_id(other).unwrap().group_id, 0);
        tabs.move_tab(other, 9999);
        assert_eq!(tabs.tab_by_id(other).unwrap().group_id, 0);
    }

    #[test]
    fn navigation_is_independent_and_redirects_replace_the_current_entry() {
        let mut tabs = Tabs::default();
        let first = tabs.active_id().unwrap();
        tabs.navigate("https://example.com/a");
        tabs.commit("https://example.com/b", "B");
        let second = tabs.add("https://rust-lang.org/", "Rust", 0).unwrap();
        tabs.select(second);
        assert!(!tabs.can_go_back());
        tabs.navigate("https://rust-lang.org/learn");
        tabs.select(first);
        assert_eq!(tabs.step(true).as_deref(), Some(""));
        assert_eq!(tabs.step(false).as_deref(), Some("https://example.com/b"));
        tabs.step(true);
        tabs.navigate("https://example.com/c");
        assert!(!tabs.can_go_forward());
    }

    #[test]
    fn groups_can_be_folded_renamed_and_deleted_without_closing_tabs() {
        let mut tabs = Tabs::default();
        tabs.create_group("Travail").unwrap();
        let id = tabs.groups[0].id;
        tabs.move_active(id);
        tabs.toggle_group(id);
        assert!(tabs.groups[0].collapsed);
        tabs.rename_group(id, "Études").unwrap();
        tabs.delete_group(id).unwrap();
        assert_eq!(tabs.active().unwrap().group_id, 0);
        assert_eq!(tabs.tabs.len(), 1);
    }

    #[test]
    fn default_group_can_be_renamed_and_deleted_without_losing_tabs() {
        let mut tabs = Tabs::default();
        tabs.rename_group(0, "Non classés").unwrap();
        assert_eq!(tabs.ungrouped_name, "Non classés");
        assert!(tabs.delete_group(0).is_err());
        tabs.create_group("Travail").unwrap();
        let id = tabs.groups[0].id;
        let active = tabs.active_id().unwrap();
        tabs.delete_group(0).unwrap();
        assert!(tabs.ungrouped_hidden);
        assert_eq!(tabs.tab_by_id(active).unwrap().group_id, id);
        assert_eq!(tabs.default_group_id(), id);
        let json = serde_json::to_string(&tabs).unwrap();
        let restored: Tabs = serde_json::from_str(&json).unwrap();
        restored.validate().unwrap();
        assert!(restored.ungrouped_hidden);
        assert_eq!(restored.ungrouped_name, "Non classés");
    }

    #[test]
    fn closing_tabs_keeps_a_valid_selection_and_an_empty_home() {
        let mut tabs = Tabs::default();
        let first = tabs.active_id().unwrap();
        let second = tabs.add("https://example.com/", "", 0).unwrap();
        assert!(tabs.close(first));
        assert_eq!(tabs.active_id(), Some(second));
        assert!(tabs.close(second));
        assert_eq!(tabs.active().unwrap().url, "");
        assert!(!tabs.close(999));
    }

    #[test]
    fn per_tab_persistence_overrides_follow_or_replace_the_global_default() {
        let mut tabs = Tabs::default();
        let first = tabs.active_id().unwrap();
        let second = tabs.add("https://example.com/", "Second", 0).unwrap();
        assert!(tabs.effective_persistent(first, true));
        assert!(!tabs.effective_persistent(first, false));
        assert!(tabs.set_tab_persistent(first, false));
        assert!(!tabs.effective_persistent(first, true));
        assert!(!tabs.set_tab_persistent(first, false));
        assert!(tabs.effective_persistent(second, true));
        let json = serde_json::to_string(&tabs.snapshot()).unwrap();
        let restored: Tabs = serde_json::from_str(&json).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.tab_by_id(first).unwrap().persistent, Some(false));
        assert!(tabs.clear_persistent_overrides());
        assert!(tabs.effective_persistent(first, true));
        assert!(!tabs.clear_persistent_overrides());
        assert!(!tabs.set_tab_persistent(999, true));
    }

    #[test]
    fn saved_metadata_contains_no_content_or_active_selection() {
        let mut tabs = Tabs::default();
        tabs.navigate("https://example.com/");
        tabs.create_group("Lecture").unwrap();
        tabs.toggle_group(tabs.groups[0].id);
        let json = serde_json::to_string(&tabs).unwrap();
        assert!(!json.contains("navigation"));
        assert!(!json.contains("active"));
        let restored: Tabs = serde_json::from_str(&json).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored.active_id(), None);
        assert!(restored.groups[0].collapsed);
    }

    #[test]
    fn unsafe_or_invalid_metadata_is_rejected() {
        let mut tabs = Tabs::default();
        for url in [
            "javascript:alert(1)",
            "file:///secret",
            "about:blank",
            "https://user:pass@example.com/",
        ] {
            assert!(tabs.add(url, "", 0).is_err());
        }
        assert!(tabs.create_group("  ").is_err());
        tabs.tabs[0].group_id = 999;
        assert!(tabs.validate().is_err());
        tabs.tabs[0].group_id = 0;
        tabs.tabs[0].id = i32::MAX;
        assert!(tabs.validate().is_err());
    }

    #[test]
    fn reopening_restores_metadata_but_selects_no_page_and_preserves_invalid_files() {
        let directory = std::path::PathBuf::from(r"C:\Windows\Temp\opencode").join(format!(
            "mini-nav-tabs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("tabs.json");
        let mut tabs = Tabs::default();
        tabs.navigate("https://example.com/page");
        tabs.commit("https://example.com/page", "Titre sauvegardé");
        tabs.create_group("Études").unwrap();
        storage::write_json(&path, &tabs).unwrap();
        let mut restored = Tabs::open(&path).unwrap();
        assert_eq!(restored.active_id(), None);
        assert_eq!(restored.tabs[0].title, "Titre sauvegardé");
        assert_eq!(restored.groups[0].name, "Études");
        restored.select(restored.tabs[0].id);
        assert!(!restored.can_go_back());
        restored.navigate("https://example.com/next");
        assert_eq!(
            restored.step(true).as_deref(),
            Some("https://example.com/page")
        );
        std::fs::write(&path, "fichier invalide à préserver").unwrap();
        assert!(Tabs::open(&path).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "fichier invalide à préserver"
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn metadata_and_navigation_growth_are_bounded() {
        let mut tabs = Tabs::default();
        for _ in 1..MAX_TABS {
            tabs.add("https://example.com/", "", 0).unwrap();
        }
        assert!(tabs.add("", "", 0).is_err());
        for index in 0..MAX_GROUPS {
            tabs.create_group(&format!("Groupe {index}")).unwrap();
        }
        assert!(tabs.create_group("Un groupe de trop").is_err());
        for index in 0..200 {
            tabs.navigate(&format!("https://example.com/{index}"));
        }
        assert_eq!(tabs.active().unwrap().navigation.len(), MAX_NAVIGATION);
        tabs.validate().unwrap();
    }

    fn navigation_bytes(tabs: &Tabs) -> usize {
        tabs.tabs
            .iter()
            .flat_map(|tab| &tab.navigation)
            .map(|url| url.capacity() + std::mem::size_of::<String>())
            .sum()
    }

    #[test]
    fn byte_budget_trims_inactive_tabs_first_and_preserves_current_entries() {
        let mut tabs = Tabs::default();
        tabs.navigate("https://active.example/first");
        tabs.navigate("https://active.example/current");
        let active = tabs.active_id().unwrap();
        let navigation = tabs.active().unwrap().navigation.clone();
        let ids: Vec<_> = (0..12)
            .map(|_| tabs.add("https://example.com/", "", 0).unwrap())
            .collect();
        for (index, id) in ids.into_iter().enumerate() {
            let tab = tabs.tabs.iter_mut().find(|tab| tab.id == id).unwrap();
            tab.navigation = (0..100)
                .map(|page| {
                    let prefix = format!("https://example.com/{index}/{page}/");
                    format!("{prefix}{}", "x".repeat(8192 - prefix.len()))
                })
                .collect();
            tab.position = tab.navigation.len() - 1;
            tab.url = tab.navigation[tab.position].clone();
        }
        tabs.trim_navigation_budget();
        assert!(navigation_bytes(&tabs) <= MAX_NAVIGATION_BYTES);
        assert_eq!(tabs.active().unwrap().navigation, navigation);
        assert!(
            tabs.tabs
                .iter()
                .any(|tab| tab.id != active && tab.navigation.len() < MAX_NAVIGATION)
        );
        for tab in &tabs.tabs {
            assert_eq!(tab.navigation[tab.position], tab.url);
        }
        assert_eq!(
            tabs.step(true).as_deref(),
            Some("https://active.example/first")
        );
        assert_eq!(
            tabs.step(false).as_deref(),
            Some("https://active.example/current")
        );
    }

    #[test]
    fn byte_budget_preserves_current_entries_at_the_start_of_forward_history() {
        let mut tabs = Tabs::default();
        let ids: Vec<_> = (0..12)
            .map(|_| tabs.add("https://example.com/", "", 0).unwrap())
            .collect();
        for id in ids {
            let tab = tabs.tabs.iter_mut().find(|tab| tab.id == id).unwrap();
            tab.url = format!("https://example.com/{}", "x".repeat(8100));
            tab.navigation = vec![tab.url.clone(); MAX_NAVIGATION];
            tab.position = 0;
        }
        tabs.trim_navigation_budget();
        assert!(navigation_bytes(&tabs) <= MAX_NAVIGATION_BYTES);
        for tab in &tabs.tabs {
            assert_eq!(tab.position, 0);
            assert_eq!(tab.navigation[0], tab.url);
        }
    }

    #[test]
    fn snapshots_copy_metadata_without_navigation_buffers() {
        let mut tabs = Tabs::default();
        tabs.navigate("https://example.com/first");
        tabs.navigate("https://example.com/current");
        let snapshot = tabs.snapshot();
        assert!(
            snapshot
                .tabs
                .iter()
                .all(|tab| tab.navigation.is_empty() && tab.position == 0)
        );
        assert_eq!(snapshot.active_id(), None);
        assert_eq!(snapshot.tabs[0].url, tabs.tabs[0].url);
        assert_eq!(snapshot.tabs[0].title, tabs.tabs[0].title);
        assert_eq!(
            serde_json::to_string(&snapshot).unwrap(),
            serde_json::to_string(&tabs).unwrap()
        );
    }
}
