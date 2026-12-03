//! `spotify:` URIs and IDs: what the Mac takes apart in `Navigator.open(uri:)`,
//! `ArtistGenres.artistID(fromURI:)` and `Track.isCatalogTrack`.

/// The things a page can be opened for or a row can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Track,
    Album,
    Artist,
    Playlist,
}

impl Kind {
    /// The word in the middle of a URI.
    pub const fn name(self) -> &'static str {
        match self {
            Kind::Track => "track",
            Kind::Album => "album",
            Kind::Artist => "artist",
            Kind::Playlist => "playlist",
        }
    }
}

/// `spotify:<kind>:<id>` taken apart. `None` for anything else: local files
/// (`spotify:local:…`), Liked Songs (`spotify:user:<id>:collection`), episodes.
pub fn parse(uri: &str) -> Option<(Kind, &str)> {
    let mut parts = uri.split(':');
    let (scheme, kind, id) = (parts.next()?, parts.next()?, parts.next()?);
    if scheme != "spotify" || id.is_empty() || parts.next().is_some() {
        return None;
    }
    let kind = match kind {
        "track" => Kind::Track,
        "album" => Kind::Album,
        "artist" => Kind::Artist,
        "playlist" => Kind::Playlist,
        _ => return None,
    };
    Some((kind, id))
}

/// The ID in a URI of this kind.
pub fn id(uri: &str, kind: Kind) -> Option<&str> {
    parse(uri).filter(|(found, _)| *found == kind).map(|(_, id)| id)
}

/// `spotify:<kind>:<id>`.
pub fn uri(kind: Kind, id: &str) -> String {
    format!("spotify:{}:{id}", kind.name())
}

/// A song from Spotify's catalogue, which can be liked and played in a
/// context; a local file or an episode can't.
pub fn is_catalog_track(uri: &str) -> bool {
    uri.starts_with("spotify:track:")
}

/// The context Liked Songs plays as.
pub fn liked_songs(user_id: &str) -> String {
    format!("spotify:user:{user_id}:collection")
}

/// Whether a context is somebody's Liked Songs.
pub fn is_liked_songs(uri: &str) -> bool {
    uri.ends_with(":collection")
}

/// Whether text has the shape of a Spotify ID: 22 letters and digits.
pub fn is_id(text: &str) -> bool {
    text.len() == 22 && text.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_of_the_four_kinds_come_apart() {
        assert_eq!(parse("spotify:album:0000000000000000000001"), Some((Kind::Album, "0000000000000000000001")));
        assert_eq!(parse("spotify:artist:abc"), Some((Kind::Artist, "abc")));
        assert_eq!(id("spotify:track:abc", Kind::Track), Some("abc"));
        assert_eq!(id("spotify:track:abc", Kind::Album), None);
        assert_eq!(uri(Kind::Playlist, "abc"), "spotify:playlist:abc");
        for kind in [Kind::Track, Kind::Album, Kind::Artist, Kind::Playlist] {
            assert_eq!(parse(&uri(kind, "x")), Some((kind, "x")));
        }
    }

    #[test]
    fn everything_else_is_not_a_page() {
        for text in [
            "", "spotify", "spotify:track", "spotify:track:", "spotify:user:someone:collection",
            "spotify:local:Artist:Album:Title:123", "spotify:episode:abc", "https://open.spotify.com/track/abc",
            "other:track:abc",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn liked_songs_and_catalogue_tracks_are_told_apart() {
        assert_eq!(liked_songs("someone"), "spotify:user:someone:collection");
        assert!(is_liked_songs(&liked_songs("someone")));
        assert!(!is_liked_songs("spotify:playlist:abc"));
        assert!(is_catalog_track("spotify:track:abc"));
        assert!(!is_catalog_track("spotify:local:Artist:Album:Title:123"));
        assert!(!is_catalog_track("spotify:episode:abc"));
        assert!(is_id("0123456789abcdefghijKL"));
        assert!(!is_id("0123456789abcdefghijK") && !is_id("0123456789abcdefghij-L"));
    }
}
