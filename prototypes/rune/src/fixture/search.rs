//! Search over what the study has made up. An answer takes a moment, as Spotify's
//! does: the page has something to show meanwhile, and that has to be looked at too.

use super::{Fixture, catalog::{ARTISTS, PLAYLISTS, SONGS}, art, by, entries, playlist_card, sleeve, track};
use tint_ui::app::State;
use tint_ui::model::{Card, Loadable, Shelf, ShelfKind};
use tint_ui::search::{Action, Past, Results};

/// From the last letter to the answer, in seconds.
const TAKES: f64 = 0.45;
/// Songs that come at a time.
const PAGE: usize = 5;

/// Everything with these words in its name, in its artist's or in its album's.
pub fn find(text: &str, songs: usize) -> Results {
    let text = text.trim().to_lowercase();
    let holds = |name: &str| name.to_lowercase().contains(&text);
    let of = |song: usize| holds(SONGS[song].title) || holds(SONGS[song].artist) || holds(SONGS[song].album);
    let found: Vec<usize> = (0..SONGS.len()).filter(|&song| of(song)).collect();
    let artists = ARTISTS.iter().enumerate().filter(|(_, (name, _))| holds(name) || found.iter().any(|&song| SONGS[song].artist == *name));
    let artists = artists.map(|(index, &(name, photo))| Card { uri: format!("spotify:artist:{index}"), title: name.into(), subtitle: None, art: Some(art(photo)) });
    let albums = found.iter().map(|&song| Card {
        uri: format!("spotify:album:{song}"),
        title: SONGS[song].album.into(),
        subtitle: Some(by(SONGS[song].artist).name),
        art: Some(sleeve(song)),
    });
    let playlists = (0..PLAYLISTS.len()).filter(|&index| holds(PLAYLISTS[index].0)).map(|index| Card { subtitle: Some(super::editing::owner(index).into()), ..playlist_card(index) });
    let shelf = |title: &str, kind, cards: Vec<Card>| Shelf { title: title.into(), kind, cards, more: None };
    let shelves = [
        shelf("Artists", ShelfKind::Artists, artists.collect()),
        shelf("Albums", ShelfKind::Covers, albums.collect()),
        shelf("Playlists", ShelfKind::Covers, playlists.collect()),
    ];
    Results {
        can_load_more: found.len() > songs,
        songs: entries(800, found.into_iter().take(songs)),
        shelves: shelves.into_iter().filter(|shelf| !shelf.cards.is_empty()).collect(),
        ..Results::default()
    }
}

/// What was searched for before: some of everything, with a name too long for its place.
pub fn past() -> Vec<Past> {
    let artist = |index: usize| Past::Card(Card { uri: format!("spotify:artist:{index}"), title: ARTISTS[index].0.into(), subtitle: None, art: Some(art(ARTISTS[index].1)) });
    let album = |song: usize| {
        let (title, subtitle) = (SONGS[song].album.into(), Some(SONGS[song].artist.into()));
        Past::Card(Card { uri: format!("spotify:album:{song}"), title, subtitle, art: Some(sleeve(song)) })
    };
    let playlist = |index: usize| Past::Card(Card { subtitle: Some(super::editing::owner(index).into()), ..playlist_card(index) });
    let words = |text: &str| Past::Words(text.into());
    vec![
        artist(0),
        Past::Song(track(0)),
        words("rainy evening"),
        album(3),
        playlist(0),
        Past::Song(track(4)),
        words("songs for a long drive along the coast at night"),
        artist(3),
        playlist(PLAYLISTS.len() - 1),
        album(6),
        words("live 2019"),
    ]
}

impl Fixture {
    pub(super) fn search(&mut self, state: &mut State, action: Action) {
        let shown = &mut state.search;
        match action {
            // The answer is there already, or on its way.
            Action::Changed | Action::Whole if self.sought == shown.field.text => {}
            Action::Changed | Action::Whole if shown.field.text.trim().is_empty() => {
                (self.finds, self.sought) = (None, String::new());
                shown.settle(Loadable::Idle);
            }
            Action::Changed | Action::Whole | Action::Retry => {
                shown.begin();
                (self.finds, self.sought) = (Some(state.now + TAKES), shown.field.text.clone());
            }
            Action::More => {
                let text = shown.field.text.clone();
                if let Loadable::Ready(results) = &mut shown.results {
                    let more = find(&text, results.songs.len() + PAGE);
                    (results.songs, results.can_load_more) = (more.songs, more.can_load_more);
                }
            }
        }
    }

    /// True when the answer to what was typed has come.
    pub(super) fn found(&mut self, state: &mut State) -> bool {
        if self.finds.is_none_or(|due| state.now < due) {
            return false;
        }
        self.finds = None;
        let results = find(&state.search.field.text, PAGE);
        state.search.settle(Loadable::Ready(results));
        true
    }
}
