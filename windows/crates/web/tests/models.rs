//! Answers shaped like Spotify's, written out by hand with made-up values, and
//! what each model keeps of them: above all where Spotify sends `null`, leaves
//! a key out, or puts something else where a song should be.

mod common;

use common::{Reply, spotify};
use tint_web::{Album, AlbumRef, Artist, ConnectDevice, Paging, PlayHistory, PlaybackQueue, PlaylistItem, PlaylistRef, SavedAlbum, SavedTrack, SearchResults, Timestamp, Track, UserProfile, best_image};

fn decode<T: serde::de::DeserializeOwned>(json: &str) -> T {
    serde_json::from_str(json).unwrap_or_else(|error| panic!("{error}\n{json}"))
}

const TRACK: &str = r#"{
  "album": {
    "album_type": "album",
    "artists": [{"external_urls": {"spotify": "https://open.spotify.com/artist/1111111111111111111111"}, "href": "https://api.spotify.com/v1/artists/1111111111111111111111", "id": "1111111111111111111111", "name": "The Placeholders", "type": "artist", "uri": "spotify:artist:1111111111111111111111"}],
    "available_markets": ["NL", "UA"],
    "external_urls": {"spotify": "https://open.spotify.com/album/2222222222222222222222"},
    "href": "https://api.spotify.com/v1/albums/2222222222222222222222",
    "id": "2222222222222222222222",
    "images": [
      {"height": 640, "url": "https://i.scdn.co/image/fake-640", "width": 640},
      {"height": 300, "url": "https://i.scdn.co/image/fake-300", "width": 300},
      {"height": 64, "url": "https://i.scdn.co/image/fake-64", "width": 64}
    ],
    "is_playable": true,
    "name": "Lorem Ipsum",
    "release_date": "2019-05-31",
    "release_date_precision": "day",
    "total_tracks": 12,
    "type": "album",
    "uri": "spotify:album:2222222222222222222222"
  },
  "artists": [
    {"external_urls": {"spotify": "https://open.spotify.com/artist/1111111111111111111111"}, "href": "https://api.spotify.com/v1/artists/1111111111111111111111", "id": "1111111111111111111111", "name": "The Placeholders", "type": "artist", "uri": "spotify:artist:1111111111111111111111"},
    {"external_urls": {"spotify": "https://open.spotify.com/artist/3333333333333333333333"}, "href": "https://api.spotify.com/v1/artists/3333333333333333333333", "id": "3333333333333333333333", "name": "Guest", "type": "artist", "uri": "spotify:artist:3333333333333333333333"}
  ],
  "available_markets": ["NL", "UA"],
  "disc_number": 1,
  "duration_ms": 215306,
  "explicit": true,
  "external_ids": {"isrc": "ZZZZZ0000001"},
  "external_urls": {"spotify": "https://open.spotify.com/track/4444444444444444444444"},
  "href": "https://api.spotify.com/v1/tracks/4444444444444444444444",
  "id": "4444444444444444444444",
  "is_local": false,
  "is_playable": true,
  "linked_from": {"id": "5555555555555555555555", "type": "track", "uri": "spotify:track:5555555555555555555555"},
  "name": "Dolor Sit Amet",
  "popularity": 61,
  "preview_url": null,
  "track_number": 7,
  "type": "track",
  "uri": "spotify:track:4444444444444444444444"
}"#;

/// A file from the person's own disk, as a playlist lists it: no IDs anywhere,
/// an album that is only a name.
const LOCAL_FILE: &str = r#"{
  "album": {"album_type": null, "artists": [], "available_markets": [], "external_urls": {}, "href": null, "id": null, "images": [], "name": "Home Recordings", "release_date": null, "release_date_precision": null, "type": "album", "uri": null},
  "artists": [{"external_urls": {}, "href": null, "id": null, "name": "A Friend", "type": "artist", "uri": null}],
  "available_markets": [],
  "disc_number": 0,
  "duration_ms": 187000,
  "explicit": false,
  "external_ids": {},
  "external_urls": {},
  "href": null,
  "id": null,
  "is_local": true,
  "name": "Demo Tape",
  "popularity": 0,
  "preview_url": null,
  "track_number": 0,
  "type": "track",
  "uri": "spotify:local:A+Friend:Home+Recordings:Demo+Tape:187"
}"#;

