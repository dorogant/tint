//! The made-up library, changed the way Spotify would change it, and at once.
//! Its playlists live in `Library::collections`: one that hasn't been opened is
//! put there before it is changed.

use super::{Fixture, playlist_card, track};
use crate::catalog::{PLAYLISTS, SONGS};
use tint_ui::app::State;
use tint_ui::library::Action;
use tint_ui::library::order::natural;
use tint_ui::model::{Card, Collection, CollectionKind, CoverStage, Entry, Kept, Library, Loadable, Place, Places, Track};
use tint_ui::navigation::Route;
use tint_ui::words::{fill, t};

/// The song at `uri`, one of the study's.
pub(super) fn song(uri: &str) -> Option<Track> {
    let index = uri.strip_prefix("spotify:track:")?.parse::<usize>().ok()?;
    (index < SONGS.len()).then(|| track(index))
}

/// The list at `uri`, there from now on.
fn list<'a>(state: &'a mut State, uri: &str) -> Option<&'a mut Collection> {
    let route = if uri == Library::SONGS { Route::Songs } else { Route::of(uri)?.1 };
    Fixture::show(state, &route);
    match state.library.collections.get_mut(uri)? {
        Loadable::Ready(list) => Some(list),
        _ => None,
    }
}

fn holds(list: &Collection, song: &str) -> bool {
    list.entries.iter().any(|entry| entry.track.uri == song)
}

fn title(state: &State, uri: &str) -> String {
    let card = state.library.playlists.ready().and_then(|lists| lists.iter().find(|card| card.uri == uri));
    card.map_or_else(|| "Liked Songs".into(), |card| card.title.clone())
}

impl Fixture {
    /// Where a song is, as far as a client would know: in Liked Songs, or in a
    /// playlist of the listener's that has been read.
    fn kept(&self, state: &State, song: &str) -> Kept {
        let read = |uri: &String| state.library.collection(uri).ready().is_some_and(|list| holds(list, song));
        if self.saved.contains(song) {
            Kept::Liked
        } else if state.library.editable.iter().any(read) {
            Kept::Playlist
        } else {
            Kept::Nowhere
        }
    }

    /// Answers for the songs that came into sight, and again for the ones an edit
    /// or a page may have changed.
    pub(super) fn tell_saved(&mut self, state: &mut State) -> bool {
        let mut saved = std::mem::take(&mut state.saved);
        let mut changed = saved.review(|song, _| Some(self.kept(state, song)));
        for song in saved.take_wanted() {
            changed |= saved.set(&song, self.kept(state, &song));
        }
        state.saved = saved;
        changed
    }

    pub(super) fn like(&mut self, state: &mut State, song: &str, liked: bool) {
        if liked == self.saved.contains(song) {
            return;
        }
        if liked {
            self.saved.insert(song.to_owned());
        } else {
            self.saved.remove(song);
        }
        self.put(state, Library::SONGS, song, liked);
    }

    /// Puts `song` in the list or takes it out. A liked song goes on top of the
    /// others; one added to a playlist goes under them.
    fn put(&mut self, state: &mut State, uri: &str, song: &str, inside: bool) {
        let Some(track) = self::song(song) else { return };
        self.made += 1;
        let (id, now) = (100_000 + self.made, state.now);
        let Some(list) = list(state, uri) else { return };
        if inside {
            let entry = Entry { added: Some(super::NOW as i64 + now as i64), ..Entry::new(id, track) };
            let at = if uri == Library::SONGS { 0 } else { list.entries.len() };
            list.entries.insert(at, entry);
        } else {
            list.entries.retain(|entry| entry.track.uri != song);
        }
        list.revision += 1;
        if inside && uri != Library::SONGS {
            self.uses(state, uri);
        }
    }

    /// The playlist at `uri` was used later than everything else.
    fn uses(&mut self, state: &mut State, uri: &str) {
        self.made += 1;
        let (library, now) = (&state.library, 1_000 + self.made as i64);
        let kept = library.playlists.ready().into_iter().chain(library.albums.ready()).flatten();
        let known: Vec<_> = kept.filter_map(|card| Some((card.uri.clone(), library.used.at(&card.uri)?))).collect();
        state.library.used = known.into_iter().chain([(uri.to_owned(), now)]).collect();
    }

