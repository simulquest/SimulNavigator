//! MIME entrant/sortant. Aucun HTML exécuté, aucune ressource distante chargée.
use crate::{downloads, email_oauth, email_store::valid_address};
use base64::{Engine, engine::general_purpose::STANDARD};
use mailparse::{MailAddr, MailHeaderMap, ParsedMail};

pub const MAX_MAIL_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_ATTACHMENTS_BYTES: usize = 18 * 1024 * 1024;
#[derive(Clone, Default)]
pub struct Attachment {
    pub name: String,
    pub data: std::sync::Arc<[u8]>,
}
#[derive(Clone, Default)]
pub struct Mail {
    pub id: String,
    pub draft_id: String,
    pub thread_id: String,
    pub labels: Vec<String>,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub reply_to: String,
    pub subject: String,
    pub date: String,
    pub body: String,
    pub message_id: String,
    pub in_reply_to: String,
    pub references: String,
    pub attachments: Vec<Attachment>,
}
#[derive(Clone, Default)]
pub struct Compose {
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub body: String,
    pub draft_id: String,
    pub thread_id: String,
    pub in_reply_to: String,
    pub references: String,
    pub attachments: Vec<Attachment>,
}
pub fn header(value: &str) -> String {
    let line = format!("X: {}\r\n", value.replace(['\r', '\n'], " "));
    mailparse::parse_header(line.as_bytes())
        .map(|(h, _)| h.get_value())
        .unwrap_or_else(|_| value.into())
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .take(8192)
        .collect()
}
pub fn parse(raw: &[u8]) -> Result<Mail, String> {
    if raw.len() > MAX_MAIL_BYTES {
        return Err("Email trop volumineux (25 Mo maximum).".into());
    }
    let parsed = mailparse::parse_mail(raw).map_err(|_| "Email MIME illisible.")?;
    let get = |name| {
        parsed
            .headers
            .get_first_value(name)
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control() || *c == '\t')
            .take(8192)
            .collect()
    };
    let mut mail = Mail {
        from: get("From"),
        to: get("To"),
        cc: get("Cc"),
        bcc: get("Bcc"),
        reply_to: get("Reply-To"),
        subject: get("Subject"),
        date: get("Date"),
        message_id: get("Message-ID"),
        in_reply_to: get("In-Reply-To"),
        references: get("References"),
        ..Mail::default()
    };
    let mut plain = Vec::new();
    let mut html = Vec::new();
    parts(&parsed, 0, &mut plain, &mut html, &mut mail.attachments)?;
    mail.body = if plain.is_empty() {
        html.into_iter()
            .map(|s| {
                html2text::from_read(s.as_bytes(), 100)
                    .unwrap_or_else(|_| "[Contenu HTML non lisible]".into())
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    } else {
        plain.join("\n\n")
    };
    if mail.body.len() > 2 * 1024 * 1024 {
        return Err("Texte de l'email trop volumineux (2 Mo maximum).".into());
    }
    Ok(mail)
}
fn parts(
    part: &ParsedMail<'_>,
    depth: usize,
    plain: &mut Vec<String>,
    html: &mut Vec<String>,
    attachments: &mut Vec<Attachment>,
) -> Result<(), String> {
    if depth > 30 {
        return Err("Structure MIME trop profonde.".into());
    }
    let disposition = part.get_content_disposition();
    let filename = disposition
        .params
        .get("filename")
        .or_else(|| part.ctype.params.get("name"));
    if filename.is_some() || disposition.disposition == mailparse::DispositionType::Attachment {
        if attachments.len() >= 50 {
            return Err("Plus de 50 pièces jointes dans cet email.".into());
        }
        let data = part.get_body_raw().map_err(|_| "Pièce jointe illisible.")?;
        if attachments.iter().map(|a| a.data.len()).sum::<usize>() + data.len() > MAX_MAIL_BYTES {
            return Err("Pièces jointes trop volumineuses.".into());
        }
        attachments.push(Attachment {
            name: downloads::safe_filename(
                filename.map(String::as_str).unwrap_or("piece-jointe.bin"),
            ),
            data: data.into(),
        });
    } else if !part.subparts.is_empty() {
        for child in &part.subparts {
            parts(child, depth + 1, plain, html, attachments)?;
        }
    } else if part.ctype.mimetype == "text/plain" || part.ctype.mimetype == "text/html" {
        let body = part.get_body().map_err(|_| "Texte de l'email illisible.")?;
        if body.len()
            + plain
                .iter()
                .chain(html.iter())
                .map(|s| s.len() + 2)
                .sum::<usize>()
            > 2 * 1024 * 1024
        {
            return Err("Texte de l'email trop volumineux.".into());
        }
        if part.ctype.mimetype == "text/plain" {
            plain.push(body);
        } else {
            html.push(body);
        }
    } else {
        let data = part.get_body_raw().map_err(|_| "Contenu MIME illisible.")?;
        if attachments.len() >= 50 {
            return Err("Trop de pièces jointes.".into());
        }
        if attachments.iter().map(|a| a.data.len()).sum::<usize>() + data.len() > MAX_MAIL_BYTES {
            return Err("Pièces jointes trop volumineuses.".into());
        }
        attachments.push(Attachment {
            name: "piece-jointe.bin".into(),
            data: data.into(),
        });
    }
    Ok(())
}
pub fn recipients(input: &str) -> Result<Vec<String>, String> {
    if input.trim().is_empty() {
        return Ok(Vec::new());
    }
    if input.len() > 8192 || input.chars().any(char::is_control) {
        return Err("Destinataires invalides.".into());
    }
    let addresses = mailparse::addrparse(input)
        .map_err(|_| "Adresses email invalides. Séparez-les par des virgules.")?;
    let mut result = Vec::new();
    for address in addresses.iter() {
        match address {
            MailAddr::Single(address) if valid_address(&address.addr) => {
                result.push(address.addr.clone())
            }
            _ => return Err("Adresse email invalide ou groupe non pris en charge.".into()),
        }
    }
    if result.len() > 100 {
        return Err("100 destinataires maximum.".into());
    }
    Ok(result)
}
pub fn reply(mail: &Mail, all: bool, own: &str) -> Result<Compose, String> {
    let sender = recipients(if mail.reply_to.is_empty() {
        &mail.from
    } else {
        &mail.reply_to
    })?;
    let mut to: Vec<_> = sender
        .into_iter()
        .filter(|s| !s.eq_ignore_ascii_case(own))
        .collect();
    let mut cc = Vec::new();
    if all {
        for address in recipients(&mail.to)?
            .into_iter()
            .chain(recipients(&mail.cc)?)
        {
            if !address.eq_ignore_ascii_case(own)
                && !to
                    .iter()
                    .chain(cc.iter())
                    .any(|s: &String| s.eq_ignore_ascii_case(&address))
            {
                cc.push(address);
            }
        }
    }
    if to.is_empty() {
        to = recipients(&mail.to)?;
    }
    let subject = if mail.subject.to_lowercase().starts_with("re:") {
        mail.subject.clone()
    } else {
        format!("Re: {}", mail.subject)
    };
    let id = safe_message_ids(&mail.message_id);
    let references = format!("{} {}", safe_message_ids(&mail.references), id)
        .trim()
        .into();
    Ok(Compose {
        to: to.join(", "),
        cc: cc.join(", "),
        subject,
        body: format!(
            "\n\nLe {}, {} a écrit :\n{}",
            mail.date,
            mail.from,
            mail.body
                .lines()
                .map(|line| format!("> {line}"))
                .collect::<Vec<_>>()
                .join("\n")
        ),
        thread_id: mail.thread_id.clone(),
        in_reply_to: id,
        references,
        ..Compose::default()
    })
}
fn safe_message_ids(input: &str) -> String {
    input
        .split_whitespace()
        .filter(|s| {
            s.len() <= 900
                && s.starts_with('<')
                && s.ends_with('>')
                && s[1..s.len() - 1]
                    .bytes()
                    .all(|b| b.is_ascii_graphic() && b != b'<' && b != b'>')
        })
        .take(30)
        .collect::<Vec<_>>()
        .join("\r\n ")
}
fn encoded_header(input: &str) -> String {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for c in input.chars() {
        if current.len() + c.len_utf8() > 42 {
            chunks.push(format!(
                "=?UTF-8?B?{}?=",
                STANDARD.encode(current.as_bytes())
            ));
            current.clear();
        }
        current.push(c);
    }
    if !current.is_empty() {
        chunks.push(format!(
            "=?UTF-8?B?{}?=",
            STANDARD.encode(current.as_bytes())
        ));
    }
    chunks.join("\r\n ")
}
fn append_encoded_body(output: &mut String, input: &[u8]) {
    // 57 octets donnent une ligne MIME de 76 caractères : pas de gros buffer intermédiaire.
    let mut buffer = [0u8; 76];
    for (index, chunk) in input.chunks(57).enumerate() {
        if index != 0 {
            output.push_str("\r\n");
        }
        let size = STANDARD
            .encode_slice(chunk, &mut buffer)
            .expect("buffer base64 dimensionné");
        output.push_str(std::str::from_utf8(&buffer[..size]).expect("base64 ASCII"));
    }
}
pub fn build(from: &str, compose: &Compose, sending: bool) -> Result<Vec<u8>, String> {
    if !valid_address(from) {
        return Err("Adresse d'expédition invalide.".into());
    }
    let to = recipients(&compose.to)?;
    let cc = recipients(&compose.cc)?;
    let bcc = recipients(&compose.bcc)?;
    if to.len() + cc.len() + bcc.len() > 100
        || (sending && to.is_empty() && cc.is_empty() && bcc.is_empty())
    {
        return Err("Indiquez au moins un destinataire valide (100 maximum).".into());
    }
    if compose.subject.len() > 8192 || compose.subject.chars().any(char::is_control) {
        return Err("Objet invalide : retour à la ligne interdit.".into());
    }
    if compose.body.len() > 2 * 1024 * 1024 {
        return Err("Message trop volumineux (2 Mo de texte maximum).".into());
    }
    if compose.attachments.len() > 50
        || compose
            .attachments
            .iter()
            .map(|a| a.data.len())
            .sum::<usize>()
            > MAX_ATTACHMENTS_BYTES
    {
        return Err("Pièces jointes : 50 fichiers et 18 Mo au total maximum.".into());
    }
    let boundary = format!("mini-nav-{}", email_oauth::random_key()?);
    let message_id = format!(
        "<{}@{}>",
        email_oauth::random_key()?,
        from.split_once('@').expect("adresse validée").1
    );
    let mut result = format!(
        "From: {from}\r\nTo: {}\r\nCc: {}\r\nBcc: {}\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: {message_id}\r\nMIME-Version: 1.0\r\n",
        to.join(",\r\n "),
        cc.join(",\r\n "),
        bcc.join(",\r\n "),
        encoded_header(&compose.subject),
        chrono::Utc::now().to_rfc2822()
    );
    let in_reply_to = safe_message_ids(&compose.in_reply_to);
    let references = safe_message_ids(&compose.references);
    if !in_reply_to.is_empty() {
        result.push_str(&format!("In-Reply-To: {in_reply_to}\r\n"));
    }
    if !references.is_empty() {
        result.push_str(&format!("References: {references}\r\n"));
    }
    if !compose.attachments.is_empty() {
        result.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n--{boundary}\r\n"
        ));
    }
    result.push_str(
        "Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n",
    );
    append_encoded_body(
        &mut result,
        compose
            .body
            .replace("\r\n", "\n")
            .replace('\n', "\r\n")
            .as_bytes(),
    );
    result.push_str("\r\n");
    for attachment in &compose.attachments {
        let name = downloads::safe_filename(&attachment.name);
        let filename: String = url::form_urlencoded::byte_serialize(name.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        result.push_str(&format!("--{boundary}\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename*=UTF-8''{filename}\r\nContent-Transfer-Encoding: base64\r\n\r\n"));
        append_encoded_body(&mut result, &attachment.data);
        result.push_str("\r\n");
    }
    if !compose.attachments.is_empty() {
        result.push_str(&format!("--{boundary}--\r\n"));
    }
    if result.len() > MAX_MAIL_BYTES {
        return Err("Email MIME trop volumineux (25 Mo maximum).".into());
    }
    Ok(result.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mime_roundtrip_preserves_unicode_and_attachments() {
        let compose = Compose {
            to: "Alice <alice@example.com>".into(),
            cc: "bob@example.com".into(),
            bcc: "secret@example.com".into(),
            subject: "Été et pièce jointe 🦀".repeat(8),
            body: "Bonjour\nÉté à Paris 🦀".into(),
            attachments: vec![Attachment {
                name: "été rapport.txt".into(),
                data: vec![0, 255, 1, 10].into(),
            }],
            ..Compose::default()
        };
        let raw = build("me@example.com", &compose, true).unwrap();
        let parsed = parse(&raw).unwrap();
        assert_eq!(parsed.subject, compose.subject);
        assert_eq!(parsed.to, "alice@example.com");
        assert_eq!(parsed.bcc, compose.bcc);
        assert_eq!(parsed.body.replace("\r\n", "\n"), compose.body);
        assert_eq!(parsed.attachments[0].name, "été rapport.txt");
        assert_eq!(parsed.attachments[0].data, compose.attachments[0].data);
    }
    #[test]
    fn outgoing_headers_reject_injection_and_invalid_recipients() {
        for to in [
            "bad",
            "a@example.com\r\nBcc: evil@example.com",
            "Group: a@example.com;",
        ] {
            assert!(recipients(to).is_err());
        }
        assert!(build("me@example.com", &Compose::default(), true).is_err());
        assert!(build("me@example.com", &Compose::default(), false).is_ok());
        let compose = Compose {
            to: "a@example.com".into(),
            subject: "x\r\nBcc: evil@example.com".into(),
            ..Compose::default()
        };
        assert!(build("me@example.com", &compose, true).is_err());
    }
    #[test]
    fn html_is_rendered_as_text_and_reply_all_excludes_own_account() {
        let mail = parse(b"From: Alice <alice@example.com>\r\nTo: me@example.com, bob@example.com\r\nCc: bob@example.com, carol@example.com\r\nSubject: Hello\r\nMessage-ID: <abc@example.com>\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>world</b></p><script>alert(1)</script><img src=\"https://example.com/track\">").unwrap();
        assert!(mail.body.contains("Hello"));
        assert!(!mail.body.contains("<script>"));
        let reply = reply(&mail, true, "me@example.com").unwrap();
        assert_eq!(reply.to, "alice@example.com");
        assert_eq!(reply.cc, "bob@example.com, carol@example.com");
        assert_eq!(reply.in_reply_to, "<abc@example.com>");
    }
}