/// A podcast episode, where the queue holds one: nothing a song has.
const EPISODE: &str = r#"{
  "audio_preview_url": null, "description": "An episode.", "duration_ms": 1800000, "explicit": false,
  "href": "https://api.spotify.com/v1/episodes/6666666666666666666666", "id": "6666666666666666666666",
  "images": [{"height": 640, "url": "https://i.scdn.co/image/fake-episode", "width": 640}],
  "name": "Episode One", "release_date": "2026-01-01", "show": {"id": "7777777777777777777777", "name": "A Show", "publisher": "Someone"},
  "type": "episode", "uri": "spotify:episode:6666666666666666666666"
}"#;

#[test]
fn a_song_keeps_what_a_row_and_now_playing_show() {
    let track: Track = decode(TRACK);
    assert_eq!(track.id.as_deref(), Some("4444444444444444444444"));
    assert_eq!(track.uri, "spotify:track:4444444444444444444444");
    assert_eq!((track.name.as_str(), track.duration_ms, track.explicit), ("Dolor Sit Amet", 215_306, true));
    assert_eq!(track.track_number, Some(7));
    assert_eq!((track.is_local, track.is_playable), (false, Some(true)));
    assert_eq!(track.artist_line(), "The Placeholders, Guest");
    assert_eq!(track.artists[1].uri.as_deref(), Some("spotify:artist:3333333333333333333333"));
    assert!(track.is_catalog_track());

    let album = track.album.as_ref().unwrap();
    assert_eq!((album.id.as_str(), album.name.as_str()), ("2222222222222222222222", "Lorem Ipsum"));
    assert_eq!((album.year(), album.total_tracks, album.album_type.as_deref()), (Some("2019"), Some(12), Some("album")));
    assert_eq!(album.artist_line(), "The Placeholders");
    assert_eq!(album.images.len(), 3);
    assert_eq!(best_image(&album.images, 48), Some("https://i.scdn.co/image/fake-64"));
    assert_eq!(best_image(&album.images, 256), Some("https://i.scdn.co/image/fake-300"));
}

