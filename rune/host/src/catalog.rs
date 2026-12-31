//! Spotify's objects as the interface shows them. Nothing here asks Spotify for
//! anything: it only turns what `tint-web` decoded into `tint_ui::model` values.

use std::collections::HashSet;
use tint_history::Play;
use tint_ui::model::{
    AlbumRef, ArtId, ArtistRef, Card, Collection, CollectionKind, Discography, Entry, HiddenArtist, Home, Library, Profile, Recent, Release, ReleaseKind, Shelf, ShelfKind, Track,
};
use tint_ui::navigation::Route;
use tint_ui::stats::Ranking;
use tint_web::format::plain_text;
use tint_web::home::{ShortcutKind, resume_context};
use tint_web::uri::{self, Kind};
use tint_web::{AlbumPage, Artist, Image, PlaylistRef, PopularSongs, TrackEntry, TrackList, UserProfile};

/// Spotify names the picture somebody gave a playlist by one of these two hosts, now by this one and
/// now by that, and each has all of them, the same to the byte (28 of 28). One name for both, or the
/// cover that was kept is another one than the one Spotify answers with, and goes and comes again.
/// The second takes 0.2 seconds over a picture nobody asked for lately, the first 0.7.
const TWINS: [&str; 2] = ["https://image-cdn-ak.spotifycdn.com/", "https://image-cdn-fa.spotifycdn.com/"];

/// A picture's identity: every size Spotify offers of it, one `width address`
/// line each. The interface only compares identities, so two rows of one album
/// share a decode; `source` picks the size a place needs when it is fetched. One
/// address would have meant a 640-pixel download for a 40-point row, or a
/// 64-pixel cover stretched across Now Playing.
pub fn art(images: &[Image]) -> Option<ArtId> {
    let mut lines = String::new();
    for image in images.iter().filter(|image| !image.url.is_empty() && !image.url.contains(['\n', ' '])) {
        if !lines.is_empty() {
            lines.push('\n');
        }
        lines.push_str(&image.width.unwrap_or(0).to_string());
        lines.push(' ');
        match image.url.strip_prefix(TWINS[0]) {
            Some(path) => lines.extend([TWINS[1], path]),
            None => lines.push_str(&image.url),
        }
    }
    (!lines.is_empty()).then(|| ArtId(lines.into()))
}

/// The address to fetch for a place `pixels` across: the smallest size that
/// covers it, else the largest there is. A size Spotify doesn't state counts as
/// zero and of equals the last wins, as `tint_web::best_image` and the Mac do.
/// An identity that is one bare address (the engine's cover) is that address.
pub fn source(id: &ArtId, pixels: u32) -> Option<&str> {
    let mut fits: Option<(&str, u32)> = None;
    let mut largest: Option<(&str, u32)> = None;
    for line in id.0.lines() {
        let (width, url) = match line.split_once(' ') {
            Some((width, url)) => (width.parse().unwrap_or(0), url),
            None => (0, line),
        };
        if width >= pixels && width < fits.map_or(u32::MAX, |(_, width)| width) {
            fits = Some((url, width));
        }
        if width >= largest.map_or(0, |(_, width)| width) {
            largest = Some((url, width));
        }
    }
    fits.or(largest).map(|(url, _)| url).filter(|url| url.starts_with("https://"))
}

/// What the cover of a song that is still to come will be called. One on this computer the engine
/// names by a single address: that of the size it has taken, which is `shown` among those `on` has.
pub fn alike(shown: &ArtId, on: &ArtId, next: &ArtId) -> Option<ArtId> {
    if shown.0.contains(' ') {
        return Some(next.clone());
    }
    let sizes = |id: &'_ ArtId| id.0.lines().filter_map(|line| line.split_once(' ')).map(|(_, url)| url.to_owned()).collect::<Vec<_>>();
    let place = sizes(on).iter().position(|url| **url == *shown.0)?;
    sizes(next).get(place).map(|url| ArtId::from(url.as_str()))
}

