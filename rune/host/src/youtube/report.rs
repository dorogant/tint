//! What the script in the site's page says of the site's player (`Snapshot` in
//! `YouTubePage.swift`): once a second while a song plays, and at every change.
//!
//! All of it comes out of a web page, so nothing here is taken to be whole,
//! short or well formed, and no address in it is used but a cover's.

use super::address;
use serde::Deserialize;
use tint_ui::model::{AlbumRef, ArtId, ArtistRef, Track};
use tint_ui::transport::{Command, Repeat};
use tint_ui::youtube::Place;

/// A report is under 2 KB. Something far past that isn't one.
const LONGEST: usize = 64 * 1024;

/// The address of whatever the page plays while it says nothing at all of it.
pub const UNNAMED: &str = "ytmusic:player";

/// A week, as on the Mac: longer than anything the site plays.
const LONGEST_SONG: f64 = 604_800.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sounding {
    Playing,
    Paused,
    /// Playing, and out of sound to play.
    Waiting,
    Ended,
}

#[derive(Debug, PartialEq)]
pub enum Said {
    /// The listener pressed something in a page that had been told to be quiet.
    Ready { document: String },
    /// The script is there, in a page that has just begun.
    Begun,
    /// Tint's look is on the page, which shows this one of the site's places. None: the site isn't as the
    /// look knows it, and stands as it is.
    Look { document: String, on: Option<Option<Place>>, site_bar: bool },
    /// All that plays in the page is turned down, as the question with this number wanted to know. It had
    /// to be a moment ago when `turned`.
    Hushed { document: String, question: u32, turned: bool },
    /// One of the window's own keys, pressed while the page had the keyboard.
    Pressed { document: String, command: Command },
    /// Whether somebody is signed in there.
    Signed { document: String, signed: bool },
    /// Whether the site has a page before the one it shows. Windows' says so, where the web view counts Google's as well.
    Back { document: String, can: bool },
    Report(Report),
}

#[derive(Debug, PartialEq)]
pub struct Report {
    /// Which loading of the page this is from: a name the script makes up for each.
    pub document: String,
    /// The songs that page has started, this one included.
    pub turn: u64,
    pub state: Sounding,
    pub track: Track,
    pub position_ms: f64,
    pub seeked: bool,
    pub repeat: Repeat,
    /// None when the page has no like button for this song.
    pub liked: Option<bool>,
    /// The site shows its page of the song, with what comes next.
    pub open: bool,
    /// The site's own volume, 0 to 1, as its slider shows it.
    pub slider: Option<f64>,
    /// What sounds is an advertisement, whichever song the page names.
    pub advert: bool,
}

#[derive(Deserialize)]
#[serde(default)]
struct Fields {
    document: String,
    turn: u64,
    ready: bool,
    begun: bool,
    look: Option<bool>,
    site_bar: bool,
    hushed: Option<u32>,
    turned: bool,
    key: String,
    signed: Option<bool>,
    back: Option<bool>,
    place: i64,
    state: Option<Sounding>,
    id: String,
    title: String,
    artist: String,
    album: String,
    art: String,
    seconds: f64,
    length: f64,
    seeked: bool,
    repeat: String,
    like: String,
    page: bool,
    volume: Option<f64>,
    advert: bool,
}

impl Default for Fields {
    fn default() -> Fields {
        Fields {
            document: String::new(),
            turn: 0,
            ready: false,
            begun: false,
            look: None,
            site_bar: false,
            hushed: None,
            turned: false,
            key: String::new(),
            signed: None,
            back: None,
            place: -1,
            state: None,
            id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            art: String::new(),
            // A report without a time or a length isn't one.
            seconds: -1.0,
            length: -1.0,
            seeked: false,
            repeat: String::new(),
            like: String::new(),
            page: false,
            volume: None,
            advert: false,
        }
    }
}

