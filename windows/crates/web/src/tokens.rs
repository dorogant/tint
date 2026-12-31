//! Where access tokens come from: the port of Sources/Floe/Auth/TokenProviders.swift.
//!
//! `Tokens` holds one sign-in: the grant that lasts (Client ID and refresh
//! token, kept by the app's `GrantStore`) and the access token made from it,
//! which lives in memory only and is refreshed a minute before it runs out or
//! when Spotify answers 401. However many calls need a new token at once, one
//! request for it goes out and they all wait for its answer.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::auth::{self, Access, ClientId, Endpoints, TokenResponse};
use crate::error::{SignInError, TokenError};
use crate::http::{Http, lock};
use crate::redirect::{Cancel, RedirectListener};
use crate::wait::Wait;

/// The part of a sign-in that lasts: enough to get access tokens for as long
/// as Spotify honours it. The refresh token is a secret; the app seals it
/// (DPAPI on Windows) before it touches a disk.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    /// The developer app that issued the tokens: a refresh token only works
    /// with its own Client ID.
    pub client_id: String,
    pub refresh_token: String,
    /// What was granted, as Spotify lists it. Says whether the queue and the
    /// devices may be asked for before any request is made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

/// Without the refresh token, so a grant can't reach a log by accident.
impl fmt::Debug for Grant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Grant").field("client_id", &self.client_id).field("refresh_token", &"…").field("scope", &self.scope).finish()
    }
}

/// Where the grant is kept between runs. The app implements it; calls may
/// block on a disk and come from any thread, one at a time.
///
/// `save` has no error to return because there is nothing `Tokens` could do
/// with one: the sign-in works for this run either way. An implementation
/// that can't save reports it its own way.
pub trait GrantStore: Send + Sync {
    /// The saved grant. Asked once, the first time it is needed.
    fn load(&self) -> Option<Grant>;
    /// After a sign-in, and whenever Spotify rotates the refresh token.
    fn save(&self, grant: &Grant);
    /// On sign-out, and when Spotify says the grant is revoked.
    fn clear(&self);
}

impl<S: GrantStore + ?Sized> GrantStore for Arc<S> {
    fn load(&self) -> Option<Grant> {
        (**self).load()
    }

    fn save(&self, grant: &Grant) {
        (**self).save(grant);
    }

    fn clear(&self) {
        (**self).clear();
    }
}

/// A store that forgets when the program ends: for tests, and for an app that
/// can't keep secrets yet.
#[derive(Debug, Default)]
pub struct MemoryGrantStore {
    grant: Mutex<Option<Grant>>,
    saves: AtomicUsize,
}

impl MemoryGrantStore {
    pub fn new() -> MemoryGrantStore {
        MemoryGrantStore::default()
    }

    /// As if this grant had been saved in an earlier run.
    pub fn holding(grant: Grant) -> MemoryGrantStore {
        MemoryGrantStore { grant: Mutex::new(Some(grant)), saves: AtomicUsize::new(0) }
    }

    /// What is saved now.
    pub fn current(&self) -> Option<Grant> {
        lock(&self.grant).clone()
    }

    /// How many times `save` was called.
    pub fn saves(&self) -> usize {
        self.saves.load(Ordering::Acquire)
    }
}

impl GrantStore for MemoryGrantStore {
    fn load(&self) -> Option<Grant> {
        self.current()
    }

    fn save(&self, grant: &Grant) {
        *lock(&self.grant) = Some(grant.clone());
        self.saves.fetch_add(1, Ordering::AcqRel);
    }

    fn clear(&self) {
        *lock(&self.grant) = None;
    }
}

/// A token is replaced once it has less than this left, so one handed out is
/// good for the request it is for.
const REFRESH_AHEAD: Duration = Duration::from_secs(60);

/// How long `SignIn::finish` waits for the browser unless told otherwise;
/// the Mac's five minutes.
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

struct AccessToken {
    token: String,
    expires: Instant,
}

#[derive(Default)]
struct State {
    /// Whether the store has been asked.
    loaded: bool,
    grant: Option<Grant>,
    access: Option<AccessToken>,
    /// A refresh is on the wire; the others wait for it.
    refreshing: bool,
    /// Counts refreshes that ended, so one that waited knows its refresh is over.
    refreshes: u64,
    /// How the last refresh failed, for those that waited for it.
    last_failure: Option<TokenError>,
    /// The token endpoint asked for a wait: it isn't asked again until then.
    paused: Option<Wait>,
    /// Goes up with every sign-in and sign-out. What was started under an
    /// earlier one is dropped when it comes back.
    generation: u64,
}