pub fn track(track: &tint_web::Track) -> Track {
    Track {
        uri: track.uri.clone(),
        name: track.name.clone(),
        artists: makers(&track.artists),
        album: track.album.as_ref().map(|album| AlbumRef { name: album.name.clone(), uri: Some(album.uri.clone()) }),
        duration_ms: f64::from(track.duration_ms),
        explicit: track.explicit,
        art: track.album.as_ref().and_then(|album| art(&album.images)),
        // A local file and a song the account's market lacks are shown and can't be started.
        playable: track.is_catalog_track() && !track.is_local && track.is_playable != Some(false),
    }
}

fn makers(artists: &[tint_web::ArtistRef]) -> Vec<ArtistRef> {
    artists.iter().map(|artist| ArtistRef { name: artist.name.clone(), uri: artist.uri.clone() }).collect()
}

fn entries(entries: &[TrackEntry]) -> Vec<Entry> {
    entries.iter().map(entry).collect()
}

pub fn entry(entry: &TrackEntry) -> Entry {
    // Spotify dates the songs of its oldest playlists to the first second of 1970.
    let added = entry.added_at.map(|at| at.unix_seconds()).filter(|at| *at > 0);
    Entry { added, number: entry.track.track_number, ..Entry::new(entry.id as u64, track(&entry.track)) }
}

pub fn playlist_card(playlist: &PlaylistRef) -> Card {
    Card { uri: playlist.uri.clone(), title: playlist.name.clone(), subtitle: owner(playlist), art: art(&playlist.images) }
}

/// Whose playlist it is, by the name they go by.
fn owner(playlist: &PlaylistRef) -> Option<String> {
    playlist.owner.display_name.clone().filter(|name| !name.is_empty())
}

pub fn album_card(album: &tint_web::AlbumRef) -> Card {
    Card { uri: album.uri.clone(), title: album.name.clone(), subtitle: Some(album.artist_line()), art: art(&album.images) }
}

pub fn profile(profile: &UserProfile) -> Profile {
    Profile { name: profile.display_name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| profile.id.clone()), art: art(&profile.images) }
}

pub fn playlists(library: &tint_web::Library) -> Vec<Card> {
    library.playlists().iter().map(playlist_card).collect()
}

/// The playlists the listener may change, by address.
pub fn editable(library: &tint_web::Library) -> Vec<String> {
    library.editable_playlists().into_iter().map(|playlist| playlist.uri.clone()).collect()
}

/// The playlists pinned to the sidebar, in the order they were. One that isn't in
/// the library now keeps its pin, for the day it is again.
pub fn pinned(library: &tint_web::Library) -> Vec<String> {
    library.prefs().pinned_playlists.iter().map(|id| uri::uri(Kind::Playlist, id)).collect()
}

pub fn saved_albums(library: &tint_web::Library) -> Vec<Card> {
    library.saved_albums().iter().map(album_card).collect()
}

pub fn hidden(library: &tint_web::Library) -> Vec<HiddenArtist> {
    library.prefs().hidden_top_artists.iter().map(|artist| HiddenArtist { uri: artist.uri.clone(), name: artist.name.clone() }).collect()
}

/// Home as `tint-web` works it out from the library, for the widest window: the
/// page shows as many tiles as its width has columns for. What a narrower window
/// leaves out of the tiles is therefore missing from the shelves too. `albums` are the saved
/// ones, with what was just saved or taken out here, which the library doesn't know of.
pub fn home(library: &tint_web::Library, albums: &[Card]) -> Home {
    let home = library.home(4);
    let shortcuts: Vec<Card> = home
        .shortcuts
        .iter()
        .map(|shortcut| match shortcut.kind {
            ShortcutKind::Liked => Card { uri: Library::SONGS.into(), title: "Liked Songs".into(), subtitle: None, art: None },
            _ => Card { uri: shortcut.uri.into(), title: shortcut.title.unwrap_or_default().into(), subtitle: None, art: art(shortcut.images) },
        })
        .collect();
    let page = |item| resume_context(item).map(|uri| Library::named(uri).to_owned());
    let recent = home.recent_songs.iter().map(|item| Recent { track: track(&item.track), context: page(item) }).collect();
    let top = home.top_artists.iter().map(|artist| portrait(artist));
    let rest = |cards: &[Card]| cards.iter().filter(|card| shortcuts.iter().all(|tile| tile.uri != card.uri)).cloned().collect();
    let last = if albums.is_empty() {
        Shelf { title: "Playlists".into(), kind: ShelfKind::Covers, cards: rest(&playlists(library)), more: None }
    } else {
        Shelf { title: "Saved albums".into(), kind: ShelfKind::Covers, cards: rest(albums), more: Some(Route::Albums) }
    };
    let top = Shelf { title: "Your top artists".into(), kind: ShelfKind::Artists, cards: top.collect(), more: None };
    Home { shortcuts, recent, shelves: vec![top, last], note: None }
}

