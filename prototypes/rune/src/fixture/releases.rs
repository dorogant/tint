//! What the made-up artists put out: many more things than Spotify tells of at once, so that they
//! come in tens and a while after they were asked for, as Spotify's do.

use super::{Fixture, art, by};
use crate::catalog::{ARTISTS, SONGS};
use tint_ui::app::State;
use tint_ui::model::{AlbumRef, Card, Collection, CollectionKind, Discography, Entry, Loadable, Release, ReleaseKind, Releases, Track};

/// How many albums, singles and compilations each of them has.
pub const COUNTS: [usize; 3] = [18, 42, 4];

/// How many come at a time, and how long they and a release's songs take, in seconds.
const PAGE: usize = 10;
const TAKES: f64 = 0.35;

/// Names are made of these two, sixty-four of them.
const FIRST: [&str; 8] = ["Quiet", "Glass", "Northern", "Paper", "Slow", "Silver", "Distant", "Little"];
const SECOND: [&str; 8] = ["Harbour", "Garden", "Lights", "Weather", "Rooms", "Rivers", "Signals", "Orchard"];

pub fn release(artist: usize, kind: ReleaseKind, place: usize) -> Release {
    let number = COUNTS[..kind as usize].iter().sum::<usize>() + place;
    let title = match (kind, place) {
        // One that no line has room for.
        (ReleaseKind::Album, 2) => "The Long Way Home (Live at the Old Observatory, with the Strings of the Town Orchestra)".into(),
        (ReleaseKind::Compilation, _) => format!("The Best of {}, Volume {}", ARTISTS[artist].0, COUNTS[2] - place),
        _ => format!("{} {}", FIRST[(number * 3 + artist) % 8], SECOND[(number * 5 + number / 8 + artist * 3) % 8]),
    };
    let songs = match kind {
        ReleaseKind::Album => 8 + place * 5 % 9,
        ReleaseKind::Single => [1, 1, 5, 1, 2, 1, 3][place % 7],
        ReleaseKind::Compilation => 24,
    };
    // How many months before the end of 2026: albums come every ten months, singles every four.
    let months = match kind {
        ReleaseKind::Album => 2 + place * 10,
        ReleaseKind::Single => 1 + place * 4,
        ReleaseKind::Compilation => 20 + place * 45,
    };
    let (year, month) = (2026 - months / 12, 12 - months % 12);
    let uri = format!("spotify:album:r{artist}-{}-{place}", kind as usize);
    let card = Card { uri, title, subtitle: Some(ARTISTS[artist].0.into()), art: Some(art(number * 7 % 30)) };
    Release { card, kind, date: format!("{year}-{month:02}-{:02}", 1 + number % 28), songs }
}

fn releases(artist: usize, kind: ReleaseKind, here: usize) -> Releases {
    let total = COUNTS[kind as usize];
    let items: Vec<Release> = (0..here.min(total)).map(|place| release(artist, kind, place)).collect();
    Releases { more: items.len() < total, items, total, ..Releases::default() }
}

/// What the artist put out, with as many of each kind here as this.
pub fn discography(artist: usize, here: [usize; 3]) -> Discography {
    let kinds = ReleaseKind::ALL.map(|kind| releases(artist, kind, here[kind as usize]));
    use ReleaseKind::{Album, Single};
    let known = [(Single, 0), (Album, 1), (Album, 4), (Single, 3), (Album, 0), (Single, 7), (Album, 2), (Single, 1)];
    Discography { kinds, popular: known.into_iter().map(|(kind, place)| release(artist, kind, place)).collect(), revision: 1 }
}

/// Which release the ID of an album is of.
fn of(id: &str) -> Option<(usize, ReleaseKind, usize)> {
    let mut parts = id.strip_prefix('r')?.split('-').map(|part| part.parse::<usize>().ok());
    let (artist, kind, place) = (parts.next()??, parts.next()??, parts.next()??);
    let kind = *ReleaseKind::ALL.get(kind)?;
    (artist < ARTISTS.len() && place < COUNTS[kind as usize]).then_some((artist, kind, place))
}