struct Inner {
    endpoints: Endpoints,
    http: Http,
    store: Box<dyn GrantStore>,
    state: Mutex<State>,
    refreshed: Condvar,
    expired: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// One sign-in to Spotify's Web API. Cheap to clone; every clone is the same
/// sign-in. Every method may block (on the store the first time, on the
/// network when a token is due), so none belongs on an interface thread.
#[derive(Clone)]
pub struct Tokens {
    inner: Arc<Inner>,
}

impl Tokens {
    /// Nothing is read or sent until the first question is asked.
    pub fn new(endpoints: Endpoints, store: impl GrantStore + 'static) -> Tokens {
        let http = Http::new(&endpoints);
        Tokens {
            inner: Arc::new(Inner { endpoints, http, store: Box::new(store), state: Mutex::default(), refreshed: Condvar::new(), expired: Mutex::new(None) }),
        }
    }

    /// Whether there is a sign-in to use. Reads the store the first time.
    pub fn is_authorized(&self) -> bool {
        self.loaded().grant.is_some()
    }

    /// Whether the sign-in covers the queue and the devices.
    pub fn has_playback_controls(&self) -> bool {
        auth::grants_playback(self.loaded().grant.as_ref().and_then(|grant| grant.scope.as_deref()))
    }

    /// Whether the sign-in lets Tint change the listener's playlists.
    pub fn has_playlist_editing(&self) -> bool {
        auth::grants_editing(self.loaded().grant.as_ref().and_then(|grant| grant.scope.as_deref()))
    }

    pub fn has_covers(&self) -> bool {
        let state = self.loaded();
        let scope = state.grant.as_ref().and_then(|grant| grant.scope.as_deref());
        auth::grants_upload(scope) && auth::grants_editing(scope)
    }

    /// Whether the sign-in lets Tint follow artists and stop following them.
    pub fn has_following(&self) -> bool {
        auth::grants_following(self.loaded().grant.as_ref().and_then(|grant| grant.scope.as_deref()))
    }

    /// Nobody signed in yet, at the same addresses. For asking Spotify for more while this
    /// sign-in goes on as it is: whatever becomes of the other one, nothing of this changes
    /// until `go_on_with`.
    pub fn another(&self) -> Tokens {
        Tokens::new(self.inner.endpoints.clone(), MemoryGrantStore::new())
    }

