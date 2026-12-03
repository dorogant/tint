//! Signing in: the address the browser is sent to, the redirect back, and the
//! trade of its code for tokens. The browser is a socket the test writes to;
//! nothing is opened and nothing leaves 127.0.0.1.

mod common;

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{CLIENT_ID, LIBRARY_SCOPE, PLAYBACK_SCOPE, Reply, Server, browse};
use tint_web::{Access, ClientId, Endpoints, MemoryGrantStore, SignIn, SignInError, TokenError, Tokens, code_challenge};
use url::Url;

fn client_id() -> ClientId {
    ClientId::parse(CLIENT_ID).unwrap()
}

/// A token endpoint that grants whatever it is asked.
fn accounts() -> Server {
    Server::start(|request| {
        assert_eq!((request.method.as_str(), request.path.as_str()), ("POST", "/api/token"));
        Reply::json(format!(r#"{{"access_token":"access-1","token_type":"Bearer","expires_in":3600,"refresh_token":"fake-refresh-token","scope":"{LIBRARY_SCOPE}"}}"#))
    })
}

fn begin(server: &Server) -> (Tokens, Arc<MemoryGrantStore>, SignIn) {
    let store = Arc::new(MemoryGrantStore::new());
    let tokens = Tokens::new(server.endpoints(), store.clone());
    let sign_in = tokens.begin_sign_in(&client_id(), Access::Library).unwrap();
    (tokens, store, sign_in)
}

/// The authorize URL's parameters, and the port the redirect listens on.
fn asked(sign_in: &SignIn) -> (HashMap<String, String>, u16) {
    let url = Url::parse(sign_in.url()).unwrap();
    let parameters: HashMap<String, String> = url.query_pairs().into_owned().collect();
    let port = Url::parse(&parameters["redirect_uri"]).unwrap().port().unwrap();
    (parameters, port)
}

/// Finishes on another thread while the test plays the browser.
fn finishing(sign_in: SignIn, timeout: Duration) -> std::thread::JoinHandle<Result<(), SignInError>> {
    std::thread::spawn(move || sign_in.finish(timeout))
}

#[test]
fn a_sign_in_ends_with_a_saved_grant_and_a_token_in_hand() {
    let server = accounts();
    let (tokens, store, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);

    assert!(sign_in.url().starts_with(&format!("http://127.0.0.1:{}/authorize?client_id={CLIENT_ID}&response_type=code&", server.port())));
    assert_eq!(parameters["response_type"], "code");
    assert_eq!(parameters["code_challenge_method"], "S256");
    assert_eq!(parameters["scope"], LIBRARY_SCOPE);
    assert_eq!(parameters["redirect_uri"], sign_in.redirect_uri());
    assert_eq!(parameters["redirect_uri"], format!("http://127.0.0.1:{port}/callback"));
    assert_eq!(parameters["state"].len(), 22, "16 random bytes");
    assert!(!tokens.is_authorized(), "nothing is granted until the browser comes back");

    let finish = finishing(sign_in, Duration::from_secs(10));
    let page = browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
    assert!(page.contains("Tint is connected to Spotify"));
    assert_eq!(finish.join().unwrap(), Ok(()));

    // The code was traded with the verifier whose challenge the browser carried.
    let exchange = &server.to("/api/token")[0];
    assert_eq!(exchange.header("content-type"), Some("application/x-www-form-urlencoded"));
    let form = exchange.form();
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "fake-code");
    assert_eq!(form["client_id"], CLIENT_ID);
    assert_eq!(form["redirect_uri"], parameters["redirect_uri"]);
    assert_eq!(form["code_verifier"].len(), 86, "64 random bytes");
    assert_eq!(code_challenge(&form["code_verifier"]), parameters["code_challenge"]);
    assert!(!form.contains_key("client_secret"), "PKCE needs no secret");

    let grant = store.current().expect("the grant is saved");
    assert_eq!((grant.client_id.as_str(), grant.refresh_token.as_str(), grant.scope.as_deref()), (CLIENT_ID, "fake-refresh-token", Some(LIBRARY_SCOPE)));
    assert_eq!(store.saves(), 1);
    assert!(tokens.is_authorized());
    assert_eq!(tokens.client_id().as_deref(), Some(CLIENT_ID));
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    assert_eq!(server.to("/api/token").len(), 1, "the token from the sign-in is used, not refreshed");
    assert!(!serde_json::to_string(&grant).unwrap().contains("access-1"), "an access token is never part of what is stored");
}

#[test]
fn playback_scopes_are_asked_for_only_by_the_wider_sign_in() {
    let server = accounts();
    let tokens = Tokens::new(server.endpoints(), MemoryGrantStore::new());
    let sign_in = tokens.begin_sign_in(&client_id(), Access::LibraryAndPlayback).unwrap();
    assert_eq!(asked(&sign_in).0["scope"], format!("{LIBRARY_SCOPE} {PLAYBACK_SCOPE}"));
}

#[test]
fn every_sign_in_has_its_own_state_and_challenge() {
    let server = accounts();
    let (_, _, first) = begin(&server);
    let (_, _, second) = begin(&server);
    let (first, second) = (asked(&first).0, asked(&second).0);
    assert_ne!(first["state"], second["state"]);
    assert_ne!(first["code_challenge"], second["code_challenge"]);
}

#[test]
fn a_redirect_with_another_state_fails_the_sign_in() {
    let server = accounts();
    let (tokens, store, sign_in) = begin(&server);
    let (_, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    let page = browse(port, "/callback?code=fake-code&state=somebody-elses");
    assert!(page.contains("Login was cancelled"), "the page must not claim success: {page}");
    assert_eq!(finish.join().unwrap(), Err(SignInError::StateMismatch));
    assert!(server.requests().is_empty(), "a code that came with the wrong state is never traded");
    assert!(store.current().is_none() && !tokens.is_authorized());
}

#[test]
fn spotifys_error_is_passed_on() {
    let server = accounts();
    let (_, store, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    let page = browse(port, &format!("/callback?error=access_denied&state={}", parameters["state"]));
    assert!(page.starts_with("HTTP/1.1 200 OK\r\n") && page.contains("Login was cancelled"));
    assert_eq!(finish.join().unwrap(), Err(SignInError::Denied("access_denied".into())));
    assert!(server.requests().is_empty() && store.current().is_none());
}

#[test]
fn a_redirect_without_a_code_is_a_refusal() {
    let server = accounts();
    let (_, _, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    browse(port, &format!("/callback?state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Err(SignInError::Denied("no code".into())));
}

#[test]
fn a_stray_request_gets_a_404_and_the_wait_goes_on() {
    let server = accounts();
    let (_, store, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    for stray in ["/favicon.ico", "/", "/callback/extra?code=fake-code", "/callbac?code=fake-code"] {
        let answer = browse(port, stray);
        assert!(answer.starts_with("HTTP/1.1 404 Not Found\r\n"), "{stray}: {answer}");
    }
    assert!(!finish.is_finished(), "none of those was the redirect");
    browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Ok(()));
    assert!(store.current().is_some());
}

#[test]
fn a_slow_browser_is_waited_for() {
    let server = accounts();
    let (_, _, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));

    // A browser's spare connection that never says anything must not hold up
    // the one that carries the redirect.
    let silent = TcpStream::connect(("127.0.0.1", port)).unwrap();

    // The request in three pieces with pauses longer than one read waits.
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let request = format!("GET /callback?code=fake-code&state={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", parameters["state"]);
    let (first, rest) = request.split_at(9);
    let (second, third) = rest.split_at(rest.len() - 2);
    for piece in [first, second, third] {
        stream.write_all(piece.as_bytes()).unwrap();
        stream.flush().unwrap();
        std::thread::sleep(Duration::from_millis(350));
    }
    let mut page = String::new();
    stream.read_to_string(&mut page).unwrap();
    assert!(page.contains("Tint is connected to Spotify"), "{page}");
    assert_eq!(finish.join().unwrap(), Ok(()));
    drop(silent);
}

#[test]
fn a_connection_that_closes_mid_request_is_not_an_answer() {
    let server = accounts();
    let (_, _, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    let mut half = TcpStream::connect(("127.0.0.1", port)).unwrap();
    half.write_all(b"GET /callback?code=fake").unwrap();
    drop(half);
    std::thread::sleep(Duration::from_millis(150));
    assert!(!finish.is_finished());
    browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Ok(()));
}

#[test]
fn nobody_coming_back_times_out() {
    let server = accounts();
    let (_, store, sign_in) = begin(&server);
    let started = Instant::now();
    assert_eq!(sign_in.finish(Duration::from_millis(150)), Err(SignInError::TimedOut));
    assert!(started.elapsed() >= Duration::from_millis(150) && started.elapsed() < Duration::from_secs(3));
    assert!(store.current().is_none());
}

#[test]
fn a_waiting_sign_in_can_be_cancelled_and_gives_the_port_back() {
    let server = accounts();
    let (tokens, _, sign_in) = begin(&server);
    let (_, port) = asked(&sign_in);
    let cancel = sign_in.cancel_handle();
    let finish = finishing(sign_in, Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(60));
    let started = Instant::now();
    cancel.cancel();
    assert_eq!(finish.join().unwrap(), Err(SignInError::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(1), "a Cancel button answers at once");
    assert!(cancel.is_cancelled());
    TcpListener::bind(("127.0.0.1", port)).expect("the port is free again");
    assert!(!tokens.is_authorized());
}

#[test]
fn a_port_in_use_is_reported_before_the_browser_opens() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let endpoints = Endpoints::local(1).with_redirect(&format!("http://127.0.0.1:{port}/callback")).unwrap();
    let tokens = Tokens::new(endpoints, MemoryGrantStore::new());
    match tokens.begin_sign_in(&client_id(), Access::Library) {
        Err(SignInError::PortUnavailable { port: reported, .. }) => assert_eq!(reported, port),
        other => panic!("expected the port to be unavailable, got {other:?}"),
    }
}

#[test]
fn a_fixed_redirect_is_sent_as_registered() {
    // What the default does with port 8898, on a port that is surely free here.
    let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let server = accounts();
    let endpoints = server.endpoints().with_redirect(&format!("http://127.0.0.1:{free}/done")).unwrap();
    let tokens = Tokens::new(endpoints, MemoryGrantStore::new());
    let sign_in = tokens.begin_sign_in(&client_id(), Access::Library).unwrap();
    let (parameters, port) = asked(&sign_in);
    assert_eq!((port, parameters["redirect_uri"].as_str()), (free, format!("http://127.0.0.1:{free}/done").as_str()));
    let finish = finishing(sign_in, Duration::from_secs(10));
    assert!(browse(port, "/callback?code=fake-code").starts_with("HTTP/1.1 404"), "only the registered path is the redirect");
    browse(port, &format!("/done?code=fake-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Ok(()));
    assert_eq!(server.to("/api/token")[0].form()["redirect_uri"], format!("http://127.0.0.1:{free}/done"));
}

#[test]
fn a_code_spotify_refuses_fails_with_its_answer() {
    let server = Server::start(|_| Reply::status(400, r#"{"error":"invalid_grant","error_description":"Invalid authorization code"}"#));
    let (tokens, store, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    match finish.join().unwrap() {
        Err(SignInError::Token(TokenError::Rejected { status: 400, body })) => assert!(body.contains("invalid_grant")),
        other => panic!("expected a refused code, got {other:?}"),
    }
    assert!(store.current().is_none() && !tokens.is_authorized());
}

#[test]
fn tokens_without_a_refresh_token_are_not_a_sign_in() {
    let server = Server::start(|_| Reply::json(r#"{"access_token":"access-1","token_type":"Bearer","expires_in":3600}"#));
    let (tokens, store, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Err(SignInError::NoRefreshToken));
    assert!(store.current().is_none() && !tokens.is_authorized());
}

#[test]
fn a_token_answer_without_a_scope_means_all_that_was_asked() {
    let server = Server::start(|_| Reply::json(r#"{"access_token":"access-1","token_type":"Bearer","expires_in":3600,"refresh_token":"fake-refresh-token"}"#));
    let store = Arc::new(MemoryGrantStore::new());
    let tokens = Tokens::new(server.endpoints(), store.clone());
    let sign_in = tokens.begin_sign_in(&client_id(), Access::LibraryAndPlayback).unwrap();
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Ok(()));
    assert_eq!(store.current().unwrap().scope, Some(format!("{LIBRARY_SCOPE} {PLAYBACK_SCOPE}")));
    assert!(tokens.has_playback_controls());
}

#[test]
fn a_sign_out_meanwhile_drops_the_sign_in() {
    let server = accounts();
    let (tokens, store, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    tokens.sign_out();
    let finish = finishing(sign_in, Duration::from_secs(10));
    browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Err(SignInError::Cancelled));
    assert!(store.current().is_none() && !tokens.is_authorized());
}

#[test]
fn a_second_sign_in_replaces_the_first_grant() {
    let server = accounts();
    let (tokens, store, sign_in) = begin(&server);
    let (parameters, port) = asked(&sign_in);
    let finish = finishing(sign_in, Duration::from_secs(10));
    browse(port, &format!("/callback?code=fake-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Ok(()));
    assert!(!tokens.has_playback_controls());

    // Connecting Queue and Devices: the library stays usable until it is done.
    let wider = tokens.begin_sign_in(&client_id(), Access::LibraryAndPlayback).unwrap();
    assert!(tokens.is_authorized());
    let (parameters, port) = asked(&wider);
    let finish = finishing(wider, Duration::from_secs(10));
    browse(port, &format!("/callback?code=another-code&state={}", parameters["state"]));
    assert_eq!(finish.join().unwrap(), Ok(()));
    assert_eq!(store.saves(), 2);
}