/// What was played on this computer, the newest first and each song once: what Home
/// has to show on a day Spotify won't say. As many as the widest window shows.
pub fn played(plays: &[Play]) -> Vec<Recent> {
    let mut known = HashSet::new();
    // What played on YouTube Music's page, only that page can play again.
    let songs = plays.iter().filter(|play| play.uri.starts_with("spotify:track:") && known.insert(play.uri.as_str()));
    songs.take(12).map(|play| Recent { track: remembered(play), context: None }).collect()
}

fn remembered(play: &Play) -> Track {
    let artists = play.artists.iter().enumerate();
    Track {
        uri: play.uri.clone(),
        name: play.name.clone(),
        artists: artists.map(|(index, name)| ArtistRef { name: name.clone(), uri: play.artist_uris.get(index).cloned() }).collect(),
        album: play.album.clone().map(|name| AlbumRef { name, uri: None }),
        duration_ms: play.duration_ms as f64,
        explicit: false,
        art: play.cover.as_deref().map(ArtId::from),
        playable: true,
    }
}

/// Spotify's ranking of the account, each song numbered by its place.
pub fn ranking(artists: &[tint_web::Artist], songs: &[tint_web::Track]) -> Ranking {
    let songs = songs.iter().enumerate().map(|(place, song)| Entry::new(place as u64, track(song)));
    Ranking {
        artists: Shelf { title: "Top artists".into(), kind: ShelfKind::Artists, cards: artists.iter().map(portrait).collect(), more: None },
        songs: songs.collect(),
    }
}

/// What a playlist's page says in place of songs Spotify won't list, in the Mac app's words.
pub const UNLISTED: &str = "Spotify doesn't share this playlist with developer apps, but you can play it.";

/// Which rows a list has now, told from every other state of it and of the lists
/// that were loaded for the same page before it.
pub fn revision(serial: u64, list: &TrackList) -> u64 {
    (serial << 32) + list.revision()
}

/// How far a list has loaded, as its page says it. A playlist counts its podcasts
/// too: what Spotify says it holds goes until all of it is here to be counted.
pub fn progress(page: &mut Collection, serial: u64, list: &TrackList, total: Option<u32>) {
    page.revision = revision(serial, list);
    page.more = list.has_more();
    page.loading = list.is_loading();
    page.total = total.filter(|_| page.more || page.note.is_some()).map(|total| total as usize);
}

/// A playlist's page with the songs loaded so far.
pub fn playlist(library: &tint_web::Library, playlist: &PlaylistRef, rows: &[TrackEntry], note: Option<String>) -> Collection {
    let mut page = Collection { entries: entries(rows), note, ..Collection::new(playlist.uri.clone(), CollectionKind::Playlist, "") };
    heading(&mut page, library, playlist);
    page
}

/// What a playlist's page says over its songs.
pub fn heading(page: &mut Collection, library: &tint_web::Library, playlist: &PlaylistRef) {
    page.editable = library.can_list_items(playlist);
    page.owned = library.profile().is_some_and(|profile| profile.id == playlist.owner.id);
    page.title.clone_from(&playlist.name);
    page.byline = playlist.owner.display_name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| playlist.owner.id.clone());
    page.about = plain_text(playlist.description.as_deref().unwrap_or_default());
    page.art = art(&playlist.images);
}

pub fn liked_songs(owner: &str, rows: &[TrackEntry], note: Option<String>) -> Collection {
    Collection { byline: owner.into(), entries: entries(rows), note, ..Collection::new(Library::SONGS, CollectionKind::Songs, "Liked Songs") }
}

