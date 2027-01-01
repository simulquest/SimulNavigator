//! Plein écran événementiel, suspension facultative et initialisation à la demande.
use crate::{Browser, TabRuntime};
use slint::{ComponentHandle, winit_030::WinitWindowAccessor};
use std::{cell::Cell, rc::Rc};
use webview2_com::{
    ContainsFullScreenElementChangedEventHandler, ExecuteScriptCompletedHandler,
    IsDocumentPlayingAudioChangedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_3, ICoreWebView2_8, ICoreWebView2_19, ICoreWebView2_27,
        ICoreWebView2PermissionRequestedEventArgs3,
    },
    PermissionRequestedEventHandler, ScreenCaptureStartingEventHandler, TrySuspendCompletedHandler,
    ZoomFactorChangedEventHandler,
};
use windows::core::Interface;
use wry::{WebView, WebViewExtWindows};

impl Browser {
    pub(crate) fn ensure_content(&self) -> Option<std::rc::Rc<WebView>> {
        let tab_id = self.active_tab_id()?;
        self.ensure_content_for_tab(tab_id)
    }

    pub(crate) fn ensure_content_for_tab(&self, tab_id: i32) -> Option<std::rc::Rc<WebView>> {
        if let Some(content) = self.content_for_tab(tab_id) {
            return Some(content);
        }
        let browser = self.weak_self.upgrade()?;
        let ui = self.ui.upgrade()?;
        let result = ui
            .window()
            .with_winit_window(|window| browser.initialize_for_tab(window, tab_id));
        match result {
            Some(Ok(content)) => Some(content),
            Some(Err(error)) => {
                self.report_error(format!("Initialisation WebView2 impossible : {error}"));
                None
            }
            None => {
                self.report_error("Fenêtre pas encore disponible ; réessaie la navigation.".into());
                None
            }
        }
    }

    /// Crée le moteur WebView2 sans attendre la première recherche.
    ///
    /// Le coût d'initialisation (environnement + contrôleur) se produit pendant
    /// l'affichage de l'accueil Slint, pas au moment où l'utilisateur valide.
    pub(crate) fn prewarm_web_engine(&self) {
        if self.content().is_some() {
            return;
        }
        if self.ensure_content().is_some()
            && let Some(content) = self.content()
        {
            // Le document d'accueil intégré reste masqué jusqu'à la première page.
            let _ = content.set_visible(false);
        }
    }