#[test]
fn a_song_says_little_and_still_decodes() {
    // An album's own list: no album, no popularity; older answers leave
    // `explicit` and `is_local` out or null.
    let track: Track = decode(r#"{"artists":[{"name":"Solo"}],"duration_ms":1000,"name":"Bare","uri":"spotify:track:8888888888888888888888","explicit":null,"is_local":null,"album":null,"track_number":null}"#);
    assert_eq!((track.id, track.explicit, track.is_local, track.album, track.track_number, track.is_playable), (None, false, false, None, None, None));
    assert_eq!(track.artists[0].id, None);

    for broken in [
        r#"{"artists":[],"duration_ms":1000,"name":"No URI"}"#,
        r#"{"artists":[],"name":"No length","uri":"spotify:track:x"}"#,
        r#"{"duration_ms":1000,"name":"No artists","uri":"spotify:track:x"}"#,
        r#"{"artists":[],"duration_ms":-1,"name":"Negative","uri":"spotify:track:x"}"#,
    ] {
        assert!(serde_json::from_str::<Track>(broken).is_err(), "{broken}");
    }
}

#[test]
fn a_local_file_is_a_song_without_an_album() {
    let track: Track = decode(LOCAL_FILE);
    assert_eq!((track.id.as_deref(), track.name.as_str(), track.is_local), (None, "Demo Tape", true));
    assert_eq!(track.album, None, "an album with no ID can't be opened, so it isn't one");
    assert_eq!(track.artist_line(), "A Friend");
    assert_eq!((track.artists[0].id.as_deref(), track.artists[0].uri.as_deref()), (None, None));
    assert!(!track.is_catalog_track(), "it can't be liked or played in a context");
}

/// A line break in a name set it on two lines of a row that has room for one, over the rows beside it.
#[test]
fn a_name_is_one_line_whatever_a_files_tags_say() {
    let broken = LOCAL_FILE.replace("Demo Tape\"", "Demo\\r\\n  Tape\\u2028(live)\\n\"").replace("A Friend", "A\\nFriend");
    let track: Track = decode(&broken);
    assert_eq!((track.name.as_str(), track.artist_line().as_str()), ("Demo Tape (live)", "A Friend"));
    // A space too many is the name's own.
    let spaced: Track = decode(&LOCAL_FILE.replace("Demo Tape\"", "Demo  Tape \""));
    assert_eq!(spaced.name, "Demo  Tape ");
}

#[test]
fn a_playlists_entries_are_songs_local_files_or_nothing() {
    let page = format!(
        r#"{{
  "href": "https://api.spotify.com/v1/playlists/9999999999999999999999/items?offset=0&limit=100&additional_types=track",
  "items": [
    {{"added_at": "2024-03-01T12:34:56Z", "added_by": {{"id": "fake-user", "type": "user", "uri": "spotify:user:fake-user"}}, "is_local": false, "primary_color": null, "track": {TRACK}, "video_thumbnail": {{"url": null}}}},
    {{"added_at": "2024-03-02T00:00:00Z", "added_by": {{"id": "fake-user"}}, "is_local": false, "item": {TRACK}}},
    {{"added_at": "2024-03-03T00:00:00Z", "added_by": {{"id": "fake-user"}}, "is_local": true, "track": {LOCAL_FILE}}},
    {{"added_at": "2024-03-04T00:00:00Z", "added_by": {{"id": "fake-user"}}, "is_local": false, "track": null}},
    {{"added_at": "2024-03-05T00:00:00Z", "added_by": {{"id": "fake-user"}}, "is_local": false, "track": {EPISODE}}},
    {{"added_at": null, "added_by": null, "is_local": false, "track": {TRACK}}},
    {{"added_at": "1970-01-01T00:00:00Z", "track": {TRACK}}},
    {{"added_at": "the other day", "track": {TRACK}}},
    {{"added_at": 1709296496, "track": {TRACK}}},
    {{"added_at": "2024-03-06T00:00:00Z", "item": null, "track": {TRACK}}},
    {{"added_at": "2024-03-07T00:00:00Z", "item": {TRACK}, "track": null}},
    null,
    "what is this",
    {{}}
  ],
  "limit": 100, "next": "https://api.spotify.com/v1/playlists/9999999999999999999999/items?offset=100&limit=100&additional_types=track", "offset": 0, "previous": null, "total": 214
}}"#
    );
    let page: Paging<PlaylistItem> = decode(&page);
    assert_eq!((page.total, page.offset, page.next.is_some()), (Some(214), Some(0), true));
    // `null` and the string are no entries at all; the rest are, with or without a song.
    assert_eq!(page.items.len(), 12);
    let songs: Vec<Option<&str>> = page.items.iter().map(|item| item.track.as_ref().map(|track| track.name.as_str())).collect();
    let song = Some("Dolor Sit Amet");
    assert_eq!(songs, [song, song, Some("Demo Tape"), None, None, song, song, song, song, song, song, None]);
    assert!(page.items[2].track.as_ref().unwrap().is_local);

    let added: Vec<Option<i64>> = page.items.iter().map(|item| item.added_at.map(Timestamp::unix_seconds)).collect();
    assert_eq!(added[0], Some(1_709_296_496));
    assert_eq!(added[5], None, "a song added before Spotify kept the date");
    assert_eq!(added[6], Some(0), "what Spotify sends for the same thing in old playlists");
    assert_eq!((added[7], added[8]), (None, None), "a date that can't be read doesn't cost the song");
    assert_eq!(added[11], None);
}

#[test]
fn liked_songs_skip_what_has_no_song() {
    let page = format!(
        r#"{{"href": "https://api.spotify.com/v1/me/tracks?offset=0&limit=50", "items": [
    {{"added_at": "2024-03-01T12:34:56Z", "track": {TRACK}}},
    null,
    {{"added_at": "2024-03-01T12:34:56Z", "track": null}},
    {{"added_at": "2024-03-01T12:34:56Z"}},
    {{"added_at": null, "track": {TRACK}}},
    {{"added_at": "2024-03-01T12\u003a34\u003a56Z", "track": {LOCAL_FILE}}}
  ], "limit": 50, "next": null, "offset": 0, "previous": null, "total": 6}}"#
    );
    let page: Paging<SavedTrack> = decode(&page);
    assert_eq!(page.items.len(), 3);
    assert_eq!((page.next, page.total), (None, Some(6)));
    assert_eq!(page.items[0].added_at, Timestamp::parse("2024-03-01T12:34:56Z"));
    assert_eq!(page.items[1].added_at, None);
    assert_eq!(page.items[2].added_at, page.items[0].added_at, "a date is read after JSON's escapes are undone");
    assert_eq!(page.items[2].track.name, "Demo Tape");
}

