//! What goes to the Web API when a song is chosen in a list: `WebStart` and
//! `playback_start`, against tint-web's stand-in for Spotify on 127.0.0.1. Only
//! the server is synthetic; the client and the starter are the production ones.
//! Every ID here is made up.

#[path = "../../web/tests/common/mod.rs"]
mod spotify;

use spotify::{CLIENT_ID, LIBRARY_SCOPE, PLAYBACK_SCOPE, REFRESH_TOKEN, Reply, Server};
use tint_player::{PlayRequest, WebStart, playback_start};
use tint_soloist::{DEVICE_NAME, RemoteStart};
use tint_web::{Client, Grant, MemoryGrantStore, StartError, Tokens};

fn uris(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| format!("spotify:track:{name}")).collect()
}

/// A sign-in that covers playback, as after "Connect Queue and Devices".
fn with_playback(server: &Server) -> Client {
    let grant = Grant { client_id: CLIENT_ID.into(), refresh_token: REFRESH_TOKEN.into(), scope: Some(format!("{LIBRARY_SCOPE} {PLAYBACK_SCOPE}")) };
    Client::new(&Tokens::new(server.endpoints(), MemoryGrantStore::holding(grant)))
}

/// Spotify with Tint among the devices, as `tint-device`, and a phone that plays.
fn spotify_with_tint() -> Server {
    spotify::spotify(|request| match request.path.as_str() {
        "/v1/me/player/devices" => Reply::json(
            r#"{"devices":[
                {"id":"phone-device","is_active":true,"is_restricted":false,"name":"Phone","type":"Smartphone"},
                {"id":"tint-device","is_active":false,"is_restricted":false,"name":"Tint","type":"Computer"}]}"#,
        ),
        "/v1/me/player/play" => Reply::empty(),
        other => panic!("starting playback doesn't ask for {other}"),
    })
    .0
}

fn body(server: &Server) -> String {
    let play = server.to("/v1/me/player/play");
    assert_eq!(play.len(), 1);
    String::from_utf8(play[0].body.clone()).unwrap()
}

#[test]
fn a_song_chosen_in_a_playlist_starts_the_playlist_at_it_on_tints_device() {
    // As the playlist page sends it (`play_rows`): the context, the rows around
    // the song, the song and where it is among them.
    let request = PlayRequest {
        context_uri: Some("spotify:playlist:made-up-list".into()),
        tracks: Some(uris(&["one", "two", "three"])),
        start_uri: Some("spotify:track:two".into()),
        start_index: Some(1),
        ..PlayRequest::default()
    };
    let server = spotify_with_tint();
    let start = WebStart::new(with_playback(&server));
    assert!(start.takes(&request));
    start.start(&request, DEVICE_NAME, &|| true).unwrap();
    assert_eq!(server.lines(), ["GET /v1/me/player/devices", "PUT /v1/me/player/play?device_id=tint-device"]);
    assert_eq!(body(&server), r#"{"context_uri":"spotify:playlist:made-up-list","offset":{"uri":"spotify:track:two"}}"#);
}

/// A playlist can hold a song twice. The place is Spotify's own where no rows come with it.
#[test]
fn the_second_copy_of_a_song_in_a_playlist_starts_at_its_place() {
    let request = PlayRequest {
        context_uri: Some("spotify:playlist:made-up-list".into()),
        start_uri: Some("spotify:track:two".into()),
        start_index: Some(120),
        ..PlayRequest::default()
    };
    assert_eq!(serde_json::to_string(&playback_start(&request).unwrap()).unwrap(), r#"{"context_uri":"spotify:playlist:made-up-list","offset":{"position":120}}"#);
}

#[test]
fn an_album_starts_at_the_chosen_song_too() {
    let request = PlayRequest {
        context_uri: Some("spotify:album:made-up-album".into()),
        tracks: Some(uris(&["one", "two"])),
        start_uri: Some("spotify:track:one".into()),
        start_index: Some(0),
        position_ms: Some(2500),
        ..PlayRequest::default()
    };
    let start = playback_start(&request).unwrap();
    assert_eq!(serde_json::to_string(&start).unwrap(), r#"{"context_uri":"spotify:album:made-up-album","offset":{"uri":"spotify:track:one"},"position_ms":2500}"#);
}

#[test]
fn liked_songs_search_results_and_top_songs_go_as_the_list_shown() {
    // Liked Songs takes no offset (nor does an artist), so the rows go along.
    let liked = PlayRequest {
        context_uri: Some("spotify:user:made-up-user:collection".into()),
        tracks: Some(uris(&["a", "b", "c"])),
        start_uri: Some("spotify:track:c".into()),
        start_index: Some(2),
        ..PlayRequest::default()
    };
    assert_eq!(
        serde_json::to_string(&playback_start(&liked).unwrap()).unwrap(),
        r#"{"uris":["spotify:track:a","spotify:track:b","spotify:track:c"],"offset":{"position":2}}"#
    );
    // Search, an artist's top songs, Stats: a list and no context.
    let list = PlayRequest { tracks: Some(uris(&["a", "b", "a"])), start_uri: Some("spotify:track:a".into()), start_index: Some(2), ..PlayRequest::default() };
    assert_eq!(serde_json::to_string(&playback_start(&list).unwrap()).unwrap(), r#"{"uris":["spotify:track:a","spotify:track:b","spotify:track:a"],"offset":{"position":2}}"#);
    let below_zero = PlayRequest { start_index: Some(-1), ..list };
    assert_eq!(playback_start(&below_zero).unwrap().offset.unwrap().position, Some(0), "an index that names no row: the first copy of the song");
}

#[test]
fn what_one_uri_says_is_left_to_soloist() {
    let server = spotify_with_tint();
    let start = WebStart::new(with_playback(&server));
    let lone = [
        // A page's Play button: the whole playlist from its top.
        PlayRequest { context_uri: Some("spotify:playlist:made-up-list".into()), ..PlayRequest::default() },
        // A mix song, or a recent song played from nowhere.
        PlayRequest { tracks: Some(uris(&["one"])), start_uri: Some("spotify:track:one".into()), ..PlayRequest::default() },
        // A recent song played from an artist: no offset for artists.
        PlayRequest { context_uri: Some("spotify:artist:made-up".into()), start_uri: Some("spotify:track:one".into()), ..PlayRequest::default() },
    ];
    for request in &lone {
        assert!(!start.takes(request), "{request:?}");
    }
    assert!(server.requests().is_empty());
}

#[test]
fn without_the_playback_scopes_nothing_is_asked_and_soloist_plays_the_song() {
    let server = spotify_with_tint();
    let library_only = Grant { client_id: CLIENT_ID.into(), refresh_token: REFRESH_TOKEN.into(), scope: Some(LIBRARY_SCOPE.into()) };
    let start = WebStart::new(Client::new(&Tokens::new(server.endpoints(), MemoryGrantStore::holding(library_only))));
    let request = PlayRequest { context_uri: Some("spotify:playlist:made-up-list".into()), start_uri: Some("spotify:track:two".into()), ..PlayRequest::default() };
    // Taken all the same, as on the Mac: the refusal is what sends it back to
    // Soloist, which then plays the chosen song by itself.
    assert!(start.takes(&request));
    let refused = start.start(&request, DEVICE_NAME, &|| true).unwrap_err();
    assert_eq!(refused.downcast_ref::<StartError>(), Some(&StartError::NotPermitted));
    assert!(server.requests().is_empty());
}