    /// Surveille une navigation qui ne produirait aucun événement de fin.
    pub(crate) fn start_navigation_watchdog(&self) {
        let weak = self.weak_self.clone();
        self.navigation_timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_secs(30),
            move || {
                if let Some(browser) = weak.upgrade() {
                    browser.navigation_timed_out();
                }
            },
        );
    }

    fn navigation_timed_out(&self) {
        let pending = self.pending_navigation.borrow().is_some();
        let loading = self.state.borrow().loading;
        if !pending && !loading {
            return;
        }
        self.pending_navigation.borrow_mut().take();
        if self.content_ready.get() {
            // La page est déjà peinte : seule la fin des ressources traîne.
            // Arrêter l'indicateur suffit, sans afficher une fausse erreur.
            self.state.borrow_mut().loading = false;
            self.update_ui();
            return;
        }
        // Révéler la page pour que l'utilisateur voie au moins l'erreur.
        self.content_ready.set(true);
        {
            let mut state = self.state.borrow_mut();
            state.loading = false;
            if state.error.is_none() {
                state.error = Some(
                    "La page ne répond pas (délai de 30 secondes dépassé). \
                     Vérifie l'adresse et le protocole (HTTP pour un serveur local), puis actualise."
                        .into(),
                );
            }
        }
        self.update_ui();
    }

    pub(crate) fn bind_lifecycle(
        &self,
        tab_id: Rc<Cell<i32>>,
        content: &WebView,
    ) -> windows::core::Result<()> {
        let ui = self.ui.clone();
        let weak_browser = self.weak_self.clone();
        let zoom_browser = self.weak_self.clone();
        let zoom_tab_id = tab_id.clone();
        let audio_tab_id = tab_id.clone();
        let handler =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |core, _| {
                let tab_id = tab_id.get();
                if let Some(core) = core {
                    let mut value = windows::core::BOOL::default();
                    unsafe {
                        core.ContainsFullScreenElement(&mut value)?;
                    }
                    let is_active = weak_browser
                        .upgrade()
                        .is_some_and(|browser| browser.active_tab_id() == Some(tab_id));
                    if is_active {
                        let _ = ui.upgrade_in_event_loop(move |ui| {
                            ui.invoke_web_fullscreen_changed(tab_id, value.as_bool())
                        });
                    }
                }
                Ok(())
            }));
        unsafe {
            let core = content.controller().CoreWebView2()?;
            let mut token = 0;
            core.add_ContainsFullScreenElementChanged(&handler, &mut token)?;
            // Une désactivation dans Settings ne doit pas devenir un refus
            // permanent enregistré par WebView2 dans le profil du site.
            let permission = PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args
                    && let Ok(request) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()
                {
                    request.SetSavesInProfile(false)?;
                }
                Ok(())
            }));
            core.add_PermissionRequested(&permission, &mut token)?;
            // Sous Windows, getDisplayMedia passe par un événement distinct.
            if let Ok(screen) = core.cast::<ICoreWebView2_27>() {
                let permissions = self.media_permissions.clone();
                let capture =
                    ScreenCaptureStartingEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args
                            && !permissions.display_capture()
                        {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    }));
                screen.add_ScreenCaptureStarting(&capture, &mut token)?;
            }
            if let Ok(audio) = core.cast::<ICoreWebView2_8>() {
                let ui = self.ui.clone();
                let handler =
                    IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |_, _| {
                        let tab_id = audio_tab_id.get();
                        let _ = ui.upgrade_in_event_loop(move |ui| {
                            ui.invoke_web_activity_changed(tab_id)
                        });
                        Ok(())
                    }));
                audio.add_IsDocumentPlayingAudioChanged(&handler, &mut token)?;
            }
            let zoom_handler =
                ZoomFactorChangedEventHandler::create(Box::new(move |controller, _| {
                    if let Some(controller) = controller {
                        let mut factor = 1.0f64;
                        controller.ZoomFactor(&mut factor)?;
                        if let Some(browser) = zoom_browser.upgrade() {
                            browser.on_zoom_factor_changed(zoom_tab_id.get(), factor);
                        }
                    }
                    Ok(())
                }));
            content
                .controller()
                .add_ZoomFactorChanged(&zoom_handler, &mut token)?;
        }
        Ok(())
    }

    pub(crate) fn set_web_fullscreen(&self, value: bool) {
        if self.fullscreen.replace(value) != value
            && let Some(ui) = self.ui.upgrade()
        {
            ui.window().with_winit_window(|w| {
                w.set_fullscreen(if value {
                    Some(slint::winit_030::winit::window::Fullscreen::Borderless(
                        None,
                    ))
                } else {
                    None
                })
            });
        }
        self.sync_toolbar_monitor();
    }

    pub(crate) fn sync_toolbar_monitor(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let hide = if self.fullscreen.get() {
            ui.get_hide_on_videos()
        } else {
            ui.get_hide_on_sites() && !ui.get_is_home()
        };
        let monitor =
            hide && ui.get_active_tab() == 0 && !self.minimized.get() && self.content().is_some();
        if !monitor {
            self.fullscreen_timer.stop();
            if !ui.get_toolbar_visible() {
                ui.set_toolbar_visible(true);
                self.layout_content();
            }
        } else {
            if let Some(hwnd) = self.window_handle() {
                self.update_fullscreen(hwnd);
            }
            if !self.fullscreen_timer.running() {
                let weak = self.weak_self.clone();
                self.fullscreen_timer.start(
                    slint::TimerMode::Repeated,
                    std::time::Duration::from_millis(120),
                    move || {
                        if let Some(browser) = weak.upgrade()
                            && let Some(hwnd) = browser.window_handle()
                        {
                            browser.update_fullscreen(hwnd);
                        }
                    },
                );
            }
        }
    }

    fn should_suspend(&self, runtime: &TabRuntime) -> bool {
        if !self.preferences.borrow().suspend_hidden_pages
            || runtime.visible.get()
            || self.downloads.has_active()
        {
            return false;
        }
        let tab_id = runtime.id.get();
        let is_active = self.active_tab_id() == Some(tab_id);
        let loading = if is_active {
            self.state.borrow().loading
        } else {
            runtime.state.borrow().loading
        };
        if loading {
            return false;
        }
        let pending = if is_active {
            self.pending_navigation.borrow().is_some()
        } else {
            runtime.pending.borrow().is_some()
        };
        !pending
    }

    pub(crate) fn resume_web(&self) {
        if let Some(runtime) = self.active_tab_id().and_then(|id| self.runtime_for(id)) {
            runtime.resume();
        }
    }

    pub(crate) fn sync_web_visibility(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        // Afficher dès que le document commence à peindre, même si des ressources
        // (ou la fin de la navigation) tardent : sinon l'écran reste vide.
        let visible = !self.minimized.get()
            && ui.get_active_tab() == 0
            && !ui.get_category_dialog_open()
            && !ui.get_update_dialog_open()
            && !ui.get_profile_dialog_open()
            && !state.url.is_empty()
            && (!state.loading || self.content_ready.get())
            && self.pending_navigation.borrow().is_none();
        drop(state);
        if self.contents.borrow().is_empty() {
            return;
        }
        let active_id = self.active_tab_id();
        let runtimes: Vec<_> = self.contents.borrow().values().cloned().collect();
        for runtime in runtimes {
            let runtime_id = runtime.id.get();
            let show = visible && Some(runtime_id) == active_id;
            if runtime.visible.get() != show {
                if let Err(error) = runtime.webview.set_visible(show) {
                    eprintln!("Visibilité de l'onglet {runtime_id} : {error}");
                    continue;
                }
                runtime.visible.set(show);
            }
            if !self.should_suspend(&runtime) {
                runtime.resume();
            } else if !runtime.suspended.get() && !runtime.idle_timer.running() {
                let weak = self.weak_self.clone();
                let target = Rc::downgrade(&runtime);
                runtime.idle_timer.start(
                    slint::TimerMode::SingleShot,
                    std::time::Duration::from_secs(10),
                    move || {
                        if let (Some(browser), Some(runtime)) = (weak.upgrade(), target.upgrade())
                            && browser.should_suspend(&runtime)
                        {
                            browser.check_media_before_suspend(&runtime);
                        }
                    },
                );
            }
        }
    }

    pub(crate) fn web_activity_changed(&self, id: i32) {
        if let Some(runtime) = self.runtime_for(id) {
            runtime.resume();
        }
        self.sync_web_visibility();
    }

    fn check_media_before_suspend(&self, runtime: &Rc<TabRuntime>) {
        let weak = self.weak_self.clone();
        let target = Rc::downgrade(runtime);
        let tab_id = runtime.id.get();
        let navigation = self.tab_navigation(tab_id);
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |status, json| {
            if status.is_ok()
                && json == "false"
                && let (Some(browser), Some(runtime)) = (weak.upgrade(), target.upgrade())
                && browser.tab_navigation(tab_id) == navigation
                && browser.should_suspend(&runtime)
            {
                runtime.suspend();
            }
            Ok(())
        }));
        let script = windows::core::w!(
            "!!document.querySelector('iframe,frame') || [...document.querySelectorAll('audio,video')].some(e => !e.paused && !e.ended)"
        );
        unsafe {
            if let Ok(core) = runtime.webview.controller().CoreWebView2() {
                let _ = core.ExecuteScript(script, &handler);
            }
        }
    }
}

