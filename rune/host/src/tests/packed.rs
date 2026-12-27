//! Answers come packed: that they are asked for so, and that they are read right.

use super::{Host, Lyrics, Reply, Request, Spotify, playing, track};

/// The stand-in's requests at `path`, each of which let its answer come packed.
fn packed(spotify: &Spotify, path: &str) -> usize {
    let requests = spotify.requests.lock().unwrap();
    let there: Vec<&Request> = requests.iter().filter(|request| request.path == path).collect();
    assert!(there.iter().all(|request| request.packing.as_deref() == Some("gzip")), "{path} was asked for at its full size");
    there.len()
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

#[test]
fn the_library_comes_packed() {
    let mut host = Host::start(|_| None);
    host.rest();
    assert_eq!(packed(&host.spotify, "/v1/me/albums"), 1);
}
