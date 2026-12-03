use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

pub const REDIRECT: &str = "http://127.0.0.1:8898/callback";
pub const EXPIRED: &str = "Your Spotify library connection expired. Disconnect and connect again.";
pub type Result<T> = std::result::Result<T, String>;

pub fn http() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder().tls_config(tls).https_only(true).max_redirects(0)
        .http_status_as_error(false).timeout_global(Some(Duration::from_secs(12))).build().into()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub client_id: String,
    refresh: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<crate::catalog::Row>,
    #[serde(skip)]
    bearer: String,
    #[serde(skip)]
    until: u64,
}

#[derive(Deserialize)]
struct Token { access_token: String, refresh_token: Option<String>, expires_in: u64 }

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

fn secret() -> Result<String> {
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|_| "Couldn't start a secure login.")?;
    Ok(URL_SAFE_NO_PAD.encode(random))
}

fn exchange(client: &ureq::Agent, form: &[(&str, &str)]) -> Result<Token> {
    exchange_at(client, "https://accounts.spotify.com/api/token", form)
}

fn exchange_at(client: &ureq::Agent, endpoint: &str, form: &[(&str, &str)]) -> Result<Token> {
    let mut reply = client.post(endpoint).send_form(form.iter().copied())
        .map_err(|_| "Couldn't reach Spotify. Check your connection and try again.")?;
    match reply.status().as_u16() {
        200 => {
            let bytes = reply.body_mut().with_config().limit(64 * 1024).read_to_vec().map_err(|_| "Incomplete login reply.")?;
            serde_json::from_slice(&bytes).map_err(|_| "Unexpected login reply from Spotify.".into())
        }
        400 | 401 => Err(EXPIRED.into()),
        _ => Err("Spotify couldn't finish authorization. Try again later.".into()),
    }
}

impl Account {
    pub fn needs_save(&self, other: &Self) -> bool { self.refresh != other.refresh || self.client_id != other.client_id }

    fn accept(&mut self, token: Token) -> Result<()> {
        if token.access_token.is_empty() { return Err("Spotify returned an empty token.".into()); }
        if let Some(refresh) = token.refresh_token { self.refresh = refresh; }
        if self.refresh.is_empty() { return Err("Spotify didn't grant persistent library access.".into()); }
        self.bearer = token.access_token;
        self.until = now().saturating_add(token.expires_in);
        Ok(())
    }

    pub fn bearer(&mut self, client: &ureq::Agent, force: bool) -> Result<&str> {
        if force || self.bearer.is_empty() || self.until <= now() + 60 {
            let token = exchange(client, &[("grant_type", "refresh_token"), ("client_id", &self.client_id), ("refresh_token", &self.refresh)])?;
            self.accept(token)?;
        }
        Ok(&self.bearer)
    }

    pub fn connect(client: &ureq::Agent, id: &str, cancel: &AtomicBool) -> Result<Self> {
        let id = id.trim();
        if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) { return Err("Enter your 32-character Spotify Client ID, not your Soloist key.".into()); }
        let listener = TcpListener::bind("127.0.0.1:8898").map_err(|_| "Port 8898 is in use. Close the other login and try again.")?;
        listener.set_nonblocking(true).map_err(|_| "Couldn't listen for Spotify's response.")?;
        let verifier = secret()?;
        let state = secret()?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse("https://accounts.spotify.com/authorize").unwrap();
        url.query_pairs_mut().extend_pairs([("client_id", id), ("response_type", "code"), ("redirect_uri", REDIRECT),
            ("scope", "user-library-read user-library-modify playlist-read-private playlist-read-collaborative user-read-recently-played user-top-read"),
            ("code_challenge_method", "S256"), ("code_challenge", &challenge), ("state", &state)]);
        if !crate::links::open_browser(url.as_str()) { return Err("Couldn't open the default browser. Check your Windows browser settings and retry.".into()); }
        let start = Instant::now();
        while !cancel.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(120) {
            let mut socket = match listener.accept() {
                Ok((socket, _)) => socket,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => { std::thread::sleep(Duration::from_millis(80)); continue; }
                Err(_) => return Err("Couldn't receive Spotify's response.".into()),
            };
            // On Windows and macOS a socket taken from a listener that doesn't wait
            // doesn't wait either: a read before the browser's request has arrived
            // would fail at once and the login be answered with an error.
            if socket.set_nonblocking(false).is_err() { continue; }
            let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = socket.set_write_timeout(Some(Duration::from_millis(500)));
            let action = request_line(&mut socket).and_then(|line| callback(&line, &state));
            let message = if action.is_some() { "HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nReturn to Tint to finish." } else { "HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n" };
            let _ = socket.write_all(message.as_bytes());
            if let Some(code) = action {
                let code = code?;
                let token = exchange(client, &[("grant_type", "authorization_code"), ("client_id", id), ("code", &code), ("code_verifier", &verifier), ("redirect_uri", REDIRECT)])
                    .map_err(|error| if error == EXPIRED { "Spotify rejected this login. Verify the Client ID and registered redirect URI, then connect again.".into() } else { error })?;
                let mut account = Self { client_id: id.into(), refresh: String::new(), pins: Vec::new(), bearer: String::new(), until: 0 };
                account.accept(token)?;
                return Ok(account);
            }
        }
        Err("Spotify login was cancelled or timed out.".into())
    }
}

