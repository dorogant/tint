//! Long answers come packed: that they are asked for so, that they are read right, and how
//! much less of them goes over the wire. The names, IDs and addresses in these pages are drawn
//! at random, so that only what repeats in Spotify's own answers repeats here.

use super::{Arc, Host, Lyrics, Ordering, Reply, Request, SCOPE, Spotify, client, page, playing, track};

/// The same draws in the same order on every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        // Marsaglia's xorshift.
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % sides
    }

    fn letters(&mut self, from: &str, count: usize) -> String {
        (0..count).map(|_| from.as_bytes()[self.below(from.len())] as char).collect()
    }

    fn id(&mut self) -> String {
        self.letters("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", 22)
    }

    fn name(&mut self) -> String {
        let word = |dice: &mut Dice| {
            let length = 2 + dice.below(8);
            dice.letters("aaabcdeeeefghiiijklmnnooopqrrssttuuvwxyz", length)
        };
        let words: Vec<String> = (0..1 + self.below(4)).map(|_| word(self)).collect();
        words.join(" ")
    }

    /// What everything of Spotify's says of itself.
    fn about(&mut self, kind: &str) -> String {
        let (id, name) = (self.id(), self.name());
        format!(
            r#""external_urls":{{"spotify":"https://open.spotify.com/{kind}/{id}"}},"href":"https://api.spotify.com/v1/{kind}s/{id}","id":"{id}","name":"{name}","type":"{kind}","uri":"spotify:{kind}:{id}""#
        )
    }

    fn artists(&mut self) -> String {
        let artists: Vec<String> = (0..1 + self.below(2)).map(|_| format!("{{{}}}", self.about("artist"))).collect();
        artists.join(",")
    }

    /// An album without its songs.
    fn album(&mut self, songs: usize) -> String {
        let picture = self.letters("0123456789abcdef", 24);
        let image = |size: u32, code: &str| format!(r#"{{"height":{size},"url":"https://i.scdn.co/image/ab67616d0000{code}{picture}","width":{size}}}"#);
        let images = [image(640, "b273"), image(300, "1e02"), image(64, "4851")].join(",");
        let (artists, about, year) = (self.artists(), self.about("album"), 1970 + self.below(56));
        format!(
            r#""album_type":"album","artists":[{artists}],{about},"images":[{images}],"is_playable":true,"release_date":"{year}-03-12","release_date_precision":"day","total_tracks":{songs}"#
        )
    }

    /// A song without its album.
    fn song(&mut self, number: usize) -> String {
        let (artists, about, length) = (self.artists(), self.about("track"), 90_000 + self.below(300_000));
        format!(
            r#""artists":[{artists}],"disc_number":1,"duration_ms":{length},"explicit":false,{about},"is_local":false,"is_playable":true,"preview_url":null,"track_number":{number}"#
        )
    }

    fn saved_album(&mut self) -> String {
        let count = 8 + self.below(10);
        let songs: Vec<String> = (1..=count).map(|number| format!("{{{}}}", self.song(number))).collect();
        format!(r#"{{"added_at":"2026-11-01T10:00:00Z","album":{{{},"tracks":{}}}}}"#, self.album(count), page(&songs, count, 0, false))
    }

    fn listed_song(&mut self) -> String {
        let (album, song) = (self.album(12), self.song(3));
        format!(
            r#"{{"added_at":"2026-11-01T10:00:00Z","added_by":{{"href":"https://api.spotify.com/v1/users/me","id":"me","type":"user","uri":"spotify:user:me"}},"is_local":false,"primary_color":null,"item":{{"album":{{{album}}},{song}}},"video_thumbnail":{{"url":null}}}}"#
        )
    }
}

/// The stand-in's requests at `path`, each of which let its answer come packed.
fn packed(spotify: &Spotify, path: &str) -> usize {
    let requests = spotify.requests.lock().unwrap();
    let there: Vec<&Request> = requests.iter().filter(|request| request.path == path).collect();
    assert!(there.iter().all(|request| request.packing.as_deref() == Some("gzip")), "{path} was asked for at its full size");
    there.len()
}

#[test]
fn a_page_of_the_library_takes_a_third_of_its_size() {
    let mut dice = Dice(20_261_225);
    let albums: Vec<String> = (0..50).map(|_| dice.saved_album()).collect();
    let songs: Vec<String> = (0..100).map(|_| dice.listed_song()).collect();
    let (albums, songs) = (page(&albums, 50, 0, false), page(&songs, 100, 0, false));
    let whole = [albums.len(), songs.len()];
    let spotify = Spotify::start(Arc::new(move |request: &Request| match request.path.as_str() {
        "/v1/me/albums" => Reply::json(albums.clone()),
        "/v1/playlists/mine/items" => Reply::json(songs.clone()),
        _ => None,
    }));
    let client = client(&spotify, SCOPE);
    // The sign-in's answer is not counted.
    client.tokens().access_token().unwrap();
    let sent = || spotify.sent.swap(0, Ordering::Relaxed);
    sent();
    let albums = client.saved_albums().unwrap();
    let first = sent();
    let songs = client.playlist_items("mine", 0).unwrap().items;
    let sent = [first, sent()];
    println!("50 albums and 100 songs: {whole:?} bytes long, {sent:?} sent");

    assert!(albums.len() == 50 && albums.iter().all(|saved| saved.album.images.len() == 3));
    assert!(songs.len() == 100 && songs.iter().all(|song| song.track.is_some()));
    assert!(sent[0] * 3 < whole[0] && sent[1] * 3 < whole[1], "{sent:?} bytes were sent of {whole:?}");
    assert_eq!([packed(&spotify, "/v1/me/albums"), packed(&spotify, "/v1/playlists/mine/items")], [1, 1]);
}

#[test]
fn lyrics_come_packed_and_are_read_right() {
    let mut host = Host::start(|request| match request.path.as_str() {
        "/v1/me/player" => playing(&track("Orbit", "River", "Night"), true, 30_000),
        "/api/search" => Reply::json(r#"[{"trackName":"Orbit","artistName":"River","duration":216,"syncedLyrics":"[00:02]Où es-tu\n[00:29]Here"}]"#),
        _ => None,
    });
    host.until("the words", |host| matches!(host.state.player.lyrics, Lyrics::Synced(_)));
    assert!(matches!(&host.state.player.lyrics, Lyrics::Synced(lines) if lines[0].text == "Où es-tu"));
    assert_eq!([packed(&host.spotify, "/api/get"), packed(&host.spotify, "/api/search")], [1, 1]);
}
