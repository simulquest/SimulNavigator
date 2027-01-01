//! Raccourcis communs à Slint et à la WebView enfant, sur le même thread Windows.

use std::{cell::RefCell, rc::Rc};

use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, SetFocus, VK_CONTROL, VK_F5, VK_F11, VK_F12, VK_HOME, VK_LEFT, VK_MENU,
            VK_OEM_COMMA, VK_RIGHT,
        },
        WindowsAndMessaging::{
            GA_ROOT, GetAncestor, MSG, WM_KEYDOWN, WM_LBUTTONDOWN, WM_SYSKEYDOWN,
        },
    },
};

use crate::BrowserWindow;
use webview2_com::{
    AcceleratorKeyPressedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    },
};
use wry::{WebView, WebViewExtWindows};

#[derive(Clone, Default)]
pub struct InputHandler(Rc<RefCell<Option<Binding>>>);

struct Binding {
    parent: HWND,
    ui: slint::Weak<BrowserWindow>,
    ai_key: Option<u16>,
    find_key: Option<u16>,
    profiles_key: Option<u16>,
    ctrl_navigation: bool,
    alt_navigation: bool,
}

impl InputHandler {
    pub fn bind(&self, parent: HWND, ui: slint::Weak<BrowserWindow>) {
        *self.0.borrow_mut() = Some(Binding {
            parent,
            ui,
            ai_key: Some(b'I' as u16),
            find_key: Some(b'F' as u16),
            profiles_key: Some(b'B' as u16),
            ctrl_navigation: true,
            alt_navigation: true,
        });
    }
    pub fn set_ai_shortcut(&self, key: Option<u16>) {
        if let Some(binding) = self.0.borrow_mut().as_mut() {
            binding.ai_key = key;
        }
    }
    pub fn set_profiles_shortcut(&self, key: Option<u16>) {
        if let Some(binding) = self.0.borrow_mut().as_mut() {
            binding.profiles_key = key;
        }
    }
    pub fn set_page_shortcuts(&self, key: Option<u16>, ctrl: bool, alt: bool) {
        if let Some(binding) = self.0.borrow_mut().as_mut() {
            binding.find_key = key;
            binding.ctrl_navigation = ctrl;
            binding.alt_navigation = alt;
        }
    }

    pub fn handle_message(&self, message: *const std::ffi::c_void) -> bool {
        let binding = self.0.borrow();
        let Some(binding) = binding.as_ref() else {
            return false;
        };
        let Binding { parent, ui, .. } = binding;
        // SAFETY: Winit fournit un MSG valide pendant le hook, sur le thread propriétaire.
        let message = unsafe { &*message.cast::<MSG>() };
        if message.message == WM_LBUTTONDOWN && message.hwnd == *parent {
            // Slint peut reprendre son focus logique alors que WebView2 conserve
            // le focus clavier natif. Le rendre au parent avant de traiter le clic.
            // SAFETY: HWND de notre fenêtre, sur son thread propriétaire.
            let _ = unsafe { SetFocus(Some(*parent)) };
            return false;
        }
        if !matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            || unsafe { GetAncestor(message.hwnd, GA_ROOT) } != *parent
        {
            return false;
        }
        // Ne pas intercepter la saisie ordinaire, les touches du site ni Ctrl+C/V.
        let control = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
        if let Some(action) = configured_action(binding, message.wParam.0 as u16, control, alt) {
            // Différer évite de réentrer dans Slint depuis la procédure de fenêtre WebView2.
            let _ = ui.upgrade_in_event_loop(move |ui| ui.invoke_action(action));
            return true;
        }
        false
    }

    pub fn bind_webview(
        &self,
        content: &WebView,
        ui: slint::Weak<BrowserWindow>,
    ) -> windows::core::Result<()> {
        // WebView2 traite les touches de son contenu en dehors du hook de messages Winit.
        let input = self.clone();
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            // SAFETY: callback COM sur le thread UI propriétaire du contrôleur.
            unsafe {
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let mut key = 0;
                args.VirtualKey(&mut key)?;
                let control = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                let action = input
                    .0
                    .borrow()
                    .as_ref()
                    .and_then(|binding| configured_action(binding, key as u16, control, alt));
                if let Some(action) = action {
                    args.SetHandled(true)?;
                    // Ne jamais changer le focus ou naviguer en réentrant dans ce callback.
                    let _ = ui.upgrade_in_event_loop(move |ui| ui.invoke_action(action));
                }
            }
            Ok(())
        }));
        let mut token = 0;
        // Le contrôleur conserve le handler ; celui-ci ne conserve qu'un handle faible Slint.
        unsafe {
            content
                .controller()
                .add_AcceleratorKeyPressed(&handler, &mut token)
        }
    }
}