#[test]
fn an_album_without_images_is_still_an_album() {
    let bare = r#"{"album_type":"single","artists":[{"id":"1111111111111111111111","name":"The Placeholders","uri":"spotify:artist:1111111111111111111111"}],"id":"2222222222222222222222","name":"Lorem Ipsum","release_date":"2019","release_date_precision":"year","total_tracks":1,"type":"album","uri":"spotify:album:2222222222222222222222""#;
    for images in [r#","images":[]"#, r#","images":null"#, "", r#","images":"none""#, r#","images":{"url":"not a list"}"#] {
        let album: AlbumRef = decode(&format!("{bare}{images}}}"));
        assert!(album.images.is_empty(), "{images}");
        assert_eq!(best_image(&album.images, 300), None);
        assert_eq!((album.name.as_str(), album.year(), album.album_type.as_deref()), ("Lorem Ipsum", Some("2019"), Some("single")));
    }

    // Covers a person uploaded have no sizes; an entry without an address is no cover.
    let album: AlbumRef = decode(&format!(r#"{bare},"images":[{{"url":"https://i.scdn.co/image/fake-upload","width":null,"height":null}},{{"width":300,"height":300}},null,{{"url":"https://i.scdn.co/image/fake-second"}}]}}"#));
    assert_eq!(album.images.iter().map(|image| (image.url.as_str(), image.width)).collect::<Vec<_>>(), [("https://i.scdn.co/image/fake-upload", None), ("https://i.scdn.co/image/fake-second", None)]);

    // Search has returned albums with `artists: null`.
    let album: AlbumRef = decode(r#"{"id":"a","uri":"spotify:album:a","name":"A","artists":null,"release_date":null,"total_tracks":null,"album_type":null}"#);
    assert_eq!((album.artist_line().as_str(), album.year(), album.total_tracks), ("", None, None));

    // Without an ID there is nothing to open, and that is an error on its own…
    assert!(serde_json::from_str::<AlbumRef>(r#"{"id":null,"uri":null,"name":"Home Recordings"}"#).is_err());
    // …but a saved album entry like that only loses itself, not the shelf.
    let shelf: Paging<SavedAlbum> = decode(&format!(r#"{{"items":[{{"added_at":"2024-03-01T12:34:56Z","album":{bare}}}}},{{"added_at":"2024-03-01T12:34:56Z","album":null}},null],"next":null,"total":3}}"#));
    assert_eq!(shelf.items.len(), 1);
    assert_eq!(shelf.items[0].album.name, "Lorem Ipsum");
}

#[test]
fn a_whole_album_comes_with_its_first_songs() {
    let song = |name: &str, number: u32| {
        format!(r#"{{"artists":[{{"external_urls":{{}},"href":"https://api.spotify.com/v1/artists/1111111111111111111111","id":"1111111111111111111111","name":"The Placeholders","type":"artist","uri":"spotify:artist:1111111111111111111111"}}],"available_markets":["NL"],"disc_number":1,"duration_ms":200000,"explicit":false,"external_urls":{{}},"href":"https://api.spotify.com/v1/tracks/x","id":"000000000000000000000{number}","is_local":false,"name":"{name}","preview_url":null,"track_number":{number},"type":"track","uri":"spotify:track:000000000000000000000{number}"}}"#)
    };
    let album = format!(
        r#"{{
  "album_type": "album", "total_tracks": 12, "available_markets": ["NL", "UA"],
  "external_urls": {{"spotify": "https://open.spotify.com/album/2222222222222222222222"}},
  "href": "https://api.spotify.com/v1/albums/2222222222222222222222", "id": "2222222222222222222222",
  "images": [{{"url": "https://i.scdn.co/image/fake-640", "height": 640, "width": 640}}],
  "name": "Lorem Ipsum", "release_date": "2019-05", "release_date_precision": "month", "type": "album",
  "uri": "spotify:album:2222222222222222222222",
  "artists": [{{"id": "1111111111111111111111", "name": "The Placeholders", "type": "artist", "uri": "spotify:artist:1111111111111111111111"}}],
  "tracks": {{"href": "https://api.spotify.com/v1/albums/2222222222222222222222/tracks?offset=0&limit=50", "limit": 50, "next": null, "offset": 0, "previous": null, "total": 12, "items": [{}, {}, null]}},
  "copyrights": [{{"text": "(C) 2019 A Label", "type": "C"}}], "external_ids": {{"upc": "000000000000"}}, "genres": [], "label": "A Label", "popularity": 40
}}"#,
        song("First", 1),
        song("Second", 2)
    );
    let album: Album = decode(&album);
    assert_eq!((album.name.as_str(), album.total_tracks, album.release_date.as_deref()), ("Lorem Ipsum", Some(12), Some("2019-05")));
    assert_eq!(album.tracks.items.iter().map(|track| (track.name.as_str(), track.track_number)).collect::<Vec<_>>(), [("First", Some(1)), ("Second", Some(2))]);
    assert_eq!((album.tracks.total, album.tracks.next.as_deref()), (Some(12), None));
    assert!(album.tracks.items.iter().all(|track| track.album.is_none()), "an album's songs don't repeat it");

    let carried = album.as_ref();
    assert_eq!((carried.id.as_str(), carried.year(), carried.images.len(), carried.artist_line().as_str()), ("2222222222222222222222", Some("2019"), 1, "The Placeholders"));
    let song = album.tracks.items[0].clone().with_album(carried.clone());
    assert_eq!(song.album, Some(carried));

    // An album Spotify has taken down: no cover, and no songs to list.
    let empty: Album = decode(r#"{"id":"a","uri":"spotify:album:a","name":"Gone","images":null,"artists":[],"tracks":{"items":[],"total":0}}"#);
    assert!(empty.images.is_empty() && empty.tracks.items.is_empty());
    assert!(serde_json::from_str::<Album>(r#"{"id":"a","uri":"spotify:album:a","name":"No songs key","artists":[]}"#).is_err());
}

#[test]
fn an_artist_may_come_without_genres_or_a_portrait() {
    let full: Artist = decode(
        r#"{"external_urls": {"spotify": "https://open.spotify.com/artist/1111111111111111111111"}, "followers": {"href": null, "total": 123456}, "genres": ["dream pop", "shoegaze"], "href": "https://api.spotify.com/v1/artists/1111111111111111111111", "id": "1111111111111111111111", "images": [{"url": "https://i.scdn.co/image/fake-artist-640", "height": 640, "width": 640}, {"url": "https://i.scdn.co/image/fake-artist-160", "height": 160, "width": 160}], "name": "The Placeholders", "popularity": 55, "type": "artist", "uri": "spotify:artist:1111111111111111111111"}"#,
    );
    assert_eq!((full.name.as_str(), full.genres.as_slice(), full.images.len()), ("The Placeholders", ["dream pop".to_owned(), "shoegaze".to_owned()].as_slice(), 2));
    assert_eq!(best_image(&full.images, 128), Some("https://i.scdn.co/image/fake-artist-160"));

    // Development Mode in 2026: no followers, no popularity, sometimes no genres.
    for rest in ["", r#","genres":null,"images":null"#, r#","genres":[],"images":[]"#] {
        let artist: Artist = decode(&format!(r#"{{"id":"1111111111111111111111","uri":"spotify:artist:1111111111111111111111","name":"The Placeholders"{rest}}}"#));
        assert!(artist.genres.is_empty() && artist.images.is_empty(), "{rest}");
    }
    assert!(serde_json::from_str::<Artist>(r#"{"id":null,"uri":null,"name":"A Friend"}"#).is_err(), "a local file's artist is not a page");
}

#[test]
fn a_profile_needs_only_its_id() {
    let full: UserProfile = decode(
        r#"{"country": "NL", "display_name": "Fake Listener", "email": "listener@example.invalid", "explicit_content": {"filter_enabled": false, "filter_locked": false}, "external_urls": {"spotify": "https://open.spotify.com/user/fake-user"}, "followers": {"href": null, "total": 3}, "href": "https://api.spotify.com/v1/users/fake-user", "id": "fake-user", "images": [{"url": "https://i.scdn.co/image/fake-face-300", "height": 300, "width": 300}, {"url": "https://i.scdn.co/image/fake-face-64", "height": 64, "width": 64}], "product": "premium", "type": "user", "uri": "spotify:user:fake-user"}"#,
    );
    assert_eq!((full.id.as_str(), full.display_name.as_deref(), full.images.len()), ("fake-user", Some("Fake Listener"), 2));
    // Nothing the app has no use for is kept, the address least of all.
    assert!(!format!("{full:?}").contains("example.invalid"));

    let bare: UserProfile = decode(r#"{"id":"fake-user","display_name":null,"images":null}"#);
    assert_eq!((bare.display_name, bare.images.len()), (None, 0));
    let barest: UserProfile = decode(r#"{"id":"fake-user"}"#);
    assert!(barest.images.is_empty());
}

#[test]
fn a_playlist_counts_its_songs_under_either_name() {
    let playlist = |rest: &str| -> PlaylistRef {
        decode(&format!(
            r#"{{"collaborative": false, "description": "Songs for a <a href=\"spotify:genre:x\">rainy</a> day &amp; night", "external_urls": {{"spotify": "https://open.spotify.com/playlist/9999999999999999999999"}}, "href": "https://api.spotify.com/v1/playlists/9999999999999999999999", "id": "9999999999999999999999", "name": "Rainy Day", "owner": {{"display_name": "Fake Listener", "external_urls": {{}}, "href": "https://api.spotify.com/v1/users/fake-user", "id": "fake-user", "type": "user", "uri": "spotify:user:fake-user"}}, "primary_color": null, "public": true, "snapshot_id": "fake-snapshot", "type": "playlist", "uri": "spotify:playlist:9999999999999999999999"{rest}}}"#
        ))
    };
    let new = playlist(r#","images":[{"height":null,"url":"https://mosaic.scdn.co/640/fake","width":null}],"items":{"href":"https://api.spotify.com/v1/playlists/9999999999999999999999/items","total":214}"#);
    assert_eq!((new.name.as_str(), new.item_count, new.collaborative), ("Rainy Day", Some(214), Some(false)));
    assert_eq!((new.owner.id.as_str(), new.owner.display_name.as_deref()), ("fake-user", Some("Fake Listener")));
    assert_eq!(new.images[0].width, None);
    assert_eq!(tint_web::format::plain_text(new.description.as_deref().unwrap()), "Songs for a rainy day & night");

    let old = playlist(r#","images":[],"tracks":{"href":"https://api.spotify.com/v1/playlists/9999999999999999999999/tracks","total":7}"#);
    assert_eq!(old.item_count, Some(7));
    let both = playlist(r#","items":{"total":3},"tracks":{"total":7}"#);
    assert_eq!(both.item_count, Some(3), "the new name is believed first");
    let half = playlist(r#","items":{"href":"only a link"},"tracks":{"total":7}"#);
    assert_eq!(half.item_count, Some(7));
    // An empty playlist has `images: null`; one from search may have no count at all.
    let neither = playlist(r#","images":null,"items":null,"tracks":null"#);
    assert_eq!((neither.item_count, neither.images.len()), (None, 0));
    let odd = playlist(r#","items":7,"tracks":"many""#);
    assert_eq!(odd.item_count, None, "a count of the wrong shape is no count");

    let anonymous: PlaylistRef = decode(r#"{"id":"p","uri":"spotify:playlist:p","name":"","description":null,"owner":{"id":"someone","display_name":null},"collaborative":null}"#);
    assert_eq!((anonymous.description, anonymous.owner.display_name, anonymous.collaborative), (None, None, None));
    // Made by an app that sent no description, it has the word for one.
    let undescribed: PlaylistRef = decode(r#"{"id":"p","uri":"spotify:playlist:p","name":"Fresh","description":"null","owner":{"id":"someone"}}"#);
    assert_eq!(undescribed.description, None);
    assert!(serde_json::from_str::<PlaylistRef>(r#"{"id":"p","uri":"spotify:playlist:p","name":"No owner","owner":null}"#).is_err());
}

#[test]
fn recently_played_songs_say_where_they_were_played_when_spotify_knows() {
    let page = format!(
        r#"{{"href": "https://api.spotify.com/v1/me/player/recently-played?limit=50", "limit": 50, "next": "https://api.spotify.com/v1/me/player/recently-played?before=1709296496000&limit=50", "cursors": {{"after": "1709296496001", "before": "1709296496000"}}, "items": [
    {{"track": {TRACK}, "played_at": "2024-03-01T12:34:56.789Z", "context": {{"type": "playlist", "external_urls": {{"spotify": "https://open.spotify.com/playlist/9999999999999999999999"}}, "href": "https://api.spotify.com/v1/playlists/9999999999999999999999", "uri": "spotify:playlist:9999999999999999999999"}}}},
    {{"track": {TRACK}, "played_at": "2024-03-01T12:30:00.000Z", "context": null}},
    {{"track": {TRACK}, "played_at": "2024-03-01T12:25:00.000Z"}},
    {{"track": {TRACK}, "played_at": "2024-03-01T12:20:00.000Z", "context": {{"type": "album"}}}},
    {{"track": {TRACK}, "played_at": "2024-03-01T12:15:00.000Z", "context": {{"type": "collection", "uri": "spotify:user:fake-user:collection"}}}},
    {{"track": null, "played_at": "2024-03-01T12:10:00.000Z", "context": null}}
  ]}}"#
    );
    let page: Paging<PlayHistory> = decode(&page);
    assert_eq!(page.items.len(), 5);
    assert_eq!(page.total, None, "this list is paged by cursor and has no total");
    let contexts: Vec<Option<(&str, &str)>> = page.items.iter().map(|item| item.context.as_ref().map(|context| (context.kind.as_str(), context.uri.as_str()))).collect();
    assert_eq!(contexts, [Some(("playlist", "spotify:playlist:9999999999999999999999")), None, None, None, Some(("collection", "spotify:user:fake-user:collection"))]);
}

#[test]
fn search_answers_with_the_kinds_it_has() {
    let found = format!(
        r#"{{
  "tracks": {{"href": "https://api.spotify.com/v1/search?offset=0&limit=10&query=lorem&type=track", "limit": 10, "next": "https://api.spotify.com/v1/search?offset=10&limit=10&query=lorem&type=track", "offset": 0, "previous": null, "total": 800, "items": [{TRACK}, {LOCAL_FILE}, null]}},
  "artists": {{"href": "https://api.spotify.com/v1/search?offset=0&limit=10&query=lorem&type=artist", "limit": 10, "next": null, "offset": 0, "previous": null, "total": 1, "items": [{{"id": "1111111111111111111111", "name": "The Placeholders", "type": "artist", "uri": "spotify:artist:1111111111111111111111", "images": []}}]}},
  "albums": {{"href": "https://api.spotify.com/v1/search?offset=0&limit=10&query=lorem&type=album", "limit": 10, "next": null, "offset": 0, "previous": null, "total": 2, "items": [{{"album_type": "album", "id": "2222222222222222222222", "name": "Lorem Ipsum", "uri": "spotify:album:2222222222222222222222", "artists": [{{"id": "1111111111111111111111", "name": "The Placeholders", "uri": "spotify:artist:1111111111111111111111"}}], "images": [], "release_date": "2019-05-31", "total_tracks": 12}}, null]}},
  "playlists": {{"href": "https://api.spotify.com/v1/search?offset=0&limit=10&query=lorem&type=playlist", "limit": 10, "next": null, "offset": 0, "previous": null, "total": 3, "items": [null, {{"collaborative": false, "description": "", "id": "9999999999999999999999", "images": null, "name": "Rainy Day", "owner": {{"display_name": null, "id": "someone"}}, "tracks": {{"href": "https://api.spotify.com/v1/playlists/9999999999999999999999/tracks", "total": 40}}, "uri": "spotify:playlist:9999999999999999999999"}}, null]}}
}}"#
    );
    let found: SearchResults = decode(&found);
    let tracks = found.tracks.unwrap();
    assert_eq!((tracks.items.len(), tracks.total, tracks.offset, tracks.next.is_some()), (2, Some(800), Some(0), true));
    assert_eq!(found.artists.unwrap().items[0].name, "The Placeholders");
    assert_eq!(found.albums.unwrap().items.len(), 1);
    let playlists = found.playlists.unwrap();
    assert_eq!(playlists.items.len(), 1, "playlists search won't share come as null");
    assert_eq!((playlists.items[0].item_count, playlists.items[0].owner.display_name.as_deref()), (Some(40), None));

    // Popular asks for songs alone, and a kind can be null.
    let songs_only: SearchResults = decode(r#"{"tracks":{"items":[],"total":0},"playlists":null}"#);
    assert!(songs_only.tracks.is_some() && songs_only.artists.is_none() && songs_only.albums.is_none() && songs_only.playlists.is_none());
    assert_eq!(decode::<SearchResults>("{}"), SearchResults::default());
}

#[test]
fn a_page_must_be_a_page() {
    let empty: Paging<Track> = decode("{}");
    assert_eq!(empty, Paging::default());
    let null: Paging<Track> = decode(r#"{"items":null,"next":null,"total":null,"offset":null}"#);
    assert_eq!(null, Paging::default());
    // An answer of another shape altogether is noticed instead of shown as an empty list.
    assert!(serde_json::from_str::<Paging<Track>>(r#"{"items":{"error":"nope"}}"#).is_err());
    assert!(serde_json::from_str::<Paging<Track>>("[]").is_err());
}

#[test]
fn the_queue_is_songs_only() {
    let queue: PlaybackQueue = decode(&format!(r#"{{"currently_playing": {TRACK}, "queue": [{TRACK}, {EPISODE}, {LOCAL_FILE}, null]}}"#));
    assert_eq!(queue.currently_playing.unwrap().name, "Dolor Sit Amet");
    assert_eq!(queue.queue.iter().map(|track| track.name.as_str()).collect::<Vec<_>>(), ["Dolor Sit Amet", "Demo Tape"]);

    let podcast: PlaybackQueue = decode(&format!(r#"{{"currently_playing": {EPISODE}, "queue": []}}"#));
    assert_eq!(podcast, PlaybackQueue::default());
    // Nothing playing anywhere.
    assert_eq!(decode::<PlaybackQueue>(r#"{"currently_playing":null,"queue":[]}"#), PlaybackQueue::default());
    assert_eq!(decode::<PlaybackQueue>("{}"), PlaybackQueue::default());
}

#[test]
fn a_device_may_have_no_id_and_no_volume() {
    let phone: ConnectDevice = decode(r#"{"id": "fake-device-id-0000000000000000000000000", "is_active": true, "is_private_session": false, "is_restricted": false, "name": "Fake Phone", "supports_volume": true, "type": "Smartphone", "volume_percent": 64}"#);
    assert_eq!((phone.name.as_str(), phone.kind.as_str(), phone.is_active, phone.volume_percent, phone.supports_volume), ("Fake Phone", "Smartphone", true, Some(64), Some(true)));

    let speaker: ConnectDevice = decode(r#"{"id": null, "is_active": false, "is_private_session": false, "is_restricted": true, "name": "Kitchen", "type": "Speaker", "volume_percent": null}"#);
    assert_eq!((speaker.id, speaker.is_restricted, speaker.volume_percent, speaker.supports_volume), (None, true, None, None));
}

#[test]
fn the_client_unwraps_what_spotify_wraps() {
    let (server, _) = spotify(|request| match request.path.as_str() {
        "/v1/me/player/devices" => Reply::json(r#"{"devices":[{"id":"fake-device","is_active":true,"is_restricted":false,"name":"Tint","type":"Computer","volume_percent":100,"supports_volume":false},{"id":null,"is_active":false,"is_restricted":true,"name":"Kitchen","type":"Speaker","volume_percent":null}]}"#),
        "/v1/me/player/queue" => Reply::json(format!(r#"{{"currently_playing":{TRACK},"queue":[{EPISODE},{TRACK}]}}"#)),
        "/v1/me/tracks" => Reply::json(format!(r#"{{"items":[{{"added_at":"2024-03-01T12:34:56Z","track":{TRACK}}},null],"next":null,"total":2,"offset":0}}"#)),
        "/v1/me/player/recently-played" => Reply::json(format!(r#"{{"items":[{{"track":{TRACK},"played_at":"2024-03-01T12:34:56.789Z","context":null}}],"next":null}}"#)),
        "/v1/me/top/artists" => Reply::json(r#"{"items":[{"id":"1111111111111111111111","name":"The Placeholders","uri":"spotify:artist:1111111111111111111111"},null],"total":2,"next":null}"#),
        "/v1/me/top/tracks" => Reply::json(format!(r#"{{"items":[{TRACK}],"total":1,"next":null}}"#)),
        "/v1/playlists/9999999999999999999999/items" => Reply::json(format!(r#"{{"items":[{{"added_at":null,"item":{LOCAL_FILE}}},{{"added_at":null,"item":null}}],"next":null,"total":2,"offset":0}}"#)),
        "/v1/tracks/4444444444444444444444" => Reply::json(TRACK),
        other => panic!("unexpected {other}"),
    });
    let (client, _, _) = common::client(&server);
    let devices = client.playback_devices().unwrap();
    assert_eq!(devices.iter().map(|device| (device.name.as_str(), device.id.as_deref())).collect::<Vec<_>>(), [("Tint", Some("fake-device")), ("Kitchen", None)]);
    assert_eq!(client.playback_queue().unwrap().queue.len(), 1);
    assert_eq!(client.saved_tracks(0).unwrap().items.len(), 1);
    assert_eq!(client.recently_played().unwrap().len(), 1);
    assert_eq!(client.top_artists().unwrap().len(), 1);
    assert_eq!(client.top_tracks_over(tint_web::TopRange::Weeks, 5).unwrap().len(), 1);
    let items = client.playlist_items("9999999999999999999999", 0).unwrap();
    assert_eq!(items.items.iter().map(|item| item.track.is_some()).collect::<Vec<_>>(), [true, false]);
    assert_eq!(client.track("4444444444444444444444").unwrap().name, "Dolor Sit Amet");
}
