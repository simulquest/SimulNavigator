//! Autorisations médias, détection des fichiers multimédias et mini lecteur.
//!
//! La page ne peut qu'envoyer un état borné (`SIMULMEDIA:{json}`) sur le canal
//! IPC. Les commandes de lecture sont construites côté Rust depuis des actions
//! fermées, jamais depuis une chaîne reçue de la page.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use wry::{PermissionKind, PermissionResponse};

pub const MEDIA_BAR_HEIGHT: f64 = 64.0;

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

pub fn media_title(address: &str) -> String {
    if let Ok(parsed) = url::Url::parse(address)
        && let Some(segment) = parsed.path_segments().and_then(|mut s| s.next_back())
        && let Ok(decoded) = percent_decode(segment)
        && !decoded.trim().is_empty()
    {
        return decoded.chars().take(160).collect();
    }
    address.chars().take(160).collect()
}

fn percent_decode(value: &str) -> Result<String, std::string::FromUtf8Error> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            )
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded)
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaState {
    pub present: bool,
    pub playing: bool,
    pub played: bool,
    pub muted: bool,
    pub volume: f32,
    pub rate: f32,
    pub current_time: f32,
    pub duration: f32,
    pub fullscreen: bool,
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            present: false,
            playing: false,
            played: false,
            muted: false,
            volume: 1.0,
            rate: 1.0,
            current_time: 0.0,
            duration: 0.0,
            fullscreen: false,
        }
    }
}

