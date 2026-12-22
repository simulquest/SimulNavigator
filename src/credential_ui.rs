//! Actions natives du coffre. Aucun canal IPC de commandes exposé aux sites.
use crate::{Browser, BrowserWindow, CredentialRow, Palette, credential_import, credentials};
use slint::{ComponentHandle, Model, language::ColorScheme};
use std::rc::Rc;
use zeroize::Zeroizing;

impl Browser {
    pub(crate) fn bind_credentials(self: &Rc<Self>, ui: &BrowserWindow) {
        let weak = Rc::downgrade(self);
        ui.on_show_credentials(move || {
            if let Some(browser) = weak.upgrade() {
                browser.show_credentials();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_filter_credentials(move || {
            if let Some(browser) = weak.upgrade() {
                browser.refresh_credentials();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_save_credential(move || {
            if let Some(browser) = weak.upgrade() {
                browser.save_settings_credential();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_import_credentials_csv(move || {
            if let Some(browser) = weak.upgrade() {
                browser.import_credentials_csv();
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_edit_credential(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.edit_credential(id);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_delete_credential(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.delete_credential(id);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_credential_captured(move |generation, serial, json| {
            if let Some(browser) = weak.upgrade() {
                browser.credential_captured(generation, serial, &json);
            }
        });
        let weak = Rc::downgrade(self);
        ui.on_credential_filled(move |generation, serial, success| {
            if let Some(browser) = weak.upgrade()
                && generation == browser.page_generation.get() && serial == browser.credential_serial.get()
            {
                browser.credentials_window.set_status(if success { "Identifiants remplis. Vérifiez-les avant de vous connecter." } else { "Remplissage refusé : formulaire absent, ambigu, non sécurisé ou page modifiée." }.into());
            }
        });
        let weak = Rc::downgrade(self);
        self.credentials_window.on_capture(move || {
            if let Some(browser) = weak.upgrade() {
                browser.capture_credentials();
            }
        });
        let weak = Rc::downgrade(self);
        self.credentials_window.on_save(move || {
            if let Some(browser) = weak.upgrade() {
                browser.save_page_credential();
            }
        });
        let weak = Rc::downgrade(self);
        self.credentials_window.on_fill(move |id| {
            if let Some(browser) = weak.upgrade() {
                browser.fill_credential(id);
            }
        });
        let weak = Rc::downgrade(self);
        self.credentials_window.on_manage(move || {
            if let Some(browser) = weak.upgrade()
                && let Some(ui) = browser.ui.upgrade()
            {
                browser.reset_credentials_page();
                let _ = browser.credentials_window.hide();
                ui.invoke_focus_credential_settings();
            }
        });
        let weak = Rc::downgrade(self);
        self.credentials_window
            .window()
            .on_close_requested(move || {
                if let Some(browser) = weak.upgrade() {
                    browser.reset_credentials_page();
                }
                slint::CloseRequestResponse::HideWindow
            });
        self.refresh_credentials();
    }

    fn credential_origin(&self) -> Option<String> {
        let state = self.state.borrow();
        if state.loading || state.error.is_some() || state.url.is_empty() {
            return None;
        }
        credentials::origin_from_url(&self.content()?.url().ok()?)
    }

    pub(crate) fn reset_credentials_page(&self) {
        self.credential_serial
            .set(self.credential_serial.get().wrapping_add(1));
        self.credentials_window.invoke_clear_fields();
        self.credentials_window.set_can_use_page(false);
        self.credentials_window.set_origin("".into());
    }

    pub(crate) fn sync_credentials_page(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let origin = self.credential_origin().unwrap_or_default();
        if self.credentials_window.get_origin().as_str() != origin {
            self.credential_serial
                .set(self.credential_serial.get().wrapping_add(1));
            self.credentials_window.invoke_clear_fields();
            self.credentials_window.set_origin(origin.as_str().into());
            self.credentials_window.set_status(
                "Mots de passe protégés par votre compte Windows. Lecture uniquement sur demande."
                    .into(),
            );
            self.refresh_credentials();
        }
        let usable = !origin.is_empty() && ui.get_active_tab() == 0;
        ui.set_can_use_credentials(usable);
        ui.set_has_saved_credentials(
            !origin.is_empty()
                && !self
                    .credential_store
                    .borrow()
                    .list("", Some(&origin))
                    .is_empty(),
        );
        self.credentials_window
            .set_can_use_page(usable && self.credential_store.borrow().available());
    }

    fn show_credentials(&self) {
        self.sync_credentials_page();
        if !self.credentials_window.get_can_use_page() {
            return;
        }
        self.refresh_credentials();
        if let Some(ui) = self.ui.upgrade() {
            self.credentials_window
                .global::<Palette>()
                .set_color_scheme(if ui.get_dark() {
                    ColorScheme::Dark
                } else {
                    ColorScheme::Light
                });
        }
        if let Err(error) = self.credentials_window.show() {
            self.report_error(error.to_string());
        }
    }

    pub(crate) fn refresh_credentials(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let store = self.credential_store.borrow();
        if ui.get_active_tab() == 3 {
            let rows = store
                .list(&ui.get_credential_filter(), None)
                .into_iter()
                .map(row)
                .collect();
            update_model(&self.credential_model, rows);
        }
        let origin = self.credentials_window.get_origin();
        let rows = if origin.is_empty() {
            Vec::new()
        } else {
            store.list("", Some(&origin)).into_iter().map(row).collect()
        };
        update_model(&self.site_credential_model, rows);
    }

    fn capture_credentials(&self) {
        let (Some(content), Some(origin)) = (self.content(), self.credential_origin()) else {
            return;
        };
        if !self.credentials_window.get_can_use_page() {
            return;
        }
        self.credentials_window.invoke_clear_fields();
        self.credentials_window
            .set_status("Lecture du formulaire…".into());
        let generation = self.page_generation.get();
        let serial = self.credential_serial.get().wrapping_add(1);
        self.credential_serial.set(serial);
        let weak = self.ui.clone();
        if content
            .evaluate_script_with_callback(&credentials::capture_script(&origin), move |json| {
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.invoke_credential_captured(generation, serial, json.into())
                });
            })
            .is_err()
        {
            self.credentials_window
                .set_status("Lecture impossible sur cette page.".into());
        }
    }

    fn credential_captured(&self, generation: i32, serial: i32, json: &str) {
        if generation != self.page_generation.get()
            || serial != self.credential_serial.get()
            || !self.credentials_window.get_can_use_page()
        {
            return;
        }
        let capture = credentials::parse_capture(json);
        if let Some(capture) = capture
            && self.credential_origin().as_deref() == Some(capture.origin.as_str())
            && self
                .content()
                .and_then(|content| content.url().ok())
                .as_deref()
                == Some(capture.url.as_str())
        {
            self.credentials_window
                .set_username(capture.username.as_str().into());
            self.credentials_window
                .set_password(capture.password.as_str().into());
            self.credentials_window.set_status(
                "Identifiants lus, pas encore enregistrés. Confirmez pour les sauvegarder.".into(),
            );
        } else {
            self.credentials_window.invoke_clear_fields();
            self.credentials_window.set_status("Aucun formulaire de connexion compatible rempli : page principale, un seul mot de passe, envoi POST vers le même site. Vous pouvez saisir les identifiants manuellement.".into());
        }
    }

    fn save_page_credential(&self) {
        let Some(origin) = self.credential_origin() else {
            return;
        };
        if !self.credentials_window.get_can_use_page()
            || self.credentials_window.get_origin().as_str() != origin
        {
            return;
        }
        let username = self.credentials_window.get_username();
        let password = Zeroizing::new(self.credentials_window.get_password().to_string());
        let result = self
            .credential_store
            .borrow_mut()
            .save(&origin, &username, &password);
        self.credentials_window.set_password("".into());
        self.credentials_window.set_status(match result {
            Ok(()) => "Identifiants enregistrés et chiffrés pour votre compte Windows.".into(),
            Err(error) => error.to_string().into(),
        });
        self.refresh_credentials();
        self.sync_credentials_page();
    }

    fn fill_credential(&self, id: i32) {
        let (Some(content), Some(origin)) = (self.content(), self.credential_origin()) else {
            return;
        };
        if !self.credentials_window.get_can_use_page() {
            return;
        }
        let result = self.credential_store.borrow().for_site(id, &origin);
        let (username, password) = match result {
            Ok(value) => value,
            Err(error) => {
                self.credentials_window.set_status(error.to_string().into());
                return;
            }
        };
        let username = Zeroizing::new(username);
        let script = credentials::fill_script(&origin, &username, &password);
        let generation = self.page_generation.get();
        let serial = self.credential_serial.get().wrapping_add(1);
        self.credential_serial.set(serial);
        let weak = self.ui.clone();
        self.credentials_window.invoke_clear_fields();
        if content
            .evaluate_script_with_callback(&script, move |json| {
                let success = serde_json::from_str::<bool>(&json).unwrap_or(false);
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.invoke_credential_filled(generation, serial, success)
                });
            })
            .is_err()
        {
            self.credentials_window
                .set_status("Remplissage impossible sur cette page.".into());
        }
    }

    fn save_settings_credential(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let password = Zeroizing::new(ui.get_credential_password().to_string());
        let result = self.credential_store.borrow_mut().save(
            &ui.get_credential_origin(),
            &ui.get_credential_username(),
            &password,
        );
        if result.is_ok() {
            ui.invoke_clear_credential_editor();
        } else {
            ui.set_credential_password("".into());
        }
        ui.set_credentials_status(match result {
            Ok(()) => "Identifiants enregistrés et chiffrés pour votre compte Windows.".into(),
            Err(error) => error.to_string().into(),
        });
        self.refresh_credentials();
        self.sync_credentials_page();
    }

    fn import_credentials_csv(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if !self.credential_store.borrow().available() {
            ui.set_credentials_status(
                "Coffre indisponible : impossible d'importer des mots de passe.".into(),
            );
            return;
        }
        let Some(hwnd) = self.window_handle() else {
            ui.set_credentials_status("Fenêtre introuvable : import impossible.".into());
            return;
        };
        let path = match credential_import::choose_file(hwnd) {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                ui.set_credentials_status(
                    format!("Sélection du fichier impossible : {error}").into(),
                );
                return;
            }
        };
        let data = match credential_import::read_file(&path) {
            Ok(data) => data,
            Err(error) => {
                ui.set_credentials_status(format!("Lecture du CSV impossible : {error}").into());
                return;
            }
        };
        let parsed = match credential_import::parse(&data) {
            Ok(parsed) => parsed,
            Err(error) => {
                ui.set_credentials_status(format!("Import impossible : {error}").into());
                return;
            }
        };
        let mut imported = 0usize;
        let mut failed = 0usize;
        {
            let mut store = self.credential_store.borrow_mut();
            for entry in &parsed.entries {
                match store.save(&entry.origin, &entry.username, &entry.password) {
                    Ok(()) => imported += 1,
                    Err(_) => failed += 1,
                }
            }
        }
        let ignored = parsed.skipped + failed;
        let mut status = format!("{imported} identifiant(s) importé(s) dans le coffre chiffré.");
        if ignored > 0 {
            status.push_str(&format!(
                " {ignored} ligne(s) ignorée(s) : site non sécurisé, identifiant vide ou coffre plein."
            ));
        }
        ui.set_credentials_status(status.into());
        self.refresh_credentials();
    }

    fn edit_credential(&self, id: i32) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if let Some(entry) = self
            .credential_store
            .borrow()
            .list("", None)
            .into_iter()
            .find(|entry| entry.id == id)
        {
            ui.invoke_clear_credential_editor();
            ui.set_credential_edit_id(id);
            ui.set_credential_origin(entry.origin.into());
            ui.set_credential_username(entry.username.into());
            ui.set_credentials_status("Saisissez le nouveau mot de passe puis confirmez. Le mot de passe existant n'est pas affiché.".into());
        }
    }

    fn delete_credential(&self, id: i32) {
        let result = self.credential_store.borrow_mut().delete(id);
        if let Some(ui) = self.ui.upgrade() {
            ui.invoke_clear_credential_editor();
            ui.set_credentials_status(match result {
                Ok(()) => "Identifiant supprimé du coffre.".into(),
                Err(error) => error.to_string().into(),
            });
        }
        self.refresh_credentials();
        self.sync_credentials_page();
    }
}

fn row(entry: credentials::Metadata) -> CredentialRow {
    CredentialRow {
        id: entry.id,
        origin: entry.origin.into(),
        username: entry.username.into(),
    }
}

fn update_model(model: &slint::VecModel<CredentialRow>, rows: Vec<CredentialRow>) {
    let count = rows.len();
    for (index, row) in rows.into_iter().enumerate() {
        if index < model.row_count() {
            if model.row_data(index).as_ref() != Some(&row) {
                model.set_row_data(index, row);
            }
        } else {
            model.push(row);
        }
    }
    while model.row_count() > count {
        model.remove(count);
    }
}
