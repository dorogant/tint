//! OAuth 2.0 authorization code with PKCE against accounts.spotify.com: the
//! port of Sources/Floe/Auth/SpotifyOAuth.swift and SpotifyClientID.swift.
//! No client secret is involved, ever.

use std::fmt;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;

use crate::error::TokenError;

/// A Spotify developer app's Client ID, typed in by the person using Tint.
/// Spotify only lets accounts the app's owner allow-listed sign in to a
/// Development Mode app, so everyone brings their own. It is public: PKCE
/// needs no secret.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClientId(String);

impl ClientId {
    /// Client IDs are 32 hex characters; pasting often brings spaces along
    /// and capitals now and then.
    pub fn parse(text: &str) -> Option<ClientId> {
        let id = text.trim().to_ascii_lowercase();
        (id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(ClientId(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ClientId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// What a sign-in asks Spotify for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Access {
    /// Everything the library pages need.
    Library,
    /// As `Library`, with the queue and the devices. Asked for only when the
    /// listener connects Queue and Devices, never on a restore.
    LibraryAndPlayback,
    /// As `Library`, with changing the listener's playlists. Asked for on the
    /// first edit (a song added, removed or moved), never at launch.
    LibraryAndEditing,
    /// All of the above, asked for at the first sign-in: starting a song
    /// inside its playlist or album goes through the Web API and needs the
    /// playback scopes, so without them every song started alone and Spotify
    /// queued recommendations after it. With following artists as well, which
    /// no sign-in from before 2026-12-26 has.
    Everything,
}

impl Access {
    const LIBRARY: [&'static str; 7] = [
        "playlist-read-private",
        "playlist-read-collaborative",
        "user-library-read",
        "user-library-modify",
        "user-read-recently-played",
        "user-top-read",
        "user-follow-read",
    ];
    const PLAYBACK: [&'static str; 3] = ["user-read-playback-state", "user-read-currently-playing", "user-modify-playback-state"];
    const EDITING: [&'static str; 2] = ["playlist-modify-public", "playlist-modify-private"];
    /// Reading whom the listener follows is in `LIBRARY`; this is for changing it.
    const FOLLOWING: [&'static str; 1] = ["user-follow-modify"];

    /// The scopes, in the order the Mac sends them.
    pub fn scopes(self) -> Vec<&'static str> {
        let mut scopes = Self::LIBRARY.to_vec();
        match self {
            Access::Library => {}
            Access::LibraryAndPlayback => scopes.extend(Self::PLAYBACK),
            Access::LibraryAndEditing => scopes.extend(Self::EDITING),
            Access::Everything => {
                scopes.extend(Self::PLAYBACK);
                scopes.extend(Self::EDITING);
                scopes.extend(Self::FOLLOWING);
            }
        }
        scopes
    }

    /// These scopes, and those of the extras (`PLAYBACK`, `EDITING`, `FOLLOWING`) that
    /// `granted` already has. A new consent replaces the old grant, so asking
    /// for editing must not drop the queue and the devices, nor the reverse.
    pub(crate) fn scopes_keeping(self, granted: Option<&str>) -> Vec<&'static str> {
        let mut scopes = self.scopes();
        if grants_playback(granted) {
            scopes.extend(Self::PLAYBACK.iter().filter(|scope| !scopes.contains(scope)).collect::<Vec<_>>());
        }
        if grants_editing(granted) {
            scopes.extend(Self::EDITING.iter().filter(|scope| !scopes.contains(scope)).collect::<Vec<_>>());
        }
        if grants_following(granted) {
            scopes.extend(Self::FOLLOWING.iter().filter(|scope| !scopes.contains(scope)).collect::<Vec<_>>());
        }
        scopes
    }
}

/// Whether a granted scope string lets Tint read and change playback, which
/// is what the queue and the devices need.
pub(crate) fn grants_playback(scope: Option<&str>) -> bool {
    let has = |wanted: &str| scope.unwrap_or("").split(' ').any(|granted| granted == wanted);
    has("user-read-playback-state") && has("user-modify-playback-state")
}

/// Whether a granted scope string lets Tint change the listener's playlists.
pub(crate) fn grants_editing(scope: Option<&str>) -> bool {
    let has = |wanted: &str| scope.unwrap_or("").split(' ').any(|granted| granted == wanted);
    has("playlist-modify-public") && has("playlist-modify-private")
}

/// Whether a granted scope string lets Tint follow artists and stop following them.
pub(crate) fn grants_following(scope: Option<&str>) -> bool {
    scope.unwrap_or("").split(' ').any(|granted| granted == "user-follow-modify")
}

/// The addresses Tint talks to. Spotify's, or a server on this machine for the
/// tests: plain HTTP is only ever spoken to 127.0.0.1, so a token can't leave
/// the machine unencrypted through a mistyped address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub(crate) authorize: Url,
    pub(crate) token: Url,
    pub(crate) api: Url,
    pub(crate) redirect: Url,
    pub(crate) local: bool,
}

/// Why a redirect address can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadRedirect;

impl fmt::Display for BadRedirect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the redirect must be http://127.0.0.1:<port>/<path>")
    }
}

impl std::error::Error for BadRedirect {}

impl Endpoints {
    /// The redirect every developer app Tint signs in through must register,
    /// exactly. It is in the instructions people already have; don't change it.
    pub const REDIRECT_URI: &'static str = "http://127.0.0.1:8898/callback";

    /// Spotify itself.
    pub fn spotify() -> Endpoints {
        Endpoints {
            authorize: Url::parse("https://accounts.spotify.com/authorize").expect("a valid address"),
            token: Url::parse("https://accounts.spotify.com/api/token").expect("a valid address"),
            api: Url::parse("https://api.spotify.com/v1/").expect("a valid address"),
            redirect: Url::parse(Self::REDIRECT_URI).expect("a valid address"),
            local: false,
        }
    }

    /// A stand-in for Spotify on this machine, for tests: `/authorize`,
    /// `/api/token` and `/v1/` on 127.0.0.1 at `port`. The redirect listens on
    /// a port the system picks, so tests can run side by side.
    pub fn local(port: u16) -> Endpoints {
        let base = format!("http://127.0.0.1:{port}");
        Endpoints {
            authorize: Url::parse(&format!("{base}/authorize")).expect("a valid address"),
            token: Url::parse(&format!("{base}/api/token")).expect("a valid address"),
            api: Url::parse(&format!("{base}/v1/")).expect("a valid address"),
            redirect: Url::parse("http://127.0.0.1:0/callback").expect("a valid address"),
            local: true,
        }
    }

    /// Another redirect than `REDIRECT_URI`, for a developer app registered
    /// with a different port. Port 0 means any free port, which only a test
    /// can use: Spotify compares the address with the registered one.
    pub fn with_redirect(mut self, uri: &str) -> Result<Endpoints, BadRedirect> {
        let redirect = Url::parse(uri).map_err(|_| BadRedirect)?;
        let usable = redirect.scheme() == "http"
            && redirect.host_str() == Some("127.0.0.1")
            && redirect.port().is_some()
            && redirect.query().is_none()
            && redirect.fragment().is_none();
        if !usable {
            return Err(BadRedirect);
        }
        self.redirect = redirect;
        Ok(self)
    }

    /// The redirect as it is registered with Spotify.
    pub fn redirect_uri(&self) -> &str {
        self.redirect.as_str()
    }
}

/// The PKCE challenge for a verifier: its SHA-256, base64url without padding
/// (RFC 7636, `S256`).
pub fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Unguessable text for a verifier or a `state`, from the system's generator.
pub(crate) fn random_url_safe(bytes: usize) -> Result<String, getrandom::Error> {
    let mut random = vec![0u8; bytes];
    getrandom::fill(&mut random)?;
    Ok(URL_SAFE_NO_PAD.encode(random))
}

/// The page the browser is sent to for consent. Parameters go in the order
/// the Mac sends them.
pub fn authorize_url(endpoints: &Endpoints, client_id: &ClientId, redirect_uri: &str, access: Access, challenge: &str, state: &str) -> String {
    authorize_url_for(endpoints, client_id, redirect_uri, &access.scopes(), challenge, state)
}

/// As `authorize_url`, for a list of scopes worked out beforehand.
pub(crate) fn authorize_url_for(endpoints: &Endpoints, client_id: &ClientId, redirect_uri: &str, scopes: &[&str], challenge: &str, state: &str) -> String {
    let mut url = endpoints.authorize.clone();
    url.query_pairs_mut()
        .append_pair("client_id", client_id.as_str())
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", challenge)
        .append_pair("state", state)
        .append_pair("scope", &scopes.join(" "));
    url.into()
}

/// What the token endpoint answers. Never printed and never stored whole.
#[derive(Deserialize)]
pub(crate) struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    pub expires_in: u64,
    #[serde(default)]
    pub scope: Option<String>,
}

/// How long a token request may take; the Web API's own limit.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Trades the code from the redirect for tokens.
pub(crate) fn exchange(agent: &ureq::Agent, endpoints: &Endpoints, client_id: &str, code: &str, redirect_uri: &str, verifier: &str) -> Result<TokenResponse, TokenError> {
    request_token(
        agent,
        endpoints,
        &[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect_uri), ("client_id", client_id), ("code_verifier", verifier)],
    )
}

