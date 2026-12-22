//! Contrôleur Email natif : un worker sérialise réseau et coffre, jamais le thread UI.
use crate::{
    BrowserWindow, EmailAttachmentRow, EmailLabelRow, EmailMessageRow, EmailService,
    email_api::{Gmail, Label, Page, Summary},
    email_files,
    email_mime::{self, Attachment, Compose, Mail},
    email_oauth,
    email_store::{OAuthConfig, Store},
};
use slint::{ComponentHandle, Model};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use windows::Win32::Foundation::HWND;

enum Job {
    Configure(PathBuf),
    Connect,
    Remove,
    List {
        folder: String,
        query: String,
        page: String,
        labels: bool,
    },
    Read {
        id: String,
        draft: String,
    },
    Action {
        id: String,
        draft: String,
        action: i32,
        toggle: bool,
    },
    Save(Compose),
    Send(Compose),
    Label {
        action: i32,
        id: String,
        name: String,
        message: String,
        applied: bool,
    },
    Attach(PathBuf),
    Download(PathBuf, Attachment),
}
enum Output {
    Accounts {
        accounts: Vec<String>,
        selected: String,
        configured: bool,
    },
    Page(Page, Option<Vec<Label>>),
    Mail(Box<Mail>),
    MessageLabels {
        id: String,
        labels: Vec<String>,
    },
    Changed,
    Saved(String),
    Sent,
    Labels(Vec<Label>),
    Attachment(Attachment),
    Downloaded,
}
struct Task {
    serial: u64,
    account: String,
    job: Job,
}
struct Reply {
    serial: u64,
    account: String,
    result: Result<Output, String>,
}
pub struct Controller {
    ui: slint::Weak<BrowserWindow>,
    sender: mpsc::Sender<Task>,
    receiver: mpsc::Receiver<Reply>,
    serial: Cell<u64>,
    cancel: Arc<AtomicBool>,
    messages: RefCell<Vec<Summary>>,
    labels: RefCell<Vec<Label>>,
    mail: RefCell<Option<Mail>>,
    compose: RefCell<Compose>,
    pages: RefCell<Vec<String>>,
    page_index: Cell<usize>,
    pending_page: Cell<usize>,
    next: RefCell<String>,
    accounts_model: Rc<slint::VecModel<slint::SharedString>>,
    labels_model: Rc<slint::VecModel<EmailLabelRow>>,
    messages_model: Rc<slint::VecModel<EmailMessageRow>>,
    attachments_model: Rc<slint::VecModel<EmailAttachmentRow>>,
    compose_attachments_model: Rc<slint::VecModel<EmailAttachmentRow>>,
}
impl Controller {
    pub fn new(ui: &BrowserWindow, directory: PathBuf) -> Rc<Self> {
        let service = ui.global::<EmailService>();
        let store = match Store::open(directory.join("email-accounts.json")) {
            Ok(store) => store,
            Err(_) => {
                service.set_status("Coffre Email illisible ou non déchiffrable. Il est désactivé ; le fichier existant est préservé.".into());
                Store::unavailable()
            }
        };
        service.set_available(store.available());
        service.set_configured(!store.config().client_id.is_empty());
        let accounts_model = Rc::new(slint::VecModel::from(
            store
                .accounts()
                .into_iter()
                .map(Into::into)
                .collect::<Vec<_>>(),
        ));
        service.set_accounts(accounts_model.clone().into());
        if accounts_model.row_count() > 0 {
            service.set_status("Sélectionnez un compte pour charger sa boîte Gmail.".into());
        }
        let labels_model = Rc::new(slint::VecModel::default());
        service.set_labels(labels_model.clone().into());
        let messages_model = Rc::new(slint::VecModel::default());
        service.set_messages(messages_model.clone().into());
        let attachments_model = Rc::new(slint::VecModel::default());
        service.set_attachments(attachments_model.clone().into());
        let compose_attachments_model = Rc::new(slint::VecModel::default());
        service.set_compose_attachments(compose_attachments_model.clone().into());
        let (sender, commands) = mpsc::channel::<Task>();
        let (results, receiver) = mpsc::channel::<Reply>();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let ui_weak = ui.as_weak();
        std::thread::spawn(move || {
            let mut store = store;
            for task in commands {
                let result = run(&mut store, &task.account, task.job, &worker_cancel);
                if results
                    .send(Reply {
                        serial: task.serial,
                        account: task.account,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
                if ui_weak
                    .upgrade_in_event_loop(|ui| {
                        ui.global::<EmailService>().invoke_worker_completed()
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Rc::new(Self {
            ui: ui.as_weak(),
            sender,
            receiver,
            serial: Cell::new(0),
            cancel,
            messages: RefCell::new(Vec::new()),
            labels: RefCell::new(Vec::new()),
            mail: RefCell::new(None),
            compose: RefCell::new(Compose::default()),
            pages: RefCell::new(vec![String::new()]),
            page_index: Cell::new(0),
            pending_page: Cell::new(0),
            next: RefCell::new(String::new()),
            accounts_model,
            labels_model,
            messages_model,
            attachments_model,
            compose_attachments_model,
        })
    }
    pub fn bind(self: &Rc<Self>, ui: &BrowserWindow, owner: Rc<dyn Fn() -> Option<HWND>>) {
        let service = ui.global::<EmailService>();
        let weak = Rc::downgrade(self);
        service.on_worker_completed(move || {
            if let Some(controller) = weak.upgrade() {
                for reply in controller.receiver.try_iter() {
                    controller.finish(reply);
                }
            }
        });
        macro_rules! bind { ($callback:ident, $method:ident $(, $arg:ident)*) => { let weak = Rc::downgrade(self); service.$callback(move |$($arg),*| { if let Some(c) = weak.upgrade() { c.$method($($arg),*); } }); }; }
        bind!(on_connect, connect);
        bind!(on_cancel_connect, cancel_connect);
        bind!(on_remove_account, remove_account);
        bind!(on_choose_account, choose_account, account);
        bind!(on_choose_folder, choose_folder, folder);
        bind!(on_refresh, refresh);
        bind!(on_page, page, forward);
        bind!(on_open_mail, open_mail, id);
        bind!(on_mail_action, mail_action, action);
        bind!(on_compose, start_compose, kind);
        bind!(on_save_draft, save_draft);
        bind!(on_send, send);
        bind!(on_discard, discard);
        bind!(on_remove_attachment, remove_attachment, index);
        bind!(on_label_action, label_action, action, id);
        let weak = Rc::downgrade(self);
        let file_owner = owner.clone();
        service.on_import_config(move || {
            if let Some(c) = weak.upgrade() {
                c.pick_file(&file_owner, 0, 0);
            }
        });
        let weak = Rc::downgrade(self);
        let file_owner = owner.clone();
        service.on_add_attachment(move || {
            if let Some(c) = weak.upgrade() {
                c.pick_file(&file_owner, 1, 0);
            }
        });
        let weak = Rc::downgrade(self);
        service.on_download_attachment(move |index| {
            if let Some(c) = weak.upgrade() {
                c.pick_file(&owner, 2, index);
            }
        });
    }
    fn status(&self, text: impl Into<slint::SharedString>) {
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<EmailService>().set_status(text.into());
        }
    }
    fn launch(&self, job: Job) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() || !service.get_available() {
            return;
        }
        self.serial.set(self.serial.get().wrapping_add(1));
        if self
            .sender
            .send(Task {
                serial: self.serial.get(),
                account: service.get_account().to_string(),
                job,
            })
            .is_err()
        {
            self.status("Service Email arrêté. Relancez l'application.");
            return;
        }
        service.set_busy(true);
        service.set_status("Opération Gmail en cours…".into());
    }
    fn connect(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() || service.get_composing() || !service.get_configured() {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.launch(Job::Connect);
        service.set_connecting(service.get_busy());
        self.status("Connexion dans le navigateur système. Autorisez l'accès Gmail, puis revenez ici (5 minutes maximum).");
    }
    pub fn cancel_connect(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn allow_close(&self, owner: Option<HWND>) -> bool {
        let Some(ui) = self.ui.upgrade() else {
            return true;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() && !service.get_connecting() {
            self.status("Attendez la fin de l'opération Email avant de quitter.");
            return false;
        }
        if !service.get_composing() || !service.get_dirty() {
            return true;
        }
        use windows::{
            Win32::UI::WindowsAndMessaging::{
                IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW,
            },
            core::w,
        };
        // SAFETY: dialogue modal sur le thread UI, propriétaire et chaînes constants valides.
        unsafe {
            MessageBoxW(
                owner,
                w!(
                    "Quitter sans sauvegarder le message Email ? Les modifications locales seront perdues. Le dernier brouillon déjà sauvegardé dans Gmail sera conservé."
                ),
                w!("SimulNavigator · Email"),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) == IDYES
        }
    }
    fn remove_account(&self) {
        self.launch(Job::Remove);
    }
    fn choose_account(&self, account: slint::SharedString) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy()
            || service.get_composing()
            || !self.accounts_model.iter().any(|s| s == account)
        {
            return;
        }
        self.clear_mail();
        update_model(&self.messages_model, Vec::new());
        update_model(&self.labels_model, Vec::new());
        self.messages.borrow_mut().clear();
        self.labels.borrow_mut().clear();
        if let Some(index) = self.accounts_model.iter().position(|s| s == account) {
            service.set_account_index(index as i32);
        }
        service.set_account(account);
        service.set_folder("INBOX".into());
        service.set_query("".into());
        self.refresh();
    }
    fn choose_folder(&self, folder: slint::SharedString) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() || service.get_composing() {
            return;
        }
        self.clear_mail();
        service.set_folder(folder);
        service.set_query("".into());
        self.refresh();
    }
    fn refresh(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() || service.get_composing() || service.get_account().is_empty() {
            return;
        }
        self.pages.replace(vec![String::new()]);
        self.pending_page.set(0);
        self.page_index.set(0);
        self.next.borrow_mut().clear();
        service.set_next_page(false);
        service.set_previous_page(false);
        self.messages.borrow_mut().clear();
        update_model(&self.messages_model, Vec::new());
        self.launch(Job::List {
            folder: service.get_folder().to_string(),
            query: service.get_query().to_string(),
            page: String::new(),
            labels: true,
        });
    }
    fn page(&self, forward: bool) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() || service.get_composing() {
            return;
        }
        let index = self.page_index.get();
        let target = if forward {
            if self.next.borrow().is_empty() {
                return;
            }
            index + 1
        } else {
            if index == 0 {
                return;
            }
            index - 1
        };
        let token = if forward {
            self.next.borrow().clone()
        } else {
            self.pages.borrow().get(target).cloned().unwrap_or_default()
        };
        self.pending_page.set(target);
        self.launch(Job::List {
            folder: service.get_folder().to_string(),
            query: service.get_query().to_string(),
            page: token,
            labels: false,
        });
    }
    fn open_mail(&self, id: slint::SharedString) {
        if let Some(message) = self.messages.borrow().iter().find(|m| m.id == id.as_str()) {
            self.launch(Job::Read {
                id: message.id.clone(),
                draft: message.draft_id.clone(),
            });
        }
    }
    fn mail_action(&self, action: i32) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if ui.global::<EmailService>().get_busy() {
            return;
        }
        if action == 0 {
            self.clear_mail();
            self.refresh();
            return;
        }
        let mail = self.mail.borrow();
        let Some(mail) = mail.as_ref() else {
            return;
        };
        let toggle = match action {
            1 => mail.labels.iter().any(|l| l == "UNREAD"),
            2 => mail.labels.iter().any(|l| l == "STARRED"),
            6 => mail.labels.iter().any(|l| l == "SPAM"),
            _ => false,
        };
        self.launch(Job::Action {
            id: mail.id.clone(),
            draft: mail.draft_id.clone(),
            action,
            toggle,
        });
    }
    fn start_compose(&self, kind: i32) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() || service.get_composing() || service.get_account().is_empty() {
            return;
        }
        let result = if kind == 0 {
            Ok(Compose::default())
        } else if let Some(mail) = self.mail.borrow().as_ref() {
            match kind {
                1 | 2 => email_mime::reply(mail, kind == 2, &service.get_account()),
                3 => Ok(Compose {
                    subject: format!("Fwd: {}", mail.subject),
                    body: format!(
                        "\n\n---------- Message transféré ----------\nDe : {}\nÀ : {}\nDate : {}\nObjet : {}\n\n{}",
                        mail.from, mail.to, mail.date, mail.subject, mail.body
                    ),
                    attachments: mail.attachments.clone(),
                    ..Compose::default()
                }),
                4 if !mail.draft_id.is_empty() => Ok(Compose {
                    to: mail.to.clone(),
                    cc: mail.cc.clone(),
                    bcc: mail.bcc.clone(),
                    subject: mail.subject.clone(),
                    body: mail.body.clone(),
                    attachments: mail.attachments.clone(),
                    draft_id: mail.draft_id.clone(),
                    thread_id: mail.thread_id.clone(),
                    in_reply_to: mail.in_reply_to.clone(),
                    references: mail.references.clone(),
                }),
                _ => Err("Choisissez un message ou un brouillon.".into()),
            }
        } else {
            Err("Choisissez un message.".into())
        };
        match result {
            Ok(compose) => {
                service.set_to(compose.to.as_str().into());
                service.set_cc(compose.cc.as_str().into());
                service.set_bcc(compose.bcc.as_str().into());
                service.set_subject(compose.subject.as_str().into());
                service.set_body(compose.body.as_str().into());
                service.set_draft_id(compose.draft_id.as_str().into());
                update_model(
                    &self.compose_attachments_model,
                    attachment_rows(&compose.attachments),
                );
                self.compose.replace(compose);
                service.set_composing(true);
                service.set_dirty(kind != 4);
                self.status("Message en texte simple. Sauvegarde dans Gmail sur demande ; aucun envoi automatique.");
            }
            Err(error) => self.status(error),
        }
    }
    fn snapshot(&self) -> Option<Compose> {
        let ui = self.ui.upgrade()?;
        let service = ui.global::<EmailService>();
        if !service.get_composing() || service.get_busy() {
            return None;
        }
        let compose = self.compose.borrow();
        Some(Compose {
            to: service.get_to().to_string(),
            cc: service.get_cc().to_string(),
            bcc: service.get_bcc().to_string(),
            subject: service.get_subject().to_string(),
            body: service.get_body().to_string(),
            draft_id: compose.draft_id.clone(),
            thread_id: compose.thread_id.clone(),
            in_reply_to: compose.in_reply_to.clone(),
            references: compose.references.clone(),
            attachments: compose.attachments.clone(),
        })
    }
    fn save_draft(&self) {
        if let Some(compose) = self.snapshot() {
            self.launch(Job::Save(compose));
        }
    }
    fn send(&self) {
        if let Some(compose) = self.snapshot() {
            self.launch(Job::Send(compose));
        }
    }
    fn discard(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() {
            return;
        }
        service.set_composing(false);
        service.set_to("".into());
        service.set_cc("".into());
        service.set_bcc("".into());
        service.set_subject("".into());
        service.set_body("".into());
        service.set_dirty(false);
        service.set_draft_id("".into());
        self.compose.replace(Compose::default());
        update_model(&self.compose_attachments_model, Vec::new());
        self.clear_mail();
        self.refresh();
    }
    fn remove_attachment(&self, index: i32) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() || !service.get_composing() {
            return;
        }
        let mut compose = self.compose.borrow_mut();
        if index >= 0 && (index as usize) < compose.attachments.len() {
            compose.attachments.remove(index as usize);
            update_model(
                &self.compose_attachments_model,
                attachment_rows(&compose.attachments),
            );
            service.set_dirty(true);
        }
    }
    fn pick_file(&self, owner: &Rc<dyn Fn() -> Option<HWND>>, kind: i32, index: i32) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if service.get_busy() {
            return;
        }
        let Some(owner) = owner() else {
            self.status("Fenêtre native pas encore prête.");
            return;
        };
        let attachment = if kind == 2 {
            self.mail
                .borrow()
                .as_ref()
                .and_then(|mail| mail.attachments.get(index as usize))
                .cloned()
        } else {
            None
        };
        if kind == 2 && attachment.is_none() {
            return;
        }
        match email_files::choose(owner, attachment.as_ref().map(|a| a.name.as_str())) {
            Ok(Some(path)) => self.launch(match kind {
                0 => Job::Configure(path),
                1 => Job::Attach(path),
                _ => Job::Download(path, attachment.expect("pièce jointe vérifiée")),
            }),
            Ok(None) => {}
            Err(error) => self.status(error),
        }
    }
    fn label_action(&self, action: i32, id: slint::SharedString) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if action != 0
            && !self
                .labels
                .borrow()
                .iter()
                .any(|l| l.id == id.as_str() && l.kind == "user")
        {
            return;
        }
        let (message, applied) = self
            .mail
            .borrow()
            .as_ref()
            .map(|m| (m.id.clone(), m.labels.iter().any(|l| l == id.as_str())))
            .unwrap_or_default();
        self.launch(Job::Label {
            action,
            id: id.to_string(),
            name: service.get_label_name().to_string(),
            message,
            applied,
        });
    }
    fn clear_mail(&self) {
        self.mail.borrow_mut().take();
        update_model(&self.attachments_model, Vec::new());
        if let Some(ui) = self.ui.upgrade() {
            let service = ui.global::<EmailService>();
            service.set_viewing(false);
            service.set_mail_subject("".into());
            service.set_mail_metadata("".into());
            service.set_mail_body("".into());
        }
    }
    fn show_mail(&self, mail: Mail) {
        if let Some(ui) = self.ui.upgrade() {
            let service = ui.global::<EmailService>();
            service.set_viewing(true);
            service.set_mail_subject(
                if mail.subject.is_empty() {
                    "(Sans objet)"
                } else {
                    &mail.subject
                }
                .into(),
            );
            let names = mail
                .labels
                .iter()
                .map(|id| {
                    self.labels
                        .borrow()
                        .iter()
                        .find(|l| &l.id == id)
                        .map(|l| l.name.clone())
                        .unwrap_or_else(|| id.clone())
                })
                .collect::<Vec<_>>()
                .join(", ");
            service.set_mail_metadata(
                format!(
                    "De : {}\nÀ : {}\nCc : {}\nDate : {}\nLibellés : {}",
                    mail.from, mail.to, mail.cc, mail.date, names
                )
                .into(),
            );
            service.set_mail_body(mail.body.as_str().into());
            service.set_mail_unread(mail.labels.iter().any(|l| l == "UNREAD"));
            service.set_mail_starred(mail.labels.iter().any(|l| l == "STARRED"));
            service.set_mail_trash(mail.labels.iter().any(|l| l == "TRASH"));
            service.set_mail_spam(mail.labels.iter().any(|l| l == "SPAM"));
            service.set_mail_draft(!mail.draft_id.is_empty());
            update_model(&self.attachments_model, attachment_rows(&mail.attachments));
        }
        self.mail.replace(Some(mail));
        self.sync_labels();
    }
    fn sync_labels(&self) {
        let mail = self.mail.borrow();
        update_model(
            &self.labels_model,
            self.labels
                .borrow()
                .iter()
                .filter(|l| l.kind == "user")
                .map(|l| EmailLabelRow {
                    id: l.id.as_str().into(),
                    name: l.name.as_str().into(),
                    applied: mail.as_ref().is_some_and(|m| m.labels.contains(&l.id)),
                })
                .collect(),
        );
    }
    fn update_mail_labels(&self, id: &str, labels: Vec<String>) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let mut current = self.mail.borrow_mut();
        let Some(mail) = current.as_mut().filter(|m| m.id == id) else {
            return;
        };
        mail.labels = labels;
        let service = ui.global::<EmailService>();
        service.set_mail_unread(mail.labels.iter().any(|l| l == "UNREAD"));
        service.set_mail_starred(mail.labels.iter().any(|l| l == "STARRED"));
        service.set_mail_trash(mail.labels.iter().any(|l| l == "TRASH"));
        service.set_mail_spam(mail.labels.iter().any(|l| l == "SPAM"));
        let names = mail
            .labels
            .iter()
            .map(|id| {
                self.labels
                    .borrow()
                    .iter()
                    .find(|l| &l.id == id)
                    .map(|l| l.name.clone())
                    .unwrap_or_else(|| id.clone())
            })
            .collect::<Vec<_>>()
            .join(", ");
        service.set_mail_metadata(
            format!(
                "De : {}\nÀ : {}\nCc : {}\nDate : {}\nLibellés : {}",
                mail.from, mail.to, mail.cc, mail.date, names
            )
            .into(),
        );
        let index = self.messages.borrow().iter().position(|m| m.id == id);
        if let Some(index) = index {
            self.messages.borrow_mut()[index].unread = service.get_mail_unread();
            if let Some(mut row) = self.messages_model.row_data(index) {
                row.unread = service.get_mail_unread();
                self.messages_model.set_row_data(index, row);
            }
        }
        drop(current);
        self.sync_labels();
    }
    fn finish(&self, reply: Reply) {
        if reply.serial != self.serial.get() {
            return;
        }
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let service = ui.global::<EmailService>();
        if reply.account != service.get_account().as_str() {
            return;
        }
        service.set_busy(false);
        service.set_connecting(false);
        match reply.result {
            Err(error) => self.status(error),
            Ok(Output::Accounts {
                accounts,
                selected,
                configured,
            }) => {
                update_model(
                    &self.accounts_model,
                    accounts.into_iter().map(Into::into).collect(),
                );
                service.set_configured(configured);
                if !selected.is_empty() {
                    self.choose_account(selected.into());
                } else {
                    service.set_account("".into());
                    service.set_account_index(0);
                    self.clear_mail();
                    update_model(&self.messages_model, Vec::new());
                    self.messages.borrow_mut().clear();
                    self.labels.borrow_mut().clear();
                    self.sync_labels();
                    service.set_label_name("".into());
                    service.set_next_page(false);
                    service.set_previous_page(false);
                    self.status(
                        "Configuration Google sauvegardée. Vous pouvez connecter un compte.",
                    );
                }
            }
            Ok(Output::Page(page, labels)) => {
                if let Some(labels) = labels {
                    self.labels.replace(labels);
                    self.sync_labels();
                }
                let target = self.pending_page.get();
                let mut pages = self.pages.borrow_mut();
                if target >= pages.len() {
                    pages.push(self.next.borrow().clone());
                }
                pages.truncate(target + 1);
                self.page_index.set(target);
                self.next.replace(page.next);
                service.set_next_page(!self.next.borrow().is_empty());
                service.set_previous_page(target > 0);
                update_model(
                    &self.messages_model,
                    page.messages
                        .iter()
                        .map(|m| EmailMessageRow {
                            id: m.id.as_str().into(),
                            subject: m.subject.as_str().into(),
                            from: m.from.as_str().into(),
                            date: m.date.as_str().into(),
                            snippet: m.snippet.as_str().into(),
                            unread: m.unread,
                        })
                        .collect(),
                );
                self.status(format!("{} · Page {} · {} messages. Lecture seule à l'ouverture ; utilisez Marquer lu si souhaité.", service.get_account(), target + 1, page.messages.len()));
                self.messages.replace(page.messages);
            }
            Ok(Output::Mail(mail)) => {
                self.show_mail(*mail);
                self.status("Email chargé. Aucun contenu distant exécuté ou chargé.");
            }
            Ok(Output::MessageLabels { id, labels }) => {
                self.update_mail_labels(&id, labels);
                self.status("Libellés du message actualisés sans recharger son contenu.");
            }
            Ok(Output::Changed) => {
                self.clear_mail();
                self.refresh();
            }
            Ok(Output::Saved(id)) => {
                self.compose.borrow_mut().draft_id = id.clone();
                service.set_draft_id(id.into());
                service.set_dirty(false);
                self.status(
                    "Brouillon sauvegardé dans Gmail. Vous pouvez continuer à le modifier.",
                );
            }
            Ok(Output::Sent) => {
                self.discard();
                self.status("Email envoyé. Actualisation de la boîte en cours…");
            }
            Ok(Output::Labels(labels)) => {
                self.labels.replace(labels);
                self.sync_labels();
                service.set_label_name("".into());
                self.status("Libellés Gmail actualisés.");
            }
            Ok(Output::Attachment(attachment)) => {
                let mut compose = self.compose.borrow_mut();
                if compose.attachments.len() >= 50
                    || compose
                        .attachments
                        .iter()
                        .map(|a| a.data.len())
                        .sum::<usize>()
                        + attachment.data.len()
                        > email_mime::MAX_ATTACHMENTS_BYTES
                {
                    self.status("Pièces jointes : 50 fichiers et 18 Mo au total maximum.");
                } else {
                    compose.attachments.push(attachment);
                    update_model(
                        &self.compose_attachments_model,
                        attachment_rows(&compose.attachments),
                    );
                    service.set_dirty(true);
                    self.status("Pièce jointe ajoutée. Pensez à sauvegarder le brouillon.");
                }
            }
            Ok(Output::Downloaded) => {
                self.status("Pièce jointe enregistrée. Aucun fichier ouvert automatiquement.")
            }
        }
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
fn run(store: &mut Store, identity: &str, job: Job, cancel: &AtomicBool) -> Result<Output, String> {
    let job = match job {
        Job::Configure(path) => {
            let bytes = zeroize::Zeroizing::new(email_files::read(&path, 64 * 1024)?);
            store.set_config(OAuthConfig::from_google_json(&bytes)?)?;
            return Ok(Output::Accounts {
                accounts: store.accounts(),
                selected: identity.into(),
                configured: true,
            });
        }
        Job::Connect => {
            let account = email_oauth::connect(store.config(), cancel)?;
            if cancel.load(Ordering::Relaxed) {
                return Err("Connexion Google annulée.".into());
            }
            let selected = account.email.clone();
            store.upsert(account)?;
            return Ok(Output::Accounts {
                accounts: store.accounts(),
                selected,
                configured: true,
            });
        }
        Job::Remove => {
            store.remove(identity)?;
            return Ok(Output::Accounts {
                accounts: store.accounts(),
                selected: store.accounts().first().cloned().unwrap_or_default(),
                configured: !store.config().client_id.is_empty(),
            });
        }
        Job::Attach(path) => return Ok(Output::Attachment(email_files::attachment(&path)?)),
        Job::Download(path, attachment) => {
            email_files::save(&path, &attachment)?;
            return Ok(Output::Downloaded);
        }
        job => job,
    };
    let mut account = store.account(identity)?;
    // Une rotation de jeton est enregistrée avant toute mutation distante.
    if email_oauth::refresh(&mut account)? {
        store.upsert(account.clone())?;
    }
    let gmail = Gmail::new(&account)?;
    match job {
        Job::List {
            folder,
            query,
            page,
            labels,
        } => Ok(Output::Page(
            gmail.list(&folder, &query, &page)?,
            if labels { Some(gmail.labels()?) } else { None },
        )),
        Job::Read { id, draft } => Ok(Output::Mail(Box::new(gmail.read(&id, &draft)?))),
        Job::Action {
            id,
            draft,
            action,
            toggle,
        } => {
            match action {
                1 | 2 | 6 => {
                    let label = match action {
                        1 => "UNREAD",
                        2 => "STARRED",
                        _ => "SPAM",
                    }
                    .to_string();
                    gmail.modify(
                        &id,
                        if toggle {
                            &[]
                        } else {
                            std::slice::from_ref(&label)
                        },
                        if toggle {
                            std::slice::from_ref(&label)
                        } else {
                            &[]
                        },
                    )?;
                }
                3 | 4 => gmail.trash(&id, action == 4)?,
                5 => gmail.modify(&id, &[], &["INBOX".into()])?,
                7 => gmail.delete_draft(&draft)?,
                _ => return Err("Action Email inconnue.".into()),
            }
            if matches!(action, 1 | 2 | 6) {
                let labels = gmail.message_labels(&id)?;
                return Ok(Output::MessageLabels { id, labels });
            }
            Ok(Output::Changed)
        }
        Job::Save(compose) => Ok(Output::Saved(gmail.save_draft(identity, &compose)?.0)),
        Job::Send(compose) => {
            gmail.send(identity, &compose)?;
            Ok(Output::Sent)
        }
        Job::Label {
            action,
            id,
            name,
            message,
            applied,
        } => {
            match action {
                0 => gmail.create_label(&name)?,
                1 => gmail.rename_label(&id, &name)?,
                2 => gmail.delete_label(&id)?,
                3 => {
                    gmail.modify(
                        &message,
                        if applied {
                            &[]
                        } else {
                            std::slice::from_ref(&id)
                        },
                        if applied {
                            std::slice::from_ref(&id)
                        } else {
                            &[]
                        },
                    )?;
                    let labels = gmail.message_labels(&message)?;
                    return Ok(Output::MessageLabels {
                        id: message,
                        labels,
                    });
                }
                _ => return Err("Action de libellé inconnue.".into()),
            }
            Ok(Output::Labels(gmail.labels()?))
        }
        _ => Err("Action Email invalide.".into()),
    }
}
fn attachment_rows(attachments: &[Attachment]) -> Vec<EmailAttachmentRow> {
    attachments
        .iter()
        .enumerate()
        .map(|(index, a)| EmailAttachmentRow {
            index: index as i32,
            name: a.name.as_str().into(),
            size: format!("{} octets", a.data.len()).into(),
        })
        .collect()
}
fn update_model<T: Clone + PartialEq + 'static>(model: &slint::VecModel<T>, rows: Vec<T>) {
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_controller_keeps_compose_draft_attachments_and_results_account_bound() {
        use slint::winit_030::winit::platform::windows::EventLoopBuilderExtWindows;
        let mut event_loop = slint::winit_030::winit::event_loop::EventLoop::<
            slint::winit_030::SlintEvent,
        >::with_user_event();
        event_loop.with_any_thread(true);
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name("software".into())
            .with_winit_event_loop_builder(event_loop)
            .select()
            .unwrap();
        let ui = BrowserWindow::new().unwrap();
        let folder = PathBuf::from(r"C:\Windows\Temp\opencode").join(format!(
            "email-controller-{}",
            email_oauth::random_key().unwrap()
        ));
        std::fs::create_dir(&folder).unwrap();
        let controller = Controller::new(&ui, folder.clone());
        let service = ui.global::<EmailService>();
        assert!(controller.allow_close(None));
        // Compte uniquement en mémoire : aucun lancement de tâche réseau.
        service.set_account("me@example.com".into());
        controller.show_mail(Mail {
            id: "m1".into(),
            draft_id: "d1".into(),
            thread_id: "t1".into(),
            to: "friend@example.com".into(),
            subject: "Draft".into(),
            body: "Saved text".into(),
            in_reply_to: "<reply@example.com>".into(),
            attachments: vec![Attachment {
                name: "test.txt".into(),
                data: vec![1, 2, 3].into(),
            }],
            ..Mail::default()
        });
        controller.start_compose(4);
        assert!(service.get_composing());
        assert!(!service.get_dirty());
        assert_eq!(service.get_draft_id(), "d1");
        service.set_body("Updated text".into());
        let snapshot = controller.snapshot().unwrap();
        assert_eq!(snapshot.body, "Updated text");
        assert_eq!(snapshot.draft_id, "d1");
        assert_eq!(snapshot.thread_id, "t1");
        assert_eq!(snapshot.in_reply_to, "<reply@example.com>");
        assert_eq!(snapshot.attachments.len(), 1);
        controller.remove_attachment(0);
        assert!(controller.snapshot().unwrap().attachments.is_empty());
        assert!(service.get_dirty());
        controller.serial.set(7);
        service.set_busy(true);
        assert!(!controller.allow_close(None));
        controller.finish(Reply {
            serial: 6,
            account: "me@example.com".into(),
            result: Ok(Output::Saved("stale".into())),
        });
        assert!(service.get_busy());
        assert_eq!(service.get_draft_id(), "d1");
        controller.finish(Reply {
            serial: 7,
            account: "other@example.com".into(),
            result: Ok(Output::Saved("wrong-account".into())),
        });
        assert!(service.get_busy());
        assert_eq!(service.get_draft_id(), "d1");
        controller.finish(Reply {
            serial: 7,
            account: "me@example.com".into(),
            result: Ok(Output::Saved("d2".into())),
        });
        assert!(!service.get_busy());
        assert_eq!(service.get_draft_id(), "d2");
        assert!(!service.get_dirty());
        assert!(!folder.join("email-accounts.json").exists());
        drop(controller);
        drop(ui);
        std::fs::remove_dir(folder).unwrap();
    }
}