fn request_line(socket: &mut TcpStream) -> Option<String> {
    let start = Instant::now();
    let mut line = Vec::new();
    let mut block = [0; 1024];
    while line.len() < 8192 && start.elapsed() < Duration::from_secs(2) {
        let count = socket.read(&mut block).ok()?;
        if count == 0 { return None; }
        if let Some(end) = block[..count].iter().position(|byte| *byte == b'\n') {
            line.extend_from_slice(&block[..end]);
            return String::from_utf8(line).ok();
        }
        line.extend_from_slice(&block[..count]);
    }
    None
}

fn callback(line: &str, state: &str) -> Option<Result<String>> {
    let mut words = line.split_whitespace();
    if words.next()? != "GET" { return None; }
    let query = words.next()?.strip_prefix("/callback?")?;
    let pairs = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
    let value = |key| pairs.iter().find(|(name, _)| name == key).map(|(_, value)| value.as_ref());
    if value("state") != Some(state) { return None; }
    Some(value("code").filter(|code| !code.is_empty() && value("error").is_none()).map(str::to_owned).ok_or_else(|| "Spotify authorization was declined.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_requires_the_expected_route_and_state() {
        assert_eq!(callback("GET /callback?code=ok&state=nonce HTTP/1.1", "nonce"), Some(Ok("ok".into())));
        for line in ["POST /callback?state=nonce", "GET /callback?state=other&code=ok", "GET /other?state=nonce&code=ok"] {
            assert_eq!(callback(line, "nonce"), None);
        }
        assert!(callback("GET /callback?error=denied&state=nonce HTTP/1.1", "nonce").unwrap().is_err());
    }

    #[test]
    fn refresh_rotation_is_persisted_without_saving_bearer_tokens() {
        let mut account = Account { client_id: "public".into(), refresh: "old".into(), pins: Vec::new(), bearer: String::new(), until: 0 };
        let previous = account.clone();
        account.accept(Token { access_token: "short-lived".into(), refresh_token: None, expires_in: 3600 }).unwrap();
        assert!(!previous.needs_save(&account));
        account.accept(Token { access_token: "short-lived".into(), refresh_token: Some("rotated".into()), expires_in: 3600 }).unwrap();
        assert!(previous.needs_save(&account));
        let saved = serde_json::to_value(&account).unwrap();
        assert_eq!(saved, serde_json::json!({"client_id":"public","refresh":"rotated"}));
        let restored: Account = serde_json::from_value(saved).unwrap();
        assert!(restored.bearer.is_empty());
    }

    #[test]
    fn token_exchange_posts_form_and_accepts_a_rotated_token() {
        use std::io::{BufRead, BufReader};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/api/token", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut reader = BufReader::new(&socket);
            let mut header = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" { break; }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") { length = value.trim().parse().unwrap(); }
                header.push_str(&line);
            }
            assert!(header.starts_with("POST /api/token "));
            assert!(header.to_lowercase().contains("application/x-www-form-urlencoded"));
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let form = url::form_urlencoded::parse(&body).collect::<std::collections::HashMap<_,_>>();
            assert_eq!(form.get("refresh_token").unwrap(), "token&with=symbols");
            let reply = r#"{"access_token":"next","refresh_token":"rotated","expires_in":3600}"#;
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
        });
        let client: ureq::Agent = ureq::Agent::config_builder().proxy(None).timeout_global(Some(Duration::from_secs(3))).build().into();
        let token = exchange_at(&client, &endpoint, &[("grant_type", "refresh_token"), ("refresh_token", "token&with=symbols")]).unwrap();
        server.join().unwrap();
        assert_eq!(token.refresh_token.as_deref(), Some("rotated"));
    }
}