/// A new access token. Spotify may rotate the refresh token; the caller keeps
/// the old one if none comes back.
pub(crate) fn refresh(agent: &ureq::Agent, endpoints: &Endpoints, client_id: &str, refresh_token: &str) -> Result<TokenResponse, TokenError> {
    request_token(agent, endpoints, &[("grant_type", "refresh_token"), ("refresh_token", refresh_token), ("client_id", client_id)])
}

fn request_token(agent: &ureq::Agent, endpoints: &Endpoints, form: &[(&str, &str)]) -> Result<TokenResponse, TokenError> {
    let network = |error: ureq::Error| TokenError::Network(crate::http::describe(&error));
    let mut reply = agent.post(endpoints.token.as_str()).send_form(form.iter().copied()).map_err(network)?;
    let status = reply.status().as_u16();
    let bytes = reply.body_mut().with_config().limit(64 * 1024).read_to_vec().map_err(network)?;
    if status != 200 {
        // Error bodies are small JSON like {"error":"invalid_grant"}; no secrets in them.
        let body = String::from_utf8_lossy(&bytes[..bytes.len().min(300)]).into_owned();
        return Err(TokenError::Rejected { status, body });
    }
    // serde's own message can quote a value, and here every value is a secret.
    let token: TokenResponse = serde_json::from_slice(&bytes).map_err(|_| TokenError::Malformed)?;
    if token.access_token.is_empty() {
        return Err(TokenError::Malformed);
    }
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_matches_the_rfc_7636_example() {
        // Appendix B of RFC 7636.
        assert_eq!(code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn verifiers_are_long_url_safe_and_never_the_same() {
        let verifier = random_url_safe(64).unwrap();
        assert_eq!(verifier.len(), 86, "64 bytes; RFC 7636 allows 43 to 128 characters");
        assert!(verifier.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
        assert_ne!(verifier, random_url_safe(64).unwrap());
        assert_eq!(random_url_safe(16).unwrap().len(), 22);
    }

    #[test]
    fn a_pasted_client_id_is_tidied_and_anything_else_refused() {
        let id = ClientId::parse("  0123456789ABCDEF0123456789abcdef\n").unwrap();
        assert_eq!(id.as_str(), "0123456789abcdef0123456789abcdef");
        for text in ["", "0123456789abcdef0123456789abcde", "0123456789abcdef0123456789abcdefa", "0123456789abcdef0123456789abcdeg", "0123456789abcdef 0123456789abcdef"] {
            assert_eq!(ClientId::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn the_authorize_url_carries_what_spotify_needs_in_the_macs_order() {
        let id = ClientId::parse("0123456789abcdef0123456789abcdef").unwrap();
        let url = authorize_url(&Endpoints::spotify(), &id, Endpoints::REDIRECT_URI, Access::Library, "the-challenge", "the-state");
        let url = Url::parse(&url).unwrap();
        assert_eq!(&url[..url::Position::AfterPath], "https://accounts.spotify.com/authorize");
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let expected = [
            ("client_id", "0123456789abcdef0123456789abcdef"),
            ("response_type", "code"),
            ("redirect_uri", "http://127.0.0.1:8898/callback"),
            ("code_challenge_method", "S256"),
            ("code_challenge", "the-challenge"),
            ("state", "the-state"),
            (
                "scope",
                "playlist-read-private playlist-read-collaborative user-library-read user-library-modify user-read-recently-played user-top-read user-follow-read",
            ),
        ];
        assert_eq!(pairs, expected.map(|(key, value)| (key.to_owned(), value.to_owned())));
    }

    #[test]
    fn playback_scopes_are_only_added_when_asked_for() {
        assert!(!grants_playback(Some(&Access::Library.scopes().join(" "))));
        let with_playback = Access::LibraryAndPlayback.scopes();
        assert_eq!(&with_playback[..7], &Access::Library.scopes()[..]);
        assert_eq!(&with_playback[7..], ["user-read-playback-state", "user-read-currently-playing", "user-modify-playback-state"]);
        assert!(grants_playback(Some(&with_playback.join(" "))));
        assert!(!grants_playback(Some("user-read-playback-state")));
        assert!(!grants_playback(Some("user-read-playback-state-x user-modify-playback-state")));
        assert!(!grants_playback(None));
    }

    #[test]
    fn editing_is_asked_for_without_losing_what_was_granted() {
        let editing = Access::LibraryAndEditing.scopes();
        assert_eq!(&editing[7..], ["playlist-modify-public", "playlist-modify-private"]);
        assert!(grants_editing(Some(&editing.join(" "))));
        assert!(!grants_editing(Some("playlist-modify-public")));
        assert!(!grants_playback(Some(&editing.join(" "))));
        // Widening for editing keeps the queue and the devices, and the reverse.
        let playback = Access::LibraryAndPlayback.scopes().join(" ");
        let widened = Access::LibraryAndEditing.scopes_keeping(Some(&playback));
        assert!(grants_editing(Some(&widened.join(" "))) && grants_playback(Some(&widened.join(" "))));
        let back = Access::LibraryAndPlayback.scopes_keeping(Some(&widened.join(" ")));
        assert!(grants_editing(Some(&back.join(" "))) && grants_playback(Some(&back.join(" "))));
        // Nothing is asked for twice.
        assert_eq!(widened.len(), 12);
        assert_eq!(Access::Library.scopes_keeping(None), Access::Library.scopes());
        // The first sign-in asks for everything, so songs start inside their playlist.
        let everything = Access::Everything.scopes().join(" ");
        assert!(grants_playback(Some(&everything)) && grants_editing(Some(&everything)));
        assert_eq!(Access::Everything.scopes_keeping(Some(&everything)).len(), 13);
    }

    #[test]
    fn a_sign_in_from_before_following_keeps_what_it_can_do() {
        // All that a first sign-in asked for until then.
        let mut old = Access::Everything.scopes();
        old.retain(|scope| *scope != "user-follow-modify");
        assert_eq!(old.len(), 12);
        let old = old.join(" ");
        assert!(!grants_following(Some(&old)) && !grants_following(None));
        assert!(!grants_following(Some("user-follow-read user-follow-modify-x")));
        assert!(grants_playback(Some(&old)) && grants_editing(Some(&old)));
        // Asking once more takes nothing away, and a narrower sign-in later doesn't either.
        let wider = Access::Everything.scopes_keeping(Some(&old)).join(" ");
        assert!(grants_following(Some(&wider)) && grants_playback(Some(&wider)) && grants_editing(Some(&wider)));
        assert!(grants_following(Some(&Access::LibraryAndPlayback.scopes_keeping(Some(&wider)).join(" "))));
        assert!(!Access::LibraryAndEditing.scopes().contains(&"user-follow-modify"));
    }

    #[test]
    fn only_a_loopback_redirect_is_taken() {
        assert_eq!(Endpoints::spotify().redirect_uri(), "http://127.0.0.1:8898/callback");
        let other = Endpoints::spotify().with_redirect("http://127.0.0.1:5173/done").unwrap();
        assert_eq!(other.redirect_uri(), "http://127.0.0.1:5173/done");
        for uri in ["https://127.0.0.1:8898/callback", "http://localhost:8898/callback", "http://192.168.0.2:8898/callback", "http://127.0.0.1/callback", "http://127.0.0.1:8898/callback?x=1", "nonsense"] {
            assert_eq!(Endpoints::spotify().with_redirect(uri), Err(BadRedirect), "{uri}");
        }
    }
}