/// The page of a release.
pub fn album(id: &str) -> Option<Collection> {
    let (artist, kind, place) = of(id)?;
    let release = release(artist, kind, place);
    let song = |number: usize| {
        let named = &SONGS[(number * 5 + place * 7 + kind as usize) % SONGS.len()];
        let guest = (artist + 1 + number % (ARTISTS.len() - 1)) % ARTISTS.len();
        Track {
            uri: format!("spotify:track:{id}-{number}"),
            // A single is called as its song is.
            name: if number == 0 && kind == ReleaseKind::Single { release.card.title.clone() } else { named.title.into() },
            // Every fifth has a guest.
            artists: [artist, guest].into_iter().take(if number % 5 == 3 { 2 } else { 1 }).map(|who| by(ARTISTS[who].0)).collect(),
            album: Some(AlbumRef { name: release.card.title.clone(), uri: Some(release.card.uri.clone()) }),
            duration_ms: named.seconds as f64 * 1000.0,
            explicit: number % 7 == 4,
            art: release.card.art.clone(),
            playable: true,
        }
    };
    let entries = (0..release.songs).map(|number| Entry { number: Some(number as u32 + 1), ..Entry::new(number as u64, song(number)) });
    Some(Collection {
        artists: vec![by(ARTISTS[artist].0)],
        year: Some(release.year().into()),
        release: kind,
        art: release.card.art.clone(),
        entries: entries.collect(),
        ..Collection::new(release.card.uri.clone(), CollectionKind::Album, release.card.title.clone())
    })
}

/// The artist's releases as they are shown, to change them.
fn shown<'a>(state: &'a mut State, artist: &str) -> Option<&'a mut Discography> {
    match state.library.collections.get_mut(artist)? {
        Loadable::Ready(page) => Some(&mut page.releases),
        _ => None,
    }
}

impl Fixture {
    fn answer(&mut self, state: &State, answer: impl FnOnce(&mut Fixture, &mut State) + 'static) {
        self.due.push((state.now + TAKES, Box::new(answer)));
    }

    /// Brings the next ten of what keeps `upto` from being listed, and goes on until they can be.
    pub(super) fn release(&mut self, state: &mut State, artist: &str, kind: Option<ReleaseKind>, upto: usize) {
        self.wanted = upto;
        self.next_ten(state, artist, kind);
    }

    fn next_ten(&mut self, state: &mut State, artist: &str, kind: Option<ReleaseKind>) {
        let Some(all) = shown(state, artist) else { return };
        let mut missing: Vec<ReleaseKind> = if self.wanted == usize::MAX {
            ReleaseKind::ALL.into_iter().filter(|each| kind.is_none_or(|kind| kind == *each) && all.of(*each).more).collect()
        } else {
            let (listed, waits) = all.listed(kind);
            waits.filter(|_| listed.len() < self.wanted).into_iter().collect()
        };
        missing.retain(|kind| {
            let releases = &mut all.kinds[*kind as usize];
            releases.note = None;
            !std::mem::replace(&mut releases.loading, true)
        });
        let number = artist.rsplit(':').next().and_then(|id| id.parse().ok()).unwrap_or(0);
        for each in missing {
            let artist = artist.to_owned();
            self.answer(state, move |study, state| {
                let Some(all) = shown(state, &artist) else { return };
                all.kinds[each as usize] = releases(number, each, all.of(each).items.len() + PAGE);
                all.revision += 1;
                study.next_ten(state, &artist, kind);
            });
        }
    }

    /// Brings the songs of the releases that are in sight.
    pub(super) fn sing(&mut self, state: &mut State, of: Vec<String>, again: bool) {
        for uri in of {
            let there = state.library.collection(&uri);
            // What was refused stays so until the listener asks: the host asks for none that stays in sight.
            if there.ready().is_some() || !again && matches!(there, Loadable::Failed(_)) {
                continue;
            }
            self.answer(state, move |_, state| {
                let nowhere = || Loadable::Failed("This one isn't in the study.".into());
                let album = uri.rsplit(':').next().and_then(album).map_or_else(nowhere, Loadable::Ready);
                state.library.collections.insert(uri, album);
            });
        }
    }

    /// What was due by now. True when something came.
    pub(super) fn answered(&mut self, state: &mut State) -> bool {
        let (come, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.due).into_iter().partition(|(at, _)| state.now >= *at);
        self.due = later;
        let any = !come.is_empty();
        for (_, answer) in come {
            answer(self, state);
        }
        any
    }
}
