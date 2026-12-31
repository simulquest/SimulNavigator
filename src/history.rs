use crate::{search::is_allowed_navigation, storage};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io, path::PathBuf};

const MAX_ENTRIES: usize = 1000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub url: String,
    pub title: String,
    pub visited_at: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Document {
    entries: Vec<Entry>,
}

pub struct History {
    path: Option<PathBuf>,
    entries: Vec<Entry>,
    recording: bool,
    writer: Option<crate::background_save::Sender>,
}

impl History {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let mut document = storage::read_json::<Document>(&path)?.unwrap_or_default();
        document.entries.retain(|entry| allowed_url(&entry.url));
        document
            .entries
            .sort_by_key(|entry| std::cmp::Reverse(entry.visited_at));
        document.entries.truncate(MAX_ENTRIES);
        for entry in &mut document.entries {
            entry.title = entry.title.chars().take(256).collect();
        }
        Ok(Self {
            path: Some(path),
            entries: document.entries,
            recording: true,
            writer: None,
        })
    }

    pub fn memory_only() -> Self {
        Self {
            path: None,
            entries: Vec::new(),
            recording: true,
            writer: None,
        }
    }

    pub fn record(&mut self, url: &str, title: &str, visited_at: u64) -> io::Result<()> {
        if !self.recording || !allowed_url(url) {
            return Ok(());
        }
        self.entries.retain(|entry| entry.url != url);
        self.entries.insert(
            0,
            Entry {
                url: url.into(),
                title: title.chars().take(256).collect(),
                visited_at,
            },
        );
        self.entries.truncate(MAX_ENTRIES);
        self.save()
    }

    pub fn update_title(&mut self, url: &str, title: &str) -> io::Result<()> {
        if !self.recording {
            return Ok(());
        }
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.url == url) {
            let title: String = title.chars().take(256).collect();
            if entry.title != title {
                entry.title = title;
                return self.save();
            }
        }
        Ok(())
    }

    /// Supprime une page précise de l'historique (croix d'une suggestion).
    pub fn remove(&mut self, url: &str) -> io::Result<()> {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.url != url);
        if self.entries.len() != before {
            self.save()?;
        }
        Ok(())
    }

    pub fn matching<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Entry> {
        let query = query.trim().to_lowercase();
        self.entries.iter().filter(move |entry| {
            query.is_empty()
                || entry.url.to_lowercase().contains(&query)
                || entry.title.to_lowercase().contains(&query)
        })
    }

    /// Activité récente sans doublons de site : seul le passage le plus récent
    /// de chaque domaine est conservé (les entrées sont déjà triées du plus
    /// récent au plus ancien).
    pub fn recent_sites(&self, limit: usize) -> Vec<&Entry> {
        let mut seen = HashSet::new();
        let mut sites = Vec::new();
        for entry in &self.entries {
            let domain = crate::presentation::site_appearance(&entry.url).domain;
            if domain.is_empty() || !seen.insert(domain) {
                continue;
            }
            sites.push(entry);
            if sites.len() >= limit {
                break;
            }
        }
        sites
    }

    #[cfg(test)]
    pub fn filtered(&self, query: &str) -> Vec<Entry> {
        self.matching(query).cloned().collect()
    }

    pub fn use_writer(&mut self, writer: crate::background_save::Sender) {
        self.writer = Some(writer);
    }

    pub fn clear(&mut self) -> io::Result<()> {
        self.entries.clear();
        self.save()
    }

    pub fn set_recording(&mut self, enabled: bool) {
        self.recording = enabled;
    }

    fn save(&self) -> io::Result<()> {
        if let Some(path) = &self.path {
            let document = Document {
                entries: self.entries.clone(),
            };
            if let Some(writer) = &self.writer {
                writer.save(path, document)?;
            } else {
                storage::write_json(path, &document)?;
            }
        }
        Ok(())
    }
}

fn allowed_url(url: &str) -> bool {
    url.len() <= 4096
        && (url.starts_with("https://") || url.starts_with("http://"))
        && is_allowed_navigation(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_history_preserves_entries_and_does_not_backfill() {
        let mut history = History::memory_only();
        history
            .record("https://example.com/a", "Ancien titre", 1)
            .unwrap();
        history.set_recording(false);
        history
            .record("https://example.com/b", "Page privée", 2)
            .unwrap();
        history
            .record("https://example.com/a", "Titre modifié", 3)
            .unwrap();
        history
            .update_title("https://example.com/a", "Autre titre")
            .unwrap();
        assert_eq!(history.filtered("").len(), 1);
        assert_eq!(history.filtered("")[0].title, "Ancien titre");
        assert_eq!(history.filtered("")[0].visited_at, 1);
        history.set_recording(true);
        history
            .record("https://example.com/c", "Après reprise", 4)
            .unwrap();
        assert_eq!(history.filtered("").len(), 2);
        assert!(history.filtered("/b").is_empty());
        history.set_recording(false);
        history.clear().unwrap();
        assert!(history.filtered("").is_empty());
    }

    #[test]
    fn history_deduplicates_orders_filters_and_clears() {
        let mut history = History::memory_only();
        history
            .record("https://example.com/a", "Météo à Paris", 1)
            .unwrap();
        history
            .record("https://example.com/b", "Autre page", 2)
            .unwrap();
        history.record("https://example.com/a", "Paris", 3).unwrap();
        assert_eq!(history.filtered("").len(), 2);
        assert_eq!(history.filtered("")[0].visited_at, 3);
        assert_eq!(history.filtered("PARIS").len(), 1);
        assert_eq!(history.filtered("/b").len(), 1);
        history
            .update_title("https://example.com/a", "Nouveau titre")
            .unwrap();
        assert_eq!(history.filtered("Nouveau").len(), 1);
        history.clear().unwrap();
        assert!(history.filtered("").is_empty());
    }

    #[test]
    fn history_excludes_local_home_and_unsafe_urls_and_caps_entries() {
        let mut history = History::memory_only();
        for url in [
            "about:blank",
            "data:text/html,secret",
            "javascript:alert(1)",
            "https://user:pass@example.com/",
        ] {
            history.record(url, "interdit", 0).unwrap();
        }
        assert!(history.filtered("").is_empty());
        for index in 0..1005 {
            history
                .record(&format!("https://example.com/{index}"), "test", index)
                .unwrap();
        }
        assert_eq!(history.filtered("").len(), MAX_ENTRIES);
    }

    #[test]
    fn removing_one_entry_keeps_the_others() {
        let mut history = History::memory_only();
        history
            .record("https://example.com/a", "Page A", 1)
            .unwrap();
        history
            .record("https://example.com/b", "Page B", 2)
            .unwrap();
        history.remove("https://example.com/a").unwrap();
        assert_eq!(history.filtered("").len(), 1);
        assert_eq!(history.filtered("")[0].url, "https://example.com/b");
        // Retirer une URL absente reste sans effet.
        history.remove("https://example.com/absente").unwrap();
        assert_eq!(history.filtered("").len(), 1);
    }

    #[test]
    fn history_survives_restart_and_persists_clearing() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = PathBuf::from(r"C:\Windows\Temp\opencode")
            .join(format!("mini-nav-history-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("history.json");
        let mut history = History::open(path.clone()).unwrap();
        history
            .record("https://example.com", "Page conservée", 123)
            .unwrap();
        let mut reopened = History::open(path.clone()).unwrap();
        assert_eq!(reopened.filtered("")[0].title, "Page conservée");
        reopened.clear().unwrap();
        assert!(History::open(path.clone()).unwrap().filtered("").is_empty());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
