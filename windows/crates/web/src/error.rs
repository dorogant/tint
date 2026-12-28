//! What can go wrong, as values an interface can match on. The Mac keeps the
//! sentence itself (`errorDescription`); here the interface has the words, in
//! its own language, and `Display` is English for a log.

use std::fmt;
use std::time::Duration;

/// Why a sign-in didn't finish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInError {
    /// Nothing can listen for the redirect: another sign-in, or another
    /// program, has the port.
    PortUnavailable { port: u16, reason: String },
    /// Nobody came back from the browser in time.
    TimedOut,
    /// Stopped by the app, or overtaken by a sign-out or another sign-in.
    Cancelled,
    /// Spotify's `error` from the redirect (`access_denied` when the person
    /// pressed Cancel), or `no code`.
    Denied(String),
    /// The redirect's `state` isn't this sign-in's: a stale tab, or another
    /// page calling the address.
    StateMismatch,
    /// Consent was given and Spotify then refused the code. Most often the
    /// Client ID or the redirect registered for it is wrong.
    Token(TokenError),
    /// Tokens came without a refresh token, so the sign-in wouldn't last.
    NoRefreshToken,
    /// The system gave no random numbers to make the request unguessable with.
    NoRandomness,
}

impl fmt::Display for SignInError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignInError::PortUnavailable { port, reason } => write!(formatter, "Can't listen on 127.0.0.1:{port} ({reason})."),
            SignInError::TimedOut => formatter.write_str("Login timed out."),
            SignInError::Cancelled => formatter.write_str("Login was cancelled."),
            SignInError::Denied(reason) => write!(formatter, "Spotify login was not completed ({reason})."),
            SignInError::StateMismatch => formatter.write_str("Login response didn't match the request; try again."),
            SignInError::Token(error) => write!(formatter, "{error}"),
            SignInError::NoRefreshToken => formatter.write_str("Spotify didn't grant lasting access."),
            SignInError::NoRandomness => formatter.write_str("Couldn't start a secure login."),
        }
    }
}

impl std::error::Error for SignInError {}

/// Why there is no access token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenError {
    /// Nobody is signed in, or Spotify no longer honours the sign-in.
    NotAuthorized,
    /// A sign-out or a new sign-in happened while this was waiting.
    Superseded,
    /// The token endpoint said no. `body` is its first 300 bytes, small JSON
    /// like `{"error":"invalid_grant"}` with no secret in it.
    Rejected { status: u16, body: String },
    /// Too many requests: the token endpoint isn't asked again for this long.
    RateLimited { retry_after: Duration },
    /// Spotify couldn't be reached.
    Network(String),
    /// The token endpoint answered with something that isn't a token.
    Malformed,
}

impl fmt::Display for TokenError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenError::NotAuthorized => formatter.write_str("Your Spotify library isn't connected."),
            TokenError::Superseded => formatter.write_str("The sign-in changed meanwhile."),
            TokenError::Rejected { status, .. } => write!(formatter, "Spotify authorization failed (HTTP {status}). Try signing in again."),
            TokenError::RateLimited { retry_after } => write!(formatter, "Spotify is rate-limiting requests; try again in {} s.", retry_after.as_secs_f64().ceil()),
            TokenError::Network(reason) => write!(formatter, "Couldn't reach Spotify ({reason})."),
            TokenError::Malformed => formatter.write_str("Unexpected login reply from Spotify."),
        }
    }
}

impl std::error::Error for TokenError {}

/// Why a Web API call failed. The Mac's `WebAPI.Failure`, `TokenError` and the
/// errors `URLSession` and `JSONDecoder` throw, in one type.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// Nobody is signed in, or Spotify answered 401 to a fresh token.
    NotAuthorized,
    /// The sign-in changed while the call was waiting for a token, or what it asked for is no longer wanted.
    Cancelled,
    /// Spotify answered with this status. `message` is its own, when it sent one.
    Http { status: u16, message: String },
    /// Too many requests. `retry_after` is the seconds Spotify asked for, or 0
    /// after it kept saying so through two waits.
    RateLimited { retry_after: f64 },
    /// Spotify couldn't be reached.
    Network(String),
    /// The answer wasn't of the expected shape.
    Decode(String),
    /// A token was needed and the token endpoint failed for another reason
    /// than a revoked sign-in.
    Token { status: u16, body: String },
}

impl ApiError {
    /// The HTTP status, for the answers pages treat specially: 404 on a
    /// Spotify-made playlist, 403 on something Development Mode refuses.
    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Http { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::NotAuthorized => formatter.write_str("Your Spotify library isn't connected."),
            ApiError::Cancelled => formatter.write_str("The sign-in changed meanwhile."),
            ApiError::Http { status, message } => write!(formatter, "Spotify returned {status}: {message}"),
            ApiError::RateLimited { retry_after } => write!(formatter, "Spotify is rate-limiting requests; try again in {} s.", retry_after.ceil()),
            ApiError::Network(reason) => write!(formatter, "Couldn't reach Spotify ({reason})."),
            ApiError::Decode(reason) => write!(formatter, "Unexpected answer from Spotify ({reason})."),
            ApiError::Token { status, .. } => write!(formatter, "Spotify authorization failed (HTTP {status}). Try signing in again."),
        }
    }
}

impl std::error::Error for ApiError {}

impl From<TokenError> for ApiError {
    fn from(error: TokenError) -> ApiError {
        match error {
            TokenError::NotAuthorized => ApiError::NotAuthorized,
            TokenError::Superseded => ApiError::Cancelled,
            TokenError::Rejected { status, body } => ApiError::Token { status, body },
            TokenError::RateLimited { retry_after } => ApiError::RateLimited { retry_after: retry_after.as_secs_f64() },
            TokenError::Network(reason) => ApiError::Network(reason),
            TokenError::Malformed => ApiError::Decode("not a token".into()),
        }
    }
}
