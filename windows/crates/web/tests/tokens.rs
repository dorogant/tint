//! Access tokens: made from the saved grant, replaced before they run out,
//! and never more than one request for a new one on the wire.

mod common;

use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

use common::{CLIENT_ID, LIBRARY_SCOPE, PLAYBACK_SCOPE, REFRESH_TOKEN, Reply, Server, grant, restored};
use tint_web::{Endpoints, Grant, GrantStore, MemoryGrantStore, TokenError, Tokens};

fn token(access: &str, expires_in: u64) -> Reply {
    Reply::json(format!(r#"{{"access_token":"{access}","token_type":"Bearer","expires_in":{expires_in}}}"#))
}

/// A token endpoint that numbers what it hands out, each good for `expires_in`.
fn accounts(expires_in: u64) -> Server {
    let issued = AtomicUsize::new(0);
    Server::start(move |_| token(&format!("access-{}", issued.fetch_add(1, Ordering::SeqCst) + 1), expires_in))
}

#[test]
fn nobody_signed_in_is_said_without_asking_spotify() {
    let server = accounts(3600);
    let tokens = Tokens::new(server.endpoints(), MemoryGrantStore::new());
    assert!(!tokens.is_authorized());
    assert!(!tokens.has_playback_controls());
    assert_eq!(tokens.client_id(), None);
    assert_eq!(tokens.access_token(), Err(TokenError::NotAuthorized));
    assert!(server.requests().is_empty());
}

#[test]
fn a_restored_grant_is_refreshed_once_and_the_token_reused() {
    let server = accounts(3600);
    let (tokens, store) = restored(&server);
    assert!(tokens.is_authorized());
    assert!(server.requests().is_empty(), "knowing there is a sign-in costs no request");

    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!((requests[0].method.as_str(), requests[0].path.as_str()), ("POST", "/api/token"));
    let form = requests[0].form();
    assert_eq!(form.len(), 3);
    assert_eq!((form["grant_type"].as_str(), form["refresh_token"].as_str(), form["client_id"].as_str()), ("refresh_token", REFRESH_TOKEN, CLIENT_ID));

    assert_eq!(store.saves(), 0, "nothing lasting changed, so nothing is written");
    assert_eq!(store.current(), Some(grant()));
}

#[test]
fn a_token_about_to_run_out_is_replaced_first() {
    // Thirty seconds is inside the minute a token must still be good for.
    let server = accounts(30);
    let (tokens, _) = restored(&server);
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    assert_eq!(tokens.access_token().as_deref(), Ok("access-2"));
    assert_eq!(server.requests().len(), 2);

    let server = accounts(61);
    let (tokens, _) = restored(&server);
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_rotated_refresh_token_is_saved_and_used_from_then_on() {
    let issued = AtomicUsize::new(0);
    let server = Server::start(move |_| match issued.fetch_add(1, Ordering::SeqCst) {
        0 => Reply::json(format!(r#"{{"access_token":"access-1","expires_in":3600,"refresh_token":"rotated-refresh-token","scope":"{LIBRARY_SCOPE} {PLAYBACK_SCOPE}"}}"#)),
        _ => token("access-2", 3600),
    });
    let (tokens, store) = restored(&server);
    assert!(!tokens.has_playback_controls());
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    let saved = store.current().unwrap();
    assert_eq!((saved.refresh_token.as_str(), saved.client_id.as_str()), ("rotated-refresh-token", CLIENT_ID));
    assert_eq!(saved.scope, Some(format!("{LIBRARY_SCOPE} {PLAYBACK_SCOPE}")));
    assert_eq!(store.saves(), 1);
    assert!(tokens.has_playback_controls(), "the scope Spotify reports is the one that counts");

    tokens.invalidate("access-1");
    assert_eq!(tokens.access_token().as_deref(), Ok("access-2"));
    assert_eq!(server.requests()[1].form()["refresh_token"], "rotated-refresh-token");
    assert_eq!(store.saves(), 1, "the second answer rotated nothing");
    assert_eq!(store.current().unwrap().refresh_token, "rotated-refresh-token", "the old one is kept when none comes back");
}

#[test]
fn many_calls_at_once_share_one_refresh() {
    let issued = AtomicUsize::new(0);
    let server = Server::start(move |_| {
        // Long enough for every caller to arrive while it is on the wire.
        std::thread::sleep(Duration::from_millis(150));
        token(&format!("access-{}", issued.fetch_add(1, Ordering::SeqCst) + 1), 3600)
    });
    let (tokens, _) = restored(&server);
    let start = Arc::new(Barrier::new(12));
    let callers: Vec<_> = (0..12)
        .map(|_| {
            let (tokens, start) = (tokens.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                tokens.access_token()
            })
        })
        .collect();
    for caller in callers {
        assert_eq!(caller.join().unwrap().as_deref(), Ok("access-1"));
    }
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn invalidating_a_token_no_longer_in_use_changes_nothing() {
    let server = accounts(3600);
    let (tokens, _) = restored(&server);
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));
    tokens.invalidate("access-1");
    assert_eq!(tokens.access_token().as_deref(), Ok("access-2"));
    // A call that was refused with the old token reports it late: the fresh
    // token must survive that.
    tokens.invalidate("access-1");
    tokens.invalidate("something-else");
    assert_eq!(tokens.access_token().as_deref(), Ok("access-2"));
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn a_revoked_grant_signs_out_and_says_so_once() {
    for body in [r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#, r#"{"error":"invalid_client"}"#] {
        let server = Server::start(move |_| Reply::status(400, body));
        let (tokens, store) = restored(&server);
        let told = Arc::new(AtomicUsize::new(0));
        let count = told.clone();
        tokens.on_authorization_expired(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(tokens.access_token(), Err(TokenError::NotAuthorized));
        assert_eq!(told.load(Ordering::SeqCst), 1);
        assert!(!tokens.is_authorized());
        assert_eq!(store.current(), None, "a grant Spotify no longer honours is not kept");
        assert_eq!(tokens.access_token(), Err(TokenError::NotAuthorized));
        assert_eq!(server.requests().len(), 1, "and it is not tried again");
        assert_eq!(told.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn the_handler_may_ask_the_tokens_something() {
    let server = Server::start(|_| Reply::status(400, r#"{"error":"invalid_grant"}"#));
    let (tokens, _) = restored(&server);
    let asked = tokens.clone();
    let seen = Arc::new(AtomicUsize::new(usize::MAX));
    let record = seen.clone();
    tokens.on_authorization_expired(move || record.store(usize::from(asked.is_authorized()), Ordering::SeqCst));
    assert_eq!(tokens.access_token(), Err(TokenError::NotAuthorized));
    assert_eq!(seen.load(Ordering::SeqCst), 0, "called outside the lock, after the sign-out");
}

#[test]
fn another_refusal_keeps_the_grant() {
    for (status, body) in [(500, "upstream trouble"), (400, r#"{"error":"invalid_request"}"#), (503, "")] {
        let server = Server::start(move |_| Reply::status(status, body));
        let (tokens, store) = restored(&server);
        let told = Arc::new(AtomicUsize::new(0));
        let count = told.clone();
        tokens.on_authorization_expired(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(tokens.access_token(), Err(TokenError::Rejected { status, body: body.into() }));
        assert!(tokens.is_authorized());
        assert_eq!(store.current(), Some(grant()));
        assert_eq!(told.load(Ordering::SeqCst), 0);
        assert_eq!(tokens.access_token(), Err(TokenError::Rejected { status, body: body.into() }), "the next call tries again");
        assert_eq!(server.requests().len(), 2);
    }
}

/// Tint asks every ten seconds what is playing: 360 questions an hour to a service that said to wait one.
#[test]
fn the_token_service_is_left_alone_for_as_long_as_it_says() {
    let server = Server::start(|_| Reply::status(429, r#"{"error":"rate limited"}"#).header("Retry-After", "3600"));
    let (tokens, store) = restored(&server);
    for _ in 0..5 {
        match tokens.access_token() {
            Err(TokenError::RateLimited { retry_after }) => assert!(retry_after > Duration::from_secs(3590), "{retry_after:?}"),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!((server.requests().len(), store.current()), (1, Some(grant())));
}

#[test]
fn those_waiting_for_a_refresh_that_failed_fail_with_it() {
    let server = Server::start(|_| {
        std::thread::sleep(Duration::from_millis(150));
        Reply::status(500, "upstream trouble")
    });
    let (tokens, _) = restored(&server);
    let start = Arc::new(Barrier::new(6));
    let callers: Vec<_> = (0..6)
        .map(|_| {
            let (tokens, start) = (tokens.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                tokens.access_token()
            })
        })
        .collect();
    for caller in callers {
        assert_eq!(caller.join().unwrap(), Err(TokenError::Rejected { status: 500, body: "upstream trouble".into() }));
    }
    assert_eq!(server.requests().len(), 1, "six calls on a failing network are one request, not six in a row");
}

#[test]
fn an_unreachable_spotify_is_a_network_error_and_keeps_the_grant() {
    // A port nothing listens on.
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let store = Arc::new(MemoryGrantStore::holding(grant()));
    let tokens = Tokens::new(Endpoints::local(port), store.clone());
    assert!(matches!(tokens.access_token(), Err(TokenError::Network(_))));
    assert!(tokens.is_authorized());
    assert_eq!(store.current(), Some(grant()));
}

#[test]
fn an_answer_that_is_not_a_token_is_refused_without_quoting_it() {
    for body in [r#"{"access_token":"","expires_in":3600}"#, r#"{"access_token":"fake-secret-token","expires_in":"soon"}"#, "<html>"] {
        let server = Server::start(move |_| Reply::json(body));
        let (tokens, store) = restored(&server);
        let error = tokens.access_token().unwrap_err();
        assert_eq!(error, TokenError::Malformed);
        assert!(!format!("{error} {error:?}").contains("fake-secret-token"));
        assert_eq!(store.current(), Some(grant()));
    }
}

#[test]
fn a_sign_out_forgets_the_grant_and_drops_a_refresh_on_the_wire() {
    let server = Server::start(|_| {
        std::thread::sleep(Duration::from_millis(200));
        token("access-late", 3600)
    });
    let (tokens, store) = restored(&server);
    let waiting = {
        let tokens = tokens.clone();
        std::thread::spawn(move || tokens.access_token())
    };
    while server.requests().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    tokens.sign_out();
    assert!(!tokens.is_authorized());
    assert_eq!(store.current(), None);
    assert_eq!(waiting.join().unwrap(), Err(TokenError::Superseded));
    assert_eq!(tokens.access_token(), Err(TokenError::NotAuthorized), "the late token signs nobody back in");
    assert_eq!(store.current(), None);
}

#[test]
fn the_store_is_read_once_and_a_useless_grant_is_no_sign_in() {
    struct Counting(MemoryGrantStore, AtomicUsize);
    impl GrantStore for Counting {
        fn load(&self) -> Option<Grant> {
            self.1.fetch_add(1, Ordering::SeqCst);
            self.0.load()
        }
        fn save(&self, grant: &Grant) {
            self.0.save(grant);
        }
        fn clear(&self) {
            self.0.clear();
        }
    }
    let server = accounts(3600);
    let store = Arc::new(Counting(MemoryGrantStore::holding(grant()), AtomicUsize::new(0)));
    let tokens = Tokens::new(server.endpoints(), store.clone());
    assert_eq!(store.1.load(Ordering::SeqCst), 0, "not before it is needed");
    assert!(tokens.is_authorized() && !tokens.has_playback_controls());
    assert_eq!(tokens.client_id().as_deref(), Some(CLIENT_ID));
    tokens.access_token().unwrap();
    assert_eq!(store.1.load(Ordering::SeqCst), 1);

    let empty = Grant { client_id: CLIENT_ID.into(), refresh_token: String::new(), scope: None };
    let tokens = Tokens::new(server.endpoints(), MemoryGrantStore::holding(empty));
    assert!(!tokens.is_authorized());
}

/// A sign-in that covers `scope`, with this refresh token.
fn held(server: &Server, client: &str, refresh: &str, scope: &str) -> (Tokens, Arc<MemoryGrantStore>) {
    let grant = Grant { client_id: client.into(), refresh_token: refresh.into(), scope: Some(scope.into()) };
    let store = Arc::new(MemoryGrantStore::holding(grant));
    (Tokens::new(server.endpoints(), store.clone()), store)
}

#[test]
fn covers_need_upload_and_both_playlist_permissions() {
    let server = accounts(3600);
    let covers = |scope| held(&server, CLIENT_ID, REFRESH_TOKEN, scope).0.has_covers();
    assert!(covers("playlist-modify-private ugc-image-upload playlist-modify-public"));
    assert!(!covers("playlist-modify-private playlist-modify-public ugc-image-upload-x"));
    assert!(!covers("playlist-modify-private ugc-image-upload"));
    assert!(!covers("ugc-image-upload playlist-modify-public"));
    assert!(server.requests().is_empty());
}

#[test]
fn a_wider_sign_in_takes_the_place_of_the_one_in_use() {
    let server = accounts(3600);
    let (tokens, store) = held(&server, CLIENT_ID, "old", LIBRARY_SCOPE);
    assert!(!tokens.has_following());
    let other = tokens.another();
    assert!(!other.is_authorized(), "it starts with nobody signed in");
    assert!(!tokens.go_on_with(&other), "nor is there anything to go on with");
    assert_eq!(store.current().unwrap().refresh_token, "old");

    let (wider, _) = held(&server, CLIENT_ID, "new", &format!("{LIBRARY_SCOPE} user-follow-modify"));
    let token = wider.access_token().unwrap();
    assert!(tokens.go_on_with(&wider));
    assert!(tokens.has_following());
    assert_eq!(store.current().unwrap().refresh_token, "new");
    assert_eq!(tokens.access_token(), Ok(token), "the token that came with it serves");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn nobody_is_signed_back_in_and_no_other_app_taken_over() {
    let server = accounts(3600);
    let (wider, _) = held(&server, CLIENT_ID, "new", "user-follow-modify");
    let (tokens, store) = held(&server, CLIENT_ID, "old", LIBRARY_SCOPE);
    tokens.sign_out();
    assert!(!tokens.go_on_with(&wider));
    assert_eq!((store.current(), tokens.is_authorized()), (None, false));

    let (tokens, store) = held(&server, "fedcba9876543210fedcba9876543210", "old", LIBRARY_SCOPE);
    assert!(!tokens.go_on_with(&wider));
    assert_eq!(store.current().unwrap().refresh_token, "old");
}

/// Everything that waits for the refresh has its token, and what the refresh brings doesn't put the old sign-in back.
#[test]
fn a_refresh_on_the_wire_ends_before_a_wider_sign_in_takes_over() {
    let server = Server::start(|_| {
        std::thread::sleep(Duration::from_millis(200));
        Reply::json(r#"{"access_token":"access-late","token_type":"Bearer","expires_in":3600,"refresh_token":"rotated"}"#)
    });
    let (tokens, store) = held(&server, CLIENT_ID, "old", LIBRARY_SCOPE);
    let waiting = {
        let tokens = tokens.clone();
        std::thread::spawn(move || tokens.access_token())
    };
    while server.requests().is_empty() {
        std::thread::sleep(Duration::from_millis(5));
    }
    let (wider, _) = held(&server, CLIENT_ID, "new", &format!("{LIBRARY_SCOPE} user-follow-modify"));
    assert!(tokens.go_on_with(&wider));
    assert_eq!(waiting.join().unwrap().as_deref(), Ok("access-late"));
    assert_eq!(store.current().unwrap().refresh_token, "new");
    assert!(tokens.has_following());
}

#[test]
fn a_grant_is_stored_as_three_fields_and_never_printed_whole() {
    let saved = serde_json::to_value(grant()).unwrap();
    assert_eq!(saved, serde_json::json!({ "client_id": CLIENT_ID, "refresh_token": REFRESH_TOKEN, "scope": LIBRARY_SCOPE }));
    let restored: Grant = serde_json::from_str(&saved.to_string()).unwrap();
    assert_eq!(restored, grant());
    // A grant saved before the scope was kept.
    let older: Grant = serde_json::from_str(&format!(r#"{{"client_id":"{CLIENT_ID}","refresh_token":"{REFRESH_TOKEN}"}}"#)).unwrap();
    assert_eq!(older.scope, None);
    assert_eq!(serde_json::to_string(&older).unwrap(), format!(r#"{{"client_id":"{CLIENT_ID}","refresh_token":"{REFRESH_TOKEN}"}}"#));

    let printed = format!("{:?}", grant());
    assert!(printed.contains(CLIENT_ID) && !printed.contains(REFRESH_TOKEN), "{printed}");
}