    pub(super) fn edit(&mut self, state: &mut State, action: Action) {
        match action {
            Action::Queue { song } => {
                let Some(track) = self::song(&song) else { return };
                self.queue.insert((self.at + 1 + self.lined_up).min(self.queue.len()), track);
                self.lined_up += 1;
                state.say("Added to the queue", false);
            }
            Action::Pin { playlist, pinned } => {
                state.library.pinned.retain(|known| known != &playlist);
                if pinned {
                    state.library.pinned.push(playlist);
                }
            }
            Action::ChooseCover { playlist, .. } => state.library.cover_edit = Some(super::cover(playlist)),
            Action::CancelCover => state.library.cover_edit = None,
            Action::SaveCover => {
                let Some(edit) = &mut state.library.cover_edit else { return };
                if edit.needs_permission {
                    edit.stage = CoverStage::Asking;
                } else {
                    state.library.uploaded.insert(edit.playlist.clone(), super::art(22));
                    state.library.cover_edit = None;
                }
            }
            Action::Save { album, saved } => {
                let card = tint_ui::library::listed(state, &album);
                let Loadable::Ready(albums) = &mut state.library.albums else { return };
                albums.retain(|known| known.uri != album);
                if let Some(card) = card.filter(|_| saved) {
                    albums.insert(0, card);
                }
                state.say(fill(if saved { "Added to %@" } else { "Removed from %@" }, &[t("Albums")]), false);
            }
            Action::Follow { artist, followed } => {
                let card = tint_ui::library::listed(state, &artist);
                let Loadable::Ready(artists) = &mut state.library.artists else { return };
                artists.retain(|known| known.uri != artist);
                if let Some(card) = card.filter(|_| followed) {
                    artists.push(card);
                    artists.sort_by(|a, b| natural(&a.title, &b.title));
                }
                state.library.following.insert(artist, followed);
                state.say(fill(if followed { "Added to %@" } else { "Removed from %@" }, &[t("Artists")]), false);
            }
            // There is no browser to ask in, so it stays asked.
            Action::Allow(true) => state.library.consent.iter_mut().for_each(|consent| consent.asking = true),
            Action::Allow(false) => state.library.consent = None,
            // Everybody the listener follows is here from the start.
            Action::Artists => {}
            Action::Add { playlist, song } => {
                let name = title(state, &playlist);
                if list(state, &playlist).is_some_and(|list| holds(list, &song)) {
                    state.say(fill("Already in %@", &[&name]), false);
                } else {
                    self.put(state, &playlist, &song, true);
                    state.say(fill("Added to %@", &[&name]), false);
                }
            }
            Action::AddLinks { playlist, text } => {
                for link in text.split_whitespace() {
                    let id = link.rsplit(['/', ':']).next().unwrap_or_default();
                    self.edit(state, Action::Add { playlist: playlist.clone(), song: format!("spotify:track:{id}") });
                }
            }
            Action::Remove { playlist, song } => {
                self.put(state, &playlist, &song, false);
                let name = title(state, &playlist);
                state.say(fill("Removed from %@", &[&name]), false);
            }
            Action::Move { playlist, id, gap } => {
                let Some(list) = list(state, &playlist) else { return };
                let Some(from) = list.entries.iter().position(|entry| entry.id == id) else { return };
                let entry = list.entries.remove(from);
                list.entries.insert(if gap > from { gap - 1 } else { gap }, entry);
                list.revision += 1;
            }
            Action::Locate { song } => {
                let place = |state: &mut State, uri: String| {
                    let (count, holds) = list(state, &uri).map(|list| (list.count() as u32, holds(list, &song))).unwrap_or_default();
                    let (title, art) = (title(state, &uri), state.library.collection(&uri).ready().and_then(|list| list.art.clone()));
                    Place { uri, title, art, count: Some(count), holds: Some(holds) }
                };
                let uris = std::iter::once(Library::SONGS.to_owned()).chain(state.library.editable.clone());
                let list = uris.map(|uri| place(state, uri)).collect();
                state.library.places = Places { song, list, making: false };
            }
            Action::Create { name, song } => {
                let Loadable::Ready(playlists) = &mut state.library.playlists else { return };
                self.made += 1;
                let name = if name.is_empty() { format!("My Playlist #{}", self.made) } else { name };
                let uri = format!("spotify:playlist:made-{}", self.made);
                playlists.insert(0, Card { uri: uri.clone(), title: name.clone(), subtitle: Some("Alex".into()), art: None });
                state.library.editable.insert(0, uri.clone());
                let made = Collection {
                    byline: "Alex".into(), editable: true, owned: true,
                    ..Collection::new(uri.clone(), CollectionKind::Playlist, name.clone())
                };
                state.library.collections.insert(uri.clone(), Loadable::Ready(made));
                self.uses(state, &uri);
                let Some(song) = song else { return state.say(fill("Created “%@”", &[&name]), false) };
                self.put(state, &uri, &song, true);
                state.library.places.list.insert(1, Place { uri, title: name, art: None, count: Some(1), holds: Some(true) });
            }
            Action::Rename { playlist, name } => {
                if let Some(list) = list(state, &playlist) {
                    list.title.clone_from(&name);
                }
                let Loadable::Ready(playlists) = &mut state.library.playlists else { return };
                playlists.iter_mut().filter(|card| card.uri == playlist).for_each(|card| card.title.clone_from(&name));
            }
            Action::Keep { song, places } => {
                let words = match &places[..] {
                    [(place, true)] => fill("Added to %@", &[&title(state, place)]),
                    [(place, false)] => fill("Removed from %@", &[&title(state, place)]),
                    many => fill("Saved %@ changes", &[&many.len().to_string()]),
                };
                for (place, inside) in places {
                    if place == Library::SONGS {
                        self.like(state, &song, inside);
                    } else {
                        self.put(state, &place, &song, inside);
                    }
                }
                state.say(words, false);
            }
            // Every song the study has is here from the start.
            Action::More { .. } => {}
            Action::Releases { artist, of, upto } => self.release(state, &artist, of, upto),
            Action::Songs { of, again, .. } => self.sing(state, of, again),
        }
    }
}

