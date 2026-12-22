//! API Gmail. Requêtes HTTPS fixes, sans redirection ni relance d'une mutation.
use crate::{
    email_mime::{self, Compose, Mail},
    email_oauth,
    email_store::Account,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Method, blocking::Client};
use serde::Deserialize;
use serde_json::{Value, json};

const BASE: &str = "https://gmail.googleapis.com/gmail/v1/users/me/";
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Label {
    pub id: String,
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: String,
}
#[derive(Clone, Default)]
pub struct Summary {
    pub id: String,
    pub draft_id: String,
    pub subject: String,
    pub from: String,
    pub date: String,
    pub snippet: String,
    pub unread: bool,
}
#[derive(Default)]
pub struct Page {
    pub messages: Vec<Summary>,
    pub next: String,
}
pub struct Gmail {
    client: Client,
    token: String,
    base: String,
}
impl Drop for Gmail {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.token.zeroize();
    }
}
impl Gmail {
    pub fn new(account: &Account) -> Result<Self, String> {
        Ok(Self {
            client: email_oauth::client()?,
            token: account.access_token.clone(),
            base: BASE.into(),
        })
    }
    fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<Value, String> {
        let mut request = self
            .client
            .request(method.clone(), format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .query(query);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().map_err(|_| if method == Method::GET { "Gmail inaccessible. Vérifiez le réseau." } else { "Réponse Gmail non reçue. L'action a pu être appliquée : actualisez Gmail avant de réessayer, surtout pour un envoi." })?;
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        email_oauth::json_response(response, 40 * 1024 * 1024)
    }
    pub fn labels(&self) -> Result<Vec<Label>, String> {
        let value = self.request(Method::GET, "labels", &[], None)?;
        let mut labels: Vec<Label> =
            serde_json::from_value(value.get("labels").cloned().unwrap_or_else(|| json!([])))
                .map_err(|_| "Libellés Gmail illisibles.")?;
        labels.sort_by_key(|l| (l.kind != "system", l.name.to_lowercase()));
        Ok(labels)
    }
    pub fn list(&self, folder: &str, query: &str, page: &str) -> Result<Page, String> {
        if query.len() > 4096 || page.len() > 8192 {
            return Err("Recherche ou pagination trop longue.".into());
        }
        let drafts = folder == "DRAFT";
        let mut params = vec![("maxResults", "20"), ("pageToken", page), ("q", query)];
        if !drafts {
            params.push((
                "includeSpamTrash",
                if folder == "TRASH" || folder == "SPAM" || folder == "ALL" {
                    "true"
                } else {
                    "false"
                },
            ));
            if folder != "ALL" && folder != "ARCHIVE" {
                params.push(("labelIds", folder));
            }
        }
        let archive_query;
        if folder == "ARCHIVE" {
            archive_query = format!("-in:inbox -in:trash -in:spam {query}");
            params.retain(|(key, _)| *key != "q");
            params.push(("q", &archive_query));
        }
        let value = self.request(
            Method::GET,
            if drafts { "drafts" } else { "messages" },
            &params,
            None,
        )?;
        let entries = value
            .get(if drafts { "drafts" } else { "messages" })
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut indexed = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..entries.len().min(4))
                .map(|worker| {
                    scope.spawn(move || -> Result<Vec<(usize, Summary)>, String> {
                        let mut batch = Vec::new();
                        for (index, entry) in entries.iter().enumerate().skip(worker).step_by(4) {
                            let id = if drafts {
                                entry.get("message").and_then(|m| m.get("id"))
                            } else {
                                entry.get("id")
                            }
                            .and_then(Value::as_str)
                            .ok_or("Identifiant Gmail manquant.")?;
                            let metadata = self.request(
                                Method::GET,
                                &format!("messages/{}", segment(id)?),
                                &[
                                    ("format", "metadata"),
                                    ("metadataHeaders", "Subject"),
                                    ("metadataHeaders", "From"),
                                    ("metadataHeaders", "Date"),
                                ],
                                None,
                            )?;
                            batch.push((
                                index,
                                summary(
                                    &metadata,
                                    if drafts {
                                        entry.get("id").and_then(Value::as_str).unwrap_or_default()
                                    } else {
                                        ""
                                    },
                                )?,
                            ));
                        }
                        Ok(batch)
                    })
                })
                .collect();
            let mut results = Vec::new();
            for job in jobs {
                results.extend(
                    job.join()
                        .map_err(|_| "Lecture Gmail interrompue.".to_string())??,
                );
            }
            Ok::<_, String>(results)
        })?;
        indexed.sort_by_key(|(index, _)| *index);
        let messages = indexed.into_iter().map(|(_, message)| message).collect();
        Ok(Page {
            messages,
            next: value
                .get("nextPageToken")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
        })
    }
    pub fn read(&self, id: &str, draft_id: &str) -> Result<Mail, String> {
        let value = self.request(
            Method::GET,
            &format!("messages/{}", segment(id)?),
            &[("format", "raw")],
            None,
        )?;
        let raw = value
            .get("raw")
            .and_then(Value::as_str)
            .ok_or("Contenu Gmail manquant.")?;
        let decoded = URL_SAFE_NO_PAD
            .decode(raw.trim_end_matches('='))
            .map_err(|_| "Encodage Gmail illisible.")?;
        let mut mail = email_mime::parse(&decoded)?;
        mail.id = id.into();
        mail.draft_id = draft_id.into();
        mail.thread_id = value
            .get("threadId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into();
        mail.labels = label_ids(&value);
        if mail.draft_id.is_empty() && mail.labels.iter().any(|label| label == "DRAFT") {
            mail.draft_id = self.draft_id_for_message(id)?;
        }
        Ok(mail)
    }
    fn draft_id_for_message(&self, message_id: &str) -> Result<String, String> {
        let mut page = String::new();
        // Un brouillon trouvé hors de son dossier garde son ID stable (distinct de celui du message).
        for _ in 0..20 {
            let value = self.request(
                Method::GET,
                "drafts",
                &[("maxResults", "500"), ("pageToken", &page)],
                None,
            )?;
            if let Some(draft) = value
                .get("drafts")
                .and_then(Value::as_array)
                .and_then(|drafts| {
                    drafts.iter().find(|draft| {
                        draft
                            .get("message")
                            .and_then(|m| m.get("id"))
                            .and_then(Value::as_str)
                            == Some(message_id)
                    })
                })
            {
                return draft
                    .get("id")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .ok_or_else(|| "Identifiant de brouillon absent.".into());
            }
            page = value
                .get("nextPageToken")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into();
            if page.is_empty() {
                break;
            }
        }
        Err("Brouillon introuvable ou modifié depuis la recherche. Actualisez le dossier Brouillons.".into())
    }
    pub fn modify(&self, id: &str, add: &[String], remove: &[String]) -> Result<(), String> {
        self.request(
            Method::POST,
            &format!("messages/{}/modify", segment(id)?),
            &[],
            Some(json!({"addLabelIds": add, "removeLabelIds": remove})),
        )?;
        Ok(())
    }
    pub fn message_labels(&self, id: &str) -> Result<Vec<String>, String> {
        let value = self.request(
            Method::GET,
            &format!("messages/{}", segment(id)?),
            &[("format", "minimal"), ("fields", "id,labelIds")],
            None,
        )?;
        Ok(label_ids(&value))
    }
    pub fn trash(&self, id: &str, restore: bool) -> Result<(), String> {
        self.request(
            Method::POST,
            &format!(
                "messages/{}/{}",
                segment(id)?,
                if restore { "untrash" } else { "trash" }
            ),
            &[],
            Some(json!({})),
        )?;
        Ok(())
    }
    pub fn save_draft(&self, from: &str, compose: &Compose) -> Result<(String, String), String> {
        let message = raw_message(from, compose, false)?;
        let value = if compose.draft_id.is_empty() {
            self.request(
                Method::POST,
                "drafts",
                &[],
                Some(json!({"message": message})),
            )?
        } else {
            self.request(
                Method::PUT,
                &format!("drafts/{}", segment(&compose.draft_id)?),
                &[],
                Some(json!({"id": compose.draft_id, "message": message})),
            )?
        };
        Ok((
            value
                .get("id")
                .and_then(Value::as_str)
                .ok_or(
                    "Brouillon sauvegardé mais identifiant absent. Actualisez avant de réessayer.",
                )?
                .into(),
            value
                .get("message")
                .and_then(|m| m.get("id"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
        ))
    }
    pub fn send(&self, from: &str, compose: &Compose) -> Result<(), String> {
        let message = raw_message(from, compose, true)?;
        if compose.draft_id.is_empty() {
            self.request(Method::POST, "messages/send", &[], Some(message))?;
        } else {
            self.request(
                Method::POST,
                "drafts/send",
                &[],
                Some(json!({"id": compose.draft_id, "message": message})),
            )?;
        }
        Ok(())
    }
    pub fn delete_draft(&self, id: &str) -> Result<(), String> {
        self.request(
            Method::DELETE,
            &format!("drafts/{}", segment(id)?),
            &[],
            None,
        )?;
        Ok(())
    }
    pub fn create_label(&self, name: &str) -> Result<(), String> {
        validate_label_name(name)?;
        self.request(Method::POST, "labels", &[], Some(json!({"name": name.trim(), "labelListVisibility": "labelShow", "messageListVisibility": "show"})))?;
        Ok(())
    }
    pub fn rename_label(&self, id: &str, name: &str) -> Result<(), String> {
        validate_label_name(name)?;
        self.request(
            Method::PATCH,
            &format!("labels/{}", segment(id)?),
            &[],
            Some(json!({"name": name.trim()})),
        )?;
        Ok(())
    }
    pub fn delete_label(&self, id: &str) -> Result<(), String> {
        self.request(
            Method::DELETE,
            &format!("labels/{}", segment(id)?),
            &[],
            None,
        )?;
        Ok(())
    }
}
fn raw_message(from: &str, compose: &Compose, sending: bool) -> Result<Value, String> {
    let raw = email_mime::build(from, compose, sending)?;
    let mut message = json!({"raw": URL_SAFE_NO_PAD.encode(raw)});
    if !compose.thread_id.is_empty() {
        message["threadId"] = compose.thread_id.clone().into();
    }
    Ok(message)
}
pub fn segment(input: &str) -> Result<&str, String> {
    if input.is_empty()
        || input.len() > 512
        || !input
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err("Identifiant Gmail invalide.".into());
    }
    Ok(input)
}
fn label_ids(value: &Value) -> Vec<String> {
    value
        .get("labelIds")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}
fn summary(value: &Value, draft_id: &str) -> Result<Summary, String> {
    let get = |name: &str| {
        value
            .get("payload")
            .and_then(|p| p.get("headers"))
            .and_then(Value::as_array)
            .and_then(|headers| {
                headers.iter().find(|h| {
                    h.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                })
            })
            .and_then(|h| h.get("value"))
            .and_then(Value::as_str)
            .map(email_mime::header)
            .unwrap_or_default()
    };
    Ok(Summary {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .ok_or("Identifiant Gmail absent.")?
            .into(),
        draft_id: draft_id.into(),
        subject: get("Subject"),
        from: get("From"),
        date: get("Date"),
        snippet: html2text::from_read(
            value
                .get("snippet")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .as_bytes(),
            100,
        )
        .unwrap_or_default(),
        unread: label_ids(value).iter().any(|l| l == "UNREAD"),
    })
}
pub fn validate_label_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.len() > 225 || name.chars().any(char::is_control) {
        return Err("Nom de libellé invalide (225 octets maximum).".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn api_identifiers_cannot_change_request_paths() {
        for value in [
            "",
            "../messages",
            "abc?x=1",
            "abc/def",
            "https://evil",
            "abc\r\n",
        ] {
            assert!(segment(value).is_err());
        }
        assert_eq!(segment("Label_12-ab").unwrap(), "Label_12-ab");
    }
    #[test]
    fn metadata_decodes_unicode_and_unread_state() {
        let value = json!({"id":"abc", "labelIds":["INBOX","UNREAD"], "payload":{"headers":[{"name":"Subject","value":"=?UTF-8?B?w6l0w6k=?="},{"name":"From","value":"alice@example.com"}]}, "snippet":"Hello &amp; world"});
        let row = summary(&value, "draft1").unwrap();
        assert_eq!(row.subject, "été");
        assert_eq!(row.draft_id, "draft1");
        assert!(row.unread);
        assert!(row.snippet.contains("Hello & world"));
    }

    // Endpoint substituable exclusivement ici, jamais par une variable d'environnement en production.
    type CapturedRequest = (String, String, Value);
    fn server(
        replies: Vec<(u16, Value)>,
    ) -> (Gmail, std::thread::JoinHandle<Vec<CapturedRequest>>) {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            time::{Duration, Instant},
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!(
            "http://{}/gmail/v1/users/me/",
            listener.local_addr().unwrap()
        );
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in replies {
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            std::thread::sleep(Duration::from_millis(5))
                        }
                        Err(_) => panic!("Requête de test non reçue"),
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let header_end;
                loop {
                    let mut block = [0u8; 4096];
                    let n = stream.read(&mut block).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&block[..n]);
                    if let Some(end) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
                        header_end = end + 4;
                        break;
                    }
                }
                let headers = String::from_utf8_lossy(&bytes[..header_end]).into_owned();
                let get = |key: &str| {
                    headers
                        .lines()
                        .filter_map(|line| line.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case(key))
                        .map(|(_, v)| v.trim().to_string())
                        .unwrap_or_default()
                };
                let length = get("content-length").parse::<usize>().unwrap_or(0);
                while bytes.len() < header_end + length {
                    let mut block = [0u8; 4096];
                    let n = stream.read(&mut block).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&block[..n]);
                }
                requests.push((
                    headers.lines().next().unwrap().to_string(),
                    get("authorization"),
                    if length > 0 {
                        serde_json::from_slice(&bytes[header_end..header_end + length]).unwrap()
                    } else {
                        Value::Null
                    },
                ));
                let payload = if status == 204 {
                    Vec::new()
                } else {
                    serde_json::to_vec(&body).unwrap()
                };
                let location = if (300..400).contains(&status) {
                    "Location: /do-not-follow\r\n"
                } else {
                    ""
                };
                write!(stream, "HTTP/1.1 {status} Test\r\n{location}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", payload.len()).unwrap();
                stream.write_all(&payload).unwrap();
            }
            requests
        });
        (
            Gmail {
                client: Client::builder()
                    .no_proxy()
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(Duration::from_secs(3))
                    .build()
                    .unwrap(),
                token: "fake-test-token".into(),
                base,
            },
            handle,
        )
    }
    #[test]
    fn gmail_protocol_covers_listing_read_drafts_and_mutations_without_implicit_send() {
        let raw = b"From: alice@example.com\r\nTo: me@example.com\r\nSubject: Test\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello";
        let (gmail, server) = server(vec![
            (
                200,
                json!({"messages":[{"id":"m1"}],"nextPageToken":"page2"}),
            ),
            (
                200,
                json!({"id":"m1","labelIds":["UNREAD"],"payload":{"headers":[{"name":"Subject","value":"Test"}]}}),
            ),
            (
                200,
                json!({"id":"m1","raw":URL_SAFE_NO_PAD.encode(raw),"labelIds":["INBOX","UNREAD"],"threadId":"t1"}),
            ),
            (200, json!({"id":"d1","message":{"id":"dm1"}})),
            (200, json!({"id":"d1","message":{"id":"dm2"}})),
            (200, json!({"id":"sent1"})),
            (200, json!({})),
            (200, json!({})),
            (200, json!({})),
            (200, json!({"id":"Label_1"})),
            (200, json!({"id":"Label_1"})),
            (204, Value::Null),
            (204, Value::Null),
        ]);
        let page = gmail.list("INBOX", "from:alice@example.com", "").unwrap();
        assert_eq!(page.next, "page2");
        assert_eq!(page.messages.len(), 1);
        let mail = gmail.read("m1", "").unwrap();
        assert_eq!(mail.body, "Hello");
        assert_eq!(mail.thread_id, "t1");
        let mut compose = Compose {
            to: "friend@example.com".into(),
            subject: "New subject".into(),
            body: "draft text".into(),
            ..Compose::default()
        };
        compose.draft_id = gmail.save_draft("me@example.com", &compose).unwrap().0;
        compose.body = "updated text".into();
        gmail.save_draft("me@example.com", &compose).unwrap();
        gmail.send("me@example.com", &compose).unwrap();
        gmail
            .modify("m1", &["STARRED".into()], &["UNREAD".into()])
            .unwrap();
        gmail.trash("m1", false).unwrap();
        gmail.trash("m1", true).unwrap();
        gmail.create_label("Work").unwrap();
        gmail.rename_label("Label_1", "Work 2").unwrap();
        gmail.delete_label("Label_1").unwrap();
        gmail.delete_draft("d1").unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 13);
        assert!(
            requests
                .iter()
                .all(|(_, token, _)| token == "Bearer fake-test-token")
        );
        assert!(
            requests[0]
                .0
                .starts_with("GET /gmail/v1/users/me/messages?")
        );
        assert!(requests[0].0.contains("labelIds=INBOX"));
        assert!(requests[0].0.contains("from%3Aalice%40example.com"));
        assert!(requests[2].0.contains("format=raw"));
        assert!(requests[3].0.starts_with("POST /gmail/v1/users/me/drafts "));
        assert!(
            requests[4]
                .0
                .starts_with("PUT /gmail/v1/users/me/drafts/d1 ")
        );
        assert!(
            requests[5]
                .0
                .starts_with("POST /gmail/v1/users/me/drafts/send ")
        );
        assert_eq!(requests[5].2["id"], "d1");
        let sent_raw = URL_SAFE_NO_PAD
            .decode(requests[5].2["message"]["raw"].as_str().unwrap())
            .unwrap();
        assert_eq!(email_mime::parse(&sent_raw).unwrap().body, "updated text");
        assert_eq!(
            requests[6].2,
            json!({"addLabelIds":["STARRED"],"removeLabelIds":["UNREAD"]})
        );
        assert!(requests[7].0.contains("/m1/trash"));
        assert!(requests[8].0.contains("/m1/untrash"));
    }
    #[test]
    fn direct_send_is_account_bound_and_http_errors_do_not_expose_private_body() {
        let (mut gmail, server) = server(vec![
            (200, json!({"id":"sent"})),
            (403, json!({"private":"SECRET-DO-NOT-DISPLAY"})),
        ]);
        gmail.token = "fake-account-b-token".into();
        gmail
            .send(
                "account-b@example.com",
                &Compose {
                    to: "friend@example.com".into(),
                    body: "Hello".into(),
                    ..Compose::default()
                },
            )
            .unwrap();
        let error = gmail.labels().unwrap_err();
        assert!(!error.contains("SECRET-DO-NOT-DISPLAY"));
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].1, "Bearer fake-account-b-token");
        let raw = URL_SAFE_NO_PAD
            .decode(requests[0].2["raw"].as_str().unwrap())
            .unwrap();
        assert_eq!(
            email_mime::parse(&raw).unwrap().from,
            "account-b@example.com"
        );
    }
    #[test]
    fn draft_listing_uses_stable_draft_ids_and_pagination() {
        let (gmail, server) = server(vec![
            (200, json!({"drafts":[{"id":"d1","message":{"id":"m1"}}]})),
            (200, json!({"id":"m1","payload":{"headers":[]}})),
        ]);
        let page = gmail.list("DRAFT", "", "next-token").unwrap();
        assert_eq!(page.messages[0].draft_id, "d1");
        assert_eq!(page.messages[0].id, "m1");
        let requests = server.join().unwrap();
        assert!(requests[0].0.starts_with("GET /gmail/v1/users/me/drafts?"));
        assert!(requests[0].0.contains("pageToken=next-token"));
    }
    #[test]
    fn draft_opened_from_all_mail_resolves_its_stable_id() {
        let raw =
            b"From: me@example.com\r\nTo: friend@example.com\r\nSubject: Draft\r\n\r\nSaved text";
        let (gmail, server) = server(vec![
            (
                200,
                json!({"id":"m1", "raw":URL_SAFE_NO_PAD.encode(raw), "labelIds":["DRAFT"]}),
            ),
            (200, json!({"drafts":[{"id":"d1","message":{"id":"m1"}}]})),
        ]);
        let mail = gmail.read("m1", "").unwrap();
        assert_eq!(mail.draft_id, "d1");
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].0.contains("/drafts?"));
    }
    #[test]
    fn failed_mutations_and_redirects_are_not_retried_or_followed() {
        let (gmail, server) = server(vec![
            (500, json!({"private": "PRIVATE-MAIL-CONTENT"})),
            (307, json!({})),
        ]);
        let compose = Compose {
            to: "friend@example.com".into(),
            body: "Test".into(),
            ..Compose::default()
        };
        let error = gmail.send("me@example.com", &compose).unwrap_err();
        assert!(error.contains("HTTP 500"));
        assert!(!error.contains("PRIVATE-MAIL-CONTENT"));
        assert!(
            gmail
                .send("me@example.com", &compose)
                .unwrap_err()
                .contains("HTTP 307")
        );
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|request| {
            request
                .0
                .starts_with("POST /gmail/v1/users/me/messages/send ")
        }));
    }
}
