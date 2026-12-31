//! Chargement à la demande, conservation facultative des pages et aperçus.

use std::{cell::Cell, rc::Rc};

use slint::{ComponentHandle, Model, winit_030::WinitWindowAccessor};
use webview2_com::{
    CapturePreviewCompletedHandler, ContentLoadingEventHandler, DocumentTitleChangedEventHandler,
    FaviconChangedEventHandler, GetFaviconCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, ICoreWebView2_15,
    },
    NavigationCompletedEventHandler, NavigationStartingEventHandler, take_pwstr,
};
use windows::{
    Win32::{
        System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET},
        UI::Shell::SHCreateMemStream,
    },
    core::{Interface, PWSTR},
};
use wry::{WebView, WebViewExtWindows};

use crate::{
    Browser, BrowserState, BrowserWindow, HOME_HTML, TabRuntime, TabTreeRow, media, search, tabs,
    updater, whats_new,
};

impl Browser {
    pub fn bind_tabs(self: &Rc<Self>, ui: &BrowserWindow) {
        // Dialogue de catégorie pleine fenêtre : masquer la WebView2 tant qu'il
        // est ouvert, sinon elle recouvrirait le voile et le dialogue centrés.
        let weak = Rc::downgrade(self);
        ui.on_category_dialog_changed(move |_| {
            if let Some(browser) = weak.upgrade() {
                browser.sync_web_visibility();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_new_browser_tab(move || {
            if let Some(browser) = weak.upgrade() {
                browser.new_browser_tab();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_add_browser_tab(move |address| {
            if let Some(browser) = weak.upgrade() {
                match search::resolve_target(&address, crate::engine_at_index(ui_engine(&browser)))
                {
                    Ok(Some(url)) => browser.open_background_tab(&url, ""),
                    Ok(None) => {}
                    Err(error) => browser.tabs_error(error),
                }
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_open_background_tab(move |url, title| {
            if let Some(browser) = weak.upgrade() {
                browser.open_background_tab(&url, &title);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_activate_browser_tab(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.hide_tab_preview();
                browser.hide_category_actions();
                let changed = browser.tabs.borrow_mut().select(id);
                if changed {
                    browser.load_active_tab();
                }
                browser.select_tab(0);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_toggle_browser_tab_persistent(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.toggle_tab_persistent(id);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_close_browser_tab(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.hide_category_actions();
                browser.close_browser_tab(id);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_toggle_tab_group(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.hide_category_actions();
                browser.tabs.borrow_mut().toggle_group(id);
                browser.save_tabs();
                browser.refresh_tabs();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_save_tab_group(move |id, name| {
            if let Some(browser) = weak.upgrade() {
                browser.hide_category_actions();
                let result = if id < 0 {
                    browser.tabs.borrow_mut().create_group(&name)
                } else {
                    browser.tabs.borrow_mut().rename_group(id, &name)
                };
                if let Err(error) = result {
                    browser.tabs_error(error);
                    return;
                }
                browser.save_tabs();
                browser.refresh_tabs();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_delete_tab_group(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.hide_category_actions();
                browser.delete_group_by_id(id);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_move_tab_to_group(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.tabs.borrow_mut().move_active(id);
                browser.save_tabs();
                browser.refresh_tabs();
            }
        });
        // Glisser-deposer d'un onglet sur l'en-tete d'une categorie : les
        // donnees recues sont la chaine bornee du DragArea, a revalider ici.
        let weak = Rc::downgrade(self);
        ui.on_drop_browser_tab(move |data, group_id| {
            if let Some(browser) = weak.upgrade()
                && let Ok(tab_id) = data.trim().parse::<i32>()
                && browser.tabs.borrow().tab_by_id(tab_id).is_some()
            {
                browser.hide_tab_preview();
                browser.hide_category_actions();
                browser.tabs.borrow_mut().move_tab(tab_id, group_id);
                browser.save_tabs();
                browser.refresh_tabs();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_tabs_layout_changed(move || {
            if let Some(browser) = weak.upgrade() {
                browser.layout_content();
                browser.reposition_tab_preview();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_tabs_page_changed(move || {
            if let Some(browser) = weak.upgrade() {
                browser.update_ui();
                browser.refresh_tabs();
                browser.save_tabs();
            }
        });
        self.refresh_tabs();
    }

    pub fn tabs_error(&self, error: &str) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_tabs_status(error.into());
        }
    }

    pub fn invalidate_tab_preview(&self, tab_id: i32) {
        self.preview_images.borrow_mut().remove(&tab_id);
        self.preview_stamps.borrow_mut().remove(&tab_id);
        if self.preview_tab.get() == tab_id {
            self.hide_tab_preview();
        }
    }

    pub fn save_tabs(&self) {
        if let Some(path) = &self.tabs_path
            && let Err(error) = self
                .save_writer
                .borrow()
                .sender()
                .save(path, self.tabs.borrow().snapshot())
        {
            self.tabs_error(&format!("Sauvegarde des onglets impossible : {error}"));
        }
    }

    pub fn refresh_tabs(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let tabs = self.tabs.borrow();
        let default_persistent = self.preferences.borrow().persistent_tabs;
        let mut rows = Vec::new();
        let ungrouped = (!tabs.ungrouped_hidden)
            .then(|| (0, tabs.ungrouped_name.as_str(), tabs.ungrouped_collapsed));
        let mut has_category = false;
        for (id, name, collapsed) in ungrouped.into_iter().chain(
            tabs.groups
                .iter()
                .map(|group| (group.id, group.name.as_str(), group.collapsed)),
        ) {
            let count = tabs.tabs.iter().filter(|tab| tab.group_id == id).count();
            rows.push(TabTreeRow {
                id,
                title: name.into(),
                category: true,
                collapsed,
                count: count as i32,
                selected: false,
                separator: has_category,
                persistent: false,
            });
            has_category = true;
            if !collapsed {
                rows.extend(
                    tabs.tabs
                        .iter()
                        .filter(|tab| tab.group_id == id)
                        .map(|tab| TabTreeRow {
                            id: tab.id,
                            title: tab.title.as_str().into(),
                            category: false,
                            collapsed: false,
                            count: 0,
                            selected: tabs.active_id() == Some(tab.id),
                            separator: false,
                            persistent: tab.persistent.unwrap_or(default_persistent),
                        }),
                );
            }
        }
        let count = rows.len();
        for (index, row) in rows.into_iter().enumerate() {
            if index < self.tabs_model.row_count() {
                if self.tabs_model.row_data(index).as_ref() != Some(&row) {
                    self.tabs_model.set_row_data(index, row);
                }
            } else {
                self.tabs_model.push(row);
            }
        }
        while self.tabs_model.row_count() > count {
            self.tabs_model.remove(count);
        }
        ui.set_browser_tab_count(tabs.tabs.len() as i32);
        ui.set_active_browser_tab_name(
            tabs.active()
                .map(|tab| tab.title.as_str())
                .unwrap_or("")
                .into(),
        );
        drop(tabs);
        self.sync_extensions_snapshot();
    }

    /// Bascule la persistance de cet onglet uniquement : en veille, son adresse
    /// reste enregistrée mais sa WebView est libérée (immédiatement si l'onglet
    /// est inactif, au prochain changement d'onglet s'il est affiché).
    pub fn toggle_tab_persistent(&self, id: i32) {
        let default_persistent = self.preferences.borrow().persistent_tabs;
        let Some(current) = self
            .tabs
            .borrow()
            .tab_by_id(id)
            .map(|tab| tab.persistent.unwrap_or(default_persistent))
        else {
            return;
        };
        let next = !current;
        if !self.tabs.borrow_mut().set_tab_persistent(id, next) {
            return;
        }
        let active = self.active_tab_id() == Some(id);
        if next {
            self.tabs_error(
                "Onglet maintenu en mémoire : la page ne sera pas rechargée au changement d'onglet.",
            );
        } else {
            self.invalidate_tab_preview(id);
            if !active {
                self.dispose_tab_webview(id);
            }
            self.tabs_error(if active {
                "Onglet mis en veille : adresse conservée ; la page sera déchargée au prochain changement d'onglet."
            } else {
                "Onglet mis en veille : adresse conservée, page déchargée."
            });
        }
        self.save_tabs();
        self.refresh_tabs();
    }

    pub fn open_background_tab(&self, url: &str, title: &str) {
        let group = {
            let tabs = self.tabs.borrow();
            tabs.active()
                .map(|tab| tab.group_id)
                .unwrap_or_else(|| tabs.default_group_id())
        };
        let result = self.tabs.borrow_mut().add(url, title, group);
        if let Err(error) = result {
            self.tabs_error(error);
            return;
        }
        self.save_tabs();
        self.refresh_tabs();
    }

    /// Ouvre une adresse dans un nouvel onglet actif (dépôt externe sur la
    /// section des onglets). Contrairement à l'ouverture en arrière-plan, la
    /// page déposée est immédiatement chargée.
    pub fn open_foreground_tab(&self, url: &str, title: &str) {
        let group = {
            let tabs = self.tabs.borrow();
            tabs.active()
                .map(|tab| tab.group_id)
                .unwrap_or_else(|| tabs.default_group_id())
        };
        let result = self.tabs.borrow_mut().add(url, title, group);
        match result {
            Ok(id) => {
                self.tabs.borrow_mut().select(id);
                self.tabs.borrow_mut().move_active(group);
                self.hide_tab_preview();
                self.hide_category_actions();
                self.load_active_tab();
                self.select_tab(0);
                self.save_tabs();
                self.refresh_tabs();
            }
            Err(error) => self.tabs_error(error),
        }
    }

    fn ensure_whats_new_page(&self) {
        if self.whats_new_page.borrow().is_some() {
            return;
        }
        let release = whats_new::ReleaseNotes::builtin(updater::current_version());
        *self.whats_new_page.borrow_mut() = Some(whats_new::Page::from_notes(&release));
    }

    fn embedded_html(&self, url: &str) -> Option<String> {
        if url.is_empty() {
            return Some(HOME_HTML.to_owned());
        }
        if url == whats_new::PAGE_URL {
            self.ensure_whats_new_page();
            return self
                .whats_new_page
                .borrow()
                .as_ref()
                .map(|page| page.html.clone());
        }
        None
    }

    /// Traduit l'URI rapportée par WebView2 pour un document interne
    /// (`load_html`) vers l'adresse logique de l'onglet. `about:blank` est
    /// ambigu : on se fie à la navigation attendue ou à l'URL courante.
    pub(crate) fn resolve_embedded_url(&self, uri: &str, tab_id: i32) -> String {
        let pending_url = self.tab_pending(tab_id).map(|(_, url)| url);
        let current_url = self.tab_state_snapshot(tab_id).url;
        let expected_whats_new = pending_url.as_deref() == Some(whats_new::PAGE_URL)
            || (pending_url.is_none() && current_url == whats_new::PAGE_URL);
        if expected_whats_new && (uri == "about:blank" || uri.starts_with("data:text/html")) {
            return whats_new::PAGE_URL.to_string();
        }
        if self
            .whats_new_page
            .borrow()
            .as_ref()
            .is_some_and(|page| page.matches_document(uri))
        {
            return whats_new::PAGE_URL.to_string();
        }
        if crate::is_embedded_page(uri, HOME_HTML) {
            return String::new();
        }
        uri.to_string()
    }

    /// Ouvre (ou réactive) l'onglet « Nouveautés » de la version courante.
    pub fn open_whats_new_tab(&self) {
        self.ensure_whats_new_page();
        let existing = self
            .tabs
            .borrow()
            .tabs
            .iter()
            .find(|tab| tab.url == whats_new::PAGE_URL)
            .map(|tab| (tab.id, tab.group_id));
        if let Some((id, group)) = existing {
            self.hide_tab_preview();
            self.hide_category_actions();
            self.tabs.borrow_mut().select(id);
            // Réafficher la catégorie si elle était repliée, sans déplacer l'onglet.
            self.tabs.borrow_mut().move_active(group);
            // Recharger même si l'onglet est déjà actif : le document interne
            // reflète ainsi toujours les notes de la version courante.
            self.load_active_tab_forced();
            self.select_tab(0);
            self.save_tabs();
            self.refresh_tabs();
            return;
        }
        let title = self
            .whats_new_page
            .borrow()
            .as_ref()
            .map(|page| page.title().to_string())
            .unwrap_or_else(|| whats_new::PAGE_TITLE.to_string());
        self.open_foreground_tab(whats_new::PAGE_URL, &title);
    }

    pub fn new_browser_tab(&self) {
        let group = {
            let tabs = self.tabs.borrow();
            tabs.active()
                .map(|tab| tab.group_id)
                .unwrap_or_else(|| tabs.default_group_id())
        };
        let result = self.tabs.borrow_mut().add("", "", group);
        match result {
            Ok(id) => {
                self.tabs.borrow_mut().select(id);
                self.tabs.borrow_mut().move_active(group);
                self.load_active_tab();
                self.action(4);
                self.save_tabs();
            }
            Err(error) => self.tabs_error(error),
        }
    }

    pub fn reset_page_context(&self) {
        if self.fullscreen.get() {
            self.set_web_fullscreen(false);
        }
        self.reset_credentials_page();
        let _ = self.credentials_window.hide();
        self.page_generation
            .set(self.page_generation.get().wrapping_add(1));
        self.summary_serial
            .set(self.summary_serial.get().wrapping_add(1));
        let was_extracting = self.summary_pending.replace(false);
        self.messages.borrow_mut().clear();
        if let Some(ui) = self.ui.upgrade() {
            if was_extracting {
                ui.set_ai_busy(false);
            }
            ui.set_ai_transcript("".into());
            ui.set_ai_status("Nouvelle page : contexte réinitialisé.".into());
        }
        self.assistant.set_prompt("".into());
    }

    pub fn load_active_tab(&self) {
        self.load_active_tab_inner(false);
    }

    /// Ferme un onglet. Si l'onglet actif est fermé en veille, sa WebView est
    /// réutilisée pour l'onglet suivant avant tout nettoyage.
    pub(crate) fn close_browser_tab(&self, id: i32) {
        self.invalidate_tab_preview(id);
        let closed_persistent = self.tab_persistent(id);
        let active_closed = self.tabs.borrow_mut().close(id);
        let has_next = self.tabs.borrow().active_id().is_some();
        if active_closed && !closed_persistent && has_next {
            self.load_active_tab();
            // Sans effet si la WebView a été réutilisée ; nettoie sinon.
            self.dispose_tab_webview(id);
        } else {
            self.dispose_tab_webview(id);
            if active_closed {
                self.load_active_tab();
            }
        }
        self.save_tabs();
        self.refresh_tabs();
    }

    pub fn load_active_tab_forced(&self) {
        self.load_active_tab_inner(true);
    }

    fn load_active_tab_inner(&self, force_reload: bool) {
        let target = self
            .tabs
            .borrow()
            .active()
            .map(|tab| (tab.id, tab.url.clone(), tab.title.clone()));
        let Some((id, url, title)) = target else {
            return;
        };
        let persistent = self.tab_persistent(id);
        let previous_id = self.loaded_tab_id.get();
        self.navigation_timer.stop();
        self.hide_tab_preview();
        self.hide_category_actions();
        if previous_id != Some(id) {
            if let Some(previous) = previous_id {
                self.snapshot_active_tab(previous);
                if let Some(runtime) = self.runtime_for(previous) {
                    if runtime.visible.replace(false) {
                        let _ = runtime.webview.set_visible(false);
                    }
                    if self.fullscreen.get() {
                        let _ = runtime.webview.evaluate_script(
                            "if(document.fullscreenElement) document.exitFullscreen()",
                        );
                    }
                }
                if !self.tab_persistent(previous) {
                    // Onglet en veille : réutiliser sa WebView pour le nouvel onglet
                    // au lieu de la détruire et d'en recréer une.
                    self.reuse_webview_for_tab(previous, id);
                }
            }
            self.evict_inactive_non_persistent_webviews();
            self.navigation.take();
            self.pending_navigation.borrow_mut().take();
            self.loaded_tab_id.set(Some(id));
            self.restore_tab_snapshot(id);
        }
        self.reset_page_context();
        self.resume_web();
        if persistent
            && !force_reload
            && self.runtime_for(id).is_some()
            && self.state.borrow().url == url
        {
            // Onglet persistant : la page, son défilement et son état média
            // restent en mémoire ; on change uniquement la WebView visible.
            if self.state.borrow().loading {
                self.start_navigation_watchdog();
            }
            self.hide_suggestions();
            if let Some(ui) = self.ui.upgrade() {
                ui.invoke_dismiss_address();
                ui.set_address(url.as_str().into());
            }
            self.update_ui();
            self.refresh_home();
            self.refresh_tabs();
            self.layout_content();
            return;
        }
        self.content_ready.set(false);
        self.local_fallback.set(false);
        self.markdown_rendered.set(false);
        self.invalidate_tab_preview(id);
        if let Some((navigation_id, _)) = self.navigation.take()
            && let Some(runtime) = self.runtime_for(id)
        {
            let mut retired = runtime.retired.borrow_mut();
            retired.push_back(navigation_id);
            if retired.len() > 100 {
                retired.pop_front();
            }
        }
        *self.pending_navigation.borrow_mut() = Some((id, url.clone()));
        *self.state.borrow_mut() = BrowserState {
            url: url.clone(),
            title,
            loading: !url.is_empty(),
            error: None,
        };
        self.save_tabs();
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_dismiss_address();
            ui.set_address(url.as_str().into());
        }
        if url.is_empty() && self.content().is_none() {
            self.pending_navigation.borrow_mut().take();
            self.update_ui();
            self.refresh_home();
            self.refresh_tabs();
            return;
        }
        let Some(content) = self.ensure_content() else {
            self.pending_navigation.borrow_mut().take();
            self.update_ui();
            self.refresh_home();
            self.refresh_tabs();
            return;
        };
        // Script cosmétique document-start à enregistrer avant la création du document.
        if !url.is_empty() {
            self.adblock.prime_for_url_blocking(&content, &url);
        }
        // Ne jamais laisser l'ancien site au-dessus du nouvel onglet pendant la navigation.
        self.sync_web_visibility();
        let result = if let Some(html) = self.embedded_html(&url) {
            content.load_html(&html)
        } else {
            content.load_url(&url)
        };
        if let Err(error) = result {
            self.pending_navigation.borrow_mut().take();
            self.content_ready.set(true);
            self.report_error(error.to_string());
        } else if !url.is_empty() {
            self.start_navigation_watchdog();
        }
        self.update_ui();
        self.refresh_home();
        self.refresh_tabs();
        self.layout_content();
    }

    pub fn navigate_active(&self, url: &str) {
        if self.tabs.borrow().active_id().is_none() {
            let result = self.tabs.borrow_mut().add("", "", 0);
            match result {
                Ok(id) => {
                    self.tabs.borrow_mut().select(id);
                }
                Err(error) => {
                    self.tabs_error(error);
                    return;
                }
            }
        }
        self.tabs.borrow_mut().navigate(url);
        self.load_active_tab_forced();
    }

    /// Bascule le fichier Markdown courant entre texte brut et rendu HTML.
    /// Le remplacement se fait dans la page, sans changer d'URL ni d'historique.
    pub fn toggle_markdown(&self) {
        let url = self.state.borrow().url.clone();
        if !crate::markdown::is_markdown_url(&url) {
            return;
        }
        {
            let state = self.state.borrow();
            if state.loading || state.error.is_some() {
                return;
            }
        }
        let Some(content) = self.content() else {
            return;
        };
        let source = match crate::markdown::read_markdown(&url) {
            Ok(source) => source,
            Err(error) => {
                self.report_error(error);
                return;
            }
        };
        let title = {
            let state = self.state.borrow();
            if state.title.trim().is_empty() {
                "Markdown".to_string()
            } else {
                state.title.clone()
            }
        };
        let rendered = !self.markdown_rendered.get();
        let document = if rendered {
            crate::markdown::render_document(&source, &title)
        } else {
            crate::markdown::source_document(&source, &title)
        };
        if let Err(error) = content.evaluate_script(&crate::markdown::display_script(&document)) {
            self.report_error(format!("Affichage Markdown impossible : {error}"));
            return;
        }
        self.markdown_rendered.set(rendered);
        self.update_ui();
    }

    pub fn layout_content(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        // Seule la WebView de l'onglet actif est positionnée ici : les onglets
        // cachés reçoivent leur géométrie au moment où ils deviennent actifs.
        let active = self.active_tab_id();
        let runtimes: Vec<Rc<TabRuntime>> = self
            .contents
            .borrow()
            .values()
            .filter(|runtime| Some(runtime.id.get()) == active)
            .cloned()
            .collect();
        if runtimes.is_empty() {
            return;
        }
        ui.window().with_winit_window(|window| {
            let bounds = crate::content_bounds_with_sidebar_top_and_bottom(
                window.inner_size(),
                window.scale_factor(),
                ui.get_toolbar_visible(),
                ui.get_toolbar_height() as f64,
                ui.get_sidebar_width() as f64,
            );
            let key = match (bounds.position, bounds.size) {
                (wry::dpi::Position::Physical(position), wry::dpi::Size::Physical(size)) => {
                    (position.x, position.y, size.width, size.height)
                }
                _ => return,
            };
            for runtime in &runtimes {
                if runtime.bounds.get() == Some(key) {
                    continue;
                }
                if let Err(error) = runtime.webview.set_bounds(bounds) {
                    self.report_error(error.to_string());
                    break;
                }
                runtime.bounds.set(Some(key));
            }
        });
        self.reposition_zoom_indicator();
    }

    pub(crate) fn schedule_tab_preview_capture(&self, tab_id: i32) {
        if self.content_for_tab(tab_id).is_none() || self.tab_state_snapshot(tab_id).url.is_empty()
        {
            return;
        }
        let now = std::time::Instant::now();
        {
            let mut stamps = self.preview_stamps.borrow_mut();
            if stamps.get(&tab_id).is_some_and(|stamp| {
                now.duration_since(*stamp) < std::time::Duration::from_millis(700)
            }) {
                return;
            }
            stamps.insert(tab_id, now);
        }
        let weak = self.weak_self.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(350), move || {
            if let Some(browser) = weak.upgrade()
                && browser.preview_stamps.borrow().get(&tab_id) == Some(&now)
            {
                browser.capture_tab_preview(tab_id, now);
            }
        });
    }

    fn capture_tab_preview(&self, tab_id: i32, stamp: std::time::Instant) {
        let Some(content) = self.content_for_tab(tab_id) else {
            return;
        };
        // SAFETY: flux mémoire vide créé sur le thread UI, transmis à WebView2.
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
            return;
        };
        let browser = self.weak_self.clone();
        let handler_stream = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(
            move |result: windows::core::Result<()>| {
                if result.is_ok()
                    && let Some(browser) = browser.upgrade()
                    && browser.preview_stamps.borrow().get(&tab_id) == Some(&stamp)
                {
                    browser.finish_tab_preview_capture(tab_id, &handler_stream);
                }
                Ok(())
            },
        ));
        let core = unsafe { content.controller().CoreWebView2() };
        if let Ok(core) = core {
            // SAFETY: stream et handler appartiennent au thread UI du contrôleur.
            let _ = unsafe {
                core.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &handler,
                )
            };
        }
    }

    fn finish_tab_preview_capture(&self, tab_id: i32, stream: &IStream) {
        let mut stat = STATSTG::default();
        // SAFETY: STATSTG fourni par l'appelant reste valide pendant l'appel COM.
        if unsafe { stream.Stat(&mut stat, STATFLAG_NONAME) }.is_err() {
            return;
        }
        if stat.cbSize == 0 || stat.cbSize > 16 * 1024 * 1024 {
            return;
        }
        let size = stat.cbSize as u32;
        // SAFETY: retour au début du flux mémoire créé pour cette capture.
        if unsafe { stream.Seek(0, STREAM_SEEK_SET, None) }.is_err() {
            return;
        }
        let mut bytes = vec![0u8; size as usize];
        let mut read = 0u32;
        // SAFETY: tampon de `size` octets, inférieur à la taille déclarée du flux.
        let result = unsafe {
            stream.Read(
                bytes.as_mut_ptr().cast::<std::ffi::c_void>(),
                size,
                Some(&mut read),
            )
        };
        if result.is_err() || read != size {
            return;
        }
        // Les captures restent en mémoire. 200 onglets × 300 × 150 × 3 octets au maximum.
        let Ok(decoded) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        else {
            return;
        };
        let thumb = decoded.thumbnail(300, 150).into_rgb8();
        let image = slint::Image::from_rgb8(slint::SharedPixelBuffer::clone_from_slice(
            thumb.as_raw(),
            thumb.width(),
            thumb.height(),
        ));
        self.preview_images
            .borrow_mut()
            .insert(tab_id, image.clone());
        if self.preview_tab.get() == tab_id && self.preview_window.window().is_visible() {
            self.preview_window.set_preview_image(image);
            self.preview_window.set_preview_available(true);
        }
    }

    pub fn bind_tab_navigation(
        self: &Rc<Self>,
        tab_id: Rc<Cell<i32>>,
        content: &WebView,
    ) -> windows::core::Result<()> {
        let owner = crate::adblock::Adblock::owner_of(content);
        let started_tab = tab_id.clone();
        let loading_tab = tab_id.clone();
        let completed_tab = tab_id.clone();
        let weak = Rc::downgrade(self);
        let started = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let (Some(browser), Some(args)) = (weak.upgrade(), args) else {
                return Ok(());
            };
            let tab_id = started_tab.get();
            // Une nouvelle navigation remplace l'éventuel téléchargement
            // précédent : le drapeau sera reposé par DownloadStarting si cette
            // navigation aboutit elle-même à un téléchargement.
            if let Some(runtime) = browser.runtime_for(tab_id) {
                runtime.download_started.set(None);
            }
            let mut navigation_id = 0;
            let mut uri = PWSTR::null();
            // SAFETY: arguments COM sur le thread UI du moteur.
            unsafe {
                args.NavigationId(&mut navigation_id)?;
                args.Uri(&mut uri)?;
            }
            let uri = take_pwstr(uri);
            let url = browser.resolve_embedded_url(&uri, tab_id);
            let active = browser.tabs.borrow().active_id();
            let pending = browser.tab_pending(tab_id);
            let stale_tab = pending.as_ref().is_some_and(|(id, _)| *id != tab_id);
            if (!url.is_empty() && !search::is_allowed_navigation(&url))
                || browser.runtime_for(tab_id).is_none_or(|runtime| {
                    crate::adblock::Adblock::owner_of(&runtime.webview) != owner
                        || runtime.retired.borrow().contains(&navigation_id)
                })
                || active.is_none()
                || stale_tab
                || browser.tabs.borrow().tab_by_id(tab_id).is_none()
            {
                unsafe {
                    args.SetCancel(true)?;
                }
                return Ok(());
            }
            let id = tab_id;
            let same_navigation = browser.tab_navigation(id) == Some((navigation_id, id));
            let was_pending = browser.tab_pending(id).is_some();
            if browser
                .adblock
                .navigation_should_block(&url, was_pending || same_navigation, owner)
            {
                unsafe {
                    args.SetCancel(true)?;
                }
                return Ok(());
            }
            browser.invalidate_tab_preview(id);
            if was_pending {
                browser.set_tab_pending(id, None);
            }
            if !was_pending && !same_navigation {
                if active == Some(id) {
                    browser.reset_page_context();
                }
                browser.tabs.borrow_mut().navigate_tab(id, &url);
            }
            browser.set_tab_navigation(id, Some((navigation_id, id)));
            browser.set_tab_markdown_rendered(id, false);
            browser.adblock.note_navigation(&url, owner);
            if let Some(content) = browser.content_for_tab(id) {
                browser.adblock.prime_for_url(&content, &url);
            }
            let title = browser
                .tabs
                .borrow()
                .tab_by_id(id)
                .map(|tab| tab.title.clone())
                .unwrap_or_default();
            browser.tabs.borrow_mut().commit_tab(id, &url, &title);
            browser.set_tab_state(
                id,
                BrowserState {
                    url,
                    title,
                    loading: true,
                    error: None,
                },
            );
            if active == Some(id) {
                browser.start_navigation_watchdog();
                let _ = browser
                    .ui
                    .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
            } else {
                browser.refresh_tabs();
            }
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let content_loading = ContentLoadingEventHandler::create(Box::new(move |_, args| {
            let (Some(browser), Some(args)) = (weak.upgrade(), args) else {
                return Ok(());
            };
            let tab_id = loading_tab.get();
            let mut navigation_id = 0;
            unsafe {
                args.NavigationId(&mut navigation_id)?;
            }
            if browser.adblock_owner_for_tab(tab_id) != owner
                || browser.tab_navigation(tab_id) != Some((navigation_id, tab_id))
            {
                return Ok(());
            }
            // Le document commence à peindre : révéler la page sans attendre les
            // dernières ressources, même si le chargement complet traîne.
            browser.set_tab_ready(tab_id, true);
            // L'événement est reçu sur le thread UI : pas de renvoi dans la boucle.
            browser.sync_web_visibility();
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let completed = NavigationCompletedEventHandler::create(Box::new(move |core, args| {
            let (Some(browser), Some(core), Some(args)) = (weak.upgrade(), core, args) else {
                return Ok(());
            };
            let tab_id = completed_tab.get();
            let mut navigation_id = 0;
            let mut success = windows::core::BOOL::default();
            unsafe {
                args.NavigationId(&mut navigation_id)?;
                args.IsSuccess(&mut success)?;
            }
            if browser.adblock_owner_for_tab(tab_id) != owner
                || browser.tab_navigation(tab_id) != Some((navigation_id, tab_id))
                || browser.tab_pending(tab_id).is_some()
            {
                return Ok(());
            }
            let is_active = browser.active_tab_id() == Some(tab_id);
            if is_active {
                browser.navigation_timer.stop();
            }
            let mut uri = PWSTR::null();
            let mut title = PWSTR::null();
            unsafe {
                core.Source(&mut uri)?;
                core.DocumentTitle(&mut title)?;
            }
            let uri = take_pwstr(uri);
            let title = take_pwstr(title);
            let url = browser.resolve_embedded_url(&uri, tab_id);
            let mut fallback = None;
            let mut state = browser.tab_state_snapshot(tab_id);
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
            if !success.as_bool() {
                unsafe {
                    args.WebErrorStatus(&mut status)?;
                }
            }
            // Pour un média local, Chromium peut interrompre la requête initiale
            // quand le lecteur natif reprend le flux. Le document est bien créé.
            let local_media = url.starts_with("file:") && media::is_media_url(&url);
            let loaded = success.as_bool()
                || (local_media
                    && status == COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                    && browser.tab_ready(tab_id));
            {
                state.loading = false;
                if loaded {
                    state.url = url.clone();
                    state.title = tabs::page_name(&url, &title);
                } else if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                    // Un serveur de développement local en HTTP refuse HTTPS :
                    // réessayer une seule fois en HTTP évite une page d'erreur.
                    if !browser.tab_local_fallback(tab_id)
                        && let Some(target) = search::http_fallback_for_local(&url)
                    {
                        browser.set_tab_local_fallback(tab_id, true);
                        state.url = target.clone();
                        state.title = String::new();
                        state.loading = true;
                        fallback = Some(target);
                    }
                    if fallback.is_none() && !browser.download_started_recently(tab_id) {
                        state.error = Some(format!(
                            "Chargement impossible (code {}). Actualisez pour réessayer.",
                            status.0
                        ));
                    }
                }
            }
            if let Some(target) = fallback {
                browser.set_tab_state(tab_id, state);
                browser.tabs.borrow_mut().navigate_tab(tab_id, &target);
                browser.set_tab_ready(tab_id, false);
                if let Some(content) = browser.content_for_tab(tab_id)
                    && let Err(error) = content.load_url(&target)
                {
                    let mut failed = browser.tab_state_snapshot(tab_id);
                    failed.loading = false;
                    failed.error = Some(format!("Chargement HTTP local impossible : {error}"));
                    browser.set_tab_state(tab_id, failed);
                }
                if is_active {
                    browser.start_navigation_watchdog();
                    let _ = browser
                        .ui
                        .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
                } else {
                    browser.refresh_tabs();
                }
                return Ok(());
            }
            browser.set_tab_state(tab_id, state);
            // Même en cas d'erreur, révéler la page d'erreur de WebView2.
            browser.set_tab_ready(tab_id, true);
            if loaded {
                browser.set_tab_local_fallback(tab_id, false);
                browser.tabs.borrow_mut().commit_tab(tab_id, &url, &title);
                let result = browser.history.borrow_mut().record(
                    &url,
                    &title,
                    chrono::Local::now().timestamp().max(0) as u64,
                );
                browser
                    .dismissed_suggestions
                    .borrow_mut()
                    .remove(&url.to_lowercase());
                browser.history_result(result);
                browser.refresh_history();
                browser.schedule_tab_preview_capture(tab_id);
                browser.request_favicon(tab_id);
            }
            if is_active {
                let _ = browser
                    .ui
                    .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
            } else {
                browser.refresh_tabs();
                browser.save_tabs();
                browser.sync_web_visibility();
            }
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let title_tab = tab_id.clone();
        let title_changed = DocumentTitleChangedEventHandler::create(Box::new(move |core, _| {
            let (Some(browser), Some(core)) = (weak.upgrade(), core) else {
                return Ok(());
            };
            let tab_id = title_tab.get();
            if browser.adblock_owner_for_tab(tab_id) != owner
                || browser.tab_pending(tab_id).is_some()
                || browser.tab_navigation(tab_id).is_none()
            {
                return Ok(());
            }
            let mut uri = PWSTR::null();
            let mut title = PWSTR::null();
            unsafe {
                core.Source(&mut uri)?;
                core.DocumentTitle(&mut title)?;
            }
            let uri = take_pwstr(uri);
            let title = take_pwstr(title);
            let url = browser.resolve_embedded_url(&uri, tab_id);
            let mut state = browser.tab_state_snapshot(tab_id);
            if url != state.url {
                return Ok(());
            }
            let name = tabs::page_name(&url, &title);
            if state.title == name {
                return Ok(());
            }
            state.title = name;
            let loading = state.loading;
            browser.set_tab_state(tab_id, state);
            browser.tabs.borrow_mut().commit_tab(tab_id, &url, &title);
            if !loading {
                let result = browser.history.borrow_mut().update_title(&url, &title);
                browser.history_result(result);
            }
            if browser.active_tab_id() == Some(tab_id) {
                let _ = browser
                    .ui
                    .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
            } else {
                browser.refresh_tabs();
            }
            Ok(())
        }));
        let favicon_browser = Rc::downgrade(self);
        let favicon_tab = tab_id.clone();
        let favicon_changed = FaviconChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(browser) = favicon_browser.upgrade() {
                browser.request_favicon(favicon_tab.get());
            }
            Ok(())
        }));
        unsafe {
            let core = content.controller().CoreWebView2()?;
            let mut token = 0;
            core.add_NavigationStarting(&started, &mut token)?;
            core.add_ContentLoading(&content_loading, &mut token)?;
            core.add_NavigationCompleted(&completed, &mut token)?;
            core.add_DocumentTitleChanged(&title_changed, &mut token)?;
            if let Ok(core) = core.cast::<ICoreWebView2_15>() {
                let _ = core.add_FaviconChanged(&favicon_changed, &mut token);
            }
        }
        Ok(())
    }

    pub(crate) fn favicon_for_url(&self, url: &str) -> Option<slint::Image> {
        let domain = crate::presentation::site_appearance(url).domain;
        if domain.is_empty() {
            return None;
        }
        if let Some(image) = self.favicons.borrow().get(&domain) {
            return Some(image.clone());
        }
        let bytes = std::fs::read(favicon_cache_path(&self.data_dir, &domain)).ok()?;
        let image = decode_favicon(&bytes)?;
        self.favicons.borrow_mut().insert(domain, image.clone());
        Some(image)
    }

    pub(crate) fn request_favicon(self: &Rc<Self>, tab_id: i32) {
        let Some(content) = self.content_for_tab(tab_id) else {
            return;
        };
        let Ok(url) = content.url() else {
            return;
        };
        let domain = crate::presentation::site_appearance(&url).domain;
        if domain.is_empty() || self.favicons.borrow().contains_key(&domain) {
            return;
        }
        if !self.favicon_pending.borrow_mut().insert(domain.clone()) {
            return;
        }
        let Ok(core) = (unsafe { content.controller().CoreWebView2() }) else {
            self.favicon_pending.borrow_mut().remove(&domain);
            return;
        };
        let Ok(core) = core.cast::<ICoreWebView2_15>() else {
            self.favicon_pending.borrow_mut().remove(&domain);
            return;
        };
        let weak = Rc::downgrade(self);
        let done_domain = domain.clone();
        let handler = GetFaviconCompletedHandler::create(Box::new(move |errorcode, stream| {
            let bytes = if errorcode.is_ok() {
                stream.and_then(|stream| read_stream_bytes(&stream, 512 * 1024))
            } else {
                None
            };
            if let Some(browser) = weak.upgrade() {
                browser.finish_favicon(&done_domain, bytes);
            }
            Ok(())
        }));
        if unsafe { core.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler) }.is_err() {
            self.favicon_pending.borrow_mut().remove(&domain);
        }
    }

    fn finish_favicon(&self, domain: &str, bytes: Option<Vec<u8>>) {
        self.favicon_pending.borrow_mut().remove(domain);
        let Some(bytes) = bytes else {
            return;
        };
        let Some(image) = decode_favicon(&bytes) else {
            return;
        };
        let path = favicon_cache_path(&self.data_dir, domain);
        if let Some(parent) = path.parent()
            && std::fs::create_dir_all(parent).is_ok()
        {
            let _ = std::fs::write(path, &bytes);
        }
        self.favicons.borrow_mut().insert(domain.to_owned(), image);
        self.refresh_home();
        self.refresh_shortcuts();
    }
}

fn favicon_cache_path(data_dir: &std::path::Path, domain: &str) -> std::path::PathBuf {
    let hash = domain.bytes().fold(2166136261u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1099511628211)
    });
    data_dir.join("favicons").join(format!("{hash:016x}.png"))
}

fn decode_favicon(bytes: &[u8]) -> Option<slint::Image> {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let rgba = decoded.thumbnail(64, 64).into_rgba8();
    Some(slint::Image::from_rgba8(
        slint::SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()),
    ))
}

fn read_stream_bytes(stream: &IStream, limit: usize) -> Option<Vec<u8>> {
    let mut stat = STATSTG::default();
    unsafe {
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
    }
    let size = usize::try_from(stat.cbSize).ok()?;
    if size == 0 || size > limit {
        return None;
    }
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
    }
    let mut bytes = vec![0u8; size];
    let mut read = 0u32;
    unsafe {
        if stream
            .Read(bytes.as_mut_ptr().cast(), size as u32, Some(&mut read))
            .is_err()
        {
            return None;
        }
    }
    if read as usize != size {
        return None;
    }
    Some(bytes)
}

fn ui_engine(browser: &Browser) -> i32 {
    browser
        .ui
        .upgrade()
        .map(|ui| ui.get_engine_index())
        .unwrap_or(0)
}
