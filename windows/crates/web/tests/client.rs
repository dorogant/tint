//! The client against a stand-in for Spotify: what each call asks for, what
//! it does with a refusal, how lists are paged, and each of the ways around
//! Development Mode's limits.

mod common;

use std::collections::BTreeMap;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use common::{Meter, PLAYBACK_SCOPE, LIBRARY_SCOPE, CLIENT_ID, REFRESH_TOKEN, Reply, Request, Server, album, album_track, artist, id, page, playlist, profile, slice, spotify, track};
use tint_web::{
    ApiError, Artist, Client, FollowedArtists, Grant, Library, LibraryChanges, LibraryPrefs, MemoryGrantStore, PlaybackStart, PlaybackStarter, PopularSongs, SavedAlbumsState, Search, Shelf, StartError, Tokens, TopRange,
};

/// Something valid for every endpoint, so a test of the asking has an answer.
fn anything(request: &Request) -> Reply {
    let path = request.path.strip_prefix("/v1/").expect("every call is under /v1/");
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["me"] => Reply::json(profile("fake-user", "Fake User")),
        ["search"] => Reply::json(format!(r#"{{"tracks":{0},"artists":{0},"albums":{0},"playlists":{0}}}"#, page(&[], 0, 0, false))),
        ["me", "library", "contains"] => Reply::json("[true,false]"),
        ["me", "following"] => Reply::json(following(&[], None, 0)),
        ["me", "library"] | ["me", "player"] | ["me", "player", "play"] => Reply::empty(),
        ["me", "player", "queue"] => Reply::json(r#"{"currently_playing":null,"queue":[]}"#),
        ["me", "player", "devices"] => Reply::json(r#"{"devices":[]}"#),
        ["playlists", _] => Reply::json(playlist("Mix", "fake-user", 3)),
        ["albums", _] => Reply::json(album("Album", "Artist", &[], 0, false)),
        ["tracks", _] => Reply::json(track("Song", "Artist", "Album")),
        ["artists"] => Reply::json(r#"{"artists":[]}"#),
        ["artists", _] => Reply::json(artist("Artist")),
        _ => Reply::json(page(&[], 0, 0, false)),
    }
}

/// The artists an account follows as Spotify answers it: a page inside a page, by cursor.
fn following(items: &[String], after: Option<&str>, total: usize) -> String {
    let quoted = |text: Option<String>| text.map_or("null".into(), |text| format!(r#""{text}""#));
    let next = quoted(after.map(|after| format!("https://api.spotify.com/v1/me/following?type=artist&after={after}&limit=50")));
    let after = quoted(after.map(str::to_owned));
    let items = items.join(",");
    format!(r#"{{"artists":{{"href":"https://api.spotify.com/v1/me/following","items":[{items}],"limit":50,"next":{next},"cursors":{{"after":{after}}},"total":{total}}}}}"#)
}

fn an_artist(name: &str) -> Artist {
    serde_json::from_str(&artist(name)).unwrap()
}

#[test]
fn every_call_asks_what_the_mac_asks() {
    let (server, _) = spotify(anything);
    let (client, _, _) = common::client(&server);
    let uris = ["spotify:track:a".to_owned(), "spotify:track:b".to_owned()];
    let start = PlaybackStart::new(Some("spotify:album:a"), None, Some("spotify:track:b"), None, None).unwrap();

    client.me().unwrap();
    client.my_playlists().unwrap();
    client.playlist("PLAYLIST").unwrap();
    client.playlist_items("PLAYLIST", 100).unwrap();
    client.saved_tracks(50).unwrap();
    client.saved_albums().unwrap();
    client.recently_played().unwrap();
    client.top_artists().unwrap();
    client.top_artists_over(TopRange::Year, 50).unwrap();
    client.top_tracks_over(TopRange::Months, 50).unwrap();
    client.search("daft punk & co", 10).unwrap();
    client.album("ALBUM").unwrap();
    client.album_tracks("ALBUM", 50).unwrap();
    client.track("TRACK").unwrap();
    client.artist("ARTIST").unwrap();
    client.artists(&["ONE".to_owned(), "OTHER".to_owned()]).unwrap();
    client.songs_by(&an_artist("Daft Punk"), 20).unwrap();
    client.artist_albums("ARTIST").unwrap();
    client.artist_releases("ARTIST", "single", 20).unwrap();
    client.followed_artists(None).unwrap();
    client.followed_artists(Some("LAST")).unwrap();
    client.library_contains(&uris).unwrap();
    client.save_to_library(&uris).unwrap();
    client.remove_from_library(&uris[..1]).unwrap();
    client.playback_queue().unwrap();
    client.playback_devices().unwrap();
    client.transfer("DEVICE").unwrap();
    client.start_playback(&start, "DEVICE").unwrap();

    // Parameters go in the order of their names, as the Mac sends them.
    let expected = [
        "GET /v1/me",
        "GET /v1/me/playlists?limit=50",
        "GET /v1/playlists/PLAYLIST?fields=id,uri,name,description,images,owner(id,display_name),collaborative,items(total),tracks(total)",
        "GET /v1/playlists/PLAYLIST/items?additional_types=track&limit=100&offset=100",
        "GET /v1/me/tracks?limit=50&offset=50",
        "GET /v1/me/albums?limit=50",
        "GET /v1/me/player/recently-played?limit=50",
        "GET /v1/me/top/artists?limit=30&time_range=short_term",
        "GET /v1/me/top/artists?limit=50&time_range=long_term",
        "GET /v1/me/top/tracks?limit=50&time_range=medium_term",
        "GET /v1/search?limit=10&offset=10&q=daft punk & co&type=track,artist,album,playlist",
        "GET /v1/albums/ALBUM",
        "GET /v1/albums/ALBUM/tracks?limit=50&offset=50",
        "GET /v1/tracks/TRACK",
        "GET /v1/artists/ARTIST",
        "GET /v1/artists?ids=ONE,OTHER",
        "GET /v1/search?limit=10&offset=20&q=artist:\"Daft Punk\"&type=track",
        "GET /v1/artists/ARTIST/albums?include_groups=album,single&limit=10",
        "GET /v1/artists/ARTIST/albums?include_groups=single&limit=10&offset=20",
        "GET /v1/me/following?limit=50&type=artist",
        "GET /v1/me/following?after=LAST&limit=50&type=artist",
        "GET /v1/me/library/contains?uris=spotify:track:a,spotify:track:b",
        "PUT /v1/me/library?uris=spotify:track:a,spotify:track:b",
        "DELETE /v1/me/library?uris=spotify:track:a",
        "GET /v1/me/player/queue",
        "GET /v1/me/player/devices",
        "PUT /v1/me/player",
        "PUT /v1/me/player/play?device_id=DEVICE",
    ];
    assert_eq!(server.lines(), expected);

    let requests = server.requests();
    for request in requests.iter().filter(|request| request.path != "/api/token") {
        assert_eq!(request.bearer(), Some("access-1"), "{}", request.line());
    }
    let sent = |line: &str| requests.iter().find(|request| request.line() == line).unwrap().clone();
    let transfer = sent("PUT /v1/me/player");
    assert_eq!(transfer.header("content-type"), Some("application/json"));
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&transfer.body).unwrap(), serde_json::json!({ "device_ids": ["DEVICE"], "play": false }));
    let play = sent("PUT /v1/me/player/play?device_id=DEVICE");
    assert_eq!(String::from_utf8(play.body).unwrap(), r#"{"context_uri":"spotify:album:a","offset":{"uri":"spotify:track:b"}}"#);
    let like = sent("PUT /v1/me/library?uris=spotify:track:a,spotify:track:b");
    assert_eq!((like.body.len(), like.header("content-length")), (0, Some("0")), "a PUT without a body still says how long it is");
    assert_eq!(server.to("/api/token").len(), 1, "one token served them all");
}

#[test]
fn an_id_cannot_reach_another_endpoint() {
    let (server, _) = spotify(anything);
    let (client, _, _) = common::client(&server);
    client.playlist("a/b?c#d").unwrap();
    client.playlist_items("../../me", 0).unwrap();
    let paths: Vec<String> = server.requests().into_iter().filter(|request| request.path != "/api/token").map(|request| request.path).collect();
    assert_eq!(paths, ["/v1/playlists/a%2Fb%3Fc%23d", "/v1/playlists/..%2F..%2Fme/items"]);
}

// MARK: Refusals

#[test]
fn a_401_gets_one_fresh_token_and_one_more_go() {
    let (server, desk) = spotify(|request| if request.bearer() == Some("access-2") { Reply::json(profile("fake-user", "Fake User")) } else { Reply::error(401, "The access token expired") });
    let (client, tokens, _) = common::client(&server);
    let told = Arc::new(AtomicUsize::new(0));
    let count = told.clone();
    tokens.on_authorization_expired(move || {
        count.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(client.me().unwrap().id, "fake-user");
    let bearers: Vec<Option<String>> = server.to("/v1/me").iter().map(|request| request.bearer().map(str::to_owned)).collect();
    assert_eq!(bearers, [Some("access-1".to_owned()), Some("access-2".to_owned())]);
    assert_eq!(desk.issued(), 2);
    assert_eq!(told.load(Ordering::SeqCst), 0);
}

#[test]
fn calls_refused_together_cause_exactly_one_refresh() {
    let (server, desk) = spotify(|request| {
        if request.bearer() == Some("access-2") {
            return Reply::json(profile("fake-user", "Fake User"));
        }
        // Slow to refuse, so every call is out with the old token before the
        // first of them comes back for a new one.
        std::thread::sleep(Duration::from_millis(120));
        Reply::error(401, "The access token expired")
    });
    let (client, tokens, _) = common::client(&server);
    assert_eq!(tokens.access_token().as_deref(), Ok("access-1"));

    let start = Arc::new(Barrier::new(6));
    let calls: Vec<_> = (0..6)
        .map(|_| {
            let (client, start) = (client.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                client.me()
            })
        })
        .collect();
    for call in calls {
        assert_eq!(call.join().unwrap().unwrap().id, "fake-user");
    }
    assert_eq!(desk.issued(), 2, "the token in hand, and one refresh for the six refusals");
    let refused = server.to("/v1/me").iter().filter(|request| request.bearer() == Some("access-1")).count();
    assert_eq!(refused, 6, "all six were refused with the old token");
    assert_eq!(server.to("/v1/me").len(), 12);
}

#[test]
fn a_playlist_cover_is_sent_as_plain_base64_even_after_a_token_refresh() {
    let (server, _) = spotify(|request| match request.bearer() {
        Some("access-1") => Reply::error(401, "The access token expired"),
        Some("access-2") => Reply::status(202, ""),
        _ => Reply::error(403, "Forbidden"),
    });
    let (client, _, _) = common::client(&server);
    client.upload_playlist_cover("PLAYLIST", &[0xff, 0xd8, 0xff, 0xd9]).unwrap();
    let uploads = server.to("/v1/playlists/PLAYLIST/images");
    assert_eq!(uploads.len(), 2);
    for request in uploads {
        assert_eq!(request.line(), "PUT /v1/playlists/PLAYLIST/images");
        assert_eq!(request.header("content-type"), Some("image/jpeg"));
        assert_eq!(request.body, b"/9j/2Q==");
    }
}

#[test]
fn a_new_name_is_all_that_is_sent_of_a_playlist() {
    let (server, _) = spotify(|_| Reply::status(200, ""));
    let (client, _, _) = common::client(&server);
    client.rename_playlist("PLAYLIST", "Дощ \"і\" ніч").unwrap();
    let sent = server.to("/v1/playlists/PLAYLIST");
    assert_eq!((sent.len(), sent[0].line()), (1, "PUT /v1/playlists/PLAYLIST".to_owned()));
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&sent[0].body).unwrap(), serde_json::json!({ "name": "Дощ \"і\" ніч" }));
}

#[test]
fn a_401_to_a_fresh_token_means_the_sign_in_is_over() {
    let (server, desk) = spotify(|_| Reply::error(401, "Invalid access token"));
    let (client, tokens, _) = common::client(&server);
    let told = Arc::new(AtomicUsize::new(0));
    let count = told.clone();
    tokens.on_authorization_expired(move || {
        count.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(client.me(), Err(ApiError::NotAuthorized));
    assert_eq!(server.to("/v1/me").len(), 2, "not tried a third time");
    assert_eq!(desk.issued(), 2);
    assert_eq!(told.load(Ordering::SeqCst), 1);
    assert!(tokens.is_authorized(), "the grant is kept, as on the Mac: reconnecting is the listener's to do");
}

#[test]
fn nobody_signed_in_sends_nothing() {
    let (server, _) = spotify(anything);
    let tokens = Tokens::new(server.endpoints(), MemoryGrantStore::new());
    assert_eq!(Client::new(&tokens).me(), Err(ApiError::NotAuthorized));
    assert!(server.requests().is_empty());
}

#[test]
fn a_revoked_grant_fails_the_call_as_not_authorized() {
    let server = Server::start(|request| if request.path == "/api/token" { Reply::status(400, r#"{"error":"invalid_grant"}"#) } else { anything(request) });
    let (client, tokens, _) = common::client(&server);
    assert_eq!(client.me(), Err(ApiError::NotAuthorized));
    assert!(!tokens.is_authorized());
    assert_eq!(server.lines(), Vec::<String>::new());

    let server = Server::start(|request| if request.path == "/api/token" { Reply::status(503, "busy") } else { anything(request) });
    let (client, tokens, _) = common::client(&server);
    assert_eq!(client.me(), Err(ApiError::Token { status: 503, body: "busy".into() }));
    assert!(tokens.is_authorized());
}

/// Answers 429 with these `Retry-After` values in turn (`None`: no header),
/// then succeeds.
fn limited(waits: &'static [Option<&'static str>]) -> (Server, Client, common::Sleeps) {
    let asked = AtomicUsize::new(0);
    let (server, _) = spotify(move |request| match waits.get(asked.fetch_add(1, Ordering::SeqCst)) {
        Some(Some(wait)) => Reply::error(429, "API rate limit exceeded").header("Retry-After", wait),
        Some(None) => Reply::error(429, "API rate limit exceeded"),
        None => anything(request),
    });
    let (client, _, sleeps) = common::client(&server);
    (server, client, sleeps)
}

#[test]
fn a_short_retry_after_is_waited_out() {
    let (server, client, sleeps) = limited(&[Some("3")]);
    assert_eq!(client.me().unwrap().id, "fake-user");
    assert_eq!(*sleeps.lock().unwrap(), [Duration::from_secs(3)]);
    assert_eq!(server.to("/v1/me").len(), 2);

    let (_server, client, sleeps) = limited(&[Some("15"), Some("0.5")]);
    assert!(client.me().is_ok());
    assert_eq!(*sleeps.lock().unwrap(), [Duration::from_secs(15), Duration::from_millis(500)]);
}

#[test]
fn a_429_that_does_not_say_how_long_waits_two_seconds() {
    let (_server, client, sleeps) = limited(&[None, Some("soon"), ]);
    assert!(client.me().is_ok());
    assert_eq!(*sleeps.lock().unwrap(), [Duration::from_secs(2), Duration::from_secs(2)]);

    let (_server, client, sleeps) = limited(&[Some("-5")]);
    assert!(client.me().is_ok());
    assert_eq!(*sleeps.lock().unwrap(), [Duration::from_secs(2)]);
}

#[test]
fn a_third_429_in_a_row_is_reported() {
    let (server, client, sleeps) = limited(&[Some("1"), Some("1"), Some("1"), Some("1")]);
    assert_eq!(client.me(), Err(ApiError::RateLimited { retry_after: 0.0 }));
    assert_eq!(*sleeps.lock().unwrap(), [Duration::from_secs(1); 2]);
    assert_eq!(server.to("/v1/me").len(), 3);
}

/// Another song is picked while Spotify has the first one wait. That one isn't asked for any more.
#[test]
fn a_start_that_is_no_longer_wanted_leaves_its_wait() {
    let (server, client, sleeps) = limited(&[Some("12")]);
    let start = PlaybackStart { context_uri: Some("spotify:album:made-up".into()), uris: None, offset: None, position_ms: None };
    let wanted = || sleeps.lock().unwrap().len() < 3;
    assert_eq!(client.start_playback_while(&wanted, &start, "desk"), Err(ApiError::Cancelled));
    assert_eq!((server.lines().len(), sleeps.lock().unwrap().len()), (1, 3));
    // Nor is the device it is meant for.
    let (server, client, sleeps) = limited(&[Some("12")]);
    let wanted = || sleeps.lock().unwrap().len() < 3;
    assert_eq!(client.playback_devices_while(&wanted), Err(ApiError::Cancelled));
    assert_eq!((server.lines().len(), sleeps.lock().unwrap().len()), (1, 3));

    // One that is wanted all the time sits it out.
    let (server, client, sleeps) = limited(&[Some("0.5")]);
    assert_eq!(client.start_playback_while(&|| true, &start, "desk"), Ok(()));
    assert_eq!((server.lines().len(), sleeps.lock().unwrap().iter().sum::<Duration>()), (2, Duration::from_millis(500)));
}

#[test]
fn a_long_retry_after_is_reported_at_once_and_nothing_is_sent_until_it_is_over() {
    let (server, client, sleeps) = limited(&[Some("120")]);
    assert_eq!(client.me(), Err(ApiError::RateLimited { retry_after: 120.0 }));
    assert!(sleeps.lock().unwrap().is_empty(), "two minutes are not sat through");
    assert_eq!(server.lines().len(), 1);

    // Spotify would only refuse again, and count the request against the account.
    match client.saved_tracks(0) {
        Err(ApiError::RateLimited { retry_after }) => assert!(retry_after > 100.0 && retry_after <= 120.0, "{retry_after}"),
        other => panic!("expected the wait to hold, got {other:?}"),
    }
    assert_eq!(server.lines().len(), 1, "no second request");

    // Sixteen seconds is already too long; fifteen is waited (above).
    let (_server, client, sleeps) = limited(&[Some("16")]);
    assert_eq!(client.me(), Err(ApiError::RateLimited { retry_after: 16.0 }));
    assert!(sleeps.lock().unwrap().is_empty());
}

#[test]
fn a_401_after_waiting_still_gets_its_fresh_token() {
    // The Mac counts attempts of both kinds together and takes a 401 after a
    // wait for an expired sign-in; here each kind has its own count.
    let asked = AtomicUsize::new(0);
    let (server, desk) = spotify(move |request| match asked.fetch_add(1, Ordering::SeqCst) {
        0 | 1 => Reply::error(429, "API rate limit exceeded").header("Retry-After", "1"),
        2 => Reply::error(401, "The access token expired"),
        _ => anything(request),
    });
    let (client, _, sleeps) = common::client(&server);
    assert_eq!(client.me().unwrap().id, "fake-user");
    assert_eq!(sleeps.lock().unwrap().len(), 2);
    assert_eq!((server.to("/v1/me").len(), desk.issued()), (4, 2));
}

#[test]
fn other_refusals_come_back_with_spotifys_words() {
    let (server, _) = spotify(|request| match request.path.as_str() {
        "/v1/playlists/EDITORIAL" => Reply::error(404, "Resource not found"),
        "/v1/artists/ARTIST" => Reply::error(403, "Forbidden"),
        "/v1/albums/ALBUM" => Reply::status(502, "Bad gateway"),
        "/v1/tracks/TRACK" => Reply::status(302, "").header("Location", "http://127.0.0.1:1/elsewhere"),
        _ => Reply::json("<html>not json</html>"),
    });
    let (client, _, sleeps) = common::client(&server);
    let editorial = client.playlist("EDITORIAL").unwrap_err();
    assert_eq!(editorial, ApiError::Http { status: 404, message: "Resource not found".into() });
    assert_eq!(editorial.status(), Some(404));
    assert_eq!(editorial.to_string(), "Spotify returned 404: Resource not found");
    assert_eq!(client.artist("ARTIST").unwrap_err().status(), Some(403));
    assert_eq!(client.album("ALBUM"), Err(ApiError::Http { status: 502, message: "Bad gateway".into() }));
    assert_eq!(client.track("TRACK").unwrap_err().status(), Some(302), "a redirect is not followed with the token");
    assert!(matches!(client.me(), Err(ApiError::Decode(_))));
    assert_eq!(server.lines().len(), 5, "none of these is tried again");
    assert!(sleeps.lock().unwrap().is_empty());
    assert_eq!(ApiError::NotAuthorized.status(), None);
}

#[test]
fn an_unreachable_spotify_is_a_network_error() {
    let (server, _) = spotify(anything);
    let (client, tokens, _) = common::client(&server);
    tokens.access_token().unwrap();
    // The token is in hand; now the API goes away.
    let port = server.port();
    drop(server);
    std::thread::sleep(Duration::from_millis(50));
    // Nothing may be listening there for the refusal to be immediate.
    if TcpListener::bind(("127.0.0.1", port)).is_ok() {
        assert!(matches!(client.me(), Err(ApiError::Network(_))));
    }
}

// MARK: Paging

fn playlists(total: usize, meter: Arc<Meter>) -> (Server, Client) {
    let (server, _) = spotify(move |request| {
        meter.hold(Duration::from_millis(40));
        assert_eq!(request.param("limit"), Some("50"));
        slice(request, total, 50, |index| playlist(&format!("p{index}"), "fake-user", 1))
    });
    let (client, _, _) = common::client(&server);
    (server, client)
}

#[test]
fn a_list_is_paged_to_its_end_in_order() {
    let meter = Arc::new(Meter::default());
    let (server, client) = playlists(230, meter.clone());
    let all = client.my_playlists().unwrap();
    assert_eq!(all.len(), 230);
    let names: Vec<&str> = all.iter().map(|playlist| playlist.name.as_str()).collect();
    assert_eq!(names, (0..230).map(|index| format!("p{index}")).collect::<Vec<_>>());

    let mut lines = server.lines();
    assert_eq!(lines.remove(0), "GET /v1/me/playlists?limit=50", "the first page says how many there are");
    lines.sort();
    assert_eq!(lines, [100, 150, 200, 50].map(|offset| format!("GET /v1/me/playlists?limit=50&offset={offset}")), "the rest are asked for together");
    assert_eq!(meter.most(), 4, "four pages on the wire at a time");
}

#[test]
fn a_long_list_never_has_more_than_four_pages_out() {
    let meter = Arc::new(Meter::default());
    let (server, client) = playlists(1000, meter.clone());
    assert_eq!(client.my_playlists().unwrap().len(), 1000);
    assert_eq!(server.lines().len(), 20);
    assert_eq!(meter.most(), 4);
}

#[test]
fn a_list_that_fits_one_page_costs_one_request() {
    let (server, client) = playlists(50, Arc::default());
    assert_eq!(client.my_playlists().unwrap().len(), 50);
    assert_eq!(server.lines(), ["GET /v1/me/playlists?limit=50"]);

    let (server, client) = playlists(51, Arc::default());
    assert_eq!(client.my_playlists().unwrap().len(), 51);
    assert_eq!(server.lines(), ["GET /v1/me/playlists?limit=50", "GET /v1/me/playlists?limit=50&offset=50"]);

    let (server, client) = playlists(0, Arc::default());
    assert!(client.my_playlists().unwrap().is_empty());
    assert_eq!(server.lines().len(), 1);
}

#[test]
fn saved_albums_are_unwrapped_from_every_page() {
    let (server, _) = spotify(|request| slice(request, 120, 50, |index| format!(r#"{{"added_at":"2026-01-01T00:00:00Z","album":{}}}"#, album(&format!("a{index}"), "Artist", &[], 9, false))));
    let (client, _, _) = common::client(&server);
    let albums = client.saved_albums().unwrap();
    assert_eq!(albums.len(), 120);
    assert_eq!((albums[0].album.name.as_str(), albums[119].album.name.as_str()), ("a0", "a119"));
    assert!(albums.iter().all(|saved| saved.added_at.is_some()));
    assert_eq!(server.lines().len(), 3);
    server.forget();
    let newest = client.newest_saved_album().unwrap();
    assert_eq!((newest.items[0].album.name.as_str(), newest.total), ("a0", Some(120)));
    assert_eq!(server.lines(), ["GET /v1/me/albums?limit=1"]);
}

#[test]
fn entries_spotify_blanks_are_skipped_and_the_order_kept() {
    let (server, _) = spotify(|request| {
        let from = common::offset(request);
        // Every third entry is gone, as removed playlists are.
        let items: Vec<String> = (from..(from + 50).min(120)).map(|index| if index % 3 == 0 { "null".to_owned() } else { playlist(&format!("p{index}"), "fake-user", 1) }).collect();
        Reply::json(page(&items, 120, from, from + 50 < 120))
    });
    let (client, _, _) = common::client(&server);
    let all = client.my_playlists().unwrap();
    assert_eq!(all.len(), 80);
    assert_eq!(all.iter().map(|playlist| playlist.name.as_str()).take(4).collect::<Vec<_>>(), ["p1", "p2", "p4", "p5"]);
    assert_eq!(all.last().unwrap().name, "p119");
}

#[test]
fn a_page_that_fails_fails_the_list() {
    let (server, _) = spotify(|request| if common::offset(request) == 100 { Reply::status(500, "upstream trouble") } else { slice(request, 230, 50, |index| playlist(&format!("p{index}"), "fake-user", 1)) });
    let (client, _, _) = common::client(&server);
    assert_eq!(client.my_playlists(), Err(ApiError::Http { status: 500, message: "upstream trouble".into() }));
}

#[test]
fn a_list_that_does_not_say_its_size_is_followed_link_by_link() {
    let (server, _) = spotify(|request| {
        let from = common::offset(request);
        let host = request.header("host").unwrap();
        let items: Vec<String> = (from..(from + 50).min(130)).map(|index| playlist(&format!("p{index}"), "fake-user", 1)).collect();
        let next = if from + 50 < 130 { format!(r#""http://{host}/v1/me/playlists?offset={}&limit=50""#, from + 50) } else { "null".into() };
        Reply::json(format!(r#"{{"items":[{}],"next":{next}}}"#, items.join(",")))
    });
    let (client, _, _) = common::client(&server);
    assert_eq!(client.my_playlists().unwrap().len(), 130);
    assert_eq!(server.lines(), ["GET /v1/me/playlists?limit=50", "GET /v1/me/playlists?offset=50&limit=50", "GET /v1/me/playlists?offset=100&limit=50"]);
}

/// A page of three that names itself as the next, and one that names a place after the last.
#[test]
fn a_list_that_always_names_another_page_ends() {
    for offset in [0, 3] {
        let asked = AtomicUsize::new(0);
        let (server, _) = spotify(move |request| {
            if asked.fetch_add(1, Ordering::SeqCst) == 10 {
                return Reply::status(500, "enough");
            }
            let host = request.header("host").unwrap();
            let songs: Vec<String> = ["One", "Two", "Three"].iter().map(|name| format!(r#"{{"item":{}}}"#, track(name, "Artist", "Album"))).collect();
            Reply::json(format!(r#"{{"items":[{}],"total":3,"next":"http://{host}{}?offset={offset}&limit=100"}}"#, songs.join(","), request.path))
        });
        let (client, _, _) = common::client(&server);
        assert_eq!((client.playlist_uris("PLAYLIST").map(|songs| songs.len()), server.lines().len()), (Ok(3), 1), "{offset}");
    }
}

#[test]
fn a_next_link_is_only_followed_back_to_the_api() {
    let elsewhere = Server::start(|_| Reply::json(page(&[], 0, 0, false)));
    let port = elsewhere.port();
    for next in [format!("http://127.0.0.1:{port}/v1/me/playlists?offset=50"), "https://example.invalid/v1/me/playlists".to_owned(), "not an address".to_owned()] {
        let (server, _) = spotify(move |_| Reply::json(format!(r#"{{"items":[{}],"next":"{next}"}}"#, playlist("p0", "fake-user", 1))));
        let (client, _, _) = common::client(&server);
        assert!(matches!(client.my_playlists(), Err(ApiError::Decode(_))));
    }
    assert!(elsewhere.requests().is_empty(), "the token went nowhere else");

    // The right host and the wrong part of it.
    let (server, _) = spotify(|request| {
        let host = request.header("host").unwrap();
        Reply::json(format!(r#"{{"items":[],"next":"http://{host}/api/token"}}"#))
    });
    let (client, _, _) = common::client(&server);
    assert!(matches!(client.my_playlists(), Err(ApiError::Decode(_))));
    assert_eq!(server.to("/api/token").len(), 1, "only the refresh itself");
}

#[test]
fn six_requests_at_most_are_on_the_wire_whatever_is_loading() {
    let meter = Arc::new(Meter::default());
    let held = meter.clone();
    let (server, _) = spotify(move |request| {
        held.hold(Duration::from_millis(30));
        match request.path.as_str() {
            "/v1/me" => Reply::json(profile("fake-user", "Fake User")),
            "/v1/me/albums" => slice(request, 400, 50, |index| format!(r#"{{"album":{}}}"#, album(&format!("a{index}"), "Artist", &[], 9, false))),
            _ => slice(request, 400, 50, |index| playlist(&format!("p{index}"), "fake-user", 1)),
        }
    });
    let (client, _, _) = common::client(&server);
    // Home as it loads, twice over: two long lists paging four at a time and
    // a handful of single calls.
    let calls: Vec<std::thread::JoinHandle<bool>> = (0..12)
        .map(|index| {
            let client = client.clone();
            std::thread::spawn(move || match index % 3 {
                0 => client.my_playlists().is_ok(),
                1 => client.saved_albums().is_ok(),
                _ => client.me().is_ok(),
            })
        })
        .collect();
    assert!(calls.into_iter().all(|call| call.join().unwrap()));
    assert_eq!(meter.most(), 6);
}

// MARK: Development Mode

#[test]
fn an_artists_albums_stop_at_thirty_ten_a_request() {
    let (server, _) = spotify(|request| {
        assert_eq!(request.param("limit"), Some("10"), "Development Mode's most");
        slice(request, 45, 10, |index| common::album_ref(&format!("a{index}"), "Artist"))
    });
    let (client, _, _) = common::client(&server);
    let albums = client.artist_albums("ARTIST").unwrap();
    assert_eq!(albums.len(), 30);
    assert_eq!(albums[29].name, "a29");
    let mut lines = server.lines();
    lines.sort();
    assert_eq!(
        lines,
        [
            "GET /v1/artists/ARTIST/albums?include_groups=album,single&limit=10",
            "GET /v1/artists/ARTIST/albums?include_groups=album,single&limit=10&offset=10",
            "GET /v1/artists/ARTIST/albums?include_groups=album,single&limit=10&offset=20",
        ]
    );
}

/// Search as Development Mode answers `artist:"Daft Punk"`: about five songs
/// a page of ten, `next` and `total` claiming that is all, and namesakes mixed in.
fn popular_search(request: &Request) -> Reply {
    assert_eq!(request.path, "/v1/search");
    assert_eq!((request.param("type"), request.param("limit")), (Some("track"), Some("10")));
    let from = common::offset(request);
    let songs: Vec<String> = match from {
        0 => vec![track("One More Time", "Daft Punk", "Discovery"), track("Around the World", "Daft Punk", "Homework"), track("Tribute Song", "Daft Punk Tribute", "Covers")],
        10 => vec![track("Get Lucky", "Daft Punk", "Random Access Memories"), track("one more time", "Daft Punk", "Discovery Deluxe")],
        20 => vec![track("Da Funk", "Daft Punk", "Homework")],
        30 => vec![track("Get Lucky", "Daft Punk", "Get Lucky Single"), "null".to_owned()],
        _ => Vec::new(),
    };
    Reply::json(format!(r#"{{"tracks":{}}}"#, page(&songs, songs.len(), from, false)))
}

#[test]
fn popular_is_what_search_ranks_first_for_the_artist() {
    let (server, _) = spotify(popular_search);
    let (client, _, _) = common::client(&server);
    let daft_punk = an_artist("Daft Punk");

    let first = client.songs_by(&daft_punk, 0).unwrap();
    assert_eq!(first.iter().map(|track| track.name.as_str()).collect::<Vec<_>>(), ["One More Time", "Around the World"], "the namesake's song is dropped");
    assert_eq!(server.requests().last().unwrap().param("q"), Some(r#"artist:"Daft Punk""#));
    server.forget();

    // Two pages at a time, by offset, whatever `next` and `total` claim.
    let songs = client.more_popular(&PopularSongs::new(), &daft_punk).unwrap();
    assert_eq!(songs.tracks().iter().map(|track| track.name.as_str()).collect::<Vec<_>>(), ["One More Time", "Around the World", "Get Lucky"], "a name counts once");
    assert!(songs.has_more() && songs.next_offset() == 20);
    let offsets = |server: &Server| {
        let mut offsets: Vec<usize> = server.to("/v1/search").iter().map(common::offset).collect();
        offsets.sort();
        offsets
    };
    assert_eq!(offsets(&server), [0, 10]);
    server.forget();

    let songs = client.more_popular(&songs, &daft_punk).unwrap();
    assert_eq!(songs.tracks().len(), 4);
    assert_eq!(songs.tracks()[3].name, "Da Funk");
    assert!(songs.has_more());
    assert_eq!(offsets(&server), [20, 30]);
    server.forget();

    let done = client.more_popular(&songs, &daft_punk).unwrap();
    assert_eq!(done.tracks().len(), 4);
    assert!(!done.has_more(), "nothing new came, so the list is at its end");
    assert_eq!(offsets(&server), [40, 50]);
}

#[test]
fn an_artists_name_is_quoted_safely_and_local_credits_count() {
    let (server, _) = spotify(|_| {
        let local = r#"{"artists":[{"id":null,"uri":null,"name":"The \"Quoted\" Band"}],"duration_ms":1000,"name":"Bootleg","uri":"spotify:local:x","is_local":true}"#;
        let other = r#"{"artists":[{"id":null,"uri":null,"name":"Someone Else"}],"duration_ms":1000,"name":"Other","uri":"spotify:local:y","is_local":true}"#;
        Reply::json(format!(r#"{{"tracks":{{"items":[{local},{other}],"next":null,"total":2}}}}"#))
    });
    let (client, _, _) = common::client(&server);
    let artist: Artist = serde_json::from_str(&format!(r#"{{"id":"{}","uri":"spotify:artist:x","name":"The \"Quoted\" Band"}}"#, id("x"))).unwrap();
    let songs = client.songs_by(&artist, 0).unwrap();
    assert_eq!(songs.iter().map(|track| track.name.as_str()).collect::<Vec<_>>(), ["Bootleg"], "a credit without an ID goes by name");
    assert_eq!(server.requests().last().unwrap().param("q"), Some(r#"artist:"The  Quoted  Band""#), "a quote in a name would end the phrase");
}

#[test]
fn popular_stays_as_it_was_when_a_page_fails() {
    let (server, _) = spotify(|request| if common::offset(request) == 10 { Reply::status(500, "upstream trouble") } else { popular_search(request) });
    let (client, _, _) = common::client(&server);
    assert!(client.more_popular(&PopularSongs::new(), &an_artist("Daft Punk")).is_err());
}

#[test]
fn an_artists_page_shows_what_could_be_had() {
    let whole = |request: &Request| match request.path.as_str() {
        "/v1/search" => popular_search(request),
        "/v1/artists/ARTIST/albums" => slice(request, 12, 10, |index| common::album_ref(&format!("a{index}"), "Daft Punk")),
        "/v1/artists/ARTIST" => Reply::json(artist("Daft Punk")),
        other => panic!("an artist's page doesn't ask for {other}"),
    };
    let (server, _) = spotify(whole);
    let (client, _, _) = common::client(&server);
    let page = client.artist_page("ARTIST").unwrap();
    assert_eq!((page.artist.name.as_str(), page.popular.tracks().len(), page.albums.len()), ("Daft Punk", 3, 12));
    assert_eq!(page.artist.genres, ["french house", "electro"]);
    assert!(server.lines().iter().all(|line| !line.contains("top-tracks")), "the endpoint Development Mode refuses is never asked");

    // Without the songs the page is header and albums; without the albums, header and songs.
    let (server, _) = spotify(move |request| if request.path == "/v1/search" { Reply::error(403, "Forbidden") } else { whole(request) });
    let (client, _, _) = common::client(&server);
    let page = client.artist_page("ARTIST").unwrap();
    assert_eq!((page.popular.tracks().len(), page.popular.has_more(), page.albums.len()), (0, true, 12));

    let (server, _) = spotify(move |request| if request.path.ends_with("/albums") { Reply::status(500, "") } else { whole(request) });
    let (client, _, _) = common::client(&server);
    let page = client.artist_page("ARTIST").unwrap();
    assert_eq!((page.popular.tracks().len(), page.albums.len()), (3, 0));

    let (server, _) = spotify(move |request| if request.path == "/v1/artists/ARTIST" { Reply::error(404, "Resource not found") } else { whole(request) });
    let (client, _, _) = common::client(&server);
    assert_eq!(client.artist_page("ARTIST").unwrap_err().status(), Some(404));
    assert!(server.to("/v1/search").is_empty(), "no artist, no search for its songs");
}

#[test]
fn search_asks_for_ten_of_each_kind() {
    let (server, _) = spotify(|request| {
        let songs: Vec<String> = (0..5).map(|index| track(&format!("s{index}"), "Artist", "Album")).collect();
        let lists = [playlist("Mix", "someone", 20), "null".to_owned(), playlist("Other", "someone", 5)];
        Reply::json(format!(
            r#"{{"tracks":{},"artists":{},"albums":{},"playlists":{}}}"#,
            page(&songs, 900, common::offset(request), true),
            page(&[artist("Artist")], 1, 0, false),
            page(&[common::album_ref("Album", "Artist")], 1, 0, false),
            page(&lists, 3, 0, false)
        ))
    });
    let (client, _, _) = common::client(&server);
    let found = client.search("  spaced  out ", 0).unwrap();
    assert_eq!(server.lines(), ["GET /v1/search?limit=10&offset=0&q=  spaced  out &type=track,artist,album,playlist"]);
    assert_eq!(found.tracks.as_ref().unwrap().items.len(), 5);
    assert!(found.tracks.unwrap().next.is_some());
    assert_eq!(found.artists.unwrap().items[0].name, "Artist");
    assert_eq!(found.albums.unwrap().items[0].name, "Album");
    assert_eq!(found.playlists.unwrap().items.iter().map(|playlist| playlist.name.as_str()).collect::<Vec<_>>(), ["Mix", "Other"], "search blanks playlists it won't share");
}

/// A song Spotify blanks takes its place in the list all the same.
#[test]
fn more_songs_start_after_the_places_asked_for_not_after_the_songs_shown() {
    let (server, _) = spotify(|request| {
        let offset = common::offset(request);
        let mut songs: Vec<String> = (offset..offset + 10).map(|place| track(&format!("s{place}"), "Artist", "Album")).collect();
        if offset == 0 {
            songs[4] = "null".to_owned();
        }
        Reply::json(format!(r#"{{"tracks":{}}}"#, page(&songs, 900, offset, true)))
    });
    let (client, _, _) = common::client(&server);
    let mut search = Search::new();
    let now = Instant::now();
    search.set_text("song", now);
    let first = search.poll(now + Search::DELAY).unwrap();
    search.finish(&first, first.run(&client));
    assert_eq!(search.songs().len(), 9);
    for _ in 0..2 {
        let more = search.load_more_songs().unwrap();
        search.finish(&more, more.run(&client));
    }
    let names: Vec<&str> = search.songs().iter().map(|song| song.name.as_str()).collect();
    let wanted: Vec<String> = (0..30).filter(|&place| place != 4).map(|place| format!("s{place}")).collect();
    assert_eq!(names, wanted);
}

/// Changes made one after another, before Spotify has answered the first.
#[test]
fn refused_likes_leave_the_song_and_the_count_as_spotify_has_them() {
    const SONG: &str = "spotify:track:a";
    const OTHER: &str = "spotify:track:b";
    let refused = || Err(ApiError::Network("offline".into()));
    // Whether it was liked, and whether Spotify took the change and the one back.
    for (before, there, back) in [(false, false, false), (false, true, false), (false, false, true), (true, false, false), (true, true, false), (true, true, true)] {
        let mut library = Library::new(LibraryPrefs::default());
        library.mark_liked([SONG]);
        if !before {
            let out = library.set_like(SONG, false).unwrap();
            library.finish_like(out, Ok(()));
        }
        library.set_liked_total(Some(10));
        let first = library.set_like(SONG, !before).unwrap();
        let second = library.set_like(SONG, before).unwrap();
        library.finish_like(first, if there { Ok(()) } else { refused() });
        assert_eq!(library.is_liked(SONG), Some(before), "what was asked for last is shown until it is answered");
        library.finish_like(second, if back { Ok(()) } else { refused() });
        let expected = before != (there && !back);
        assert_eq!(library.is_liked(SONG), Some(expected), "{before} {there} {back}");
        let total = 10 + i64::from(expected) - i64::from(before);
        assert_eq!(library.liked_total().map(i64::from), Some(total), "{before} {there} {back}");
    }

    // A refused like takes back its own step, not that of a like made after it.
    let mut library = Library::new(LibraryPrefs::default());
    library.set_liked_total(Some(10));
    let (first, second) = (library.set_like(SONG, true).unwrap(), library.set_like(OTHER, true).unwrap());
    assert_eq!(library.liked_total(), Some(12));
    library.finish_like(first, refused());
    library.finish_like(second, Ok(()));
    assert_eq!((library.liked_total(), library.is_liked(SONG), library.is_liked(OTHER)), (Some(11), None, Some(true)));

    // Nothing is taken back from a total Spotify has told since.
    let third = library.set_like(SONG, true).unwrap();
    library.set_liked_total(Some(11));
    library.finish_like(third, refused());
    assert_eq!(library.liked_total(), Some(11));
}

/// Said to be not liked, it would vanish from Liked Songs.
#[test]
fn a_refused_like_of_a_song_nobody_asked_about_leaves_its_heart_unknown() {
    let mut library = Library::new(LibraryPrefs::default());
    let change = library.toggle_like("spotify:track:a");
    library.finish_like(change, Err(ApiError::Http { status: 403, message: "Forbidden".into() }));
    assert_eq!(library.is_liked("spotify:track:a"), None);
}

#[test]
fn liked_state_is_asked_forty_uris_a_call() {
    let (server, _) = spotify(|request| {
        let uris: Vec<&str> = request.param("uris").unwrap().split(',').collect();
        assert!(uris.len() <= 40);
        // Every song with an even number is liked.
        let flags: Vec<&str> = uris.iter().map(|uri| if uri.rsplit(':').next().unwrap().parse::<usize>().unwrap() % 2 == 0 { "true" } else { "false" }).collect();
        Reply::json(format!("[{}]", flags.join(",")))
    });
    let (client, _, _) = common::client(&server);
    let uris: Vec<String> = (0..95).map(|index| format!("spotify:track:{index}")).collect();
    let flags = client.library_contains(&uris).unwrap();
    assert_eq!(flags.len(), 95);
    assert!(flags.iter().enumerate().all(|(index, (uri, liked))| *uri == uris[index] && *liked == (index % 2 == 0)));
    let sizes: Vec<usize> = server.to("/v1/me/library/contains").iter().map(|request| request.param("uris").unwrap().split(',').count()).collect();
    assert_eq!(sizes, [40, 40, 15]);
    assert!(client.library_contains(&[]).unwrap().is_empty());
    assert_eq!(server.to("/v1/me/library/contains").len(), 3, "nothing to ask, nothing sent");
}

#[test]
fn several_artists_come_in_one_answer_without_those_that_are_gone() {
    let (server, _) = spotify(|_| Reply::json(format!(r#"{{"artists":[{},null,{}]}}"#, artist("Air"), artist("Zaz"))));
    let (client, _, _) = common::client(&server);
    let found = client.artists(&["Air", "Gone", "Zaz"].map(id)).unwrap();
    assert_eq!(found.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>(), ["Air", "Zaz"]);
    assert_eq!(server.lines().len(), 1);
}

#[test]
fn followed_artists_come_a_page_at_a_time_by_cursor() {
    let (server, _) = spotify(|request| match request.param("after") {
        // Spotify has null where an artist is gone, and one without a portrait has no pictures.
        None => {
            let bare = format!(r#"{{"id":"{0}","images":[],"name":"Bare","type":"artist","uri":"spotify:artist:{0}"}}"#, id("Bare"));
            Reply::json(following(&[artist("Air"), "null".into(), bare], Some(&id("Bare")), 4))
        }
        Some(after) => {
            assert_eq!(after, id("Bare"));
            Reply::json(following(&[artist("Zaz")], None, 4))
        }
    });
    let (client, _, _) = common::client(&server);
    let names = |page: &FollowedArtists| page.artists.iter().map(|artist| artist.name.clone()).collect::<Vec<_>>();
    let first = client.followed_artists(None).unwrap();
    assert_eq!((names(&first), first.after.clone(), first.total), (vec!["Air".into(), "Bare".into()], Some(id("Bare")), Some(4)));
    let last = client.followed_artists(first.after.as_deref()).unwrap();
    assert_eq!((names(&last), last.after, last.total), (vec!["Zaz".into()], None, Some(4)));
    assert_eq!(server.lines().len(), 2);
}

/// Where the cursor is missing, `next` has it. With neither, nobody can say that this was all of them.
#[test]
fn a_page_of_artists_with_more_after_it_says_where_or_is_an_error() {
    let next = |after: &str| format!(r#""https://api.spotify.com/v1/me/following?type=artist{after}&limit=50""#);
    let (on, off) = (next("&after=LAST"), next(""));
    let of = |next: &str, cursors: &str| {
        let answer = format!(r#"{{"artists":{{"items":[{}],"next":{next}{cursors},"total":9,"limit":50}}}}"#, artist("Air"));
        serde_json::from_str::<FollowedArtists>(&answer).map(|page| page.after)
    };
    let missing = ["", r#","cursors":null"#, r#","cursors":{}"#, r#","cursors":{"after":null}"#, r#","cursors":{"after":""}"#];
    for cursors in missing {
        assert_eq!(of(&on, cursors).unwrap().as_deref(), Some("LAST"), "{cursors}");
        for next in [&*off, &next("&after="), r#""nowhere""#] {
            assert!(of(next, cursors).is_err(), "{next} {cursors}");
        }
        assert_eq!(of("null", cursors).unwrap(), None, "{cursors}");
    }
    // Its own word counts first, and null is the end whatever the cursor says.
    let cursor = r#","cursors":{"after":"OWN"}"#;
    assert_eq!((of(&on, cursor).unwrap().as_deref(), of("null", cursor).unwrap()), (Some("OWN"), None));
}

#[test]
fn an_answer_that_is_no_list_of_artists_is_an_error() {
    let (server, _) = spotify(|_| Reply::json(page(&[], 0, 0, false)));
    let (client, _, _) = common::client(&server);
    assert!(matches!(client.followed_artists(None), Err(ApiError::Decode(_))), "nobody followed is not what it says");
}

#[test]
fn a_short_answer_about_liked_state_leaves_the_rest_unknown() {
    let (server, _) = spotify(|_| Reply::json("[true]"));
    let (client, _, _) = common::client(&server);
    let uris = ["spotify:track:a".to_owned(), "spotify:track:b".to_owned()];
    assert_eq!(client.library_contains(&uris).unwrap(), [("spotify:track:a".to_owned(), true)]);
}

#[test]
fn an_album_with_more_than_fifty_songs_is_read_to_its_end() {
    let (server, _) = spotify(|request| match request.path.as_str() {
        "/v1/albums/ALBUM" => {
            let songs: Vec<String> = (0..50).map(|index| album_track(&format!("s{index}"), "Artist", index + 1)).collect();
            Reply::json(album("Box Set", "Artist", &songs, 120, true))
        }
        "/v1/albums/ALBUM/tracks" => slice(request, 120, 50, |index| album_track(&format!("s{index}"), "Artist", index as u32 + 1)),
        other => panic!("an album's page doesn't ask for {other}"),
    });
    let (client, _, _) = common::client(&server);
    let page = client.album_page("ALBUM").unwrap();
    assert_eq!(server.lines(), ["GET /v1/albums/ALBUM", "GET /v1/albums/ALBUM/tracks?limit=50&offset=50", "GET /v1/albums/ALBUM/tracks?limit=50&offset=100"]);
    assert_eq!(page.entries.len(), 120);
    assert_eq!(page.album.total_tracks, Some(120));
    assert!(page.entries.iter().enumerate().all(|(index, entry)| entry.id == index as i64 && entry.track.name == format!("s{index}")));
    // Album tracks come without their album; the page attaches it.
    let attached = page.entries[77].track.album.as_ref().unwrap();
    assert_eq!((attached.name.as_str(), attached.year(), attached.total_tracks), ("Box Set", Some("2013"), Some(120)));
    assert_eq!(page.total_ms(), 120 * 180_000);
    assert!(page.entries[0].track.explicit);
}

/// An entry that can't be read has a place in the list, though it isn't on the page.
#[test]
fn an_album_with_an_entry_left_out_has_no_song_twice() {
    let song = |index: usize| if index == 7 { "null".to_owned() } else { album_track(&format!("s{index}"), "Artist", index as u32 + 1) };
    let (server, _) = spotify(move |request| match request.path.as_str() {
        "/v1/albums/ALBUM" => Reply::json(album("Box Set", "Artist", &(0..50).map(song).collect::<Vec<_>>(), 60, true)),
        _ => slice(request, 60, 50, song),
    });
    let (client, _, _) = common::client(&server);
    let names: Vec<String> = client.album_page("ALBUM").unwrap().entries.into_iter().map(|entry| entry.track.name).collect();
    assert_eq!(names, (0..60).filter(|index| *index != 7).map(|index| format!("s{index}")).collect::<Vec<_>>());
}

#[test]
fn an_album_that_always_names_another_page_ends() {
    let songs = || ["One", "Two", "Three"].iter().map(|name| album_track(name, "Artist", 1)).collect::<Vec<_>>();
    let asked = AtomicUsize::new(0);
    let (server, _) = spotify(move |request| match request.path.as_str() {
        _ if asked.fetch_add(1, Ordering::SeqCst) == 10 => Reply::status(500, "enough"),
        "/v1/albums/ALBUM" => Reply::json(album("Album", "Artist", &songs(), 3, true)),
        _ => Reply::json(page(&songs(), 3, 0, true)),
    });
    let (client, _, _) = common::client(&server);
    assert_eq!((client.album_page("ALBUM").map(|page| page.entries.len()), server.lines().len()), (Ok(3), 1));
}

// MARK: What is kept

/// Keeps every answer, by the address without the server in front of it.
#[derive(Default)]
struct Kept {
    answers: Mutex<BTreeMap<String, Vec<u8>>>,
    /// They are as good as new ones.
    good: AtomicBool,
}

impl Kept {
    fn path(address: &str) -> String {
        address.split_once("/v1/").expect("every call is under /v1/").1.to_owned()
    }

    fn paths(&self) -> Vec<String> {
        self.answers.lock().unwrap().keys().cloned().collect()
    }
}

impl Shelf for Kept {
    fn last(&self, address: &str) -> Option<Vec<u8>> {
        self.answers.lock().unwrap().get(&Kept::path(address)).cloned()
    }

    fn good(&self, address: &str) -> Option<Vec<u8>> {
        self.last(address).filter(|_| self.good.load(Ordering::SeqCst))
    }

    fn keep(&self, address: &str, answer: Vec<u8>) {
        self.answers.lock().unwrap().insert(Kept::path(address), answer);
    }
}

#[test]
fn what_spotify_answered_is_kept_and_told_again_without_asking() {
    let (server, _) = spotify(|request| if request.path == "/v1/albums/GONE" { Reply::error(404, "Resource not found") } else { anything(request) });
    let (plain, _, _) = common::client(&server);
    assert!(plain.recalling().is_none(), "there is nothing to tell from");
    let shelf = Arc::new(Kept::default());
    let client = plain.keeping(shelf.clone());
    let recalling = client.recalling().unwrap();

    assert!(recalling.me().is_err());
    assert!(server.requests().is_empty(), "one that recalls sends nothing, not even for a token");
    client.me().unwrap();
    client.saved_tracks(50).unwrap();
    client.save_to_library(&["spotify:track:a".to_owned()]).unwrap();
    assert!(client.album("GONE").is_err());
    assert_eq!(shelf.paths(), ["me", "me/tracks?limit=50&offset=50"], "a refusal isn't an answer, and a change has none to keep");

    server.forget();
    assert_eq!(recalling.me().unwrap().id, "fake-user");
    assert!(recalling.saved_tracks(50).is_ok());
    assert!(recalling.saved_tracks(0).is_err(), "another page is another question");
    assert!(server.requests().is_empty());

    // Spotify is asked all the same, but for what the app finds as good as new.
    client.me().unwrap();
    assert_eq!(server.lines(), ["GET /v1/me"]);
    server.forget();
    shelf.good.store(true, Ordering::SeqCst);
    assert_eq!(client.apart().me().unwrap().id, "fake-user");
    assert!(server.requests().is_empty());

    // One that can't be read is asked for, and is whole again then.
    shelf.keep("https://api.spotify.com/v1/me", b"{\"id\":".to_vec());
    assert!(recalling.me().is_err());
    assert_eq!(client.me().unwrap().id, "fake-user");
    assert_eq!(server.lines(), ["GET /v1/me"]);
    assert_eq!(recalling.me().unwrap().id, "fake-user");
}

#[test]
fn a_library_is_filled_in_from_what_was_kept_and_an_answer_that_fails_takes_nothing_of_it_away() {
    let refuses = Arc::new(AtomicBool::new(false));
    let silent = refuses.clone();
    let (server, _) = spotify(move |request| match request.path.as_str() {
        _ if silent.load(Ordering::SeqCst) => Reply::error(500, "down"),
        "/v1/me/playlists" => Reply::json(page(&[playlist("Mix", "fake-user", 3)], 1, 0, false)),
        "/v1/me/top/artists" => Reply::json(page(&[artist("Artist")], 1, 0, false)),
        "/v1/me/player/recently-played" => {
            let song = track("Song", "Artist", "Album");
            Reply::json(page(&[format!(r#"{{"track":{song},"played_at":"2026-01-01T00:00:00Z","context":null}}"#)], 1, 0, false))
        }
        "/v1/me/albums" => Reply::json(page(&[format!(r#"{{"added_at":"2026-01-01T00:00:00Z","album":{}}}"#, album("Album", "Artist", &[], 0, false))], 1, 0, false)),
        _ => anything(request),
    });
    let (plain, _, _) = common::client(&server);
    let client = plain.keeping(Arc::new(Kept::default()));

    let mut library = Library::new(LibraryPrefs::default());
    assert_eq!(library.recall(&client.recalling().unwrap()), LibraryChanges::NONE);
    assert_eq!((library.profile(), library.load_error(), library.saved_albums_state()), (None, None, SavedAlbumsState::Loading), "nothing kept isn't a failure");
    for load in library.start(true) {
        library.apply(load.run(&client));
    }

    // The next start, before Spotify has said a word.
    let mut library = Library::new(LibraryPrefs::default());
    let all = LibraryChanges::PROFILE | LibraryChanges::PLAYLISTS | LibraryChanges::RECENT | LibraryChanges::TOP_ARTISTS | LibraryChanges::SAVED_ALBUMS;
    server.forget();
    assert_eq!(library.recall(&client.recalling().unwrap()), all);
    assert!(server.requests().is_empty());
    let here = |library: &Library| {
        let shelves = [library.playlists().len(), library.recent().len(), library.top_artists().len(), library.saved_albums().len()];
        (library.profile().unwrap().id.clone(), shelves, library.saved_albums_state())
    };
    let kept = ("fake-user".to_owned(), [1; 4], SavedAlbumsState::Loaded);
    assert_eq!(here(&library), kept);

    refuses.store(true, Ordering::SeqCst);
    let loads = library.start(true);
    assert_eq!(loads.len(), 4, "Spotify is still asked for all of it");
    for load in loads {
        library.apply(load.run(&client));
    }
    assert_eq!(here(&library), kept);
    assert_eq!(library.load_error().and_then(ApiError::status), Some(500));
}

/// The album used last is first, whether it was saved or played from then, and whatever order Spotify lists them in.
#[test]
fn saved_albums_go_by_when_they_were_saved_or_played_from() {
    let saved = |name: &str, day: u32| format!(r#"{{"added_at":"2026-01-{day:02}T00:00:00Z","album":{}}}"#, album(name, "Artist", &[], 0, false));
    let (server, _) = spotify(move |request| match request.path.as_str() {
        "/v1/me/playlists" => Reply::json(page(&[playlist("Mix", "fake-user", 3)], 1, 0, false)),
        "/v1/me/albums" => Reply::json(page(&[saved("Old", 1), saved("New", 20), saved("Played", 2), saved("Older", 1)], 4, 0, false)),
        "/v1/me/player/recently-played" => {
            let context = format!(r#"{{"type":"album","uri":"{}"}}"#, serde_json::from_str::<serde_json::Value>(&album("Played", "Artist", &[], 0, false)).unwrap()["uri"].as_str().unwrap());
            Reply::json(page(&[format!(r#"{{"track":{},"played_at":"2026-01-10T00:00:00Z","context":{context}}}"#, track("Song", "Artist", "Played"))], 1, 0, false))
        }
        _ => anything(request),
    });
    let (client, _, _) = common::client(&server);
    let names = |library: &Library| library.saved_albums().iter().map(|album| album.name.clone()).collect::<Vec<_>>();
    // In whichever order the answers come.
    for turned in [false, true] {
        let mut library = Library::new(LibraryPrefs::default());
        let mut loads = library.start(true);
        if turned {
            loads.reverse();
        }
        for load in loads {
            library.apply(load.run(&client));
        }
        assert_eq!(names(&library), ["New", "Played", "Old", "Older"]);
        let old = library.saved_albums()[2].id.clone();
        let now = 1_780_000_000;
        assert_eq!(library.note_used(&old, now), (LibraryChanges::SAVED_ALBUMS, true));
        assert_eq!((names(&library), library.album_used(&old)), (vec!["Old".into(), "New".into(), "Played".into(), "Older".into()], Some(now)));
        assert_eq!(library.note_used(&old, now + 1), (LibraryChanges::NONE, true));
    }
}

// MARK: Starting playback

fn with_playback(server: &Server) -> Client {
    let grant = Grant { client_id: CLIENT_ID.into(), refresh_token: REFRESH_TOKEN.into(), scope: Some(format!("{LIBRARY_SCOPE} {PLAYBACK_SCOPE}")) };
    Client::new(&Tokens::new(server.endpoints(), MemoryGrantStore::holding(grant)))
}

fn device(id: &str, name: &str, active: bool, restricted: bool) -> String {
    let id = if id.is_empty() { "null".to_owned() } else { format!(r#""{id}""#) };
    format!(r#"{{"id":{id},"is_active":{active},"is_private_session":false,"is_restricted":{restricted},"name":"{name}","type":"Computer","volume_percent":70,"supports_volume":true}}"#)
}

#[test]
fn a_device_that_lacks_something_hides_none_of_the_others() {
    let nameless = r#"{"id":"tv","name":null,"type":"TV","is_active":false,"is_restricted":false}"#;
    let (server, _) = spotify(move |_| Reply::json(format!(r#"{{"devices":[{nameless},{}]}}"#, device("phone", "Phone", true, false))));
    let (client, _, _) = common::client(&server);
    let devices = client.playback_devices().map(|devices| devices.into_iter().map(|device| device.name).collect::<Vec<_>>());
    assert_eq!(devices, Ok(vec!["Phone".to_owned()]));
}

#[test]
fn playback_starts_on_the_device_of_that_name_and_remembers_it() {
    let known = Arc::new(AtomicUsize::new(1));
    let current = known.clone();
    let (server, _) = spotify(move |request| match request.path.as_str() {
        "/v1/me/player/devices" => {
            let devices = [device("", "Tint", false, false), device("restricted", "Tint", true, true), device("other", "Tint", false, false), device("phone", "Phone", true, false), device(&format!("tint-{}", current.load(Ordering::SeqCst)), "Tint", true, false)];
            Reply::json(format!(r#"{{"devices":[{}]}}"#, devices.join(",")))
        }
        "/v1/me/player/play" if request.param("device_id") == Some(&format!("tint-{}", current.load(Ordering::SeqCst))) => Reply::empty(),
        "/v1/me/player/play" => Reply::error(404, "Device not found"),
        other => panic!("starting playback doesn't ask for {other}"),
    });
    let client = with_playback(&server);
    let starter = PlaybackStarter::new();
    let start = PlaybackStart::new(Some("spotify:playlist:p"), None, Some("spotify:track:t"), None, None).unwrap();

    assert_eq!(starter.start(&client, &start, "Tint"), Ok(()));
    assert_eq!(server.lines(), ["GET /v1/me/player/devices", "PUT /v1/me/player/play?device_id=tint-1"], "the one that is playing and takes commands");
    server.forget();

    assert_eq!(starter.start(&client, &start, "Tint"), Ok(()));
    assert_eq!(server.lines(), ["PUT /v1/me/player/play?device_id=tint-1"], "found once, remembered");
    server.forget();

    // Spotify gives the device a new ID: the old one answers 404 and it is looked for again.
    known.store(2, Ordering::SeqCst);
    assert_eq!(starter.start(&client, &start, "Tint"), Ok(()));
    assert_eq!(server.lines(), ["PUT /v1/me/player/play?device_id=tint-1", "GET /v1/me/player/devices", "PUT /v1/me/player/play?device_id=tint-2"]);

    assert_eq!(starter.start(&client, &start, "Nothing Called This"), Err(StartError::DeviceNotFound));
}

#[test]
fn playback_is_not_asked_for_without_its_scopes() {
    let (server, _) = spotify(anything);
    let (client, _, _) = common::client(&server);
    assert!(!client.has_playback_permission());
    let start = PlaybackStart::new(Some("spotify:playlist:p"), None, Some("spotify:track:t"), None, None).unwrap();
    assert_eq!(PlaybackStarter::new().start(&client, &start, "Tint"), Err(StartError::NotPermitted));
    assert!(server.requests().is_empty());
    assert!(with_playback(&server).has_playback_permission());
}

#[test]
fn an_endpoint_refused_while_starting_is_passed_on() {
    let (server, _) = spotify(|_| Reply::error(403, "Player command failed: Premium required"));
    let start = PlaybackStart::new(Some("spotify:playlist:p"), None, Some("spotify:track:t"), None, None).unwrap();
    match PlaybackStarter::new().start(&with_playback(&server), &start, "Tint") {
        Err(StartError::Api(error)) => assert_eq!(error.status(), Some(403)),
        other => panic!("expected the refusal, got {other:?}"),
    }
}