fn configured_action(binding: &Binding, key: u16, control: bool, alt: bool) -> Option<i32> {
    if control && !alt {
        if binding.find_key == Some(key) {
            return Some(8);
        }
        if binding.ai_key == Some(key) {
            return Some(7);
        }
        if binding.profiles_key == Some(key) {
            return Some(13);
        }
        if binding.ctrl_navigation && key == VK_LEFT.0 {
            return Some(0);
        }
        if binding.ctrl_navigation && key == VK_RIGHT.0 {
            return Some(1);
        }
    }
    shortcut(key, control, alt).filter(|action| !matches!(action, 0 | 1) || binding.alt_navigation)
}

pub fn configured_ai_key(enabled: bool, key: &str) -> Result<Option<u16>, &'static str> {
    if !enabled {
        return Ok(None);
    }
    let key = key.trim().to_ascii_uppercase();
    let bytes = key.as_bytes();
    if bytes.len() != 1 || !bytes[0].is_ascii_uppercase() || b"LRCVAXTW".contains(&bytes[0]) {
        return Err(
            "Choisissez une lettre A–Z, sauf L, R, C, V, A, X, T et W (raccourcis réservés).",
        );
    }
    Ok(Some(bytes[0] as u16))
}

fn shortcut(key: u16, control: bool, alt: bool) -> Option<i32> {
    match key {
        key if key == VK_F11.0 => Some(11),
        key if key == VK_F12.0 => Some(6),
        key if control && key == b'L' as u16 => Some(4),
        key if control && !alt && key == b'T' as u16 => Some(9),
        key if control && !alt && key == b'W' as u16 => Some(10),
        // Accès permanent aux réglages, même si la barre est personnalisée.
        key if control && !alt && key == VK_OEM_COMMA.0 => Some(12),
        key if key == VK_F5.0 || (control && key == b'R' as u16) => Some(2),
        key if alt && key == VK_LEFT.0 => Some(0),
        key if alt && key == VK_RIGHT.0 => Some(1),
        key if alt && key == VK_HOME.0 => Some(3),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_shortcut_is_configurable_and_preserves_reserved_keys() {
        assert_eq!(configured_ai_key(true, "i").unwrap(), Some(b'I' as u16));
        assert_eq!(configured_ai_key(true, "K").unwrap(), Some(b'K' as u16));
        assert_eq!(configured_ai_key(false, "").unwrap(), None);
        for key in ["L", "R", "C", "V", "A", "X", "T", "W", "", "F12", "é"] {
            assert!(configured_ai_key(true, key).is_err());
        }
    }

    #[test]
    fn shortcuts_work_from_both_ui_and_page() {
        assert_eq!(shortcut(b'L' as u16, true, false), Some(4));
        assert_eq!(shortcut(b'R' as u16, true, false), Some(2));
        assert_eq!(shortcut(b'T' as u16, true, false), Some(9));
        assert_eq!(shortcut(b'W' as u16, true, false), Some(10));
        assert_eq!(shortcut(VK_OEM_COMMA.0, true, false), Some(12));
        assert_eq!(shortcut(VK_F5.0, false, false), Some(2));
        assert_eq!(shortcut(VK_F11.0, false, false), Some(11));
        assert_eq!(shortcut(VK_LEFT.0, false, true), Some(0));
        assert_eq!(shortcut(VK_RIGHT.0, false, true), Some(1));
        assert_eq!(shortcut(VK_HOME.0, false, true), Some(3));
    }

    #[test]
    fn profiles_shortcut_opens_session_dialog() {
        let binding = Binding {
            parent: HWND::default(),
            ui: slint::Weak::default(),
            ai_key: Some(b'I' as u16),
            find_key: Some(b'F' as u16),
            profiles_key: Some(b'B' as u16),
            ctrl_navigation: true,
            alt_navigation: true,
        };
        assert_eq!(
            configured_action(&binding, b'B' as u16, true, false),
            Some(13)
        );
        // Sans Ctrl, avec Alt, ou raccourci désactivé : aucune interception.
        assert_eq!(configured_action(&binding, b'B' as u16, false, false), None);
        assert_eq!(configured_action(&binding, b'B' as u16, true, true), None);
        let disabled = Binding {
            profiles_key: None,
            ..Binding {
                parent: HWND::default(),
                ui: slint::Weak::default(),
                ai_key: None,
                find_key: None,
                profiles_key: Some(b'B' as u16),
                ctrl_navigation: true,
                alt_navigation: true,
            }
        };
        assert_eq!(configured_action(&disabled, b'B' as u16, true, false), None);
        // La lettre B est acceptée par la validation commune des raccourcis.
        assert_eq!(configured_ai_key(true, "b").unwrap(), Some(b'B' as u16));
    }

    #[test]
    fn ordinary_input_and_clipboard_shortcuts_are_not_intercepted() {
        for key in [b'L' as u16, b'R' as u16, VK_LEFT.0, VK_RIGHT.0] {
            assert_eq!(shortcut(key, false, false), None);
        }
        for key in *b"CVXA" {
            assert_eq!(shortcut(key as u16, true, false), None);
        }
    }
}
