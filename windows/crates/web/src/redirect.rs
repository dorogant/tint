//! A one-shot HTTP listener on 127.0.0.1 that catches the OAuth redirect
//! (`GET <path>?code=…&state=…`) and answers with a small page: the port of
//! Sources/Floe/Auth/LoopbackRedirectServer.swift.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use url::Url;

use crate::error::SignInError;

/// Stops a sign-in that is waiting for the browser, from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    /// The wait ends with `SignInError::Cancelled` within a few milliseconds.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// How often the wait looks for a connection, an answer and a cancellation.
/// A sign-in lasts a minute or so, so fifty wake-ups a second cost nothing
/// that matters, and a blocking accept couldn't be cancelled.
const POLL: Duration = Duration::from_millis(20);
/// A browser gets this long to send its request once it has connected.
const REQUEST_TIME: Duration = Duration::from_secs(5);
/// The Mac reads no more than this of a request either.
const LARGEST_REQUEST: usize = 16 * 1024;
/// Connections being read at once. Browsers open a spare one or two.
const CONNECTIONS_AT_ONCE: usize = 16;

pub(crate) struct RedirectListener {
    listener: TcpListener,
    port: u16,
    path: String,
}

impl RedirectListener {
    /// Listens where the redirect points; call before the browser opens.
    pub fn bind(redirect: &Url) -> Result<RedirectListener, SignInError> {
        let asked = redirect.port().unwrap_or(80);
        let unavailable = |error: std::io::Error| SignInError::PortUnavailable { port: asked, reason: error.kind().to_string() };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, asked)).map_err(unavailable)?;
        listener.set_nonblocking(true).map_err(unavailable)?;
        let port = listener.local_addr().map_err(unavailable)?.port();
        Ok(RedirectListener { listener, port, path: redirect.path().to_owned() })
    }

    /// The port in use, which is the system's choice when the redirect said 0.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Waits for the redirect and returns its `code`. Requests for anything
    /// but the redirect's path (a browser asks for `/favicon.ico`) get a 404
    /// and the wait goes on; the first request for the path decides.
    pub fn wait(self, state: &str, cancel: &Cancel, timeout: Duration) -> Result<String, SignInError> {
        let (sender, outcomes) = mpsc::channel();
        let open = Arc::new(AtomicUsize::new(0));
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(outcome) = outcomes.try_recv() {
                return outcome;
            }
            if cancel.is_cancelled() {
                return Err(SignInError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(SignInError::TimedOut);
            }
            match self.listener.accept() {
                Ok((stream, _)) => self.serve(stream, state, &sender, &open),
                // Nobody is connecting, or a connection was gone before it was taken.
                Err(_) => std::thread::sleep(POLL),
            }
        }
    }

    /// Each connection is read on a thread of its own: a browser's spare
    /// connection that never sends anything would otherwise hold up the one
    /// that carries the redirect.
    fn serve(&self, stream: TcpStream, state: &str, sender: &mpsc::Sender<Result<String, SignInError>>, open: &Arc<AtomicUsize>) {
        if open.fetch_add(1, Ordering::AcqRel) >= CONNECTIONS_AT_ONCE {
            open.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        let (path, state, sender, counted) = (self.path.clone(), state.to_owned(), sender.clone(), open.clone());
        let spawned = std::thread::Builder::new().name("tint-oauth-redirect".into()).spawn(move || {
            if let Some(outcome) = answer(stream, &path, &state) {
                let _ = sender.send(outcome);
            }
            counted.fetch_sub(1, Ordering::AcqRel);
        });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// Reads one request and answers it. `None` when it wasn't the redirect.
fn answer(mut stream: TcpStream, path: &str, state: &str) -> Option<Result<String, SignInError>> {
    // On Windows and macOS a socket taken from a listener that doesn't wait
    // doesn't wait either: a read before the browser's request has arrived
    // would fail at once.
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(250))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    let request = read_request(&mut stream)?;
    // Request line: "GET /callback?code=…&state=… HTTP/1.1"
    let target = request.lines().next()?.split(' ').nth(1)?;
    let (target_path, query) = target.split_once('?').unwrap_or((target, ""));
    if target_path != path {
        respond(&mut stream, "404 Not Found", "");
        return None;
    }
    let outcome = outcome(query, state);
    respond(&mut stream, "200 OK", &page(outcome.is_ok()));
    Some(outcome)
}

/// What the redirect's parameters say, checked in the Mac's order. Of a
/// parameter given twice the first counts.
fn outcome(query: &str, state: &str) -> Result<String, SignInError> {
    let value = |name: &str| url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
    if let Some(error) = value("error") {
        // It is shown to the listener, and anything on this machine can send it.
        return Err(SignInError::Denied(error.chars().take(100).collect()));
    }
    if value("state").as_deref() != Some(state) {
        return Err(SignInError::StateMismatch);
    }
    match value("code") {
        Some(code) if !code.is_empty() => Ok(code),
        _ => Err(SignInError::Denied("no code".into())),
    }
}

/// The request up to the end of its headers. A browser may send it in pieces,
/// so a read that brings nothing yet is tried again until `REQUEST_TIME` is up.
fn read_request(stream: &mut TcpStream) -> Option<String> {
    let deadline = Instant::now() + REQUEST_TIME;
    let mut request = Vec::new();
    let mut block = [0u8; 2048];
    while request.len() < LARGEST_REQUEST && Instant::now() < deadline {
        match stream.read(&mut block) {
            Ok(0) => break,
            Ok(count) => {
                request.extend_from_slice(&block[..count]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => return None,
        }
    }
    // Without a whole first line there is no telling what was asked for.
    request.contains(&b'\n').then(|| String::from_utf8_lossy(&request).into_owned())
}

fn respond(stream: &mut TcpStream, status: &str, html: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    if stream.write_all(response.as_bytes()).is_err() {
        return;
    }
    // Closing with the request's tail unread makes Windows reset the
    // connection, and the browser then shows an error instead of the page.
    // So: say that nothing more is coming, and read until the browser is done.
    let _ = stream.shutdown(Shutdown::Write);
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut block = [0u8; 1024];
    while Instant::now() < deadline {
        match stream.read(&mut block) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

fn page(succeeded: bool) -> String {
    let message = if succeeded { "Tint is connected to Spotify. You can close this tab." } else { "Login was cancelled. You can close this tab and try again in Tint." };
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Tint</title>\
         <body style=\"font:16px 'Segoe UI',system-ui,sans-serif;display:grid;place-items:center;height:90vh;\
         background:#121212;color:#eee\"><p>{message}</p></body>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_redirects_parameters_are_checked_in_the_macs_order() {
        assert_eq!(outcome("code=fake-code&state=nonce", "nonce"), Ok("fake-code".into()));
        assert_eq!(outcome("state=nonce&code=a%2Fb+c", "nonce"), Ok("a/b c".into()), "percent-decoded");
        assert_eq!(outcome("code=first&code=second&state=nonce", "nonce"), Ok("first".into()));
        assert_eq!(outcome("error=access_denied&state=nonce", "nonce"), Err(SignInError::Denied("access_denied".into())));
        assert_eq!(outcome("error=access_denied&state=other", "nonce"), Err(SignInError::Denied("access_denied".into())), "an error is reported before the state is looked at");
        assert_eq!(outcome("code=fake-code&state=other", "nonce"), Err(SignInError::StateMismatch));
        assert_eq!(outcome("code=fake-code", "nonce"), Err(SignInError::StateMismatch));
        assert_eq!(outcome("state=nonce", "nonce"), Err(SignInError::Denied("no code".into())));
        assert_eq!(outcome("state=nonce&code=", "nonce"), Err(SignInError::Denied("no code".into())));
        let long = format!("error={}", "x".repeat(500));
        assert_eq!(outcome(&long, "nonce"), Err(SignInError::Denied("x".repeat(100))));
    }

    #[test]
    fn the_page_says_how_it_went() {
        assert!(page(true).contains("Tint is connected to Spotify"));
        assert!(page(false).contains("Login was cancelled"));
    }
}