/// Which kind of release an album is, in the service's word for it.
fn release_kind(word: Option<&str>) -> ReleaseKind {
    match word {
        Some("single") => ReleaseKind::Single,
        Some("compilation") => ReleaseKind::Compilation,
        _ => ReleaseKind::Album,
    }
}

pub fn album(page: &AlbumPage) -> Collection {
    let album = &page.album;
    Collection {
        artists: makers(&album.artists),
        year: album.as_ref().year().map(str::to_owned),
        release: release_kind(album.album_type.as_deref()),
        art: art(&album.images),
        entries: entries(&page.entries),
        ..Collection::new(album.uri.clone(), CollectionKind::Album, album.name.clone())
    }
}

/// An artist among others.
pub fn portrait(artist: &Artist) -> Card {
    Card { uri: artist.uri.clone(), title: artist.name.clone(), subtitle: None, art: art(&artist.images) }
}

/// Those like the artist at `uri`, on that artist's page.
pub fn others_like(uri: &str, cards: Vec<Card>) -> Shelf {
    let more = uri::id(uri, Kind::Artist).map(|id| Route::Alike(id.into()));
    Shelf { title: "Fans also like".into(), kind: ShelfKind::Artists, cards, more }
}

/// An artist's page: the songs search ranks first for the name, which is what
/// Development Mode leaves of "Popular", over what the artist put out.
pub fn artist(artist: &Artist, popular: &PopularSongs, releases: Discography) -> Collection {
    Collection {
        genres: artist.genres.clone(),
        art: art(&artist.images),
        entries: popular.tracks().iter().enumerate().map(popular_song).collect(),
        more: popular.has_more(),
        releases,
        ..Collection::new(artist.uri.clone(), CollectionKind::Artist, artist.name.clone())
    }
}

/// One thing an artist put out, of the kind it was asked for as.
pub fn release(kind: ReleaseKind, album: &tint_web::AlbumRef) -> Release {
    Release { card: album_card(album), kind, date: album.release_date.clone().unwrap_or_default(), songs: album.total_tracks.unwrap_or(0) as usize }
}

/// How many releases an artist is said to be known for, as on Spotify's own page.
const KNOWN_FOR: usize = 10;

/// What an artist is known for: the newest of everything, then what their best known songs are on,
/// in the order of those, then the newest of the rest. Spotify has such a list and tells
/// developer apps of none.
pub fn known_for(artist: &Artist, popular: &PopularSongs, all: &Discography) -> Vec<Release> {
    // A song is on other people's collections as well.
    let theirs = |album: &&tint_web::AlbumRef| album.artists.iter().any(|credit| credit.id.as_deref() == Some(&artist.id));
    let known = popular.tracks().iter().filter_map(|song| song.album.as_ref()).filter(theirs).map(|album| release(release_kind(album.album_type.as_deref()), album));
    let newest = all.listed(None).0.into_iter().filter_map(|place| all.get(place)).cloned();
    // An album and its deluxe edition have two addresses, and the same one with bad words and without has one name.
    let mut had = HashSet::new();
    let first = |release: &Release| had.insert((release.kind, release.card.title.to_lowercase()));
    all.latest().cloned().into_iter().chain(known).chain(newest).filter(first).take(KNOWN_FOR).collect()
}

/// The song at a place of an artist's best known, counted from none.
pub fn popular_song((place, song): (usize, &tint_web::Track)) -> Entry {
    Entry::new(place as u64, track(song))
}

/// The page of a song on the service's own site, to copy a link to.
pub fn web_address(uri: &str) -> Option<String> {
    let song = |id: &str| id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)) && !id.is_empty();
    if let Some(id) = uri.strip_prefix("ytmusic:track:") {
        return song(id).then(|| format!("https://music.youtube.com/watch?v={id}"));
    }
    uri::id(uri, Kind::Track).filter(|id| song(id)).map(|id| format!("https://open.spotify.com/track/{id}"))
}

