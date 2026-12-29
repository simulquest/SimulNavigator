//! Autorisations médias et détection des fichiers multimédias locaux.

use std::sync::atomic::{AtomicBool, Ordering};

use wry::{PermissionKind, PermissionResponse};

#[derive(Debug, Default)]
pub struct MediaPermissions {
    microphone: AtomicBool,
    camera: AtomicBool,
    display_capture: AtomicBool,
}

impl MediaPermissions {
    pub fn new(microphone: bool, camera: bool, display_capture: bool) -> Self {
        Self {
            microphone: AtomicBool::new(microphone),
            camera: AtomicBool::new(camera),
            display_capture: AtomicBool::new(display_capture),
        }
    }

    pub fn set(&self, microphone: bool, camera: bool, display_capture: bool) {
        self.microphone.store(microphone, Ordering::Relaxed);
        self.camera.store(camera, Ordering::Relaxed);
        self.display_capture
            .store(display_capture, Ordering::Relaxed);
    }

    pub fn microphone(&self) -> bool {
        self.microphone.load(Ordering::Relaxed)
    }

    pub fn camera(&self) -> bool {
        self.camera.load(Ordering::Relaxed)
    }

    pub fn display_capture(&self) -> bool {
        self.display_capture.load(Ordering::Relaxed)
    }

    /// Les autorisations média activées dans Settings sont accordées directement
    /// aux sites : laisser WebView2 en état `Default` ne présente pas de dialogue
    /// fiable pour le micro/caméra dans ce contexte et la demande est refusée.
    /// Toute autre permission reste refusée, et `SavesInProfile(false)` empêche
    /// WebView2 de mémoriser un accord après désactivation du réglage.
    pub fn response(&self, kind: PermissionKind) -> PermissionResponse {
        match kind {
            PermissionKind::Microphone if self.microphone() => PermissionResponse::Allow,
            PermissionKind::Camera if self.camera() => PermissionResponse::Allow,
            PermissionKind::DisplayCapture if self.display_capture() => PermissionResponse::Allow,
            _ => PermissionResponse::Deny,
        }
    }
}

const VIDEO_EXTENSIONS: &[&str] = &["mp4", "webm", "ogv", "mov", "m4v", "avi", "mkv"];
const AUDIO_EXTENSIONS: &[&str] = &["mp3", "wav", "ogg", "m4a", "flac", "opus"];

fn url_extension(address: &str) -> Option<String> {
    let parsed = url::Url::parse(address).ok()?;
    parsed
        .path_segments()?
        .next_back()
        .and_then(|name| name.rsplit_once('.').map(|(_, ext)| ext))
        .filter(|extension| !extension.is_empty())
        .map(|extension| extension.to_ascii_lowercase())
}

pub fn is_video_url(address: &str) -> bool {
    // Un chemin Windows brut peut être résolu avant l'arrivée ici, mais ce
    // repli rend l'utilitaire utilisable depuis les tests et les appels simples.
    let extension = url_extension(address).unwrap_or_else(|| {
        address
            .rsplit(['/', '\\', '?', '#'])
            .next()
            .and_then(|name| name.rsplit('.').next())
            .unwrap_or_default()
            .to_ascii_lowercase()
    });
    VIDEO_EXTENSIONS.contains(&extension.as_str())
}

pub fn is_audio_url(address: &str) -> bool {
    let Some(extension) = url_extension(address) else {
        return false;
    };
    AUDIO_EXTENSIONS.contains(&extension.as_str())
}

pub fn is_media_url(address: &str) -> bool {
    is_video_url(address) || is_audio_url(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_deny_by_default_and_allow_only_enabled_media() {
        let none = MediaPermissions::new(false, false, false);
        assert_eq!(
            none.response(PermissionKind::Camera),
            PermissionResponse::Deny
        );
        assert_eq!(
            none.response(PermissionKind::Microphone),
            PermissionResponse::Deny
        );
        let both = MediaPermissions::new(true, true, false);
        assert_eq!(
            both.response(PermissionKind::Camera),
            PermissionResponse::Allow
        );
        assert_eq!(
            both.response(PermissionKind::Microphone),
            PermissionResponse::Allow
        );
        assert_eq!(
            both.response(PermissionKind::DisplayCapture),
            PermissionResponse::Deny
        );
        assert_eq!(
            both.response(PermissionKind::Geolocation),
            PermissionResponse::Deny
        );
        both.set(false, true, true);
        assert!(!both.microphone() && both.camera() && both.display_capture());
    }

    #[test]
    fn local_video_and_audio_urls_are_detected() {
        assert!(is_video_url("file:///C:/Videos/film.MP4?x=1"));
        assert!(is_video_url("https://example.com/media/clip.webm"));
        assert!(is_audio_url("file:///C:/Musique/titre.mp3"));
        assert!(is_media_url("file:///C:/Musique/titre.flac"));
        assert!(!is_video_url("https://example.com/page.html"));
        assert!(!is_media_url("file:///C:/Documents/rapport.pdf"));
    }
}
