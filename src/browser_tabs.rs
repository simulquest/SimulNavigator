//! Une seule WebView2 partagée ; les autres onglets restent des métadonnées.

use std::rc::Rc;

use slint::{ComponentHandle, Model, winit_030::WinitWindowAccessor};
use webview2_com::{
    ContentLoadingEventHandler, DocumentTitleChangedEventHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, take_pwstr,
};
use windows::core::PWSTR;
use wry::{WebView, WebViewExtWindows};

use crate::{Browser, BrowserState, BrowserWindow, HOME_HTML, TabTreeRow, search, tabs};

impl Browser {
    pub fn bind_tabs(self: &Rc<Self>, ui: &BrowserWindow) {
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
                let changed = browser.tabs.borrow_mut().select(id);
                browser.select_tab(0);
                if changed {
                    browser.load_active_tab();
                }
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_close_browser_tab(move |id| {
            if let Some(browser) = weak.upgrade() {
                let changed = browser.tabs.borrow_mut().close(id);
                if changed {
                    browser.load_active_tab();
                }
                browser.save_tabs();
                browser.refresh_tabs();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_toggle_tab_group(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.tabs.borrow_mut().toggle_group(id);
                browser.save_tabs();
                browser.refresh_tabs();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_save_tab_group(move |id, name| {
            if let Some(browser) = weak.upgrade() {
                let result = if id == 0 {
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
                browser.tabs.borrow_mut().delete_group(id);
                browser.save_tabs();
                browser.refresh_tabs();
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
        let weak = Rc::downgrade(self);
        ui.on_tabs_layout_changed(move || {
            if let Some(browser) = weak.upgrade() {
                browser.layout_content();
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
        let mut rows = Vec::new();
        for (id, name, collapsed) in
            std::iter::once((0, "Sans catégorie", tabs.ungrouped_collapsed)).chain(
                tabs.groups
                    .iter()
                    .map(|group| (group.id, group.name.as_str(), group.collapsed)),
            )
        {
            let count = tabs.tabs.iter().filter(|tab| tab.group_id == id).count();
            rows.push(TabTreeRow {
                id,
                title: name.into(),
                category: true,
                collapsed,
                count: count as i32,
                selected: false,
            });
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
    }

    pub fn open_background_tab(&self, url: &str, title: &str) {
        let group = self
            .tabs
            .borrow()
            .active()
            .map(|tab| tab.group_id)
            .unwrap_or(0);
        let result = self.tabs.borrow_mut().add(url, title, group);
        if let Err(error) = result {
            self.tabs_error(error);
            return;
        }
        self.save_tabs();
        self.refresh_tabs();
    }

    pub fn new_browser_tab(&self) {
        let group = self
            .tabs
            .borrow()
            .active()
            .map(|tab| tab.group_id)
            .unwrap_or(0);
        let result = self.tabs.borrow_mut().add("", "", group);
        match result {
            Ok(id) => {
                self.tabs.borrow_mut().select(id);
                self.tabs.borrow_mut().move_active(group);
                self.select_tab(0);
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
        let _ = self.find.hide();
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
        let target = self
            .tabs
            .borrow()
            .active()
            .map(|tab| (tab.id, tab.url.clone(), tab.title.clone()));
        let Some((id, url, title)) = target else {
            return;
        };
        self.navigation_timer.stop();
        self.content_ready.set(false);
        self.local_fallback.set(false);
        self.markdown_rendered.set(false);
        self.reset_page_context();
        self.resume_web();
        if let Some((navigation_id, _)) = self.navigation.take() {
            let mut retired = self.retired_navigations.borrow_mut();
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
        let content = if url.is_empty() {
            self.content()
        } else {
            self.ensure_content()
        };
        let Some(content) = content else {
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
        let _ = content.set_visible(false);
        self.web_hidden.set(true);
        let result = if url.is_empty() {
            content.load_html(HOME_HTML)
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
        self.load_active_tab();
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
        let (Some(ui), Some(content)) = (self.ui.upgrade(), self.content()) else {
            return;
        };
        ui.window().with_winit_window(|window| {
            if let Err(error) = content.set_bounds(crate::content_bounds_with_sidebar(
                window.inner_size(),
                window.scale_factor(),
                ui.get_toolbar_visible(),
                ui.get_sidebar_width() as f64,
            )) {
                self.report_error(error.to_string());
            }
        });
    }

    pub fn bind_tab_navigation(self: &Rc<Self>, content: &WebView) -> windows::core::Result<()> {
        let weak = Rc::downgrade(self);
        let started = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let (Some(browser), Some(args)) = (weak.upgrade(), args) else {
                return Ok(());
            };
            let mut navigation_id = 0;
            let mut uri = PWSTR::null();
            // SAFETY: arguments COM sur le thread UI du moteur.
            unsafe {
                args.NavigationId(&mut navigation_id)?;
                args.Uri(&mut uri)?;
            }
            let uri = take_pwstr(uri);
            let url = if crate::is_embedded_page(&uri, HOME_HTML) {
                String::new()
            } else {
                uri
            };
            let active = browser.tabs.borrow().active_id();
            let pending = browser.pending_navigation.borrow().clone();
            // Seule une navigation héritée d'un autre onglet est périmée. Une
            // redirection de l'onglet actif (URL normalisée, moteur de recherche,
            // serveur local) doit aboutir : l'annuler laissait la page invisible.
            let stale_tab = pending.as_ref().is_some_and(|(id, _)| Some(*id) != active);
            if (!url.is_empty() && !search::is_allowed_navigation(&url))
                || browser
                    .retired_navigations
                    .borrow()
                    .contains(&navigation_id)
                || active.is_none()
                || stale_tab
            {
                unsafe {
                    args.SetCancel(true)?;
                }
                return Ok(());
            }
            let id = active.unwrap();
            let same_navigation = browser.navigation.get() == Some((navigation_id, id));
            let was_pending = browser.pending_navigation.borrow_mut().take().is_some();
            if !was_pending && !same_navigation {
                browser.reset_page_context();
                browser.tabs.borrow_mut().navigate(&url);
            }
            // Garde anti-redirections : les navigations initiées par l'utilisateur
            // (barre d'adresse/onglet, was_pending) ne sont jamais bloquées ; une
            // chaîne par script vers un domaine pub est annulée ici.
            let user_initiated = was_pending || same_navigation;
            if browser
                .adblock
                .navigation_should_block(&url, user_initiated)
            {
                // SAFETY: arguments COM sur le thread UI du moteur.
                unsafe {
                    args.SetCancel(true)?;
                }
                return Ok(());
            }
            browser.navigation.set(Some((navigation_id, id)));
            browser.markdown_rendered.set(false);
            browser.adblock.note_navigation(&url);
            if let Some(content) = browser.content() {
                browser.adblock.prime_for_url(&content, &url);
            }
            let title = browser
                .tabs
                .borrow()
                .active()
                .map(|tab| tab.title.clone())
                .unwrap_or_default();
            browser.tabs.borrow_mut().commit(&url, &title);
            *browser.state.borrow_mut() = BrowserState {
                url,
                title,
                loading: true,
                error: None,
            };
            browser.start_navigation_watchdog();
            let _ = browser
                .ui
                .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let content_loading = ContentLoadingEventHandler::create(Box::new(move |_, args| {
            let (Some(browser), Some(args)) = (weak.upgrade(), args) else {
                return Ok(());
            };
            let mut navigation_id = 0;
            unsafe {
                args.NavigationId(&mut navigation_id)?;
            }
            if browser.navigation.get()
                != browser
                    .tabs
                    .borrow()
                    .active_id()
                    .map(|id| (navigation_id, id))
            {
                return Ok(());
            }
            // Le document commence à peindre : révéler la page sans attendre les
            // dernières ressources, même si le chargement complet traîne.
            browser.content_ready.set(true);
            // L'événement est reçu sur le thread UI : pas de renvoi dans la boucle.
            browser.sync_web_visibility();
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let completed = NavigationCompletedEventHandler::create(Box::new(move |core, args| {
            let (Some(browser), Some(core), Some(args)) = (weak.upgrade(), core, args) else {
                return Ok(());
            };
            let mut navigation_id = 0;
            let mut success = windows::core::BOOL::default();
            unsafe {
                args.NavigationId(&mut navigation_id)?;
                args.IsSuccess(&mut success)?;
            }
            if browser.navigation.get()
                != browser
                    .tabs
                    .borrow()
                    .active_id()
                    .map(|id| (navigation_id, id))
                || browser.pending_navigation.borrow().is_some()
            {
                return Ok(());
            }
            browser.navigation_timer.stop();
            let mut uri = PWSTR::null();
            let mut title = PWSTR::null();
            unsafe {
                core.Source(&mut uri)?;
                core.DocumentTitle(&mut title)?;
            }
            let uri = take_pwstr(uri);
            let title = take_pwstr(title);
            let url = if crate::is_embedded_page(&uri, HOME_HTML) {
                String::new()
            } else {
                uri
            };
            let mut fallback = None;
            {
                let mut state = browser.state.borrow_mut();
                state.loading = false;
                if success.as_bool() {
                    state.url = url.clone();
                    state.title = tabs::page_name(&url, &title);
                } else {
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
                    unsafe {
                        args.WebErrorStatus(&mut status)?;
                    }
                    if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                        // Un serveur de développement local en HTTP refuse HTTPS :
                        // réessayer une seule fois en HTTP évite une page d'erreur.
                        if !browser.local_fallback.get()
                            && let Some(target) = search::http_fallback_for_local(&url)
                        {
                            browser.local_fallback.set(true);
                            state.url = target.clone();
                            state.title = String::new();
                            state.loading = true;
                            fallback = Some(target);
                        }
                        if fallback.is_none() {
                            state.error = Some(format!(
                                "Chargement impossible (code {}). Actualisez pour réessayer.",
                                status.0
                            ));
                        }
                    }
                }
            }
            if let Some(target) = fallback {
                browser.tabs.borrow_mut().navigate(&target);
                browser.content_ready.set(false);
                if let Some(content) = browser.content()
                    && let Err(error) = content.load_url(&target)
                {
                    browser.report_error(format!("Chargement HTTP local impossible : {error}"));
                }
                browser.start_navigation_watchdog();
                let _ = browser
                    .ui
                    .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
                return Ok(());
            }
            // Même en cas d'erreur, révéler la page d'erreur de WebView2.
            browser.content_ready.set(true);
            if success.as_bool() {
                browser.local_fallback.set(false);
                browser.tabs.borrow_mut().commit(&url, &title);
                let result = browser.history.borrow_mut().record(
                    &url,
                    &title,
                    chrono::Local::now().timestamp().max(0) as u64,
                );
                browser.history_result(result);
                browser.refresh_history();
            }
            let _ = browser
                .ui
                .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
            Ok(())
        }));
        let weak = Rc::downgrade(self);
        let title_changed = DocumentTitleChangedEventHandler::create(Box::new(move |core, _| {
            let (Some(browser), Some(core)) = (weak.upgrade(), core) else {
                return Ok(());
            };
            if browser.pending_navigation.borrow().is_some() || browser.navigation.get().is_none() {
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
            let url = if crate::is_embedded_page(&uri, HOME_HTML) {
                String::new()
            } else {
                uri
            };
            if url != browser.state.borrow().url {
                return Ok(());
            }
            let name = tabs::page_name(&url, &title);
            if browser.state.borrow().title == name {
                return Ok(());
            }
            browser.state.borrow_mut().title = name;
            browser.tabs.borrow_mut().commit(&url, &title);
            if !browser.state.borrow().loading {
                let result = browser.history.borrow_mut().update_title(&url, &title);
                browser.history_result(result);
            }
            let _ = browser
                .ui
                .upgrade_in_event_loop(|ui| ui.invoke_tabs_page_changed());
            Ok(())
        }));
        unsafe {
            let core = content.controller().CoreWebView2()?;
            let mut token = 0;
            core.add_NavigationStarting(&started, &mut token)?;
            core.add_ContentLoading(&content_loading, &mut token)?;
            core.add_NavigationCompleted(&completed, &mut token)?;
            core.add_DocumentTitleChanged(&title_changed, &mut token)?;
        }
        Ok(())
    }
}

fn ui_engine(browser: &Browser) -> i32 {
    browser
        .ui
        .upgrade()
        .map(|ui| ui.get_engine_index())
        .unwrap_or(0)
}