/// The page's words at a length that fits a line, without the space around them.
fn words(text: &str) -> Option<String> {
    let text: String = text.chars().take(512).collect();
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// The address of a song the page gives no number for, made of its name: whatever is kept of a song goes by that, and
/// under one address for all of them the next song would be the last one still.
fn nameless(title: &str, artist: &str) -> String {
    let hash = title.bytes().chain([0]).chain(artist.bytes()).fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{UNNAMED}:{hash:016x}")
}

pub fn read(text: &str) -> Option<Said> {
    if text.len() > LONGEST {
        return None;
    }
    let fields: Fields = serde_json::from_str(text).ok()?;
    let document = Some(fields.document).filter(|name| (1..=64).contains(&name.len()))?;
    if fields.ready {
        return Some(Said::Ready { document });
    }
    if fields.begun {
        return Some(Said::Begun);
    }
    if let Some(on) = fields.look {
        let place = usize::try_from(fields.place).ok().and_then(|at| Place::ALL.get(at).copied());
        return Some(Said::Look { document, on: on.then_some(place), site_bar: fields.site_bar });
    }
    if let Some(question) = fields.hushed {
        return Some(Said::Hushed { document, question, turned: fields.turned });
    }
    if let Some(signed) = fields.signed {
        return Some(Said::Signed { document, signed });
    }
    if let Some(can) = fields.back {
        return Some(Said::Back { document, can });
    }
    if !fields.key.is_empty() {
        let command = match fields.key.as_str() {
            "next" => Command::Next,
            "previous" => Command::Previous,
            _ => return None,
        };
        return Some(Said::Pressed { document, command });
    }
    let in_a_song = 0.0..=LONGEST_SONG;
    if !in_a_song.contains(&fields.seconds) || !in_a_song.contains(&fields.length) {
        return None;
    }
    let (title, artist) = (words(&fields.title), words(&fields.artist));
    let uri = match &title {
        _ if address::is_video(&fields.id) => format!("ytmusic:track:{}", fields.id),
        Some(title) => nameless(title, artist.as_deref().unwrap_or_default()),
        None => UNNAMED.to_owned(),
    };
    let track = Track {
        uri,
        // A song with no name of its own is still the site's: Tint's bar has to show whose sound it is.
        name: title.unwrap_or_else(|| "YouTube Music".to_owned()),
        artists: artist.map(|name| ArtistRef { name, uri: None }).into_iter().collect(),
        album: words(&fields.album).map(|name| AlbumRef { name, uri: None }),
        duration_ms: fields.length * 1000.0,
        explicit: false,
        art: address::cover(&fields.art).map(|cover| ArtId::from(cover.as_str())),
        playable: true,
    };
    Some(Said::Report(Report {
        document,
        turn: fields.turn,
        state: fields.state?,
        track,
        position_ms: fields.seconds * 1000.0,
        seeked: fields.seeked,
        repeat: match fields.repeat.as_str() {
            "ALL" => Repeat::Context,
            "ONE" => Repeat::Track,
            _ => Repeat::Off,
        },
        liked: (!fields.like.is_empty()).then_some(fields.like == "LIKE"),
        open: fields.page,
        slider: fields.volume.filter(|volume| (0.0..=1.0).contains(volume)),
        advert: fields.advert,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn whole() -> Value {
        json!({
            "document": "a1", "turn": 3, "state": "playing", "id": "01234abc-_Z", "title": " Song ", "artist": "Singer", "album": "",
            "art": "https://lh3.googleusercontent.com/a", "seconds": 1.25, "length": 240, "seeked": true, "repeat": "ALL", "like": "LIKE", "page": true, "volume": 0.5,
        })
    }

    fn with(key: &str, value: Value) -> Option<Said> {
        let mut report = whole();
        report[key] = value;
        read(&report.to_string())
    }

    fn report(said: Option<Said>) -> Report {
        match said {
            Some(Said::Report(report)) => report,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_report_becomes_the_song_and_what_the_sites_bar_holds() {
        let said = report(read(&whole().to_string()));
        assert_eq!((said.document.as_str(), said.turn, said.state), ("a1", 3, Sounding::Playing));
        assert_eq!((said.track.uri.as_str(), said.track.name.as_str(), said.track.artist_line().as_str()), ("ytmusic:track:01234abc-_Z", "Song", "Singer"));
        assert_eq!((said.track.album.as_ref(), said.track.duration_ms, said.position_ms), (None, 240_000.0, 1250.0));
        assert_eq!(said.track.art, Some(ArtId::from("https://lh3.googleusercontent.com/a")));
        assert_eq!((said.seeked, said.repeat, said.liked, said.slider), (true, Repeat::Context, Some(true), Some(0.5)));
        assert!(said.open && !report(with("page", json!(false))).open);
        assert!(!said.advert && report(with("advert", json!(true))).advert);
        assert_eq!(report(with("repeat", json!("ONE"))).repeat, Repeat::Track);
        assert_eq!(report(with("repeat", json!("NONE"))).repeat, Repeat::Off);
        assert_eq!(report(with("like", json!("DISLIKE"))).liked, Some(false));
        assert_eq!(report(with("like", json!(""))).liked, None, "a page with no like button says nothing about it");
    }

    #[test]
    fn a_song_the_page_cant_name_is_the_sites_and_a_strange_one_is_cut_to_size() {
        let mut nothing = whole();
        (nothing["title"], nothing["id"]) = (json!("  "), json!(""));
        let nothing = report(read(&nothing.to_string()));
        assert_eq!((nothing.track.name.as_str(), nothing.track.uri.as_str()), ("YouTube Music", UNNAMED));
        assert_eq!(report(with("artist", json!(""))).track.artists, []);
        for id in ["", "short", "01234abc-_Z0", "01234abc/_Z", "01234abc:_Z"] {
            assert!(report(with("id", json!(id))).track.uri.starts_with("ytmusic:player:"), "{id}");
        }
        assert_eq!(report(with("title", json!("é".repeat(4000)))).track.name.chars().count(), 512);
        assert_eq!(report(with("art", json!("https://example.com/tracker.gif"))).track.art, None);
        assert_eq!(report(with("volume", json!(7))).slider, None);
        assert_eq!(report(with("volume", Value::Null)).slider, None);
    }

    /// One address for all of them, and the disc wouldn't turn for the next song nor Ridge know one from another.
    #[test]
    fn songs_without_a_number_go_by_their_names() {
        let address = |title: &str, artist: &str| {
            let mut song = whole();
            (song["id"], song["title"], song["artist"]) = (json!(""), json!(title), json!(artist));
            report(read(&song.to_string())).track.uri
        };
        let songs = [address("Song", "Singer"), address("Song", "Another"), address("Other", "Singer"), address("SongS", "inger"), address("Song", "")];
        for (at, song) in songs.iter().enumerate() {
            assert!(!songs[at + 1..].contains(song), "{song}");
        }
        assert_eq!(address(" Song", "Singer "), songs[0], "the same one, whenever it plays");
    }

    #[test]
    fn a_key_and_a_sign_in_are_told_apart_from_a_song() {
        let read = |text: Value| read(&text.to_string());
        assert_eq!(read(json!({"document": "a1", "key": "next"})), Some(Said::Pressed { document: "a1".into(), command: Command::Next }));
        assert_eq!(read(json!({"document": "a1", "key": "previous"})), Some(Said::Pressed { document: "a1".into(), command: Command::Previous }));
        for key in ["", "Next", "shuffle", "seek"] {
            assert_eq!(read(json!({"document": "a1", "key": key})), None, "{key}");
        }
        for signed in [true, false] {
            assert_eq!(read(json!({"document": "a1", "signed": signed})), Some(Said::Signed { document: "a1".into(), signed }));
            assert_eq!(read(json!({"document": "a1", "back": signed})), Some(Said::Back { document: "a1".into(), can: signed }));
        }
        assert_eq!(read(json!({"signed": true})), None);
    }

    #[test]
    fn what_isnt_a_report_is_nothing() {
        for (key, value) in [
            ("state", json!("dancing")),
            ("state", Value::Null),
            ("seconds", json!(-1)),
            ("seconds", json!("1")),
            ("seconds", json!(1e9)),
            ("length", json!(1e9)),
            ("document", json!("")),
            ("document", json!("x".repeat(65))),
            ("turn", json!(-1)),
            ("title", json!("x".repeat(LONGEST))),
        ] {
            assert_eq!(with(key, value.clone()), None, "{key} {value}");
        }
        for text in ["", "ready", "null", "[]", "{", r#"{"document":"a1","state":"playing"}"#, r#"{"document":"a1","state":"playing","seconds":NaN,"length":1}"#] {
            assert_eq!(read(text), None, "{text}");
        }
        assert_eq!(read(r#"{"document":"a1","ready":true}"#), Some(Said::Ready { document: "a1".into() }));
        assert_eq!(read(r#"{"ready":true}"#), None);
    }
}