impl MediaState {
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 && self.current_time.is_finite() {
            (self.current_time / self.duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn current_label(&self) -> String {
        format_time(self.current_time)
    }

    pub fn duration_label(&self) -> String {
        format_time(self.duration)
    }
}

pub fn format_time(seconds: f32) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".into();
    }
    let total = seconds.round() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MediaReport {
    #[serde(default)]
    present: bool,
    #[serde(default)]
    playing: bool,
    #[serde(default)]
    played: bool,
    #[serde(default)]
    muted: bool,
    #[serde(default = "default_volume")]
    volume: f32,
    #[serde(default = "default_rate")]
    rate: f32,
    #[serde(default)]
    current_time: f32,
    #[serde(default)]
    duration: f32,
    #[serde(default)]
    fullscreen: bool,
}

fn default_volume() -> f32 {
    1.0
}

fn default_rate() -> f32 {
    1.0
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

pub fn parse_report(body: &str) -> Option<MediaState> {
    if body.len() > 1024 {
        return None;
    }
    let json = body.strip_prefix("SIMULMEDIA:")?;
    let report: MediaReport = serde_json::from_str(json).ok()?;
    if !report.present {
        return Some(MediaState::default());
    }
    let rate = finite_or(report.rate, 1.0);
    let rate = if [0.25_f32, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0]
        .iter()
        .any(|allowed| (rate - allowed).abs() < 0.001)
    {
        rate
    } else {
        1.0
    };
    Some(MediaState {
        present: true,
        playing: report.playing,
        played: report.played || report.playing,
        muted: report.muted,
        volume: finite_or(report.volume, 1.0).clamp(0.0, 1.0),
        rate,
        current_time: finite_or(report.current_time, 0.0).max(0.0),
        duration: finite_or(report.duration, 0.0).max(0.0),
        fullscreen: report.fullscreen,
    })
}

/// Le mini lecteur ne s'affiche sur un site que pour un média réellement en
/// lecture (ou déjà lu, donc mis en pause par l'utilisateur). Un élément
/// video/audio préchargé, caché ou jamais lu ne suffit pas. Les fichiers
/// média ouverts directement restent affichés dès leur chargement.
pub fn should_show(state: &MediaState, direct_media_url: bool) -> bool {
    state.present && (direct_media_url || state.playing || state.played)
}

/// Commandes fermées envoyées à la page. `value` n'est utilisé que pour
/// `seek` et `volume`, après bornage.
pub fn command_script(action: &str, value: f32) -> Option<String> {
    let body = match action {
        "toggle" => {
            "if(v.paused||v.ended){try{const p=v.play();if(p&&p.catch)p.catch(()=>{});}catch(e){}}else{v.pause();}"
        }
        "play" => "try{const p=v.play();if(p&&p.catch)p.catch(()=>{});}catch(e){}",
        "pause" => "v.pause();",
        "stop" => "v.pause();try{v.currentTime=0;}catch(e){}",
        "seek" => {
            let value = finite_or(value, 0.0).max(0.0);
            &format!("try{{v.currentTime={value:.3};}}catch(e){{}}")
        }
        "volume" => {
            let value = finite_or(value, 1.0).clamp(0.0, 1.0);
            &format!("try{{v.volume={value:.3};if({value:.3}>0)v.muted=false;}}catch(e){{}}")
        }
        "mute" => "try{v.muted=!v.muted;}catch(e){}",
        "rate" => {
            let value = finite_or(value, 1.0);
            let value = if [0.25_f32, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0].contains(&value) {
                value
            } else {
                1.0
            };
            &format!("try{{v.playbackRate={value:.2};}}catch(e){{}}")
        }
        "fullscreen" => {
            "if(document.fullscreenElement){document.exitFullscreen().catch(()=>{});}\
             else if(v.requestFullscreen){v.requestFullscreen().catch(()=>{});}\
             else if(document.documentElement.requestFullscreen){document.documentElement.requestFullscreen().catch(()=>{});}"
        }
        "report" => "",
        _ => return None,
    };
    Some(format!(
        "(() => {{ const find=()=>{{const all=[...document.querySelectorAll('video,audio')];\
         if(!all.length)return null;const srcOf=v=>v.currentSrc||v.src||(v.querySelector('source')?.src||'');const usable=all.filter(v=>srcOf(v));const list=usable.length?usable:all;return list.sort((a,b)=>((b.__simulPlayed?1:0)-(a.__simulPlayed?1:0))||(((b.paused||b.ended?0:1)-(a.paused||a.ended?0:1))||((b.videoWidth||0)*(b.videoHeight||0))-((a.videoWidth||0)*(a.videoHeight||0))))[0];}};\
         const v=window.__simulMediaVideo&&document.contains(window.__simulMediaVideo)?window.__simulMediaVideo:find();\
         if(!v){{window.__simulMediaReport&&window.__simulMediaReport();return;}}\
         {body} setTimeout(()=>window.__simulMediaReport&&window.__simulMediaReport(),30); }})()"
    ))
}

pub const PLAYER_SCRIPT: &str = r#"
(() => {
  if (window !== window.top || window.__simulMediaInstalled) return;
  window.__simulMediaInstalled = true;
  let lastSent = 0, timer = 0, previous = '';
  const directMedia = /\.(mp4|webm|ogv|mov|m4v|avi|mkv|mp3|wav|ogg|m4a|flac|opus)(\?|#|$)/i.test(location.href);
  const srcOf = (v) => v.currentSrc || v.src || (v.querySelector('source') && v.querySelector('source').src) || '';
  const isVisible = (v) => {
    if (v.tagName === 'AUDIO') return true;
    if ((v.videoWidth || 0) > 0 && (v.videoHeight || 0) > 0) return true;
    const r = v.getClientRects && v.getClientRects()[0];
    return !!r && r.width >= 16 && r.height >= 16;
  };
  const find = () => {
    const all = [...document.querySelectorAll('video,audio')];
    if (!all.length) return null;
    // Fichier média ouvert directement : le lecteur natif de Chromium est
    // toujours le bon element, meme avant loadedmetadata.
    if (directMedia) return all[0];
    // Sur un site, seuls les medias charges et reellement visibles comptent :
    // jamais un element cache, vide ou simplement precharge dans le DOM.
    const usable = all.filter(v => srcOf(v) && v.readyState >= 1 && isVisible(v));
    if (!usable.length) return null;
    return usable.sort((a, b) =>
      ((b.__simulPlayed ? 1 : 0) - (a.__simulPlayed ? 1 : 0)) ||
      (((b.paused || b.ended ? 0 : 1) - (a.paused || a.ended ? 0 : 1)) ||
      (((b.videoWidth || 0) * (b.videoHeight || 0)) - ((a.videoWidth || 0) * (a.videoHeight || 0)))))[0];
  };
  const report = () => {
    const now = Date.now();
    if (now - lastSent < 120) {
      if (!timer) timer = setTimeout(report, 120 - (now - lastSent));
      return;
    }
    clearTimeout(timer);
    timer = 0;
    lastSent = now;
    const remembered = window.__simulMediaVideo && document.contains(window.__simulMediaVideo)
      ? window.__simulMediaVideo : null;
    const v = find() || remembered;
    if (v && !v.paused && !v.ended) v.__simulPlayed = true;
    if (v) window.__simulMediaVideo = v;
    // Sur un site, present exige une vraie lecture (en cours ou passee) :
    // un lecteur jamais lance ne declenche pas la barre.
    const show = !!v && (directMedia || !v.paused && !v.ended || !!v.__simulPlayed);
    const data = {
      present: show,
      playing: !!(v && !v.paused && !v.ended),
      played: !!(v && v.__simulPlayed),
      muted: !!(v && v.muted),
      volume: v && Number.isFinite(v.volume) ? v.volume : 1,
      rate: v && Number.isFinite(v.playbackRate) ? v.playbackRate : 1,
      currentTime: v && Number.isFinite(v.currentTime) ? v.currentTime : 0,
      duration: v && Number.isFinite(v.duration) ? v.duration : 0,
      fullscreen: !!document.fullscreenElement
    };
    const json = JSON.stringify(data);
    if (previous === json) return;
    try { window.chrome.webview.postMessage('SIMULMEDIA:' + json); previous = json; } catch (e) {}
  };
  window.__simulMediaReport = report;
  for (const type of ['play', 'pause', 'ended', 'loadedmetadata', 'durationchange',
                      'volumechange', 'ratechange', 'seeked', 'timeupdate']) {
    document.addEventListener(type, (event) => {
      if (event.target && (event.target.tagName === 'VIDEO' || event.target.tagName === 'AUDIO')) {
        if (type === 'play') window.__simulMediaVideo = event.target;
        report();
      }
    }, true);
  }
  document.addEventListener('fullscreenchange', report, true);
  const observe = () => {
    try {
      new MutationObserver(() => { report(); }).observe(document.documentElement, {
        childList: true, subtree: true, attributes: true,
        attributeFilter: ['src', 'controls']
      });
    } catch (e) {}
  };
  if (document.documentElement) observe();
  else document.addEventListener('DOMContentLoaded', () => { observe(); report(); });
  setTimeout(report, 100);
  setTimeout(report, 600);
})();
"#;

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
        assert_eq!(
            media_title("file:///C:/Videos/mon%20film.mp4"),
            "mon film.mp4"
        );
    }

    #[test]
    fn media_reports_are_bounded_and_invalid_bodies_are_ignored() {
        let state = parse_report(
            "SIMULMEDIA:{\"present\":true,\"playing\":true,\"muted\":false,\"volume\":2,\"rate\":3,\"currentTime\":12.5,\"duration\":50,\"fullscreen\":false}",
        )
        .unwrap();
        assert!(state.present && state.playing);
        assert_eq!(state.volume, 1.0);
        assert_eq!(state.rate, 1.0);
        assert_eq!(state.progress(), 0.25);
        assert_eq!(state.current_label(), "0:13");
        assert_eq!(state.duration_label(), "0:50");
        assert!(parse_report("{\"present\":true}").is_none());
        assert!(parse_report(&format!("SIMULMEDIA:{{}}{}", " ".repeat(1024))).is_none());
        assert!(parse_report("autre message").is_none());
        assert!(parse_report("SIMULMEDIA:pas-json").is_none());
    }

    #[test]
    fn bar_stays_hidden_for_a_site_media_that_never_played() {
        let idle = MediaState {
            present: true,
            duration: 50.0,
            ..MediaState::default()
        };
        assert!(!should_show(&idle, false));
        assert!(should_show(&idle, true));
        let playing = MediaState {
            playing: true,
            ..idle.clone()
        };
        assert!(should_show(&playing, false));
        let paused_after_playing = MediaState {
            played: true,
            ..idle
        };
        assert!(should_show(&paused_after_playing, false));
        let reported = parse_report(
            "SIMULMEDIA:{\"present\":true,\"playing\":false,\"played\":true,\"duration\":50}",
        )
        .unwrap();
        assert!(reported.played && should_show(&reported, false));
    }

    #[test]
    fn commands_are_closed_and_values_are_bounded() {
        assert!(command_script("toggle", 0.0).unwrap().contains("v.play()"));
        assert!(
            command_script("seek", -5.0)
                .unwrap()
                .contains("v.currentTime=0.000")
        );
        assert!(
            command_script("volume", 9.0)
                .unwrap()
                .contains("v.volume=1.000")
        );
        assert!(
            command_script("rate", 1.5)
                .unwrap()
                .contains("playbackRate=1.50")
        );
        assert!(command_script("supprimer", 0.0).is_none());
    }

    #[test]
    fn time_labels_use_short_and_long_forms() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(65.0), "1:05");
        assert_eq!(format_time(3661.0), "1:01:01");
        assert_eq!(format_time(f32::NAN), "0:00");
    }
}