impl TabRuntime {
    /// Réattache la WebView à un autre onglet (onglets non persistants) : la
    /// page précédente est abandonnée, les gestionnaires suivent le nouvel onglet.
    pub(crate) fn rebind(&self, tab_id: i32) {
        self.id.set(tab_id);
        self.idle_timer.stop();
        self.resume();
        *self.state.borrow_mut() = crate::BrowserState::default();
        *self.navigation.borrow_mut() = None;
        self.retired.borrow_mut().clear();
        *self.pending.borrow_mut() = None;
        self.content_ready.set(false);
        self.local_fallback.set(false);
        self.markdown_rendered.set(false);
        self.download_started.set(None);
    }

    fn resume(&self) {
        if !self.suspended.replace(false) {
            if self.idle_timer.running() {
                self.idle_timer.stop();
            }
            return;
        }
        self.idle_timer.stop();
        unsafe {
            if let Ok(core) = self.webview.controller().CoreWebView2() {
                if let Ok(memory) = core.cast::<ICoreWebView2_19>() {
                    let _ = memory
                        .SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
                }
                if let Ok(suspend) = core.cast::<ICoreWebView2_3>() {
                    let _ = suspend.Resume();
                }
            }
        }
    }

    fn suspend(self: &Rc<Self>) {
        if self.suspended.get() {
            return;
        }
        let target = Rc::downgrade(self);
        let handler = TrySuspendCompletedHandler::create(Box::new(move |status, success| {
            if let Some(runtime) = target.upgrade()
                && (status.is_err()
                    || !success
                    || runtime.visible.get()
                    || !runtime.suspended.get())
            {
                runtime.suspended.set(true);
                runtime.resume();
            }
            Ok(())
        }));
        unsafe {
            let Ok(core) = self.webview.controller().CoreWebView2() else {
                return;
            };
            let Ok(suspend) = core.cast::<ICoreWebView2_3>() else {
                return;
            };
            let Ok(audio) = core.cast::<ICoreWebView2_8>() else {
                return;
            };
            let mut playing = windows::core::BOOL::default();
            if audio.IsDocumentPlayingAudio(&mut playing).is_err() || playing.as_bool() {
                return;
            }
            if let Ok(memory) = core.cast::<ICoreWebView2_19>() {
                let _ =
                    memory.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
            self.suspended.set(true);
            if suspend.TrySuspend(&handler).is_err() {
                self.resume();
            }
        }
    }
}
