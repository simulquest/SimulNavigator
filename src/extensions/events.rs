//! Noms d'événements V1 et journalisation (noms fermés, validés côté hôte).

pub const EVENTS: &[&str] = &[
    "ready",
    "tabs.changed",
    "tabs.navigated",
    "tab.closed",
    "history.changed",
    "downloads.changed",
    "settings.changed",
    "ui.click",
    "command.executed",
    "theme.changed",
];

pub fn is_valid_event(name: &str) -> bool {
    EVENTS.contains(&name)
}

/// Formate une ligne de journal lisible dans Settings → Extensions.
pub fn format_log(level: &str, extension_id: &str, message: &str) -> String {
    let clean = message
        .replace(['\r', '\n', '\t'], " ")
        .chars()
        .take(600)
        .collect::<String>();
    let level = match level {
        "warn" | "warning" => "WARN",
        "error" => "ERREUR",
        _ => "INFO",
    };
    format!("[{level}] {extension_id} : {clean}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_catalogue_is_closed() {
        for name in EVENTS {
            assert!(is_valid_event(name));
        }
        assert!(!is_valid_event("network.request"));
        assert!(!is_valid_event(""));
    }

    #[test]
    fn log_lines_are_sanitized() {
        let line = format_log("warn", "moi.test", "ligne 1\nligne 2");
        assert!(line.contains("WARN"));
        assert!(!line.contains('\n'));
    }
}