    /// Goes on with the sign-in that `other` holds, and saves it in place of this one's. That it
    /// is the same account's is for the caller to have made sure of. False, with nothing
    /// changed, when nobody is signed in here any more or `other` has no sign-in through the
    /// same developer app. Every request that is under way comes to its end: the token it was
    /// sent with is still good.
    pub fn go_on_with(&self, other: &Tokens) -> bool {
        let (grant, access) = {
            let mut other = other.loaded();
            (other.grant.clone(), other.access.take())
        };
        let mut state = self.loaded();
        // A refresh on the wire would put the old grant back when it answers.
        while state.refreshing {
            state = self.inner.refreshed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
        let Some(grant) = grant.filter(|new| state.grant.as_ref().is_some_and(|old| old.client_id == new.client_id)) else { return false };
        self.inner.store.save(&grant);
        state.grant = Some(grant);
        state.access = access;
        true
    }

    /// The Client ID of the sign-in in use.
    pub fn client_id(&self) -> Option<String> {
        self.loaded().grant.as_ref().map(|grant| grant.client_id.clone())
    }

    /// Called when Spotify stops honouring the sign-in (a revoked grant, or a
    /// 401 to a fresh token), on whichever thread found out. The handler
    /// should hand over to the interface's thread and return.
    pub fn on_authorization_expired(&self, handler: impl Fn() + Send + Sync + 'static) {
        *lock(&self.inner.expired) = Some(Arc::new(handler));
    }

    pub(crate) fn report_authorization_expired(&self) {
        // Called outside the lock: the handler may ask this very object something.
        let handler = lock(&self.inner.expired).clone();
        if let Some(handler) = handler {
            handler();
        }
    }

    /// Starts a sign-in: listens for the redirect and makes the address to
    /// open in a browser. Any refresh under way is dropped. The sign-in in
    /// use, if there is one, stays until the new one finishes.
    pub fn begin_sign_in(&self, client_id: &ClientId, access: Access) -> Result<SignIn, SignInError> {
        let (epoch, granted) = {
            let mut state = self.loaded();
            self.supersede(&mut state);
            (state.generation, state.grant.as_ref().filter(|grant| grant.client_id == client_id.as_str()).and_then(|grant| grant.scope.clone()))
        };
        let scopes = access.scopes_keeping(granted.as_deref());
        let listener = RedirectListener::bind(&self.inner.endpoints.redirect)?;
        let mut redirect = self.inner.endpoints.redirect.clone();
        // Only a redirect that asked for any port (a test's) is changed by this.
        let _ = redirect.set_port(Some(listener.port()));
        let verifier = auth::random_url_safe(64).map_err(|_| SignInError::NoRandomness)?;
        let state = auth::random_url_safe(16).map_err(|_| SignInError::NoRandomness)?;
        let redirect_uri = String::from(redirect);
        let url = auth::authorize_url(&self.inner.endpoints, client_id, &redirect_uri, &scopes, &auth::code_challenge(&verifier), &state);
        let scopes = scopes.join(" ");
        Ok(SignIn { tokens: self.clone(), epoch, client_id: client_id.clone(), access, scopes, redirect_uri, url, verifier, state, listener, cancel: Cancel::new() })
    }

    /// A token good for at least a minute. Refreshes first when it has to;
    /// calls that arrive meanwhile wait for that one refresh.
    pub fn access_token(&self) -> Result<String, TokenError> {
        let mut state = self.loaded();
        loop {
            let Some(grant) = state.grant.clone() else { return Err(TokenError::NotAuthorized) };
            if let Some(access) = &state.access {
                if access.expires.saturating_duration_since(Instant::now()) > REFRESH_AHEAD {
                    return Ok(access.token.clone());
                }
            }
            if let Some(retry_after) = state.paused.and_then(|wait| wait.left()) {
                return Err(TokenError::RateLimited { retry_after });
            }
            let epoch = state.generation;
            if state.refreshing {
                let seen = state.refreshes;
                while state.refreshing && state.generation == epoch {
                    state = self.inner.refreshed.wait(state).unwrap_or_else(PoisonError::into_inner);
                }
                if state.generation != epoch {
                    return Err(TokenError::Superseded);
                }
                // The refresh waited for failed: this call fails the same way,
                // as on the Mac, instead of trying again on a network that is down.
                if state.refreshes != seen {
                    if let Some(failure) = &state.last_failure {
                        return Err(failure.clone());
                    }
                }
                continue;
            }
            state.refreshing = true;
            drop(state);
            let result = auth::refresh(&self.inner.http.agent, &self.inner.endpoints, &grant.client_id, &grant.refresh_token);
            state = lock(&self.inner.state);
            if state.generation != epoch {
                // A sign-in or sign-out came meanwhile and took the flag back.
                return Err(TokenError::Superseded);
            }
            state.refreshing = false;
            state.refreshes += 1;
            if let Err(TokenError::RateLimited { retry_after }) = &result {
                state.paused = Some(Wait::new(*retry_after));
            }
            state.last_failure = result.as_ref().err().map(|error| match error {
                TokenError::Rejected { status: 400, body } if revoked(body) => TokenError::NotAuthorized,
                other => other.clone(),
            });
            self.inner.refreshed.notify_all();
            return match result {
                Ok(token) => {
                    let fresh = Grant {
                        client_id: grant.client_id.clone(),
                        refresh_token: token.refresh_token.clone().unwrap_or_else(|| grant.refresh_token.clone()),
                        scope: token.scope.clone().or_else(|| grant.scope.clone()),
                    };
                    // Only a rotated token or a changed scope is worth a write.
                    if fresh != grant {
                        self.inner.store.save(&fresh);
                    }
                    state.grant = Some(fresh);
                    Ok(self.accept(&mut state, token))
                }
                Err(TokenError::Rejected { status: 400, body }) if revoked(&body) => {
                    // invalid_grant: the refresh token was revoked; invalid_client: its
                    // developer app is gone. Either way, the listener has to connect again.
                    self.forget(&mut state);
                    drop(state);
                    self.report_authorization_expired();
                    Err(TokenError::NotAuthorized)
                }
                Err(error) => Err(error),
            };
        }
    }

    /// After a 401: the next `access_token()` fetches a fresh one. Only if
    /// `token` is still the one in use: of several calls refused with the same
    /// token, the later ones must not throw away the token the first one's
    /// refresh has just brought.
    pub fn invalidate(&self, token: &str) {
        let mut state = lock(&self.inner.state);
        if state.access.as_ref().is_some_and(|access| access.token == token) {
            state.access = None;
        }
    }

    /// Forgets the sign-in, here and in the store.
    pub fn sign_out(&self) {
        let mut state = lock(&self.inner.state);
        self.forget(&mut state);
    }

    fn forget(&self, state: &mut State) {
        self.supersede(state);
        state.loaded = true;
        state.grant = None;
        state.access = None;
        self.inner.store.clear();
    }

    /// Whatever is waiting for a token gives up; a refresh on the wire is
    /// dropped when it answers.
    fn supersede(&self, state: &mut State) {
        state.generation += 1;
        state.refreshing = false;
        self.inner.refreshed.notify_all();
    }

    fn accept(&self, state: &mut State, token: TokenResponse) -> String {
        let expires = Instant::now() + Duration::from_secs(token.expires_in);
        state.access = Some(AccessToken { token: token.access_token.clone(), expires });
        token.access_token
    }

    fn loaded(&self) -> std::sync::MutexGuard<'_, State> {
        let mut state = lock(&self.inner.state);
        if !state.loaded {
            state.loaded = true;
            // An empty refresh token can't be used and would only be refused.
            state.grant = self.inner.store.load().filter(|grant| !grant.refresh_token.is_empty() && !grant.client_id.is_empty());
        }
        state
    }

