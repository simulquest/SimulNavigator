//! OAuth Google Desktop : navigateur système, PKCE S256, state aléatoire et loopback.
use crate::email_store::{Account, OAuthConfig, valid_address, valid_token};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{
    blocking::{Client, Response},
    redirect::Policy,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, PCWSTR, w},
};
use zeroize::{Zeroize, Zeroizing};

pub const SCOPE: &str = "https://www.googleapis.com/auth/gmail.modify";
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn client() -> Result<Client, String> {
    static CLIENT: std::sync::OnceLock<Result<Client, String>> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .pool_idle_timeout(Duration::from_secs(60))
                .pool_max_idle_per_host(4)
                .build()
                .map_err(|_| "Initialisation HTTPS impossible.".into())
        })
        .clone()
}
pub fn random_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    // SAFETY: buffer valide, générateur cryptographique système Windows sans handle.
    unsafe {
        BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
            .ok()
            .map_err(|_| "Générateur aléatoire Windows indisponible.")?;
    }
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
pub fn open_browser(address: &str) -> Result<(), String> {
    let url = url::Url::parse(address).map_err(|_| "Adresse invalide.")?;
    if url.scheme() != "https" {
        return Err("HTTPS requis pour ouvrir le navigateur système.".into());
    }
    // SAFETY: chaînes UTF-16 valides pendant l'appel. Aucun argument de commande ni shell.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(address),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(
            "Impossible d'ouvrir le navigateur système. Configurez un navigateur par défaut."
                .into(),
        );
    }
    Ok(())
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    expires_in: u64,
    #[serde(default)]
    scope: String,
    token_type: String,
}
impl Drop for TokenResponse {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}
pub fn json_response<T: serde::de::DeserializeOwned>(
    response: Response,
    limit: u64,
) -> Result<T, String> {
    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            400 => "Google a refusé la demande. Vérifiez la configuration OAuth ou les champs saisis.".into(),
            401 => "Autorisation expirée ou révoquée. Reconnectez ce compte Google.".into(),
            403 => "Accès Gmail refusé : activez l'API Gmail, vérifiez les autorisations et les utilisateurs de test.".into(),
            404 => "Message, brouillon ou libellé introuvable. Actualisez la boîte.".into(),
            429 => "Limite Gmail atteinte. Réessayez plus tard.".into(),
            code => format!("Google a renvoyé HTTP {code}. Aucun détail privé n'est affiché."),
        });
    }
    let mut bytes = Zeroizing::new(Vec::new());
    response
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Lecture de la réponse Google impossible.")?;
    if bytes.len() as u64 > limit {
        return Err("Réponse Google trop volumineuse.".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "Réponse Google incompatible.".into())
}
pub fn connect(config: OAuthConfig, cancel: &AtomicBool) -> Result<Account, String> {
    config.validate()?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|_| "Impossible d'écouter le retour OAuth local.")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Écoute OAuth indisponible.")?;
    let redirect = format!(
        "http://127.0.0.1:{}/oauth/callback",
        listener
            .local_addr()
            .map_err(|_| "Port OAuth indisponible.")?
            .port()
    );
    let verifier = Zeroizing::new(random_key()?);
    let state = Zeroizing::new(random_key()?);
    let url = authorization_url(&config.client_id, &redirect, &state, &verifier);
    open_browser(url.as_str())?;
    let started = Instant::now();
    let code = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Connexion Google annulée.".into());
        }
        if started.elapsed() > Duration::from_secs(300) {
            return Err("Connexion Google expirée après 5 minutes. Réessayez.".into());
        }
        match listener.accept() {
            Ok((mut stream, peer)) if peer.ip().is_loopback() => {
                if let Some(result) = callback(&mut stream, &redirect, &state) {
                    break Zeroizing::new(result?);
                }
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(_) => return Err("Retour de connexion Google impossible.".into()),
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("Connexion Google annulée.".into());
    }
    let client = client()?;
    let response = client
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", config.client_id.as_str()),
            ("client_secret", config.client_secret.as_str()),
            ("code", code.as_str()),
            ("code_verifier", verifier.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .map_err(|_| "Échange OAuth impossible. Vérifiez le réseau et réessayez.")?;
    let token: TokenResponse = json_response(response, 64 * 1024)?;
    if !token
        .scope
        .split_whitespace()
        .any(|scope| scope == SCOPE || scope == "https://mail.google.com/")
        || token.token_type != "Bearer"
        || !valid_token(&token.access_token)
        || !valid_token(&token.refresh_token)
    {
        return Err("L'autorisation de gestion Gmail n'a pas été accordée. Reconnectez le compte avec cette autorisation.".into());
    }
    let profile: serde_json::Value = json_response(
        client
            .get("https://gmail.googleapis.com/gmail/v1/users/me/profile")
            .bearer_auth(&token.access_token)
            .send()
            .map_err(|_| "Profil Gmail inaccessible.")?,
        64 * 1024,
    )?;
    let email = profile
        .get("emailAddress")
        .and_then(|v| v.as_str())
        .filter(|s| valid_address(s))
        .ok_or("Adresse Gmail du compte introuvable.")?;
    Ok(Account {
        email: email.into(),
        client: config,
        access_token: token.access_token.clone(),
        refresh_token: token.refresh_token.clone(),
        expires_at: now().saturating_add(token.expires_in.min(86400)),
    })
}
pub fn refresh(account: &mut Account) -> Result<bool, String> {
    if account.expires_at > now().saturating_add(60) {
        return Ok(false);
    }
    let response = client()?
        .post("https://oauth2.googleapis.com/token")
        .form(&[
            ("client_id", account.client.client_id.as_str()),
            ("client_secret", account.client.client_secret.as_str()),
            ("refresh_token", account.refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .map_err(|_| "Renouvellement Google impossible. Vérifiez le réseau.")?;
    let token: TokenResponse = json_response(response, 64 * 1024)
        .map_err(|_| "Autorisation Google non renouvelable. Reconnectez ce compte.")?;
    if token.token_type != "Bearer" || !valid_token(&token.access_token) {
        return Err("Autorisation Google invalide. Reconnectez ce compte.".into());
    }
    account.access_token.zeroize();
    account.access_token = token.access_token.clone();
    if !token.refresh_token.is_empty() {
        account.refresh_token.zeroize();
        account.refresh_token = token.refresh_token.clone();
    }
    account.expires_at = now().saturating_add(token.expires_in.min(86400));
    Ok(true)
}
pub fn authorization_url(client_id: &str, redirect: &str, state: &str, verifier: &str) -> url::Url {
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
        .expect("URL Google constante");
    url.query_pairs_mut().extend_pairs([
        ("client_id", client_id),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
        ("prompt", "consent select_account"),
    ]);
    url
}
fn callback(stream: &mut TcpStream, redirect: &str, state: &str) -> Option<Result<String, String>> {
    // Les sockets acceptées peuvent hériter du mode non bloquant sous Windows.
    stream.set_nonblocking(false).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let mut request = Zeroizing::new(Vec::new());
    let mut block = [0u8; 1024];
    let started = Instant::now();
    while request.len() < 8192 {
        if started.elapsed() > Duration::from_secs(3) {
            return None;
        }
        let n = stream.read(&mut block).ok()?;
        if n == 0 {
            return None;
        }
        request.extend_from_slice(&block[..n]);
        if request.windows(4).any(|s| s == b"\r\n\r\n") {
            break;
        }
    }
    if !request.windows(4).any(|s| s == b"\r\n\r\n") {
        return None;
    }
    let text = std::str::from_utf8(&request).ok()?;
    let result = parse_callback(text, redirect, state);
    let accepted = result.is_some();
    let body = if accepted {
        "Connexion recue. Vous pouvez fermer cette page et revenir dans SimulNavigator. L'application termine la verification."
    } else {
        "Retour OAuth refuse."
    };
    let response = format!(
        "HTTP/1.1 {}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        if accepted {
            "200 OK"
        } else {
            "400 Bad Request"
        },
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes());
    result
}
pub fn parse_callback(
    request: &str,
    redirect: &str,
    state: &str,
) -> Option<Result<String, String>> {
    if request.len() > 8192 {
        return None;
    }
    let mut words = request.lines().next()?.split_whitespace();
    if words.next()? != "GET" {
        return None;
    }
    let target = words.next()?;
    if !target.starts_with("/oauth/callback?")
        || target.contains('#')
        || words.next()? != "HTTP/1.1"
        || words.next().is_some()
    {
        return None;
    }
    let base = url::Url::parse(redirect).ok()?;
    let host = format!("127.0.0.1:{}", base.port()?);
    let hosts: Vec<_> = request
        .lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| key.eq_ignore_ascii_case("host"))
        .collect();
    if hosts.len() != 1 || hosts[0].1.trim() != host {
        return None;
    }
    let url = base.join(target).ok()?;
    let pairs: Vec<_> = url.query_pairs().collect();
    let states: Vec<_> = pairs.iter().filter(|(key, _)| key == "state").collect();
    if states.len() != 1 || states[0].1 != state {
        return None;
    }
    if pairs.iter().any(|(key, _)| key == "error") {
        return Some(Err("Vous avez refusé ou annulé l'accès Google.".into()));
    }
    let codes: Vec<_> = pairs.iter().filter(|(key, _)| key == "code").collect();
    if codes.len() != 1 || codes[0].1.is_empty() || codes[0].1.len() > 4096 {
        return None;
    }
    Some(Ok(codes[0].1.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pkce_matches_rfc7636_and_does_not_expose_verifier() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let url = authorization_url(
            "test.apps.googleusercontent.com",
            "http://127.0.0.1:12345/oauth/callback",
            "state",
            verifier,
        );
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(
            pairs["code_challenge"],
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(pairs["code_challenge_method"], "S256");
        assert_eq!(pairs["scope"], SCOPE);
        assert!(!url.as_str().contains(verifier));
        assert_eq!(url.host_str(), Some("accounts.google.com"));
    }
    #[test]
    fn oauth_callback_checks_state_host_route_and_duplicates() {
        let redirect = "http://127.0.0.1:12345/oauth/callback";
        let request = |query: &str| {
            format!("GET /oauth/callback?{query} HTTP/1.1\r\nHost: 127.0.0.1:12345\r\n\r\n")
        };
        assert_eq!(
            parse_callback(&request("state=abc&code=code-test"), redirect, "abc")
                .unwrap()
                .unwrap(),
            "code-test"
        );
        assert!(
            parse_callback(&request("state=abc&error=access_denied"), redirect, "abc")
                .unwrap()
                .is_err()
        );
        for query in [
            "state=wrong&code=test",
            "state=abc&state=abc&code=test",
            "state=abc&code=x&code=y",
            "state=abc&code=",
            "code=test",
            "state=abc&code=x#bad",
        ] {
            assert!(parse_callback(&request(query), redirect, "abc").is_none());
        }
        for request in [
            request("state=abc&code=test").replace("Host: 127.0.0.1:12345", "Host: evil.example"),
            request("state=abc&code=test").replace("GET", "POST"),
            request("state=abc&code=test").replace("Host: ", "Host: evil\r\nHost: "),
        ] {
            assert!(parse_callback(&request, redirect, "abc").is_none());
        }
    }
    #[test]
    fn random_verifiers_have_required_length_and_are_unique() {
        let first = random_key().unwrap();
        let second = random_key().unwrap();
        assert_eq!(first.len(), 43);
        assert_ne!(first, second);
        assert!(
            first
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        );
    }
    #[test]
    fn callback_reads_fragmented_requests_on_windows_nonblocking_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let redirect = format!("http://{address}/oauth/callback");
        let server = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("Écoute de test interrompue : {e}"),
                }
            };
            callback(&mut stream, &redirect, "state-test")
        });
        let mut client = TcpStream::connect(address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        client
            .write_all(b"GET /oauth/callback?state=state-test&code=code-test HTTP/1.1\r\n")
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        client
            .write_all(format!("Host: {address}\r\n\r\n").as_bytes())
            .unwrap();
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(!response.contains("code-test"));
        assert_eq!(server.join().unwrap().unwrap().unwrap(), "code-test");
    }
}