/// The songs that text from somewhere else names: links to open.spotify.com, as a
/// browser drags them, and `spotify:track:` addresses. Each once, in their order.
pub fn songs_in(text: &str) -> Vec<String> {
    let mut songs: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let id = uri::id(word, Kind::Track).or_else(|| {
            // Some links carry the language of the page: /intl-de/track/…
            let path = word.split_once("://")?.1.strip_prefix("open.spotify.com/")?;
            let path = path.split(['?', '#']).next()?;
            path.strip_prefix("track/").or_else(|| path.split_once("/track/").filter(|(before, _)| before.starts_with("intl-")).map(|(_, id)| id))
        });
        let Some(song) = id.map(|id| id.trim_end_matches('/')).filter(|id| uri::is_id(id)).map(|id| uri::uri(Kind::Track, id)) else { continue };
        if !songs.contains(&song) {
            songs.push(song);
        }
    }
    songs
}

#[cfg(test)]
mod tests {
    use super::*;
    use tint_ui::model::Releases;

    fn image(url: &str, width: Option<u32>) -> Image {
        Image { url: url.into(), width, height: width }
    }

    #[test]
    fn a_place_gets_the_smallest_size_that_covers_it() {
        let cover = art(&[image("https://c/640", Some(640)), image("https://c/300", Some(300)), image("https://c/64", Some(64))]).unwrap();
        assert_eq!(source(&cover, 80), Some("https://c/300"));
        assert_eq!(source(&cover, 64), Some("https://c/64"));
        assert_eq!(source(&cover, 600), Some("https://c/640"));
        // Larger than anything there is: the largest.
        assert_eq!(source(&cover, 1200), Some("https://c/640"));
    }

    #[test]
    fn a_cover_of_no_stated_size_and_a_bare_address_are_taken_as_they_are() {
        let mosaic = art(&[image("https://c/mosaic", None)]).unwrap();
        assert_eq!(source(&mosaic, 300), Some("https://c/mosaic"));
        assert_eq!(source(&ArtId::from("https://c/engine"), 300), Some("https://c/engine"));
        // Only HTTPS is ever fetched.
        assert_eq!(source(&ArtId::from("http://c/plain"), 300), None);
        assert_eq!(art(&[]), None);

        // The same picture by the names Spotify's answers give it in turn, and one that only looks like it.
        let [ak, fa, other] = ["https://image-cdn-ak.spotifycdn.com/image/a", "https://image-cdn-fa.spotifycdn.com/image/a", "https://i.scdn.co/image/a"].map(|url| art(&[image(url, None)]).unwrap());
        assert_eq!((&ak, source(&ak, 80)), (&fa, Some("https://image-cdn-fa.spotifycdn.com/image/a")));
        assert_ne!(ak, other);
    }

    #[test]
    fn a_song_to_come_has_its_cover_named_as_the_one_that_is_on_has() {
        let cover = |song: &str| {
            art(&[image(&format!("https://c/{song}/640"), Some(640)), image(&format!("https://c/{song}/300"), Some(300))]).unwrap()
        };
        let (on, next) = (cover("on"), cover("next"));
        // Another device's are the Web API's, with every size there is.
        assert_eq!(alike(&on, &on, &next), Some(next.clone()));
        // The engine's are one address each: the next one's is that of the same size.
        assert_eq!(alike(&ArtId::from("https://c/on/300"), &on, &next), Some(ArtId::from("https://c/next/300")));
        // And no guess at one that isn't among those the Web API knows.
        assert_eq!(alike(&ArtId::from("https://c/elsewhere"), &on, &next), None);
        assert_eq!(alike(&ArtId::from("https://c/on/300"), &on, &art(&[image("https://c/next/640", None)]).unwrap()), None);
    }

    #[test]
    fn songs_are_read_out_of_links_and_addresses_and_nothing_else_is() {
        let (one, two) = ("0000000000000000000One", "0000000000000000000Two");
        let songs = |text: &str| songs_in(text);
        assert_eq!(songs(&format!("https://open.spotify.com/track/{one}?si=abc")), [format!("spotify:track:{one}")]);
        assert_eq!(songs(&format!("https://open.spotify.com/intl-de/track/{one}\nspotify:track:{two} spotify:track:{one}")), [format!("spotify:track:{one}"), format!("spotify:track:{two}")]);
        for other in ["", "a song I like", "https://open.spotify.com/album/0000000000000000000One", "https://example.com/track/0000000000000000000One", "https://open.spotify.com/track/short", "spotify:local:a:b:c:1"] {
            assert_eq!(songs(other), Vec::<String>::new(), "{other}");
        }
    }