    pub(crate) fn http(&self) -> &Http {
        &self.inner.http
    }

    pub(crate) fn endpoints(&self) -> &Endpoints {
        &self.inner.endpoints
    }
}

fn revoked(body: &str) -> bool {
    body.contains("invalid_grant") || body.contains("invalid_client")
}

/// A sign-in on its way: the listener is up and the browser can be sent to
/// `url()`. Dropping it gives the port back.
pub struct SignIn {
    tokens: Tokens,
    epoch: u64,
    client_id: ClientId,
    access: Access,
    /// What was asked for, space-separated, in case the answer doesn't say.
    scopes: String,
    redirect_uri: String,
    url: String,
    verifier: String,
    state: String,
    listener: RedirectListener,
    cancel: Cancel,
}

impl SignIn {
    /// The page to open in the listener's browser. The crate doesn't open it.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Where Spotify sends the browser back to, which the developer app must
    /// have registered.
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// For a Cancel button: `finish` returns `Cancelled` once this is used.
    pub fn cancel_handle(&self) -> Cancel {
        self.cancel.clone()
    }

    /// Waits for the browser to come back, trades the code for tokens and
    /// saves the grant. Blocks for as long as the person takes, up to
    /// `timeout` (`SIGN_IN_TIMEOUT` is the Mac's).
    pub fn finish(self, timeout: Duration) -> Result<(), SignInError> {
        let SignIn { tokens, epoch, client_id, scopes, redirect_uri, verifier, state, listener, cancel, .. } = self;
        let code = listener.wait(&state, &cancel, timeout)?;
        let inner = &tokens.inner;
        let token = auth::exchange(&inner.http.agent, &inner.endpoints, client_id.as_str(), &code, &redirect_uri, &verifier).map_err(SignInError::Token)?;
        let mut state = lock(&inner.state);
        if state.generation != epoch {
            return Err(SignInError::Cancelled);
        }
        let Some(refresh_token) = token.refresh_token.clone().filter(|token| !token.is_empty()) else { return Err(SignInError::NoRefreshToken) };
        // A token answer may leave the scope out when all that was asked for was granted.
        let scope = token.scope.clone().unwrap_or(scopes);
        let grant = Grant { client_id: client_id.as_str().to_owned(), refresh_token, scope: Some(scope) };
        inner.store.save(&grant);
        state.loaded = true;
        state.grant = Some(grant);
        tokens.accept(&mut state, token);
        Ok(())
    }
}

/// Without the verifier and the state, which are this sign-in's secrets.
impl fmt::Debug for SignIn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("SignIn").field("redirect_uri", &self.redirect_uri).field("access", &self.access).finish_non_exhaustive()
    }
}