/// The playlists the listener made, and may change.
pub(super) const OWN: [usize; 4] = [3, 5, 8, 9];

/// The songs of a playlist, each starting on a different one. "On Repeat" holds
/// its first song twice, as real playlists do, so the rows' keys and the row that
/// starts are exercised on a duplicate. Some of the listener's own are short, so
/// that a song is in some of them and not in others.
pub(super) fn songs_of(index: usize) -> Vec<usize> {
    let mut songs: Vec<usize> = (0..SONGS.len()).map(|position| (position + index) % SONGS.len()).collect();
    match index {
        3 => songs.insert(4, songs[0]),
        5 => songs.truncate(7),
        8 => songs.truncate(5),
        9 => songs.truncate(3),
        _ => {}
    }
    songs
}

/// A playlist's page.
pub(super) fn page(index: usize, entries: Vec<Entry>) -> Collection {
    let own = OWN.contains(&index);
    let about = match index {
        0 => "Long roads after dark, and nobody else on them.",
        2 => "Quiet things with no words in them, for work that takes a whole morning and doesn't want to be hummed along to. New songs on Mondays.",
        _ => "",
    };
    Collection {
        byline: owner(index).into(),
        about: about.into(),
        art: playlist_card(index).art,
        entries,
        editable: own,
        owned: own,
        ..Collection::new(format!("spotify:playlist:{index}"), CollectionKind::Playlist, PLAYLISTS[index].0)
    }
}

/// Whose a playlist of the study's library is.
pub(super) fn owner(index: usize) -> &'static str {
    if OWN.contains(&index) { "Alex" } else { "Nora Lind" }
}