    #[test]
    fn a_song_has_an_address_on_the_site_it_comes_from() {
        assert_eq!(web_address("spotify:track:0000000000000000000One").as_deref(), Some("https://open.spotify.com/track/0000000000000000000One"));
        assert_eq!(web_address("ytmusic:track:made-Up_1").as_deref(), Some("https://music.youtube.com/watch?v=made-Up_1"));
        assert_eq!(web_address("ytmusic:track:a&b"), None);
        assert_eq!((web_address("spotify:album:one"), web_address("spotify:local:a:b:c:1")), (None, None));
    }

    fn put_out(name: &str, kind: &str, date: &str, by: &str) -> tint_web::AlbumRef {
        let json = format!(r#"{{"id":"{name}","uri":"spotify:album:{name}","name":"{name}","album_type":"{kind}","release_date":"{date}","total_tracks":3,"artists":[{{"id":"{by}","name":"{by}"}}]}}"#);
        serde_json::from_str(&json).unwrap()
    }

    /// The newest of all, what the best known songs are on, and the newest of the rest. Once each,
    /// and nothing of anybody else's.
    #[test]
    fn an_artist_is_known_for_the_newest_and_for_what_their_songs_are_on() {
        let someone: Artist = serde_json::from_str(r#"{"id":"me","uri":"spotify:artist:me","name":"me"}"#).unwrap();
        let song = |album: tint_web::AlbumRef| {
            let mut song: tint_web::Track = serde_json::from_str(&format!(r#"{{"id":"{0}","uri":"spotify:track:{0}","name":"{0}","duration_ms":1,"artists":[]}}"#, album.name)).unwrap();
            song.album = Some(album);
            song
        };
        let mut popular = PopularSongs::new();
        let songs = [put_out("Hits of the Summer", "compilation", "2025", "Various Artists"), put_out("Old", "album", "2001", "me"), put_out("New", "single", "2026-05-01", "me"), put_out("OLD", "album", "2001", "me")];
        popular.add(songs.into_iter().map(song).collect(), 2);
        let releases = |kind: ReleaseKind, named: &[(&str, &str)]| Releases {
            items: named.iter().map(|(name, date)| release(kind, &put_out(name, "", date, "me"))).collect(),
            ..Releases::default()
        };
        let mut all = Discography {
            kinds: [releases(ReleaseKind::Album, &[("Late", "2024"), ("Old", "2001")]), releases(ReleaseKind::Single, &[("New", "2026-05-01"), ("Late", "2023-11")]), Releases::default()],
            ..Discography::default()
        };
        let names = |all: &Discography, popular: &PopularSongs| known_for(&someone, popular, all).into_iter().map(|release| (release.card.title.clone(), release.noun())).collect::<Vec<_>>();
        let known = [("New", "Single"), ("Old", "Album"), ("Late", "Album"), ("Late", "Single")].map(|(name, noun)| (name.to_owned(), noun));
        assert_eq!(names(&all, &popular), known);
        // Without songs they are the newest, and with the singles refused nobody knows which that is.
        assert_eq!(names(&all, &PopularSongs::new()).len(), 4);
        all.kinds[ReleaseKind::Single as usize] = Releases { more: true, ..Releases::default() };
        assert_eq!(names(&all, &popular), [("Old".to_owned(), "Album"), ("New".to_owned(), "Single")]);
        // Ten of them, however many there are.
        all.kinds[ReleaseKind::Single as usize] = Releases { items: (0..30).map(|number| release(ReleaseKind::Single, &put_out(&format!("No. {number}"), "single", "2020", "me"))).collect(), ..Releases::default() };
        assert_eq!(names(&all, &popular).len(), KNOWN_FOR);
    }
}
